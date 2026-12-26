//! Per-application audio is a local OBS input. No Discord token, chat
//! history, channel title or individual voice data is required or exposed.
use super::*;
use std::collections::BTreeMap;

const LOOPBACK:&str="wasapi_process_output_capture";
fn basename(s:&str)->Option<&str>{
    let exe=s.rsplit(':').next()?.trim();
    if exe.len()<5||exe.len()>145||!exe.to_ascii_lowercase().ends_with(".exe")||
       exe.contains(['/', '\\', '#', '"','|','?','*','<','>'])||exe.chars().any(char::is_control)||
       matches!(exe.to_ascii_lowercase().as_str(),"logiccut-studio.exe"|"msedgewebview2.exe"|"explorer.exe") {
        return None;
    }
    Some(exe)
}
fn discord(exe:&str)->bool{
    matches!(exe.to_ascii_lowercase().as_str(),"discord.exe"|"discordptb.exe"|"discordcanary.exe"|"discorddevelopment.exe")
}
fn executable(s:&SourceInfo)->Option<&str>{
    basename(s.settings["window"].as_str()?)
}
fn is_call(s:&SourceInfo)->bool{
    executable(s).is_some_and(discord)
}
fn is_desktop(s:&SourceInfo)->bool{
    s.kind.obs_id()=="wasapi_output_capture"
}
fn catalog(data:Value)->BTreeMap<String,Value>{
    let mut map=BTreeMap::new();
    for v in data["windows"].as_array().into_iter().flatten(){
        let Some(exe)=v["device_id"].as_str().and_then(basename) else{continue;};
        // Use an executable-only match. Never return or persist a chat title.
        let id=exe.to_ascii_lowercase();
        let name=match id.as_str(){
            "discord.exe"=>"Discord","discordcanary.exe"=>"Discord Canary","discordptb.exe"=>"Discord PTB",
            "discorddevelopment.exe"=>"Discord Development","spotify.exe"=>"Spotify",
            "chrome.exe"=>"Chrome","msedge.exe"=>"Edge","firefox.exe"=>"Firefox","steam.exe"=>"Steam",
            _=>&exe[..exe.len()-4]
        };
        map.entry(id.clone()).or_insert_with(||json!({"id":id,"name":name,"call":discord(exe),"exe":exe}));
    }
    map
}
fn in_scene(scene:&SceneInfo,id:&str)->bool{
    fn has(items:&[SceneItem],id:&str)->bool{
        items.iter().any(|i|i.source.id==id||has(&i.children,id))
    }
    has(&scene.items,id)
}
fn match_group(s:&SourceInfo,group:&str)->bool{
    match group{
        "mic"=>s.kind==SourceKind::AudioInput,
        "desktop"=>is_desktop(s),
        "discord"=>is_call(s)||is_desktop(s),
        "apps"=>s.kind.obs_id()==LOOPBACK||is_desktop(s),
        "all"=>!matches!(s.kind.obs_id(),"scene"|"group"|"logiccut_graphic"|"image_source"|"color_source_v3"|"text_gdiplus_v3"),
        _=>false
    }
}
fn route(s:&SourceInfo,mode:&str,track:u8)->StudioResult<AudioMixerPatch>{
    if s.kind.obs_id()!=LOOPBACK{return Err("Select an application audio source.".into());}
    if !(2..=6).contains(&track){return Err("Choose a separate recording track from 2 to 6.".into());}
    let tracks=match mode{
        "off"=>None, "record"=>Some(vec![track]), "mix"=>Some(vec![1]), "both"=>Some(vec![1,track]),
        _=>return Err("Choose who should hear this application.".into())
    };
    Ok(AudioMixerPatch{tracks,muted:Some(mode=="off"),monitoring:Some(Monitoring::None),..Default::default()})
}
impl Inner{
    fn app_choices(&mut self)->StudioResult<Value>{
        let simulated=matches!(self.server.controller.backend(),Backend::Mock(_));
        let data=if simulated{
            if std::env::args().any(|a|a=="--verify-ui"||a=="--serve-ui")||cfg!(test){
                json!({"windows":[{"device_id":"Sample:Game:Orbital.exe"},{"device_id":"Sample:Application:Discord.exe"},{"device_id":"Music:Chrome:Spotify.exe"}]})
            }else{json!({"windows":[]})}
        }else{
            self.server.controller.backend_mut().feature("phase4_audio_apps",&json!({})).map_err(|e|e.to_string())?
        };
        Ok(json!({"simulated":simulated,"apps":catalog(data).into_values().take(500).collect::<Vec<_>>()}))
    }
    fn attach_application(&mut self,args:&Value)->StudioResult<Value>{
        let id=args["id"].as_str().ok_or("Choose an application.")?;
        let target=args["scene"].as_str().ok_or("Choose a scene.")?;
        let data=self.app_choices()?;
        let app=data["apps"].as_array().unwrap().iter().find(|a|a["id"]==id)
            .ok_or("Open the application and select Refresh.")?;
        let exe=app["exe"].as_str().unwrap();
        let controller=&mut self.server.controller;
        let existing=controller.list_audio_sources().into_iter().find(|s|
            s.kind.obs_id()==LOOPBACK&&executable(s).is_some_and(|e|e.eq_ignore_ascii_case(exe)));
        let scenes=controller.scenes();
        if !scenes.iter().any(|s|s.id==target){return Err("This scene is no longer available.".into());}
        if existing.as_ref().is_some_and(|s|!s.audio.muted)&&args["confirm_active"]!=true{
            return Err("This source is audible in another scene. Review the mix before linking it.".into());
        }
        let all=args["every_scene"]==true;
        let targets=scenes.iter().filter(|s|s.id==target||all).filter(|s|
            !existing.as_ref().is_some_and(|a|in_scene(s,&a.id))).map(|s|s.id.clone()).collect::<Vec<_>>();
        if targets.len()>512{return Err("Choose individual scenes for a project with more than 512 scenes.".into());}
        let name=devices::distinct_name(controller.scenes(),app["name"].as_str().unwrap());
        let mut source=existing;
        let mut added:Vec<(String,String)>=Vec::new();
        for scene in targets {
            let result=if let Some(s)=source.as_ref(){
                controller.link_source(&scene,&s.id)
            }else{
                // OBS WINDOW_PRIORITY_EXE = 2. Use neutral non-empty values
                // for the first two fields, even when the app changes titles.
                controller.add_source(&scene,&name,SourceKind::ApplicationAudio,
                    json!({"window":format!("LogicCut:Application:{exe}"),"priority":2}))
            };
            match result{
                Ok(item)=>{added.push((scene,item.id));source=Some(item.source);}
                Err(e)=>{
                    let mut failed=false;
                    for (scene,item) in added.iter().rev(){failed|=controller.remove_layer(scene,item).is_err();}
                    return if failed{Err("Some links could not be removed. Please check your scenes.".into())}else{Err(e.to_string())};
                }
            }
        }
        let source=source.ok_or("Choose a scene.")?;
        Ok(json!({"id":source.id,"name":source.name,"muted":source.audio.muted,"added":added.len()}))
    }
    fn app_mix(&mut self,args:&Value)->StudioResult<Value>{
        let list=self.server.controller.list_audio_sources();
        let s=list.iter().find(|s|args["source"]==s.id).ok_or("The application is no longer in this project.")?;
        let mode=args["route"].as_str().unwrap_or("");
        let track=args["track"].as_u64().and_then(|v|u8::try_from(v).ok()).unwrap_or(0);
        let patch=route(s,mode,track)?;
        if mode!="off"{
            if serde_json::from_value::<AudioTrackConfig>(args["expected"].clone()).as_ref().ok()!=Some(&s.audio){return Err("The audio mix changed. Review the current routing.".into());}
            if list.iter().any(|a|!a.audio.muted&&!a.audio.tracks.is_empty()&&is_desktop(a)){
                return Err("Mute Desktop audio before sending app audio to avoid a second copy.".into());
            }
        }
        self.server.controller.set_audio_mixer(&s.id,patch).map_err(|e|e.to_string())
    }
    fn silence(&mut self,args:&Value)->StudioResult<Value>{
        let group=args["group"].as_str().unwrap_or("");
        if !matches!(group,"mic"|"desktop"|"discord"|"apps"|"all"){return Err("Choose an audio group.".into());}
        if group=="all"{
            if let Backend::Native(backend)=self.server.controller.backend_mut(){let _=backend.stop_cues();}
        }
        // Privacy is fail closed. Try every route even if one is offline.
        // Do not roll a successful mute back to an audible state on failure.
        let list=self.server.controller.list_audio_sources();let mut changed=0;let mut failed=0;
        for s in list.iter().filter(|s|match_group(s,group)){
            let patch=AudioMixerPatch{muted:Some(true),..Default::default()};
            if self.server.controller.set_audio_mixer(&s.id,patch).is_err(){failed+=1;}
            else if !s.audio.muted{changed+=1;}
        }
        if failed>0{return Err(format!("Muted {changed} inputs. Check {failed} unavailable audio routes."));}
        Ok(json!({"muted":changed}))
    }
}
impl StudioState{
    pub(super) fn app_audio(&self,op:&str,args:Value)->StudioResult<Value>{
        if op=="silence_capture"{return self.silence_now(args);}
        let op=op.to_owned();
        self.execute(move|i|match op.as_str(){
            "app_audio_list"=>i.app_choices(),
            "app_audio_add"=>i.attach_application(&args),
            "app_audio_mix"=>i.app_mix(&args),
            _=>Err("Unknown audio action.".into())
        })
    }
    /// Mute passes everything that waits, like a scene change. It runs once more at its own
    /// place in the line, so that something older that still waits there, such as turning a
    /// microphone on, cannot undo it.
    fn silence_now(&self,args:Value)->StudioResult<Value>{
        let again=args.clone();
        self.sender.lock().map_err(|e|e.to_string())?
            .send(Box::new(move|i|{let _=i.silence(&again);})).map_err(|e|e.to_string())?;
        self.execute_first(move|i|i.silence(&args))
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn silence_passes_what_waits_and_nothing_older_undoes_it(){
        use std::sync::mpsc;
        let studio=StudioState::mock().unwrap();
        let mic=studio.execute(|i|{
            let c=&mut i.server.controller;let scene=c.scenes()[0].id.clone();
            let id=c.add_source(&scene,"Voice",SourceKind::AudioInput,json!({})).map_err(|e|e.to_string())?.source.id;
            c.set_audio_mixer(&id,AudioMixerPatch{muted:Some(false),..Default::default()}).map_err(|e|e.to_string())?;Ok(id)
        }).unwrap();
        fn is_muted(i:&mut Inner,id:&str)->bool{i.server.controller.list_audio_sources().iter().find(|s|s.id==id).unwrap().audio.muted}
        let (busy_tx,busy_rx)=mpsc::channel();let (go_tx,go_rx)=mpsc::channel::<()>();
        let send=|job:crate::Job|studio.sender.lock().unwrap().send(job).unwrap();
        send(Box::new(move|_|{busy_tx.send(()).unwrap();go_rx.recv().unwrap();}));
        busy_rx.recv().unwrap();
        // The owner is busy. An older order to turn the microphone on waits, then somebody mutes.
        let (tx,at_its_turn)=mpsc::channel();let id=mic.clone();
        send(Box::new(move|i|{
            tx.send(is_muted(i,&id)).unwrap();
            i.server.controller.set_audio_mixer(&id,AudioMixerPatch{muted:Some(false),..Default::default()}).unwrap();
        }));
        let s=studio.clone();
        let mute=std::thread::spawn(move||s.app_audio("silence_capture",json!({"group":"mic"})).unwrap());
        while studio.first.lock().unwrap().is_empty(){std::thread::yield_now();}
        go_tx.send(()).unwrap();
        assert!(mute.join().unwrap()["muted"].as_u64().unwrap()>=1);
        assert!(at_its_turn.recv().unwrap(),"the mute did not wait for the older order");
        let id=mic.clone();
        assert!(studio.execute(move|i|Ok(is_muted(i,&id))).unwrap(),"the older order did not turn the microphone on again");
        // What somebody does afterwards counts.
        let id=mic.clone();
        studio.execute(move|i|{i.server.controller.set_audio_mixer(&id,AudioMixerPatch{muted:Some(false),..Default::default()}).map_err(|e|e.to_string())}).unwrap();
        assert!(!studio.execute(move|i|Ok(is_muted(i,&mic))).unwrap());
    }
    #[test]
    fn inventory_omits_chat_titles_and_collapses_duplicate_windows(){
        let data=json!({"windows":[{"device_id":"private call:Chrome:Discord.exe"},{"device_id":"secret:Window:DISCORD.EXE"},{"device_id":"Do not share:W:DiscordCanary.exe"},{"device_id":"x:W:logiccut-studio.exe"},{"device_id":"x:W:fakeDiscord.exe"}]});
        let apps=catalog(data);
        assert_eq!(apps.len(),3);
        assert_eq!(apps["discord.exe"]["name"],"Discord");
        assert_eq!(apps["discordcanary.exe"]["call"],true);
        assert_eq!(apps["fakediscord.exe"]["call"],false);
        let json=json!(apps).to_string();
        for t in ["private call","secret","Do not share","logiccut-studio"] {assert!(!json.contains(t));}
    }
    #[test]
    fn call_starts_private_and_record_only_bypasses_live_track(){
        let mut c=ObsController::new(MockBackend::default());
        let scene=c.create_scene("Interview").unwrap();
        let i=c.add_source(&scene.id,"Call",SourceKind::ApplicationAudio,json!({"window":"LogicCut:Application:Discord.exe","priority":2})).unwrap();
        assert!(i.source.audio.muted&&match_group(&i.source,"discord"));
        let patch=route(&i.source,"record",4).unwrap();
        let result=c.set_audio_mixer(&i.source.id,patch).unwrap();
        assert_eq!(result["source"]["audio"]["tracks"],json!([4]));
        assert_eq!(result["source"]["audio"]["muted"],false);
        assert!(route(&i.source,"record",1).is_err());
        let desktop=c.add_source(&scene.id,"Desktop",SourceKind::AudioOutput,json!({})).unwrap();
        assert!(match_group(&desktop.source,"discord"));
        assert!(route(&desktop.source,"mix",4).is_err());
    }
}
