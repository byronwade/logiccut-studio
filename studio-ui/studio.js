'use strict';
const $=id=>document.getElementById(id),native=window.__TAURI_INTERNALS__?.invoke;
const capability=new URLSearchParams(location.hash.slice(1)).get('token')||sessionStorage.getItem('studio-capability');
if(capability){sessionStorage.setItem('studio-capability',capability);history.replaceState(null,'',location.pathname);}
const state={room:'inputs',context:{kind:'studio',name:'Studio'},proposal:null,jobsKey:'',jobData:{},history:[],boot:null,studio:null,settings:null,scale:false,kind:'',selected:null,streaming:false,replay:false,sourceSoloId:null,micSoloId:null,sourceSoloSaved:null,micSoloSaved:null,cards:new Map(),paletteIndex:0,commands:[],filtered:[],preview:null,closed:false};
async function api(op,args={},owner){if(native)return projectDesk.invoke(op,args,owner);const r=await fetch('/api',{method:'POST',headers:{'Content-Type':'application/json','X-Studio-Token':capability||''},body:JSON.stringify({op,args})});if(!r.ok)throw Error(`Studio server returned ${r.status}`);const v=await r.json();if(!v.ok)throw Error(v.error);return v.result;}
let toastTimer,saveTimer;
function toast(text){$('toast').textContent=String(text).replace(/\bOBS(?: Studio)?\b/g,'capture runtime');$('toast').hidden=false;clearTimeout(toastTimer);toastTimer=setTimeout(()=>$('toast').hidden=true,4500);}
function guarded(fn){return async(...a)=>{try{return await fn(...a)}catch(e){toast(e.message||e);}}}
function bind(id,fn){$(id).onclick=guarded(fn);}
function node(tag,className,text){const n=document.createElement(tag);if(className)n.className=className;if(text!==undefined)n.textContent=text;return n;}
function button(text,label,action,pressed){const b=node('button','',text);b.type='button';if(label)b.setAttribute('aria-label',label);if(pressed!==undefined)b.setAttribute('aria-pressed',String(pressed));b.onclick=guarded(action);return b;}
function setText(id,value){const n=$(id);if(n.textContent!==String(value))n.textContent=String(value);}
function saveSettings(){if(panels.mode)return;panels.preferences();clearTimeout(saveTimer);if(!studioSafety.settingsReadOnly())saveTimer=setTimeout(guarded(studioSafety.preferences),220);}
class VirtualList{
 constructor(element,height,load,render){this.el=element;this.height=height;this.total=0;this.load=load;this.row=render;this.generation=0;this.scheduled=false;this.lastKey='';this.spacer=node('div','virtual-spacer');this.rows=node('div','virtual-rows');this.spacer.append(this.rows);element.replaceChildren(this.spacer);
 this.empty=node('div','list-empty');this.empty.hidden=true;
 const isSource=element.id==='sourceList';
 this.empty.append(node('span'),button('','',()=>{
  if(this.onEmpty)return this.onEmpty();
  if(this.filtered){
   $(isSource?'sourceSearch':'mixerSearch').value='';
   if(isSource)$('sourceFilters').querySelector('[data-kind=""]').click();
   else this.reset();
  }else $(isSource?'addSource':'microphonePicker').click();
 }));
 element.append(this.empty);element.onscroll=()=>{if(!this.scheduled){this.scheduled=true;requestAnimationFrame(()=>{this.scheduled=false;this.draw();});}};this.observer=new ResizeObserver(()=>this.draw());this.observer.observe(element);}
 fitMixerRows(){
  const h=this.el.clientHeight;
  if(h<48)return;
  const narrow=this.el.clientWidth<=470;
  const min=narrow?60:48;
  const target=narrow?72:({compact:49,comfortable:58,spacious:68}[document.documentElement.dataset.density]||58);
  const count=Math.max(1,Math.min(Math.floor(h/min),Math.round(h/target)));
  const next=Math.floor(64*h/count)/64;
  if(next===this.height)return;
  const first=Math.round(this.el.scrollTop/this.height);
  this.height=next;
  this.el.style.setProperty('--channel-height',next+'px');
  this.spacer.style.height=this.total*next+'px';
  this.el.scrollTop=first*next;
 }
 async draw(force=false){
  if(!this.el.getClientRects().length)return;
  if(this.el.id==='mixerList')this.fitMixerRows();
  const generation=++this.generation;const offset=Math.max(0,Math.floor(this.el.scrollTop/this.height)-3),limit=Math.ceil(this.el.clientHeight/this.height)+6;const data=await this.load(offset,limit);if(generation!==this.generation)return;this.total=data.total;
 if(this.el.id==='mixerList'){
  const empty=!data.total&&!$('mixerSearch').value;
  $('mixer').classList.toggle('no-channels',empty);
  $('foldMix').disabled=empty;
  $('connectAudio').hidden=!empty;
 }
 this.empty.hidden=data.total!==0;
 if(this.renderEmpty)this.renderEmpty(data.total);
 else if(!data.total){
  const isSource=this.el.id==='sourceList';
  this.filtered=!!($(isSource?'sourceSearch':'mixerSearch').value||(isSource&&state.kind));
  const title=this.filtered?'No matches':isSource?'No sources in this scene':'No audio inputs';
  const action=this.filtered?'Clear filters':isSource?'Add source':'Connect microphone';
  if(this.empty.firstChild.textContent!==title)this.empty.firstChild.textContent=title;
  if(this.empty.lastChild.textContent!==action)this.empty.lastChild.textContent=action;
 }
 this.spacer.style.height=data.total*this.height+'px';this.rows.style.transform=`translateY(${offset*this.height}px)`;const key=JSON.stringify([offset,data.rows]);if(force||key!==this.lastKey){this.lastKey=key;
 const focused=this.rows.contains(document.activeElement)?document.activeElement:null;
 const id=focused?.closest('[data-id]')?.dataset.id;
 const label=focused?.getAttribute('aria-label');
 this.rows.replaceChildren(...data.rows.map(r=>this.row(r)));
 if(id){
  const fresh=[...this.rows.children].find(row=>row.dataset.id===id);
  const child=fresh&&[...fresh.querySelectorAll('[aria-label]')].find(control=>control.getAttribute('aria-label')===label);
  (child||fresh)?.focus({preventScroll:true});
 }}this.el.dataset.total=data.total;this.el.dataset.rendered=data.rows.length;}
 reset(){this.el.scrollTop=0;return this.draw(true);}
 destroy(){this.observer.disconnect();}
}
function current(){return state.studio?.scenes.find(s=>s.name===state.studio.active_scene)||state.studio?.scenes[0];}
function sourceType(s){if(s.kind?.custom==='wasapi_process_output_capture')return 'audio';if(typeof s.kind==='object')return s.kind?.custom==='logiccut_graphic'?'graphic':s.kind?.custom||'layer';return s.kind==='camera_dshow'||s.kind==='droid_cam'||s.kind==='droidcam'||s.kind==='camera'?'camera':s.kind?.includes('audio')||s.kind==='microphone'?'audio':s.kind||'source';}
function liveSources(){return(current()?.items||[]).map(i=>({...i.source,visible:i.transform.visible,locked:state.studio?.studio?.status?.scene_items?.[i.id]?.locked||false,item:i}));}
function liveMics(){const rows=(state.studio?.studio?.audio_sources||[]).filter(s=>s.kind==='audio_input'||s.kind==='audio_output'||appAudio.app(s));return rows.map(s=>({...s,muted:s.audio.muted,tracks:s.audio.tracks,group:appAudio.app(s)?appAudio.label(s):s.kind==='audio_input'?'Microphone':'Desktop',solo:state.micSoloId===s.id}));}
async function sourceWindow(offset,limit){const query=$('sourceSearch').value;if(state.scale)return api('scale_window',{kind:state.kind==='audio'?'microphone':state.kind,query,offset,limit});const rows=liveSources().filter(s=>(!state.kind||sourceType(s)===state.kind)&&(s.name+' '+sourceType(s)).toLowerCase().includes(query.toLowerCase()));return{total:rows.length,rows:rows.slice(offset,offset+limit)};}
async function micWindow(offset,limit){const query=$('mixerSearch').value;if(state.scale)return api('scale_window',{kind:'microphone',query,offset,limit});const rows=liveMics().filter(s=>s.name.toLowerCase().includes(query.toLowerCase()));return{total:rows.length,rows:rows.slice(offset,offset+limit)};}
async function tool(name,args={}){if(name==='obs_set_studio_mode'&&args.enabled===false){$('scenePreviewImg').removeAttribute('src');delete $('scenePreviewImg').dataset.url;await new Promise(requestAnimationFrame);}const result=await api('tool',{tool:name,arguments:args});if(['obs_create_scene','obs_add_source','obs_import_scene_collection','obs_connect_microphone'].includes(name))await fullRefresh();else await refreshStudio();return result;}
// An answer that was asked for before a scene change is old. It would show the old scene for a moment.
async function refreshStudio(){const turn=director.turns(),p=await api('preview');if(turn!==director.turns())return refreshStudio();state.preview=p;projectDesk.previewState(p.preview_unavailable);projectDesk.windowEdits(p.window_edits);if(state.studio){state.studio.active_scene=p.scene;state.studio.recording=p.recording;state.studio.studio.status=p.studio?.status||state.studio.studio.status;state.studio.studio.transitions=p.studio?.transitions||state.studio.studio.transitions;if(p.layers){const scene=state.studio.scenes.find(s=>s.name===p.scene);if(scene)scene.items=p.layers;}}settingsPage.remember();applyPreview(p);}
async function fullRefresh(){const turn=director.turns(),boot=await api('bootstrap');if(turn!==director.turns())return fullRefresh();state.boot=boot;studioSafety.storage(state.boot.storage);state.studio=state.boot.studio;sourceLibrary.reconcile();renderStudio();await refreshStudio();if(state.boot.destinations)renderDestinations(state.boot.destinations);}
function sourceRow(s){const r=node('div','source-row');r.dataset.id=s.id;r.tabIndex=0;r.setAttribute('role','group');r.setAttribute('aria-label',s.name);decorate(r,sourceType(s),s.name,s.id);const name=node('div','source-name');name.title=s.name;name.append(node('strong','',s.name),node('small','',s.group||roomTools.nameOf(s)));r.append(sourceGlyph(s),name);r.onclick=()=>selectSource(s);
 r.ondblclick=e=>{if(!e.target.closest('button'))roomTools.properties(s);};
 r.title=s.name+' · Double-click for settings';
 r.classList.toggle('selected-source',state.selected?.id===s.id);
 if(state.selected?.id===s.id)r.setAttribute('aria-current','true');
 r.onkeydown=e=>{
  if(e.target!==r)return;
  if(e.key==='Enter'||e.key===' '){e.preventDefault();selectSource(s);if(e.key==='Enter')roomTools.properties(s);}
  if(e.key==='Delete'&&!state.scale&&!s.locked){
   e.preventDefault();openContext(r,0,0);$('contextPop').querySelector('.danger')?.click();
  }
  if(e.key==='ArrowDown'||e.key==='ArrowUp'){
   e.preventDefault();
   const target=e.key==='ArrowDown'?r.nextElementSibling:r.previousElementSibling;
   if(target){target.focus({preventScroll:true});target.scrollIntoView({block:'nearest'});}
  }
 };
 for(const [text,label,patch,pressed] of [['◉','Toggle visibility',{visible:s.visible===false},s.visible!==false],['L','Toggle lock',{locked:!s.locked},s.locked===true],['S','Solo source',null,sourceType(s)==='audio'?state.micSoloId===s.id:state.sourceSoloId===s.id]]){const b=button(text,label+' '+s.name,async e=>{e.stopPropagation();if(state.scale){toast('Scale fixtures: visibility and locks are not capture controls');return;}if(patch){await tool('obs_set_scene_item_state',{scene:current().name,source:s.name,state:patch});}else{await soloSource(s);}await sources.draw(true);},pressed);
 b.title=b.getAttribute('aria-label');
 if(patch){
  const svg=document.createElementNS('http://www.w3.org/2000/svg','svg');
  svg.classList.add('glyph');svg.setAttribute('viewBox','0 0 24 24');svg.setAttribute('aria-hidden','true');
  const path=document.createElementNS(svg.namespaceURI,'path');
  path.setAttribute('d',label==='Toggle visibility'
   ?'M2 12Q12 -3 22 12Q12 27 2 12M9 12a3 3 0 1 0 6 0 3 3 0 1 0-6 0'+(pressed?'':'M3 3l18 18')
   :'M5 10h14v11H5zM8 10V7a4 4 0 0 1 8 0'+(pressed?'v3':'')+'M12 14v3');
  svg.append(path);b.replaceChildren(svg);
 }
 r.append(b);}
 if(!state.scale){
  const more=roomTools.action('','More actions for '+s.name,'more',e=>{
   e.stopPropagation();openContext(r);
  },'source-more');
  more.setAttribute('aria-haspopup','menu');r.append(more);
 }
 return r;
}
function selectSource(s){
 state.selected=s;
 for(const row of $('sourceList').querySelectorAll('.source-row')){
  const on=row.dataset.id===String(s.id);row.classList.toggle('selected-source',on);
  if(on)row.setAttribute('aria-current','true');else row.removeAttribute('aria-current');
 }
 selectContext(sourceType(s),s.name,s.id);
 if(state.room==='color')grading.target(s);
 else if(panels.current()==='source'||panels.has('source'))roomTools.properties(s);
}
// The mute button of a row. A quick second press always means silence, and it comes after the first one: whoever turned a
// microphone on by mistake presses again at once. An app never comes on with one press, so there is nothing to take back.
const mutePresses=new Map();
function pressMute(s,e){
 const again=e?.detail>1,first=mutePresses.get(s.id);
 if(again&&appAudio.app(s))return;
 // What is true when its turn comes counts. The row can still show how it was before.
 const muted=()=>state.studio.studio.audio_sources.find(r=>r.id===s.id)?.audio.muted??s.muted;
 const run=Promise.resolve(first).catch(()=>{}).then(()=>patchMic(s,{muted:again||!muted()}));
 mutePresses.set(s.id,run);return run;
}
async function patchMic(s,patch,solo=false){
 if(state.scale){await api('scale_bulk',{ids:[s.id],patch});}
 else{
  if(!solo&&appAudio.app(s)){
   if(patch.muted===true&&appAudio.discord(s))return appAudio.mute();
   const addingLive=patch.tracks?.includes(1)&&!s.audio.tracks.includes(1)&&!s.audio.muted;
   if(patch.muted===false&&s.audio.muted||addingLive)return appAudio.open(s);
  }
  if(!solo&&patch.muted!==undefined)appAudio.cancelSolo();
  const was=state.studio.studio.audio_sources.find(r=>r.id===s.id)?.audio.muted;
  await tool('obs_set_audio_mixer',{source:s.name,patch});
  const original=state.studio.studio.audio_sources.find(r=>r.id===s.id);
  if(original){
   Object.assign(original.audio,patch);
   if(patch.gain_db!==undefined){original.audio.volume_db=patch.gain_db;delete original.audio.gain_db;}
   if(!solo&&original.kind==='audio_input'&&patch.muted!==undefined&&patch.muted!==was){
    if(patch.muted)studioSidebar.forget(s.id);
    toast(studioSidebar.micSays(s.id));
   }
  }
 }
 await mixer.draw(true);panels.refresh();
}
async function soloMic(s){
 if(state.scale)return patchMic(s,{solo:!s.solo});
 const enable=state.micSoloId!==s.id;
 if(enable&&appAudio.app(s)&&(state.micSoloSaved?.get(s.id)??s.muted)){
  appAudio.open(s);return toast('Choose a route before soloing this app.');
 }
 if(!state.micSoloSaved)state.micSoloSaved=state.bulkSoloSaved||new Map(liveMics().map(m=>[m.id,m.muted]));
 state.bulkSoloSaved=null;$('soloAll').setAttribute('aria-pressed','false');
 state.micSoloId=enable?s.id:null;
 const saved=state.micSoloSaved;
 for(const mic of liveMics()){
  if(state.micSoloSaved!==saved)return;
  const muted=enable?mic.id!==s.id:saved.get(mic.id)??mic.muted;
  if(muted!==mic.muted)await patchMic(mic,{muted},true);
 }
 if(!enable)appAudio.cancelSolo();
 await mixer.draw(true);if(s.kind==='audio_input')toast(studioSidebar.micSays());
}
function micRow(s){const r=node('div','mixer-row');r.dataset.id=s.id;decorate(r,'microphone',s.name,s.id);r.onclick=()=>{state.selected=s;selectContext('microphone',s.name,s.id);};const n=node('div','mixer-name');n.append(node('strong','',s.name),node('span','',s.group||'Live input'));const well=node('div','meter-well'),fill=node('div','meter-fill');const hold=node('i','meter-hold');hold.dataset.hold=s.id;well.append(fill,hold);const peak=node('span','peak mono','— dBFS');peak.dataset.peak=s.id;fill.dataset.meter=s.id;r.append(n,well,peak,button(s.muted?'Unmute':'Mute','Mute '+s.name,e=>pressMute(s,e),s.muted),button('S','Solo '+s.name,()=>soloMic(s),s.solo||false));const routes=node('div','route-tracks');for(let i=1;i<=6;i++)routes.append(button(String(i),`Route ${s.name} to track ${i}`,()=>patchMic(s,{tracks:(s.tracks||[]).includes(i)?s.tracks.filter(t=>t!==i):[...(s.tracks||[]),i].sort()}),(s.tracks||[]).includes(i)));r.append(routes);
 n.tabIndex=0;n.setAttribute('role','button');n.title='Monitor '+s.name;
 n.onkeydown=e=>{if(e.key==='Enter'||e.key===' '){e.preventDefault();r.click();}};
 for(const b of r.querySelectorAll('button'))b.title=b.getAttribute('aria-label');
 return r;}
