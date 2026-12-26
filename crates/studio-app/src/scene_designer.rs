//! Scene editing uses the same controller and compositor as live output.
//! Edits are checked against the selected scene, never an implicit current one.
use super::*;
use crate::devices::CameraWall;
use std::collections::BTreeSet;

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Placement {
    id: String,
    transform: TransformSpec,
    #[serde(default)]
    expected: Option<TransformSpec>,
}

fn field<'a>(value:&'a Value,key:&str)->StudioResult<&'a str>{
    value[key].as_str().filter(|s|!s.trim().is_empty() && s.len()<=256).ok_or_else(||format!("Choose a valid {key}."))
}

impl Inner {
    fn layout(&mut self,scene:&str,args:Value)->StudioResult<Value>{
        let changes:Vec<Placement>=serde_json::from_value(args["changes"].clone()).map_err(|e|format!("Invalid placement. {e}"))?;
        if changes.is_empty()||changes.len()>128{return Err("Select between 1 and 128 layers for this move.".into())}
        self.server.controller.place_layers(scene,changes.into_iter().map(|p|(p.id,p.transform,p.expected)).collect()).map_err(|e|e.to_string())?;
        Ok(json!({"updated":true}))
    }
    /// At most one auxiliary video-only compositor for every visible plate.
    /// Resolve every ID against the live owner-thread graph. A caller cannot
    /// supply a capture device, OS window, source name, file or media URL.
    fn design_board(&mut self, args: Value) -> StudioResult<Value> {
        let requests = args["entries"].as_array().ok_or("Select the visible frames.")?;
        if requests.is_empty() {
            self.board_view.take();
            return Ok(Value::Null)
        }
        if requests.len() > 16 {
            return Err("Zoom in to see up to sixteen live frames.".into())
        }
        let scenes = self.server.controller.scenes();
        let mut names = Vec::with_capacity(requests.len());
        let mut seen = BTreeSet::new();
        for request in requests {
            let id=field(request,"scene")?;
            let scene=scenes.iter().find(|s|s.id==id).ok_or("A scene changed.")?;
            let name=if request.get("item").is_some(){
                let item_id=field(request,"item")?;
                let item=scene.items.iter().find(|i|i.id==item_id).ok_or("A source changed.")?;
                let src=&item.source;
                let audio=matches!(src.kind.obs_id(),"wasapi_input_capture"|"wasapi_output_capture"|"wasapi_process_output_capture");
                if !item.transform.visible || audio || src.settings["enabled"]==false || src.settings["activated"]==false {
                    return Err("One of the selected sources is unavailable.".into())
                }
                &src.name
            }else{ &scene.name };
            if !seen.insert(name) {return Err("Duplicate preview requested.".into())}
            names.push(name.clone());
        }
        let tile=preview_server::place(&args["tile"]);
        let key=json!([requests,tile]).to_string();
        if let Some(wall)=self.board_view.as_mut().filter(|w|w.owner==key) {
            wall.last_used=Instant::now();
            return Ok(wall.view.grid_status())
        }
        self.board_view.take();
        let Backend::Native(backend)=self.server.controller.backend() else {
            return Ok(json!({"simulated":true}))
        };
        let view=preview_server::ScenePreview::start_board(backend.library(),names,tile)?;
        let reply=view.grid_status();
        self.board_view=Some(CameraWall{owner:key,view,last_used:Instant::now()});
        Ok(reply)
    }

