//! Kick sends chat over HTTPS webhooks. An operator-managed HTTPS endpoint
//! forwards the original signed request to this opt-in loopback listener.
//! Studio never opens a public port or creates a tunnel.
use super::*;
use base64::{engine::general_purpose::STANDARD,Engine};
use ring::signature::{UnparsedPublicKey,RSA_PKCS1_2048_8192_SHA256};
use spki::{SubjectPublicKeyInfoOwned,der::DecodePem};
use std::{io::{Read,Write},net::{TcpListener,TcpStream},time::Instant};

pub(super) const SINK:&str="http://127.0.0.1:38608/kick/events";
fn key(net:&dyn Network)->Result<Vec<u8>>{
    let v=Request::new("GET","https://api.kick.com/public/v1/public-key")?.execute(net)?;
    let pem=v["data"]["public_key"].as_str().ok_or("Kick did not provide a signing key.")?;
    let info=SubjectPublicKeyInfoOwned::from_pem(pem).map_err(|_|"Unexpected Kick signing key.")?;
    info.subject_public_key.as_bytes().map(|b|b.to_vec()).ok_or_else(||"Invalid Kick signing key.".into())
}
type Headers=BTreeMap<String,String>;
fn incoming(input:&mut TcpStream)->Option<(Headers,Vec<u8>)>{
    input.set_read_timeout(Some(Duration::from_millis(500))).ok()?;
    let start=Instant::now();
    let mut data=vec![];
    let mut packet=[0;4096];
    loop{
        if start.elapsed()>Duration::from_secs(3)||data.len()>81_920{return None;}
        let n=input.read(&mut packet).ok()?;
        if n==0{return None;}
        data.extend_from_slice(&packet[..n]);
        let Some(i)=data.windows(4).position(|w|w==b"\r\n\r\n")else{if data.len()>16_384{return None;}continue;};
        if i>16_384{return None;}
        let mut lines=std::str::from_utf8(&data[..i]).ok()?.split("\r\n");
        if !matches!(lines.next()?, "POST /kick/events HTTP/1.1"|"POST /kick/events HTTP/1.0"){return None;}
        let mut h=Headers::new();
        for line in lines{
            let(k,v)=line.split_once(':')?;
            if h.insert(k.to_ascii_lowercase(),v.trim().to_string()).is_some(){return None;}
        }
        if h.contains_key("transfer-encoding"){return None;}
        let bytes=h.get("content-length")?.parse::<usize>().ok()?;
        if !(1..=65_536).contains(&bytes)||data.len()>i+4+bytes{return None;}
        if data.len()==i+4+bytes{return Some((h,data.split_off(i+4)));}
    }
}
fn verified(h:&Headers,body:&[u8],public_key:&[u8],account:&str)->Option<Value>{
    if h.get("kick-event-type")?!="chat.message.sent"||h.get("kick-event-version")?!="1"{return None;}
    let stamp=h.get("kick-event-message-timestamp")?;
    let issued=chrono::DateTime::parse_from_rfc3339(stamp).ok()?.timestamp();
    if issued.abs_diff(now() as i64)>300{return None;}
    let id=h.get("kick-event-message-id")?;
    if id.is_empty()||id.len()>128||!id.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-'){return None;}
    let sig=STANDARD.decode(h.get("kick-event-signature")?).ok()?;
    let mut message=format!("{id}.{stamp}.").into_bytes();
    message.extend_from_slice(body);
    UnparsedPublicKey::new(&RSA_PKCS1_2048_8192_SHA256,public_key).verify(&message,&sig).ok()?;
    let event:Value=serde_json::from_slice(body).ok()?;
    if event["broadcaster"]["user_id"].as_u64()?.to_string()!=account{return None;}
    Some(event)
}
pub(super) fn listen(r:&mut chat::Reader)->Result<()>{
    let listener=TcpListener::bind("127.0.0.1:38608").map_err(|_|"Kick’s local webhook port is busy.")?;
    listener.set_nonblocking(true).map_err(|_|"Could not start Kick chat.")?;
    let mut public=key(&*r.net)?;
    let mut checked=Instant::now();
    r.label("Listening for signed Kick events");
    while r.running(){
        if checked.elapsed()>Duration::from_secs(3600){public=key(&*r.net)?;checked=Instant::now();}
        match listener.accept(){
            Ok((mut s,ip)) if ip.ip().is_loopback()=>{
                let _=s.set_write_timeout(Some(Duration::from_millis(500)));
                let valid=incoming(&mut s).and_then(|(h,b)|{
                    let mut v=verified(&h,&b,&public,&r.account.id);
                    if v.is_none()&&checked.elapsed()>=Duration::from_secs(90){
                        checked=Instant::now();
                        if let Ok(next)=key(&*r.net){
                            public=next;
                            v=verified(&h,&b,&public,&r.account.id);
                        }
                    }
                    v
                });
                let status=if let Some(event)=valid{
                    r.feed(|f|f.push(str_prop(&event,"message_id"),str_prop(&event["sender"],"username"),str_prop(&event,"content")));
                    "204 No Content"
                }else{"400 Bad Request"};
                let _=write!(s,"HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n");
            }
            Err(e)if e.kind()!=std::io::ErrorKind::WouldBlock=>return Err("Kick event receiver stopped.".into()),
            _=>std::thread::sleep(Duration::from_millis(30))
        }
    }
    Ok(())
}
impl Account{
    pub(super) fn kick_subscription(&mut self,net:&dyn Network,start:bool)->Result<Value>{
        if self.p!=Provider::Kick||!self.chat{return Err("Connect Kick with chat permissions.".into());}
        if start{
            if !self.subscription.is_empty(){return Err("A Kick subscription is already saved.".into());}
            let v=self.req("POST","v1/events/subscriptions")?.json(json!({"method":"webhook","events":[{"name":"chat.message.sent","version":1}]})).execute(net)?;
            self.subscription=field(&v["data"][0],"subscription_id",128).map_err(|_|"Check your app’s webhook URL and existing subscriptions in Kick.")?;
        }else{
            if self.subscription.is_empty(){return Err("There is no Studio subscription to remove.".into());}
            self.req("DELETE","v1/events/subscriptions")?.args(&[("id",&self.subscription)]).execute(net)?;
            self.subscription.clear();
        }
        Ok(json!({"subscribed":start}))
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn drop_unverified_or_replayed_events(){
        let h=Headers::from([("kick-event-message-id".into(),"id1".into()),("kick-event-message-timestamp".into(),chrono::Utc::now().to_rfc3339()),("kick-event-signature".into(),"QUJD".into()),("kick-event-type".into(),"chat.message.sent".into()),("kick-event-version".into(),"1".into())]);
        assert!(verified(&h,b"{}",&[],"1").is_none());
        let mut stale=h;
        stale.insert("kick-event-message-timestamp".into(),"2020-01-01T10:00:00Z".into());
        assert!(verified(&stale,b"{}",&[],"1").is_none());
    }
}