const sources=new VirtualList($('sourceList'),56,sourceWindow,sourceRow),mixer=new VirtualList($('mixerList'),64,micWindow,micRow);
let previewUrl='',lastDecoded=0,lastFresh=0,previewMode='mjpeg',pendingFrame=false,holdFrameUntil=0;
function retainPicture(){const image=$('livePreviewImg'),canvas=$('previewHold');if(!image.naturalWidth)return;try{canvas.width=image.naturalWidth;canvas.height=image.naturalHeight;canvas.getContext('2d').drawImage(image,0,0);holdFrameUntil=performance.now()+600;canvas.hidden=false;}catch{canvas.hidden=true;}}
function applyPreview(p){
 levels.tick(p);
 deviceDesk.tick(p);liveDesk.tick(p);grading.tick();appAudio.tick(p);streamer.tick(p);
 const live=p.obs_live===true&&(!panels.mode||panels.mode==='color');
 const devices=p.connected_cameras||[];
 const held=live?deviceDesk.monitorHeld(p):null;deviceDesk.remember(p);
 $('chooseCapture').hidden=!live;
 $('useC922Quick').hidden=!live||!devices.some(device=>/c922/i.test(device.name));
 $('displayQuick').hidden=!live||!devices.some(device=>device.device_id==='monitor_capture');
 $('monitorStatus').classList.toggle('test',!live);setText('liveStatus',live?(p.has_non_black_frame?'Signal ready':'No signal'):'Test session');setText('backendStatus',live?'LogicCut Studio · native capture':'Studio test backend · synthetic media');setText('cameraBadge',p.active_camera?.name||'No camera selected');const elapsed=p.recording?.active&&!p.recording?.finalize_pending?Math.max(0,Date.now()-Date.parse(p.recording.started_utc)):p.recording?.duration_ms||0;setText('recordClock',new Date(Number.isFinite(elapsed)?elapsed:0).toISOString().slice(11,19));setText('droidcamPicker',p.droidcam_reachable?'DroidCam · reachable':'DroidCam · offline');$('recordButton').textContent=p.recording?.finalize_pending?'Retry Stop':p.recording?.active?'■ Stop recording':'● Record';studioSafety.recording(p.recording);
 if(!editorDesk.active()&&!animationDesk.active()&&['inputs','edit','live','color'].includes(state.room)&&live&&/^http:\/\/127\.0\.0\.1:\d+\/preview\.mjpg(?:\?token=[a-f0-9-]{36})?$/.test(p.preview_url||'')){if(p.preview_url!==previewUrl||!$('livePreviewImg').getAttribute('src')){retainPicture();previewUrl=p.preview_url;previewMode='mjpeg';lastDecoded=performance.now();if(!document.hidden){$('livePreviewImg').src=previewUrl;}}if(p.has_non_black_frame)lastFresh=performance.now();const image=$('livePreviewImg');if(performance.now()-lastDecoded>4000&&image.naturalWidth===0)previewMode='jpeg';if(previewMode==='jpeg'&&!pendingFrame&&!document.hidden){pendingFrame=true;image.src=previewUrl.replace('preview.mjpg','frame.jpg')+'&t='+Date.now();}const fresh=image.naturalWidth>0&&performance.now()-lastFresh<4000;const holding=!fresh&&performance.now()<holdFrameUntil;$('previewHold').hidden=!holding;image.hidden=!fresh;$('monitorStatus').hidden=fresh||holding;
 }else{$('livePreviewImg').hidden=true;$('previewHold').hidden=true;$('monitorStatus').hidden=false;}
 const status=p.camera_status||'Waiting for camera';
 const phone=!!p.droidcam_busy_by_obs||/DroidCam/i.test(status);
 const label=held?held.name+' is off':live&&!p.active_camera?.source_id&&!p.has_visual_layers?'No camera connected':p.droidcam_busy_by_obs?'Phone camera in use':phone?'Connecting to your phone':
  p.has_non_black_frame?'Opening preview':status;
 const hint=held?'Studio leaves cameras off until you connect them.':p.droidcam_busy_by_obs?'Close the other camera app. Studio will reconnect automatically.':p.camera_status_subtitle||(phone?status:'');
 setText('monitorStatusText',live?label:'Your studio is ready');
 setText('monitorHint',live?hint:'Test session · synthetic media');
 $('monitorHint').hidden=live&&!hint;
 $('monitorStatusText').title=live?status:'';
 const secondary=state.room==='live'?p.scene_preview:null,image2=$('scenePreviewImg');if(secondary?.preview_url&&!document.hidden){if(image2.dataset.url!==secondary.preview_url||!image2.getAttribute('src')){image2.dataset.url=secondary.preview_url;image2.src=secondary.preview_url;}}else{image2.removeAttribute('src');delete image2.dataset.url;}const secondaryLive=secondary?.has_non_black_frame&&image2.naturalWidth>0;image2.hidden=!secondaryLive;$('previewSceneInfo').hidden=!!secondaryLive;updateMeters(p.source_levels_db||[]);
 renderScenes();setText('activeSceneName',state.clipPath?baseName(state.clipPath):p.scene||'No scene');}
$('livePreviewImg').onload=()=>{pendingFrame=false;lastDecoded=performance.now();};$('livePreviewImg').onerror=()=>{pendingFrame=false;previewMode='jpeg';};
function renderDestinations(v){liveDesk.destinations(v);}
function logiccutHealth(v){
 setText('engineSummary',v.available?'Processing ready':'Processing unavailable');
 $('engineSummary').closest('details').open=!v.available;
 $('chooseProcessing').hidden=!native||!!panels.mode;$('refreshLogiccut').hidden=!v.chosen;
 setText('chooseProcessing',v.chosen?'Change folder':'Choose folder');
 setText('logiccutHealth',v.available?'Speech cleanup, speaker switching and silence trim are ready.':v.chosen?'Studio can’t start the tools in this folder. Check it, or choose another.':'Speech cleanup, speaker switching and silence trim use the LogicCut tools. Choose their folder once and Studio remembers it.');}
async function loadScale(){await api('scale_seed');state.scale=true;renderStudio();await Promise.all([sources.reset(),mixer.reset()]);toast('Scale test · 120 camera and 120 microphone fixtures loaded');}
async function bulkMic(patch){if(state.scale){const ids=[];for(let offset=0;offset<120;offset+=100){const v=await api('scale_window',{kind:'microphone',query:$('mixerSearch').value,offset,limit:100});ids.push(...v.rows.map(r=>r.id));}await api('scale_bulk',{ids,patch});}else{
 const rows=liveMics(),matches=rows.filter(s=>s.name.toLowerCase().includes($('mixerSearch').value.toLowerCase()));
 if(patch.solo){
  const enable=!state.bulkSoloSaved;
  if(enable)state.bulkSoloSaved=state.micSoloSaved||new Map(rows.map(s=>[s.id,s.muted]));
  state.micSoloId=state.micSoloSaved=null;
  const selected=new Set(matches.map(s=>s.id)),saved=state.bulkSoloSaved;
  for(const s of rows){
   if(saved!==state.bulkSoloSaved)return;
   const muted=enable?!selected.has(s.id)||!!saved.get(s.id):saved.get(s.id)??s.muted;
   if(s.muted!==muted)await patchMic(s,{muted},true);
  }
  if(!enable)state.bulkSoloSaved=null;
  $('soloAll').setAttribute('aria-pressed',String(enable));
 }else{
  if(patch.tracks?.includes(1)&&matches.some(s=>appAudio.app(s)&&appAudio.audible(s)&&!s.audio.tracks.includes(1)))throw Error('Choose Program in each app’s audio settings first.');
  const back=patch.muted===true&&appAudio.hush();let failed=null;
  // One that fails must not leave the ones after it on.
  for(const s of matches)try{await patchMic(s,patch);}catch(e){failed??=e;}
  if(back)studioSidebar.remember(back);
  if(failed){await fullRefresh();throw failed;}
 }
 await fullRefresh();
 }
 await mixer.draw(true);
}
// Closing a panel returns the keyboard to what opened it. If that is gone,
// use this place's row in the sidebar. After a mouse press the main area takes it instead:
// on the pressed button, Space would press it again, or switch the program.
let mouseLast=false;
addEventListener('pointerdown',()=>{mouseLast=true;},true);
addEventListener('keydown',e=>{if(!['Control','Shift','Alt','Meta'].includes(e.key))mouseLast=false;},true);
function openedBy(){
 const held=document.activeElement,from=held&&held!==document.body?held:state.opener;
 state.opener=null;return mouseLast?null:from||null;
}
function returnFocus(from){
 for(const el of from&&from!==document.body?[from,$('rooms').querySelector('[aria-current=page]')]:[]){
  if(!el?.isConnected||el.disabled||!el.getClientRects().length)continue;
  el.focus({preventScroll:true});if(document.activeElement===el)return;
 }
 if(settingsPage.isOpen())return settingsPage.focus();
 $('main').focus({preventScroll:true});
}
// at: a short form or a list. It stands at what was pressed (see open-at.js). Without it, or when nothing was pressed,
// the dialog stands in the middle, as a decision does.
// One press brings back what was typed and not saved. Separate windows have no place for the offer, so there it stays open.
function offerBack(title,fn){
 if(panels.mode)return false;
 studioSidebar.undo('“'+title+'” was closed',fn,{word:'Bring it back',seconds:60});return true;
}
// The dialog is about to show something else. Its own next step, such as a review, is no reason to offer anything.
function setAside(){const box=$('modalBackdrop').querySelector('.modal');if(!openAt.step(box))openAt.aside(box);}
function modal(title,content,at){
 const scrim=$('modalBackdrop'),box=scrim.querySelector('.modal');
 // Typed words in the small box behind would take the first press in this one. They are offered back.
 if(openAt.held($('contextPop')))closeContext();
 setAside();
 if(scrim.hidden)state.lastFocus=openedBy();
 $('modalTitle').textContent=title;$('modalBody').replaceChildren(content);scrim.hidden=false;
 openAt.drop(box);scrim.toggleAttribute('data-at',!!at);
 if(at){
  const how={...at,close:closeModal,aside:()=>{
   const from=openAt.from(box);
   return offerBack(title,()=>{modal(title,content,{...at,at:from,changed:true});content.querySelector('input:not([type=checkbox]),textarea')?.focus();});
  }};
  // Nothing was pressed for it: it stands in the middle, and its words are just as safe there.
  if(!openAt.place(box,how)){scrim.removeAttribute('data-at');openAt.watch(box,how);}
 }
 $('closeModal').focus();
}
function closeModal(){const scrim=$('modalBackdrop'),open=!scrim.hidden;if(open&&$('modalBody').querySelector('[aria-busy=true]'))return;deviceDesk.dialogClosed();scrim.hidden=true;openAt.drop(scrim.querySelector('.modal'));scrim.removeAttribute('data-at');state.cameraList?.destroy();state.cameraList=null;const from=state.lastFocus;state.lastFocus=null;if(!open)return;returnFocus(from);}
async function cameraPicker(scene){
 if(!state.scale)return deviceDesk.choose(scene);
 const wrap=node('div','capture-picker'),filter=node('input'),list=node('div','virtual-list camera-window');
 const toolbar=node('div','capture-tools'),refresh=button('Refresh','Refresh capture devices',()=>scan(true));
 filter.type='search';filter.placeholder='Search cameras and displays';filter.setAttribute('aria-label','Search cameras');
 toolbar.append(filter,refresh);wrap.append(toolbar,list);
 modal('Cameras & displays',wrap);filter.focus();
 const simulation=!state.scale&&state.studio?.obs_mode!=='native';
 let inventory=[],loading=true,issue='';
 refresh.hidden=simulation;
 const load=async(offset,limit)=>{
  if(state.scale)return api('scale_window',{kind:'camera',query:filter.value,offset,limit});
  const rows=inventory.filter(c=>c.name.toLowerCase().includes(filter.value.trim().toLowerCase()));
  return {total:rows.length,rows:rows.slice(offset,offset+limit)};
 };
 const view=new VirtualList(list,56,load,c=>{
  const display=c.device_id==='monitor_capture',phone=c.device_id==='droidcam_obs';
  const active=!!c.device_id&&c.device_id===state.preview?.active_camera?.device_id;
  const b=button('','Select '+c.name,async()=>{
   if(state.scale){toast('Synthetic scale camera · no capture device opened');return;}
   b.disabled=true;
   try{
    await tool('obs_select_camera',{device_id:c.device_id,name:c.name});
    if(state.cameraList===view)closeModal();
   }finally{b.disabled=false;}
  });
  const label=node('span','source-option-text');
  label.append(node('strong','',c.name),node('small','',display?'Display':phone?'DroidCam':'Camera'));
  b.className='camera-row';b.title=c.name;
  b.append(sourceGlyph({kind:display?'display_capture':phone?'phone':'camera'}),label);
  if(active)b.append(node('small','active-input','Selected'));
  return b;
 });
 state.cameraList=view;
 view.renderEmpty=total=>{
  list.style.height=Math.min(336,Math.max(112,total*56))+'px';
  if(total)return;
  const query=filter.value.trim();
  view.empty.firstChild.textContent=loading?'Looking for devices…':query?'No matching devices':
   issue||(simulation?'Camera access is off in this test session.':'No cameras or displays found');
  view.empty.lastChild.hidden=loading||(simulation&&!query);
  view.empty.lastChild.textContent=query?'Clear search':'Try again';
 };
 view.onEmpty=()=>{
  if(filter.value){filter.value='';view.reset();filter.focus();}
  else scan(true);
 };
 filter.oninput=()=>view.reset();
 filter.onkeydown=e=>{
  if(e.key==='ArrowDown'){e.preventDefault();list.querySelector('.camera-row')?.focus();}
 };
 async function scan(force){
  refresh.disabled=true;loading=true;issue='';
  try{
   if(!state.scale&&!simulation)inventory=(await api('tool',{tool:'obs_list_cameras',arguments:{refresh:force}})).connected_cameras||[];
  }catch{issue='Could not load capture devices.';}
  finally{
   loading=false;refresh.disabled=false;
   if(state.cameraList===view)await view.reset();
  }
 }
 await scan(false);
}

