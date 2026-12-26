//! Opt-in studio graphics inputs. Plugins only supply data, never executable
//! markup or control commands. Chooser paths and local writer tickets are
//! process-local, and are never part of a scene or an exported plugin.
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener,TcpStream};
use std::path::{Path,PathBuf};
use std::sync::{Arc,Mutex,atomic::{AtomicBool,Ordering}};
use std::time::{Duration};
use studio_app::StudioResult;
use subtle::ConstantTimeEq;
use uuid::Uuid;

const LIMIT:usize=65536;
const BAD:&str="Choose a local text, CSV or JSON file up to 64 KB.";
#[derive(Default)]
pub struct FeedHub(Mutex<BTreeMap<String,Feed>>);
struct Feed{
    name:String,
    data:Arc<Mutex<Snapshot>>,
    stop:Arc<AtomicBool>,
    origin:Option<String>,
    ticket:Option<String>
}
impl Drop for Feed{
    fn drop(&mut self){self.stop.store(true,Ordering::Release);}
}
#[derive(Default)]
struct Snapshot{
    revision:u64,
    value:Value,
    error:Option<String>,
}
impl Snapshot {
    fn replace(&mut self,v:StudioResult<Value>){
        match v{
            Ok(v)=>{if self.value!=v||self.error.is_some(){self.revision+=1;self.value=v;self.error=None;}},
            Err(e)=>{if self.error.as_ref()!=Some(&e){self.error=Some(e);self.revision+=1;}}
        }
    }
}
fn columns(line:&str)->StudioResult<Vec<String>>{
    let mut fields=Vec::new();
    let mut word=String::new();let mut quoted=false;
    let mut it=line.chars().peekable();
    while let Some(c)=it.next(){
        match c{
            '"' if quoted&&it.peek()==Some(&'"')=>{it.next();word.push('"');},
            '"'=>quoted = !quoted,
            ',' if !quoted=>{fields.push(word.trim().to_owned());word.clear();},
            _=>word.push(c)
        }
        if fields.len()>128{return Err("Use up to 128 columns.".into());}
    }
    if quoted{return Err("Close quotes in this row.".into());}
    fields.push(word.trim().to_owned());Ok(fields)
}
fn parse(body:&str,extension:&str)->StudioResult<Value>{
    if body.len()>LIMIT{return Err(BAD.into());}
    let body=body.trim_start_matches('\u{feff}').trim();
    match extension{
        "txt"=>Ok(json!({"text":body})),
        "csv"=>{
            let mut lines=body.lines();
            let head=columns(lines.next().unwrap_or(""))?;
            let values=columns(lines.rfind(|l|!l.trim().is_empty()).ok_or("Include column names and a row of values.")?)?;
            if head.len()!=values.len()||head.iter().any(|f|f.is_empty()){return Err("Match the values to the header row.".into());}
            let mut result=serde_json::Map::new();
            for(k,v)in head.into_iter().zip(values){if result.insert(k,Value::String(v)).is_some(){return Err("Column names need to be unique.".into());}}
            Ok(Value::Object(result))
        },
        "json"=>{
            let v:Value=serde_json::from_str(body).map_err(|_|"Waiting for valid JSON data.")?;
            fn valid(v:&Value,n:u8)->bool{
                if n>8{return false;}
                match v{
                    Value::Object(o)=>o.len()<=128&&o.iter().all(|(k,v)|!k.is_empty()&&k.len()<=128&&valid(v,n+1)),
                    Value::Array(a)=>a.len()<=128&&a.iter().all(|v|valid(v,n+1)),
                    _=>true
                }
            }
            if (!v.is_object()&&!v.is_array())||!valid(&v,0){return Err("Use a JSON object or array with up to 128 fields and 8 levels.".into());}
            Ok(v)
        }
        _=>Err(BAD.into())
    }
}
fn snapshot(path:&Path)->StudioResult<Value>{
    let p=path.canonicalize().map_err(|_|"Waiting for the selected file.")?;
    if path!=p||!p.is_file(){return Err(BAD.into());}
    let ext=p.extension().and_then(|v|v.to_str()).unwrap_or("").to_ascii_lowercase();
    if !matches!(ext.as_str(),"json"|"csv"|"txt"){return Err(BAD.into());}
    let mut s=String::new();
    std::fs::File::open(&p).map_err(|_|BAD)?.take((LIMIT+1)as u64).read_to_string(&mut s).map_err(|_|"Use UTF-8 text.")?;
    parse(&s,&ext)
}
fn accept_data(stream:&mut TcpStream,ticket:&str,store:&Mutex<Snapshot>)->Result<(),u16>{
    let mut input=BufReader::new(stream.take((LIMIT+8192)as u64));
    fn line(r:&mut impl BufRead)->Result<String,u16>{
        let mut line=String::new();
        if r.take(4096).read_line(&mut line).map_err(|_|400u16)?==0||!line.ends_with("\r\n"){return Err(400);}
        line.truncate(line.len()-2);Ok(line)
    }
    if line(&mut input)?!="POST /data HTTP/1.1"{return Err(404);}
    let mut authorized=false;let mut size=None;let mut json_type=false;
    let mut left=8192usize;
    loop{
        let raw=line(&mut input)?;
        if raw.is_empty(){break;}
        left=left.checked_sub(raw.len()+2).ok_or(413u16)?;
        let (key,val)=raw.split_once(':').ok_or(400u16)?;
        let v=val.trim();
        match key.to_ascii_lowercase().as_str(){
            "content-length"=>{if size.is_some(){return Err(400);}size=Some(v.parse::<usize>().map_err(|_|400u16)?);},
            "authorization"=>authorized=bool::from(format!("Bearer {ticket}").as_bytes().ct_eq(v.as_bytes())),
            "content-type"=>json_type=v.split(';').next().is_some_and(|t|t.trim().eq_ignore_ascii_case("application/json")),
            "transfer-encoding"|"origin"=>return Err(403),
            _=>()
        }
    }
    if !authorized{return Err(401);}
    if !json_type{return Err(415);}
    let len=size.ok_or(411u16)?;
    if len>LIMIT{return Err(413);}
    let mut data=vec![0u8;len];input.read_exact(&mut data).map_err(|_|400u16)?;
    let v=parse(std::str::from_utf8(&data).map_err(|_|400u16)?,"json").map_err(|_|422u16)?;
    store.lock().map_err(|_|503u16)?.replace(Ok(v));Ok(())
}
impl Feed {
    fn base(name:String)->Self{
        Self{name,data:Arc::default(),origin:None,ticket:None,stop:Arc::default()}
    }
    fn server()->StudioResult<Self>{
        let mut feed=Self::base("Local plugin".into());
        let socket=TcpListener::bind("127.0.0.1:0").map_err(|_|"The local plugin receiver could not start.")?;
        socket.set_nonblocking(true).map_err(|e|e.to_string())?;
        let addr=socket.local_addr().map_err(|e|e.to_string())?;
        let ticket=Uuid::new_v4().to_string();
        feed.origin=Some(format!("http://{addr}/data"));feed.ticket=Some(ticket.clone());
        let data=feed.data.clone();let stop=feed.stop.clone();
        std::thread::Builder::new().name("overlay-receiver".into()).spawn(move||{
            while !stop.load(Ordering::Acquire){
                let Ok((mut socket,remote))=socket.accept() else{std::thread::sleep(Duration::from_millis(30));continue;};
                if !remote.ip().is_loopback(){continue;}
                let timeout=Some(Duration::from_millis(1000));
                if socket.set_read_timeout(timeout).is_err()||socket.set_write_timeout(timeout).is_err(){continue;}
                let result=accept_data(&mut socket,&ticket,&data);
                let status=match result{Ok(())=>"204 No Content".into(),Err(code)=>format!("{code} Invalid request")};
                let _=write!(socket,"HTTP/1.1 {status}\r\nConnection: close\r\nCache-Control: no-store\r\nContent-Length: 0\r\n\r\n");
            }
        }).map_err(|e|e.to_string())?;
        Ok(feed)
    }
    fn watch(path:PathBuf)->StudioResult<Self>{
        let p=path.canonicalize().map_err(|_|BAD)?;
        #[cfg(windows)]
        if p.to_string_lossy().to_ascii_uppercase().starts_with(r"\\?\UNC\")||path.to_string_lossy().starts_with(r"\\"){return Err(BAD.into());}
        if p.extension()!=path.extension(){return Err(BAD.into());}
        let feed=Self::base(p.file_name().unwrap_or_default().to_string_lossy().into_owned());
        let data=feed.data.clone();let stop=feed.stop.clone();
        let initial=snapshot(&p)?;
        data.lock().unwrap().replace(Ok(initial));
        std::thread::Builder::new().name("overlay-data".into()).spawn(move||{
            let mut previous=None;
            while !stop.load(Ordering::Acquire){
                let identity=std::fs::metadata(&p).ok().and_then(|m|m.modified().ok().map(|v|(v,m.len())));
                if identity.is_none()||identity!=previous{
                    let next=snapshot(&p);
                    previous=if next.is_ok(){identity}else{None};
                    if let Ok(mut x)=data.lock(){x.replace(next);}
                }
                std::thread::sleep(Duration::from_millis(400));
            }
        }).map_err(|e|e.to_string())?;
        Ok(feed)
    }
}
impl FeedHub{
    fn insert(&self,feed:Feed)->StudioResult<Value>{
        let mut list=self.0.lock().map_err(|_|"Live data unavailable.")?;
        if list.len()>=12{return Err("Close an unused data source first.".into());}
        let key=Uuid::new_v4().to_string();
        let v=json!({"id":key,"name":feed.name,"address":feed.origin,"ticket":feed.ticket});
        list.insert(key,feed);Ok(v)
    }
    fn samples(&self,revisions:Value)->StudioResult<Value>{
        let list=self.0.lock().map_err(|_|"Live data unavailable.")?;
        let mut result=json!({});
        for (id,feed) in list.iter(){
            let Ok(v)=feed.data.lock()else{continue;};
            if revisions[id].as_u64()!=Some(v.revision){
                result[id]=json!({"id":id,"name":feed.name,"revision":v.revision,"value":v.value,"error":v.error});
            }
        }
        Ok(result)
    }
}
#[tauri::command]
pub async fn studio_data_channel(
  window:tauri::Window,hub:tauri::State<'_,FeedHub>,action:String,channel:Option<String>,revisions:Option<Value>
)->StudioResult<Value>{
    if window.label()!="main"{return Err("Manage data sources in the main studio.".into());}
    match action.as_str(){
        "listen"=>hub.insert(Feed::server()?),
        "choose"=>{
            #[cfg(windows)]{
                let owner=window.hwnd().map_err(|e|e.to_string())?.0 as usize;
                let path=tauri::async_runtime::spawn_blocking(move||crate::media_picker::choose_document(owner,"Live overlay data","Text or structured data\0*.txt;*.json;*.csv\0\0"))
                    .await.map_err(|e|e.to_string())??;
                match path{Some(p)=>hub.insert(Feed::watch(p.into())?),None=>Ok(Value::Null)}
            }
            #[cfg(not(windows))]{Err("File monitoring requires Windows.".into())}
        }
        "samples"=>hub.samples(revisions.unwrap_or(Value::Null)),
        "close"=>{
            let id=channel.ok_or("Choose a data source.")?;
            hub.0.lock().map_err(|_|"Live data unavailable.")?.remove(&id);
            Ok(Value::Null)
        }
        _=>Err("Unknown data action.".into())
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn fields_from_file(){
        let folder=tempfile::tempdir().unwrap();
        let p=folder.path().join("scores.csv");
        std::fs::write(&p,"Home,Away,Text\n1,2,Hello\n9,3,\"Last, score\"").unwrap();
        let hub=FeedHub::default();
        let f=hub.insert(Feed::watch(p.clone()).unwrap()).unwrap();let id=f["id"].as_str().unwrap();
        let s=hub.samples(Value::Null).unwrap();
        assert_eq!(s[id]["value"],json!({"Home":"9","Away":"3","Text":"Last, score"}));
        let mut revisions=json!({});revisions[id]=s[id]["revision"].clone();
        assert_eq!(hub.samples(revisions).unwrap(),json!({}));
        std::fs::write(&p,"Home,Away,Text\n10,3,Overtime").unwrap();
        for _ in 0..30{
            if hub.samples(Value::Null).unwrap()[id]["value"]["Home"]=="10"{return;}
            std::thread::sleep(Duration::from_millis(55));
        }
        panic!("No data update");
    }
    #[test]
    fn input_is_bounded(){
        assert!(parse(&"a".repeat(LIMIT+1),"txt").is_err());
        assert!(parse(&"[".repeat(32768),"json").is_err());
        assert!(parse("a,a\n1,2","csv").is_err());
        assert!(parse(r#"{"v":6}"#,"json").is_ok());
    }
    #[test]
    fn loopback_writer_has_no_control_surface(){
        let feed=Feed::server().unwrap();let addr=feed.origin.as_ref().unwrap().trim_start_matches("http://").trim_end_matches("/data");
        for (key,expected) in [("invalid","401"),(feed.ticket.as_deref().unwrap(),"204")]{
            let mut socket=TcpStream::connect(addr).unwrap();
            socket.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
            write!(socket,"POST /data HTTP/1.1\r\nAuthorization: Bearer {key}\r\nContent-Type: application/json\r\nContent-Length: 7\r\n\r\n{{\"v\":6}}").unwrap();
            let mut answer=String::new();socket.read_to_string(&mut answer).unwrap();
            assert!(answer.starts_with(&format!("HTTP/1.1 {expected}")));
            if expected=="401"{assert_eq!(feed.data.lock().unwrap().revision,0);}
        }
        assert_eq!(feed.data.lock().unwrap().value["v"],6);
    }
}
