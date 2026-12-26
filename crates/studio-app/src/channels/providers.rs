use super::*;
const TW:&str="https://api.twitch.tv/helix";
const KICK:&str="https://api.kick.com/public";
const YT:&str="https://www.googleapis.com/youtube/v3";
pub(super) const TW_RTMPS:&str="rtmps://ingest.global-contribute.live-video.net:443/app";
pub(super) const KICK_RTMPS:&str="rtmps://fa723fc1b171.global-contribute.live-video.net:443/app";
pub(super) const YT_RTMPS:&str="rtmps://a.rtmps.youtube.com:443/live2";

fn kick_channel(v:&Value)->Result<&Value>{
    v["data"].as_array().and_then(|items|items.first()).ok_or_else(||"Kick did not return your channel.".into())
}
fn numeric_id(v:&Value)->Result<String>{
    let s=if v.is_string(){v.as_str().unwrap_or_default().into()}else{v.to_string()};
    s.parse::<u64>().ok().filter(|&n|n>0).map(|n|n.to_string()).ok_or_else(||"Missing channel number.".into())
}

impl Account{
    pub(super) fn req(&self,method:&'static str,path:&str)->Result<Request>{
        let base=match self.p{
            Provider::Kick=>KICK,
            Provider::Twitch=>TW,
            Provider::YouTube=>YT,
            _=>return Err("Unsupported channel.".into())
        };
        let mut r=Request::new(method,&format!("{base}/{path}"))?.header("authorization",&format!("Bearer {}",self.access));
        if self.p==Provider::Twitch{r=r.header("client-id",&self.client_id);}
        Ok(r)
    }
    pub(super) fn identify(&mut self,net:&dyn Network)->Result<()>{
        match self.p{
            Provider::Twitch=>return self.validate_twitch(net),
            Provider::YouTube=>{
                let v=self.req("GET","channels")?.args(&[("mine","true"),("part","snippet")]).execute(net)?;
                let channel=&v["items"][0];
                self.id=field(channel,"id",120)?;
                self.name=field(&channel["snippet"],"title",160)?;
            }
            Provider::Kick=>{
                let v=self.req("GET","v1/channels")?.execute(net)?;
                let s=kick_channel(&v)?;
                self.id=numeric_id(&s["broadcaster_user_id"])?;
                self.name=field(s,"slug",120)?;
            }
            Provider::Discord=>return Err("Choose a Discord webhook.".into()),
        }
        Ok(())
    }
    pub(super) fn info(&self,net:&dyn Network)->Result<Value>{
        match self.p{
            Provider::Twitch=>{
                let meta=self.req("GET","channels")?.args(&[("broadcaster_id",&self.id)]).execute(net)?;
                let m=&meta["data"][0];
                if m["broadcaster_id"]!=self.id{return Err("Could not verify the Twitch channel.".into());}
                let stats=self.req("GET","streams")?.args(&[("user_id",&self.id)]).execute(net)?;
                let s=&stats["data"][0];
                Ok(json!({"title":m["title"],"category":m["game_name"],"live":s["type"]=="live","viewers":s["viewer_count"],"started":s["started_at"]}))
            }
            Provider::Kick=>{
                let v=self.req("GET","v1/channels")?.execute(net)?;
                let c=kick_channel(&v)?;
                if numeric_id(&c["broadcaster_user_id"])?!=self.id{return Err("Could not verify the Kick channel.".into());}
                let s=&c["stream"];
                Ok(json!({"title":c["stream_title"],"category":c["category"]["name"],"live":s["is_live"]==true,"viewers":s["viewer_count"],"started":s["start_time"]}))
            }
            Provider::YouTube=>self.broadcast_info(net),
            Provider::Discord=>Ok(json!({"channel":self.id}))
        }
    }
    pub(super) fn categories(&self,net:&dyn Network,args:&Value)->Result<Value>{
        let q=field(args,"term",72)?;
        if q.chars().count()<3{return Err("Type at least three letters.".into());}
        let v=match self.p{
            Provider::Twitch=>self.req("GET","search/categories")?.args(&[("query",&q),("first","18")]),
            Provider::Kick=>self.req("GET","v2/categories")?.args(&[("name",&q),("limit","18")]),
            _=>return Err("Choose Twitch or Kick.".into()),
        }.execute(net)?;
        Ok(Value::Array(v["data"].as_array().into_iter().flatten().take(18).filter_map(|c|{
            let id=numeric_id(&c["id"]).ok()?;
            let name=field(c,"name",150).ok()?;
            Some(json!({"id":id,"name":name}))
        }).collect()))
    }
    pub(super) fn change(&self,net:&dyn Network,args:&Value)->Result<Value>{
        if !self.manage{return Err("Reconnect with channel controls enabled.".into());}
        let title=field(args,"title",140)?;
        let category=if args["category"].as_str().is_some_and(|i|!i.is_empty()){Some(numeric_id(&args["category"])?)}else{None};
        let request=match self.p{
            Provider::Twitch=>{
                let mut patch=json!({"title":title});
                if let Some(id)=category{patch["game_id"]=json!(id);}
                self.req("PATCH","channels")?.args(&[("broadcaster_id",&self.id)]).json(patch)
            }
            Provider::Kick=>{
                let mut patch=json!({"stream_title":title});
                if let Some(id)=category{patch["category_id"]=json!(id.parse::<u64>().unwrap());}
                self.req("PATCH","v1/channels")?.json(patch)
            }
            _=>return Err("Use this action for Twitch or Kick.".into()),
        };
        request.execute(net)?;
        Ok(json!({"updated":true}))
    }
    pub(super) fn highlight(&self,net:&dyn Network,args:&Value,clip:bool)->Result<Value>{
        if self.p!=Provider::Twitch||!self.manage{return Err("Connect Twitch with channel controls first.".into());}
        if clip{
            let v=self.req("POST","clips")?.args(&[("broadcaster_id",&self.id)]).execute(net)?;
            let id=field(&v["data"][0],"id",256)?;
            return Ok(json!({"requested":true,"id":id}));
        }
        let description=field(args,"label",140)?;
        let v=self.req("POST","streams/markers")?.json(json!({"user_id":self.id,"description":description})).execute(net)?;
        let id=field(&v["data"][0],"id",256)?;
        Ok(json!({"id":id,"time":v["data"][0]["position_seconds"]}))
    }
    pub(super) fn stream_key(&self,net:&dyn Network)->Result<(&'static str,String)>{
        if !self.ingest{return Err("Reconnect with stream setup enabled or paste your key under Outputs.".into());}
        let (url,key)=match self.p{
            Provider::Twitch=>{
                let v=self.req("GET","streams/key")?.args(&[("broadcaster_id",&self.id)]).execute(net)?;
                (TW_RTMPS,field(&v["data"][0],"stream_key",2048)?)
            }
            Provider::Kick=>{
                let v=self.req("GET","v1/channels")?.execute(net)?;
                let c=kick_channel(&v)?;
                if numeric_id(&c["broadcaster_user_id"])?!=self.id{return Err("The Kick channel changed. Reconnect in Channels.".into());}
                (KICK_RTMPS,field(&c["stream"],"key",2048)?)
            }
            Provider::YouTube=>{
                let s=self.yt_stream(net)?;
                (YT_RTMPS,field(&s["cdn"]["ingestionInfo"],"streamName",2048)?)
            }
            _=>return Err("Choose a stream destination.".into()),
        };
        if key.contains("://")||key.chars().any(char::is_whitespace){return Err("Check your stream key in the channel dashboard.".into());}
        Ok((url,key))
    }
    pub(super) fn post(&self,net:&dyn Network,args:&Value)->Result<Value>{
        if !self.chat{return Err("Allow chat when connecting this channel.".into());}
        let cap=match self.p{Provider::YouTube=>200,Provider::Discord=>2000,_=>500};
        let text=field(args,"message",cap)?;
        match self.p{
            Provider::Twitch=>{
                let v=self.req("POST","chat/messages")?.json(json!({"broadcaster_id":self.id,"sender_id":self.id,"message":text})).execute(net)?;
                if v["data"][0]["is_sent"]!=true{return Err("Twitch did not deliver this message.".into());}
            }
            Provider::Kick=>{
                let id=self.id.parse::<u64>().map_err(|_|"Reconnect Kick.")?;
                let v=self.req("POST","v1/chat")?.json(json!({"broadcaster_user_id":id,"content":text,"type":"user"})).execute(net)?;
                if v["data"]["is_sent"]!=true{return Err("Kick did not deliver this message.".into());}
            }
            Provider::YouTube=>{
                if self.live_chat.is_empty(){return Err("Select a YouTube broadcast with chat enabled.".into());}
                let v=self.req("POST","liveChat/messages")?.args(&[("part","snippet")]).json(json!({"snippet":{"liveChatId":self.live_chat,"type":"textMessageEvent","textMessageDetails":{"messageText":text}}})).execute(net)?;
                field(&v,"id",512)?;
            }
            Provider::Discord=>{
                let url=discord_endpoint(&self.access)?;
                let v=Request::new("POST",url.as_str())?.args(&[("wait","true")]).json(json!({
                    "content":text,"allowed_mentions":{"parse":[]},"flags":4|4096
                })).execute(net)?;
                if v["channel_id"]!=self.id||!v["id"].is_string(){return Err("Check Discord before sending another announcement.".into());}
            }
        }
        Ok(json!({"sent":true}))
    }
}