// at: the point on the picture that was right-clicked.
function sourcePicker(scene,tab,at){
 if(!panels.mode&&!state.scale)return sourceLibrary.show(scene,{existing:'reuse',devices:'camera'}[tab]||'',at,true);
 return workspaceUI.add(scene,tab);
}
// OBS stores color sources as ABGR. Editing the swatch preserves the layer's alpha.
function layerColor(hex,alpha=255){
 return (alpha*0x1000000+Number.parseInt(hex.slice(5,7)+hex.slice(3,5)+hex.slice(1,3),16))>>>0;
}
function layerHex(value){
 return '#'+[0,8,16].map(shift=>((value>>>shift)&255).toString(16).padStart(2,'0')).join('');
}
function sourceForm(kind,title,scene,initial={}){
 const form=node('form','new-source'),controls=node('div','new-source-controls');
 const existing=new Set(state.studio.scenes.flatMap(s=>[s.name,...(s.items||[]).map(item=>item.source?.name)]));
 function field(label,id,type,value=''){
  const row=node('div','source-field'),caption=node('label','',label),control=node(type==='textarea'?'textarea':'input');
  caption.htmlFor=id;row.append(caption);control.id=id;control.value=value;control.required=true;
  if(type==='textarea')control.rows=3;else control.type=type;
  row.append(control);form.append(row);return control;
 }
 let proposed=initial.name||title,suffix=2;
 while(existing.has(proposed))proposed=title+' '+suffix++;
 const name=field('Source name','newSourceName','text',proposed);
 name.maxLength=120;
 const image=kind==='image',media=kind==='media';
 let content,width,height,repeat;
 if(media||image){
  content=field(image?'Image file':'Media file','sourceFile','text');
  content.placeholder='Local file path';content.spellcheck=false;
  function pick(path){
   content.value=path;content.title=path;content.scrollLeft=content.scrollWidth;content.setCustomValidity('');
   if(name.value===proposed){
    let label=baseName(path).replace(/\.[^.]+$/,'').slice(0,108);
    let index=2,safe=label;while(existing.has(safe))safe=label+' '+index++;
    name.value=proposed=safe;
   }
  }
  if(initial.file)pick(initial.file);
  if(native){
   const browse=button('Choose file','Choose source file',async()=>{
    const path=await native('studio_choose_media',{videoOnly:false,imageOnly:image});
    if(path)pick(path);
   });
   const row=node('div','source-file-row');content.replaceWith(row);row.append(content,browse);
  }
  if(media){
   const label=node('label','repeat-source');repeat=node('input');repeat.type='checkbox';
   label.append(repeat,document.createTextNode('Loop playback'));form.append(label);
  }
 }else if(kind==='text'){
  content=field('Text on screen','sourceText','textarea');content.placeholder='Enter your title or label';content.value=initial.text||'';
 }else if(kind==='browser'){
  content=field('Web address','sourceUrl','url');content.placeholder='https://';content.spellcheck=false;
 }else if(kind==='color'){
  content=field('Layer color','sourceTint','color','#253448');
  const row=node('div','color-field'),hex=node('input');hex.value=content.value.toUpperCase();
  hex.setAttribute('aria-label','Hex color');hex.pattern='#[A-Fa-f0-9]{6}';hex.required=true;hex.maxLength=7;
  content.replaceWith(row);row.append(content,hex);content.oninput=()=>{hex.value=content.value.toUpperCase();};
  hex.oninput=()=>{if(hex.validity.valid)content.value=hex.value;};
 }
 if(kind==='color'||kind==='browser'){
  width=field('Width','sourceWidth','number','1920');height=field('Height','sourceHeight','number','1080');
  const dimensions=node('div','layer-size');
  for(const el of [width,height]){el.min=1;el.max=8192;dimensions.append(el.parentElement);}
  form.append(dimensions);
 }
 const add=node('button','commit','Add source');add.type='submit';
 const back=button('Back','Back to input types',()=>sourcePicker(scene));
 const note=node('p','muted','Add to '+scene.name);
 const placement=roomTools.select('Placement',[['natural','Original size'],['fit','Fit to frame'],['pip','Picture in picture'],['back','Behind other layers'],['lower','Lower third']],kind==='color'?'back':kind==='text'?'lower':kind==='browser'?'natural':'fit',()=>{});
 form.append(roomTools.field('Placement',placement));
 const issue=node('p','source-error');issue.setAttribute('role','alert');issue.hidden=true;
 controls.append(back,node('span','spacer'),add);form.append(note,issue,controls);
 form.oninput=e=>{issue.hidden=true;e.target.setCustomValidity('');};
 form.onsubmit=guarded(async e=>{
  e.preventDefault();
  if(add.disabled)return;
  const value=content.value.trim(),label=name.value.trim();
  function invalid(input,text){input.setCustomValidity(text);input.reportValidity();}
  if(!label||existing.has(label)){invalid(name,label?'That name is already taken.':'Enter a source name.');return;}
  if(!value){invalid(content,'Enter a value.');return;}
  if(!state.studio.scenes.some(s=>s.id===scene.id)){issue.textContent='The target scene no longer exists.';issue.hidden=false;return;}
  const settings={};
  if(media||image){
   const file=value.replace(/^"(.+)"$/,'$1');
   if(image)settings.file=file;
   else Object.assign(settings,{is_local_file:true,local_file:file,looping:repeat.checked});
  }else if(kind==='text')settings.text=content.value;
  else if(kind==='browser'){
   let url;try{url=new URL(value);}catch{}
   if(!url||!['http:','https:'].includes(url.protocol)||url.username||url.password){invalid(content,'Enter an HTTP or HTTPS address without login details.');return;}
   settings.url=url.href;
  }else{
   settings.color=layerColor(value);
  }
  if(width)Object.assign(settings,{width:width.valueAsNumber,height:height.valueAsNumber});
  if(kind==='text')Object.assign(settings,{font:{face:'Segoe UI',size:64,flags:1},outline:true,outline_size:2});
  add.disabled=back.disabled=true;
  try{
   await tool('obs_add_source',{scene_id:scene.id,name:label,kind,settings});
   if(!form.isConnected||$('modalBackdrop').hidden)return;
   closeModal();
   const layer=state.studio.scenes.find(g=>g.id===scene.id)?.items.find(i=>i.source.name===label);
   if(layer){
    const item={...layer.source,item:layer};
    try{
     const pos=placement.value;
     if(pos==='back')await tool('obs_set_scene_item_state',{scene:scene.id,source:layer.id,state:{order_position:0}});
     if(pos==='fit'||pos==='pip')await roomTools.position(item,scene,pos);
     if(pos==='lower')await roomTools.position(item,scene,t=>{
      const [w,h]=roomTools.frame();t.pos=[Math.round(w*.06),Math.round(h*.79)];
     });
    }catch{toast('Source added. Check its placement in source settings.');}
    if(!state.scale)roomTools.reveal(item,scene);
   }
   panels.refresh();toast('Added '+label+' to '+scene.name);
  }catch(error){issue.textContent=error.message||String(error);issue.hidden=false;}
  finally{add.disabled=back.disabled=false;}
 });
 modal(title,form);if(kind==='text'||kind==='browser')content.focus();else {name.focus();name.select();}
}
function toolLabel(name){return String(name).replace(/^obs_/,'').replaceAll('_',' ');}
function chatMessage(...args){return chatUI.message(...args);}
function renderCards(cards){return chatUI.cards(cards);}
// What went wrong comes as an event with its reason. In the app window the command itself only has the sentence.
async function chatStream(args,onEvent){
 let wrong=null;
 try{return await chatEvents(args,event=>{if(event?.type==='error')wrong=event;onEvent(event);});}
 catch(e){throw says.error(e,wrong);}
}
async function chatEvents(args,onEvent){
 if(native){const unlisten=await window.__TAURI__.event.listen('studio-ai',e=>onEvent(e.payload));try{return await api('chat',args);}catch(e){await new Promise(done=>setTimeout(done,60));throw e;}finally{unlisten();}}
 const r=await fetch('/api/chat/stream',{method:'POST',headers:{'Content-Type':'application/json','X-Studio-Token':capability||''},body:JSON.stringify({op:'chat',args})});
 if(!r.ok)throw Error(`Studio server returned ${r.status}`);
 const reader=r.body.getReader(),decoder=new TextDecoder();let buffer='',result;
 while(true){const {value,done}=await reader.read();buffer+=decoder.decode(value||new Uint8Array(),{stream:!done});let end;while((end=buffer.indexOf('\n\n'))>=0){const line=buffer.slice(0,end);buffer=buffer.slice(end+2);if(line.startsWith('data: ')){const event=JSON.parse(line.slice(6));onEvent(event);if(event.type==='complete')result=event.result;if(event.type==='error')throw Error(event.error);}}if(done)break;}
 if(!result)throw Error('AI connection ended before completion');return result;
}
// For a direction field that asks the assistant without opening the chat.
async function askAssistant(args){
 try{return await api('chat',args);}
 catch(e){
  if(!studioSafety.noticeDue(e))throw says.elsewhere(e);
  if(!await studioSafety.notice(true))throw Error('Nothing was sent.');
  return api('chat',{...args,acknowledged:true}).catch(e=>{throw says.elsewhere(e);});
 }
}
// again: the answer that is missing. Its message is already there, and the box keeps what is written in it.
async function sendChat(prompt,acknowledged=false,again=''){
 if(panels.mode==='chat')return panels.request(prompt);
 if(!prompt.trim())return;
 if(!state.settings||!state.studio){toast('Studio is still connecting');return;}
 if(state.settings.appearance?.cinema)toggleCinema(false);
 toggleAI(true);
 const send=$('sendChat'),stop=$('stopChat'),thread=$('chatThread'),input=$('chatPrompt');
 if(send.disabled){toast('Wait for this reply or stop it first.');return;}
 if(new TextEncoder().encode(prompt).length>16000){toast('This message is too long. Shorten it before sending.');return;}
 setChatIdeas(false);
 const chosen=modelDesk.take();
 if(!activeChat.title)activeChat.title=prompt.replace(/\s+/g,' ').trim().slice(0,80);
 setText('sessionName',activeChat.title);
 activeChat.turn=chatUI.id();
 const context=studioCopilot.context();
 if(again)says.resend(again);else chatMessage('user',prompt,state.context.kind==='studio'?'':state.context.name);
 if(!again&&input.value===prompt){input.value='';input.oninput();}
 setChatSearch(false);
 send.hidden=send.disabled=true;
 $('chatListToggle').disabled=true;
 stop.hidden=false;stop.disabled=true;
 setText('agentWord','Working…');
 const pending=node('div','chat-message muted chat-pending','Preparing request…');
 thread.append(pending);thread.scrollTop=thread.scrollHeight;
 const started=performance.now();
 state.aiProgress=[];
 let stopping=null,finished=false,asked=false;
 // The backend can stop planning or skip remaining actions. It cannot undo a tool
 // that has already finished, so always show that tool's actual result.
 stop.onclick=()=>{
  if(stopping||finished)return;
  stop.disabled=true;
  pending.textContent='Stopping…';
  input.focus();
  stopping=api('cancel_ai').then(({cancelled})=>{
   if(!cancelled&&!finished){
    pending.textContent='Finishing reply…';
    stopping=null;stop.disabled=false;
   }
  }).catch(error=>{
   if(!finished){
    pending.textContent='Still working…';
    toast(error.message||String(error));
    stopping=null;stop.disabled=false;
   }
  });
 };
 try{
  const local=(editorDesk.active()&&await editorDesk.prompt(prompt))||await studioCopilot.prompt(prompt,context)
   ||await director.prompt(prompt)
   ||(!editorDesk.active()&&await editorDesk.prompt(prompt))
   ||(typeof lightsDesk!=='undefined'&&await lightsDesk.prompt(prompt));
  let v=local||await chatStream({prompt,...chosen,context:studioCopilot.outgoing(context,prompt),...(acknowledged?{acknowledged:true}:{})},event=>{
   state.aiProgress.push({type:event.type,stage:event.stage,ms:performance.now()-started});
   if(state.aiProgress.length>200)state.aiProgress.shift();
   if(event.type==='tool_progress')renderCards([event.card]);
   if(stopping||finished)return;
   stop.disabled=false;
   if(event.type==='tool_progress')pending.textContent=toolLabel(event.card.tool)+' · '+event.card.status;
   else if(event.type==='model_delta')pending.textContent='Writing reply…';
   else if(event.type==='progress')pending.textContent=says.waiting(event);
  });
  const used=v.model_used;says.good(used);
  if(!local)v=await studioCopilot.finish(v,context,prompt);
  finished=true;stop.disabled=true;pending.remove();
  const reply=assistantReply(v);
  for(const card of v.cards||[])if(card.status==='done')projectDesk.observe('tool',card);
  renderCards(v.cards);
  chatMessage('assistant',reply,used?used.name||modelDesk.nameOf(used.id):'Local',v.meta);
  modelDesk.settle(used,chosen);
  chatUI.remember(prompt,reply);
  await fullRefresh();renderStudio();
 }catch(error){
  const message=error.message||String(error);
  modelDesk.read();
  if(/AI turn cancelled/i.test(message)){
   const stopped=node('div','chat-message muted chat-stopped','Reply stopped');
   thread.append(stopped);
  }else if(studioSafety.noticeDue(error)){
   // Nothing has left yet. Put the message back until the person decides.
   [...thread.querySelectorAll('.chat-message.user')].at(-1)?.remove();
   if(!input.value){input.value=prompt;input.oninput();}
   asked=true;
  }else if(error.unanswered)chatMessage(...says.failed(error,prompt,chosen.model));
  else chatMessage('assistant',message);
 }finally{
  // Settle any outstanding cancellation before accepting another request.
  finished=true;stop.disabled=true;
  if(stopping)await stopping;
  stop.onclick=null;
  stop.hidden=true;send.hidden=send.disabled=false;
  activeChat.turn=null;pending.remove();setText('agentWord','Ask LogicCut');
  $('chatListToggle').disabled=false;
  if(asked)chatUI.notice(prompt,input.value===prompt);
  else if(activeChat.follow)jumpToLatest();else updateChatScroll();
 }
}

function shortcutText(e){const key=e.shiftKey&&/^Digit[0-9]$/.test(e.code)?e.code.slice(-1):e.key===' '?'Space':e.key.length===1?e.key.toUpperCase():e.key;if(key==='?'||e.key==='/')return key==='?'?'?':(e.ctrlKey?'Ctrl+':'')+'/';return[e.ctrlKey?'Ctrl':'',e.altKey?'Alt':'',e.shiftKey?'Shift':'',e.metaKey?'Meta':'',key].filter(Boolean).join('+');}
// Space and Enter press the focused control. Shortcuts for the room never run
// on top of that press, and the browser still delivers it.
function pressesControl(e){
 return !e.ctrlKey&&!e.altKey&&!e.metaKey&&(e.key===' '||e.key==='Enter')&&
  !!e.target.closest?.('button,summary,a[href],select,input,textarea,[role=button],[role=option],[role=menuitem],[role=tab],[role=switch],[role=checkbox]');
}
function fuzzy(query,label){let i=0;for(const char of label.toLowerCase())if(char===query[i])i++;return i===query.length;}
// Nobody should find out after the take that it is black or silent.
const quietScene=name=>/^(starting soon|be right back|stream ending)( \d+)?$/i.test(name||'');
function hasPicture(items,seen=new Set()){
 return (items||[]).some(i=>{
  if(i.transform?.visible===false||sourceType(i.source)==='audio')return false;
  const inner=state.studio.scenes.find(g=>g.id===i.source.id),list=inner?inner.items:i.children?.length?i.children:null;
  if(!list)return true;
  if(seen.has(i.source.id))return false;
  seen.add(i.source.id);return hasPicture(list,seen);
 });
}
const gaps={
 picture(){const s=current();return !s||state.scale||hasPicture(s.items)?null:{word:'Add something',run:()=>sourcePicker(current())};},
 // Nothing is missing during a break, or in a scene that is meant to be silent.
 microphone(){
  const s=current(),all=studioSidebar.micsHere();
  if(!s||state.scale||streamer.breakActive()||all.some(appAudio.audible))return null;
  if(!all.length)return {none:true,word:quietScene(s.name)?'':'Add microphone',run:()=>deviceDesk.mics(current())};
  const kept=studioSidebar.remember([]);
  if(!all.some(m=>m.audio.muted&&(all.length===1||kept.includes(m.id))))return {word:'Choose microphone',run:()=>deviceDesk.mics(current())};
  // It never mutes: somebody may have turned it on in the meantime.
  return {on:true,word:'Turn on',run:async()=>{await studioSidebar.micSettled();return studioSidebar.micsHere().some(appAudio.audible)?toast(studioSidebar.micSays()):studioSidebar.pressMic();}};
 }
};
// Once for each scene, until its microphone was on again or a recording of it was complete.
const saidGap=new Map();
function voiceBack(){const s=current();if(s&&saidGap.size&&studioSidebar.micsHere().some(appAudio.audible))saidGap.delete(s.id);}
function sayGap(){
 const s=current();if(!s)return;
 const picture=gaps.picture(),voice=picture?null:gaps.microphone(),gap=picture||voice?.word&&voice;
 const why=picture?'Recording an empty picture.':voice?.none?'Recording without your microphone.':'Your microphone is off.';
 if(!gap)return void saidGap.delete(s.id);
 if(saidGap.get(s.id)===why)return;
 saidGap.set(s.id,why);toast(why);
 const host=$('toast');
 host.append(roomTools.action(gap.word,gap.word,null,()=>{host.hidden=true;clearTimeout(toastTimer);return gap.run();}));
 clearTimeout(toastTimer);toastTimer=setTimeout(()=>host.hidden=true,12000);
}
let togglingRecord=false;
async function toggleRecord(){
 if(togglingRecord)return;
 const rec=state.studio?.recording,stop=!!(rec?.active||rec?.finalize_pending);
 togglingRecord=true;
 try{
  if(!stop)await layerMotion.stop();
  const result=await tool(stop?'obs_stop_recording':'obs_start_recording');
  if(!stop){if(!panels.mode)sayGap();return;}
  if(!result||result.active||result.error||result.finalize_pending||!result.config?.output_path){
   throw Error(result?.error||'Studio could not verify this recording. Check the recordings folder.');
  }
  if(panels.mode){panels.post('capture-ended');return;}
  await captureComplete(result.config.output_path);
 }catch(e){
  await refreshStudio().catch(()=>{});
  if(!state.studio?.recording?.error||!stop)throw e;
 }finally{togglingRecord=false;}
}
// One press is one action. A double press must not start a take and end it,
// or end a take and start another.
let recordSettled=-1e4;
async function pressRecord(e){
 if(togglingRecord||e?.detail>1||performance.now()-recordSettled<500)return;
 const rec=state.studio?.recording;
 // The same key again, while it counts: no recording.
 if(liveDesk.counting()==='record')return liveDesk.cancel();
 if(!rec?.active&&!rec?.finalize_pending&&!await liveDesk.ready())return;
 try{await toggleRecord();}
 finally{recordSettled=performance.now();}
}
async function captureComplete(path,replay=false){
 const rec=state.studio?.recording;
 if(!replay&&(rec?.error||rec?.active||rec?.finalize_pending||!path))return;
 if(!state.preview?.obs_live){toast(replay?'Test replay saved':'Test recording stopped');return;}
 const takes=await api('recordings');
 const take=takes.find(r=>r.path.replaceAll('\\','/')===path?.replaceAll('\\','/'));
 if(!take||!take.bytes){toast('Studio could not confirm the recording. Check the recordings folder.');return;}
 if(typeof editorDesk!=='undefined')await editorDesk.take(take);
 const host=$('toast');toast((replay?'Replay':'Recording')+' saved');
 host.append(roomTools.action('Edit','Edit this take',null,async()=>{
  host.hidden=true;clearTimeout(toastTimer);
  if(typeof editorDesk!=='undefined')return editorDesk.editTake(take);
  setMediaField('logiccutFile',take.path);showRoom('edit');
 }));
 clearTimeout(toastTimer);toastTimer=setTimeout(()=>host.hidden=true,9500);
 if(state.room==='deliver')await refreshDelivery();
}
let savingReplay=false;
async function saveReplay(){
 if(savingReplay)return;
 savingReplay=true;$('saveReplay').disabled=true;
 try{
  const prior=await api('last_replay');
  const result=await tool('obs_save_replay',{});
  if(result?.simulated||!state.preview?.obs_live)return toast('Replay requested in the test session.');
  toast('Saving replay…');
  for(let i=0;i<60;i++){
   await new Promise(resolve=>setTimeout(resolve,250));
   const info=await api('last_replay');
   if(info.path&&info.path!==prior.path&&info.ready){await captureComplete(info.path,true);return;}
   if(!state.replay)break;
  }
  toast('Replay has not finished saving. Check Recordings in Outputs.');
 }finally{savingReplay=false;$('saveReplay').disabled=false;}
}
async function toggleStream(){return liveDesk.press();}
async function toggleStudio(){await tool('obs_set_studio_mode',{enabled:!state.studio.studio.transitions.studio_mode});renderStudio();}
async function soloSource(s){if(sourceType(s)==='audio'){const mic=liveMics().find(m=>m.id===s.id);if(mic)await soloMic(mic);return;}const rows=liveSources().filter(r=>sourceType(r)!=='audio');const enable=state.sourceSoloId!==s.id;if(!state.sourceSoloSaved)state.sourceSoloSaved=new Map(rows.map(r=>[r.id,r.visible]));state.sourceSoloId=enable?s.id:null;for(const source of rows)await tool('obs_set_scene_item_state',{scene:current().name,source:source.name,state:{visible:enable?source.id===s.id:state.sourceSoloSaved.get(source.id)??source.visible}});if(!enable)state.sourceSoloSaved=null;}
const roomNames=['design','inputs','edit','live','color','audio','deliver','plugins'];
function applyLayout(){
 if(!state.settings)return;
 settingsPage.apply();
 const l=state.settings.layout,a=state.settings.appearance||{},root=document.documentElement;
 root.dataset.reading=a.reading||'normal';
 $('sendChat').title=a.sendMode==='modified'?'Send · Ctrl+Enter':'Send · Enter';
 $('chatPrompt').placeholder=a.sendMode==='modified'?'@ for context · Ctrl+Enter to send':'Ask or describe a change';
 commandDesk.bindings();
 for(const swatch of document.querySelectorAll('[data-swatch]'))swatch.setAttribute('aria-pressed',String(swatch.dataset.swatch===(a.accent||'amber')));
 root.dataset.scenery=a.scenery||'dusk';
 root.dataset.chrome=a.chrome||'auto';
 updateGuides();
 root.dataset.theme=a.theme||'dark';root.dataset.accent=a.accent||'amber';root.dataset.density=a.density||'comfortable';root.dataset.preset=a.preset||'Director';root.classList.toggle('cinema',a.cinema===true);
 const open=l.right_open===true&&!panels.has('chat')&&panels.mode!=='chat'||panels.mode==='chat'&&l.right_open===true;
 // The chat and the settings of a thing have a column each.
 const frame=studioSidebar.arrange(l,open,panels.docked()),{left,right}=frame;
 root.style.setProperty('--left',left+'px');root.style.setProperty('--right',right+'px');root.style.setProperty('--chat',frame.chat+'px');root.style.setProperty('--mixer',Math.max(120,Math.min(innerHeight*.32,l.mixer||180))+'px');
 $('deck').hidden=!frame.room;$('workspace').classList.toggle('left-closed',!frame.docked);if(state.room==='live')director.update();$('deckToggle').setAttribute('aria-expanded',String(frame.room));
 $('themeToggle').title=(a.theme==='light'?'Dark':'Light')+' theme';
 $('aiPanel').hidden=!frame.shown;
 // The chat in full screen lies over the settings, too.
 $('utility').inert=studioSidebar.isFull()&&panels.docked();
 $('workspace').classList.toggle('right-open',panels.docked());
 root.dataset.mixerStyle=a.mixerStyle||'auto';
 $('foldMix').setAttribute('aria-expanded',String(a.mixerStyle!=='fold'));
 $('foldMix').title=a.mixerStyle==='fold'?'Expand audio mixer':'Collapse audio mixer';
 $('foldMix').setAttribute('aria-label',$('foldMix').title);
 root.dataset.chatText=a.reading==='large'?'large':'regular';
 if(root.dataset.chatTools!==(a.chatTools||'compact')){
  root.dataset.chatTools=a.chatTools||'compact';
  for(const card of state.cards.values())card.open=a.chatTools==='open';
 }
 root.dataset.sourceStyle=a.sourceStyle||'detail';
 const rowHeight=a.sourceStyle==='simple'?40:a.reading==='large'||a.density==='spacious'?56:a.density==='compact'?46:51;
 root.style.setProperty('--source-row',rowHeight+'px');
 if(sources.height!==rowHeight){sources.height=rowHeight;sources.reset();}
 studioHeader.layout();
 $('aiToggle').setAttribute('aria-expanded',String(frame.shown));
 root.classList.toggle('bottom-closed',l.bottom_open===false);$('cinemaBar').hidden=a.cinema!==true;$('cinemaToggle').setAttribute('aria-pressed',String(a.cinema===true));
 if(state.resizers){
  for(const [side,size,min,max] of [['left',left,220,360],['right',right,320,480],['chat',frame.chat,320,studioSidebar.widest()],['mixer',Math.max(120,Math.min(innerHeight*.32,l.mixer||180)),120,innerHeight*.32]]){
   const handle=state.resizers[side];
   handle.setAttribute('aria-valuenow',Math.round(size));
   handle.setAttribute('aria-valuemin',min);handle.setAttribute('aria-valuemax',Math.round(max));
   handle.setAttribute('aria-valuetext',Math.round(size)+' pixels');
  }
  state.resizers.left.hidden=!frame.docked;state.resizers.right.hidden=!panels.docked();state.resizers.chat.hidden=!frame.chat;}
}
function toggleDock(side){if(side==='left'&&studioSidebar.toggleRoom())return;const key=side+'_open';state.settings.layout[key]=!state.settings.layout[key];applyLayout();saveSettings();if(side==='left'&&state.settings.layout[key])studioSidebar.toggleRoom(true);}
function toggleAI(open=$('aiPanel').hidden){
 if(panels.mode==='chat')return;
 if(panels.has('chat')){if(open)panels.detach('chat');return;}
 if(!$('chatList').hidden)showChatList(false);
 const panel=$('aiPanel'),inside=panel.contains(document.activeElement);if(open&&panel.hidden)state.askedFrom=openedBy();
 state.settings.layout.right_open=open;studioSidebar.showChat(open);saveSettings();if(!open&&inside)returnFocus(state.askedFrom);if(open){$('chatPrompt').focus();}}
