//! All credentials stay in this process. Only compiled-in HTTPS origins are
//! reachable. Never put a provider response, query or exception in a UI error.
use super::*;
use reqwest::blocking::Client;
use std::sync::OnceLock;
use std::io::Read;

pub(super) struct Request {
    pub method: &'static str,
    pub url: Url,
    pub headers: BTreeMap<String,String>,
    pub body: Vec<u8>,
    pub timeout: u64,
}

pub(super) struct Response{
    pub status:u16,
    pub json:Value,
    pub location:String,
    pub range:String,
    pub delay:Option<u64>,
}
impl Response{
    pub fn checked(self)->Result<Value>{
        match self.status {
            200..=299=>Ok(self.json),
            401=>Err("The connection expired. Reconnect the channel.".into()),
            403=>Err("The service declined this action. Check permissions, channel eligibility and available quota.".into()),
            404=>Err("That channel, broadcast or message is no longer available.".into()),
            409=>Err("This changed on the service. Refresh the channel and try again.".into()),
            429=>Err("The service is limiting requests. Wait before trying again.".into()),
            500..=599=>Err("The service is temporarily unavailable.".into()),
            _=>Err(format!("The service declined the request ({}). Check the channel and details.",self.status)),
        }
    }
}
pub(super) trait Network:Send+Sync{
    fn send(&self,r:Request)->Result<Response>;
}
#[derive(Default)]
pub(super) struct Remote(OnceLock<Client>);
fn client()->Result<Client>{
    Client::builder().https_only(true)
        .redirect(reqwest::redirect::Policy::none()).connect_timeout(Duration::from_secs(7))
        .timeout(Duration::from_secs(16))
        .user_agent(concat!("LogicCut-Studio/",env!("CARGO_PKG_VERSION")))
        .build().map_err(|_|"The secure connection could not start.".into())
}
pub(super) fn allowed(u:&Url)->bool{
    u.scheme()=="https" && u.port().is_none() && u.username().is_empty() && u.password().is_none() && u.fragment().is_none() &&
        matches!(u.host_str(),Some("id.twitch.tv"|"api.twitch.tv"|"id.kick.com"|"api.kick.com"|"oauth2.googleapis.com"|"www.googleapis.com"|"youtube.googleapis.com"|"discord.com"))
}
impl Network for Remote{
    fn send(&self,r:Request)->Result<Response>{
        if !allowed(&r.url) {return Err("Unknown channel service.".into());}
        if std::env::args().any(|s|s=="--verify-ui"||s=="--serve-ui"){
            return Err("Network actions are off in verification mode.".into());
        }
        if self.0.get().is_none(){let _=self.0.set(client()?);}
        let method=reqwest::Method::from_bytes(r.method.as_bytes()).map_err(|_|"Invalid channel request.")?;
        let mut req=self.0.get().unwrap().request(method,r.url).timeout(Duration::from_secs(r.timeout));
        for(k,v)in r.headers{req=req.header(k,v);}
        if r.method!="GET"{req=req.body(r.body);}
        let v=req.send().map_err(|_|"Couldn’t reach the channel service. Check the connection and refresh before repeating an action.")?;
        let header=|k:&str|v.headers().get(k).and_then(|v|v.to_str().ok()).unwrap_or_default().to_owned();
        let status=v.status().as_u16();
        let location=header("location");
        let range=header("range");
        let delay=header("retry-after").parse::<u64>().ok();
        let mut bytes=Vec::new();
        v.take(4_194_305).read_to_end(&mut bytes).map_err(|_|"Couldn’t read the channel response.")?;
        if bytes.len()>4_194_304{return Err("Channel response exceeds the size limit.".into());}
        let json=if bytes.is_empty(){Value::Null}else{
            match serde_json::from_slice(&bytes){
                Ok(v)=>v,
                Err(_) if !(200..300).contains(&status)=>Value::Null,
                Err(_)=>return Err("Unexpected response from the channel service.".into())
            }
        };
        Ok(Response{status,json,location,range,delay})
    }
}
impl Request{
    pub fn new(method:&'static str,url:&str)->Result<Self>{
        let url=Url::parse(url).map_err(|_|"Invalid service address.")?;
        if !allowed(&url){return Err("Use a supported channel service.".into());}
        Ok(Self{method,url,headers:BTreeMap::new(),body:vec![],timeout:16})
    }
    pub fn header(mut self,key:&str,v:&str)->Self{
        self.headers.insert(key.into(),v.into());self
    }
    pub fn args(mut self,list:&[(&str,&str)])->Self{
        self.url.query_pairs_mut().extend_pairs(list.iter().copied());self
    }
    pub fn form(mut self,list:&[(&str,&str)])->Self{
        self.body=url::form_urlencoded::Serializer::new(String::new()).extend_pairs(list.iter().copied()).finish().into_bytes();
        self.header("content-type","application/x-www-form-urlencoded")
    }
    pub fn json(mut self,value:Value)->Self{
        self.body=value.to_string().into_bytes();self.header("content-type","application/json")
    }
    pub fn execute(self,client:&dyn Network)->Result<Value>{client.send(self)?.checked()}
}
