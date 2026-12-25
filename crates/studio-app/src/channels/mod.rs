//! The channel gateway is available only to the local studio and audience
//! panel. No model, collaboration or remote-control route can publish, sign
//! in, access tokens or send messages. Each write names the reviewed session.
use crate::Phase6;
use serde::{Deserialize,Serialize};
use serde_json::{Value,json};
use std::{collections::BTreeMap,path::{Path,PathBuf},sync::{Mutex,Arc,atomic::{Ordering,AtomicU64,AtomicBool}},time::Duration};
use url::Url;
use self::http::{Network,Request};
mod http;
mod auth;
mod providers;
mod chat;
mod youtube;
mod kick;
mod upload;
#[cfg(test)]
mod tests;

type Result<T>=crate::StudioResult<T>;

#[derive(Clone,Copy,Debug,PartialEq,Eq,Default,Serialize,Deserialize,Ord,PartialOrd)]
pub enum Provider{
    #[default]
    #[serde(rename="twitch")]
    Twitch,
    #[serde(rename="kick")]
    Kick,
    #[serde(rename="youtube")]
    YouTube,
    #[serde(rename="discord")]
    Discord,
}
impl Provider{
    fn key(self)->&'static str{
        match self{Self::Twitch=>"twitch",Self::Kick=>"kick",Self::YouTube=>"youtube",Self::Discord=>"discord"}
    }
    fn label(self)->&'static str{
        match self{Self::Twitch=>"Twitch",Self::Kick=>"Kick",Self::YouTube=>"YouTube",Self::Discord=>"Discord"}
    }
    fn path(self,root:&Path)->PathBuf{
        crate::artifact_dir(root).join(format!("channel-{}.dat",self.key()))
    }
}

fn verification()->bool{std::env::args().any(|s|s=="--verify-ui"||s=="--serve-ui")}
fn now()->u64{std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs()}
fn str_prop<'a>(v:&'a Value,k:&str)->&'a str{v[k].as_str().unwrap_or_default()}
fn field(v:&Value,k:&str,max:usize)->Result<String>{
    let s=str_prop(v,k).trim();
    if s.is_empty()||s.chars().count()>max||s.chars().any(|c|c.is_control()&&!(k=="message"&&matches!(c,'\n'|'\r'|'\t'))){
        return Err(format!("Check {}.",k.replace('_'," ")));
    }
    Ok(s.into())
}
fn store<T:Serialize>(file:&Path,v:&T)->Result<()>{
    let parent=file.parent().ok_or("Missing channel directory.")?;
    std::fs::create_dir_all(parent).map_err(|_|"Unable to create the channel directory.")?;
    let data=crate::phase6::protect(&serde_json::to_string(v).map_err(|_|"Check channel data.")?)?;
    crate::productions::atomic(file,data.as_bytes()).map_err(|_|"Unable to save this connection.".into())
}
fn read<T:serde::de::DeserializeOwned>(file:&Path)->Result<Option<T>>{
    let msg="Could not read the connection. Use the Windows account that saved it.";
    match std::fs::metadata(file){
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>return Ok(None),
        Ok(m) if m.is_file()&&m.len()<=512*1024=>{},
        _=>return Err(msg.into())
    }
    let s=std::fs::read_to_string(file).map_err(|_|msg)?;
    let text=crate::phase6::unprotect(&s).map_err(|_|msg)?;
    serde_json::from_str(&text).map(Some).map_err(|_|msg.into())
}
fn clear(file:&Path)->Result<()>{
    match std::fs::remove_file(file){
        Ok(())=>Ok(()),
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Ok(()),
        _=>Err("Unable to clear the local connection.".into())
    }
}
#[derive(Default,Clone,Serialize,Deserialize)]
#[serde(default)]
struct Account{
    p:Provider, name:String,id:String,login:String,session:String,
    access:String,refresh:String,secret:String,client_id:String,
    validated:u64,expires:u64,chat:bool,ingest:bool,manage:bool,upload:bool,
    subscription:String,stream:String,broadcast:String,live_chat:String,
    saved_revision:String,
}
impl Account{
    fn save(&self,root:&Path)->Result<()>{store(&self.p.path(root),self)}
    fn public(&self,root:&Path)->Value{
        json!({"connected":true,"name":self.name,"session":self.session,"hook":self.login,
            "destination":if self.p==Provider::Discord{Some(self.id.clone())}else{None},
            "ingest":self.ingest,"chat":self.chat,"manage":self.manage,"upload":self.upload,
            "broadcast":self.broadcast,"bound":!self.stream.is_empty(),"has_chat":!self.live_chat.is_empty(),
            "subscribed":!self.subscription.is_empty(),"imported":!self.saved_revision.is_empty(),
            "resume":if self.p==Provider::YouTube{upload::summary(root,self)}else{None}})
    }
    fn output(&self)->String{format!("{}-{}",self.p.key(),self.session)}
}
fn saved(root:&Path,p:Provider)->Result<Account>{
    read::<Account>(&p.path(root))?.filter(|a|a.p==p&&!a.session.is_empty()).ok_or_else(||format!("Connect {} first.",p.label()))
}
fn account(root:&Path,p:Provider,net:&dyn Network)->Result<Account>{
    let mut a=saved(root,p)?;
    if a.renew(net,false)?{a.save(root)?;}
    Ok(a)
}

