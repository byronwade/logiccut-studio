//! OAuth uses the system browser, a single-use PKCE verifier and a loopback
//! listener. Neither the access tokens nor the returned codes reach the UI.
use super::*;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD,Engine};
use sha2::{Digest,Sha256};
use std::{io::{Read,Write},net::{TcpListener,TcpStream},time::Instant};
use uuid::Uuid;

impl Provider {
    fn auth(self)->&'static str{
        match self{
            Self::Twitch=>"https://id.twitch.tv/oauth2/authorize",
            Self::Kick=>"https://id.kick.com/oauth/authorize",
            Self::YouTube=>"https://accounts.google.com/o/oauth2/v2/auth",
            Self::Discord=>""
        }
    }
    fn token(self)->&'static str{
        match self{
            Self::Twitch=>"https://id.twitch.tv/oauth2/token",
            Self::Kick=>"https://id.kick.com/oauth/token",
            Self::YouTube=>"https://oauth2.googleapis.com/token",
            Self::Discord=>""
        }
    }
    pub fn redirect(self)->&'static str{
        match self{
            Self::Twitch=>"http://localhost:38605/twitch",
            Self::Kick=>"http://localhost:38606/kick",
            Self::YouTube=>"http://127.0.0.1:38607/youtube",
            Self::Discord=>""
        }
    }
    pub fn scopes(self,chat:bool,upload:bool,read_keys:bool,manage:bool)->String{
        let mut scopes=vec![];
        match self{
            Self::Twitch=>{
                if manage{scopes.extend(["channel:manage:broadcast","clips:edit"]);}
                if read_keys{scopes.push("channel:read:stream_key");}
                if chat{scopes.extend(["user:read:chat","user:write:chat"]);}
            },
            Self::YouTube=>{
                scopes.push(if manage||read_keys||chat{"https://www.googleapis.com/auth/youtube.force-ssl"}else{"https://www.googleapis.com/auth/youtube.readonly"});
                if upload{scopes.push("https://www.googleapis.com/auth/youtube.upload");}
            },
            Self::Kick=>{
                scopes.push("channel:read");
                if manage{scopes.push("channel:write");}
                if read_keys{scopes.push("streamkey:read");}
                if chat{scopes.extend(["chat:write","events:subscribe"]);}
            }
            Self::Discord=>{}
        }
        scopes.join(" ")
    }
}

