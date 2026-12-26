'use strict';
const $=id=>document.getElementById(id),native=window.__TAURI_INTERNALS__?.invoke;
const capability=new URLSearchParams(location.hash.slice(1)).get('token')||sessionStorage.getItem('studio-capability');
if(capability){sessionStorage.setItem('studio-capability',capability);history.replaceState(null,'',location.pathname);}
const state={room:'inputs',context:{kind:'studio',name:'Studio'},proposal:null,jobsKey:'',jobData:{},history:[],boot:null,studio:null,settings:null,scale:false,kind:'',selected:null,streaming:false,replay:false,sourceSoloId:null,micSoloId:null,sourceSoloSaved:null,micSoloSaved:null,cards:new Map(),paletteIndex:0,commands:[],filtered:[],preview:null,closed:false};
async function api(op,args={}){if(native)return native('studio_phase6',{op,args});const r=await fetch('/api',{method:'POST',headers:{'Content-Type':'application/json','X-Studio-Token':capability||''},body:JSON.stringify({op,args})});if(!r.ok)throw Error(`Studio server returned ${r.status}`);const v=await r.json();if(!v.ok)throw Error(v.error);return v.result;}
let toastTimer,saveTimer=0,settingsWrite=Promise.resolve(),closing=null,noticeSeen=0,previewAsked=0,previewShown=0; // Two answers can arrive in the wrong order.
function toast(text){$('toast').textContent=String(text).replace(/\bOBS(?: Studio)?\b/g,'capture runtime');$('toast').hidden=false;clearTimeout(toastTimer);toastTimer=setTimeout(()=>$('toast').hidden=true,4500);}
function guarded(fn){return async(...a)=>{try{return await fn(...a)}catch(e){toast(e.message||e);}}}
function bind(id,fn){$(id).onclick=guarded(fn);}
function node(tag,className,text){const n=document.createElement(tag);if(className)n.className=className;if(text!==undefined)n.textContent=text;return n;}
function button(text,label,action,pressed){const b=node('button','',text);b.type='button';if(label)b.setAttribute('aria-label',label);if(pressed!==undefined)b.setAttribute('aria-pressed',String(pressed));b.onclick=guarded(action);return b;}
function setText(id,value){const n=$(id);if(n.textContent!==String(value))n.textContent=String(value);}
function saveSettings(){clearTimeout(saveTimer);saveTimer=setTimeout(flushSettings,220);}
// Resolves when every change so far is on disk.
function flushSettings(){if(saveTimer){clearTimeout(saveTimer);saveTimer=0;settingsWrite=settingsWrite.then(guarded(()=>api('settings',state.settings)));}return settingsWrite;}
// The X button, Alt+F4 and the taskbar all close the window through here.
function closeStudio(){return closing||=(async()=>{
 if(state.replaySaving)showNotice('Studio is saving the last replay. The window closes by itself after that.');
 await Promise.race([flushSettings(),new Promise(done=>setTimeout(done,4000))]);
 state.closed=true; // The engine goes before the window does, so there is nothing left to ask.
 if(native)await native('studio_window_close');else await api('shutdown');
})();}
// Something was lost or stopped. It stays until the person has read it.
function showNotice(text){
 const list=$('notices');[...list.children].find(row=>row.firstChild.textContent===text)?.remove();
 const row=node('div','notice');row.setAttribute('role','alert');
 row.append(node('span','',text),button('Close','Close this message',()=>row.remove()));
 list.append(row);while(list.children.length>3)list.firstChild.remove();
}
// The engine can end an output by itself. The page then follows it.
function applyOutputs(p){
 for(const notice of p.notices||[])if(notice.id>noticeSeen){noticeSeen=notice.id;if(notice.problem)showNotice(notice.text);else toast(notice.text);}
 const replay=!!p.studio?.status?.replay_buffer?.active;
 state.replay=replay;state.replaySaving=!!p.outputs?.replay_buffer?.saving;
 $('saveReplay').hidden=!replay;$('saveReplay').disabled=state.replaySaving;
 setText('saveReplay',state.replaySaving?'Saving replay…':'Save replay');setText('replayButton',replay?'Stop replay':'Replay buffer');
 if(!p.outputs||!state.destinations)return;
 const streams=Object.entries(p.outputs).filter(([id])=>id.startsWith('destination:')).map(([id,s])=>[id.slice(12),s.live]);
 const active=streams.map(([id])=>id),live=streams.filter(([,on])=>on).map(([id])=>id);
 if(String([active,'/',live])!==String([state.destinations.active,'/',state.destinations.live]))renderDestinations({...state.destinations,active,live});
}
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
function sourceType(s){return s.kind==='camera_dshow'||s.kind==='droid_cam'||s.kind==='droidcam'||s.kind==='camera'?'camera':s.kind?.includes('audio')||s.kind==='microphone'?'audio':s.kind||'source';}
function liveSources(){return(current()?.items||[]).map(i=>({...i.source,visible:i.transform.visible,locked:state.studio?.studio?.status?.scene_items?.[i.id]?.locked||false,item:i}));}
function liveMics(){const rows=(state.studio?.studio?.audio_sources||[]).filter(s=>s.kind==='audio_input'||s.kind==='audio_output');return rows.map(s=>({...s,muted:s.audio.muted,tracks:s.audio.tracks,group:'Live input',solo:state.micSoloId===s.id}));}
async function sourceWindow(offset,limit){const query=$('sourceSearch').value;if(state.scale)return api('scale_window',{kind:state.kind==='audio'?'microphone':state.kind,query,offset,limit});const rows=liveSources().filter(s=>(!state.kind||sourceType(s)===state.kind)&&(s.name+' '+sourceType(s)).toLowerCase().includes(query.toLowerCase()));return{total:rows.length,rows:rows.slice(offset,offset+limit)};}
async function micWindow(offset,limit){const query=$('mixerSearch').value;if(state.scale)return api('scale_window',{kind:'microphone',query,offset,limit});const rows=liveMics().filter(s=>s.name.toLowerCase().includes(query.toLowerCase()));return{total:rows.length,rows:rows.slice(offset,offset+limit)};}
async function tool(name,args={}){if(name==='obs_set_studio_mode'&&args.enabled===false){$('scenePreviewImg').removeAttribute('src');delete $('scenePreviewImg').dataset.url;await new Promise(requestAnimationFrame);}const result=await api('tool',{tool:name,arguments:args});if(['obs_create_scene','obs_add_source','obs_import_scene_collection','obs_connect_microphone'].includes(name))await fullRefresh();else await refreshStudio();return result;}
async function refreshStudio(){const turn=++previewAsked,p=await api('preview');if(turn<previewShown)return;previewShown=turn;state.preview=p;if(state.studio){state.studio.active_scene=p.scene;state.studio.recording=p.recording;state.studio.studio.status=p.studio?.status||state.studio.studio.status;state.studio.studio.transitions=p.studio?.transitions||state.studio.studio.transitions;if(p.layers){const scene=state.studio.scenes.find(s=>s.name===p.scene);if(scene)scene.items=p.layers;}}applyOutputs(p);applyPreview(p);}
async function fullRefresh(){state.boot=await api('bootstrap');state.studio=state.boot.studio;renderStudio();await refreshStudio();}
function sourceRow(s){const r=node('div','source-row');r.dataset.id=s.id;r.tabIndex=0;r.setAttribute('role','group');r.setAttribute('aria-label',s.name);decorate(r,sourceType(s),s.name,s.id);const name=node('div','source-name');name.title=s.name;name.append(node('strong','',s.name),node('small','',s.group||sourceType(s).replaceAll('_',' ')));r.append(sourceGlyph(s),name);r.onclick=()=>selectSource(s);r.classList.toggle('selected-source',state.selected?.id===s.id);
 r.onkeydown=e=>{
  if(e.target!==r)return;
  if(e.key==='Enter'||e.key===' '){e.preventDefault();selectSource(s);}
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
 r.append(b);}return r;}
function selectSource(s){state.selected=s;
 if(state.room==='inputs')showTab('properties');
 for(const row of $('sourceList').querySelectorAll('.source-row'))row.classList.toggle('selected-source',row.dataset.id===String(s.id));
 selectContext(sourceType(s),s.name,s.id);setText('selectedSource',s.name);const wrap=$('sourceProperties');wrap.replaceChildren();renderSourceInspector(s,wrap);
 if(s.filters?.length){wrap.append(node('h3','','Filters'));for(const f of s.filters){const b=button(f.name,'Toggle '+f.name,async()=>{await tool('obs_manage_filter',{scene:current().name,source:s.name,action:'toggle',name:f.name});toast('Filter toggled');});wrap.append(b);}}}
async function patchMic(s,patch){
 if(state.scale)await api('scale_bulk',{ids:[s.id],patch});
 else{await writeMic(s,patch);await refreshStudio();}
 await mixer.draw(true);
}
async function writeMic(s,patch){
 await api('tool',{tool:'obs_set_audio_mixer',arguments:{source:s.name,patch}});
 const original=state.studio.studio.audio_sources.find(r=>r.id===s.id);
 if(original)Object.assign(original.audio,patch);
}
async function soloMic(s){
 if(state.scale)return patchMic(s,{solo:!s.solo});
 const rows=liveMics(),enable=state.micSoloId!==s.id;
 const saved=state.micSoloSaved??=new Map(rows.map(m=>[m.id,m.muted]));
 state.micSoloId=s.id;
 try{
  for(const mic of rows)await writeMic(mic,{muted:enable?mic.id!==s.id:saved.get(mic.id)??mic.muted});
  if(!enable){state.micSoloSaved=null;state.micSoloId=null;}
 }finally{
  try{await refreshStudio();}finally{await mixer.draw(true);}
 }
}
function micRow(s){const r=node('div','mixer-row');r.dataset.id=s.id;decorate(r,'microphone',s.name,s.id);r.onclick=()=>{state.selected=s;selectContext('microphone',s.name,s.id);};const n=node('div','mixer-name');n.append(node('strong','',s.name),node('span','',s.group||'Live input'));const well=node('div','meter-well'),fill=node('div','meter-fill');const hold=node('i','meter-hold');hold.dataset.hold=s.id;well.append(fill,hold);const peak=node('span','peak mono','— dBFS');peak.dataset.peak=s.id;fill.dataset.meter=s.id;r.append(n,well,peak,button(s.muted?'Unmute':'Mute','Mute '+s.name,()=>patchMic(s,{muted:!s.muted}),s.muted),button('S','Solo '+s.name,()=>soloMic(s),s.solo||false));const routes=node('div','route-tracks');for(let i=1;i<=6;i++)routes.append(button(String(i),`Route ${s.name} to track ${i}`,()=>patchMic(s,{tracks:(s.tracks||[]).includes(i)?s.tracks.filter(t=>t!==i):[...(s.tracks||[]),i].sort()}),(s.tracks||[]).includes(i)));r.append(routes);
 n.tabIndex=0;n.setAttribute('role','button');n.title='Monitor '+s.name;
 n.onkeydown=e=>{if(e.key==='Enter'||e.key===' '){e.preventDefault();r.click();}};
 for(const b of r.querySelectorAll('button'))b.title=b.getAttribute('aria-label');
 return r;}
const sources=new VirtualList($('sourceList'),56,sourceWindow,sourceRow),mixer=new VirtualList($('mixerList'),64,micWindow,micRow);
let previewUrl='',lastDecoded=0,lastFresh=-Infinity,previewMode='mjpeg',pendingFrame=false,holdFrameUntil=0;
function retainPicture(){const image=$('livePreviewImg'),canvas=$('previewHold');if(!image.naturalWidth)return;try{canvas.width=image.naturalWidth;canvas.height=image.naturalHeight;canvas.getContext('2d').drawImage(image,0,0);holdFrameUntil=performance.now()+600;canvas.hidden=false;}catch{canvas.hidden=true;}}
function applyPreview(p){const live=p.obs_live===true;
 const devices=p.connected_cameras||[];
 $('chooseCapture').hidden=!live;
 $('displayQuick').hidden=!live||!devices.some(device=>device.device_id==='monitor_capture');
 $('monitorStatus').classList.toggle('test',!live);setText('liveStatus',live?(p.has_non_black_frame?'Signal ready':'No signal'):'Test session');setText('backendStatus',live?'LogicCut Studio · native capture':'Studio test backend · synthetic media');setText('cameraBadge',p.active_camera?.name||'No camera selected');const elapsed=p.recording?.active?Math.max(0,Date.now()-Date.parse(p.recording.started_utc)):p.recording?.duration_ms||0;setText('recordClock',new Date(Number.isFinite(elapsed)?elapsed:0).toISOString().slice(11,19));setText('droidcamPicker',p.droidcam_reachable?'DroidCam · reachable':p.camera_defaults?.droidcam?.wifi_ip?'DroidCam · offline':'DroidCam connection');$('recordButton').textContent=p.recording?.active?'■ Stop recording':'● Record';
 if(['inputs','edit','live','color'].includes(state.room)&&live&&/^http:\/\/127\.0\.0\.1:\d+\/preview\.mjpg(?:\?token=[a-f0-9-]{36})?$/.test(p.preview_url||'')){if(p.preview_url!==previewUrl||!$('livePreviewImg').getAttribute('src')){retainPicture();previewUrl=p.preview_url;previewMode='mjpeg';lastDecoded=performance.now();if(!document.hidden){$('livePreviewImg').src=previewUrl;}}if(p.has_non_black_frame)lastFresh=performance.now();const image=$('livePreviewImg');if(performance.now()-lastDecoded>4000&&image.naturalWidth===0)previewMode='jpeg';if(previewMode==='jpeg'&&!pendingFrame&&!document.hidden){pendingFrame=true;image.src=previewUrl.replace('preview.mjpg','frame.jpg')+'&t='+Date.now();}const fresh=image.naturalWidth>0&&performance.now()-lastFresh<4000;const holding=!fresh&&performance.now()<holdFrameUntil;$('previewHold').hidden=!holding;image.hidden=!fresh;$('monitorStatus').hidden=fresh||holding;
 }else{$('livePreviewImg').hidden=true;$('previewHold').hidden=true;$('monitorStatus').hidden=false;}
 const status=p.camera_status||'Waiting for camera';
 const phone=!!p.droidcam_busy_by_obs||/DroidCam/i.test(status);
 const label=p.droidcam_busy_by_obs?'Phone camera in use':phone?'Connecting to your phone':
  p.has_non_black_frame?'Opening preview':status;
 const hint=p.droidcam_busy_by_obs?'Close the other camera app. Studio will reconnect automatically.':p.camera_status_subtitle||(phone?status:'');
 setText('monitorStatusText',live?label:'Your studio is ready');
 setText('monitorHint',live?hint:'Test session · synthetic media');
 $('monitorHint').hidden=live&&!hint;
 $('monitorStatusText').title=live?status:'';
 const secondary=state.room==='live'?p.scene_preview:null,image2=$('scenePreviewImg');if(secondary?.preview_url&&!document.hidden){if(image2.dataset.url!==secondary.preview_url||!image2.getAttribute('src')){image2.dataset.url=secondary.preview_url;image2.src=secondary.preview_url;}}else{image2.removeAttribute('src');delete image2.dataset.url;}const secondaryLive=secondary?.has_non_black_frame&&image2.naturalWidth>0;image2.hidden=!secondaryLive;$('previewSceneInfo').hidden=!!secondaryLive;updateMeters(p.source_levels_db||[]);
 renderScenes();setText('activeSceneName',state.clipPath?baseName(state.clipPath):p.scene||'No scene');}