#[derive(Default)]
struct Runtime{
    io:Mutex<()>,
    cancel:AtomicU64,
    progress:Mutex<Value>,
    uploading:AtomicBool,
    generation:AtomicU64,
    feed:Mutex<chat::Feed>,
}
#[derive(Clone)]
pub struct ChannelHub{
    services:Arc<BTreeMap<Provider,Arc<Runtime>>>,
    net:Arc<dyn Network>
}
const ALL:[Provider;4]=[Provider::Twitch,Provider::YouTube,Provider::Kick,Provider::Discord];
impl Default for ChannelHub{
    fn default()->Self{
        Self{
            services:Arc::new(ALL.into_iter().map(|p|(p,Arc::new(Runtime::default()))).collect()),
            net:Arc::new(http::Remote::default())
        }
    }
}
impl ChannelHub{
    fn status(&self,root:&Path)->Value{
        let mut value=json!({});
        for p in ALL{
            let mut row=if let Ok(a)=saved(root,p){a.public(root)}else{json!({"connected":false})};
            row["redirect"]=json!(p.redirect());
            row["label"]=json!(p.label());
            if p==Provider::Kick{row["listener"]=json!(kick::SINK);}
            row["transfer"]=self.services[&p].progress.lock().unwrap().clone();
            value[p.key()]=row;
        }
        value
    }
    fn run(&self,studio:&Phase6,p:Provider,action:&str,args:Value)->Result<Value>{
        let net=&*self.net;
        let rt=&self.services[&p];
        let root=&studio.root;
        if args.to_string().len()>32768{return Err("The channel request is too large.".into());}
        match action{
            "status"=>return Ok(self.status(root)),
            "cancel"=>{rt.cancel.fetch_add(1,Ordering::AcqRel);return Ok(Value::Null);}
            "stop"=>{rt.stop();return Ok(Value::Null);}
            "inbox"=>return Ok(rt.feed.lock().unwrap().status(args["after"].as_u64().unwrap_or(0))),
            "transfer"=>return Ok(rt.progress.lock().unwrap().clone()),
            _=>{}
        }
        let lock=rt.io.try_lock().map_err(|_|"This service is still working. Try again in a moment.")?;
        let busy=rt.uploading.load(Ordering::Acquire);
        let confirmed=args["confirmed"]==true;
        if matches!(action,"connect"|"forget"|"disconnect"|"subscribe"|"unsubscribe"|"change"|"post"|"highlight"|"clip"|"output"|"schedule"|"upload"|"resume"|"discard")&&!confirmed{
            return Err("Review this action in Channels first.".into());
        }
        if action=="connect"{
            if busy{return Err("Pause the active upload first.".into());}
            if saved(root,p).is_ok(){return Err("Disconnect this channel before connecting another one.".into());}
            let mut a=if p==Provider::Discord{providers::webhook(net,&args)?}else{auth::connect(p,&args,rt,net)?};
            a.session=uuid::Uuid::new_v4().to_string();
            a.save(root)?;
            return Ok(a.public(root));
        }
        let mut a=saved(root,p)?;
        if args["session"]!=a.session{return Err("This channel changed. Review the connection again.".into());}
        if matches!(action,"forget"|"disconnect"){
            if busy{return Err("Pause the upload before disconnecting.".into());}
            rt.stop();
            if !a.saved_revision.is_empty(){
                let ds=studio.request("destinations",json!({}))?;
                let id=a.output();
                if ds["targets"].as_array().into_iter().flatten().any(|d|d["id"]==id&&d["key_id"]==a.saved_revision){
                    studio.request("destination_remove",json!({"id":id}))?;
                }
            }
            if p==Provider::YouTube{upload::forget(root)?;}
            let mut cleanup=true;
            if action=="disconnect"{
                if !a.subscription.is_empty(){cleanup=a.kick_subscription(net,false).is_ok();}
                cleanup&=a.revoke(net).is_ok();
            }
            clear(&p.path(root))?;
            return Ok(json!({"disconnected":true,"revoked":cleanup&&action=="disconnect"}));
        }
        if action=="discard"&&p==Provider::YouTube{
            if busy{return Err("Pause the upload first.".into());}
            upload::forget(root)?;
            return Ok(json!({"cleared":true}));
        }
        if action=="validate"&&p==Provider::Twitch&&args["initial"]==true{a.validated=0;}
        if a.renew(net,false)?{a.save(root)?;}
        match action{
            "validate"=>Ok(json!({"connected":true})),
            "info"=>a.info(net),
            "categories"=>a.categories(net,&args),
            "change"=>a.change(net,&args),
            "highlight"|"clip"=>a.highlight(net,&args,action=="clip"),
            "start"=>rt.start(a,self.net.clone(),root.clone()),
            "post"=>a.post(net,&args),
            "subscribe"|"unsubscribe"=>{
                let v=a.kick_subscription(net,action=="subscribe")?;
                a.save(root)?;Ok(v)
            }
            "output"=>{
                let (url,key)=a.stream_key(net)?;
                let id=a.output();
                let v=studio.request("destination_save",json!({
                    "id":id,"name":format!("{} · {}",p.label(),a.name),"server_url":url,"stream_key":key,"enabled":false
                }))?;
                a.saved_revision=v["targets"].as_array().into_iter().flatten().find(|r|r["id"]==id)
                    .and_then(|r|r["key_id"].as_str()).unwrap_or_default().into();
                a.save(root)?;
                Ok(v)
            }
            "broadcasts"=>a.broadcasts(net),
            "select"|"schedule"=>{
                if p!=Provider::YouTube{return Err("Choose YouTube.".into());}
                if !a.saved_revision.is_empty(){
                    let id=a.output();
                    let ds=studio.request("destinations",json!({}))?;
                    if ds["targets"].as_array().into_iter().flatten().any(|d|d["id"]==id&&d["key_id"]==a.saved_revision){
                        return Err("Remove the previously linked YouTube destination in Outputs before changing broadcasts.".into());
                    }
                    a.saved_revision.clear();
                }
                let v=if action=="schedule"{a.create_broadcast(net,&args)?}else{a.choose(net,&args)?};
                rt.stop();a.save(root)?;Ok(v)
            }
            "upload"|"resume"=>{
                if p!=Provider::YouTube{return Err("Choose YouTube.".into());}
                if rt.uploading.swap(true,Ordering::AcqRel){return Err("A YouTube upload is in progress.".into());}
                *rt.progress.lock().unwrap()=json!({"active":true,"bytes":0,"total":0});
                drop(lock);
                let result=upload::run(net,root,&mut a,&args,rt,action=="resume");
                *rt.progress.lock().unwrap()=Value::Null;
                rt.uploading.store(false,Ordering::Release);
                result
            }
            _=>Err("Unknown channel action.".into())
        }
    }
}
#[tauri::command]
pub async fn studio_channel(window:tauri::Window, state:tauri::State<'_,Phase6>,channels:tauri::State<'_,ChannelHub>,provider:Provider,action:String,args:Option<Value>)->Result<Value>{
    if !matches!(window.label(),"main"|"panel-audience"){return Err("Use Channels in Studio.".into());}
    let hub=channels.inner().clone();
    let phase=state.inner().clone();
    tauri::async_runtime::spawn_blocking(move||hub.run(&phase,provider,&action,args.unwrap_or_else(||json!({}))))
        .await.map_err(|_|"The channel task stopped.".to_string())?
}
