use super::*;
use super::http::Response;
use std::collections::VecDeque;
use crate::StudioState;

// A deterministic network transport, no external accounts or HTTP traffic.
#[derive(Default)]
struct ProviderStub{
    calls:Mutex<Vec<Request>>,
    responses:Mutex<VecDeque<Result<Response>>>,
}
impl Network for ProviderStub{
    fn send(&self,r:Request)->Result<Response>{
        self.calls.lock().unwrap().push(r);
        self.responses.lock().unwrap().pop_front().expect("unexpected provider call")
    }
}
fn reply(status:u16,json:Value)->Response{Response{status,json,location:String::new(),range:String::new(),delay:None}}
impl ProviderStub{
    fn ok(&self,status:u16,v:Value){self.responses.lock().unwrap().push_back(Ok(reply(status,v)));}
    fn calls(&self)->Vec<Request>{std::mem::take(&mut *self.calls.lock().unwrap())}
}
fn details(p:Provider)->Account{
    Account{p,id:"123".into(),access:"LOCAL_FAKE_ACCESS".into(),name:"My test channel".into(),refresh:"LOCAL_FAKE_REFRESH".into(),
    client_id:"APP".into(),chat:true,ingest:true,manage:true,upload:true,expires:now()+3600,validated:now(),session:"reviewed".into(),..Default::default()}
}
fn mock()->(ChannelHub,Arc<ProviderStub>){
    let stub=Arc::new(ProviderStub::default());
    (ChannelHub{net:stub.clone(),..ChannelHub::default()},stub)
}
#[test]
fn channel_origins_and_redirects_are_strict(){
    for url in ["https://api.kick.com.example.com","http://api.twitch.tv","https://user@api.twitch.tv","https://api.kick.com:8123","https://127.0.0.1","https://google.com"]{
        assert!(Request::new("POST",url).is_err());
    }
    assert!(reply(302,json!({"access_token":"EXAMPLE"})).checked().unwrap_err().find("EXAMPLE").is_none());
}
#[test]
fn discord_webhook_lookup_cannot_post_and_message_cant_ping(){
    let stub=ProviderStub::default();
    let hook="https://discord.com/api/webhooks/123456789012345678/ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    for bad in [hook.replace("discord.com","discord.com.evil.com"),format!("{hook}?thread_id=123"),hook.replace("webhooks","commands")]{
        assert!(providers::webhook(&stub,&json!({"webhook":bad,"label":"Lobby"})).is_err());
    }
    stub.ok(200,json!({"name":"From Studio","type":1,"channel_id":"987654321098765432"}));
    let a=providers::webhook(&stub,&json!({"webhook":hook,"label":"Lobby"})).unwrap();
    let first=stub.calls();
    assert_eq!(first.len(),1);assert_eq!(first[0].method,"GET");
    assert!(!a.public(Path::new(".")).to_string().contains("ABCDE"));
    stub.ok(200,json!({"channel_id":"987654321098765432","id":"83"}));
    a.post(&stub,&json!({"message":"@everyone live"})).unwrap();
    let msg=stub.calls().pop().unwrap();
    assert!(msg.url.as_str().ends_with("?wait=true"));
    let v:Value=serde_json::from_slice(&msg.body).unwrap();
    assert_eq!(v["allowed_mentions"]["parse"],json!([]));
    assert_eq!(v["flags"],4100);
}
#[cfg(windows)]
#[test]
fn channel_vault_and_broadcast_review_are_separate(){
    let temp=tempfile::tempdir().unwrap();
    let studio=StudioState::mock().unwrap();let gateway=Phase6::new(studio.clone(),temp.path().into());
    let (hub,stub)=mock();
    let a=details(Provider::Twitch);
    a.save(temp.path()).unwrap();
    let run=|op:&str,args:Value|hub.run(&gateway,a.p,op,args);
    let ok=json!({"session":a.session,"confirmed":true});
    assert!(run("post",json!({"session":"reviewed","message":"no"})).is_err());
    assert!(run("post",json!({"session":"stale","message":"no","confirmed":true})).is_err());
    assert!(run("output",json!({"session":"reviewed"})).is_err());
    assert!(stub.calls().is_empty());
    stub.ok(200,json!({"data":[{"stream_key":"LOCAL_FAKE_KEY"}]}));
    let v=run("output",ok.clone()).unwrap();
    assert_eq!(v["targets"][0]["enabled"],false);
    assert_eq!(v["targets"][0]["key_present"],true);
    assert_eq!(v["active"],json!([]));
    let ui=run("status",Value::Null).unwrap();
    for v in [ui.to_string(),v.to_string(),std::fs::read_to_string(a.p.path(temp.path())).unwrap(),std::fs::read_to_string(crate::artifact_dir(temp.path()).join("phase6-destinations.json")).unwrap()]{
        assert!(!v.contains("LOCAL_FAKE"));
    }
    let req=stub.calls().pop().unwrap();
    assert_eq!(req.headers["client-id"],"APP");
    assert_eq!(req.url.query(),Some("broadcaster_id=123"));
    stub.ok(200,json!({"data":[{"is_sent":false}]}));
    assert!(run("post",json!({"session":"reviewed","message":"Hi","confirmed":true})).is_err());
    stub.ok(204,Value::Null);
    run("change",json!({"session":"reviewed","title":"New episode","category":"1234","confirmed":true})).unwrap();
    let req=stub.calls().pop().unwrap();
    assert_eq!(req.method,"PATCH");
    assert_eq!(serde_json::from_slice::<Value>(&req.body).unwrap(),json!({"game_id":"1234","title":"New episode"}));
    stub.ok(200,json!({"data":[{"id":"marker123","position_seconds":134}]}));
    assert_eq!(run("highlight",json!({"session":"reviewed","confirmed":true,"label":"Intro"})).unwrap()["time"],134);
    let mut d=v["targets"][0].clone();
    d["stream_key"]=json!("");
    d["enabled"]=json!(true);
    let updated=gateway.request("destination_save",d).unwrap();
    assert_ne!(updated["targets"][0]["revision"],v["targets"][0]["revision"]);
    assert_eq!(updated["targets"][0]["key_id"],v["targets"][0]["key_id"]);
    stub.ok(200,Value::Null);
    run("disconnect",ok).unwrap();
    assert!(!a.p.path(temp.path()).exists());
    assert_eq!(gateway.request("destinations",json!({})).unwrap()["targets"],json!([]));
    studio.shutdown().unwrap();
}
#[test]
fn kick_profile_never_exposes_ingest_secret(){
    let net=ProviderStub::default();
    let a=details(Provider::Kick);
    let answer=json!({"data":[{"broadcaster_user_id":123,"stream":{"is_live":true,"key":"LOCAL_FAKE_KEY","viewer_count":15},"stream_title":"Opening","category":{"name":"Creative"}}]});
    net.ok(200,answer.clone());
    let info=a.info(&net).unwrap();
    assert_eq!(info["viewers"],15);assert!(!info.to_string().contains("LOCAL_FAKE"));
    net.ok(200,answer);
    assert_eq!(a.stream_key(&net).unwrap().1,"LOCAL_FAKE_KEY");
    net.ok(200,json!({"data":{"is_sent":true,"message_id":"abc"}}));
    a.post(&net,&json!({"message":"Welcome!"})).unwrap();
    let call=net.calls().pop().unwrap();
    let json:Value=serde_json::from_slice(&call.body).unwrap();
    assert_eq!(json["broadcaster_user_id"],123);
    assert_eq!(json["type"],"user");
    net.ok(204,Value::Null);
    a.change(&net,&json!({"title":"Drawing","category":"456"})).unwrap();
    assert_eq!(serde_json::from_slice::<Value>(&net.calls()[0].body).unwrap()["category_id"],456);
}
#[test]
fn refresh_rotates_and_validates_twitch(){
    let mut a=details(Provider::Twitch);
    a.expires=0;
    let net=ProviderStub::default();
    net.ok(200,json!({"access_token":"NEW","refresh_token":"NEWREFRESH","expires_in":14400}));
    net.ok(200,json!({"client_id":"APP","user_id":"123","login":"new_name","expires_in":13700}));
    assert!(a.renew(&net,false).unwrap());
    assert_eq!(a.refresh,"NEWREFRESH");assert_eq!(a.name,"new_name");
    assert_eq!(net.calls().len(),2);
    assert!(!a.renew(&net,false).unwrap());
    a.validated=now()-3600;
    net.ok(200,json!({"client_id":"OTHER","user_id":"123","login":"other","expires_in":2000}));
    assert!(a.renew(&net,false).is_err());
}