$('livePreviewImg').onload=()=>{pendingFrame=false;lastDecoded=performance.now();};$('livePreviewImg').onerror=()=>{pendingFrame=false;previewMode='jpeg';};
function renderDestinations(v){state.destinations=v;setText('vaultSummary',v.targets.length+' saved · '+v.targets.filter(d=>d.enabled).length+' enabled · '+(v.live||v.active).length+' live'+(v.active.length>(v.live||v.active).length?' · connecting…':''));state.streaming=v.active.length>0;setText('streamButton',state.streaming?'Stop streams':'Start stream');$('destinations').replaceChildren(...v.targets.map(d=>{const r=node('div','destination-row');decorate(r,'destination',d.name,d.id);r.onclick=()=>selectContext('destination',d.name,d.id);r.append(node('strong','',d.name),node('p','muted',d.server_url),node('p','mono',d.stream_key));const a=node('div','destination-actions');a.append(button(d.enabled?'Enabled':'Disabled','Toggle '+d.name,async()=>renderDestinations(await api('destination_save',{...d,stream_key:'',enabled:!d.enabled})),d.enabled),button('Edit','Edit '+d.name,()=>{$('destinationId').value=d.id;$('destinationName').value=d.name;$('destinationUrl').value=d.server_url;$('streamKey').value='';}),button('Remove','Remove '+d.name,async()=>renderDestinations(await api('destination_remove',{id:d.id}))));r.append(a);return r;}));}
function logiccutHealth(v){setText('logiccutHealth',v.available?`Connected · repository ${v.repo_health}. ${v.environments.filter(e=>e.available).map(e=>e.name).join(' + ')} environment available.`:v.message);}
async function loadScale(){await api('scale_seed');state.scale=true;renderStudio();await Promise.all([sources.reset(),mixer.reset()]);toast('Scale test · 120 camera and 120 microphone fixtures loaded');}
async function bulkMic(patch){if(state.scale){const ids=[];for(let offset=0;offset<120;offset+=100){const v=await api('scale_window',{kind:'microphone',query:$('mixerSearch').value,offset,limit:100});ids.push(...v.rows.map(r=>r.id));}await api('scale_bulk',{ids,patch});}else{const rows=liveMics(),matches=rows.filter(s=>s.name.toLowerCase().includes($('mixerSearch').value.toLowerCase()));if(patch.solo){const enable=!state.bulkSoloSaved;if(enable)state.bulkSoloSaved=new Map(rows.map(s=>[s.id,s.muted]));const selected=new Set(matches.map(s=>s.id));for(const s of rows)await api('tool',{tool:'obs_set_audio_mixer',arguments:{source:s.name,muted:enable?!selected.has(s.id):state.bulkSoloSaved.get(s.id)}});if(!enable)state.bulkSoloSaved=null;$('soloAll').setAttribute('aria-pressed',String(enable));}else for(const s of matches)await api('tool',{tool:'obs_set_audio_mixer',arguments:{source:s.name,...patch}});await fullRefresh();}await mixer.draw(true);}
function modal(title,content){if($('modalBackdrop').hidden)state.lastFocus=document.activeElement;$('modalTitle').textContent=title;$('modalBody').replaceChildren(content);$('modalBackdrop').hidden=false;$('closeModal').focus();}
function closeModal(){$('modalBackdrop').hidden=true;state.cameraList?.destroy();state.cameraList=null;state.lastFocus?.focus();}
async function cameraPicker(){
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

function sourcePicker(){
 const scene=current();
 if(!scene){toast('Create a scene before adding a source.');return;}
 const wrap=node('div','source-picker'),filter=node('input'),choices=node('div','source-choices');
 filter.type='search';filter.placeholder='Search input types';filter.setAttribute('aria-label','Search input types');
 const options=[
  ['camera','Camera or display','Webcam or screen',cameraPicker],
  ['audio','Microphone','Audio input',microphones],
  ['phone','Phone camera','DroidCam over Wi-Fi or USB',droidcam],
  ['media','Media file','Video or audio'],
  ['image','Image','PNG or JPEG'],
  ['text','Text','Titles and labels'],
  ['color','Solid color','Backdrop or color layer']
 ];
 for(const [kind,title,description,run] of options){
  const option=button('',title,run||(()=>sourceForm(kind,title,scene)));
  option.dataset.sourceKind=kind;
  const label=node('span','source-option-text');
  label.append(node('strong','',title),node('small','',description));
  option.append(sourceGlyph({kind}),label);choices.append(option);
 }
 const none=node('p','no-source-type','No matching input types');none.hidden=true;
 filter.oninput=()=>{
  const query=filter.value.trim().toLowerCase();
  const aliases={color:'background colour',camera:'monitor screen capture',phone:'iphone mobile',image:'photo picture jpg',media:'movie music clip mp4',text:'caption label',audio:'mic sound'};
  for(const item of choices.children){
   const terms=item.textContent.toLowerCase()+' '+aliases[item.dataset.sourceKind];
   item.hidden=!query.split(/\s+/).every(word=>terms.includes(word));
  }
  none.hidden=!!choices.querySelector('button:not([hidden])');
 };
 filter.onkeydown=e=>{
  if(!['ArrowDown','Enter'].includes(e.key)||e.isComposing)return;
  e.preventDefault();const first=choices.querySelector('button:not([hidden])');
  if(e.key==='Enter')first?.click();else first?.focus();
 };
 choices.onkeydown=e=>{
  if(!['ArrowDown','ArrowUp','ArrowLeft','ArrowRight'].includes(e.key))return;
  const items=[...choices.querySelectorAll('button:not([hidden])')],index=items.indexOf(e.target);
  const columns=new Set(items.map(item=>item.offsetLeft)).size;
  const next=index+({ArrowDown:columns,ArrowUp:-columns,ArrowLeft:-1,ArrowRight:1})[e.key];
  e.preventDefault();if(next<0)filter.focus();else items[next]?.focus();
 };
 const advanced=button('Advanced source settings','Advanced source settings',()=>{
  closeModal();showTab('properties');
  const details=$('toolSelect').closest('details');if(details)details.open=true;
  $('toolSelect').value='obs_add_source';setToolTemplate();
  $('toolArgs').value=JSON.stringify({scene_id:scene.id,name:'',kind:'window_capture',settings:{}},null,2);
  $('toolArgs').focus();
 });
 advanced.className='advanced-source';
 const footer=node('div','source-footer'),target=node('span','muted',scene.name);target.title=scene.name;
 footer.append(target,advanced);wrap.append(filter,choices,none,footer);
 modal('Add source',wrap);filter.focus();
}
// OBS stores color sources as ABGR. Editing the swatch preserves the layer's alpha.
function layerColor(hex,alpha=255){
 return (alpha*0x1000000+Number.parseInt(hex.slice(5,7)+hex.slice(3,5)+hex.slice(1,3),16))>>>0;
}
function layerHex(value){
 return '#'+[0,8,16].map(shift=>((value>>>shift)&255).toString(16).padStart(2,'0')).join('');
}
function sourceForm(kind,title,scene){
 const form=node('form','new-source'),controls=node('div','new-source-controls');
 const existing=new Set(state.studio.scenes.flatMap(s=>[s.name,...(s.items||[]).map(item=>item.source?.name)]));
 function field(label,id,type,value=''){
  const row=node('div','source-field'),caption=node('label','',label),control=node(type==='textarea'?'textarea':'input');
  caption.htmlFor=id;row.append(caption);control.id=id;control.value=value;control.required=true;
  if(type==='textarea')control.rows=3;else control.type=type;
  row.append(control);form.append(row);return control;
 }
 let proposed=title,suffix=2;
 while(existing.has(proposed))proposed=title+' '+suffix++;
 const name=field('Source name','newSourceName','text',proposed);
 name.maxLength=120;
 const image=kind==='image',media=kind==='media';
 let content,width,height,repeat;
 if(media||image){
  content=field(image?'Image file':'Media file','sourceFile','text');
  content.placeholder='Local file path';content.spellcheck=false;
  if(native){
   const browse=button('Choose file','Choose source file',async()=>{
    const path=await native('studio_choose_media',{videoOnly:false,imageOnly:image});
    if(path){content.value=path;content.title=path;content.scrollLeft=content.scrollWidth;content.setCustomValidity('');}
   });
   const row=node('div','source-file-row');content.replaceWith(row);row.append(content,browse);
  }
  if(media){
   const label=node('label','repeat-source');repeat=node('input');repeat.type='checkbox';
   label.append(repeat,document.createTextNode('Loop playback'));form.append(label);
  }
 }else if(kind==='text'){
  content=field('Text on screen','sourceText','textarea');content.placeholder='Enter your title or label';
 }else if(kind==='color'){
  content=field('Layer color','sourceTint','color','#253448');
  const row=node('div','color-field'),hex=node('input');hex.value=content.value.toUpperCase();
  hex.setAttribute('aria-label','Hex color');hex.pattern='#[A-Fa-f0-9]{6}';hex.required=true;hex.maxLength=7;
  content.replaceWith(row);row.append(content,hex);content.oninput=()=>{hex.value=content.value.toUpperCase();};
  hex.oninput=()=>{if(hex.validity.valid)content.value=hex.value;};
 }
 if(kind==='color'){
  width=field('Width','sourceWidth','number','1920');height=field('Height','sourceHeight','number','1080');
  const dimensions=node('div','layer-size');
  for(const el of [width,height]){el.min=1;el.max=8192;dimensions.append(el.parentElement);}
  form.append(dimensions);
 }
 const add=node('button','commit','Add source');add.type='submit';
 const back=button('Back','Back to input types',sourcePicker);
 const note=node('p','muted','Adds a visible layer to '+scene.name+'.');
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
  else settings.color=layerColor(value);
  if(width)Object.assign(settings,{width:width.valueAsNumber,height:height.valueAsNumber});
  add.disabled=back.disabled=true;
  try{
   await tool('obs_add_source',{scene_id:scene.id,name:label,kind,settings});
   if(!form.isConnected||$('modalBackdrop').hidden)return;
   closeModal();
   if(current()?.id===scene.id&&!state.scale){
    $('sourceSearch').value='';$('sourceFilters').querySelector('[data-kind=""]').click();
    const added=liveSources().find(s=>s.name===label);
    if(added){selectSource(added);$('sourceList').scrollTop=$('sourceList').scrollHeight;}
   }
   toast('Added '+label+' to '+scene.name);
  }catch(error){issue.textContent=error.message||String(error);issue.hidden=false;}
  finally{add.disabled=back.disabled=false;}
 });
 modal(title,form);name.focus();name.select();
}
function toolLabel(name){return String(name).replace(/^obs_/,'').replaceAll('_',' ');}
function chatMessage(role,text,context){
 const m=node('div','chat-message '+role),name=role==='user'?'You':'LogicCut';
 m.append(node('small','',context?name+' · '+context:name),role==='user'?document.createTextNode(text):formatReply(text));
 if(role==='user'){
  const reuse=button('Reuse','Reuse this prompt',()=>{
   const draft=$('chatPrompt');
   draft.value+=(draft.value?'\n':'')+text;draft.oninput();draft.focus();
  });
  reuse.className='reuse-prompt';m.append(reuse);
 }else{
  const copy=button('Copy','Copy response',async()=>{await navigator.clipboard.writeText(text);copy.textContent='Copied';setTimeout(()=>copy.textContent='Copy',1500);});
  copy.className='copy-response';
  const quote=button('Quote','Quote this response in the draft',()=>{
   const input=$('chatPrompt');
   const excerpt=String(text).split('\n').map(line=>'> '+line).join('\n');
   input.value+=(input.value?'\n\n':'')+excerpt+'\n\n';
   input.oninput();input.focus();input.setSelectionRange(input.value.length,input.value.length);
   input.scrollTop=input.scrollHeight;
  });
  quote.className='quote-response';
  const actions=node('div','reply-actions');actions.append(copy,quote);m.append(actions);
 }
 const thread=$('chatThread');thread.append(m);positionChat();
 while(thread.children.length>150){
  const row=thread.firstElementChild;
  if(row.classList.contains('tool-card')){
   for(const [id,card] of state.cards)if(card===row){state.cards.delete(id);break;}
  }
  row.remove();
 }
 if(role==='user'||activeChat.follow)jumpToLatest();
}
function renderCards(cards){
 for(const card of cards){
  let el=state.cards.get(card.id);
  if(!el){
   el=node('details','tool-card');el.open=state.settings.appearance.chatTools==='open';
   const summary=node('summary');
   const label=toolLabel(card.tool);
   summary.append(deskGlyph('M9 6l6 6-6 6'),node('strong','',label.charAt(0).toUpperCase()+label.slice(1)),node('span','pill',card.status));
   el.append(summary,node('code','tool-id',card.tool),node('pre'));
   $('chatThread').append(el);state.cards.set(card.id,el);
   if(state.cards.size>100){
    const id=state.cards.keys().next().value;state.cards.get(id).remove();state.cards.delete(id);
   }
  }
  el.dataset.status=card.status;
  el.querySelector('.pill').textContent=card.status;
  const detail=JSON.stringify({arguments:card.arguments,result:card.result},null,2);
  const pre=el.querySelector('pre');
  if(pre.textContent!==detail)pre.textContent=detail;
 }
}
async function chatStream(args,onEvent){
 if(native){const unlisten=await window.__TAURI__.event.listen('studio-ai',e=>onEvent(e.payload));try{return await api('chat',args);}finally{unlisten();}}
 const r=await fetch('/api/chat/stream',{method:'POST',headers:{'Content-Type':'application/json','X-Studio-Token':capability||''},body:JSON.stringify({op:'chat',args})});
 if(!r.ok)throw Error(`Studio server returned ${r.status}`);
 const reader=r.body.getReader(),decoder=new TextDecoder();let buffer='',result;
 while(true){const {value,done}=await reader.read();buffer+=decoder.decode(value||new Uint8Array(),{stream:!done});let end;while((end=buffer.indexOf('\n\n'))>=0){const line=buffer.slice(0,end);buffer=buffer.slice(end+2);if(line.startsWith('data: ')){const event=JSON.parse(line.slice(6));onEvent(event);if(event.type==='complete')result=event.result;if(event.type==='error')throw Error(event.error);}}if(done)break;}
 if(!result)throw Error('AI connection ended before completion');return result;
}
async function sendChat(prompt){
 if(!prompt.trim())return;
 if(!state.settings||!state.studio){toast('Studio is still connecting');return;}
 if(state.settings.appearance?.cinema)toggleCinema(false);
 toggleAI(true);
 const send=$('sendChat'),stop=$('stopChat'),thread=$('chatThread'),input=$('chatPrompt');
 if(send.disabled){toast('Wait for this reply or stop it first.');return;}
 if(new TextEncoder().encode(prompt).length>16000){toast('This message is too long. Shorten it before sending.');return;}
 setChatIdeas(false);setChatFold(false);
 const model=$('aiModel').value;
 if(!activeChat.title)activeChat.title=prompt.replace(/\s+/g,' ').trim().slice(0,80);
 if(conversations.length>1)setText('sessionName',activeChat.title);
 const context=activeChat.include&&activeChat.recent.length?
  {...state.context,previous_exchanges:activeChat.recent.map(turn=>({...turn}))}:state.context;
 chatMessage('user',prompt,state.context.kind==='studio'?'':state.context.name);
 if(input.value===prompt){input.value='';input.oninput();}
 setChatSearch(false);
 send.hidden=send.disabled=true;
 $('chatListToggle').disabled=true;
 stop.hidden=false;stop.disabled=true;
 setText('agentWord','Working…');
 const pending=node('div','chat-message muted chat-pending','Preparing request…');
 thread.append(pending);thread.scrollTop=thread.scrollHeight;
 const started=performance.now();
 state.aiProgress=[];
 let stopping=null,finished=false;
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
  const v=await chatStream({prompt,model,context},event=>{
   state.aiProgress.push({type:event.type,stage:event.stage,ms:performance.now()-started});
   if(state.aiProgress.length>200)state.aiProgress.shift();
   if(event.type==='tool_progress')renderCards([event.card]);
   if(stopping||finished)return;
   stop.disabled=false;
   if(event.type==='tool_progress')pending.textContent=toolLabel(event.card.tool)+' · '+event.card.status;
   else if(event.type==='model_delta')pending.textContent='Writing reply…';
   else if(event.type==='progress')pending.textContent=event.stage==='accepted'?'Checking your workspace…':'Thinking…';
  });
  finished=true;stop.disabled=true;pending.remove();
  const reply=assistantReply(v);
  renderCards(v.cards);chatMessage('assistant',reply,v.engine==='Studio local tools'?'Local':model);
  // Only completed messages are eligible. Keep tool arguments, raw results and media out.
  activeChat.recent.push({user:shortMessage(prompt),assistant:shortMessage(reply)});
  if(activeChat.recent.length>3)activeChat.recent.shift();
  syncRecent();
  await fullRefresh();renderStudio();
 }catch(error){
  const message=error.message||String(error);
  if(/AI turn cancelled/i.test(message)){
   const stopped=node('div','chat-message muted chat-stopped','Reply stopped');
   thread.append(stopped);
  }else chatMessage('assistant',message);
 }finally{
  // Settle any outstanding cancellation before accepting another request.
  finished=true;stop.disabled=true;
  if(stopping)await stopping;
  stop.onclick=null;
  stop.hidden=true;send.hidden=send.disabled=false;
  pending.remove();setText('agentWord','Ask LogicCut');
  $('chatListToggle').disabled=false;
  if(activeChat.follow)jumpToLatest();else updateChatScroll();
 }
}