function toggleTheme(){const next=document.documentElement.dataset.theme==='light'?'dark':'light';state.settings.appearance.theme=next;state.settings.appearance.themeAuto=false;applyLayout();$('themeToggle').setAttribute('aria-label','Switch to '+(next==='dark'?'light':'dark')+' theme');saveSettings();}
function showTab(name,reveal=true){
 if(!reveal)return;
 if(name==='streaming'){if(state.room!=='deliver')showRoom('deliver');liveDesk.tab(true);return;}
 if(name==='properties'){if(state.selected)roomTools.properties(state.selected);else sourcePicker();return;}
 if(!['edit','audio'].includes(state.room))showRoom('edit');
 studioSidebar.openRoom();
}
// The row of a place in the sidebar.
function markRoom(name){
 const route=['color','audio'].includes(name)?'edit':name==='inputs'?'design':name;
 document.querySelectorAll('[data-room]').forEach(el=>el.setAttribute('aria-current',el.dataset.room===route?'page':'false'));
}
function showRoom(name,persist=true,editor=''){
 if(!roomNames.includes(name))return;
 if(panels.mode&&panels.mode!==name&&!(name==='inputs'&&panels.mode==='devices'))return;
 settingsPage.leave();closePalette();closeContext();const previous=state.room,animated=animationDesk.active();animationDesk.room(name,editor);if(name==='deliver'&&previous!==name)state.backRoom=previous;state.room=name;grading.prepare(previous);document.documentElement.dataset.room=name;
 deviceDesk.room();arrangeDesk(name);
 document.querySelectorAll('[data-view]').forEach(el=>el.hidden=el.dataset.view!==name);
 markRoom(name);
 document.querySelectorAll('[data-left]').forEach(el=>el.hidden=!el.dataset.left.split(' ').includes(name));
 const hosts={inputs:'inputMonitor',edit:'editMonitor',live:'liveMonitor',color:'colorMonitor'};
 if(hosts[name])$(hosts[name]).append($('stage'));
 $('stage').hidden=!hosts[name];
 $(name==='audio'?'audioMixer':name==='live'?'liveMixer':'inputMixer').append($('mixer'));
 $('cameraPicker').hidden=name!=='inputs';$('microphonePicker').hidden=!['inputs','audio'].includes(name);$('droidcamPicker').hidden=name!=='inputs';
 if(!hosts[name]){$('livePreviewImg').removeAttribute('src');$('scenePreviewImg').removeAttribute('src');}
 if(name==='deliver')refreshDelivery().catch(toast);
 if(name==='design')$('outputVideo')?.pause();
 renderStudio();syncClip();timeline.room();workspaceUI.room(name);grading.room();liveDesk.room();studioHeader.enter(name);sceneDesk.room(name,previous);streamer.update();layerMotion.room(name);editorDesk.room();animationDesk.toolbar();
 if(name==='plugins')pluginsPage.enter(persist?previous:'design',persist&&animated);
 state.settings.appearance.room=name;if(persist)saveSettings();
 requestAnimationFrame(()=>{sources.draw(true);mixer.draw(true);fitPicture();});
}
function decorate(el,kind,name,id){el.dataset.ai=name;el.dataset.sugg=kind==='microphone'?'Inspect routing|Suggest a speech chain|Explain these levels':kind==='destination'?'Inspect destination|Check output settings':'Inspect source|Suggest a composition|Explain source settings';el.dataset.contextKind=kind;el.dataset.contextId=id||'';}
function selectContext(kind,name,id,region){state.context={kind,name,id:id||null,...(region?{region}:{})};setText('ctxName',name);$('ctxChip').title=kind+': '+name+ (region?' · selected region':'');$('ctxChip').dataset.kind=kind;
 $('chatContext').hidden=kind==='studio';
 setText('chatTarget',region?'Region · '+name:name);
 $('chatTarget').title=$('ctxChip').title;}
// A question with typed words is offered back. Escape and a saved answer close it for good, with roomTools.close().
function closeContext(){openAt.aside($('contextPop'));roomTools.close();}
function openContext(el,x,y,region){roomTools.expand(el,x,y,region);}
document.addEventListener('click',e=>{const target=e.target.closest('[data-ai]');if(target&&!e.target.closest('button,input,select,textarea')){if(e.altKey)openContext(target,e.clientX,e.clientY);else if(!target.matches('#videoWell,#previewStage'))selectContext(target.dataset.contextKind||'object',target.dataset.ai,target.dataset.contextId);}});
$('videoWell').onpointerdown=e=>{if(e.button!==0||e.target.closest('button'))return;const well=$('videoWell'),b=well.getBoundingClientRect(),start={x:Math.max(0,Math.min(1,(e.clientX-b.x)/b.width)),y:Math.max(0,Math.min(1,(e.clientY-b.y)/b.height))};well.setPointerCapture(e.pointerId);const box=$('regionBox');let region;well.onpointermove=move=>{const x=Math.max(0,Math.min(1,(move.clientX-b.x)/b.width)),y=Math.max(0,Math.min(1,(move.clientY-b.y)/b.height));region={x:Math.min(start.x,x),y:Math.min(start.y,y),width:Math.abs(x-start.x),height:Math.abs(y-start.y),coordinate_space:'normalized monitor picture'};box.hidden=false;Object.assign(box.style,{left:region.x*100+'%',top:region.y*100+'%',width:region.width*100+'%',height:region.height*100+'%'});};well.onpointerup=up=>{well.onpointermove=null;well.onpointerup=null;if(region?.width>.02&&region?.height>.02)openContext(well,up.clientX,up.clientY,region);else {
 box.hidden=true;
 if(state.clipPath&&!up.altKey&&!$('clipTransport').hidden&&Math.hypot(e.clientX-up.clientX,e.clientY-up.clientY)<6){
  $('stage').focus({preventScroll:true});$('clipPlay').click();
 }
}};};
function subscription(v){state.subscription=v;says.changed();if(!panels.mode)modelDesk.read();setText('subscriptionStatus',v.connected?'Connected · Ready'+(v.plan?' · '+v.plan:''):v.storage==='unavailable'?'Account storage unavailable':v.needs_refresh?'Session expired':v.needs_consent?'Sign-in paused':'Signed out');$('subscriptionStatus').dataset.status=v.connected?'ready':'signed-out';$('subscriptionStatus').title=v.connected?v.account_label+' · '+v.availability:'Local ChatGPT session is unavailable';$('signOut').hidden=!v.connected;$('signIn').hidden=!!v.connected;}
function renderScenes(){director.update();const scenes=state.studio.scenes,key=JSON.stringify([scenes.map(s=>[s.id,s.name]),state.studio.active_scene,state.studio.studio.transitions.preview]);if($('sceneList').dataset.key===key)return;$('sceneList').dataset.key=key;const make=s=>{const b=button(s.name,'Switch to '+s.name,()=>switchScene(s.name));b.title=s.name;b.setAttribute('aria-pressed',String(s.name===state.studio.active_scene));decorate(b,'scene',s.name,s.id);return b;};$('sceneList').replaceChildren(...scenes.map(s=>{const b=make(s);b.className='scene-row';return b;}));$('previewScene').replaceChildren(...scenes.map(s=>{const o=node('option','',s.name);o.value=s.name;return o;}));$('previewScene').value=state.studio.studio.transitions.preview||state.studio.active_scene;}
async function switchScene(name){
 if(!panels.mode&&panels.current()!=='live'&&!rightColumn.following())panels.hide(false);
 return director.go(name);
}
function renderStudio(){if(!state.studio)return;studioHeader.title();renderScenes();setText('activeSceneName',state.clipPath?baseName(state.clipPath):state.studio.active_scene);setText('inputTitle',state.studio.active_scene||'Inputs');$('inputTitle').title=state.studio.active_scene||'Inputs';setText('sourceCount',state.scale?'240':liveSources().length);setText('micCount',state.scale?'120 test microphones':liveMics().length?liveMics().length+(liveMics().length===1?' input':' inputs')+' · 6 tracks':'No inputs');sources.draw();mixer.draw();roomTools.follow();const dual=state.room==='live'&&state.studio.studio.transitions.studio_mode===true;$('studioMode').setAttribute('aria-pressed',String(state.studio.studio.transitions.studio_mode===true));$('previewStage').hidden=!dual;$('programStageLabel').hidden=!dual;setText('monitorKind',state.clipPath?'CLIP':state.room==='color'?'COMPARE':state.room==='live'?'STUDIO':'MONITOR');setText('previewSceneInfo',state.studio.studio.transitions.preview?'Waiting for the picture…':'Choose the next scene');}
function updateMeters(levels){const readings=new Map(levels.map(s=>[s.id,s])),measured=new Map(levels.filter(s=>s.available).map(s=>[s.id,s.db]));const muted=new Set(liveMics().filter(m=>m.muted).map(m=>m.id));sceneBoard.meters(readings);for(const meter of $('mixerList').querySelectorAll('[data-meter]')){const id=meter.dataset.meter,value=muted.has(id)?-96:measured.get(id);const reading=readings.get(id),smooth=muted.has(id)?-96:reading?.smooth_db??value;if(soundIsLive()){meter.parentElement.title=reading?.device_state||'Unavailable';continue;}meter.style.width=smooth===undefined?'0%':Math.max(0,Math.min(100,(smooth+60)/60*100))+'%';const well=meter.parentElement;well.classList.toggle('clipping',reading?.clipping===true&&!muted.has(id));well.title=(reading?.device_state||'Unavailable')+' · A/V compensation '+(reading?.av_sync_offset_ms??0)+' ms';const hold=well.querySelector('[data-hold]');if(hold)hold.style.left=Math.max(0,Math.min(99,((muted.has(id)?-96:reading?.peak_hold_db??-96)+60)/60*100))+'%';const peak=meter.closest('.mixer-row').querySelector('[data-peak]');const text=value===undefined?'— dBFS':value.toFixed(1)+' dBFS';if(peak.textContent!==text)peak.textContent=text;}if(state.room==='audio'){const mic=audioTarget(),value=mic?measured.get(mic.id):undefined;
 if(state.historyTarget!==mic?.id){state.history=[];state.historyTarget=mic?.id;setHistoryPaused(false);}
 $('historyControls').hidden=!mic;if($('audioHistory').dataset.liveSound!==(mic?.id||''))$('audioHistory').dataset.liveSound=mic?.id||'';
 if(!soundIsLive())setText('audioPeak',value===undefined?'—':value.toFixed(1));setText('audioSource',mic?.name||(liveMics().length?'Select a microphone':'No microphone'));$('audioHistory').closest('.loudness-view').classList.toggle('no-mic',!liveMics().length);if(soundIsLive()){state.history=[];return;}if(!state.historyPaused){state.history.push(value??null);if(state.history.length>180)state.history.shift();}drawHistory();}}