    fn designer(&mut self, op:&str, args:Value)->StudioResult<Value>{
        if op=="direct"{return self.direct(args)}
        if op=="design_close"{self.design_view.take();self.board_view.take();return Ok(Value::Null)}
        if op=="design_board"{return self.design_board(args)}
        let sid=field(&args,"scene")?.to_owned();
        if op=="design_move" {return self.layout(&sid,args);}
        let scene=self.server.controller.scenes().iter().find(|s|s.id==sid).cloned().ok_or("This scene is no longer available.")?;
        match op {
            "design_view"|"design_geometry"=>{
                let mut sizes=json!({});
                let mut feed=Value::Null;
                let program=self.server.controller.scenes().get(self.active).map(|s|s.id==sid).unwrap_or_default();
                if let Backend::Native(b)=self.server.controller.backend(){
                    for i in &scene.items{
                        if let Ok(v)=b.item_geometry(&i.id){sizes[&i.id]=v;}
                    }
                    if op=="design_geometry"{return Ok(json!({"dimensions":sizes}));}
                    let library=b.library();
                    let place=preview_server::place(&args["place"]);
                    if program {
                        self.design_view.take();
                        if let Some(place)=place{self.place_monitor(place);}
                        if let Some(view)=self.preview_server.as_ref(){feed=view.status();}
                    }else{
                        if self.design_view.as_ref().is_none_or(|v|v.owner!=sid||place.is_some()&&!v.view.fits(place)){
                            let view=preview_server::ScenePreview::start(library,&scene.name,place)?;
                            self.design_view=Some(CameraWall{owner:sid,view,last_used:Instant::now()});
                        }
                        if let Some(view)=self.design_view.as_mut(){view.last_used=Instant::now();feed=view.view.status();}
                    }
                }
                if op=="design_geometry"{return Ok(json!({"dimensions":sizes}));}
                Ok(json!({"dimensions":sizes,"program":program,"preview_url":feed["preview_url"],"scene":scene}))
            }
            "scene_link"=>{
                let child=field(&args,"nested")?;
                let item=self.server.controller.add_nested_scene(&sid,child).map_err(|e|e.to_string())?;
                Ok(json!(item))
            }
            "graphic_add"=>{
                let name=field(&args,"name")?;
                let settings=&args["settings"];
                if !settings.is_object() || settings.to_string().len()>48_000{return Err("Graphic settings are too large.".into());}
                let item=self.server.controller.add_source(&sid,name,SourceKind::Custom(GRAPHIC_ID.into()),settings.clone()).map_err(|e|e.to_string())?;
                Ok(json!(item))
            }
            "design_duplicate"=>{
                let name=field(&args,"name")?;
                if scene.items.iter().any(|i|!i.children.is_empty()||i.source.kind.obs_id()=="group"){return Err("Open groups before duplicating this scene.".into());}
                let mut ids=BTreeSet::new();
                if scene.items.iter().any(|i|!ids.insert(&i.source.id)){return Err("A source appears twice in this imported scene.".into());}
                let c=&mut self.server.controller;
                let next=c.create_scene(name).map_err(|e|e.to_string())?;
                for i in scene.items{
                    let item=if i.source.kind.obs_id()=="scene"{c.add_nested_scene(&next.id,&i.source.id)}else{c.link_source(&next.id,&i.source.id)}.map_err(|e|e.to_string())?;
                    c.set_transform(&item.id,i.transform).map_err(|e|e.to_string())?;
                    let state=&c.feature_status()["scene_items"][&i.id];
                    if state["locked"]==true||state["alignment"].is_number(){
                        let meta=SceneItemState{locked:state["locked"].as_bool(),alignment:state["alignment"].as_u64().map(|v|v as u32),..Default::default()};
                        c.set_scene_item_state(&next.id,&item.id,meta).map_err(|e|e.to_string())?;
                    }
                }
                Ok(json!({"id":next.id,"name":next.name}))
            }
            _=>Err("Unknown scene tool".into())
        }
    }
}
impl StudioState {
    pub(super) fn design_action(&self,op:&str,args:Value)->StudioResult<Value>{
        let op=op.to_owned();
        // A cut never waits behind status and picture requests. `direct` checks
        // the scene, the mode and what is on air itself.
        if op=="direct"{return self.execute_first(move|i|i.designer(&op,args));}
        self.execute(move|i|i.designer(&op,args))
    }
    pub fn submit_frame(&self,id:String,width:u32,height:u32,mut pixels:Vec<u8>)->StudioResult<()>{
        let atlas=width&0x8000_0000!=0;
        let width=width&0x7fff_ffff;
        frame_shape(width,height,pixels.len(),atlas)?;
        self.execute(move |inner|{
            let c=&inner.server.controller;
            let Backend::Native(b)=c.backend() else{return Err("No native compositor in a test session.".into());};
            if !atlas{return b.push_graphic(&id,width,height,&mut pixels).map_err(|e|e.to_string());}
            let (scene,s)=c.scenes().iter().find_map(|g|g.items.iter().find(|i|i.source.id==id).map(|i|(g,&i.source)))
                .ok_or("The voice layer no longer exists.")?;
            if s.kind.obs_id()==GRAPHIC_ID&&s.settings["template"]=="timer" {
                let until=s.settings["until"].as_f64().unwrap_or_default() as u64;
                let hours=s.settings["seconds"].as_f64().unwrap_or_default()>=3600.;
                return b.push_timer(&id,width,height,&pixels,until,hours).map_err(|e|e.to_string());
            }
            if s.kind.obs_id()!=GRAPHIC_ID||s.settings["template"]!="voice"{return Err("Choose a voice character.".into());}
            let name=s.settings["voiceSource"].as_str().unwrap_or_default();
            let floor=s.settings["voiceFloor"].as_f64().unwrap_or(-45.) as f32;
            let mic=if name.is_empty(){
                scene.items.iter().find(|i|i.source.kind==SourceKind::AudioInput&&!i.source.audio.muted&&i.transform.visible)
            }else{
                scene.items.iter().find(|i|i.source.name==name&&i.transform.visible)
            };
            b.push_voice(&id,width,height,&pixels,mic.map_or("",|i|i.source.id.as_str()),floor).map_err(|e|e.to_string())
        })
    }
}