function shortcutText(e){const key=e.key===' '?'Space':e.key.length===1?e.key.toUpperCase():e.key;if(key==='?'||e.key==='/')return key==='?'?'?':(e.ctrlKey?'Ctrl+':'')+'/';return[e.ctrlKey?'Ctrl':'',e.altKey?'Alt':'',e.shiftKey?'Shift':'',e.metaKey?'Meta':'',key].filter(Boolean).join('+');}
function fuzzy(query,label){let i=0;for(const char of label.toLowerCase())if(char===query[i])i++;return i===query.length;}
async function toggleRecord(){await tool(state.studio.recording?.active?'obs_stop_recording':'obs_start_recording');}
async function toggleStream(){renderDestinations(await api(state.streaming?'destination_stop':'destination_start'));}
async function toggleStudio(){await tool('obs_set_studio_mode',{enabled:!state.studio.studio.transitions.studio_mode});renderStudio();}
function setToolTemplate(){const t=state.boot.catalog.find(t=>t.name===$('toolSelect').value);$('toolArgs').value=JSON.stringify(schemaExample(t?.inputSchema),null,2);}
function schemaExample(schema){if(!schema)return{};if(schema.default!==undefined)return schema.default;if(schema.enum)return schema.enum[0];if(schema.$ref)return{};if(schema.type==='string')return'';if(schema.type==='boolean')return false;if(schema.type==='integer'||schema.type==='number')return 0;if(schema.type==='array')return[];return Object.fromEntries((schema.required||[]).map(k=>[k,schemaExample(schema.properties?.[k])]));}
async function soloSource(s){
 if(sourceType(s)==='audio'){const mic=liveMics().find(m=>m.id===s.id);if(mic)await soloMic(mic);return;}
 const rows=liveSources().filter(r=>sourceType(r)!=='audio'),scene=current().name;
 const enable=state.sourceSoloId!==s.id;
 const saved=state.sourceSoloSaved??=new Map(rows.map(r=>[r.id,r.visible]));
 state.sourceSoloId=s.id;
 try{
  for(const source of rows){
   const visible=enable?source.id===s.id:saved.get(source.id)??source.visible;
   await api('tool',{tool:'obs_set_scene_item_state',arguments:{scene,source:source.name,state:{visible}}});
  }
  if(!enable){state.sourceSoloSaved=null;state.sourceSoloId=null;}
 }finally{await refreshStudio();}
}
const roomNames=['inputs','edit','live','color','audio','deliver'];
const roomCopy={inputs:['Source inspector','Choose a source, connect a device, and check the signal.'],edit:['Processing','Set the media and processing preset for your next edit.'],live:['Live production','Prepare a scene or manage your streaming destinations.'],color:['Source color','Primaries and LUTs apply to the selected video source.'],audio:['Audio routing','Select a microphone. Route it to any of six recording tracks.'],deliver:['Delivery','Review renders and manage your destination vault.']};
function applyLayout(){
 if(!state.settings)return;
 const l=state.settings.layout,a=state.settings.appearance||{},root=document.documentElement;
 root.dataset.navigation=a.navigation||'full';
 for(const swatch of document.querySelectorAll('[data-swatch]'))swatch.setAttribute('aria-pressed',String(swatch.dataset.swatch===(a.accent||'amber')));
 root.dataset.scenery=a.scenery||'dusk';
 root.dataset.chrome=a.chrome||'auto';
 updateGuides();
 root.dataset.theme=a.theme||'dark';root.dataset.accent=a.accent||'amber';root.dataset.density=a.density||'comfortable';root.dataset.preset=a.preset||'Director';root.classList.toggle('cinema',a.cinema===true);
 const available=Math.max(220,innerWidth-600),left=Math.max(220,Math.min(360,available,l.left||250)),right=Math.max(260,Math.min(420,innerWidth-(l.left_open===false?0:left)-480,l.right||320));
 root.style.setProperty('--left',left+'px');root.style.setProperty('--right',right+'px');root.style.setProperty('--mixer',Math.max(120,Math.min(innerHeight*.32,l.mixer||180))+'px');
 $('deck').hidden=l.left_open===false;$('drawerOpen').hidden=l.left_open!==false;$('workspace').classList.toggle('left-closed',l.left_open===false);$('deckToggle').setAttribute('aria-expanded',String(l.left_open!==false));
 $('themeToggle').title=(a.theme==='light'?'Dark':'Light')+' theme';
 const open=l.right_open===true,docked=a.chatMode==='dock';
 $('aiPanel').hidden=!open;
 $('workspace').classList.toggle('right-open',open&&docked);
 $('aiPanel').classList.toggle('floating',!docked);
 root.dataset.mixerStyle=a.mixerStyle||'auto';
 $('foldMix').setAttribute('aria-expanded',String(a.mixerStyle!=='fold'));
 $('foldMix').title=a.mixerStyle==='fold'?'Expand audio mixer':'Collapse audio mixer';
 $('foldMix').setAttribute('aria-label',$('foldMix').title);
 root.dataset.chatText=a.chatText||'regular';
 if(root.dataset.chatTools!==(a.chatTools||'compact')){
  root.dataset.chatTools=a.chatTools||'compact';
  for(const card of state.cards.values())card.open=a.chatTools==='open';
 }
 root.dataset.sourceStyle=a.sourceStyle||'detail';
 const rowHeight=a.sourceStyle==='simple'?40:56;
 if(sources.height!==rowHeight){sources.height=rowHeight;sources.reset();}
 root.dataset.chatSurface=a.chatSurface||'glass';
 root.dataset.rail=a.rail||'left';
 positionChat();$('aiToggle').setAttribute('aria-expanded',String(open));
 root.classList.toggle('bottom-closed',l.bottom_open===false);$('cinemaBar').hidden=a.cinema!==true;$('cinemaToggle').setAttribute('aria-pressed',String(a.cinema===true));
 if(state.resizers){
  for(const [side,size,min,max] of [['left',left,220,360],['right',right,260,420],['mixer',Math.max(120,Math.min(innerHeight*.32,l.mixer||180)),120,innerHeight*.32]]){
   const handle=state.resizers[side];
   handle.setAttribute('aria-valuenow',Math.round(size));
   handle.setAttribute('aria-valuemin',min);handle.setAttribute('aria-valuemax',Math.round(max));
   handle.setAttribute('aria-valuetext',Math.round(size)+' pixels');
  }
  state.resizers.left.hidden=l.left_open===false;state.resizers.right.hidden=!open||!docked;}
}
function toggleDock(side){const key=side+'_open';state.settings.layout[key]=!state.settings.layout[key];applyLayout();saveSettings();}
function toggleAI(open=$('aiPanel').hidden){if(!$('chatList').hidden)showChatList(false);state.settings.layout.right_open=open;applyLayout();saveSettings();if(open){minimizeChat(false);$('chatPrompt').focus();positionChat();}}
function toggleTheme(){const next=document.documentElement.dataset.theme==='light'?'dark':'light';state.settings.appearance.theme=next;applyLayout();$('themeToggle').setAttribute('aria-label','Switch to '+(next==='dark'?'light':'dark')+' theme');saveSettings();}
function showTab(name,reveal=true){
 if(reveal&&state.room==='inputs')setInspector(true);
 if(reveal&&state.room!=='inputs'&&state.settings.layout.left_open===false){state.settings.layout.left_open=true;applyLayout();}document.querySelectorAll('[data-tab]').forEach(b=>b.setAttribute('aria-selected',String(b.dataset.tab===name)));for(const id of ['properties','streaming','logiccut'])$(id+'Panel').hidden=id!==name;}
function showRoom(name,persist=true){if(!roomNames.includes(name))return;closePalette();closeContext();state.room=name;document.documentElement.dataset.room=name;arrangeDesk(name);document.querySelectorAll('[data-view]').forEach(el=>el.hidden=el.dataset.view!==name);document.querySelectorAll('[data-room]').forEach(el=>el.setAttribute('aria-current',el.dataset.room===name?'page':'false'));document.querySelectorAll('[data-left]').forEach(el=>el.hidden=!el.dataset.left.split(' ').includes(name));setText('drawerHeading',roomCopy[name][0]);setText('drawerDescription',roomCopy[name][1]);const hosts={inputs:'inputMonitor',edit:'editMonitor',live:'liveMonitor',color:'colorMonitor'};if(hosts[name])$(hosts[name]).append($('stage'));$('stage').hidden=!hosts[name];$(name==='audio'?'audioMixer':name==='live'?'liveMixer':'inputMixer').append($('mixer'));$('cameraPicker').hidden=name!=='inputs';$('microphonePicker').hidden=!['inputs','audio'].includes(name);$('droidcamPicker').hidden=name!=='inputs';showTab(['edit','audio'].includes(name)?'logiccut':name==='deliver'?'streaming':'properties',false);$('beforeLayer').hidden=name!=='color'||!$('beforeImg').src;$('afterLabel').hidden=name!=='color';if(name==='color'){const s=gradeTarget();if(s)selectSource(s);setText('gradeSource',s?s.name+' · source primaries':'Select a connected video source.');}if(!hosts[name]){$('livePreviewImg').removeAttribute('src');$('scenePreviewImg').removeAttribute('src');}if(name==='deliver')refreshDelivery().catch(toast);renderStudio();syncClip();state.settings.appearance.room=name;positionChat();if(persist)saveSettings();requestAnimationFrame(()=>{sources.draw(true);mixer.draw(true);});}
function decorate(el,kind,name,id){el.dataset.ai=name;el.dataset.sugg=kind==='microphone'?'Inspect routing|Suggest a speech chain|Explain these levels':kind==='destination'?'Inspect destination|Check output settings':'Inspect source|Suggest a composition|Explain source settings';el.dataset.contextKind=kind;el.dataset.contextId=id||'';}
function selectContext(kind,name,id,region){state.context={kind,name,id:id||null,...(region?{region}:{})};setText('ctxName',name);$('ctxChip').title=kind+': '+name+ (region?' · selected region':'');$('ctxChip').dataset.kind=kind;
 $('chatContext').hidden=kind==='studio';
 positionChat();setText('chatTarget',region?'Region · '+name:name);
 $('chatTarget').title=$('ctxChip').title;}