fn nonce()->String{format!("{}{}",Uuid::new_v4().simple(),Uuid::new_v4().simple())}
struct Login{
    a:Account,
    verifier:String,
    state:String,
    redirect:Url,
}
impl Login{
    fn new(p:Provider,args:&Value)->Result<Self>{
        let client_id=field(args,"client_id",256)?;
        if !client_id.bytes().all(|v|v.is_ascii_alphanumeric()||b"._-".contains(&v)){return Err("Check the client ID.".into());}
        let secret=if p==Provider::Twitch{String::new()}else{field(args,"client_secret",512)?};
        let flag=|name:&str|args[name].as_bool().unwrap_or(false);
        Ok(Self{
            a:Account{
                p,client_id,secret,chat:flag("chat"),upload:p==Provider::YouTube&&flag("upload"),ingest:flag("ingest"),manage:flag("manage"),
                ..Default::default()
            },
            verifier:nonce(),state:nonce(),
            redirect:Url::parse(p.redirect()).map_err(|_|"That service uses a different sign-in method.")?,
        })
    }
    fn url(&self)->Result<Url>{
        let mut u=Url::parse(self.a.p.auth()).map_err(|_|"This sign-in is unavailable.")?;
        let challenge=URL_SAFE_NO_PAD.encode(Sha256::digest(self.verifier.as_bytes()));
        let a=&self.a;
        u.query_pairs_mut().append_pair("client_id",&a.client_id)
            .append_pair("response_type","code").append_pair("redirect_uri",self.redirect.as_str())
            .append_pair("state",&self.state).append_pair("scope",&a.p.scopes(a.chat,a.upload,a.ingest,a.manage))
            .append_pair("code_challenge_method","S256").append_pair("code_challenge",&challenge);
        if a.p==Provider::YouTube{u.query_pairs_mut().append_pair("access_type","offline").append_pair("prompt","consent select_account");}
        Ok(u)
    }
    fn accept(&self,b:&str)->Option<Result<String>>{
        let mut lines=b.split("\r\n");
        let mut req=lines.next()?.split_ascii_whitespace();
        if req.next()? !="GET"{return None;}
        let target=req.next()?;
        let host=&self.redirect[url::Position::BeforeHost..url::Position::AfterPort];
        let hosts:Vec<_>=lines.filter_map(|s|s.split_once(':')).filter(|(k,_)|k.eq_ignore_ascii_case("host")).collect();
        if hosts.len()!=1||hosts[0].1.trim()!=host||target.split('?').next()?!=self.redirect.path(){return None;}
        let parsed=self.redirect.join(target).ok()?;
        let param=|key:&str|{
            let mut v=parsed.query_pairs().filter(|(k,_)|k==key);
            let (_,first)=v.next()?;
            v.next().is_none().then(||first.into_owned())
        };
        if param("state")?!=self.state{return None;}
        Some(param("code").filter(|s|!s.is_empty()&&s.len()<=4096).ok_or_else(||"Sign-in was declined.".into()))
    }
    fn reader(&self,mut s:TcpStream)->Option<Result<String>>{
        let _=s.set_read_timeout(Some(Duration::from_millis(750)));
        let _=s.set_write_timeout(Some(Duration::from_millis(750)));
        let mut b=[0u8;12_288];
        let mut n=0;
        let deadline=Instant::now()+Duration::from_secs(2);
        while n<b.len()&&Instant::now()<deadline{
            let count=s.read(&mut b[n..]).ok()?;
            if count==0{return None;}
            n+=count;
            if b[..n].windows(4).any(|v|v==b"\r\n\r\n"){break;}
        }
        let result=self.accept(std::str::from_utf8(&b[..n]).ok()?);
        let (status,body)=if result.is_some(){
            ("200 OK","Return to LogicCut Studio to finish connecting. You can close this tab.")
        }else{("400 Bad Request","This is not an active Studio sign-in.")};
        let _=write!(s,"HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'\r\n\r\n{body}",body.len());
        result
    }
    fn finish(mut self,net:&dyn Network,code:&str)->Result<Account>{
        let mut pairs=vec![
            ("client_id",self.a.client_id.as_str()),("code",code),("grant_type","authorization_code"),
            ("code_verifier",self.verifier.as_str()),("redirect_uri",self.redirect.as_str())
        ];
        if !self.a.secret.is_empty(){pairs.push(("client_secret",&self.a.secret));}
        let grant=Request::new("POST",self.a.p.token())?.form(&pairs).execute(net)?;
        self.a.use_grant(&grant)?;
        self.a.identify(net)?;
        Ok(self.a)
    }
}

pub(super) fn connect(p:Provider,args:&Value,r:&Runtime,net:&dyn Network)->Result<Account>{
    if verification(){return Err("Sign-in is off in verification mode.".into());}
    let login=Login::new(p,args)?;
    let listener=TcpListener::bind(("127.0.0.1",login.redirect.port().unwrap())).map_err(|_|"Local sign-in port in use. Close the previous sign-in and retry.")?;
    listener.set_nonblocking(true).map_err(|_|"Couldn’t open the local callback.")?;
    let end=Instant::now()+Duration::from_secs(180);
    let id=r.cancel.load(Ordering::Acquire);
    crate::resources::browser(login.url()?.as_str())?;
    while Instant::now()<end{
        if r.cancel.load(Ordering::Acquire)!=id{return Err("Sign-in cancelled.".into());}
        match listener.accept(){
            Ok((socket,peer)) if peer.ip().is_loopback()=>{
                if let Some(result)=login.reader(socket){
                    let account=login.finish(net,&result?)?;
                    if r.cancel.load(Ordering::Acquire)!=id{return Err("Sign-in cancelled.".into());}
                    return Ok(account);
                }
            }
            Err(e) if e.kind()!=std::io::ErrorKind::WouldBlock=>return Err("The sign-in connection failed.".into()),
            _=>std::thread::sleep(Duration::from_millis(80))
        }
    }
    Err("Sign-in timed out. Connect to try again.".into())
}

