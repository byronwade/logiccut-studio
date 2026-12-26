'use strict';
// The composition lives on the capture thread. Only the main window saves
// projects. Other windows send a small signal after successful source writes.
const projectDesk=(()=>{
 const call=(action,args={})=>native('studio_production',{action,args});
 const available=()=>!!native&&!panels.mode;
 const live=()=>!!(state.streaming||state.studio?.recording?.active||state.studio?.recording?.finalize_pending||state.replay||state.studio?.studio?.status?.virtual_cam?.active);
 let openSet=null;
 function rememberSet(id,value){
  if(!ready||loading||recovery||!value||value.document!==id)return;
  const next=editableSetSession.reference(value);if(!next)return;
  if(JSON.stringify(next)===JSON.stringify(openSet))return;
  openSet=next;touch();
 }
 const recallSet=()=>openSet?structuredClone(openSet):null;
 const setActions=new Set(['pick_model','open_glb_set','inspect_glb_set','read_glb_layer','read_glb_view','edit_glb_set','restore_glb_set','fork_glb_set','save_glb_copy']);
 function editableSetAccess(){
  const issued=ticket;
  // The first untitled project has no ticket. Every project opened later has its own.
  const current=()=>available()&&ready&&issued===ticket&&!loading&&!recovery;
  const denied=()=>Error('The project changed. Reopen its 3D set.');
  return {
   recall:()=>current()?recallSet():null,
   remember:(id,value)=>{if(current())rememberSet(id,value);},
   async invoke(action,args){
    if(!current()||!setActions.has(action))throw denied();
    // A submitted edit can finish its readback while the project is draining.
    if((closing||preparing||finalizing)&&action!=='read_glb_view')throw Error('Wait for the project to finish saving.');
    const task=native('studio_shot',{action,args});edits.add(task);
    try{
     const result=await task;
     if(!current())throw denied();
     return result;
    }finally{edits.delete(task);}
   }
  };
 }
 const clock='M3 11a9 9 0 1 1 3 8M3 5v6h6m3-4v5l4 2';
 let doc=null,title='Untitled project',dirty=false,loading=false,request=null,error='',timer,ready=false,closing=false;
 let ticket=null,preparing=false,recovery=null,monitor=false,dialog=null;
 let finalizing=false,failures=0;
 const edits=new Set();
 let windowsHeld=false,childBound=false;
 function bindWindow(open){
  if(!panels.mode||childBound)return;
  ticket=open??null;childBound=true;
 }
 async function drainWindow(){
  if(!panels.mode)return;
  await roomTools.drain();await webGraphics.drain();await grading.drain();
  if(edits.size)await Promise.all([...edits]);
  if(edits.size)throw Error('Finish the edit in the other window and try again.');
 }
 async function holdWindows(){
  if(windowsHeld)throw Error('Wait for the other windows to finish saving.');
  windowsHeld=true;
  try{
   await panels.hold();
   // A window can close before it reports its last edit. Studio knows.
   if(request)await request;
   const value=await call('hold_windows',{open:ticket});
   if(value.pending)touch();
  }catch(e){
   await resumeWindows();throw e;
  }
 }
 async function resumeWindows(){
  if(!windowsHeld)return;
  try{if((await call('resume_windows',{open:ticket})).pending)touch();}
  catch(e){toast(e.message||e);}
  finally{windowsHeld=false;panels.resume();}
 }
 const status=()=>loading?'Opening…':recovery?'Saving paused':error?'Save failed':request?'Saving…':dirty?'Unsaved':doc?'Saved':'Local';
 const last=()=>state.settings;
 const time=s=>new Date(s).toLocaleString(undefined,{month:'short',day:'numeric',hour:'numeric',minute:'2-digit',second:'2-digit'});
 function paint(){
  if(!panels.mode)studioHeader.project(title,status(),error);
  const b=$('projectStatus');if(!b)return;
  b.classList.toggle('save-error',!!error);
  b.title=error?error+(dirty&&!recovery?' Studio keeps trying to save.':''):[title,status()+(doc?' '+time(doc.updated):''),pace.words(),'Manage projects'].filter(Boolean).join(' · ');
  b.setAttribute('aria-label',b.title);
  b.querySelector('span').textContent=title;
  b.querySelector('small').textContent=status();
  b.dataset.saving=String(!!request||dirty);
  document.title=title+' — LogicCut Studio';
 }
 function touch(){
  if(!native)return;
  if(panels.mode){panels.post('project-dirty');return;}
  if(!ready||loading||recovery)return;
  if(!dirty){dirty=true;pace.begin();paint();}
  autosave(pace.soon());
 }
 // The window stands still while a project is put together for saving, and a film of many reels takes a while.
 // The next save then waits until all of it is a twentieth of the time again, a minute at most. An ordinary
 // project is saved as soon as the changes pause, and within five seconds when they don't.
 // Saving a version, closing and opening never wait.
 const pace=(()=>{
  const SOON=720,STEADY=5000,LATEST=60000,now=()=>performance.now();
  let of=null,gap=0,next=0,first=0;
  const slow=()=>gap>SOON&&of===doc?.id;
  return {
   begin(){first=now();},
   soon:()=>Math.max(0,failures?SOON:Math.min(SOON,first+STEADY-now()),slow()?next-now():0),
   saved(stood,took){of=doc?.id;gap=Math.min(LATEST,Math.max(stood*20,took*4));next=now()+gap;},
   words:()=>slow()&&gap>=5000?'Large project, saved about every '+Math.round(gap/5000)*5+' seconds':''
  };
 })();
 // The most Studio can save is far away for nearly everyone. A film that comes close hears of it in time.
 const room=(()=>{
  let told='';
  const part=()=>doc?.most?doc.bytes/doc.most:0;
  const words=()=>part()<.5?'':'This project is at '+Math.floor(part()*100)+'% of the largest size Studio can save. Put the next reels in a new project.';
  return {words,tell(){
   const mark=doc?.id+(part()<.8?'':' nearly full');
   if(!words()||told===mark)return;
   told=mark;toast(words());
  }};
 })();
 // A failed save tries again by itself, less often each time. Only the first
 // failure interrupts. The status bar shows the rest until one succeeds.
 function autosave(delay){
  clearTimeout(timer);
  timer=setTimeout(async()=>{
   if(!dirty||loading||recovery||finalizing)return;
   if(preparing||closing||dialog||sceneDesk.busy())return autosave(720);
   // Changes made during a long save start the next wait when it ends.
   if(request)return request.then(()=>autosave(pace.soon()),()=>{});
   const first=!failures;
   try{await save();}catch(e){if(first)toast(e.message||e);}
  },delay);
 }
 // window_edits.rs decides from the same lists, and its test compares them.
 const editOps=['direct','design_move','app_audio_add','app_audio_mix','silence_capture','source_link',
  'source_remove','scene_link','graphic_add','design_duplicate','grade','retry_edit',
  'connect_microphone','device_route','camera_connect'];
 const readTools=['obs_list_','obs_get_','obs_export_','obs_stop_'];
 const controlTools=['obs_start_','obs_save_','obs_configure_','obs_trigger_'];
 function changesProject(op,args){
  if(op!=='tool')return editOps.includes(op);
  const name=String(args?.tool||'');
  return name==='studio_grade'||name.startsWith('obs_')&&![...readTools,...controlTools].some(prefix=>name.startsWith(prefix));
 }
 function observe(op,args){
  if(changesProject(op,args))touch();
 }
 async function invoke(op,args,owner=ticket){
  const edit=changesProject(op,args);
  if(edit&&(finalizing||loading||recovery))throw Error('Wait for the project to finish opening or saving.');
  if(owner!==ticket)throw Error('This edit belongs to the previous project.');
  if(panels.mode&&!childBound&&edit)throw Error('Wait for the window to finish connecting.');
  const task=native('studio_phase6',{op,args,project:owner});
  if(op==='chat'){
   const result=await task;
   if(owner!==ticket||loading||recovery)throw Error('The project changed before this reply was ready.');
   return result;
  }
  if(!edit)return task;
  edits.add(task);
  try{return await task;}
  finally{
   edits.delete(task);
   // An edit that failed may still have changed part of the composition.
   // Save what is there, but never mark the next project for it.
   if(owner===ticket)touch();
  }
 }
 // Some actions wait for a file, a device or an earlier step before they write.
 // Call the returned check after each wait, so nothing lands in another project.
 function stay(){
  const owner=ticket;
  return ()=>{if(owner!==ticket||loading||recovery)throw Error('The project changed before this finished. Nothing was added to it.');};
 }
 // Studio reports an edit that is waiting to be saved, even after the window
 // that made it has closed.
 function windowEdits(waiting){
  if(waiting&&available()&&!dirty&&!request&&!windowsHeld)touch();
 }
 // A collection import may give items fresh ids. Keep friendly names and
 // selection groups using the scene and the ordered occurrence of the source.
 function placements(map){
  for(const scene of state.studio.scenes){
   const count=new Map();
   for(const item of [...scene.items].sort((a,b)=>a.transform.order-b.transform.order)){
    const source=item.source.name,index=count.get(source)||0;
    count.set(source,index+1);
    map(item.id,JSON.stringify([scene.name,source,index]));
   }
  }
 }
 function snapshot(){
  const {aliases,groups,expanded}=sceneDesk.meta(),layers={};
  placements((id,key)=>{if(aliases[id]||groups[id])layers[key]=[aliases[id],groups[id]];});
  return {layers,expanded,pins:sourceLibrary.serialize(),scene:sceneDesk.scene()?.name,clipEdits:timeline.serialize(),movie:typeof editorDesk==='undefined'?null:editorDesk.serialize(),
   lighting:typeof lightsDesk==='undefined'?null:lightsDesk.serialize(),
   editableSet:recallSet(),
   performances:motionSequence.serialize(),motion:layerMotion.serialize(),
   performance:streamer.serialize(),
   cues:typeof director==='undefined'?null:director.serialize()};
 }
 async function write(checkpoint,copy,name){
  clearTimeout(timer);
  const old=doc,rev=copy?{}:{id:old?.id,revision:old?.revision};
  dirty=false;
  try{
   const result=await call('save',{...rev,open:ticket,copy,title:name||title,edit:snapshot(),checkpoint});
   if(doc!==old)throw Error('Project changed while saving.');
   doc=result;error='';failures=0;title=result.title;
   if(last().lastProduction!==doc.id){last().lastProduction=doc.id;saveSettings();}
  }catch(e){
   dirty=true;error=String(e.message||e);
   autosave([2,5,15,30][Math.min(failures++,3)]*1000);
   throw e;
  }
 }
 async function save(checkpoint=false,copy=false,name=''){
  if(!available())return;
  const previous=ticket,previousId=doc?.id;
  if(recovery||loading||!ready)throw Error('Saving is paused until the project opens.');
  while(request)try{await request;}catch(e){if(!copy)throw e;}
  if(recovery||loading||previous!==ticket||previousId&&doc?.id!==previousId)
   throw Error('Project changed before this save. Check the active project.');
  if(!dirty&&!checkpoint&&!copy&&!name)return doc;
  const began=performance.now();
  request=write(checkpoint,copy,name);
  const stood=performance.now()-began;paint();
  try{await request;pace.saved(stood,performance.now()-began);room.tell();}
  finally{request=null;paint();}
  return doc;
 }
 async function finishDrafts(){
  await roomTools.drain();await webGraphics.drain();await grading.drain();
  await unsavedEdits.check();
 }
 async function finishEdits(){
  if(loading||recovery)throw Error('Saving is paused until the project opens.');
  // These keep a change that fails, so let them settle before the others.
  await roomTools.drain();await webGraphics.drain();await grading.drain();
  if(typeof shotDesk!=='undefined')await shotDesk.flushSet?.();
  if(edits.size)await Promise.all([...edits]);
  await sceneDesk.drain();
  if(typeof editorDesk!=='undefined')await editorDesk.drain?.();
  await layerMotion.drain();
  timeline.drain();
  if(edits.size||sceneDesk.busy())throw Error('Finish the current edit first.');
 }
 async function flush(){
  if(!available())return;
  await finishEdits();
  await save();
 }
 async function checkpoint(silent=false){
  if(!available())return;
  if(loading||recovery||preparing)throw Error('Wait for the project to open.');
  await flush();await save(true);if(silent!==true)toast('Saved a version of '+title);
 }
 function showError(e){error=String(e.message||e);paint();toast(error);}
 async function display(data){
  const aliases={},groups={};
  placements((id,key)=>{
   const [name,group]=data.layers?.[key]||[];
   if(name)aliases[id]=name;if(group)groups[id]=group;
  });
  openSet=typeof editableSetSession!=='undefined'?editableSetSession.reference(data.editableSet):null;
  sourceLibrary.restore(data.pins);
  sceneDesk.restore({aliases,groups,expanded:data.expanded});
  state.selected=state.micSoloId=state.sourceSoloId=state.micSoloSaved=state.sourceSoloSaved=null;
  state.scale=false;selectContext('studio','Studio');
  unsavedEdits.reset();grading.resetProject();roomTools.resetProject();studioSidebar.clearOffers();
  for(const id of ['logiccutFile','exportFile'])$(id).value='';
  state.clipDisabled=false;await syncClip(true);
  timeline.restore(data.clipEdits);
  if(typeof editorDesk!=='undefined')await editorDesk.restore(data.movie);
  if(typeof lightsDesk!=='undefined')lightsDesk.restore(data.lighting);
  if(typeof director!=='undefined')director.restore(data.cues);
  motionSequence.restore(data.performances);layerMotion.restore(data.motion);
  streamer.restore(data.performance);
  webGraphics.synchronize(true);
  const target=state.studio.scenes.find(s=>s.name===data.scene);
  if(target)sceneDesk.restore({scene:target.id});
  await sources.reset();await mixer.reset();panels.broadcast();
 }
 function dismissRecovery(){
  dialog?.close();dialog?.remove();dialog=null;
 }
 function recover(){
  if(!recovery||loading)return;
  const hold=recovery;
  dismissRecovery();closeModal();
  const d=dialog=node('dialog','project-recovery'),actions=node('div','project-recovery-actions');
  d.id='projectRecovery';d.setAttribute('aria-labelledby','recoveryHeading');d.setAttribute('aria-describedby','recoveryReason');
  const h=node('h2','','Saving paused');h.id='recoveryHeading';
  const info=node('p','','Studio couldn’t open this project completely. Your saved projects haven’t changed. Choose a project to resume editing.');
  const why=node('p','muted',hold.reason);why.id='recoveryReason';
  const list=node('div','project-recover-list');list.setAttribute('aria-label','Saved projects');
  const add=(text,fn,primary=false)=>roomTools.action(text,text,null,fn,primary?'commit':'');
  const retry=async()=>{
   if(loading||preparing)return;
   await open(hold.id,hold.version,hold.name);
  };
  if(doc&&doc.id!==hold.id)actions.append(add('Reopen '+doc.title,()=>open(doc.id),true));
  actions.append(add('Try again',retry,!actions.children.length),add('New project',()=>open()),add('Quit',()=>close()));
  d.append(h,info,why,actions,list);
  d.oncancel=e=>e.preventDefault();
  d.addEventListener('keydown',e=>e.stopPropagation());
  document.body.append(d);d.showModal();
  call('list').then(({projects,unreadable})=>{
   if(dialog!==d)return;
   for(const p of projects.filter(p=>p.native===(state.studio.obs_mode==='native')).slice(0,150)){
    list.append(add(p.title,()=>open(p.id)));
   }
   if(unreadable)list.append(node('small','muted','Some projects could not be read. Check your account and file permissions.'));
  }).catch(()=>{list.textContent='The project library is unavailable. Check file permissions and try again.';});
 }
 function previewState(value){
  if(!available()||loading||recovery||!ready||value===undefined||monitor===!!value)return;
  monitor=!!value;previewNotice();
 }
 function previewNotice(){
  $('retryProgramPreview')?.remove();
  if(!monitor)return;
  const b=roomTools.action('Retry preview','Project opened. Restart the program preview.','play',async()=>{
   b.disabled=true;
   try{
    await call('retry_preview',{id:doc?.id,open:ticket});
    await refreshStudio();monitor=false;b.remove();toast('Preview restarted');
   }catch{toast('Preview is still unavailable. Your project is open.');}
   finally{b.disabled=false;}
  });
  b.id='retryProgramPreview';$('projectStatus').after(b);
  toast('Project opened. The preview is unavailable. Choose Retry preview to reconnect.');
 }
 const launching=id=>!!(recovery?.startup&&recovery.id===id);
 async function open(id=null,version=null,name='',startup=false){
  if(!available()||loading||preparing)return;
  if(live())throw Error('Stop active outputs before opening another project.');
  if(closing)throw Error('Studio is closing.');
  // Reserve the gesture before the first await. Finish A while it is still
  // the only writable document. Failed drains leave A in place for retry.
  preparing=true;
  try{
   if(!startup&&!recovery){
    if(!$('countdown').hidden)throw Error('Finish or cancel the countdown first.');
    if(typeof crewDesk!=='undefined'&&crewDesk.connected())throw Error('End the shared session before changing projects.');
    await holdWindows();
    panels.hide(false);animationDesk.leave();if(typeof lightsDesk!=='undefined')await lightsDesk.disarm();await layerMotion.stop();await flush();
    await unsavedEdits.check();if(dirty)await save();
    if(request||dirty||edits.size||sceneDesk.busy())throw Error('Finish your current edit and try again.');
   }
   if(live())throw Error('Stop active outputs before opening another project.');
   loading=true;clearTimeout(timer);paint();
  }catch(e){
   await resumeWindows();if(e.unsaved){unsavedEdits.review();return;}throw e;
  }finally{preparing=false;}
  let success=false;
  try{
   for(const key of ['designStream','livePreviewImg','scenePreviewImg'])$(key)?.removeAttribute('src');
   // Trying a failed startup again is still startup. Cameras stay off.
   const data=await call(id?'open':'new',{id,version,startup:launching(id)||startup});
   const next=version?null:data.summary;
   const nextTitle=(name||(version?data.summary.title+' · Restored':next?.title)||'Untitled project').slice(0,120);
   if(!data.open||id&&data.summary?.id!==id)throw Error('Project information was incomplete.');
   animationDesk.dispose();sceneDesk.clear();chatOverlay.reset();studioCopilot.projectChanged();
   await fullRefresh();
   await display(data.edit||{});
   await call('activate',{open:data.open,id:next?.id||null});
   // These assignments form a single commit. Never yield between the
   // document identity, its loaded editors and its active save ticket.
   doc=next;ticket=data.open;title=nextTitle;error='';dirty=false;failures=0;
   monitor=data.preview_ready===false;recovery=null;success=true;
   windowsHeld=false;panels.resume(true);
   dismissRecovery();
  }catch(e){
   clearTimeout(timer);
   const reason=String(e?.message||e||'The project could not be read.');
   recovery={id,version,name,reason,startup:startup||launching(id)};error=reason;throw e;
  }finally{
   loading=false;paint();
   if(!success)recover();
  }
  if(!startup){closeModal();showRoom('design');}
  if(doc){last().lastProduction=doc.id;saveSettings();}
  else{dirty=true;await save();}
  if(!startup)toast(version?'Opened a separate copy of this version':'Opened '+title);
  previewNotice();
 }
 async function boot(){
  if(!available())return;
  if(last().lastProduction&&last().restoreProduction!==false){
   try{await open(last().lastProduction,null,'',true);}
   catch(e){toast('Could not reopen your last project. '+String(e.message||e));}
  }
  ready=true;paint();
 }
 // With no project to reopen, bring back the exact camera used last, and only
 // when asked. A phone waits for Connect because it can't be listed first.
 async function reconnectCamera(){
  const last=state.settings.lastCamera;
  if(!ready||doc||recovery||!state.settings.reconnectCamera||last?.kind!=='dshow_input')return;
  try{
   await native('studio_phase6',{op:'device_route',args:{kind:'camera',device_id:last.id,scene:state.studio.active_scene,mode:'switch'},project:ticket});
   await fullRefresh();
  }catch{}
 }
 function namePrompt(mode){
  if(recovery)return recover();
  if(loading||preparing)return;
  const form=node('form','project-name'),input=node('input'),row=node('div','project-line');
  const label={new:'New project',rename:'Rename project',copy:'Save a copy'}[mode];
  input.type='text';input.placeholder='Project name';input.maxLength=120;
  input.value=mode==='copy'?(title.slice(0,113)+' · Copy'):mode==='rename'?title:'';
  input.setAttribute('aria-label','Project name');input.required=true;
  const ok=button(mode==='new'?'Create':mode==='copy'?'Save copy':'Rename',label,null);
  ok.type='submit';ok.onclick=null;ok.className='commit';ok.disabled=!input.value.trim();
  input.oninput=()=>{ok.disabled=!input.value.trim();};
  form.onsubmit=guarded(async e=>{
   e.preventDefault();const text=input.value.trim();if(!text||ok.disabled||closing||loading||preparing)return;
   ok.disabled=true;
   try{
    if(mode==='new')await open(null,null,text);
    else{
     if(mode!=='copy'){await flush();await save(true,false,text);}
     else{
      preparing=true;clearTimeout(timer);
      try{
       await holdWindows();
       await finishEdits();await unsavedEdits.check();
       await save(true,true,text);
      }catch(e){if(e.unsaved){unsavedEdits.review();return;}throw e;}
      finally{preparing=false;await resumeWindows();}
     }
     if(form.isConnected)closeModal();
     toast('Saved '+text);
    }
   }finally{ok.disabled=false;}
  });
  row.append(input,ok);form.append(row,node('p','muted',mode==='new'?'Start with one empty scene. Your current project stays in this library.':'Studio keeps the original media in place.'));
  modal(label,form,{width:360,home:'#projectButton'});input.focus();input.select();
 }
 // Works when the library itself can't be written, for example because the disk is full.
 async function copyElsewhere(){
  await finishEdits();
  return native('studio_save_project_copy',{args:{title,edit:snapshot(true),open:ticket,id:doc?.id}});
 }
 const failed=()=>!!error&&dirty&&!recovery;
 async function rescue(){
  if(await copyElsewhere())toast('A copy is saved. To use it later, choose Open file in Projects.');
 }
 async function openFile(){
  const added=await native('studio_open_project_file');
  if(added)await open(added.id);
 }
 async function library(versions=false){
  if(recovery)return recover();
  if(!available()||loading||preparing)return;
  studioHeader.close();closePalette();
  const {action,field,flag}=roomTools;
  const wrap=node('div','projects'),top=node('div','project-line'),rows=node('div','project-cards');
  const heading=node('div','project-label');
  heading.append(node('strong','',title),node('small','muted',!failed()&&error||status()+(doc?' · '+time(doc.updated):'')));
  top.append(heading);
  if(versions){
   top.append(action('All projects','All projects','layers',()=>library()));
   wrap.append(top,node('p','muted','Open a saved version as a new copy. Your current project stays here.'));
  }else{
   top.append(action('','Rename project','M3 21l5-1L21 7l-4-4L4 16zM14 6l4 4',()=>namePrompt('rename')),
    action('New project','New project','add',()=>namePrompt('new'),'commit'));
   const line=node('div','project-line project-options');
   const versionsButton=action('Versions','Version history',clock,()=>library(true));versionsButton.disabled=!doc;
   line.append(action('Save version','Save version','M4 3h13l3 3v15H4zM8 3v6h8V3M8 20v-6h8v6',async()=>{await checkpoint();await library(true);}),
    versionsButton,action('Save a copy','Save a copy','M8 8h12v12H8zM4 16V4h12',()=>namePrompt('copy')),
    action('Open file','Open a project file saved elsewhere',mediaFolder,openFile));
   wrap.append(top);
   if(failed()){
    const trouble=node('div','project-line project-trouble');
    trouble.append(node('p','source-error',error),action('Save a copy elsewhere','Save a copy elsewhere',null,rescue));
    wrap.append(trouble);
   }
   for(const words of [pace.words(),room.words()])if(words)wrap.append(node('p','muted',words));
   wrap.append(line);
  }
  const find=node('input','project-find');find.type='search';find.placeholder='Search projects';find.setAttribute('aria-label','Search projects');
  if(!versions)wrap.append(find);
  rows.append(node('p','muted','Opening library…'));wrap.append(rows);
  if(!versions)wrap.append(field('Reopen last project',flag(last().restoreProduction!==false,v=>{last().restoreProduction=v;saveSettings();}),'Autosaves on this PC. Original media stays in place.'));
  modal(versions?'Version history':'Projects',wrap,{width:460,tall:460,home:'#projectButton'});
  const result=await call(versions?'history':'list',{id:doc?.id});
  const all=result.projects.filter(p=>p.native===(state.studio.obs_mode==='native'));
  const draw=()=>{
   rows.replaceChildren();
   const views=all.filter(v=>v.title.toLowerCase().includes(find.value.trim().toLowerCase()));
   for(const p of views.slice(0,150)){
    const current=!versions&&p.id===doc?.id;
    const b=action('',(versions?'Open copy from '+time(p.updated):'Open '+p.title),versions?clock:mediaFolder,()=>current?closeModal():open(p.id,versions?p.revision:null),'project-entry');
    const who=node('div','project-label');
    const count=p.scenes+' scene'+(p.scenes===1?'':'s');
    who.append(node('span','',versions?time(p.updated):p.title),node('small','muted',(versions?p.title:time(p.updated))+' · '+count));
    b.append(who,node('small',current?'project-here':'muted',current?'Open':versions?'Open copy':''));
    rows.append(b);
   }
   if(!views.length)rows.append(node('p','muted',versions?'Save a version to return to it later.':find.value?'No matching projects.':'Your projects will appear here as you work.'));
   if(views.length>150)rows.append(node('small','muted','Search to narrow these results.'));
   if(result.unreadable)rows.append(node('small','source-error','Some projects could not be read in this Windows account.'));
  };
  draw();find.oninput=draw;
 }
 // Every output gets its own attempt, so one that fails can't keep another
 // on air. The recording is last because finishing its file takes longest.
 async function stopOutputs(){
  const failed=[];
  const attempt=async(name,active,stop)=>{
   if(!active())return;
   try{await stop();}catch(e){failed.push(name+': '+plainError(e));}
  };
  const s=()=>state.studio?.studio?.status||{},rec=()=>state.studio?.recording;
  const recording=rec()?.active||rec()?.finalize_pending;
  await attempt('Stream',()=>state.streaming,async()=>renderDestinations(await api('destination_stop')));
  await attempt('Virtual camera',()=>s().virtual_cam?.active,()=>tool('obs_stop_virtual_cam'));
  await attempt('Replay',()=>state.replay||s().replay_buffer?.active,async()=>{await tool('obs_stop_replay_buffer');state.replay=false;});
  for(let n=0;togglingRecord&&n<150;n++)await new Promise(done=>setTimeout(done,100));
  await attempt('Recording',()=>rec()?.active||rec()?.finalize_pending,toggleRecord);
  await refreshStudio().catch(e=>failed.push(plainError(e)));
  if(recording&&(rec()?.active||rec()?.finalize_pending||rec()?.error))
   failed.push('Recording: '+(rec().error||'The last recording is not finished.')+' Its file stays in the recordings folder.');
  if(live()&&!failed.length)failed.push('An output is still active.');
  return [...new Set(failed)];
 }
 async function close(skip=false){
  if(closing)return;
  // Nothing may go on air behind a closing window. A start that was already
  // sent is waited for, so that it is seen below.
  liveDesk.cancel();
  if(loading||preparing||!ready){toast('Wait for the project to finish opening.');return;}
  if(liveDesk.starting()){
   closing=true;
   try{await liveDesk.starting();}catch{}finally{closing=false;}
  }
  if(live()&&!skip){
   const note=node('div','project-name');
   note.append(node('p','','Keep Studio open to continue the current output.'),roomTools.action('Stop outputs and quit','Stop outputs and quit',null,()=>close(true),'commit'));
   modal('Outputs are active',note);return;
  }
  closing=true;
  // Until every pending edit has landed, nobody can say the project is saved.
  let outputs=[],settled=!!recovery;
  const focused=document.activeElement,wasInert=document.body.inert;
  try{
   // Outputs stop before anything that could keep Studio open.
   if(skip===true){closeModal();outputs=await stopOutputs();}
   // Stop accepting new gestures while drains are running. Existing
   // native requests and detached panels may still finish asynchronously.
   if(!recovery)await editorDesk.beforeClose();
   document.body.inert=true;
   if(!recovery){await holdWindows();await finishDrafts();}
   if(recovery){if(outputs.length)throw Error(outputs.join(' '));clearTimeout(timer);clearTimeout(saveTimer);finalizing=true;await native('studio_window_close');return;}
   panels.hide(false);animationDesk.leave();if(typeof lightsDesk!=='undefined')await lightsDesk.disarm();await layerMotion.stop();await flush();clearTimeout(saveTimer);
   // A layout preference that can't be written never holds the window open.
   if(state.settings)await studioSafety.preferences().catch(()=>new Promise(done=>setTimeout(done,400)).then(()=>studioSafety.preferences())).catch(()=>{});
   // A previous write finishing during preferences may have dirtied the
   // production again. Flush that exact edit, or stay open for recovery.
   await finishEdits();await unsavedEdits.check();settled=true;
   if(request||dirty)await save();
   if(request||dirty||sceneDesk.busy()||edits.size)throw Error('An edit changed while closing. Save it and try again.');
   if(outputs.length)throw Error(outputs.join(' '));
   clearTimeout(timer);finalizing=true;
   await native('studio_window_close');
  }catch(e){
   closing=finalizing=false;document.body.inert=wasInert;
   if(!recovery)await resumeWindows();
   if(focused?.isConnected)focused.focus({preventScroll:true});
   if(dirty)autosave(2000);
   if(e.unsaved){unsavedEdits.review();if(outputs.length)toast(outputs.join(' '),true);}
   else if(e.exporting)showError(outputs.length?Error([plainError(e),...outputs].join(' ')):e);
   else closeFailed([...new Set([plainError(e),...outputs])].join(' '),settled);
  }
 }
 // Leaving is always possible. Nothing is discarded unless the person says so.
 function closeFailed(reason,settled=false){
  dialog?.remove();closeModal();
  const d=dialog=node('dialog','project-recovery'),actions=node('div','project-recovery-actions');
  d.id='closeFailed';d.setAttribute('aria-labelledby','closeHeading');d.setAttribute('aria-describedby','closeReason');
  const h=node('h2','',dirty?'Your project isn’t saved':settled?'Studio couldn’t finish closing':'Some changes may not be saved');h.id='closeHeading';
  const describe=()=>{
   const take=state.studio?.recording,unfinished=take?.finalize_pending&&!take.active;
   return unfinished?'Recording has stopped, but Studio hasn’t finished saving its details.'+(dirty?' Your latest changes to “'+title+'” aren’t saved either.':settled?' “'+title+'” is saved.':' A change to “'+title+'” may not be saved either.'):
   live()?'An output is still active. Try again to stop it and save “'+title+'”.':
   dirty?'Nothing is recording or streaming. Your latest changes to “'+title+'” are only in this window.':
   settled?'Nothing is recording or streaming. “'+title+'” is saved.':
   'Nothing is recording or streaming. A change to “'+title+'” is still unfinished.';
  };
  const info=node('p','',describe());
  // An output can end or start while this is open.
  let copied=false;
  const watch=setInterval(()=>{if(!copied&&info.textContent!==describe())info.textContent=describe();},400);
  const why=node('p','muted',reason);why.id='closeReason';why.setAttribute('role','status');
  const buttons=[];
  const add=(text,fn,primary)=>{
   const b=roomTools.action(text,text,null,async()=>{
    for(const other of buttons)other.disabled=true;
    try{await fn(b);}
    catch(error){why.textContent=plainError(error);}
    finally{for(const other of buttons)other.disabled=false;}
   },primary?'commit':'');
   buttons.push(b);actions.append(b);return b;
  };
  add('Retry',()=>{dismissRecovery();return close(live());},true);
  let quit;
  if(dirty||!settled)add('Save a copy elsewhere',async()=>{
   const path=await copyElsewhere();
   if(!path)return;
   copied=true;h.textContent='A copy is saved';info.textContent='You can quit now. To use this copy later, choose Open file in Projects.'+(settled?'':' It doesn’t include the unfinished change.');why.textContent=path;
   quit.textContent='Quit';quit.setAttribute('aria-label','Quit');quit.focus();
  });
  quit=add(dirty||!settled?'Quit without saving':'Quit anyway',leave);
  add('Keep working',()=>d.close());
  d.append(h,info,why,actions);
  d.addEventListener('keydown',event=>event.stopPropagation());
  d.onclose=()=>{clearInterval(watch);if(dialog===d){dismissRecovery();recover();if(dirty)autosave(2000);}};
  document.body.append(d);d.showModal();
 }
 // The person chose to leave. Try to stop anything still running, keep their
 // preferences if possible, and never let either one hold the window open.
 async function leave(){
  if(closing)return;
  closing=true;
  try{
   if(live())await stopOutputs();
   clearTimeout(timer);clearTimeout(saveTimer);
   await studioSafety.preferences().catch(()=>{});
   finalizing=true;
   await native('studio_window_close',{discard:true});
  }catch(e){
   closing=finalizing=false;
   if(dirty)autosave(5000);
   throw e;
  }
 }
 function install(){
  if(!available())return;
  const status=node('button');status.id='projectStatus';status.append(roomTools.icon(mediaFolder),node('span'),node('small'));
  status.onclick=guarded(()=>library());$('backendStatus').after(status);
  if(window.__TAURI__?.event)window.__TAURI__.event.listen('studio-close-request',()=>guarded(close)()).then(()=>native('studio_close_ready')).catch(toast);
 }
 function commands(add){
  if(!available())return;
  add('Projects','File',()=>library(),'recent|open project|history|recover','projects');
  add('New project','File',()=>namePrompt('new'),'create|blank|empty');
  add('Save version','File',checkpoint,'checkpoint|save project','save_version');
  add('Save a copy','File',()=>namePrompt('copy'),'save as|duplicate project');
 }
 function sceneChange(action,args={}){
  if(!available()||!ready||loading||recovery||closing||preparing)throw Error('Finish opening a project first.');
  return call(action,{...args,id:doc?.id,open:ticket});
 }
 const leaving=()=>closing||dialog?.id==='closeFailed';
 return {editableSetAccess,leaving,available,install,invoke,stay,windowEdits,changesProject,windowTicket:()=>ticket,bindWindow,drainWindow,sceneChange,previewState,commands,library,touch,observe,boot,reconnectCamera,close,flush,save,checkpoint,open,namePrompt,summary:()=>doc,title:()=>title,loading:()=>loading||!!recovery,switching:()=>loading||preparing||!!recovery,paused:()=>!!recovery,dirty:()=>dirty,failed,rescue};
})();