#[test]
fn youtube_schedule_and_binding_cannot_transition_live(){
    let mut a=details(Provider::YouTube);
    let net=ProviderStub::default();
    let mut meta=json!({"title":"Private rehearsal","description":"","privacy":"private","scheduled":"2040-02-01T10:00:00Z"});
    assert!(a.create_broadcast(&net,&meta).is_err());
    meta["kids"]=json!(false);
    let mut created=json!({"id":"title1","snippet":{"channelId":"123","liveChatId":"chat1"},"status":{"lifeCycleStatus":"ready"}});
    net.ok(200,created.clone());
    net.ok(200,json!({"id":"route1"}));
    created["contentDetails"]=json!({"boundStreamId":"route1"});
    net.ok(200,created.clone());
    assert_eq!(a.create_broadcast(&net,&meta).unwrap()["bound"],true);
    let calls=net.calls();
    assert_eq!(calls.len(),3);
    assert!(calls.iter().all(|r|!r.url.as_str().contains("transition")));
    assert_eq!(serde_json::from_slice::<Value>(&calls[0].body).unwrap()["contentDetails"]["enableAutoStart"],false);
    net.ok(200,created);
    net.ok(200,json!({"items":[]}));
    assert!(a.stream_key(&net).is_err());
    assert_eq!(a.live_chat,"chat1");
}

