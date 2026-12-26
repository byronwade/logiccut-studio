//! YouTube resumable uploads. Store only the encrypted session capability,
//! media identity and reviewed metadata. Never queue a resume on startup.
use super::*;
use std::io::{Read,Seek,SeekFrom};
use sha2::{Digest,Sha256};
use std::fs::{File,OpenOptions};

const CHUNK:u64=8*1024*1024;
#[derive(Serialize,Deserialize)]
struct Session{
    location:String,account:String,path:String,mime:String,size:u64,metadata:Value,
    identity:String,created:u64,notify:bool,
}
impl Session{
    fn summary(&self)->Value{
        json!({"file":Path::new(&self.path).file_name().and_then(|v|v.to_str()),"size":self.size,
            "title":self.metadata["snippet"]["title"],"privacy":self.metadata["status"]["privacyStatus"],"notify":self.notify})
    }
}
fn saved(root:&Path)->PathBuf{crate::artifact_dir(root).join("youtube-transfer.dat")}
pub(super) fn forget(root:&Path)->Result<()>{
    clear(&saved(root))
}
pub(super) fn summary(root:&Path,a:&Account)->Option<Value>{
    let s=read::<Session>(&saved(root)).ok().flatten()?;
    (s.account==a.id&&a.p==Provider::YouTube).then(||s.summary())
}
fn open_file(path:&str,root:&Path)->Result<(File,String,u64,String)>{
    crate::security::validate_paths(&json!({"file":path}),root)?;
    let ext=Path::new(path).extension().and_then(|x|x.to_str()).unwrap_or("").to_ascii_lowercase();
    let mime=match ext.as_str(){
        "mp4"=>"video/mp4","webm"=>"video/webm","mov"=>"video/quicktime","avi"=>"video/x-msvideo","mkv"=>"video/x-matroska",
        _=>return Err("Choose an exported MP4, MOV, AVI, MKV or WebM.".into())
    };
    let mut opts=OpenOptions::new();
    opts.read(true);
    #[cfg(windows)]
    {use std::os::windows::fs::OpenOptionsExt;opts.share_mode(1);}
    let file=opts.open(path).map_err(|_|"Finish recording or exporting before uploading this file.")?;
    let metadata=file.metadata().map_err(|_|"Couldn’t read this video.")?;
    let size=metadata.len();
    if !metadata.is_file()||size==0||size>256*1024*1024*1024{return Err("Choose a finished video up to 256 GiB.".into());}
    let modified=metadata.modified().ok().and_then(|m|m.duration_since(std::time::UNIX_EPOCH).ok()).map(|d|d.as_nanos()).ok_or("Check the media modification date.")?;
    Ok((file,mime.into(),size,modified.to_string()))
}
fn fingerprint(file:&mut File,size:u64,modified:&str)->Result<String>{
    let mut hash=Sha256::new();
    hash.update(modified.as_bytes());
    hash.update(size.to_le_bytes());
    let mut bytes=vec![0;size.min(65_536) as usize];
    for offset in [0,size/2,size.saturating_sub(bytes.len() as u64)]{
        file.seek(SeekFrom::Start(offset)).map_err(|_|"Cannot seek in this video.")?;
        let len=(size-offset).min(bytes.len() as u64) as usize;
        file.read_exact(&mut bytes[..len]).map_err(|_|"Cannot read this video.")?;
        hash.update(&bytes[..len]);
    }
    Ok(format!("{:x}",hash.finalize()))
}
fn location(url:&str)->Result<Url>{
    let u=Url::parse(url).map_err(|_|"YouTube did not return an upload session.")?;
    if !http::allowed(&u)||!matches!(u.host_str(),Some("www.googleapis.com"|"youtube.googleapis.com"))||
        u.path()!="/upload/youtube/v3/videos"||!u.query_pairs().any(|(key,value)|key=="upload_id"&&!value.is_empty()){
        return Err("YouTube returned an unexpected upload location.".into());
    }
    Ok(u)
}
fn reset(offset:&str,size:u64)->Result<u64>{
    if offset.is_empty(){return Ok(0);}
    offset.strip_prefix("bytes=0-").and_then(|v|v.parse::<u64>().ok()).and_then(|v|v.checked_add(1)).filter(|&n|n<=size)
        .ok_or_else(||"YouTube did not confirm a valid upload position.".into())
}