fn frame_shape(width:u32,height:u32,len:usize,atlas:bool)->StudioResult<()>{
    let count=if atlas{12}else{1};
    if !len.is_multiple_of(count)||len>3840*2160*4{return Err("Invalid graphic dimensions.".into());}
    check_frame(width,height,len/count).map_err(|e|e.to_string())
}
// The high bit of the height distinguishes DEFLATE from raw RGBA. Never
// accept a decoded byte count greater than the validated frame requires.
fn unpack(width:u32,height:u32,bytes:Vec<u8>)->StudioResult<Vec<u8>>{
    use std::io::Read;
    let atlas=width&0x8000_0000!=0;
    let width=width&0x7fff_ffff;
    let size=(width as usize).saturating_mul(height as usize).saturating_mul(if atlas{48}else{4});
    frame_shape(width,height,size,atlas)?;
    let mut result=Vec::with_capacity(size);
    let mut decoder=flate2::read::ZlibDecoder::new(bytes.as_slice());
    decoder.by_ref().take(size as u64+1).read_to_end(&mut result).map_err(|_|"Could not unpack the graphic.")?;
    if result.len()!=size||decoder.total_in()!=bytes.len() as u64{return Err("Unexpected graphic size.".into());}
    Ok(result)
}
#[tauri::command]
pub async fn studio_graphic_frame(
    request:tauri::ipc::Request<'_>, window:tauri::Window, state:tauri::State<'_,StudioState>
) -> StudioResult<()> {
    if window.label()!="main"{return Err("Only the studio compositor can send graphics.".into());}
    let tauri::ipc::InvokeBody::Raw(body)=request.body() else{return Err("Expected a packed RGBA frame.".into())};
    let header=body.get(..104).ok_or("Truncated graphic header.")?;
    let width=u32::from_le_bytes(header[0..4].try_into().unwrap());
    let height=u32::from_le_bytes(header[4..8].try_into().unwrap());
    let id=std::str::from_utf8(&header[8..]).map_err(|_|"Invalid layer.")?.trim_end_matches('\0').to_owned();
    let packed=height&0x8000_0000!=0;
    let height=height&0x7fff_ffff;
    if !packed{frame_shape(width&0x7fff_ffff,height,body.len()-104,width&0x8000_0000!=0)?;}
    if body.len()>104+3840*2160*4{return Err("Graphic exceeds the upload limit.".into());}
    let pixels=body[104..].to_vec();
    let studio=state.inner().clone();
    tauri::async_runtime::spawn_blocking(move||{
        let pixels=if packed{unpack(width,height,pixels)?}else{pixels};
        studio.submit_frame(id,width,height,pixels)
    }).await.map_err(|e|e.to_string())?
}