function closeContext(){$('contextPop').hidden=true;}
function openContext(el,x,y,region){const kind=el.dataset.contextKind||'monitor';selectContext(kind,el.dataset.ai,el.dataset.contextId,region);setText('popTarget',el.dataset.ai+(region?' · region':''));$('popSugg').replaceChildren(...(el.dataset.sugg||'Inspect selection').split('|').map(text=>button(text,text,()=>{closeContext();toggleAI(true);sendChat(text);})));const pop=$('contextPop');pop.hidden=false;pop.style.left=Math.max(12,Math.min(innerWidth-322,x))+'px';pop.style.top=Math.max(58,Math.min(innerHeight-pop.offsetHeight-12,y))+'px';$('popPrompt').focus();}
document.addEventListener('contextmenu',e=>{const target=e.target.closest('[data-ai]');if(target){e.preventDefault();openContext(target,e.clientX,e.clientY);}});
document.addEventListener('click',e=>{const target=e.target.closest('[data-ai]');if(target&&!e.target.closest('button,input,select,textarea')){if(e.altKey)openContext(target,e.clientX,e.clientY);else if(!target.matches('#videoWell,#previewStage'))selectContext(target.dataset.contextKind||'object',target.dataset.ai,target.dataset.contextId);}});
$('videoWell').onpointerdown=e=>{if(e.button!==0||e.target.closest('button'))return;const well=$('videoWell'),b=well.getBoundingClientRect(),start={x:Math.max(0,Math.min(1,(e.clientX-b.x)/b.width)),y:Math.max(0,Math.min(1,(e.clientY-b.y)/b.height))};well.setPointerCapture(e.pointerId);const box=$('regionBox');let region;well.onpointermove=move=>{const x=Math.max(0,Math.min(1,(move.clientX-b.x)/b.width)),y=Math.max(0,Math.min(1,(move.clientY-b.y)/b.height));region={x:Math.min(start.x,x),y:Math.min(start.y,y),width:Math.abs(x-start.x),height:Math.abs(y-start.y),coordinate_space:'normalized monitor picture'};box.hidden=false;Object.assign(box.style,{left:region.x*100+'%',top:region.y*100+'%',width:region.width*100+'%',height:region.height*100+'%'});};well.onpointerup=up=>{well.onpointermove=null;well.onpointerup=null;if(region?.width>.02&&region?.height>.02)openContext(well,up.clientX,up.clientY,region);else {
 box.hidden=true;
 if(state.clipPath&&!up.altKey&&!$('clipTransport').hidden&&Math.hypot(e.clientX-up.clientX,e.clientY-up.clientY)<6){
  $('stage').focus({preventScroll:true});$('clipPlay').click();
 }
}};};
function subscription(v){state.subscription=v;if(v.connected&&Array.isArray(v.models)){const selected=$('aiModel').value;$('aiModel').replaceChildren(...v.models.map(model=>{const option=node('option','',model);option.value=model;return option;}));if(v.models.includes(selected))$('aiModel').value=selected;}setText('subscriptionStatus',v.connected?'Connected · Ready'+(v.plan?' · '+v.plan:''):v.needs_refresh?'Sign in again · session unavailable':'Signed out · sign in with ChatGPT');$('subscriptionStatus').dataset.status=v.connected?'ready':'signed-out';$('subscriptionStatus').title=v.connected?v.account_label+' · '+v.availability:'Local ChatGPT session is unavailable';$('signOut').hidden=!v.connected;$('signIn').hidden=!!v.connected;}
function renderScenes(){const scenes=state.studio.scenes,key=JSON.stringify([scenes.map(s=>[s.id,s.name]),state.studio.active_scene,state.studio.studio.transitions.preview]);if($('sceneList').dataset.key===key)return;$('sceneList').dataset.key=key;const make=s=>{const b=button(s.name,'Switch to '+s.name,()=>switchScene(s.name));b.title=s.name;b.setAttribute('aria-pressed',String(s.name===state.studio.active_scene));decorate(b,'scene',s.name,s.id);return b;};$('sceneList').replaceChildren(...scenes.map(s=>{const b=make(s);b.className='scene-row';b.setAttribute('role','option');b.setAttribute('aria-selected',String(s.name===state.studio.active_scene));return b;}));$('liveScenes').replaceChildren(...scenes.map(make));$('previewScene').replaceChildren(...scenes.map(s=>{const o=node('option','',s.name);o.value=s.name;return o;}));$('previewScene').value=state.studio.studio.transitions.preview||state.studio.active_scene;}
async function switchScene(name){selectContext('scene',name);if(state.studio.studio.transitions.studio_mode)await tool('obs_set_preview_scene',{name});else await tool('obs_select_scene',{name});renderStudio();}
function renderStudio(){if(!state.studio)return;renderScenes();setText('activeSceneName',state.clipPath?baseName(state.clipPath):state.studio.active_scene);setText('inputTitle',state.studio.active_scene||'Inputs');$('inputTitle').title=state.studio.active_scene||'Inputs';setText('sourceCount',state.scale?'240':liveSources().length);setText('micCount',state.scale?'120 test microphones':liveMics().length?liveMics().length+' inputs · 6 tracks':'No inputs');sources.draw();mixer.draw();const dual=state.room==='live'&&state.studio.studio.transitions.studio_mode===true;$('studioMode').setAttribute('aria-pressed',String(state.studio.studio.transitions.studio_mode===true));$('previewStage').hidden=!dual;$('programStageLabel').hidden=!dual;setText('monitorKind',state.clipPath?'CLIP':state.room==='color'?'COMPARE':state.room==='live'?'STUDIO':'MONITOR');setText('previewSceneInfo',(state.studio.studio.transitions.preview||'Select next scene')+' · awaiting picture');}
function updateMeters(levels){const readings=new Map(levels.map(s=>[s.id,s])),measured=new Map(levels.filter(s=>s.available).map(s=>[s.id,s.db]));const muted=new Set(liveMics().filter(m=>m.muted).map(m=>m.id));for(const meter of $('mixerList').querySelectorAll('[data-meter]')){const id=meter.dataset.meter,value=muted.has(id)?-96:measured.get(id);const reading=readings.get(id),smooth=muted.has(id)?-96:reading?.smooth_db??value;meter.style.width=smooth===undefined?'0%':Math.max(0,Math.min(100,(smooth+60)/60*100))+'%';const well=meter.parentElement;well.classList.toggle('clipping',reading?.clipping===true&&!muted.has(id));well.title=(reading?.device_state||'Unavailable')+' · A/V compensation '+(reading?.av_sync_offset_ms??0)+' ms';const hold=well.querySelector('[data-hold]');if(hold)hold.style.left=Math.max(0,Math.min(99,((muted.has(id)?-96:reading?.peak_hold_db??-96)+60)/60*100))+'%';const peak=meter.closest('.mixer-row').querySelector('[data-peak]');const text=value===undefined?'— dBFS':value.toFixed(1)+' dBFS';if(peak.textContent!==text)peak.textContent=text;}if(state.room==='audio'){const mic=audioTarget(),value=mic?measured.get(mic.id):undefined;
 if(state.historyTarget!==mic?.id){state.history=[];state.historyTarget=mic?.id;setHistoryPaused(false);}
 $('historyControls').hidden=!mic;
 setText('audioPeak',value===undefined?'—':value.toFixed(1));setText('audioSource',mic?.name||'Select a microphone');if(!state.historyPaused){state.history.push(value??null);if(state.history.length>180)state.history.shift();}drawHistory();}}