function setHistoryPaused(paused){
 state.historyPaused=paused;$('audioHistory').toggleAttribute('data-still',paused);
 const control=$('freezeHistory');
 control.setAttribute('aria-pressed',String(paused));
 control.title=paused?'Resume graph':'Pause graph';
 control.setAttribute('aria-label',control.title);
 control.replaceChildren(deskGlyph(paused?'M6 4v16l13-8z':'M9 5v14M15 5v14'));
}
function drawHistory(){const canvas=$('audioHistory'),b=canvas.getBoundingClientRect(),scale=devicePixelRatio||1;if(!b.width||!b.height)return;const w=Math.round(b.width*scale),h=Math.round(b.height*scale);if(canvas.width!==w||canvas.height!==h){canvas.width=w;canvas.height=h;}const ctx=canvas.getContext('2d'),style=getComputedStyle(document.documentElement);ctx.clearRect(0,0,w,h);
 const pad=16*scale,graph=h-2*pad,right=w-38*scale;
 if(graph<=0||right<=0)return;
 ctx.font=(12*scale)+'px "Geist Mono", monospace';ctx.textBaseline='middle';
 ctx.lineWidth=scale;ctx.strokeStyle=style.getPropertyValue('--border');
 ctx.fillStyle=style.getPropertyValue('--muted');
 for(const level of [0,-12,-24,-36,-48,-60]){
  const y=pad-level/60*graph;
  ctx.fillText(String(level),right+8*scale,y);
  ctx.beginPath();ctx.moveTo(0,y);ctx.lineTo(right,y);ctx.stroke();
 }
 ctx.strokeStyle=style.getPropertyValue('--green');ctx.lineWidth=2*scale;ctx.beginPath();
 state.history.forEach((value,i)=>{
  if(value===null)return;
  const x=(180-state.history.length+i)/179*right;
  const y=pad+Math.min(1,Math.max(0,-value/60))*graph;
  if(!i||state.history[i-1]===null)ctx.moveTo(x,y);else ctx.lineTo(x,y);
 });
 ctx.stroke();
}
function gradeTarget(){
 const video=liveSources().filter(s=>sourceType(s)!=='audio');
 return video.find(s=>s.id===state.selected?.id)||video.find(s=>s.visible&&sourceType(s)==='camera')||video.find(s=>s.visible)||video[0];
}
function audioTarget(){return liveMics().find(m=>m.id===state.selected?.id)||liveMics()[0];}
async function compareAudio(enabled){const mic=audioTarget();if(!mic||state.scale)throw Error('Connect and select a real microphone');const boot=await api('bootstrap'),source=boot.studio.studio.audio_sources.find(s=>s.id===mic.id),name='Studio speech repair',exists=source?.filters?.some(f=>f.name===name);if(enabled||exists)await tool('obs_manage_filter',{scene:current().name,source:mic.name,action:exists?'update':'add',name,kind:'noise_suppress_filter_v2',enabled,settings:{method:'rnnoise'}});$('abOriginal').setAttribute('aria-pressed',String(!enabled));$('abEnhanced').setAttribute('aria-pressed',String(enabled));selectContext('microphone',mic.name,mic.id);toast(enabled?'Speech repair enabled on '+mic.name:'Original audio on '+mic.name);}
function jobConfig(){return {file:$('logiccutFile').value,mapping:workspaceUI.mapping(),target_lufs:Number($('targetLufs').value)};}
function renderProposal(p){
 state.proposal=p;
 const active=p&&['proposed','reviewed'].includes(p.status);
 if(active){
  const name=baseName(p.config?.file);
  setText('propText',[name,p.preset,p.status==='proposed'?'Review before applying':'Reviewed'].filter(Boolean).join(' · '));
  $('propText').title=p.config?.file||'';
 }else syncMediaField($('logiccutFile'));
 $('propbar').hidden=!active;
 $('propReview').disabled=!active;$('propDismiss').disabled=!active;$('propApply').disabled=!active||p.status!=='reviewed';
}
async function reviewProposal(){
 const p=await api('proposal_review',{id:state.proposal.id});renderProposal(p);
 const wrap=node('div','review-edit'),details=node('details');
 details.append(node('summary','','Processing details'),node('pre','',JSON.stringify(p.config,null,2)));
 wrap.append(node('h3','',baseName(p.config?.file)||'Mapped recordings'),
  node('p','muted','Applying queues a new review output and preserves the original media.'),details,
  button('Apply reviewed edit','Apply reviewed edit',async()=>{
   renderProposal(await api('proposal_apply',{id:p.id}));closeModal();await refreshJobs();
  }));
 modal('Review '+p.preset,wrap);
}
const mediaFolder='M3 6q0-2 2-2h5l2 3h7q2 0 2 2v9q0 2-2 2H5q-2 0-2-2zM3 10h18';
const videoIcon='M3 5h18v14H3zM10 9l5 3-5 3z';
const baseName=path=>String(path||'').split(/[\\/]/).pop();
const isVideo=path=>/\.(mp4|mkv|mov|webm|avi)$/i.test(path);

// Each file field is independent. Only the explicit recording selection fills both.
function setMediaField(id,path){
 const field=$(id);
 field.value=path;
 field.dispatchEvent(new Event('input',{bubbles:true}));
 if(id==='logiccutFile'){state.clipDisabled=false;syncClip(true);}
}
async function chooseMedia(field,room){
 const deliver=field==='exportFile';
 if(state.mediaPicking)return;
 if(!native){
  if(room)showRoom(room);
  if(!deliver)showTab('logiccut');
  $(field).focus();$(field).select();return;
 }
 state.mediaPicking=true;
 try{
  const path=await native('studio_choose_media',{videoOnly:deliver&&$('exportPreset').value!=='audio',imageOnly:false});
  if(!path)return;
  if(room)showRoom(room);
  setMediaField(field,path);
  if(!deliver)showTab('logiccut');
  $(deliver?'exportPreset':state.room==='edit'?'stage':'logiccutPreset').focus({preventScroll:true});
 }finally{state.mediaPicking=false;}
}
function syncMediaField(field){
 const path=field.value.trim();
 field.title=path;
 field.parentElement.querySelector('.media-name').textContent=baseName(path);
 if(field.id==='logiccutFile')setText('editMediaToggle',path?(state.clipPath?'Show studio':'Show file'):'Open media');
 if(field.id==='exportFile'){
  for(const row of $('recordingsList').querySelectorAll('.recording-row')){
   row.setAttribute('aria-pressed',String(row.dataset.recording===path));
  }
  timeline.outputChanged();
 }else{
  timeline.editChanged();
  if(['proposed','reviewed'].includes(state.proposal?.status))return;
  setText('propText',path?baseName(path)+' · Ready to propose':'Choose media and propose an edit');
  $('propText').title=path;
 }
}
function installMediaControls(){
 for(const [control,field] of [['chooseRecording','logiccutFile'],['chooseExport','exportFile']]){
  const open=$(control),input=$(field);
  open.append(deskGlyph(mediaFolder));open.hidden=!native;
  open.onclick=guarded(()=>chooseMedia(field));
  input.addEventListener('input',()=>syncMediaField(input));
  input.addEventListener('change',()=>{
   // Windows Explorer's Copy as path usually includes a pair of quotes.
   const value=input.value.trim().replace(/^"(.+)"$/,'$1');
   if(value!==input.value)setMediaField(field,value);
   else if(field==='logiccutFile'){state.clipDisabled=false;syncClip(true);}
  });
 }
}
// The shared monitor stays in the studio pipeline unless Edit has a local file.
const clipWave='M2 11v2m4-6v10m4-14v18m4-15v12m4-9v6m4-4v2';
let clipRequest=0;
function clipTime(value){
 const seconds=Math.max(0,Math.floor(value||0)),hrs=Math.floor(seconds/3600);
 const minutes=String(Math.floor((seconds%3600)/60)).padStart(hrs?2:1,'0');
 return (hrs?hrs+':':'')+minutes+':'+String(seconds%60).padStart(2,'0');
}
function clipMessage(message,audio=false){
 const notice=$('clipNotice');
 notice.hidden=!message;
 if(!message){setText('clipHint','');return;}
 $('clipGraphic').replaceChildren(deskGlyph(audio?clipWave:videoIcon));
 setText('clipLabel',baseName(state.clipPath));setText('clipHint',message);
}
function clipButton(id,title,path){
 const control=$(id);
 if(control.title===title)return;
 control.setAttribute('aria-label',title);control.title=title;control.replaceChildren(deskGlyph(path));
}
function clipPosition(){
 const player=$('clipPlayer'),bar=$('clipSeek'),time=player.currentTime,duration=player.duration;
 const finite=Number.isFinite(duration)&&duration>0;
 bar.disabled=!finite;bar.max=finite?duration:1;bar.value=time||0;
 bar.style.setProperty('--progress',finite?time/duration*100+'%':'0%');
 bar.setAttribute('aria-valuetext',clipTime(time)+' of '+(finite?clipTime(duration):'unknown duration'));
 setText('clipElapsed',clipTime(time));setText('clipLength',finite?clipTime(duration):'—');
}
function clipState(){
 const player=$('clipPlayer');
 $('stage').classList.toggle('clip-playing',!player.paused);
 if(player.paused)clipButton('clipPlay','Play preview','M7 4v16l13-8Z');
 else clipButton('clipPlay','Pause preview','M8 5v14M16 5v14');
 if(player.muted)clipButton('clipMute','Unmute preview','M3 9h4l5-4v14l-5-4H3zM16 10l5 5m0-5-5 5');
 else clipButton('clipMute','Mute preview','M3 9h4l5-4v14l-5-4H3zM16 8q4 4 0 8m3-11q7 7 0 14');
 if(state.clipPath&&player.readyState>=1&&!player.videoHeight&&!player.error)
  clipMessage(player.muted?'Audio preview · Muted':'Audio preview',true);
}
// Without a file, the Clip view must not look as if footage is open.
function clipEmpty(){
 if(state.room!=='edit')return;
 const empty=!$('logiccutFile').value.trim();
 $('clipEmpty').hidden=!empty;$('stage').hidden=empty;
 if(empty)$('editMediaToggle').hidden=true;
}
async function syncClip(force=false){
 const player=$('clipPlayer'),stage=$('stage'),well=$('videoWell');
 const value=$('logiccutFile').value.trim();
 const path=native&&!animationDesk.active()&&(state.room==='edit'&&!state.clipDisabled||state.room==='color'&&grading.onFile())?value:'';
 $('editMediaToggle').hidden=!native;
 setText('editMediaToggle',value?(path?'Show studio':'Show file'):'Open media');
 clipEmpty();
 if(path===(state.clipPath||'')&&(!force||!path))return;
 const request=++clipRequest;
 timeline.detach();
 player.pause();player.muted=true;player.removeAttribute('src');player.load();
 state.clipPath=path;stage.classList.toggle('file-preview',!!path);
 $('clipTransport').hidden=true;player.hidden=true;$('regionBox').hidden=true;
 well.dataset.ai=path?baseName(path):'Program picture';
 if(path)well.dataset.contextKind='clip';else delete well.dataset.contextKind;
 well.dataset.sugg=path?'Describe this shot|Suggest a composition|Plan an edit':'Describe this shot|Suggest a composition|Inspect current scene';
 setText('monitorKind',path?'CLIP':state.room==='color'?'COMPARE':state.room==='live'?'STUDIO':'MONITOR');
 setText('activeSceneName',path?baseName(path):state.studio?.active_scene||'No scene');
 clipMessage(path?'Opening preview…':'');updateGuides();timeline.updateFileStatus();
 if(!path)return;
 try{
  // A path pasted into a text field does not grant the webview filesystem access.
  await native('studio_preview_media',{path});
  if(request!==clipRequest)return;
  player.src=window.__TAURI__.core.convertFileSrc(path);
 }catch(error){
  if(request===clipRequest)clipMessage(String(error).includes('unavailable')?'File unavailable. Choose a different file.':'Choose this file with the folder button to preview it.');
 }
}
function installClipControls(){
 const player=$('clipPlayer'),stage=$('stage');
 let idle;
 function wake(){
  clearTimeout(idle);stage.classList.remove('clip-idle');
  if(!player.paused)idle=setTimeout(()=>stage.classList.add('clip-idle'),1900);
 }
 stage.addEventListener('pointermove',()=>{if(state.clipPath)wake();});
 player.onloadedmetadata=()=>{
  if(!state.clipPath||!player.hasAttribute('src'))return;
  player.hidden=!player.videoHeight;
  $('clipTransport').hidden=false;player.playbackRate=Number($('clipSpeed').value);
  timeline.load();clipMessage('');clipState();clipPosition();updateGuides();
 };
 player.onerror=()=>{
  if(!state.clipPath||!player.hasAttribute('src'))return;
  timeline.detach();player.hidden=true;$('clipTransport').hidden=true;
  clipMessage('This format could not be previewed. You can still queue processing.');
 };
 player.ontimeupdate=player.ondurationchange=clipPosition;
 player.onplay=player.onpause=()=>{clipState();wake();};
 player.onvolumechange=clipState;
 $('clipSeek').oninput=e=>{player.currentTime=Number(e.target.value);clipPosition();};
 $('clipSpeed').onchange=e=>{player.playbackRate=Number(e.target.value);};
 clipButton('clipCinema','Toggle cinema','M3 9V4h6m6 0h6v5m0 6v5h-6m-6 0H3v-5');
 bind('clipCinema',()=>toggleCinema());
 bind('clipPlay',async()=>{
  if(!player.paused){player.pause();return;}
  try{await player.play();}catch(error){if(error.name!=='AbortError')throw error;}
 });
 bind('clipMute',()=>{player.muted=!player.muted;});
 bind('clipOpen',()=>native?chooseMedia('logiccutFile'):showTab('logiccut'));
 bind('editMediaToggle',()=>{
  if(!$('logiccutFile').value.trim())return chooseMedia('logiccutFile');
  state.clipDisabled=!!state.clipPath;syncClip();stage.focus({preventScroll:true});
 });
 document.addEventListener('keydown',e=>{
  if(!state.clipPath||$('clipTransport').hidden||e.defaultPrevented||e.altKey||e.ctrlKey||e.metaKey||e.shiftKey||
   !$('modalBackdrop').hidden||!$('askMenu').hidden||!$('contextPop').hidden||
   e.target.closest('input,select,textarea,button,[contenteditable=true],#aiPanel')||pressesControl(e))return;
  if(e.code==='Space'){
   e.preventDefault();if(!e.repeat)$('clipPlay').click();
  }else if(['ArrowLeft','ArrowRight'].includes(e.key)&&stage.contains(e.target)&&Number.isFinite(player.duration)){
   e.preventDefault();player.currentTime=Math.min(player.duration,Math.max(0,player.currentTime+(e.key==='ArrowRight'?5:-5)));
  }
 });
 clipState();
}
function emptyDelivery(queue){
 const wrap=node('div','delivery-empty');
 const title=node('h3','',queue?'No renders yet':'No recordings yet');
 wrap.append(deskGlyph(queue?'M5 3h14v8h-2V5H7v6H5zM12 9v11m-4-4 4 4 4-4':videoIcon),title);
 if(!queue)wrap.append(button('Open Live','Open the Live room',()=>showRoom('live')));
 return wrap;
}
function jobRow(job,compact=false){
 const label=({'silence-trim':'Silence trim','speaker-switch':'Camera switching',crispvoice:'CrispVoice',export:'Export'})[job.preset]||job.preset;
 const status=({done:'Complete',error:'Failed',running:'Rendering',queued:'Queued'})[job.status]||job.status;
 const row=node('article','job-row'),heading=node('header');
 const output=job.result?.output;
 row.dataset.status=job.status;row.dataset.job=job.id;
 heading.append(node('strong','',label),node('span','job-state',status));row.append(heading);
 if(compact){
  row.append(button('View in Deliver','View '+label+' in Deliver',()=>{
   showRoom('deliver');timeline.queueView(true);
   const target=[...$('renderQueue').children].find(r=>r.dataset.job===job.id);
   if(target){target.tabIndex=-1;target.focus();target.scrollIntoView({block:'nearest'});}
  }));
 }else{
  if(output){
   const result=job.result;
   const file=node('p','job-file',result.source||baseName(output));file.title=output;row.append(file);
   if(result.duration){
    const format=({master:'1080p',clip:'720p',shorts:'9:16',audio:'WAV'})[result.format]||'';
    row.append(node('p','job-meta',format+' · '+Number(result.duration.toFixed(3))+' s · '+baseName(output)));
   }
   const controls=node('div','job-actions');
   const copy=button('Copy path','Copy output path',async()=>{
    await navigator.clipboard.writeText(output);copy.textContent='Copied';
    setTimeout(()=>copy.textContent='Copy path',1600);
   });
   if(native)controls.append(roomTools.action('Save as…','Save a copy of this output','M12 3v12m-5-5 5 5 5-5M4 16v4h16v-4',async e=>{
    const b=e.currentTarget;b.disabled=true;
    try{const path=await native('studio_save_output',{file:output});if(path)toast('Saved '+baseName(path));}
    finally{b.disabled=false;}
   },'save-output'));
   controls.append(copy);
   if(isVideo(output)){
    controls.append(button('Use for export','Use this render for export',()=>{
     setMediaField('exportFile',output);$('exportPreset').focus();
    }));
   }
   controls.append(button('Use in Edit','Open this render in Edit',()=>{
    setMediaField('logiccutFile',output);showRoom('edit');showTab('logiccut');$('stage').focus({preventScroll:true});
   }));
   row.append(controls);
  }
  if(job.result?.error)row.append(node('p','job-error',String(job.result.error).split('\n').filter(Boolean).at(-1)||'Processing failed.'));
  if(job.result){
   const detail=node('details');
   detail.append(node('summary','','Job details'),node('pre','',JSON.stringify(job.result,null,2)));
   row.append(detail);
  }
 }
 decorate(row,'clip',label+' · '+status,job.id);
 return row;
}
async function refreshJobs(){
 const jobs=await api('logiccut_jobs'),key=JSON.stringify(jobs);
 if(key===state.jobsKey)return;
 const oldJobs=state.jobData;
 state.jobsKey=key;state.jobData=jobs;
 // JSON object keys are job IDs, not timestamps. Keep newly seen jobs ahead of older ones.
 const order=(state.jobOrder||[]).filter(id=>jobs[id]);
 for(const id of Object.keys(jobs))if(!oldJobs[id])order.unshift(id);
 state.jobOrder=order;
 const rows=order.map(id=>jobs[id]).slice(0,100);
 for(const [list,compact] of [[$('logiccutJobs'),true],[$('renderQueue'),false]]){
  const existing=new Map([...list.children].map(el=>[el.dataset.job,el]));
  const visibleIds=new Set(rows.map(job=>job.id));
  for(const el of existing.values())if(!visibleIds.has(el.dataset.job))el.remove();
  rows.forEach((job,i)=>{
   const prev=existing.get(job.id);
   const same=prev&&JSON.stringify(oldJobs[job.id])===JSON.stringify(job);
   const row=same?prev:jobRow(job,compact);
   if(prev&&!same)prev.replaceWith(row);
   if(list.children[i]!==row)list.insertBefore(row,list.children[i]||null);
  });
 }
 if(!rows.length)$('renderQueue').replaceChildren(emptyDelivery(true));
 timeline.jobs(rows);
 const completed=rows.find(j=>j.status==='done'&&j.result?.segments);if(completed){const segments=completed.result.segments;setText('timelineMeta',segments.length+' retained segments · original preserved');const lane=node('div','timeline-lane');lane.append(...segments.slice(0,300).map((s,i)=>{const b=button((s.start).toFixed(1)+'–'+s.end.toFixed(1),`Select segment ${i+1}`,()=>selectContext('clip',`Segment ${i+1}`,String(i)));b.className='timeline-segment';b.style.width=Math.max(80,(s.end-s.start)*22)+'px';decorate(b,'clip',`Segment ${i+1}`,String(i));return b;}));$('timelineTracks').replaceChildren(lane);}}