// Live controls serialize the intent, the stale-view check and the change on
// the single OBS owner thread. No catalog enumeration or image allocation on
// the cut path. A queued take cannot send a different preview to air.
impl Inner{
 fn direct(&mut self,args:Value)->StudioResult<Value>{
  let action=field(&args,"action")?;
  let dest=field(&args,"scene")?;
  let c=&mut self.server.controller;
  let s=c.scenes().iter().find(|s|s.id==dest).ok_or("The scene is no longer available.")?;
  if args["safety_only"]==true && !(s.items.len()==1 && s.items[0].source.kind.obs_id()==GRAPHIC_ID
      && s.items[0].transform.visible && s.items[0].source.settings["safetyCard"]==true && s.items[0].children.is_empty()) {
   return Err("Your break scene changed. Create a fresh break screen.".into());
  }
  let name=s.name.clone();
  let program=c.program_id().ok_or("No program scene.")?;
  if args["expected_program"].as_str().is_some_and(|id|id!=program){
   return Err("The program changed. Check the current scene and try again.".into());
  }
  let (studio,preview)=c.cue_status();
  if args["expected_studio"].as_bool().is_some_and(|m|m!=studio){
   return Err("Switching mode changed. Review the scene first.".into());
  }
  if action=="take" && (!studio||Some(name.as_str())!=preview){
   return Err("Preview changed. Check the next scene before taking it.".into());
  }
  if action=="cue"{
   if !studio{return Err("Enable Preview first.".into());}
   c.set_preview_scene(&name).map_err(|e|e.to_string())?;
  }else if action=="take"||action=="switch"{
   if dest!=program{
    let transition=args["transition"].as_str().unwrap_or("cut");
    let ms=u32::try_from(args["duration"].as_u64().unwrap_or(300)).map_err(|_|"Choose a shorter transition.")?;
    if transition=="cut" && action=="switch" && !studio {
     c.select_scene(dest).map_err(|e|e.to_string())?;
    }else{
     let (kind,dur)=match transition{
      "cut"=>("cut_transition",0),
      "fade" if (50..=10000).contains(&ms)=>("fade_transition",ms),
      _=>return Err("Choose cut or a fade between 50 ms and 10 seconds.".into()),
     };
     let was=preview.map(str::to_owned);
     let restore_mode=!studio;
     if restore_mode{c.set_studio_mode(true).map_err(|e|e.to_string())?;}
     if let Err(e)=(||{
      if action!="take"{c.set_preview_scene(&name).map_err(|e|e.to_string())?;}
      c.set_transition(kind,dur,json!({})).map_err(|e|e.to_string())?;
      c.transition_to_program().map_err(|e|e.to_string())
     })(){
      if let Some(prior)=was{let _=c.set_preview_scene(&prior);}
      if restore_mode{let _=c.set_studio_mode(false);}
      return Err(e);
     }
     if restore_mode{c.set_studio_mode(false).map_err(|e|e.to_string())?;}
    }
    self.active=c.scenes().iter().position(|s|s.id==dest).ok_or("Scene vanished during the transition.")?;
    self.follow_program();
   }
  }else{return Err("Unknown live action.".into());}
  let c=&self.server.controller;
  Ok(json!({"program":c.scenes()[self.active].name,"active_index":self.active,"preview":c.cue_status().1,"studio_mode":c.cue_status().0}))
 }
}