function setHistoryPaused(paused){
 state.historyPaused=paused;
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
function gradeTarget(){return state.selected&&sourceType(state.selected)!=='audio'&&state.selected.settings?state.selected:liveSources().find(s=>sourceType(s)==='camera')||liveSources().find(s=>sourceType(s)!=='audio');}
async function captureBefore(){if(!state.preview?.has_non_black_frame)throw Error('A live picture is required');const image=$('beforeImg');image.src=state.preview.preview_url.replace('preview.mjpg','frame.jpg')+'&before='+Date.now();await image.decode();$('beforeLayer').hidden=false;setText('gradeStatus','Before frame captured · After remains live');}
function gradeArgs(){const source=gradeTarget();if(!source||state.scale)throw Error('Select a real video source');const args={scene:current().name,source:source.name,look:$('gradeLook').value};document.querySelectorAll('[data-grade]').forEach(input=>args[input.dataset.grade]=Number(input.value));return args;}
async function applyGrade(){if(!$('beforeImg').getAttribute('src')&&state.preview?.has_non_black_frame)await captureBefore();await api('grade',gradeArgs());await fullRefresh();setText('gradeStatus','Applied to '+gradeTarget().name);}
function audioTarget(){return liveMics().find(m=>m.id===state.selected?.id)||liveMics()[0];}
async function compareAudio(enabled){const mic=audioTarget();if(!mic||state.scale)throw Error('Connect and select a real microphone');const boot=await api('bootstrap'),source=boot.studio.studio.audio_sources.find(s=>s.id===mic.id),name='Studio speech repair',exists=source?.filters?.some(f=>f.name===name);if(enabled||exists)await tool('obs_manage_filter',{scene:current().name,source:mic.name,action:exists?'update':'add',name,kind:'noise_suppress_filter_v2',enabled,settings:{method:'rnnoise'}});$('abOriginal').setAttribute('aria-pressed',String(!enabled));$('abEnhanced').setAttribute('aria-pressed',String(enabled));selectContext('microphone',mic.name,mic.id);toast(enabled?'Speech repair enabled on '+mic.name:'Original audio on '+mic.name);}
function jobConfig(){return {file:$('logiccutFile').value,mapping:JSON.parse($('ingestMapping').value),target_lufs:Number($('targetLufs').value)};}
function renderProposal(p){
 state.proposal=p;
 const active=p&&['proposed','reviewed'].includes(p.status);
 if(active){
  const name=baseName(p.config?.file);
  setText('propText',[name,p.preset,p.status==='proposed'?'Review before applying':'Reviewed'].filter(Boolean).join(' · '));
  $('propText').title=p.config?.file||'';
 }else syncMediaField($('logiccutFile'));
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
  const path=await native('studio_choose_media',{videoOnly:deliver,imageOnly:false});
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
  if($('queueFile')){
   setText('queueFile',path?baseName(path):'No renders queued');
   setText('queueHint',path?'Choose a preset below to export.':'Use a local video or a studio recording.');
   setText('queueChoose',path?(native?'Change video':'Change path'):(native?'Choose video':'Enter a path'));
  }
 }else if(!['proposed','reviewed'].includes(state.proposal?.status)){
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
   else if(field==='logiccutFile'){state.clipDisabled=false;syncClip();}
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
async function syncClip(force=false){
 const player=$('clipPlayer'),stage=$('stage'),well=$('videoWell');
 const value=$('logiccutFile').value.trim();
 const path=native&&state.room==='edit'&&!state.clipDisabled?value:'';
 $('editMediaToggle').hidden=!native;
 setText('editMediaToggle',value?(path?'Show studio':'Show file'):'Open media');
 if(path===(state.clipPath||'')&&(!force||!path))return;
 const request=++clipRequest;
 player.pause();player.muted=true;player.removeAttribute('src');player.load();
 state.clipPath=path;stage.classList.toggle('file-preview',!!path);
 $('clipTransport').hidden=true;player.hidden=true;$('regionBox').hidden=true;
 well.dataset.ai=path?baseName(path):'Program picture';
 if(path)well.dataset.contextKind='clip';else delete well.dataset.contextKind;
 well.dataset.sugg=path?'Describe this shot|Suggest a composition|Plan an edit':'Describe this shot|Suggest a composition|Inspect current scene';
 setText('monitorKind',path?'CLIP':state.room==='color'?'COMPARE':state.room==='live'?'STUDIO':'MONITOR');
 setText('activeSceneName',path?baseName(path):state.studio?.active_scene||'No scene');
 clipMessage(path?'Opening preview…':'');updateGuides();positionChat();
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
  clipMessage('');clipState();clipPosition();updateGuides();positionChat();
 };
 player.onerror=()=>{
  if(!state.clipPath||!player.hasAttribute('src'))return;
  player.hidden=true;$('clipTransport').hidden=true;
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
 bind('editMediaToggle',()=>{
  if(!$('logiccutFile').value.trim())return chooseMedia('logiccutFile');
  state.clipDisabled=!!state.clipPath;syncClip();stage.focus({preventScroll:true});
 });
 document.addEventListener('keydown',e=>{
  if(!state.clipPath||$('clipTransport').hidden||e.defaultPrevented||e.altKey||e.ctrlKey||e.metaKey||e.shiftKey||
   !$('modalBackdrop').hidden||!$('askMenu').hidden||!$('contextPop').hidden||
   e.target.closest('input,select,textarea,button,[contenteditable=true],#aiPanel'))return;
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
 const title=node('h3','',queue?'No renders queued':'No recordings yet');
 const text=node('p','muted',queue?'Use a local video or a studio recording.':'Record a take in Live to see it here.');
 const action=queue?button(native?'Choose video':'Enter a path','Select media for export',()=>chooseMedia('exportFile')):
  button('Open Live','Open the Live room',()=>showRoom('live'));
 if(queue){title.id='queueFile';text.id='queueHint';action.id='queueChoose';}
 wrap.append(deskGlyph(queue?'M5 3h14v8h-2V5H7v6H5zM12 9v11m-4-4 4 4 4-4':videoIcon),title,text,action);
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
   showRoom('deliver');
   const target=[...$('renderQueue').children].find(r=>r.dataset.job===job.id);
   if(target){target.tabIndex=-1;target.focus();target.scrollIntoView({block:'nearest'});}
  }));
 }else{
  if(output){
   const file=node('p','job-file',baseName(output));file.title=output;row.append(file);
   const controls=node('div','job-actions');
   const copy=button('Copy path','Copy output path',async()=>{
    await navigator.clipboard.writeText(output);copy.textContent='Copied';
    setTimeout(()=>copy.textContent='Copy path',1600);
   });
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
 if(!rows.length){$('renderQueue').replaceChildren(emptyDelivery(true));syncMediaField($('exportFile'));}
 const completed=rows.find(j=>j.status==='done'&&j.result?.segments);if(completed){const segments=completed.result.segments;setText('timelineMeta',segments.length+' retained segments · original preserved');const lane=node('div','timeline-lane');lane.append(...segments.slice(0,300).map((s,i)=>{const b=button((s.start).toFixed(1)+'–'+s.end.toFixed(1),`Select segment ${i+1}`,()=>selectContext('clip',`Segment ${i+1}`,String(i)));b.className='timeline-segment';b.style.width=Math.max(80,(s.end-s.start)*22)+'px';decorate(b,'clip',`Segment ${i+1}`,String(i));return b;}));$('timelineTracks').replaceChildren(lane);}}

async function refreshDelivery(){
 await refreshJobs();
 const rows=await api('recordings');
 setText('recordingsCount',rows.length+(rows.length===1?' file':' files'));
 $('recordingsList').replaceChildren(...(rows.length?rows.map(r=>{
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
 }):[emptyDelivery(false)]));
 renderDestinations(await api('destinations'));
}
const shortcutLabels={cinema:'Cinema mode',palette:'Ask or command',ai:'Ask LogicCut',ai_alt:'Ask LogicCut alternate',record:'Start / stop recording',stream:'Start / stop streams',mute:'Mute primary microphone',studio:'Toggle Studio mode',transition:'Take Preview to Program',help:'Keyboard shortcuts',left_drawer:'Room panel',right_drawer:'Toggle assistant',theme:'Light / dark theme',...Object.fromEntries(roomNames.map(r=>['room_'+r,r[0].toUpperCase()+r.slice(1)+' room']))};
function shortcutSettings(edit=false){const wrap=node('div');for(const [id,label] of Object.entries(shortcutLabels)){const row=node('div','shortcut-row');row.append(node('span','',label));if(edit){const input=node('input');input.value=state.settings.shortcuts[id]||'';input.readOnly=true;input.setAttribute('aria-label',label+' shortcut');input.onkeydown=e=>{e.stopPropagation();if(['Control','Shift','Alt','Meta','Tab'].includes(e.key))return;e.preventDefault();input.value=shortcutText(e);};input.dataset.shortcut=id;row.append(input);}else row.append(node('kbd','',state.settings.shortcuts[id]||'Unassigned'));wrap.append(row);}wrap.append(node('p','muted','Right-click an object for contextual AI. Drag across the monitor to select a picture region.'));if(edit)wrap.append(button('Save shortcuts','Save shortcuts',async()=>{const next=structuredClone(state.settings);wrap.querySelectorAll('[data-shortcut]').forEach(i=>{if(i.value)next.shortcuts[i.dataset.shortcut]=i.value;else delete next.shortcuts[i.dataset.shortcut];});await api('settings',next);state.settings=next;closeModal();toast('Shortcuts saved');}));modal(edit?'Customize shortcuts':'Keyboard shortcuts',wrap);}
const actions={cinema:()=>toggleCinema(),ai:()=>toggleAI(),ai_alt:()=>toggleAI(),palette:()=>openPalette(),help:()=>shortcutSettings(),record:()=>toggleRecord(),stream:()=>toggleStream(),studio:()=>toggleStudio(),mute:async()=>{const s=audioTarget();if(s)await patchMic(s,{muted:!s.muted});},transition:()=>tool('obs_transition_to_program'),left_drawer:()=>toggleDock('left'),right_drawer:()=>toggleAI(),theme:toggleTheme,...Object.fromEntries(roomNames.map(room=>['room_'+room,()=>showRoom(room)]))};
function catalogCommands(){const quick=[...roomNames.map(room=>[room[0].toUpperCase()+room.slice(1)+' room','Room',()=>showRoom(room)]),['Ask LogicCut','Studio',actions.ai],['Toggle Studio mode','Studio',actions.studio],['Record / stop recording','Outputs',actions.record],['Start / stop streams','Outputs',actions.stream],['Streaming destinations','Outputs',()=>{showRoom('live');showTab('streaming');}],['LogicCut processing','Edit',()=>{showRoom('edit');showTab('logiccut');}],['Camera picker','Inputs',cameraPicker],['Light / dark theme','Settings',toggleTheme],['Customize shortcuts','Settings',()=>shortcutSettings(true)],['Cinema mode','Workspace',()=>toggleCinema()],['Appearance & workspace','Settings',appearanceSettings],['Keyboard shortcuts','Settings',actions.help]];for(const key of ['A','B','C']){
 const slot=state.settings.workspaceSlots?.[key];
 if(slot)quick.push(['Recall workspace '+key+' · '+slot.appearance.room,'Workspace',()=>recallSlot(key)]);
}
quick.push(['Add source','Inputs',()=>{showRoom('inputs');sourcePicker();}],['Cycle composition guides','Monitor',()=>$('guides').click()],
 ['New chat','Assistant',()=>{toggleAI(true);newConversation();}],
 ['Session conversations','Assistant',()=>{toggleAI(true);showChatList(true);}]);
if(native)quick.push(['Choose media for editing','Edit',()=>chooseMedia('logiccutFile','edit')],['Choose video for export','Deliver',()=>chooseMedia('exportFile','deliver')]);
for(const name of Object.keys(presets))quick.push([name+' layout','Workspace',()=>applyPreset(name)]);
const scenes=state.studio.scenes.map(s=>[s.name,'Scene',()=>switchScene(s.name)]);const tools=(state.boot.catalog||[]).map(t=>[toolLabel(t.name),'Studio tool',()=>{showTab('properties');const d=$('toolSelect').closest('details');if(d)d.open=true;$('toolSelect').value=t.name;setToolTemplate();$('toolArgs').focus();}]);return[...quick,...scenes,...tools].map(([label,group,run])=>({label,group,run}));}
function filterCommands(){const q=$('commandSearch').value.toLowerCase().replaceAll(' ','');state.filtered=state.commands.filter(c=>fuzzy(q,c.label)).slice(0,30);state.paletteIndex=Math.min(state.paletteIndex,Math.max(0,state.filtered.length-1));$('commandList').replaceChildren(...state.filtered.map((c,i)=>{const b=button('','Run '+c.label,()=>runCommand(i));b.className='command-row';b.setAttribute('role','option');b.id='command-option-'+i;b.setAttribute('aria-selected',String(i===state.paletteIndex));b.append(node('span','',c.label),node('small','',c.group));return b;}));
 const field=$('commandSearch'),current=$('command-option-'+state.paletteIndex);
 field.setAttribute('aria-expanded','true');
 if(current)field.setAttribute('aria-activedescendant',current.id);
 else field.removeAttribute('aria-activedescendant');
}
function openPalette(){if(!state.studio)return;state.commands=catalogCommands();state.paletteIndex=0;$('askMenu').hidden=false;filterCommands();$('commandSearch').focus();}
function closePalette(){
 $('askMenu').hidden=true;
 $('commandSearch').setAttribute('aria-expanded','false');
 $('commandSearch').removeAttribute('aria-activedescendant');
}
async function runCommand(i){const c=state.filtered[i];if(!c)return;closePalette();$('commandSearch').value='';await c.run();}
async function ask(){const prompt=$('commandSearch').value;closePalette();toggleAI(true);await sendChat(prompt);$('commandSearch').value='';}
function trapFocus(e){if(e.key!=='Tab'||$('modalBackdrop').hidden)return;const nodes=[...$('modalBackdrop').querySelectorAll('button,input,select,textarea,[tabindex="0"]')].filter(n=>n.getClientRects().length&&!n.disabled);const first=nodes[0],last=nodes.at(-1);if(e.shiftKey&&document.activeElement===first){e.preventDefault();last.focus();}else if(!e.shiftKey&&document.activeElement===last){e.preventDefault();first.focus();}}
$('commandSearch').onfocus=openPalette;$('commandSearch').oninput=()=>{state.paletteIndex=0;openPalette();};$('commandSearch').onkeydown=guarded(async e=>{if(e.key==='ArrowDown'||e.key==='ArrowUp'){e.preventDefault();state.paletteIndex=(state.paletteIndex+(e.key==='ArrowDown'?1:-1)+state.filtered.length)%Math.max(1,state.filtered.length);filterCommands();$('commandList').children[state.paletteIndex]?.scrollIntoView({block:'nearest'});}else if(e.key==='Enter'){e.preventDefault();if(e.shiftKey||!state.filtered.length)await ask();else await runCommand(state.paletteIndex);}});
document.addEventListener('pointerdown',e=>{if(!e.target.closest('#ask'))closePalette();if(!e.target.closest('#contextPop,[data-ai]'))closeContext();});
document.addEventListener('keydown',guarded(async e=>{if(e.defaultPrevented)return;trapFocus(e);if(e.key==='Escape'&&!$('chatSearchRow').hidden&&$('aiPanel').contains(e.target)){
 setChatSearch(false);$('chatPrompt').focus();return;
 }
 if(e.key==='Escape'){if(state.settings?.appearance?.cinema){toggleCinema(false);e.preventDefault();return;}if(!$('modalBackdrop').hidden)closeModal();else if(!$('contextPop').hidden)closeContext();else if(!$('askMenu').hidden)closePalette();else if(!$('aiPanel').hidden)toggleAI(false);else return;e.preventDefault();return;}if(!state.settings||e.repeat)return;const text=shortcutText(e),editing=e.target.closest('input,textarea,select,[contenteditable=true]');const entry=Object.entries(state.settings.shortcuts).find(([,binding])=>binding.toLowerCase()===text.toLowerCase());if(entry&&(!editing||e.ctrlKey||e.altKey||e.metaKey)){if(entry[0]==='transition'&&state.room!=='live')return;e.preventDefault();await actions[entry[0]]?.();return;}if((e.ctrlKey||e.metaKey)&&e.key.toLowerCase()==='k'){e.preventDefault();openPalette();}}));
async function microphones(){const inventory=await api('microphones'),wrap=node('div');for(const mic of inventory.microphones||[])wrap.append(button(mic.name,'Connect '+mic.name,async()=>{await api('connect_microphone',mic);await fullRefresh();closeModal();}));if(!wrap.children.length)wrap.append(node('p','muted','No Windows recording devices are available.'));modal('Connect microphone',wrap);}
function droidcam(){const f=node('div'),ip=node('input'),port=node('input'),mode=node('select');ip.value=state.preview?.camera_defaults?.droidcam?.wifi_ip||'';ip.placeholder='192.168.1.20';port.value='4747';port.type='number';for(const value of ['wifi','usb']){const o=node('option','',value.toUpperCase());o.value=value;mode.append(o);}for(const [label,input] of [['Phone address',ip],['Port',port],['Connection',mode]]){const l=node('label','',label);l.append(input);f.append(l);}f.append(node('p','muted','The DroidCam app on your phone shows its address. Keep the app open while you connect.'),button('Connect DroidCam','Connect DroidCam',async()=>{await tool('obs_connect_droidcam',{wifi_ip:ip.value,wifi_port:Number(port.value),mode:mode.value,activate:true});await fullRefresh();closeModal();}));modal('DroidCam connection',f);}
bind('deckToggle',()=>toggleDock('left'));bind('drawerOpen',()=>toggleDock('left'));bind('aiToggle',()=>toggleAI());bind('aiClose',()=>toggleAI(false));bind('themeToggle',toggleTheme);bind('askSend',ask);bind('popClose',closeContext);bind('closeModal',closeModal);bind('helpButton',actions.help);bind('shortcutsSettings',()=>shortcutSettings(true));bind('cameraPicker',cameraPicker);bind('addInputMain',sourcePicker);bind('microphonePicker',microphones);bind('droidcamPicker',droidcam);bind('monitorAsk',()=>openContext($('videoWell'),innerWidth/2,130));
document.querySelectorAll('[data-room]').forEach(b=>b.onclick=()=>showRoom(b.dataset.room));document.querySelectorAll('[data-tab]').forEach(b=>b.onclick=()=>showTab(b.dataset.tab));
bind('studioMode',toggleStudio);bind('recordButton',toggleRecord);bind('streamButton',toggleStream);bind('cutButton',async()=>{await tool('obs_set_transition',{kind:'cut_transition',duration_ms:0,settings:{}});await tool('obs_transition_to_program');});bind('fadeButton',async()=>{await tool('obs_set_transition',{kind:'fade_transition',duration_ms:Number($('transitionDuration').value),settings:{}});await tool('obs_transition_to_program');});$('previewScene').onchange=guarded(()=>tool('obs_set_preview_scene',{name:$('previewScene').value}));bind('liveDestinations',()=>showTab('streaming'));bind('deliverDestinations',()=>showTab('streaming'));bind('publishNow',toggleStream);
bind('muteAll',()=>bulkMic({muted:true}));bind('soloAll',()=>bulkMic({solo:true}));$('bulkTrack').onchange=guarded(async()=>{if($('bulkTrack').value)await bulkMic({tracks:[Number($('bulkTrack').value)]});$('bulkTrack').value='';});$('sourceSearch').oninput=()=>sources.reset();$('mixerSearch').oninput=()=>mixer.reset();document.querySelectorAll('[data-kind]').forEach(b=>b.onclick=()=>{state.kind=b.dataset.kind;document.querySelectorAll('[data-kind]').forEach(n=>n.setAttribute('aria-pressed',String(n===b)));sources.reset();});
bind('chooseCapture',cameraPicker);bind('displayQuick',async()=>{await tool('obs_select_camera',{device_id:'monitor_capture',name:'Display Capture'});await fullRefresh();});
bind('addScene',()=>{const f=node('form'),i=node('input');i.placeholder='Scene name';i.required=true;i.setAttribute('aria-label','New scene name');f.append(i,button('Create scene','Create scene',async()=>{await tool('obs_create_scene',{name:i.value});closeModal();}));modal('Create scene',f);i.focus();});bind('addSource',sourcePicker);bind('runTool',async()=>{$('toolResult').textContent=JSON.stringify(await tool($('toolSelect').value,JSON.parse($('toolArgs').value)),null,2);await fullRefresh();});$('toolSelect').onchange=setToolTemplate;
bind('showStreamKey',()=>{const show=$('streamKey').type==='password';$('streamKey').type=show?'text':'password';setText('showStreamKey',show?'Hide':'Show');$('showStreamKey').setAttribute('aria-pressed',String(show));});$('destinationForm').onsubmit=guarded(async e=>{e.preventDefault();renderDestinations(await api('destination_save',{id:$('destinationId').value,name:$('destinationName').value,server_url:$('destinationUrl').value,stream_key:$('streamKey').value,enabled:true}));$('destinationForm').reset();$('streamKey').type='password';setText('showStreamKey','Show');});bind('testStream',async()=>{setText('streamTestResult','Testing endpoint reachability…');const result=await api('destination_test');setText('streamTestResult',result.length?result.map(r=>r.reachable?'Endpoint reachable (TCP only)':'Endpoint unavailable').join(' · '):'Add a destination first.');});bind('applyEncoder',()=>tool('obs_configure_encoder',{config:{encoder_id:$('encoder').value,rate_control:'CBR',bitrate_kbps:Number($('bitrate').value),keyframe_seconds:Number($('keyframeSeconds').value),cqp:20,preset:$('encoderPreset').value,container:'mkv',auto_remux:false}}));$('encoder').onchange=()=>{$('encoderPreset').value=$('encoder').value==='obs_x264'?'veryfast':$('encoder').value==='jim_nvenc'?'p5':'quality';};
bind('refreshLogiccut',async()=>logiccutHealth(await api('logiccut_inspect')));bind('saveMapping',async()=>{await api('logiccut_mapping',{mapping:JSON.parse($('ingestMapping').value)});toast('Ingest mapping saved');});bind('runLogiccut',async()=>{await api('logiccut_run',{preset:$('logiccutPreset').value,config:jobConfig()});toast('Processing queued');await refreshJobs();});bind('editSetup',()=>showTab('logiccut'));bind('proposeEdit',async()=>renderProposal(await api('proposal',{preset:$('logiccutPreset').value,config:jobConfig()})));bind('propReview',reviewProposal);bind('propDismiss',async()=>renderProposal(await api('proposal_dismiss',{id:state.proposal.id})));bind('propApply',async()=>{renderProposal(await api('proposal_apply',{id:state.proposal.id}));await refreshJobs();});
bind('captureBefore',captureBefore);bind('applyGrade',applyGrade);bind('resetGrade',async()=>{document.querySelectorAll('[data-grade]').forEach(i=>{i.value=0;setText(i.id+'Value','0.00');});$('gradeLook').value='neutral';await applyGrade();});document.querySelectorAll('[data-grade]').forEach(i=>i.oninput=()=>setText(i.id+'Value',Number(i.value).toFixed(2)));$('wipeSlider').oninput=()=>{$('beforeLayer').style.clipPath=`inset(0 ${100-Number($('wipeSlider').value)}% 0 0)`;};bind('abOriginal',()=>compareAudio(false));bind('abEnhanced',()=>compareAudio(true));bind('audioMaster',async()=>{await api('logiccut_run',{preset:'crispvoice',config:jobConfig()});toast('CrispVoice and loudness master queued');});bind('refreshDelivery',refreshDelivery);bind('queueExport',async()=>{
 const path=$('exportFile').value.trim();
 if(!path){await chooseMedia('exportFile');return;}
 if(!isVideo(path)){$('exportFile').focus();toast('Choose a video file for export.');return;}
 await api('export',{file:path,preset:$('exportPreset').value,seconds:30});
 await refreshJobs();toast('Export queued');
});
bind('refreshSubscription',async()=>subscription(await api('subscription_probe')));bind('signIn',async()=>{const result=await api('auth',{action:'login'});toast(result.status);});bind('signOut',async()=>subscription(await api('auth',{action:'logout'})));$('chatForm').onsubmit=e=>{e.preventDefault();sendChat($('chatPrompt').value);};$('chatPrompt').onkeydown=e=>{if(e.key==='Enter'&&!e.shiftKey&&!e.isComposing){e.preventDefault();if(!$('sendChat').disabled)sendChat($('chatPrompt').value);}};bind('chatExample',()=>sendChat('list scenes'));$('popForm').onsubmit=guarded(async e=>{e.preventDefault();const text=$('popPrompt').value;$('popPrompt').value='';closeContext();toggleAI(true);await sendChat(text);});
bind('replayButton',async()=>{if(!state.replay){await tool('obs_configure_replay_buffer',{max_seconds:20,max_mb:128});await tool('obs_start_replay_buffer');}else await tool('obs_stop_replay_buffer');});bind('saveReplay',()=>tool('obs_save_replay',{}));
for(const action of ['minimize','toggle_maximize','close'])bind({minimize:'windowMinimize',toggle_maximize:'windowMaximize',close:'windowClose'}[action],async()=>{if(action==='close')await closeStudio();else if(native)await native('studio_window_'+action);});$('titlebar').onpointerdown=e=>{if(native&&e.button===0&&!e.target.closest('button,input,select,#ask'))native('studio_window_start_dragging').catch(toast);};$('titlebar').ondblclick=e=>{if(native&&!e.target.closest('button,input,select,#ask'))native('studio_window_toggle_maximize').catch(toast);};$('modalBackdrop').onclick=e=>{if(e.target===$('modalBackdrop'))closeModal();};
window.addEventListener('resize',()=>{closeContext();applyLayout();});document.addEventListener('visibilitychange',()=>{if(document.hidden){$('livePreviewImg').removeAttribute('src');$('scenePreviewImg').removeAttribute('src');}else refreshStudio().catch(toast);});window.addEventListener('pagehide',()=>{state.closed=true;$('livePreviewImg').removeAttribute('src');$('scenePreviewImg').removeAttribute('src');sources.destroy();mixer.destroy();});
let pollCount=0;async function poll(){if(state.closed)return;try{if(!document.hidden&&state.studio){await refreshStudio();renderStudio();if($('sendChat').disabled)renderCards(await api('ai_events'));if(++pollCount%4===0){const stats=await api('tool',{tool:'obs_get_stats',arguments:{}});setText('telemetry',`FPS ${Number(stats.active_fps||stats.fps||0).toFixed(1)} · P99 ${Number(state.preview?.frame_time_p99_ms||0).toFixed(1)} ms · CPU ${Number(stats.cpu_percent||0).toFixed(1)}% · memory ${Number(stats.memory_mb||0).toFixed(0)} MB`);const outputs=Object.entries(stats.outputs||{});setText('streamTelemetry',outputs.length?outputs.map(([id,v])=>`${id} · ${v.active?'active':'connecting'} · ${Number(v.bitrate_kbps||0).toFixed(0)} kbps · dropped ${v.dropped_frames??'—'} · ${v.reconnecting?'reconnecting':v.backpressure?'backpressure':v.active?'healthy':'idle'}`).join('\n'):'No active outputs');await refreshJobs();if(pollCount%40===0)subscription(await api('subscription'));}}}catch(e){toast(e.message||e);}finally{if(!state.closed)setTimeout(poll,['inputs','live','audio'].includes(state.room)?250:500);}}
const presets={
 'Minimal Canvas':{left:240,right:300,mixer:140,left_open:false,right_open:false,bottom_open:false},
 'Director':{left:250,right:320,mixer:180,left_open:true,right_open:false,bottom_open:true},
 'Live Switcher':{left:230,right:300,mixer:140,left_open:true,right_open:false,bottom_open:true},
 'Audio & Color':{left:250,right:320,mixer:240,left_open:true,right_open:false,bottom_open:true},
 'AI-First':{left:230,right:360,mixer:140,left_open:false,right_open:true,bottom_open:false}
};
function toggleCinema(force){const a=state.settings.appearance;if(!['inputs','edit','live','color'].includes(state.room)&&force!==false)showRoom('inputs');a.cinema=force??!a.cinema;applyLayout();saveSettings();}
function applyPreset(name){state.settings.layout={...presets[name]};state.settings.appearance.preset=name;state.settings.appearance.cinema=false;if(name==='Live Switcher')showRoom('live');else if(name==='Audio & Color')showRoom('color');applyLayout();saveSettings();}
function appearanceSettings(){
 const wrap=node('div','preferences');const intro=node('div','preferences-brand');const logo=node('img');logo.src='logo-mark.svg';logo.alt='';intro.append(logo,node('div','', 'LogicCut Studio'));
 const swatches=node('div','swatches');
 for(const [key,title] of [['amber','Amber'],['cobalt','Cobalt'],['emerald','Emerald'],['steel','Steel']]){
  const choice=button('',title+' accent',()=>{
   const select=$('preference-accent');select.value=key;select.dispatchEvent(new Event('change'));
  });
  choice.dataset.swatch=key;choice.title=title;choice.setAttribute('aria-pressed',String(key===(state.settings.appearance.accent||'amber')));swatches.append(choice);
 }
 intro.append(swatches);wrap.append(intro);
 const a=state.settings.appearance;
 for(const [key,label,values,current] of [
  ['preset','Workspace',Object.keys(presets).map(v=>[v,v]),a.preset||'Director'],
  ['theme','Theme',[['dark','Dark'],['obsidian','Pure Obsidian'],['light','Light']],a.theme||'dark'],
  ['accent','Accent',[['amber','Signal Amber'],['cobalt','Cobalt'],['emerald','Emerald'],['steel','Monochrome Steel']],a.accent||'amber'],
  ['rail','Room position',[['left','Left sidebar'],['top','Top bar']],a.rail||'left'],
  ['chatMode','Placement',[['float','Floating'],['dock','Dock right']],a.chatMode||'float'],
  ['chatAnchor','Chat position',[['auto','Automatic'],['center','Bottom center'],['left','Bottom left'],['right','Bottom right'],['top','Top right']],a.chatAnchor||'auto'],
  ['chatText','Message size',[['compact','Compact'],['regular','Regular'],['large','Large']],a.chatText||'regular'],
  ['chatTools','Tool details',[['compact','Compact'],['open','Expanded']],a.chatTools||'compact'],
  ['chatSurface','Chat finish',[['glass','Frosted'],['solid','Solid']],a.chatSurface||'glass'],
  ['chatSize','Chat size',[['small','Small'],['medium','Medium'],['large','Large']],a.chatSize||'medium'],
  ['mixerStyle','Mixer height',[['auto','Adaptive'],['full','Full height'],['fold','Collapsed']],a.mixerStyle||'auto'],
  ['sourceStyle','Source rows',[['detail','With type'],['simple','Names only']],a.sourceStyle||'detail'],
  ['navigation','Room navigation',[['full','Icons and labels'],['labels','Labels only'],['icons','Icons only']],a.navigation||'full'],
  ['scenery','Idle monitor',[['dusk','Dusk'],['night','Moonlight'],['black','Black']],a.scenery||'dusk'],
  ['chrome','Monitor controls',[['auto','On hover or focus'],['fixed','Always visible']],a.chrome||'auto'],
  ['guides','Composition guides',[['off','Off'],['thirds','Rule of thirds'],['safe','Safe areas'],['both','Both']],a.guides||'off'],
  ['density','Density',[['compact','Compact'],['comfortable','Comfortable'],['spacious','Spacious']],a.density||'comfortable']
 ]){const row=node('label','preference-row',label),select=node('select');select.id='preference-'+key;select.setAttribute('aria-label',label);for(const [value,text] of values){const o=node('option','',text);o.value=value;select.append(o);}if(key==='preset'&&current==='Custom'){const custom=node('option','','Custom');custom.value='Custom';custom.disabled=true;select.append(custom);}select.value=current;select.onchange=()=>{if(key==='preset'){applyPreset(select.value);wrap.querySelectorAll('[data-panel]').forEach(i=>i.checked=state.settings.layout[i.dataset.panel]!==false);}else{a[key]=select.value;
 if(key==='chatAnchor'){delete a.chatX;delete a.chatY;}
 if(key==='chatSize'){delete a.chatWidth;delete a.chatHeight;}
 if(key==='mixerStyle')$('mixer').classList.remove('folded');
 applyLayout();saveSettings();}};row.append(select);wrap.append(row);}
 for(const [key,label] of [['left_open','Show library'],['right_open','Show assistant'],['bottom_open','Show mixer']]){const row=node('label','preference-row',label),input=node('input');input.type='checkbox';input.dataset.panel=key;input.checked=state.settings.layout[key]!==false;input.onchange=()=>{state.settings.layout[key]=input.checked;a.preset='Custom';syncPreset(wrap);applyLayout();saveSettings();};row.append(input);wrap.append(row);}
 installLooks(wrap);
 groupPreferences(wrap);
 modal('Appearance & workspace',wrap);
}
function installResizers(){
 state.resizers={};
 for(const side of ['left','right']){const handle=node('div','pane-resizer '+side);handle.role='separator';handle.tabIndex=0;handle.setAttribute('aria-label','Resize '+side+' panel');handle.setAttribute('aria-orientation','vertical');$('workspace').append(handle);state.resizers[side]=handle;
 const set=value=>{state.settings.layout[side]=Math.max(side==='left'?220:260,Math.min(side==='left'?360:420,value));applyLayout();};
 handle.onkeydown=e=>{if(['ArrowLeft','ArrowRight'].includes(e.key)){e.preventDefault();set((state.settings.layout[side]||300)+(e.key==='ArrowRight'?10:-10)*(side==='right'?-1:1));saveSettings();}};
 handle.onpointerdown=e=>{if(e.button!==0)return;e.preventDefault();handle.setPointerCapture(e.pointerId);const x=e.clientX,start=state.settings.layout[side]||300;handle.classList.add('dragging');handle.onpointermove=event=>set(start+(event.clientX-x)*(side==='right'?-1:1));handle.onpointerup=handle.onpointercancel=()=>{handle.onpointermove=null;handle.classList.remove('dragging');saveSettings();};};}
 const handle=node('div','mixer-resizer');handle.role='separator';handle.tabIndex=0;handle.setAttribute('aria-label','Resize audio mixer');handle.setAttribute('aria-orientation','horizontal');$('mixer').prepend(handle);state.resizers.mixer=handle;
 handle.onkeydown=e=>{if(['ArrowUp','ArrowDown'].includes(e.key)){e.preventDefault();state.settings.layout.mixer=Math.max(120,Math.min(innerHeight*.32,(state.settings.layout.mixer||180)+(e.key==='ArrowUp'?10:-10)));applyLayout();saveSettings();}};
 handle.onpointerdown=e=>{if(e.button!==0)return;e.preventDefault();handle.setPointerCapture(e.pointerId);const y=e.clientY,start=state.settings.layout.mixer||180;handle.onpointermove=event=>{state.settings.layout.mixer=Math.max(120,Math.min(innerHeight*.32,start+y-event.clientY));applyLayout();};handle.onpointerup=handle.onpointercancel=()=>{handle.onpointermove=null;saveSettings();};};
}
bind('appearanceSettings',appearanceSettings);bind('cinemaToggle',()=>toggleCinema());bind('cinemaExit',()=>toggleCinema(false));bind('cinemaCommand',()=>{toggleCinema(false);openPalette();});bind('cinemaAI',()=>{toggleCinema(false);toggleAI(true);});
async function init(){state.boot=await api('bootstrap');state.studio=state.boot.studio;state.settings=state.boot.settings;state.settings.appearance||={theme:'dark',room:'inputs'};document.documentElement.dataset.theme=state.settings.appearance.theme;installResizers();applyLayout();subscription(state.boot.subscription);logiccutHealth(state.boot.logiccut);renderDestinations(state.boot.destinations);$('toolSelect').replaceChildren(...(state.boot.catalog||[]).filter(t=>t.name.startsWith('obs_')).map(t=>{const o=node('option','',toolLabel(t.name));o.value=t.name;return o;}));setToolTemplate();renderStudio();showRoom(state.settings.appearance.room,false);renderProposal(await api('proposal'));await refreshStudio();window.studio={state,api,tool,loadScale,sources,mixer,sendChat,showTab,showRoom,toggleAI,cameraPicker,selectSource,selectContext,fullRefresh};poll();if(state.subscription.connected)api('subscription_probe').then(subscription).catch(()=>{});}
installWorkspace();
if(native){
 window.__TAURI__.event.listen('studio-close',()=>closeStudio().catch(toast));
 window.__TAURI__.event.listen('studio-lost',e=>e.payload.forEach(showNotice));
}
init().catch(e=>{setText('monitorStatusText','Studio could not connect');setText('monitorHint',e.message);toast(e.message);});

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

function syncPreset(wrap){
 const select=wrap.querySelector('#preference-preset');
 if(!select.querySelector('[value="Custom"]')){
  const option=new Option('Custom','Custom');option.disabled=true;select.append(option);
 }
 select.value=state.settings.appearance.preset||'Director';
}

// Capture only appearance and geometry. Credentials, devices and shortcuts stay untouched.
function recallSlot(key){
 const settings=state.settings,slot=settings.workspaceSlots?.[key];
 if(!slot)return;
 settings.layout={...slot.layout};
 settings.appearance={...slot.appearance,cinema:false};
 applyLayout();showRoom(settings.appearance.room);
 toast('Workspace '+key+' restored');
}
function installLooks(wrap){
 const settings=state.settings;
 const slots=settings.workspaceSlots||={};
 const group=node('section','workspace-slots');
 group.append(node('h3','','Saved workspaces'));
 for(const key of ['A','B','C']){
  const row=node('div','slot'),caption=node('span'),recall=button('Recall','Recall workspace '+key,()=>{
   recallSlot(key);
   const focus=state.lastFocus;
   appearanceSettings();state.lastFocus=focus;
  });
  const refresh=()=>{
   const a=slots[key]?.appearance;
   caption.textContent=key+'  ·  '+(a?[a.room,a.theme,a.accent||'amber'].join(' / '):'Empty');
   recall.disabled=!a;
  };
  const save=button('Save','Save current workspace to '+key,()=>{
   if(slots[key]&&save.textContent!=='Replace?'){
    save.textContent='Replace?';setTimeout(()=>save.textContent='Save',3000);return;
   }
   slots[key]={layout:{...settings.layout},appearance:{...settings.appearance}};
   save.textContent='Save';refresh();saveSettings();toast('Workspace '+key+' saved');
  });
  refresh();row.append(caption,save,recall);group.append(row);
 }
 wrap.append(group);
}

function installWorkspace(){
 const paths={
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
 for(const el of document.querySelectorAll('#rooms button')){
  const label=el.textContent;
  el.setAttribute('aria-label',label);el.title=label;
  el.replaceChildren(icon(el.dataset.room),node('span','',label));
 }
 for(const [id,key] of Object.entries({deckToggle:'panel',drawerOpen:'panel',aiClose:'right'})){
  $(id).replaceChildren(icon(key));
 }
 for(const [id,key] of Object.entries({cameraPicker:'inputs',microphonePicker:'mic',shortcutsSettings:'keyboard',addInputMain:'plus',chatExample:'layers'})){
  $(id).prepend(icon(key));
 }
 installDesk(icon);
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


// Keep the advanced editor and common controls on one draft. Only Apply writes it.
function renderSourceInspector(source,wrap){
 const scene=current()?.name;
 const input=node('textarea'),advanced=node('details','settings-json');
 const fields=node('div','source-fields');
 let original=source.settings||(state.scale?{tracks:source.tracks,group:source.group}:{});
 const encode=value=>JSON.stringify(value,null,2);
 input.value=encode(original);input.rows=7;input.spellcheck=false;
 input.setAttribute('aria-label','Selected source settings');
 input.readOnly=state.scale;
 advanced.append(node('summary','',state.scale?'Test channel data':'Advanced settings · JSON'),input);
 const read=()=>{
  const draft=JSON.parse(input.value);
  if(!draft||typeof draft!=='object'||Array.isArray(draft))throw Error('Enter a settings object');
  return draft;
 };
 const controls={width:'Width',height:'Height',fps:'Frame rate',looping:'Loop playback',loop:'Loop',restart_on_activate:'Restart when active',close_when_inactive:'Close when inactive',capture_cursor:'Capture cursor',cursor:'Show cursor',use_custom_frame_rate:'Custom frame rate',shutdown:'Stop when hidden'};
 const draw=()=>{
  fields.replaceChildren();
  if(state.scale)return;
  let draft;
  try{draft=read();}catch{return;}
  const edit=(key,value)=>{const data=read();data[key]=value;input.value=encode(data);};
  if(source.kind==='color'&&Number.isInteger(draft.color)){
   const swatch=node('input'),hex=node('input'),row=node('div','inspector-color');
   const alpha=draft.color>>>24;
   swatch.type='color';swatch.value=layerHex(draft.color);swatch.setAttribute('aria-label','Layer color');
   hex.value=swatch.value.toUpperCase();hex.pattern='#[a-fA-F0-9]{6}';hex.maxLength=7;hex.required=true;
   hex.setAttribute('aria-label','Layer hex color');
   swatch.oninput=()=>{hex.value=swatch.value.toUpperCase();edit('color',layerColor(swatch.value,alpha));};
   hex.oninput=()=>{if(hex.validity.valid){swatch.value=hex.value;edit('color',layerColor(hex.value,alpha));}};
   row.append(swatch,hex);fields.append(node('span','muted','Layer color'),row);
  }
  const property=({text:'text',browser:'url',media:'local_file',image:'file'})[source.kind];
  if(property&&typeof draft[property]==='string'){
   const label=({text:'Text on screen',url:'Web address',file:'Image file',local_file:'Media file'})[property];
   const row=node('div','inspector-entry'),control=node(property==='text'?'textarea':'input');
   const file=property==='file'||property==='local_file';
   control.value=draft[property];control.setAttribute('aria-label',label);
   if(property==='text')control.rows=3;
   if(property==='url')control.type='url';
   if(file){control.title=control.value;control.spellcheck=false;}
   control.oninput=()=>{
    control.setCustomValidity('');
    if(property==='url'){
     let url;try{url=new URL(control.value);}catch{}
     if(!url||!['http:','https:'].includes(url.protocol)||url.username||url.password){
      control.setCustomValidity('Enter an HTTP or HTTPS address without login details.');return;
     }
    }
    const value=file?control.value.trim().replace(/^"(.+)"$/,'$1'):control.value;
    if(file)control.title=value;
    edit(property,value);
   };
   row.append(control);
   if(file&&native){
    const open=button('','Change source file',async()=>{
     const path=await native('studio_choose_media',{videoOnly:false,imageOnly:property==='file'});
     if(path){control.value=path;control.oninput();control.scrollLeft=control.scrollWidth;}
    });
    open.title='Change source file';open.append(deskGlyph(mediaFolder));row.append(open);
   }
   fields.append(node('span','muted',label),row);
  }
  for(const [key,title] of Object.entries(controls)){
   const value=draft[key],flag=typeof value==='boolean';
   if(!flag&&typeof value!=='number')continue;
   const row=node('label','source-property',title),control=node('input');
   control.type=flag?'checkbox':'number';
   if(flag)control.checked=value;
   else {control.min='1';control.step=key==='fps'?'any':'1';control.required=true;control.value=value;}
   control.oninput=()=>{
    if(!control.validity.valid)return;
    edit(key,flag?control.checked:control.valueAsNumber);
   };
   row.append(control);fields.append(row);
  }
 };
 input.oninput=draw;
 draw();
 const ask=button('Ask LogicCut','Ask about '+source.name,()=>{
  selectContext(sourceType(source),source.name,source.id);toggleAI(true);
 });
 ask.className='ask-source';ask.prepend(deskGlyph('M3 4h18v13H9l-6 4zM7 9h10m-10 4h5'));
 wrap.append(node('div','source-type',sourceType(source).replaceAll('_',' ')),ask,fields,advanced);
 if(state.scale)return;
 const actions=node('div','property-actions');
 const apply=button('Apply','Apply source properties',async()=>{
  for(const control of fields.querySelectorAll('input,textarea'))if(!control.reportValidity())return;
  if(scene!==current()?.name)throw Error('Select a source in the current scene first.');
  let draft;
  try{draft=read();}catch{advanced.open=true;input.focus();throw Error('Check the JSON in advanced settings.');}
  apply.disabled=true;
  try{
   await tool('obs_update_source_settings',{scene,source:source.name,settings_patch:draft,refresh_browser:false});
   original={...original,...draft};
   source.settings=original;
   toast('Source updated');
  }finally{apply.disabled=false;}
 });
 apply.className='commit';
 actions.append(button('Reset','Reset unsaved changes',()=>{input.value=encode(original);draw();}),apply);
 wrap.append(actions);
}

// A single picture rectangle drives the visible image, guide lines and region selection.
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
 box.append(deskGlyph(paths[kind]||paths.window_capture));return box;
}

function setInspector(open){
 $('inspector').hidden=!open;
 $('inspectToggle').setAttribute('aria-pressed',String(open));
 if(open)$('inspector').scrollTop=0;
}
function arrangeDesk(room){
 const input=room==='inputs',scenes=$('sceneList').closest('[data-left]');
 $('library').hidden=!input;
 if(input){
  $('library').prepend(scenes);
  $('inputLayout').append($('inspector'));
  setInspector(false);
 }else{
  $('deck').append($('inspector'));
  $('inspector').prepend(scenes);
  $('inspector').hidden=false;
 }
 setText('drawerRoom',input?'Library':'Workspace');
 const ideas={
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
 positionChat();
}
function setChatFold(fold){
 const panel=$('aiPanel');panel.classList.toggle('chat-folded',fold);
 if(fold)setChatSearch(false);
 $('chatFold').setAttribute('aria-expanded',String(!fold));
 $('chatFold').title=fold?'Show conversation':'Minimize to composer';
 $('chatFold').setAttribute('aria-label',$('chatFold').title);
 positionChat();
}
function positionChat(){
 const panel=$('aiPanel'),workspace=$('workspace'),a=state.settings?.appearance;
 if(!a||panel.hidden)return;
 const floating=a.chatMode!=='dock';
 $('chatMode').title=floating?'Dock right':'Float over workspace';
 $('chatMode').setAttribute('aria-label',$('chatMode').title);
 $('chatBubble').hidden=!panel.classList.contains('mini')||!floating;
 if(!floating){
  panel.classList.remove('mini','chat-folded');
  for(const prop of ['left','top','width','height','max-height'])panel.style.removeProperty(prop);
  return;
 }
 const W=workspace.clientWidth,H=workspace.clientHeight;
 if(!W||!H)return;
 const size=({small:[360,350],medium:[484,534],large:[620,600]})[a.chatSize||'medium']||[484,534];
 const mini=panel.classList.contains('mini');
 const expanded=$('chatList').hidden&&$('chatThread').childElementCount>0&&!panel.classList.contains('chat-folded');
 const monitor=$('videoWell').parentElement.getBoundingClientRect(),picture=$('videoWell').getBoundingClientRect();
 const room=$('main').getBoundingClientRect(),bounds=workspace.getBoundingClientRect(),target=monitor.width?monitor:room;
 const anchor=mini?'right':a.chatAnchor||'auto';
 const automatic=anchor==='auto'&&a.chatX==null&&a.chatY==null;
 let w=mini?48:Math.min(W-24,Math.max(320,a.chatWidth||size[0])),side;
 // Keep portrait material visible. Prefer unused black space, then the left edge
 // of the workspace. Explicit anchors and manual resizing always win.
 if(automatic&&picture.width&&picture.height&&picture.width/picture.height<1.15){
  const right=target.right-picture.right-28,left=picture.left-bounds.left-28;
  const minWidth=(a.chatWidth||a.chatSize==='large')?w:320;
  if(right>=minWidth){
   w=Math.min(w,Math.floor(right));side=target.right-bounds.left-w-14;
  }else if(left>=minWidth){
   w=Math.min(w,Math.floor(left));side=14;
  }
 }
 const controls=automatic&&!$('clipTransport').hidden?54:0;
 const available=automatic?Math.max(300,target.bottom-bounds.top-controls-30):H-24;
 panel.style.maxHeight=(H-24)+'px';panel.style.width=w+'px';
 panel.style.height=mini?'48px':expanded?Math.min(H-24,available,Math.max(280,a.chatHeight||size[1]))+'px':'auto';
 const h=panel.offsetHeight;
 const x=target.left-bounds.left+(target.width-w)/2;
 const y=target.bottom-bounds.top-h-18-controls;
 const centered=anchor==='center'||anchor==='auto';
 const defaultX=side??(anchor==='left'?16:centered?x:W-w-16);
 const defaultY=anchor==='top'?16:centered?y:H-h-16;
 panel.style.left=Math.round(Math.max(12,Math.min(W-w-12,mini||a.chatX==null?defaultX:a.chatX*(W-w))))+'px';
 panel.style.top=Math.round(Math.max(12,Math.min(H-h-12,mini||a.chatY==null?defaultY:a.chatY*(H-h))))+'px';
}
function chatGesture(el,resize){
 const panel=$('aiPanel'),workspace=$('workspace');
 const origin=()=>({x:panel.offsetLeft,y:panel.offsetTop,w:panel.offsetWidth,h:panel.offsetHeight});
 function adjust(start,dx,dy){
  const a=state.settings.appearance,W=workspace.clientWidth,H=workspace.clientHeight;
  if(resize){
   a.chatWidth=Math.min(W-start.x-12,Math.max(320,start.w+dx));
   if($('chatThread').childElementCount&&!panel.classList.contains('chat-folded')){
    a.chatHeight=Math.min(H-start.y-12,Math.max(280,start.h+dy));
   }
  }
  const width=resize?a.chatWidth:start.w,height=resize&&a.chatHeight?a.chatHeight:start.h;
  a.chatX=Math.max(0,Math.min(1,(start.x+(resize?0:dx))/Math.max(1,W-width)));
  a.chatY=Math.max(0,Math.min(1,(start.y+(resize?0:dy))/Math.max(1,H-height)));
  positionChat();
 }
 el.onpointerdown=e=>{
  if(e.button!==0||!panel.classList.contains('floating')||e.target.closest('button:not(#moveChat)'))return;
  e.preventDefault();el.setPointerCapture(e.pointerId);
  const start=origin(),x=e.clientX,y=e.clientY;
  let frame=0,last;
  function apply(){
   frame=0;
   if(last)adjust(start,last.clientX-x,last.clientY-y);
  }
  el.onpointermove=event=>{last=event;if(!frame)frame=requestAnimationFrame(apply);};
  el.onlostpointercapture=()=>{
   if(frame){cancelAnimationFrame(frame);apply();}
   el.onpointermove=null;saveSettings();
  };
 };
 el.onkeydown=e=>{
  if(!panel.classList.contains('floating')||!e.key.startsWith('Arrow')||e.target.closest('button:not(#moveChat)'))return;
  e.preventDefault();const step=e.shiftKey?32:8;
  adjust(origin(),(Number(e.key==='ArrowRight')-Number(e.key==='ArrowLeft'))*step,(Number(e.key==='ArrowDown')-Number(e.key==='ArrowUp'))*step);saveSettings();
 };
 el.ondblclick=e=>{
  if(e.target.closest('button:not(#moveChat)'))return;
  const a=state.settings.appearance;
  for(const k of ['chatX','chatY','chatWidth','chatHeight'])delete a[k];
  positionChat();saveSettings();
 };
}
function installDesk(icon){
 $('chooseCapture').prepend(icon('inputs'));
 $('displayQuick').replaceChildren(sourceGlyph({kind:'display_capture'}).firstChild,document.createTextNode('Capture display'));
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
 $('inspectToggle').title='Source, output and processing settings';
 $('sourceDock').querySelector('.filter-wrap').prepend(deskGlyph('M3 10a7 7 0 1 0 14 0 7 7 0 1 0-14 0M15 15l6 6'));
 const rail=$('rooms'),panel=$('aiPanel');
 $('library').append($('sourceDock'));
 $('sourceDock').querySelector('.dock-foot').replaceChildren(
  button('Add device','Choose a camera or display',cameraPicker),
  button('Inspector','Show source inspector',()=>showTab('properties'))
 );
 $('inspectToggle').replaceChildren(icon('right'));
 $('inspectToggle').onclick=()=>setInspector($('inspector').hidden);
 $('closeInspector').onclick=()=>setInspector(false);
 $('connectAudio').onclick=()=>$('microphonePicker').click();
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
 $('moveChat').append(deskGlyph('M8 5h.5M15 5h.5M8 12h.5M15 12h.5M8 19h.5M15 19h.5'));
 $('chatAccount').append(deskGlyph('M8 8a4 4 0 1 0 8 0 4 4 0 1 0-8 0M4 21a8 7 0 0 1 16 0'));
 $('chatMode').append(icon('right'));
 $('chatFold').append(deskGlyph('M5 12h14'));
 $('aiClose').replaceChildren(deskGlyph('M6 6l12 12M18 6L6 18'));
 $('sendChat').replaceChildren(deskGlyph('M12 20V4M5 11l7-7 7 7'));
 $('chatAccount').onclick=()=>{
  const row=$('chatLogin');row.hidden=!row.hidden;
  $('chatAccount').setAttribute('aria-expanded',String(!row.hidden));
  positionChat();
 };
 $('chatMode').onclick=()=>{
  const a=state.settings.appearance;
  a.chatMode=a.chatMode==='dock'?'float':'dock';
  setChatFold(false);applyLayout();saveSettings();
 };
 $('chatFold').onclick=()=>setChatFold(!panel.classList.contains('chat-folded'));
 $('suggestChat').onclick=()=>setChatIdeas($('chatIdeas').hidden);
 chatGesture(panel.querySelector('.chat-bar'),false);
 chatGesture($('chatResize'),true);
 $('chatPrompt').oninput=()=>{
  const input=$('chatPrompt');input.style.height='auto';
  input.style.height=Math.min(126,input.scrollHeight)+'px';positionChat();
 };
 $('chatPrompt').rows=1;
 const watch=new ResizeObserver(()=>positionChat());
 for(const element of [$('chatForm'),$('workspace'),$('main'),$('videoWell').parentElement,$('videoWell'),$('chatIdeas')])watch.observe(element);
 new MutationObserver(positionChat).observe($('chatThread'),{childList:true});
 new ResizeObserver(updateGuides).observe($('videoWell').parentElement);
 const visibility=new MutationObserver(changes=>{
  if(changes.some(change=>(change.oldValue!==null)!==change.target.hidden))updateGuides();
 });
 for(const id of ['previewHold','livePreviewImg','programStageLabel'])
  visibility.observe($(id),{attributes:true,attributeOldValue:true,attributeFilter:['hidden']});
 const options=button('','Keyboard shortcuts',()=>shortcutSettings());
 options.id='railPreferences';options.title='Keyboard shortcuts';
 options.append(icon('keyboard'));
 rail.append(options);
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

function minimizeChat(mini){
 const panel=$('aiPanel');
 panel.classList.toggle('mini',mini&&panel.classList.contains('floating'));
 positionChat();
 if(mini)$('chatBubble').focus();
}
function setChatSearch(open){
 $('chatSearchRow').hidden=!open;
 $('findChat').setAttribute('aria-expanded',String(open));
 if(open){
  setChatFold(false);$('chatQuery').focus();$('chatQuery').select();
 }else $('chatQuery').value='';
 findMessage(0);positionChat();updateChatScroll();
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
 return {title:'',draft:'',context:{kind:'studio',name:'Studio'},model:'',cards,
  messages:document.createDocumentFragment(),recent:[],include:false,follow:true,scroll:0};
}
let activeChat=conversation(state.cards);
const conversations=[activeChat],maxChats=10;
function shortMessage(value){
 const chars=Array.from(String(value));
 return chars.length>1400?chars.slice(0,1400).join('')+'…':String(value);
}
function syncRecent(){
 const count=activeChat.recent.length;
 $('includeRecent').checked=activeChat.include;
 $('recentScope').hidden=!activeChat.include||!count;
 setText('recentScope',count+' previous '+(count===1?'exchange':'exchanges')+' included   ×');
 positionChat();
}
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
  setText('sessionName',conversations.length===1?'LogicCut':activeChat.title||'New chat');
 }
 $('chatList').hidden=!show;
 $('chatListToggle').setAttribute('aria-expanded',String(show));
 positionChat();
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
 setText('sessionName',conversations.length===1?'LogicCut':activeChat.title||'New chat');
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
  Object.assign(activeChat,{draft:input.value,context:state.context,model:$('aiModel').value,cards:state.cards});
  activeChat.messages.append(...thread.childNodes);
  activeChat=chat;state.cards=chat.cards;
  thread.append(chat.messages);
  input.value=chat.draft;
  if(chat.model&&Array.from($('aiModel').options).some(option=>option.value===chat.model))$('aiModel').value=chat.model;
  const {kind,name,id,region}=chat.context;selectContext(kind,name,id,region);
  $('regionBox').hidden=true;
 }
 showChatList(false);setChatSearch(false);setChatIdeas(false);setChatFold(false);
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
 $('includeRecent').onchange=e=>{activeChat.include=e.target.checked;syncRecent();};
 $('recentScope').onclick=()=>{activeChat.include=false;syncRecent();$('chatPrompt').focus();};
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

 $('chatBubble').append(deskGlyph('M3 4h18v13H9l-6 4zM7 9h10m-10 4h5'));
 $('miniChat').append(deskGlyph('M4 5l15 15M7 20h12V8'));
 $('findChat').append(deskGlyph('M3 10a7 7 0 1 0 14 0 7 7 0 1 0-14 0M15 15l6 6'));
 $('miniChat').onclick=()=>minimizeChat(true);
 $('chatBubble').onclick=()=>{minimizeChat(false);$('chatPrompt').focus();};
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
   e.preventDefault();e.stopPropagation();showChatList(false);minimizeChat(false);setChatSearch(true);
  }
 });
}