// A folder that is still opening, or that failed, never looks like an empty one.
let recordingsRequest=0;
function recordingsNotice(title,detail,retry){
 const wrap=node('div','delivery-empty');
 wrap.setAttribute('role',retry?'alert':'status');
 wrap.append(node('h3','',title));
 if(detail)wrap.append(node('p','muted',detail));
 if(retry)wrap.append(button('Try again','Try again',retry));
 return wrap;
}
const plainError=e=>String(e?.message||e).replace(/^(?:Error:\s*)+/,'');
const recordingsPage={query:'',limit:100,partial:false};
let recordingsSearch=0;
// The loaded rows filter at once. When there are more, or the last search was
// for something else, Studio looks through the whole folder.
function searchRecordings(){
 clearTimeout(recordingsSearch);
 const query=$('recordingSearch').value.trim();
 const wide=query!==recordingsPage.query&&(recordingsPage.partial||!!recordingsPage.query);
 timeline.recordings(wide);
 if(wide)recordingsSearch=setTimeout(()=>{recordingsPage.limit=100;loadRecordings();},200);
}
async function loadRecordings(retried=false){
 const request=++recordingsRequest,list=$('recordingsList'),refresh=$('refreshRecordings');
 const query=$('recordingSearch').value.trim(),{limit}=recordingsPage;
 const settle=()=>{clearTimeout(slow);refresh.removeAttribute('aria-busy');};
 const show=(count,...content)=>{
  const top=list.scrollTop;
  setText('recordingsCount',count);list.replaceChildren(...content);list.scrollTop=top;timeline.recordings();
  if(retried&&document.activeElement===document.body)list.querySelector('button')?.focus({preventScroll:true});
 };
 if(retried||!list.querySelector('.recording-row'))show('',recordingsNotice('Opening recordings…'));
 refresh.setAttribute('aria-busy','true');
 const slow=setTimeout(()=>{
  if(request!==recordingsRequest)return;
  const late=recordingsNotice('This folder is taking a long time','Check that its drive or network is connected. Studio is still waiting.',()=>loadRecordings(true));
  late.id='recordingsSlow';$('recordingsSlow')?.remove();
  if(list.querySelector('.recording-row'))list.prepend(late);else show('',late);
 },8000);
 let page;
 try{page=await api('recordings',{query,limit});}
 catch(e){
  if(request===recordingsRequest){settle();recordingsPage.query='';recordingsPage.partial=true;}
  else clearTimeout(slow);
  if(request===recordingsRequest)show('',recordingsNotice('Recordings could not be opened',plainError(e),()=>loadRecordings(true)));
  return;
 }
 if(request!==recordingsRequest){clearTimeout(slow);return;}
 settle();
 const {rows,total,unfinished}=page,more=total>rows.length;
 recordingsPage.query=query;recordingsPage.partial=more;
 const count=more?'Newest '+rows.length+' of '+total:query?total+' found':total+(total===1?' file':' files');
 const extra=[];
 if(more)extra.push(button('Show more','Show more recordings',()=>{recordingsPage.limit+=200;return loadRecordings();}));
 if(unfinished){
  const note=recordingsNotice(unfinished===1?'1 interrupted recording':unfinished+' interrupted recordings','Studio couldn’t confirm the end. Try a copy. The original stays as it is.');
  note.classList.add('interrupted');
  for(const r of page.interrupted||[]){
   const row=node('div','interrupted-row'),when=r.modified?new Date(r.modified*1000).toLocaleString([],{month:'short',day:'numeric',hour:'numeric',minute:'2-digit'}):r.name;
   const open=button('Try a copy','Try a copy of the recording from '+when,async()=>{
    open.disabled=true;open.textContent='Copying…';
    try{
     const copy=await api('recording_recover',{name:r.name});
     await loadRecordings();setMediaField('exportFile',copy.path);toast('Copied as '+copy.name);
    }finally{open.disabled=false;open.textContent='Try a copy';}
   });
   row.title=r.name;row.append(node('b','',when),node('small','muted','Interrupted · '+(r.bytes/1048576).toFixed(1)+' MiB'),open);
   note.append(row);
  }
  if(native)note.append(button('Open folder','Open recordings folder',()=>native('studio_show_storage',{place:'recordings'})));
  extra.push(note);
 }
 show(count,...(rows.length?rows.map(r=>{
  const b=button('','Select recording '+r.name,()=>{
   if(isVideo(r.path))setMediaField('exportFile',r.path);
   setMediaField('logiccutFile',r.path);
   if(!isVideo(r.path))showRoom('edit');
   selectContext('clip',r.name,r.path);
  });
  b.className='recording-row';b.title=r.path;b.dataset.recording=r.path;
  b.setAttribute('aria-pressed',String(r.path===$('exportFile').value));
  b.append(deskGlyph(isVideo(r.path)?videoIcon:clipWave),node('b','',r.name),node('small','',(r.bytes/1048576).toFixed(1)+' MiB'));
  decorate(b,'clip',r.name,r.path);
  return b;
 }):query||unfinished?[]:[emptyDelivery(false)]),...extra);
}
async function refreshDelivery(){
 // One failed request must not hide what the others found.
 const done=await Promise.allSettled([refreshJobs(),loadRecordings(),api('destinations').then(renderDestinations)]);
 const failed=done.find(result=>result.status==='rejected');
 if(failed)throw failed.reason;
}
const shortcutLabels={projects:'Projects',save_version:'Save version',cinema:'Cinema mode',palette:'Ask or command',ai:'Ask LogicCut',ai_alt:'Ask LogicCut alternate',record:'Start / stop recording',stream:'Start / stop streams',mute:'Mute primary microphone',studio:'Toggle Studio mode',transition:'Take Preview to Program',help:'Keyboard shortcuts',sidebar:'Show or hide sidebar',new_chat:'New chat',left_drawer:'Room panel',right_drawer:'Right panel',theme:'Light / dark theme',...Object.fromEntries(roomNames.map(r=>['room_'+r,r[0].toUpperCase()+r.slice(1)+' room']))};
Object.assign(shortcutLabels,{scene_text:'Add text',scene_shape:'Add a shape',scene_insert:'Add to the scene',scene_all:'See all scenes',scene_active:'See all sources',room_design:'Scenes',room_edit:'Edit',room_deliver:'Outputs',room_inputs:'Inputs',room_live:'Live'});
function shortcutSettings(edit=false){if(edit)settingsPage.open('shortcuts');else commandDesk.shortcuts();}
const actions={
 scene_text:()=>sourceLibrary.add({type:'graphic',id:'plain'},sceneDesk.scene()),
 scene_shape:()=>sourceLibrary.add({type:'graphic',id:'shape'},sceneDesk.scene()),
 scene_insert:()=>sourcePicker(sceneDesk.scene()),scene_all:()=>sceneBoard.overview(),scene_active:()=>sceneBoard.active(),
 projects:()=>projectDesk.library(),save_version:()=>projectDesk.checkpoint(),cinema:()=>toggleCinema(),ai:()=>toggleAI(),ai_alt:()=>toggleAI(),palette:()=>openPalette(),help:()=>shortcutSettings(),record:()=>pressRecord(),stream:()=>toggleStream(),studio:()=>toggleStudio(),mute:()=>studioSidebar.pressMic(),transition:()=>director.take(),left_drawer:()=>toggleDock('left'),right_drawer:()=>panels.covers()?panels.hide():toggleAI(),sidebar:()=>{if(!state.settings.appearance.cinema)studioSidebar.toggleSide();},new_chat:()=>studioChats.create(),theme:toggleTheme,...Object.fromEntries(roomNames.map(room=>['room_'+room,()=>showRoom(room)]))};
function openPalette(){commandDesk.open();}
function closePalette(){commandDesk.close();}
function ask(){commandDesk.draft();}
function trapFocus(e){if(e.key!=='Tab'||$('modalBackdrop').hidden)return;const nodes=[...$('modalBackdrop').querySelectorAll('button,input,select,textarea,[tabindex="0"]')].filter(n=>n.getClientRects().length&&!n.disabled);const first=nodes[0],last=nodes.at(-1);if(e.shiftKey&&document.activeElement===first){e.preventDefault();last.focus();}else if(!e.shiftKey&&document.activeElement===last){e.preventDefault();first.focus();}}
document.addEventListener('pointerdown',e=>{if(!e.target.closest('#ask'))closePalette();});
// After a mouse press on an output or shot control, Space belongs to the room
// again. It takes the preview and can't repeat that press. A keyboard press
// keeps its place.
const airControls='#recordQuick,#recordButton,#goLive,#streamButton,#publishNow,#replayButton,#saveReplay,[data-output-control],.cue-switch,#liveScenes button,#backShot,.air-card button,#nextShot,#cutButton,#fadeButton,.board-press';
document.addEventListener('click',e=>{if(e.detail&&e.target.closest?.(airControls))document.activeElement?.blur();},true);
// A held Enter would press these again and again.
document.addEventListener('keydown',e=>{if(e.repeat&&e.key==='Enter'&&e.target.closest?.(airControls+',.modal button'))e.preventDefault();},true);
document.addEventListener('keydown',guarded(async e=>{if(e.defaultPrevented)return;
 if(!$('countdown').hidden){if(e.key==='Escape')$('cancelLive').click();e.preventDefault();return;}
 trapFocus(e);
 if(!$('modalBackdrop').hidden){
  if(e.key==='Escape'){closeModal();e.preventDefault();}
  if(e.key==='Escape'||!$('modalBackdrop').hasAttribute('data-at')||!(e.ctrlKey||e.altKey)||e.target.closest?.('input,textarea,select,[contenteditable=true]'))return;
 }
 if(panels.mode)return;
 if(!$('askMenu').hidden&&e.key==='Escape'){commandDesk.cancel();e.preventDefault();return;}
 if(e.key==='Escape'&&!$('chatSearchRow').hidden&&$('aiPanel').contains(e.target)){
 setChatSearch(false);$('chatPrompt').focus();return;
 }
 if(e.key==='Escape'){if(state.settings?.appearance?.cinema){toggleCinema(false);e.preventDefault();return;}if(!$('contextPop').hidden)roomTools.close();else if(studioSidebar.isFull())studioSidebar.fullScreen(false);else if(!pluginsPage.escape(e.target))return;e.preventDefault();return;}if(!state.settings||e.repeat||pressesControl(e))return;const text=shortcutText(e),editing=e.target.closest('input,textarea,select,[contenteditable=true]');const entry=Object.entries(state.settings.shortcuts).find(([,binding])=>binding.toLowerCase()===text.toLowerCase());if(entry&&(!editing||e.ctrlKey||e.altKey||e.metaKey)){if(entry[0]==='transition'&&(state.room!=='live'||text==='Space'&&e.target.tabIndex>=0&&e.target.id!=='stage')||entry[0].startsWith('scene_')&&(state.room!=='design'||editing||state.settings.appearance.cinema||sourceLibrary.isOpen()||e.target.closest('#utility,#aiPanel,#side,#appMenu,#ask')||!$('contextPop').hidden))return;e.preventDefault();await actions[entry[0]]?.();return;}if(e.metaKey&&e.key.toLowerCase()==='k'){e.preventDefault();openPalette();}}));
function microphones(scene){return deviceDesk.mics(scene);}
function droidcam(){return deviceDesk.phone();}
bind('deckToggle',()=>toggleDock('left'));bind('drawerOpen',()=>toggleDock('left'));bind('aiToggle',()=>toggleAI());bind('aiClose',()=>toggleAI(false));bind('themeToggle',toggleTheme);bind('askSend',ask);bind('closeModal',closeModal);bind('helpButton',actions.help);bind('cameraPicker',cameraPicker);bind('addInputMain',sourcePicker);bind('microphonePicker',microphones);bind('droidcamPicker',droidcam);bind('monitorAsk',()=>roomTools.ask({kind:'monitor',name:$('videoWell').dataset.ai}));
document.querySelectorAll('[data-room]').forEach(b=>b.onclick=()=>showRoom(b.dataset.room));document.querySelectorAll('[data-tab]').forEach(b=>b.onclick=()=>showTab(b.dataset.tab));
bind('studioMode',toggleStudio);bind('recordButton',pressRecord);bind('streamButton',toggleStream);$('previewScene').onchange=guarded(()=>director.go($('previewScene').value,{action:'cue'}));bind('liveDestinations',()=>liveDesk.outputs());bind('publishNow',toggleStream);
bind('muteAll',()=>bulkMic({muted:true}));bind('soloAll',()=>bulkMic({solo:true}));$('bulkTrack').onchange=guarded(async()=>{if($('bulkTrack').value)await bulkMic({tracks:[Number($('bulkTrack').value)]});$('bulkTrack').value='';});$('sourceSearch').oninput=()=>sources.reset();$('mixerSearch').oninput=()=>mixer.reset();document.querySelectorAll('[data-kind]').forEach(b=>b.onclick=()=>{state.kind=b.dataset.kind;document.querySelectorAll('[data-kind]').forEach(n=>n.setAttribute('aria-pressed',String(n===b)));sources.reset();});
bind('chooseCapture',e=>deviceDesk.monitorHeld(state.preview)?deviceDesk.connectNext(e):cameraPicker());bind('useC922Quick',async()=>{const v=await api('tool',{tool:'obs_list_cameras'});const c=v.connected_cameras.find(c=>/c922/i.test(c.name));if(!c)throw Error('C922 Webcam is not connected');await tool('obs_select_camera',{device_id:c.device_id,name:c.name});await fullRefresh();});bind('displayQuick',async()=>{await tool('obs_select_camera',{device_id:'monitor_capture',name:'Display Capture'});await fullRefresh();});
bind('addScene',roomTools.createScene);bind('addSource',sourcePicker);
bind('chooseProcessing',studioSafety.chooseProcessing);bind('refreshLogiccut',async()=>logiccutHealth(await api('logiccut_inspect')));bind('runLogiccut',async()=>{
 if(!$('logiccutFile').value.trim()&&$('logiccutPreset').value!=='speaker-switch'){await chooseMedia('logiccutFile');return;}
 await api('logiccut_run',{preset:$('logiccutPreset').value,config:jobConfig()});toast('Processing queued');await refreshJobs();});bind('editSetup',()=>{
 showTab('logiccut');$('logiccutPreset').focus();
});bind('proposeEdit',async()=>renderProposal(await api('proposal',{preset:$('logiccutPreset').value,config:jobConfig()})));bind('propReview',reviewProposal);bind('propDismiss',async()=>renderProposal(await api('proposal_dismiss',{id:state.proposal.id})));bind('propApply',async()=>{renderProposal(await api('proposal_apply',{id:state.proposal.id}));await refreshJobs();});
bind('abOriginal',()=>compareAudio(false));bind('abEnhanced',()=>compareAudio(true));bind('audioMaster',async()=>{
 if(!$('logiccutFile').value.trim()){await chooseMedia('logiccutFile');return;}
 await api('logiccut_run',{preset:'crispvoice',config:jobConfig()});toast('CrispVoice and loudness master queued');});bind('refreshDelivery',refreshDelivery);
bind('refreshSubscription',async()=>subscription(await api('subscription_probe')));bind('signIn',()=>settingsPage.open('account'));bind('signOut',async()=>subscription(await api('auth',{action:'logout'})));$('chatForm').onsubmit=e=>{e.preventDefault();sendChat($('chatPrompt').value);};bind('chatExample',()=>sendChat('list scenes'));
bind('replayButton',async()=>{if(!state.replay){await layerMotion.stop();await tool('obs_configure_replay_buffer',settingsPage.replay());await tool('obs_start_replay_buffer');state.replay=true;}else{await tool('obs_stop_replay_buffer');state.replay=false;}$('saveReplay').hidden=!state.replay;$('replayButton').hidden=!!state.replay;
 const s=settingsPage.replay().max_seconds;toast(state.replay?'Instant replay is on. Save replay keeps the last '+(s%60?s+' seconds':s===60?'minute':s/60+' minutes')+'.':'Instant replay is off');});bind('saveReplay',saveReplay);
for(const action of ['minimize','toggle_maximize','close'])bind({minimize:'windowMinimize',toggle_maximize:'windowMaximize',close:'windowClose'}[action],async()=>{if(native&&action==='close'&&!panels.mode)return projectDesk.close();if(native)await native('studio_window_'+action);else if(action==='close')await api('shutdown');});for(const bar of [$('titlebar'),$('side').firstElementChild]){bar.onpointerdown=e=>{if(native&&e.button===0&&!e.target.closest('button,input,select,#ask'))native('studio_window_start_dragging').catch(toast);};bar.ondblclick=e=>{if(native&&!e.target.closest('button,input,select,#ask'))native('studio_window_toggle_maximize').catch(toast);};}$('modalBackdrop').onclick=e=>{if(e.target===$('modalBackdrop'))closeModal();};
window.addEventListener('resize',()=>{if(!openAt.held($('contextPop')))closeContext();applyLayout();});document.addEventListener('visibilitychange',()=>{if(document.hidden){$('livePreviewImg').removeAttribute('src');$('scenePreviewImg').removeAttribute('src');}else refreshStudio().catch(toast);});window.addEventListener('pagehide',()=>{state.closed=true;$('livePreviewImg').removeAttribute('src');$('scenePreviewImg').removeAttribute('src');sources.destroy();mixer.destroy();});
let pollCount=0;async function poll(){if(state.closed)return;try{if(!projectDesk.loading()&&(!document.hidden||state.streaming||state.replay||state.studio?.recording?.active)&&state.studio){
 if(panels.mode){
  if(panels.mode!=='chat')await refreshStudio();
  if(['live','outputs'].includes(panels.mode)&&++pollCount%4===0)renderDestinations(await api('destinations'));
  return;
 }
 await refreshStudio();renderStudio();if(++pollCount%4===0){const stats=await api('tool',{tool:'obs_get_stats',arguments:{}});setText('telemetry',`FPS ${Number(stats.active_fps||stats.fps||0).toFixed(1)} · CPU ${Number(stats.cpu_percent||0).toFixed(1)}%`);$('telemetry').title=`Slowest frames ${Number(state.preview?.frame_time_p99_ms||0).toFixed(1)} ms (P99)\nMemory ${Number(stats.memory_mb||0).toFixed(0)} MB`;liveDesk.stats(stats);if(state.streaming||state.room==="deliver"||panels.has("outputs"))renderDestinations(await api("destinations"));const outputs=Object.entries(stats.outputs||{});setText('streamTelemetry',outputs.length?outputs.map(([id,v])=>`${state.destinations?.find(d=>id.endsWith(d.id))?.name||id} · ${v.active?'active':'stopped'} · ${Number(v.bitrate_kbps||0).toFixed(0)} kbps · dropped ${v.dropped_frames??'—'} · ${v.reconnecting?'reconnecting':v.backpressure?'backpressure':v.active?'healthy':'idle'}`).join('\n'):'No active outputs');await refreshJobs();if(pollCount%40===0)subscription(await api('subscription'));}}}catch(e){toast(e.message||e);}finally{if(!state.closed)setTimeout(poll,['inputs','live','audio'].includes(state.room)?250:500);}}
