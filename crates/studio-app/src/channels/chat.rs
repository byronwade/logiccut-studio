use super::*;
use std::{collections::VecDeque,net::{TcpStream,ToSocketAddrs},time::Instant};
use tungstenite::{Message,WebSocket,stream::MaybeTlsStream,protocol::WebSocketConfig};

#[derive(Default)]
pub(super) struct Feed{
    active:bool,
    label:String,
    last:u64,
    sequence:u64,
    rows:VecDeque<Value>,
    ids:VecDeque<String>,
}
impl Feed{
    pub(super) fn push(&mut self,id:&str,name:&str,text:&str){
        if id.is_empty()||id.len()>512||text.trim().is_empty()||self.ids.iter().any(|k|k==id){return;}
        let clean=|s:&str,n|s.chars().filter(|c|!c.is_control()&&!matches!(*c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')).take(n).collect::<String>();
        self.sequence+=1;
        self.ids.push_back(id.to_owned());
        self.rows.push_back(json!({"id":id,"n":self.sequence,"name":clean(name,100),"text":clean(text,1000),"time":now()}));
        while self.rows.len()>100{self.rows.pop_front();}
        while self.ids.len()>512{self.ids.pop_front();}
    }
    pub(super) fn status(&mut self,after:u64)->Value{
        self.last=now();
        let mut v=json!({"running":self.active,"label":self.label,"n":self.sequence});
        if after!=self.sequence{v["items"]=json!(self.rows);}
        v
    }
    fn delete(&mut self,id:&str){
        self.sequence+=1;
        self.rows.retain(|s|s["id"]!=id);
    }
}
pub(super) struct Reader{
    pub(super) runtime:Arc<Runtime>,
    pub(super) account:Account,
    pub(super) net:Arc<dyn Network>,
    root:PathBuf,
    id:u64,
}
impl Reader{
    pub(super) fn session(&mut self)->Result<()>{
        let a=&self.account;
        if a.expires<=now()+120||a.p==Provider::Twitch&&a.validated+3400<=now(){
            let _guard=self.runtime.io.lock().unwrap();
            let updated=account(&self.root,a.p,&*self.net)?;
            if a.session!=updated.session{return Err("The channel has changed.".into());}
            self.account=updated;
        }
        Ok(())
    }
    pub(super) fn running(&self)->bool{
        self.runtime.generation.load(Ordering::Acquire)==self.id && self.runtime.feed.lock().unwrap().last+120>=now()
    }
    pub(super) fn feed<F:FnOnce(&mut Feed)>(&self,op:F){
        let mut feed=self.runtime.feed.lock().unwrap();
        if self.runtime.generation.load(Ordering::Acquire)==self.id{op(&mut feed);}
    }
    pub(super) fn label(&self,v:&str){self.feed(|f|f.label=v.into());}
    fn wait(&self,dur:Duration){
        let end=Instant::now()+dur;
        while Instant::now()<end&&self.running(){
            std::thread::sleep(end.saturating_duration_since(Instant::now()).min(Duration::from_millis(150)));
        }
    }
    fn youtube(&mut self)->Result<()>{
        if self.account.live_chat.is_empty(){return Err("Select a YouTube broadcast with chat enabled.".into());}
        let mut token=String::new();
        while self.running(){
            self.session()?;
            let a=&self.account;
            let mut req=a.req("GET","liveChat/messages")?.args(&[
                ("liveChatId",&a.live_chat),("part","id,snippet,authorDetails"),("maxResults","200")
            ]);
            if !token.is_empty(){req=req.args(&[("pageToken",&token)]);}
            let v=req.execute(&*self.net)?;
            self.feed(|f|apply_youtube(f,&v));
            if v["offlineAt"].is_string(){return Err("This YouTube broadcast has ended.".into());}
            token=field(&v,"nextPageToken",4096)?;
            self.label("Receiving YouTube chat");
            let ms=v["pollingIntervalMillis"].as_u64().unwrap_or(10_000).max(5600);
            if ms>3_600_000{return Err("YouTube has paused live chat.".into());}
            self.wait(Duration::from_millis(ms));
        }
        Ok(())
    }
    fn twitch(&mut self)->Result<()>{
        let mut attempts=0u32;
        while self.running(){
            self.session()?;
            self.label("Connecting Twitch chat…");
            let result=self.event_sub();
            if let Err(e)=result{
                attempts+=1;
                if attempts>4||e!="Chat disconnected."{return Err(e);}
                self.label("Reconnecting Twitch chat…");
                self.wait(Duration::from_secs(2u64.pow(attempts)));
            }else{break;}
        }
        Ok(())
    }
    fn event_sub(&mut self)->Result<()>{
        let mut ws=socket("wss://eventsub.wss.twitch.tv/ws")?;
        let mut prior:Option<Ws>=None;
        let mut last=Instant::now();
        let mut timeout=Duration::from_secs(14);
        while self.running(){
            if last.elapsed()>timeout{return Err("Chat disconnected.".into());}
            self.session()?;
            let message=match ws.read(){
                Ok(Message::Text(m))=>m,
                Ok(Message::Close(_))=>return Err("Chat disconnected.".into()),
                Ok(Message::Ping(_))=>{let _=ws.flush();continue;}
                Ok(_)=>continue,
                Err(tungstenite::Error::Io(e)) if matches!(e.kind(),std::io::ErrorKind::WouldBlock|std::io::ErrorKind::TimedOut)=>continue,
                Err(_)=>return Err("Chat disconnected.".into())
            };
            let v:Value=serde_json::from_str(&message).map_err(|_|"Unexpected Twitch event.")?;
            last=Instant::now();
            let session=&v["payload"]["session"];
            match v["metadata"]["message_type"].as_str().unwrap_or_default(){
                "session_welcome"=>{
                    timeout=Duration::from_secs(session["keepalive_timeout_seconds"].as_u64().unwrap_or(15).clamp(10,600)+5);
                    if let Some(mut old)=prior.take(){let _=old.close(None);}else{
                        let id=field(session,"id",256)?;
                        for kind in ["channel.chat.message","channel.chat.message_delete","channel.chat.clear","channel.chat.clear_user_messages"]{
                            if !self.running(){break;}
                            let v=self.account.req("POST","eventsub/subscriptions")?.json(json!({
                                "type":kind,"version":"1",
                                "condition":{"broadcaster_user_id":self.account.id,"user_id":self.account.id},
                                "transport":{"method":"websocket","session_id":id}
                            })).execute(&*self.net)?;
                            if v["data"][0]["status"]!="enabled"{return Err("Twitch did not enable chat. Check channel permissions.".into());}
                        }
                    }
                    self.label("Receiving Twitch chat");
                }
                "notification"=>self.feed(|f|apply_twitch(f,&v,&self.account.id)),
                "session_reconnect"=>{
                    let new=socket(&field(session,"reconnect_url",2048)?)?;
                    prior=Some(std::mem::replace(&mut ws,new));last=Instant::now();
                }
                "revocation"=>return Err("Twitch revoked this chat session. Reconnect to continue.".into()),
                _=>{}
            }
        }
        let _=ws.close(None);
        Ok(())
    }
}
fn apply_youtube(f:&mut Feed,v:&Value){
    for m in v["items"].as_array().into_iter().flatten(){
        let s=&m["snippet"];
        match str_prop(s,"type"){
            "messageDeletedEvent"=>f.delete(str_prop(&s["messageDeletedDetails"],"deletedMessageId")),
            "textMessageEvent"|"superChatEvent"|"memberMilestoneChatEvent"=>f.push(str_prop(m,"id"),str_prop(&m["authorDetails"],"displayName"),str_prop(s,"displayMessage")),
            _=>{}
        }
    }
}
fn apply_twitch(f:&mut Feed,v:&Value,id:&str){
    let payload=&v["payload"];
    let event=&payload["event"];
    if event["broadcaster_user_id"]!=id{return;}
    match str_prop(&payload["subscription"],"type"){
        "channel.chat.message"=>f.push(str_prop(event,"message_id"),str_prop(event,"chatter_user_name"),str_prop(&event["message"],"text")),
        "channel.chat.message_delete"=>f.delete(str_prop(event,"message_id")),
        "channel.chat.clear"=>{f.sequence+=1;f.rows.clear();}
        "channel.chat.clear_user_messages"=>{f.sequence+=1;f.rows.retain(|m|m["name"]!=event["target_user_name"]);}
        _=>{}
    }
}
type Ws=WebSocket<MaybeTlsStream<TcpStream>>;
fn socket(input:&str)->Result<Ws>{
    let url=Url::parse(input).map_err(|_|"Invalid Twitch connection.")?;
    let host=url.host_str().ok_or("Unknown Twitch server.")?;
    if url.scheme()!="wss"||url.path()!="/ws"||url.port().is_some()||!url.username().is_empty()||url.password().is_some()||
        !host.ends_with(".wss.twitch.tv"){return Err("Unknown Twitch event server.".into());}
    let stream=(host,443).to_socket_addrs().map_err(|_|"Chat disconnected.")?.take(3)
        .find_map(|addr|TcpStream::connect_timeout(&addr,Duration::from_secs(5)).ok()).ok_or("Chat disconnected.")?;
    stream.set_read_timeout(Some(Duration::from_secs(6))).map_err(|_|"Chat disconnected.")?;
    stream.set_write_timeout(Some(Duration::from_secs(5))).map_err(|_|"Chat disconnected.")?;
    let config=WebSocketConfig::default().max_message_size(Some(262144)).max_frame_size(Some(262144));
    let (mut ws,_)=tungstenite::client_tls_with_config(input,stream,Some(config),None).map_err(|_|"Chat disconnected.")?;
    if let MaybeTlsStream::NativeTls(tls)=ws.get_mut(){let _=tls.get_ref().set_read_timeout(Some(Duration::from_millis(700)));}
    Ok(ws)
}
impl Runtime{
    pub(super) fn stop(&self){
        self.generation.fetch_add(1,Ordering::AcqRel);
        *self.feed.lock().unwrap()=Feed::default();
    }
    pub(super) fn start(self:&Arc<Self>,a:Account,net:Arc<dyn Network>,root:PathBuf)->Result<Value>{
        if verification(){return Err("No live connections in verification mode.".into());}
        if !a.chat||a.p==Provider::Discord{return Err("Connect the channel with chat enabled.".into());}
        if self.feed.lock().unwrap().active{return Err("Chat is already open.".into());}
        let id=self.generation.fetch_add(1,Ordering::AcqRel)+1;
        *self.feed.lock().unwrap()=Feed{active:true,last:now(),label:"Connecting…".into(),..Default::default()};
        let mut r=Reader{runtime:self.clone(),account:a,net,root,id};
        if std::thread::Builder::new().name("channel-chat".into()).spawn(move||{
            let result=match r.account.p{
                Provider::YouTube=>r.youtube(),Provider::Twitch=>r.twitch(),
                Provider::Kick=>super::kick::listen(&mut r),_=>Err("Unsupported service.".into())
            };
            r.feed(|f|{f.active=false;f.label=result.err().unwrap_or_else(||"Chat paused".into());f.sequence+=1;f.rows.clear();});
        }).is_err(){self.stop();return Err("Could not start the audience panel.".into());}
        Ok(json!({"started":true}))
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn chat_is_bounded_ignores_duplicates_and_applies_moderation(){
        let mut f=Feed::default();
        let t=json!({"payload":{"subscription":{"type":"channel.chat.message"},"event":{"broadcaster_user_id":"90","message_id":"a","chatter_user_name":"Lee","message":{"text":"Hi!"}}}});
        apply_twitch(&mut f,&t,"1");
        assert!(f.rows.is_empty());
        apply_twitch(&mut f,&t,"90");apply_twitch(&mut f,&t,"90");
        assert_eq!(f.rows.len(),1);
        apply_twitch(&mut f,&json!({"payload":{"subscription":{"type":"channel.chat.message_delete"},"event":{"broadcaster_user_id":"90","message_id":"a"}}}),"90");
        assert!(f.rows.is_empty());
        apply_youtube(&mut f,&json!({"items":[{"id":"yt","snippet":{"type":"textMessageEvent","displayMessage":"Hey"},"authorDetails":{"displayName":"Jules"}}]}));
        assert_eq!(f.rows[0]["name"],"Jules");
        for i in 0..600{f.push(&i.to_string(),"Test","OK");}
        assert_eq!(f.rows.len(),100);
        assert_eq!(f.ids.len(),512);
    }
}
