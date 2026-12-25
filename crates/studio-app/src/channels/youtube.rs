//! The encoder never transitions a broadcast with a provider API call.
//! Creating or selecting a broadcast is separate from adding an output.
use super::*;

pub(super) fn metadata(args:&Value,live:bool)->Result<Value>{
    let title=field(args,"title",100)?;
    let description=args["description"].as_str().unwrap_or_default();
    let privacy=field(args,"privacy",10)?;
    let kids=args["kids"].as_bool().ok_or("Choose whether this is made for kids.")?;
    if !matches!(privacy.as_str(),"public"|"unlisted"|"private"){return Err("Select a YouTube visibility.".into());}
    if description.len()>5000||description.contains(['<','>'])||title.contains(['<','>']){
        return Err("Use up to 5,000 bytes for the description and remove any angle brackets.".into());
    }
    let mut meta=json!({"snippet":{"title":title,"description":description},"status":{"privacyStatus":privacy,"selfDeclaredMadeForKids":kids}});
    if live{
        let time=field(args,"scheduled",50)?;
        let start=chrono::DateTime::parse_from_rfc3339(&time).map_err(|_|"Check the broadcast date.")?;
        if start.timestamp()<=now() as i64{return Err("Schedule the broadcast for a future time.".into());}
        meta["snippet"]["scheduledStartTime"]=json!(time);
        meta["contentDetails"]=json!({
            "enableAutoStart":args["automatic"]==true,
            "enableAutoStop":args["automatic"]==true,
            "monitorStream":{"enableMonitorStream":false}
        });
    }else{
        let synthetic=args["synthetic"].as_bool().ok_or("Choose the altered content disclosure.")?;
        meta["status"]["containsSyntheticMedia"]=json!(synthetic);
        let category=args["category"].as_str().unwrap_or_default();
        if !category.is_empty(){
            if category.len()>5||!category.bytes().all(|b|b.is_ascii_digit()){return Err("Check the YouTube category.".into());}
            meta["snippet"]["categoryId"]=json!(category);
        }
    }
    Ok(meta)
}
fn overview(v:&Value)->Value{
    let s=&v["snippet"];
    let b=&v["contentDetails"];
    json!({"id":v["id"],"title":s["title"],"starts":s["scheduledStartTime"],
        "privacy":v["status"]["privacyStatus"],"state":v["status"]["lifeCycleStatus"],
        "chat":s["liveChatId"].is_string(),"bound":b["boundStreamId"].is_string(),"automatic":b["enableAutoStart"]==true})
}
impl Account{
    fn youtube(&self)->Result<()>{
        if self.p!=Provider::YouTube{return Err("Choose a YouTube channel.".into());}
        Ok(())
    }
    fn get_broadcast(&self,net:&dyn Network,id:&str)->Result<Value>{
        self.youtube()?;
        let v=self.req("GET","liveBroadcasts")?.args(&[("part","id,snippet,status,contentDetails"),("id",id)]).execute(net)?;
        let b=&v["items"][0];
        if b["id"]!=id||b["snippet"]["channelId"]!=self.id{return Err("Choose one of this channel’s broadcasts.".into());}
        Ok(b.clone())
    }
    pub(super) fn broadcasts(&self,net:&dyn Network)->Result<Value>{
        self.youtube()?;
        let mut list=vec![];
        for status in ["active","upcoming"]{
            let v=self.req("GET","liveBroadcasts")?.args(&[("part","id,snippet,status,contentDetails"),("broadcastType","all"),("broadcastStatus",status),("maxResults","50")]).execute(net)?;
            for b in v["items"].as_array().into_iter().flatten().filter(|b|b["snippet"]["channelId"]==self.id){
                list.push(overview(b));
            }
        }
        Ok(Value::Array(list))
    }
    pub(super) fn yt_stream(&self,net:&dyn Network)->Result<Value>{
        self.youtube()?;
        if self.stream.is_empty(){return Err("Select a YouTube broadcast with a bound stream first.".into());}
        let b=self.get_broadcast(net,&self.broadcast)?;
        if b["contentDetails"]["boundStreamId"]!=self.stream{return Err("This broadcast’s stream changed. Select it again before continuing.".into());}
        if b["status"]["lifeCycleStatus"]=="complete"{return Err("This broadcast ended. Select another one.".into());}
        let v=self.req("GET","liveStreams")?.args(&[("part","id,snippet,cdn,status"),("id",&self.stream)]).execute(net)?;
        let s=&v["items"][0];
        if s["id"]!=self.stream||s["snippet"]["channelId"]!=self.id{return Err("That stream does not belong to the selected channel.".into());}
        Ok(s.clone())
    }
    pub(super) fn broadcast_info(&self,net:&dyn Network)->Result<Value>{
        if self.broadcast.is_empty(){return Ok(json!({"select":true}));}
        let b=self.get_broadcast(net,&self.broadcast)?;
        let mut result=overview(&b);
        result["live"]=json!(b["status"]["lifeCycleStatus"]=="live");
        if !self.stream.is_empty()&&b["contentDetails"]["boundStreamId"]==self.stream{
            let v=self.req("GET","liveStreams")?.args(&[("part","status"),("id",&self.stream)]).execute(net)?;
            let s=&v["items"][0]["status"];
            result["encoder"]=s["streamStatus"].clone();
            result["health"]=s["healthStatus"]["status"].clone();
        }
        Ok(result)
    }
    fn select(&mut self,v:&Value)->Result<Value>{
        self.broadcast=field(v,"id",256)?;
        self.live_chat=v["snippet"]["liveChatId"].as_str().unwrap_or_default().to_string();
        self.stream=v["contentDetails"]["boundStreamId"].as_str().unwrap_or_default().to_string();
        Ok(overview(v))
    }
    pub(super) fn choose(&mut self,net:&dyn Network,args:&Value)->Result<Value>{
        let b=self.get_broadcast(net,&field(args,"id",256)?)?;
        self.select(&b)
    }
    pub(super) fn create_broadcast(&mut self,net:&dyn Network,args:&Value)->Result<Value>{
        self.youtube()?;
        if !self.manage{return Err("Allow channel controls when connecting YouTube.".into());}
        let meta=metadata(args,true)?;
        let title=meta["snippet"]["title"].clone();
        let b=self.req("POST","liveBroadcasts")?.args(&[("part","id,snippet,status,contentDetails")]).json(meta).execute(net)?;
        if b["snippet"]["channelId"]!=self.id{return Err("Check the new broadcast in YouTube Studio before trying again.".into());}
        let id=field(&b,"id",256)?;
        self.select(&b)?;
        let follow=||->Result<Value>{
            let s=self.req("POST","liveStreams")?.args(&[("part","id,snippet,cdn,contentDetails")]).json(json!({
                "snippet":{"title":title},"cdn":{"frameRate":"variable","ingestionType":"rtmp","resolution":"variable"},"contentDetails":{"isReusable":false}
            })).execute(net)?;
            let stream=field(&s,"id",256)?;
            self.req("POST","liveBroadcasts/bind")?.args(&[("id",&id),("streamId",&stream),("part","id,snippet,status,contentDetails")]).execute(net)
        };
        match follow(){
            Ok(v) if v["id"]==id&&v["contentDetails"]["boundStreamId"].is_string()=>self.select(&v),
            _=>Ok(json!({"id":id,"warning":"The broadcast was created. Check its stream settings in YouTube Studio before adding a destination."}))
        }
    }
}