const presets={
 'Minimal Canvas':{left:264,right:360,mixer:140,left_open:false,right_open:false,bottom_open:false},
 'Director':{left:264,right:360,mixer:180,left_open:true,right_open:false,bottom_open:true},
 'Live Switcher':{left:264,right:360,mixer:140,left_open:true,right_open:false,bottom_open:true},
 'Audio & Color':{left:264,right:360,mixer:240,left_open:true,right_open:false,bottom_open:true},
 'AI-First':{left:264,right:360,mixer:140,left_open:false,right_open:true,bottom_open:false}
};
function toggleCinema(force){const a=state.settings.appearance;if(!['inputs','design','edit','live','color'].includes(state.room)&&force!==false)showRoom('inputs');a.cinema=force??!a.cinema;applyLayout();saveSettings();}
function applyPreset(name){state.settings.layout={...presets[name],frame:1,side_open:state.settings.layout.side_open!==false};state.settings.appearance.preset=name;state.settings.appearance.cinema=false;if(name==='Live Switcher')showRoom('live');else if(name==='Audio & Color')showRoom('color');applyLayout();saveSettings();}
function appearanceSettings(){settingsPage.open();}
function installResizers(){
 state.resizers={};
 // Start from the width on screen. It can be less than the one asked for.
 const shown=side=>parseFloat(document.documentElement.style.getPropertyValue('--'+side))||320;
 // The width of the chat keeps its old name in the settings, so a width somebody chose stays.
 for(const [side,key,name,least,most,way] of [['left','left','list',220,()=>360,1],['right','panel','settings',320,()=>480,-1],['chat','right','chat',320,studioSidebar.widest,1]]){const handle=node('div','pane-resizer '+side);handle.role='separator';handle.tabIndex=0;handle.setAttribute('aria-label','Resize '+name);handle.setAttribute('aria-orientation','vertical');$(side==='chat'?'aiPanel':'workspace').append(handle);state.resizers[side]=handle;
 const set=value=>{state.settings.layout[key]=Math.round(Math.max(least,Math.min(most(),value)));applyLayout();};
 handle.onkeydown=e=>{if(['ArrowLeft','ArrowRight'].includes(e.key)){e.preventDefault();set(shown(side)+(e.key==='ArrowRight'?10:-10)*way);saveSettings();}};
 handle.onpointerdown=e=>{if(e.button!==0)return;e.preventDefault();handle.setPointerCapture(e.pointerId);const x=e.clientX,start=shown(side);handle.classList.add('dragging');handle.onpointermove=event=>set(start+(event.clientX-x)*way);handle.onpointerup=handle.onpointercancel=()=>{handle.onpointermove=null;handle.classList.remove('dragging');saveSettings();};};}
 const handle=node('div','mixer-resizer');handle.role='separator';handle.tabIndex=0;handle.setAttribute('aria-label','Resize audio mixer');handle.setAttribute('aria-orientation','horizontal');$('mixer').prepend(handle);state.resizers.mixer=handle;
 handle.onkeydown=e=>{if(['ArrowUp','ArrowDown'].includes(e.key)){e.preventDefault();state.settings.layout.mixer=Math.max(120,Math.min(innerHeight*.32,(state.settings.layout.mixer||180)+(e.key==='ArrowUp'?10:-10)));applyLayout();saveSettings();}};
 handle.onpointerdown=e=>{if(e.button!==0)return;e.preventDefault();handle.setPointerCapture(e.pointerId);const y=e.clientY,start=state.settings.layout.mixer||180;handle.onpointermove=event=>{state.settings.layout.mixer=Math.max(120,Math.min(innerHeight*.32,start+y-event.clientY));applyLayout();};handle.onpointerup=handle.onpointercancel=()=>{handle.onpointermove=null;saveSettings();};};
}
bind('outputBack',()=>showRoom(state.backRoom||'design'));bind('appearanceSettings',appearanceSettings);bind('cinemaToggle',()=>toggleCinema());bind('cinemaExit',()=>toggleCinema(false));bind('cinemaCommand',()=>{toggleCinema(false);openPalette();});bind('cinemaAI',()=>{toggleCinema(false);toggleAI(true);});
// What the window draws at the start, see sidebar.css. The sizes are settled
// before each step, so that nothing slides there.
function startStep(step){
 const root=document.documentElement;
 void $('workspace').offsetWidth;
 if(step)root.dataset.start=step;else{delete root.dataset.start;studioTabs.sync();}
}
async function init(){
 // A slow answer still shows the window.
 setTimeout(()=>{if(document.documentElement.dataset.start==='frame')startStep('project');},3000);
 state.boot=await api('bootstrap');state.studio=state.boot.studio;state.settings=state.boot.settings;
 studioSafety.storage(state.boot.storage,true);
 state.settings.appearance||={theme:'dark',room:'inputs'};
 document.documentElement.dataset.theme=state.settings.appearance.theme;
 // A program from before these two keys doesn't add them.
 const keys=state.settings.shortcuts;
 for(const [id,key] of [['sidebar','Ctrl+\\'],['new_chat','Ctrl+N']])
  if(!keys[id]&&!Object.values(keys).some(v=>v.toLowerCase()===key.toLowerCase()))keys[id]=key;
 installResizers();applyLayout();subscription(state.boot.subscription);logiccutHealth(state.boot.logiccut);renderDestinations(state.boot.destinations);
 renderStudio();
 if(!panels.mode){
  const last=settingsPage.startRoom(),requested=roomNames.includes(last)?last:'design';
  markRoom(requested);startStep('project');
  await projectDesk.boot();
  showRoom(requested,false);startStep();
  // A camera can take seconds to answer. The work is on screen by then.
  await projectDesk.reconnectCamera();
  renderProposal(await api('proposal'));
  await settingsPage.restore();
 }else{
  startStep();
  state.room=panels.mode==='color'?'color':panels.mode==='live'?'live':'inputs';
  state.settings.appearance.cinema=false;state.settings.layout.right_open=false;applyLayout();
 }
 await refreshStudio();
 window.studio={state,api,tool,loadScale,sources,mixer,sendChat,showTab,showRoom,toggleAI,cameraPicker,selectSource,selectContext,fullRefresh};
 panels.ready();
 poll();
 if(!panels.mode||panels.mode==='devices'||panels.mode==='source')deviceDesk.refresh(true);
 if(!panels.mode&&state.subscription.connected)says.ask().catch(()=>{});
}
installWorkspace();
init().catch(e=>{startStep();setText('monitorStatusText','Studio could not connect');setText('monitorHint',e.message);toast(e.message);});

// Local artwork for the idle state only. Never enters a capture or export.
function paintDusk(){
 const canvas=$('landscape'),ctx=canvas.getContext('2d'),{width:w,height:h}=canvas;
 if(!ctx)return;
 let seed=730;
 const random=()=>((seed=Math.imul(seed,1664525)+1013904223>>>0)/4294967296);
 const sky=ctx.createLinearGradient(0,0,0,h);
 ['#111624','#343b54','#996877','#ffad72','#ef945c'].forEach((color,i)=>sky.addColorStop(i*.16,color));
 ctx.fillStyle=sky;ctx.fillRect(0,0,w,h);
 const x=w*.66,y=h*.49,glow=ctx.createRadialGradient(x,y,32,x,y,570);
 glow.addColorStop(0,'#ffd59ced');glow.addColorStop(.38,'#ff9a624d');glow.addColorStop(1,'#fca77800');
 ctx.fillStyle=glow;ctx.fillRect(0,0,w,h);
 ctx.fillStyle='#fff3cf';ctx.beginPath();ctx.arc(x,y,54,0,Math.PI*2);ctx.fill();
 for(let i=0;i<280;i++){
  ctx.fillStyle='rgba(255,255,255,'+random()*.55+')';
  ctx.fillRect(random()*w,random()*h*.32,random()*2,1.5);
 }
 // Midpoint displacement gives each ridge its own silhouette.
 const ridge=(a,b,c,d)=>{
  if(c-a<2){ctx.lineTo(c,d);return;}
  const m=(a+c)/2,n=(b+d)/2+(random()-.5)*Math.pow(c-a,.78)*.62;
  ridge(a,b,m,n);ridge(m,n,c,d);
 };
 ['#b16e65','#855764','#554259','#333147','#1c2131','#10151f','#090d14'].forEach((color,i)=>{
  const low=475+i*47;
  ctx.beginPath();ctx.moveTo(0,h);ctx.lineTo(0,low-165);
  ridge(0,low-165,x,low);ridge(x,low,w,low-130);
  ctx.lineTo(w,h);ctx.closePath();ctx.fillStyle=color;ctx.fill();
 });
 const frame=ctx.getImageData(0,0,w,h);
 for(let i=0;i<frame.data.length;i+=4){
  const grain=(random()-.5)*12;
  for(let k=0;k<3;k++)frame.data[i+k]+=grain;
 }
 ctx.putImageData(frame,0,0);
}

function updateGuides(){
 fitPicture();
 const mode=state.settings?.appearance?.guides||'off',lines=$('guideLines');
 lines.hidden=mode==='off'||!!(state.clipPath&&!$('clipPlayer').videoHeight);lines.dataset.mode=mode;
 $('guides').setAttribute('aria-pressed',String(!lines.hidden));
 $('guides').title='Composition guides · '+mode+' (click to cycle)';
 if(lines.hidden)return;
 lines.style.width='100%';lines.style.height='100%';
}

// Capture only appearance and geometry. Credentials, devices and shortcuts stay untouched.
function recallSlot(key){
 const settings=state.settings,slot=settings.workspaceSlots?.[key];
 if(!slot)return;
 settings.layout={...slot.layout};
 // The phone's address belongs to the network, not to a layout.
 const {phoneHost,phonePort}=settings.appearance;
 settings.appearance={...slot.appearance,cinema:false,phoneHost,phonePort};
 applyLayout();showRoom(settings.appearance.room);
 toast((slot.name||'Layout '+key)+' is back');
}
function installWorkspace(){
 const paths={
  design:'M3 7l9-4 9 4-9 4-9-4M3 12l9 4 9-4M3 17l9 4 9-4',
  plugins:'M3 3h7v7H3zM15 3h6v7h-6zM3 14h7v7H3zM18 14v7m-3.5-3.5h7',
  inputs:'M4 5h11v14H4z M15 10l6-3v10l-6-3',
  edit:'M4 4l16 16M20 4L9 15M8 9a3 3 0 1 1 0-6 3 3 0 1 1 0 6M8 21a3 3 0 1 1 0-6 3 3 0 1 1 0 6',
  live:'M8 8a6 6 0 0 0 0 8M16 8a6 6 0 0 1 0 8M5 5a10 10 0 0 0 0 14M19 5a10 10 0 0 1 0 14M10 12a2 2 0 1 0 4 0 2 2 0 1 0-4 0',
  color:'M12 2a10 10 0 0 0 0 20h2a2 2 0 0 0 1-4q-4-4 3-4 4 0 4-4 0-7-10-8M7 10h1m3-4h1m4 3h1M6 15h1',
  audio:'M3 10v4m4-8v12m5-15v18m5-14v10m4-7v4',
  deliver:'M12 15V3m-5 5 5-5 5 5M4 14v6h16v-6',
  panel:'M3 4h18v16H3zM9 4v16',right:'M3 4h18v16H3zM15 4v16',
  mic:'M9 6a3 3 0 1 1 6 0v6a3 3 0 0 1-6 0zM5 11a7 7 0 0 0 14 0M12 18v3',
  keyboard:'M2 5h20v14H2zM6 9h.1m4 0h.1m4 0h.1m4 0h.1M8 15h8',
  plus:'M12 5v14M5 12h14',layers:'M2 8l10-5 10 5-10 5zM2 12l10 5 10-5M2 16l10 5 10-5',
  spark:'M10 4Q11 13 19 13Q11 14 10 22Q9 14 1 13Q9 12 10 4M19 2v6m-3-3h6'
 };
 function icon(key){
  const svg=document.createElementNS('http://www.w3.org/2000/svg','svg');
  svg.setAttribute('viewBox','0 0 24 24');svg.setAttribute('aria-hidden','true');svg.classList.add('glyph');
  const path=document.createElementNS(svg.namespaceURI,'path');path.setAttribute('d',paths[key]);svg.append(path);return svg;
 }
 for(const el of document.querySelectorAll('#rooms [data-room]')){
  const label=el.textContent;
  el.setAttribute('aria-label',label);el.title=label;
  el.replaceChildren(icon(el.dataset.room),node('span','',label));
 }
 $('deckToggle').replaceChildren(icon('panel'));
 for(const [id,key] of Object.entries({cameraPicker:'inputs',microphonePicker:'mic',addInputMain:'plus',chatExample:'layers'})){
  $(id).prepend(icon(key));
 }
 installDesk(icon);
 commandDesk.install();
 timeline.install();
 installComposerTools();
 panels.install();deviceDesk.install();roomTools.menuEvents();grading.install();liveDesk.install();channelDesk.install();workspaceUI.install();pluginsPage.install();webGraphics.install();studioHeader.install();sceneDesk.install();lightsDesk.install();layerMotion.install();editorDesk.install();toolDesk.install();animationDesk.install();feedDesk.install();projectDesk.install();director.install();crewDesk.install();streamer.install();liveBoard.install();soundboard.install();
 for(const el of document.querySelectorAll('[data-draft]')){
  el.prepend(icon(el.dataset.draft.startsWith('Check')?'audio':'edit'));
  el.onclick=()=>{
   const prompt=$('chatPrompt');prompt.value+=(prompt.value?'\n':'')+el.dataset.draft;setChatIdeas(false);prompt.oninput();prompt.focus();
  };
 }
 $('clearTarget').onclick=()=>{
  selectContext('studio','Studio');closeContext();$('chatPrompt').focus();
 };
 $('guides').onclick=()=>{
  const a=state.settings.appearance,modes=['off','thirds','safe','both'];
  a.guides=modes[(modes.indexOf(a.guides||'off')+1)%modes.length];
  updateGuides();saveSettings();toast('Guides · '+a.guides);
 };
 new ResizeObserver(updateGuides).observe($('videoWell'));
 $('livePreviewImg').addEventListener('load',updateGuides);
 paintDusk();
}


function fitPicture(){
 const well=$('videoWell'),host=well.parentElement,img=$('livePreviewImg');
 const held=$('previewHold');
 const player=$('clipPlayer');
 const ratio=state.clipPath?(player.videoHeight?player.videoWidth/player.videoHeight:16/9):!img.hidden&&img.naturalHeight?img.naturalWidth/img.naturalHeight:
  !held.hidden&&held.height?held.width/held.height:16/9;
 const width=Math.min(host.clientWidth,Math.max(0,host.clientHeight-($('programStageLabel').offsetHeight||0))*ratio);
 const resolution=$('stage').querySelector('.stage-heading .mono');
 const label=state.clipPath?(player.videoHeight?player.videoWidth+' × '+player.videoHeight:''):img.naturalWidth&&!img.hidden?img.naturalWidth+' × '+img.naturalHeight:'16:9';
 if(resolution.textContent!==label)resolution.textContent=label;
 if(width>0){
  well.style.width=width+'px';well.style.height=(width/ratio)+'px';
 }
}

function deskGlyph(path){
 const svg=document.createElementNS('http://www.w3.org/2000/svg','svg');
 svg.classList.add('glyph');svg.setAttribute('viewBox','0 0 24 24');svg.setAttribute('aria-hidden','true');
 const line=document.createElementNS(svg.namespaceURI,'path');line.setAttribute('d',path);svg.append(line);return svg;
}
function sourceGlyph(source){
 const kind=sourceType(source);
 const paths={
  scene:'M3 7l9-4 9 4-9 4-9-4M3 12l9 4 9-4M3 17l9 4 9-4',
  graphic:'M4 4h16v16H4zM7 8h10M12 8v8m-3 0h6',
  camera:'M3 6h12v12H3zM15 10l6-3v10l-6-3',
  audio:'M4 10v4m4-8v12m4-15v18m4-14v10m4-7v4',
  color:'M12 3C9 8 5 11 5 15a7 7 0 0 0 14 0C19 11 15 8 12 3zM8 15q0 3 3 3',
  display_capture:'M2 4h20v13H2zM12 17v3m-5 0h10',
  window_capture:'M3 4h18v16H3zM3 9h18M6 6.5h.1m3 0h.1',
  browser:'M2 12h20M12 2a10 10 0 1 0 0 20 10 10 0 1 0 0-20M12 2q-9 10 0 20 9-10 0-20',
  media:'M3 5h18v14H3zM10 9v6l5-3z',
  image:'M3 4h18v16H3zM3 17l6-6 5 5 3-3 4 4M15 8h1',
  text:'M4 8V5h16v3M12 5v14M8 19h8',
  phone:'M8 3h8q2 0 2 2v14q0 2-2 2H8q-2 0-2-2V5q0-2 2-2zM11 17h2'
 };
 const box=node('span','source-glyph');box.dataset.type=kind;
 const template=source.settings?.template;
 const glyph=kind==='graphic'&&({shape:'M5 4h14q1 0 1 1v14q0 1-1 1H5q-1 0-1-1V5q0-1 1-1z',plain:paths.text,
  chat:'M3 4h18v13H9l-6 4zM7 9h10m-10 4h5',timer:'M5 5l2-2M19 5l-2-2M12 7v6l4 2M12 4a9 9 0 1 0 .01 0',
  lower:'M3 6h18v12H3zM6 11h9M6 14h6',custom:'M8 6l-6 6 6 6M16 6l6 6-6 6M14 3l-4 18'})[template];
 box.append(deskGlyph(glyph||paths[kind]||paths.window_capture));return box;
}