#[cfg(test)] mod live_tests {
 use super::*;
 #[test]
 fn a_cut_passes_everything_that_waits_and_cuts_keep_their_order(){
  use std::sync::mpsc;
  let studio=StudioState::mock().unwrap();
  let scenes=studio.bootstrap().unwrap().scenes;
  let (a,b,d)=(scenes[0].id.clone(),scenes[1].id.clone(),scenes[2].id.clone());
  let (busy_tx,busy_rx)=mpsc::channel();
  let (go_tx,go_rx)=mpsc::channel::<()>();
  let mut all=Vec::new();
  let s=studio.clone();
  all.push(std::thread::spawn(move||s.execute(move|_|{busy_tx.send(()).unwrap();go_rx.recv().unwrap();Ok(())}).unwrap()));
  busy_rx.recv().unwrap();
  // The owner is busy. First three requests line up, then two cuts.
  let waits=|n:usize|{while studio.first.lock().unwrap().len()<n{std::thread::yield_now();}};
  let mut seen=Vec::new();
  for _ in 0..3{
   let (tx,rx)=mpsc::channel();
   studio.sender.lock().unwrap().send(Box::new(move|i|{let _=tx.send(i.server.controller.program_id().unwrap().to_owned());})).unwrap();
   seen.push(rx);
  }
  for (n,(from,to)) in [(a,b.clone()),(b,d.clone())].into_iter().enumerate(){
   let s=studio.clone();
   all.push(std::thread::spawn(move||{s.design_action("direct",json!({"scene":to,"action":"switch","expected_program":from})).unwrap();}));
   waits(n+1);
  }
  go_tx.send(()).unwrap();
  for t in all{t.join().unwrap();}
  // The second cut expects what the first one put on air, so both ran in order.
  // Every request that had waited longer already sees the last scene.
  for rx in seen{assert_eq!(rx.recv().unwrap(),d);}
 }
 /// Holds the engine thread, lets three requests line up and then runs
 /// `change`, once `ahead` urgent jobs wait. Returns the scene each of those older requests found on air.
 fn behind_a_long_job(studio:&StudioState,ahead:usize,change:impl FnOnce(&StudioState)+Send+'static)->Vec<String>{
  use std::sync::mpsc;
  let (busy_tx,busy_rx)=mpsc::channel();
  let (go_tx,go_rx)=mpsc::channel::<()>();
  let s=studio.clone();
  let long=std::thread::spawn(move||s.execute(move|_|{busy_tx.send(()).unwrap();go_rx.recv().unwrap();Ok(())}).unwrap());
  busy_rx.recv().unwrap();
  let seen:Vec<_>=(0..3).map(|_|{
   let (tx,rx)=mpsc::channel();
   studio.sender.lock().unwrap().send(Box::new(move|i|{let _=tx.send(i.server.controller.program_id().unwrap().to_owned());})).unwrap();
   rx
  }).collect();
  let s=studio.clone();
  let pressed=std::thread::spawn(move||change(&s));
  let end=Instant::now()+std::time::Duration::from_secs(10);
  while studio.first.lock().unwrap().len()<ahead&&Instant::now()<end{std::thread::yield_now();}
  go_tx.send(()).unwrap();
  long.join().unwrap();pressed.join().unwrap();
  seen.into_iter().map(|rx|rx.recv().unwrap()).collect()
 }
 #[test]
 fn every_way_into_a_scene_change_passes_what_waits(){
  let studio=StudioState::mock().unwrap();
  let scenes=studio.bootstrap().unwrap().scenes;
  let folder=tempfile::tempdir().unwrap();
  let app=Phase6::new(studio.clone(),folder.path().to_path_buf());
  let to=|n:usize|(scenes[n].id.clone(),scenes[n].name.clone());
  let (id,name)=to(1);
  assert_eq!(behind_a_long_job(&studio,1,move|s|{s.select_scene(name).unwrap();}),vec![id;3]);
  let (id,name)=to(2);
  assert_eq!(behind_a_long_job(&studio,1,move|_|{app.tool("obs_select_scene",json!({"name":name})).unwrap();}),vec![id;3]);
  let (id,_)=to(1);let scene=id.clone();
  assert_eq!(behind_a_long_job(&studio,1,move|s|{s.raw_tool("obs_select_scene".into(),json!({"scene_id":scene})).unwrap();}),vec![id;3]);
  assert_eq!(studio.list_scenes().unwrap()["active_scene_index"],1);
  let (id,name)=to(2);let action=format!("scene:{name}");
  studio.raw_tool("obs_set_hotkey".into(),json!({"action":action,"keys":["F9"]})).unwrap();
  assert_eq!(behind_a_long_job(&studio,1,move|s|{s.raw_tool("obs_trigger_hotkey".into(),json!({"action":action})).unwrap();}),vec![id;3]);
  // The steps of a take keep their order: a cue that waits goes before the take.
  let (next,name)=to(0);
  studio.raw_tool("obs_set_studio_mode".into(),json!({"enabled":true})).unwrap();
  assert_eq!(behind_a_long_job(&studio,2,move|s|{
   let cue=s.clone();
   let cue=std::thread::spawn(move||cue.raw_tool("obs_set_preview_scene".into(),json!({"name":name})).unwrap());
   let end=Instant::now()+std::time::Duration::from_secs(10);
   while s.first.lock().unwrap().is_empty()&&Instant::now()<end{std::thread::yield_now();}
   s.feature("obs_transition_to_program".into(),json!({})).unwrap();
   cue.join().unwrap();
  }),vec![next;3]);
  assert_eq!(studio.list_scenes().unwrap()["active_scene_index"],0);
  studio.shutdown().unwrap();
 }
 #[test]
 fn a_key_keeps_its_place_among_the_scene_changes(){
  let studio=StudioState::mock().unwrap();
  let scenes=studio.bootstrap().unwrap().scenes;
  let (tx,rx)=std::sync::mpsc::channel();
  let wide=format!("scene:{}",scenes[1].name);
  for action in ["transition_to_program",&wide]{
   studio.raw_tool("obs_set_hotkey".into(),json!({"action":action,"keys":["F9"]})).unwrap();
  }
  let keys=studio.execute(|i|match i.server.controller.backend(){Backend::Mock(b)=>Ok(b.keys.clone()),_=>Err("Only for the stand-in engine".into())}).unwrap();
  // On its own it changes the scene, and the page hears of it.
  studio.set_on_air(move|v|tx.send(v).unwrap()).unwrap();
  keys.press(&wide);
  let end=Instant::now()+std::time::Duration::from_secs(10);
  while rx.recv_timeout(end.saturating_duration_since(Instant::now())).expect("a key changes the scene")["program"]!=scenes[1].name{}
  // A key takes the next scene, then somebody prepares another one, all while the engine is busy.
  // The other way around the wrong scene would go on air.
  studio.raw_tool("obs_set_studio_mode".into(),json!({"enabled":true})).unwrap();
  studio.raw_tool("obs_set_preview_scene".into(),json!({"name":scenes[0].name})).unwrap();
  let later=scenes[2].name.clone();
  assert_eq!(behind_a_long_job(&studio,2,move|s|{
   keys.press("transition_to_program");
   s.raw_tool("obs_set_preview_scene".into(),json!({"name":later})).unwrap();
  }),vec![scenes[0].id.clone();3]);
  let now=studio.execute(|i|Ok(json!([i.server.controller.program_id(),i.server.controller.cue_status().1]))).unwrap();
  assert_eq!(now[0],scenes[0].id);
  assert_eq!(now[1],scenes[2].name);
  studio.shutdown().unwrap();
 }
 #[test]
 fn the_page_hears_of_every_change_of_what_is_on_air_and_of_nothing_else(){
  let studio=StudioState::mock().unwrap();
  let scenes=studio.bootstrap().unwrap().scenes;
  let (tx,rx)=std::sync::mpsc::channel();
  studio.set_on_air(move|v|tx.send(v).unwrap()).unwrap();
  // Another request comes back after the notice of the one before it.
  let heard=||{studio.list_scenes().unwrap();studio.list_scenes().unwrap();rx.try_iter().collect::<Vec<_>>()};
  assert_eq!(heard().len(),1);
  studio.select_scene(scenes[1].name.clone()).unwrap();
  let now=heard();
  assert_eq!(now.len(),1);
  assert_eq!(now[0]["program"],scenes[1].name);
  assert_eq!(now[0]["studio_mode"],false);
  studio.select_scene(scenes[1].name.clone()).unwrap();
  studio.bootstrap().unwrap();
  assert!(heard().is_empty());
  studio.raw_tool("obs_set_studio_mode".into(),json!({"enabled":true})).unwrap();
  studio.raw_tool("obs_set_preview_scene".into(),json!({"name":scenes[2].name})).unwrap();
  let now=heard();
  assert_eq!(now.last().unwrap(),&json!({"program":scenes[1].name,"preview":scenes[2].name,"studio_mode":true}));
  studio.shutdown().unwrap();
 }
 #[test]
 fn a_scene_change_by_name_or_identifier_reports_the_scene_and_refuses_another_one(){
  let studio=StudioState::mock().unwrap();
  let scenes=studio.bootstrap().unwrap().scenes;
  for by in [scenes[1].name.clone(),scenes[2].id.clone()]{
   let index=scenes.iter().position(|s|s.name==by||s.id==by).unwrap();
   let done=studio.select_scene(by).unwrap();
   assert_eq!(done,json!({"active_scene":scenes[index].name,"active_scene_index":index}));
  }
  assert!(studio.select_scene("No such scene".into()).is_err());
  let listed=studio.list_scenes().unwrap();
  let full=studio.bootstrap().unwrap();
  assert_eq!(listed,json!({"scenes":full.scenes,"active_scene":scenes[2].name,"active_scene_index":2}));
  studio.shutdown().unwrap();
 }
 #[test]
 fn a_cut_that_comes_too_late_is_refused_and_never_waits_for_ever(){
  let studio=StudioState::mock().unwrap();
  let (tx,rx)=std::sync::mpsc::channel();
  let s=studio.clone();
  std::thread::spawn(move||{let r=s.execute_first(|i|{i.shutting_down=true;Ok(())});tx.send(r.is_ok()).unwrap();
   let late=s.execute_first(|_|Ok(()));tx.send(late.is_err()).unwrap();});
  assert!(rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap());
  assert!(rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap());
 }
 #[test]
 fn cue_stays_private_and_a_delayed_take_never_switches_the_wrong_shot(){
  let studio=StudioState::mock().unwrap();
  let scenes=studio.bootstrap().unwrap().scenes;
  let (a,b,d)=(&scenes[0].id,&scenes[1].id,&scenes[2].id);
  let step=|action:&str,scene:&str,program:&str|studio.design_action("direct",json!({"scene":scene,"action":action,"expected_program":program}));
  assert!(step("cue",b,a).is_err());
  studio.raw_tool("obs_set_studio_mode".into(),json!({"enabled":true})).unwrap();
  let first=step("cue",b,a).unwrap();
  assert_eq!(first["program"],scenes[0].name);
  assert_eq!(first["preview"],scenes[1].name);
  step("cue",d,a).unwrap();
  assert!(step("take",b,a).is_err());
  let next=step("take",d,a).unwrap();
  assert_eq!(next["program"],scenes[2].name);
  assert_eq!(next["preview"],scenes[0].name);
  assert!(step("switch",b,a).is_err());
  studio.raw_tool("obs_set_studio_mode".into(),json!({"enabled":false})).unwrap();
  let cut=step("switch",b,d).unwrap();
  assert_eq!(cut["program"],scenes[1].name);
  let fade=studio.design_action("direct",json!({"scene":a,"action":"switch","expected_program":b,"transition":"fade","duration":300})).unwrap();
  assert_eq!(fade["program"],scenes[0].name);
  assert_eq!(fade["studio_mode"],false);
  studio.shutdown().unwrap();
 }
}