impl Account{
    fn use_grant(&mut self,v:&Value)->Result<()>{
        let access=field(v,"access_token",8192)?;
        if let Some(s)=v["refresh_token"].as_str().filter(|s|!s.is_empty()){self.refresh=s.to_string();}
        self.access=access;
        self.expires=now()+v["expires_in"].as_u64().unwrap_or(3600).clamp(1,31_536_000);
        self.validated=0;
        Ok(())
    }
    pub(super) fn renew(&mut self,net:&dyn Network,force:bool)->Result<bool>{
        if self.p==Provider::Discord{return Ok(false);}
        let mut changed=false;
        if self.expires<=now()+120||force{
            if self.refresh.is_empty(){return Err("Reconnect this channel to renew access.".into());}
            let mut pairs=vec![("grant_type","refresh_token"),("client_id",&self.client_id),("refresh_token",&self.refresh)];
            if !self.secret.is_empty(){pairs.push(("client_secret",&self.secret));}
            let v=Request::new("POST",self.p.token())?.form(&pairs).execute(net)?;
            self.use_grant(&v)?;
            changed=true;
        }
        if self.p==Provider::Twitch&&self.validated.saturating_add(3450)<=now(){
            self.validate_twitch(net)?;
            changed=true;
        }
        Ok(changed)
    }
    pub(super) fn validate_twitch(&mut self,net:&dyn Network)->Result<()>{
        let v=Request::new("GET","https://id.twitch.tv/oauth2/validate")?
            .header("authorization",&format!("OAuth {}",self.access)).execute(net)?;
        if v["client_id"]!=self.client_id||!self.id.is_empty()&&v["user_id"]!=self.id{return Err("This sign-in belongs to a different account.".into());}
        self.id=field(&v,"user_id",80)?;
        self.name=field(&v,"login",100)?;
        self.validated=now();
        self.expires=self.expires.min(now()+v["expires_in"].as_u64().unwrap_or(3600).min(31_536_000));
        Ok(())
    }
    pub(super) fn revoke(&self,net:&dyn Network)->Result<()>{
        let token=if self.refresh.is_empty(){&self.access}else{&self.refresh};
        let r=match self.p{
            Provider::Twitch=>Request::new("POST","https://id.twitch.tv/oauth2/revoke")?.form(&[("client_id",&self.client_id),("token",&self.access)]),
            Provider::YouTube=>Request::new("POST","https://oauth2.googleapis.com/revoke")?.form(&[("token",token)]),
            Provider::Kick=>{
                let credentials=base64::engine::general_purpose::STANDARD.encode(format!("{}:{}",self.client_id,self.secret));
                let request=|token:&str,hint:&str|->Result<Request>{
                    Ok(Request::new("POST","https://id.kick.com/oauth/revoke")?
                        .header("authorization",&format!("Basic {credentials}"))
                        .form(&[("token",token),("token_type_hint",hint)]))
                };
                if !self.refresh.is_empty(){request(&self.refresh,"refresh_token")?.execute(net)?;}
                request(&self.access,"access_token")?
            },
            Provider::Discord=>return Ok(())
        };
        r.execute(net).map(|_|())
    }
}

#[cfg(test)]
mod tests{
 use super::*;
 #[test]
 fn callback_is_per_attempt_and_rejects_confused_requests(){
    let kickoff=Login::new(Provider::Twitch,&json!({"client_id":"abc","chat":true})).unwrap();
    let url=kickoff.url().unwrap();
    assert!(url.as_str().contains("code_challenge_method=S256"));
    assert!(url.as_str().contains("user%3Aread%3Achat"));
    assert!(!url.as_str().contains("read%3Astream_key"));
    assert!(!url.as_str().contains(&kickoff.verifier));
    let request=format!("GET /twitch?state={}&code=abc%2Bdef HTTP/1.1\r\nHost: localhost:38605\r\n\r\n",kickoff.state);
    assert_eq!(kickoff.accept(&request).unwrap().unwrap(),"abc+def");
    for b in [request.replace("localhost","outside.example"),request.replace("twitch","kick"),request.replace(&kickoff.state,"invalid"),request.replace("state=","state=1&state=")]{assert!(kickoff.accept(&b).is_none());}
    assert!(Login::new(Provider::Twitch,&json!({"client_id":"abc"})).unwrap().accept(&request).is_none());
 }
}