#[cfg(windows)]
#[test]
fn interrupted_youtube_transfer_uses_server_confirmed_range_and_fails_on_changed_file(){
    let temp=tempfile::tempdir().unwrap();let root=temp.path();
    let studio=StudioState::mock().unwrap();let gateway=Phase6::new(studio.clone(),root.into());
    let (hub,stub)=mock();
    let a=details(Provider::YouTube);
    a.save(root).unwrap();
    let media=root.join("rehearsal.mp4");
    std::fs::write(&media,b"sample-video-contents").unwrap();
    let run=|op:&str,args:Value|hub.run(&gateway,a.p,op,args);
    let args=json!({"file":media,"title":"Rehearsal","privacy":"private","session":"reviewed","confirmed":true,"kids":false,"synthetic":true});
    let mut start=reply(200,Value::Null);
    start.location="https://www.googleapis.com/upload/youtube/v3/videos?upload_id=DONT_LEAK".into();
    stub.responses.lock().unwrap().push_back(Ok(start));
    stub.responses.lock().unwrap().push_back(Err("offline".into()));
    assert!(run("upload",args.clone()).is_err());
    let status=run("status",Value::Null).unwrap();
    assert_eq!(status["youtube"]["resume"]["file"],"rehearsal.mp4");
    assert!(!status.to_string().contains("DONT_LEAK"));
    let mut probe=reply(308,Value::Null);probe.range="bytes=0-6".into();
    stub.responses.lock().unwrap().push_back(Ok(probe));
    stub.ok(201,json!({"id":"abc","status":{"privacyStatus":"private"}}));
    assert_eq!(run("resume",args.clone()).unwrap()["video"],"abc");
    let calls=stub.calls();
    assert_eq!(calls.len(),4);
    assert_eq!(calls[2].headers["content-range"],"bytes */21");
    assert_eq!(calls[3].headers["content-range"],"bytes 7-20/21");
    assert_eq!(calls[3].body,b"video-contents");
    assert!(upload::summary(root,&a).is_none());
    let mut start=reply(200,Value::Null);
    start.location="https://www.googleapis.com/upload/youtube/v3/videos?upload_id=SECOND".into();
    stub.responses.lock().unwrap().push_back(Ok(start));
    stub.responses.lock().unwrap().push_back(Err("offline".into()));
    assert!(run("upload",args.clone()).is_err());
    std::fs::write(&media,b"other-video-contents").unwrap();
    assert!(run("resume",args).unwrap_err().contains("changed"));
    studio.shutdown().unwrap();
}