fn discord_endpoint(input:&str)->Result<Url>{
    let invalid="Copy a Discord webhook URL from Server Settings → Integrations.";
    let u=Url::parse(input).map_err(|_|invalid)?;
    if !http::allowed(&u)||u.host_str()!=Some("discord.com")||u.query().is_some(){return Err(invalid.into());}
    let v:Vec<_>=u.path_segments().ok_or(invalid)?.collect();
    let (id,token)=match v.as_slice(){
        ["api","webhooks",id,t] | ["api","v10","webhooks",id,t]=>(*id,*t),
        _=>return Err(invalid.into())
    };
    if id.len()<16||id.len()>21||!id.bytes().all(|c|c.is_ascii_digit())||!(32..=256).contains(&token.len())||
        !token.bytes().all(|c|c.is_ascii_alphanumeric()||c==b'-'||c==b'_'){return Err(invalid.into());}
    Url::parse(&format!("https://discord.com/api/v10/webhooks/{id}/{token}")).map_err(|_|invalid.into())
}
pub(super) fn webhook(net:&dyn Network,args:&Value)->Result<Account>{
    let name=field(args,"label",80)?;
    let url=discord_endpoint(&field(args,"webhook",512)?)?;
    // Read only the hook's own metadata. Sending a notification is always
    // a distinct review and action.
    let v=Request::new("GET",url.as_str())?.execute(net)?;
    let id=numeric_id(&v["channel_id"])?;
    if v["type"]!=1{return Err("Use an incoming webhook for a text channel.".into());}
    Ok(Account{p:Provider::Discord,id,name,login:field(&v,"name",100)?,access:url.to_string(),chat:true,..Default::default()})
}