function arrangeDesk(room){
 const library=['inputs','live','color'].includes(room);
 $('library').hidden=!library;$('designLibrary').hidden=room!=='design';
 $('inspector').hidden=!['edit','audio'].includes(room);
 $('logiccutPanel').hidden=!['edit','audio'].includes(room);
 $('quickInputs').hidden=room!=='inputs';
 $('sourceDock').hidden=room==='live';
 setText('drawerRoom',room==='inputs'?'Library':room==='live'?'Switcher':room==='color'?'Sources':'Media');
 const ideas={
  design:['Arrange layers','How could I improve this scene composition and prepare it for a broadcast?'],
  plugins:['Plan a plugin','Help me design a useful Studio plugin.'],
  inputs:['Review inputs','Check the current scene for hidden or missing sources. Explain anything I should check before recording.'],
  edit:['Suggest cuts','Suggest cuts for the selected media. Preserve the setup and complete replies.'],
  audio:['Review levels','Check the current microphone levels and routing. Flag clipping or missing inputs.'],
  live:['Check before going live','Review the current scene and output setup. Do not start any outputs.'],
  color:['Review the grade','Review the selected source and suggest color adjustments.'],
  deliver:['Review export settings','Check the export settings for the selected media. Do not start a job.']
 };
 const idea=$('roomIdea');idea.dataset.draft=ideas[room][1];
 idea.lastChild.textContent=ideas[room][0];
 $('inspector').scrollTop=0;
}
function setChatIdeas(show){
 $('chatIdeas').hidden=!show;
 $('suggestChat').setAttribute('aria-expanded',String(show));

}
function installDesk(icon){
 $('chooseCapture').prepend(icon('inputs'));
 $('displayQuick').replaceChildren(sourceGlyph({kind:'display_capture'}).firstChild,document.createTextNode('Capture display'));
 $('useC922Quick').textContent='Use C922';
 installConversation();
 installMediaControls();
 installClipControls();
 setHistoryPaused(false);
 $('freezeHistory').onclick=()=>setHistoryPaused(!state.historyPaused);
 $('resetHistory').append(deskGlyph('M4 5v6h6M4 11a8 8 0 1 1 2 7'));
 $('resetHistory').onclick=()=>{state.history=[];drawHistory();};
 const filter=$('sourceFilterToggle');
 filter.append(deskGlyph('M3 6h18M6 12h12M10 18h4'));
 filter.onclick=()=>{
  const list=$('sourceFilters');list.hidden=!list.hidden;
  filter.setAttribute('aria-expanded',String(!list.hidden));
 };
 $('sourceFilters').addEventListener('click',()=>{
  filter.classList.toggle('active-filter',!!state.kind);
  filter.title=state.kind?'Filter · '+state.kind:'Filter by source type';
 });

 $('sourceDock').querySelector('.filter-wrap').prepend(deskGlyph('M3 10a7 7 0 1 0 14 0 7 7 0 1 0-14 0M15 15l6 6'));
 const panel=$('aiPanel');
 $('library').prepend($('sceneList').closest('[data-left]'),$('sourceDock'));
 $('sourceDock').querySelector('.dock-foot').remove();
 $('connectAudio').onclick=()=>$('microphonePicker').click();
 $('connectFirstMic').onclick=()=>$('microphonePicker').click();
 $('connectAudio').prepend(icon('mic'));
 $('foldMix').replaceChildren(deskGlyph('M6 9l6 6 6-6'));
 $('foldMix').onclick=()=>{
  const a=state.settings.appearance;
  a.mixerStyle=a.mixerStyle==='fold'?'auto':'fold';
  applyLayout();saveSettings();
 };
 $('mixer').querySelector('h2').prepend(icon('audio'));
 $('aiToggle').prepend(deskGlyph('M21 11a9 8 0 0 1-9 8H8l-5 2 1.5-5A9 8 0 1 1 21 11zM8 11h.1m4 0h.1m4 0h.1'));
 $('chatLogin').append($('refreshSubscription'));
 $('refreshSubscription').title='Refresh connection';
 $('chatPrompt').setAttribute('aria-label','Ask LogicCut');
 $('chatAccount').append(deskGlyph('M8 8a4 4 0 1 0 8 0 4 4 0 1 0-8 0M4 21a8 7 0 0 1 16 0'));
 $('chatMode').append(icon('right'));
 for(const id of ['aiClose','closeModal'])$(id).replaceChildren(deskGlyph('M6 6l12 12M18 6L6 18'));
 $('sendChat').replaceChildren(deskGlyph('M12 20V4M5 11l7-7 7 7'));
 $('chatAccount').onclick=()=>{
  const row=$('chatLogin');row.hidden=!row.hidden;
  $('chatAccount').setAttribute('aria-expanded',String(!row.hidden));

 };
 $('chatPrompt').oninput=()=>{
  const input=$('chatPrompt');input.style.height='auto';
  input.style.height=Math.min(126,input.scrollHeight)+'px';
 };
 $('chatPrompt').rows=1;
 new ResizeObserver(updateGuides).observe($('videoWell').parentElement);
 const visibility=new MutationObserver(changes=>{
  if(changes.some(change=>(change.oldValue!==null)!==change.target.hidden))updateGuides();
 });
 for(const id of ['previewHold','livePreviewImg','programStageLabel'])
  visibility.observe($(id),{attributes:true,attributeOldValue:true,attributeFilter:['hidden']});
 const settings=$('appearanceSettings');
 settings.id='appearanceSettings';settings.title='Settings';settings.setAttribute('aria-label','Settings');
 settings.replaceChildren(icon('panel'),node('span','','Settings'));
 settings.firstChild.replaceWith(deskGlyph('M4 7h16M4 17h16M8 4v6m8 4v6'));
}

// Replies stay text-only. Basic formatting is built from DOM nodes, never parsed as HTML.
function formatReply(value){
 const body=node('div','reply-body');
 let block=null;
 for(const line of String(value).split('\n')){
  if(line.trimStart().startsWith('```')){
   if(block)block=null;
   else {block=node('pre');body.append(block);}
   continue;
  }
  if(block){block.append(document.createTextNode(line+'\n'));continue;}
  if(!line.trim()){body.append(node('div','reply-break'));continue;}
  const heading=/^#{1,4}\s/.test(line),bullet=/^[-*] /.test(line);
  const row=node(heading?'h4':'div',bullet?'reply-bullet':'');
  const text=line.replace(/^#{1,4}\s+|^[-*] /,'');
  for(const part of text.split(/(\*\*[^*]+\*\*|`[^`]+`)/g)){
   if(part.startsWith('**')&&part.endsWith('**'))row.append(node('strong','',part.slice(2,-2)));
   else if(part.length>1&&part.startsWith('`')&&part.endsWith('`'))row.append(node('code','',part.slice(1,-1)));
   else row.append(document.createTextNode(part));
  }
  body.append(row);
 }
 return body;
}

function setChatSearch(open){
 $('chatSearchRow').hidden=!open;
 $('findChat').setAttribute('aria-expanded',String(open));
 if(open){
  $('chatQuery').focus();$('chatQuery').select();
 }else $('chatQuery').value='';
 findMessage(0);updateChatScroll();
}
function findMessage(step){
 const q=$('chatQuery').value.trim().toLocaleLowerCase();
 const rows=[...$('chatThread').querySelectorAll('.chat-message:not(.muted),.tool-card')];
 const hits=rows.filter(row=>q&&row.textContent.toLocaleLowerCase().includes(q));
 const previous=hits.findIndex(row=>row.classList.contains('hit'));
 const at=step?(Math.max(0,previous)+step+hits.length)%Math.max(1,hits.length):0;
 for(const row of rows)row.classList.toggle('hit',hits[at]===row);
 setText('hitCount',!q?'':hits.length?(at+1)+' / '+hits.length:'None');
 $('prevHit').disabled=$('nextHit').disabled=hits.length<2;
 if(hits[at])hits[at].scrollIntoView({block:'center'});
}
// Session conversations deliberately stay out of saved workspaces and storage.
// Park the actual message nodes so Copy, Quote, Reuse and tool expansion survive a switch.
function conversation(cards=new Map()){
 return {title:'',draft:'',context:{kind:'studio',name:'Studio'},choice:null,cards,
  messages:document.createDocumentFragment(),recent:[],include:true,follow:true,scroll:0,records:new Map(),anchor:null,pending:null,turn:null};
}
let activeChat=conversation(state.cards);
const conversations=[activeChat],maxChats=10;
function shortMessage(value){
 const chars=Array.from(String(value));
 return chars.length>1400?chars.slice(0,1400).join('')+'…':String(value);
}
function syncRecent(){chatUI.sync();}
function updateChatScroll(){
 const thread=$('chatThread');
 if(!thread.clientHeight||!$('chatSearchRow').hidden){$('chatLatest').hidden=true;return;}
 const gap=thread.scrollHeight-thread.clientHeight-thread.scrollTop;
 activeChat.follow=gap<=8;
 activeChat.scroll=thread.scrollTop;
 $('chatLatest').hidden=gap<42||thread.clientHeight<68||!$('chatIdeas').hidden;
}
function jumpToLatest(){
 const thread=$('chatThread');
 activeChat.follow=true;
 thread.scrollTop=thread.scrollHeight;$('chatLatest').hidden=true;
}
function showChatList(show){
 if(show&&$('sendChat').disabled){toast('Wait for this reply or stop it first.');return;}
 if(show){
  setChatSearch(false);setChatIdeas(false);
  $('chatLogin').hidden=true;$('chatAccount').setAttribute('aria-expanded','false');
  activeChat.draft=$('chatPrompt').value;
  renderConversations();
 }
 if(!show){
  $('sessionRows').replaceChildren();
  setText('sessionName',activeChat.title||'New chat');
 }
 $('chatList').hidden=!show;
 $('chatListToggle').setAttribute('aria-expanded',String(show));

 if(show)$('newChat').focus({preventScroll:true});
}
function editConversationName(chat,row,title){
 const input=node('input','session-name');
 input.setAttribute('aria-label','Conversation name');input.maxLength=80;
 input.value=title;
 const finish=save=>{
  if(save&&input.value.trim())chat.title=input.value.trim();
  renderConversations();$('chatListToggle').focus({preventScroll:true});
 };
 input.onkeydown=e=>{
  if(e.isComposing)return;
  if(e.key==='Enter'||e.key==='Escape'){e.preventDefault();finish(e.key==='Enter');}
 };
 const save=button('Save','Save conversation name',()=>finish(true));
 const cancel=button('×','Cancel rename',()=>finish(false));
 row.replaceChildren(input,save,cancel);input.focus();input.select();
}
function renderConversations(){
 setText('sessionName',activeChat.title||'New chat');
 const list=$('sessionRows');
 list.replaceChildren();
 $('newChat').disabled=conversations.length>=maxChats;
 $('newChat').title=$('newChat').disabled?'Remove a chat to start another':'Open a new conversation';
 for(const chat of conversations){
  const current=chat===activeChat;
  const title=chat.title||chat.draft.trim().replace(/\s+/g,' ').slice(0,80)||'New conversation';
  const row=node('div','session-item'),item=button('','Open '+title,()=>switchConversation(chat));
  item.append(deskGlyph(current?'M5 12l5 5L20 6':'M4 4h16v12H9l-5 4z'),node('span','',title));
  item.title=title;item.setAttribute('aria-current',String(current));
  const rename=button('','Rename '+title,()=>editConversationName(chat,row,title));
  rename.className='rename-session';rename.title='Rename chat';
  rename.append(deskGlyph('M4 16l11-11 4 4L8 20H4zM13 7l4 4'));
  const remove=button('','Remove '+title,()=>{
   if(!remove.classList.contains('confirm')){
    for(const el of list.querySelectorAll('.confirm')){el.classList.remove('confirm');el.replaceChildren(deskGlyph('M6 6l12 12M6 18 18 6'));}
    remove.classList.add('confirm');remove.textContent='Remove?';return;
   }
   conversations.splice(conversations.indexOf(chat),1);
   if(current){
    if(!conversations.length)conversations.push(conversation());
    switchConversation(conversations[0]);
   }else{renderConversations();$('chatListToggle').focus();}
  });
  remove.className='remove-session';remove.title='Remove from this session';
  remove.append(deskGlyph('M6 6l12 12M6 18 18 6'));row.append(item,rename,remove);list.append(row);
 }
}
function switchConversation(chat){
 if($('sendChat').disabled)return;
 const thread=$('chatThread'),input=$('chatPrompt');
 if(chat!==activeChat){
  Object.assign(activeChat,{draft:input.value,context:state.context,cards:state.cards});
  activeChat.messages.append(...thread.childNodes);
  activeChat=chat;state.cards=chat.cards;
  thread.append(chat.messages);
  input.value=chat.draft;
  modelDesk.show();
  const {kind,name,id,region}=chat.context;selectContext(kind,name,id,region);
  $('regionBox').hidden=true;
 }
 showChatList(false);setChatSearch(false);setChatIdeas(false);
 syncRecent();input.oninput();input.focus();
 if(activeChat.follow)jumpToLatest();else thread.scrollTop=activeChat.scroll;
 updateChatScroll();
}
function newConversation(){
 if($('sendChat').disabled){toast('Wait for this reply or stop it first.');return;}
 if(conversations.length>=maxChats){showChatList(true);toast('Remove a chat to start another.');return;}
 const chat=conversation();conversations.unshift(chat);switchConversation(chat);
}
function installConversation(){
 const thread=$('chatThread'),list=$('chatList');
 $('chatListToggle').append(deskGlyph('M6 9l6 6 6-6'));
 $('chatListToggle').onclick=()=>showChatList(list.hidden);
 $('newChat').onclick=newConversation;
 $('aiPanel').querySelector('.chat-bar').addEventListener('click',e=>{
  if(!list.hidden&&e.target.closest('button:not(#chatListToggle)'))showChatList(false);
 },true);
 $('includeRecent').onchange=e=>chatUI.memory(e.target.checked);
 $('recentScope').onclick=()=>{chatUI.memory(!activeChat.include);$('chatPrompt').focus();};
 $('chatLatest').append(deskGlyph('M12 4v16m-6-6 6 6 6-6'));
 $('chatLatest').onclick=()=>{jumpToLatest();$('chatPrompt').focus();};
 thread.addEventListener('scroll',updateChatScroll,{passive:true});
 new ResizeObserver(()=>{
  if(!thread.clientHeight)return;
  if(activeChat.follow&&$('chatSearchRow').hidden)jumpToLatest();
  updateChatScroll();
 }).observe(thread);
 document.addEventListener('pointerdown',e=>{
  if(!list.hidden&&!e.target.closest('#chatList,.chat-bar'))showChatList(false);
 });
 document.addEventListener('keydown',e=>{
  if(!list.hidden&&e.key==='Escape'&&!e.target.matches('.session-name')){
   e.preventDefault();showChatList(false);$('chatListToggle').focus();
  }
 },true);

 $('findChat').append(deskGlyph('M3 10a7 7 0 1 0 14 0 7 7 0 1 0-14 0M15 15l6 6'));
 $('findChat').onclick=()=>setChatSearch($('chatSearchRow').hidden);
 $('chatQuery').oninput=()=>findMessage(0);
 $('chatQuery').onkeydown=e=>{
  if(e.key==='Enter'){e.preventDefault();findMessage(e.shiftKey?-1:1);}
 };
 $('prevHit').onclick=()=>findMessage(-1);
 $('nextHit').onclick=()=>findMessage(1);
 $('closeSearch').onclick=()=>{setChatSearch(false);$('chatPrompt').focus();};
 $('aiPanel').addEventListener('keydown',e=>{
  if(e.ctrlKey&&e.key.toLowerCase()==='f'&&$('chatThread').childElementCount){
   e.preventDefault();e.stopPropagation();showChatList(false);setChatSearch(true);
  }
 });
}


// Local results describe what the capture engine actually returned.
function assistantReply(turn){
 if(turn.meta||turn.engine!=='Studio local tools'||!turn.cards?.length)return turn.reply;
 const {tool,result,status,arguments:args}=turn.cards[0];
 if(status==='error')return result?.error||'The studio could not complete this command.';
 if(status!=='done')return turn.reply;
 if(tool==='obs_list_scenes'&&Array.isArray(result?.scenes)){
  const rows=result.scenes;
  if(!rows.length)return 'No scenes yet. Use + beside Scenes to create one.';
  const items=rows.map(scene=>{
   const name=typeof scene==='string'?scene:scene.name;
   const count=Array.isArray(scene.items)?scene.items.length:null;
   const label=name===result.active_scene?' (active)':'';
   return '- '+name+label+(count===null?'':' · '+count+(count===1?' source':' sources'));
  });
  return rows.length+(rows.length===1?' scene':' scenes')+'\n'+items.join('\n');
 }
 if(tool==='obs_list_cameras'&&Array.isArray(result?.connected_cameras)){
  const names=result.connected_cameras.map(camera=>'- '+camera.name);
  return names.length?'Connected cameras\n'+names.join('\n'):'No connected cameras found.';
 }
 if(tool==='obs_create_scene')return 'Created the scene “'+args.name+'”.';
 if(tool==='obs_select_scene')return 'Selected “'+args.name+'”.';
 if(tool==='obs_set_studio_mode')return 'Studio mode is '+(args.enabled?'on.':'off.');
 return 'Completed '+toolLabel(tool)+'.';
}



chatUI.install();
modelDesk.install();
says.install();
studioSidebar.install();rightColumn.install();studioTabs.install();