pub(super) fn run(net:&dyn Network,root:&Path,a:&mut Account,args:&Value,rt:&Runtime,resume:bool)->Result<Value>{
    if a.p!=Provider::YouTube||!a.upload{return Err("Reconnect YouTube with video uploads enabled.".into());}
    let receipt=saved(root);
    let stop=rt.cancel.load(Ordering::Acquire);
    let existing=read::<Session>(&receipt)?;
    if !resume&&existing.is_some(){return Err("Resume or forget the previous upload first.".into());}
    if resume&&existing.is_none(){return Err("No saved upload to resume.".into());}
    let path=if let Some(s)=&existing{
        if s.account!=a.id{return Err("Choose the same YouTube channel to resume.".into());}
        s.path.clone()
    }else{field(args,"file",2048)?};
    let (mut file,mime,size,modified)=open_file(&path,root)?;
    let identity=fingerprint(&mut file,size,&modified)?;
    let s=if let Some(previous)=existing{
        if size!=previous.size||previous.identity!=identity||previous.mime!=mime{return Err("The media has changed. Start a new upload.".into());}
        previous
    }else{
        let metadata=youtube::metadata(args,false)?;
        let notify=args["notify"]==true;
        let post=Request::new("POST","https://www.googleapis.com/upload/youtube/v3/videos")?
            .args(&[("uploadType","resumable"),("part","snippet,status"),("notifySubscribers",if notify{"true"}else{"false"})])
            .header("authorization",&format!("Bearer {}",a.access))
            .header("x-upload-content-length",&size.to_string()).header("x-upload-content-type",&mime)
            .json(metadata.clone());
        let res=net.send(post)?;
        let url=res.location.clone();
        res.checked()?;
        location(&url)?;
        let s=Session{location:url,account:a.id.clone(),size,metadata,path,mime,identity,created:now(),notify};
        store(&receipt,&s)?;
        s
    };
    let u=location(&s.location)?;
    let mut offset=0;
    let mut probe=resume;
    let mut retried=false;
    loop{
        *rt.progress.lock().unwrap()=json!({"active":true,"bytes":offset,"total":size,"title":s.metadata["snippet"]["title"]});
        if rt.cancel.load(Ordering::Acquire)!=stop{return Ok(json!({"paused":true}));}
        if a.expires<=now()+120||retried{
            let _guard=rt.io.lock().unwrap();
            let mut updated=super::saved(root,a.p)?;
            if updated.session!=a.session{return Err("The upload channel changed.".into());}
            if updated.renew(net,retried&&a.access==updated.access)?{updated.save(root)?;}
            *a=updated;
        }
        let mut req=Request::new("PUT",u.as_str())?.header("authorization",&format!("Bearer {}",a.access));
        req.timeout=180;
        let end=if probe{
            req=req.header("content-range",&format!("bytes */{size}")).header("content-length","0");
            size
        }else{
            let end=size.min(offset+CHUNK);
            if end==offset{return Err("Check upload processing in YouTube Studio.".into());}
            req=req.header("content-type",&s.mime).header("content-range",&format!("bytes {offset}-{}/{size}",end-1));
            req.body.resize((end-offset) as usize,0);
            file.seek(SeekFrom::Start(offset)).and_then(|_|file.read_exact(&mut req.body)).map_err(|_|"The media is no longer readable.")?;
            end
        };
        if rt.cancel.load(Ordering::Acquire)!=stop{return Ok(json!({"paused":true}));}
        let r=net.send(req)?;
        match r.status {
            200|201=>{
                let video=field(&r.json,"id",120)?;
                forget(root)?;
                return Ok(json!({"video":video,"received":true,"privacy":r.json["status"]["privacyStatus"]}));
            }
            308=>{
                let next=reset(&r.range,size)?;
                if next>end||!probe&&next<=offset{return Err("Upload paused. YouTube did not confirm the next part.".into());}
                offset=next;
                probe=false;
                retried=false;
                if let Some(delay)=r.delay{
                    if delay>20{return Err("YouTube requested a pause. Resume later.".into());}
                    for _ in 0..delay*4{
                        if rt.cancel.load(Ordering::Acquire)!=stop{return Ok(json!({"paused":true}));}
                        std::thread::sleep(Duration::from_millis(250));
                    }
                }
            }
            401 if !retried=>{retried=true;probe=true;}
            404|410=>return Err("The upload session expired. Check YouTube Studio before starting again.".into()),
            _=>{r.checked()?;return Err("Check the upload in YouTube Studio before continuing.".into());}
        }
    }
}

#[cfg(test)]
mod tests{
 use super::*;
 #[test]
 fn resume_accepts_only_approved_locations_and_ranges(){
    assert!(location("https://www.googleapis.com/upload/youtube/v3/videos?upload_id=1").is_ok());
    for bad in ["https://www.googleapis.com.evil.test/upload/youtube/v3/videos?upload_id=abc","http://www.googleapis.com/upload/youtube/v3/videos?upload_id=2","https://discord.com/upload/youtube/v3/videos?upload_id=2","https://www.googleapis.com/upload/other?upload_id=3"]{assert!(location(bad).is_err());}
    assert_eq!(reset("bytes=0-31",32).unwrap(),32);
    assert!(reset("bytes=0-32",32).is_err());
    assert!(reset("bytes=100-120",200).is_err());
 }
}