// Turn local results into readable answers while keeping the raw execution card available.
function assistantReply(turn){
 if(turn.engine!=='Studio local tools'||!turn.cards?.length)return turn.reply;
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
 return 'Completed '+toolLabel(tool)+'. Expand the tool result for details.';
}


// Section links scroll a single form so Tab and keyboard navigation remain continuous.
function groupPreferences(wrap){
 const menu=node('nav','preference-menu'),body=node('div','preference-content');
 menu.setAttribute('aria-label','Settings sections');
 const brand=wrap.querySelector('.preferences-brand'),swatches=brand.querySelector('.swatches');
 const groups=[
  ['Appearance','M12 2a10 10 0 1 0 0 20 10 10 0 1 0 0-20M12 2v20M15 6v12m3-9v6',['theme','accent','density','rail','navigation','sourceStyle']],
  ['Workspace','M3 4h18v16H3zM9 4v16M9 14h12',['preset','left_open','right_open','bottom_open','mixerStyle']],
  ['Assistant','M3 4h18v13H9l-6 4zM7 9h10m-10 4h5',['chatMode','chatAnchor','chatSize','chatSurface','chatText','chatTools']],
  ['Monitor','M2 4h20v13H2zM12 17v3m-5 0h10',['scenery','chrome','guides']],
  ['Saved layouts','M5 3h14v18l-7-5-7 5z',[]]
 ];
 menu.append(brand);
 const items=[];let requested=null;
 for(const [name,path,keys] of groups){
  const section=node('section','preference-group');
  const head=node('header');head.append(node('h3','',name));
  if(name==='Appearance')head.append(swatches);
  section.append(head);
  for(const key of keys){
   const field=wrap.querySelector('#preference-'+key)||wrap.querySelector('[data-panel="'+key+'"]');
   section.append(field.closest('label'));
  }
  if(name==='Assistant')section.append(node('p','muted','Drag the title bar to move the floating assistant. Double-click it to restore the size and position.'));
  if(name==='Monitor')section.append(node('p','muted','Guides appear only on the monitor. They stay out of recordings and streams.'));
  if(name==='Saved layouts'){
   const slots=wrap.querySelector('.workspace-slots');
   slots.querySelector('h3').remove();section.append(slots);
  }
  const item=button(name,'Go to '+name,()=>{
   body.scrollTop=section.offsetTop;
   requested={item,scroll:body.scrollTop};highlight();
   section.querySelector('select,input,button')?.focus({preventScroll:true});
  });
  item.prepend(deskGlyph(path));menu.append(item);body.append(section);
  items.push({item,section});
 }
 const shortcuts=button('Shortcuts','Customize keyboard shortcuts',()=>shortcutSettings(true));
 shortcuts.prepend(deskGlyph('M2 5h20v14H2zM6 9h.1m4 0h.1m4 0h.1m4 0h.1M8 15h8'));menu.append(shortcuts);
 function highlight(){
  const end=body.scrollTop>0&&body.scrollTop+body.clientHeight>=body.scrollHeight-2;
  if(requested&&Math.abs(requested.scroll-body.scrollTop)>1)requested=null;
  const selected=requested?items.find(entry=>entry.item===requested.item):end?items.at(-1):items.filter(row=>row.section.offsetTop<=body.scrollTop+16).at(-1)||items[0];
  for(const row of items)row.item.setAttribute('aria-current',row===selected?'location':'false');
 }
 body.onscroll=highlight;
 body.onfocusin=e=>{
  const active=items.find(entry=>entry.section.contains(e.target));
  if(active){requested={item:active.item,scroll:body.scrollTop};highlight();}
 };
 wrap.replaceChildren(menu,body);highlight();
}