/// The main window can opt a peer into the current Program monitor. Exclude
/// off-air previews, URLs, device settings and microphone audio from this IPC.
#[tauri::command]
pub async fn studio_share_frame(window:tauri::Window,state:tauri::State<'_,StudioState>,program:String) -> StudioResult<tauri::ipc::Response>{
    if window.label()!="main"{return Err("Share Program from the main window.".into());}
    let studio=state.inner().clone();
    tauri::async_runtime::spawn_blocking(move||{
        let frame=studio.execute(move|i|{
            if i.server.controller.program_id()!=Some(program.as_str()){return Ok(None);}
            i.guest_asked=Some(Instant::now());
            if let Some(place)=i.monitor_place{i.place_monitor(place);}
            Ok(i.preview_server.as_ref().and_then(|v|v.program_snapshot()))
        })?;
        Ok(tauri::ipc::Response::new(frame.map_or_else(Vec::new,|v|v.as_ref().clone())))
    }).await.map_err(|e|e.to_string())?
}

#[cfg(test)]
mod graphic_tests{
 use super::*;
 #[test]
 fn unpack_only_complete_planes(){
    use std::io::Write;
    let mut w=flate2::write::ZlibEncoder::new(Vec::new(),flate2::Compression::fast());
    w.write_all(&[4_u8;2400]).unwrap();
    let bytes=w.finish().unwrap();
    assert!(unpack(12,12,bytes.clone()).is_err());
    assert!(unpack(24,30,bytes.clone()).is_err());
    assert!(unpack(u32::MAX,u32::MAX,bytes.clone()).is_err());
    assert_eq!(unpack(30,20,bytes.clone()).unwrap(),vec![4_u8;2400]);
    assert_eq!(unpack(0x8000000a,5,bytes).unwrap(),vec![4_u8;2400]);
 }
}
