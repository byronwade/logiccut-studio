'use strict';
const deviceDesk=(()=>{
 let inventory={connected_cameras:[],microphones:[],display_monitors:[]};
 let signature='',railKey='',wallKey='',pending,lastList=0,discoveryError='';
 let testing=null,micExpires=0,micBusy=false,peak=-96,lastNotice=0,opened=false,wallOwner='',changeId=0;
 let page=0,focus=-1,heartbeat,refreshing=false,slots=[],started=0,lastWallStatus;
 let micDialog,phoneStatus,phoneDetail,phoneRequested=false;
 const ids=new Map(),getKey=v=>{if(!ids.has(v))ids.set(v,String(ids.size));return ids.get(v);};
 const camList=()=>inventory.connected_cameras.filter(d=>!['droidcam_obs','monitor_capture'].includes(d.device_id));
 const allMics=()=>inventory.microphones;
 const mounted=()=>opened&&!document.hidden&&!$('multiStage').hidden;
 const getDevice=s=>s.kind==='droid_cam'?'droidcam_obs':s.settings?.video_device_id;
 const sceneCameras=()=>liveSources().filter(s=>sourceType(s)==='camera');
 function cameras(){
  const rows=[...camList()];
  const phone=sceneCameras().find(v=>v.kind==='droid_cam'&&v.settings?.activated!==false);
  if(phone&&state.preview?.droidcam_loaded)rows.push({name:phone.name,device_id:'droidcam_obs',kind:'droidcam_obs'});
  return rows;
 }
 function distinct(rows){
  const copy=[],counts=new Map();
  for(const item of rows||[]){
   if(!item?.device_id||copy.some(d=>d.device_id===item.device_id))continue;
   const title=String(item.name||'Device').trim().split(':\\\\?')[0];
   const n=(counts.get(title)||0)+1;counts.set(title,n);
   copy.push({...item,name:n===1?title:title+' · '+n});
  }
  return copy;
 }
 function refresh(force=false){
  if(pending)return pending;
  if(!force&&Date.now()-lastList<12000)return Promise.resolve(inventory);
  pending=(async()=>{
   try{
    const data=await api('device_inventory');
    const fresh={...data,connected_cameras:distinct(data.connected_cameras),
     microphones:distinct(data.microphones),display_monitors:distinct(data.display_monitors)};
    const key=JSON.stringify([fresh.connected_cameras,fresh.microphones,fresh.display_monitors]);
    discoveryError=data.microphone_error||'';
    inventory=fresh;
    if(key!==signature){
     signature=key;railKey='';wallKey='';
     if(testing&&!allMics().some(m=>m.device_id===testing)){await stopMic();toast('Test microphone disconnected.');}
     if(mounted())renderWall();
     if(micDialog?.isConnected)renderMics(micDialog,micDialog._scene);
    }
   }catch{discoveryError='Devices unavailable. Try refreshing.';}
   finally{lastList=Date.now();pending=null;rail();}
   return inventory;
  })();
  return pending;
 }
 function rescan(button){
  if(button)button.disabled=true;
  return refresh(true).then(()=>{
   if(discoveryError)toast(discoveryError);else toast(count(camList(),'camera')+' · '+count(allMics(),'microphone'));
  }).finally(()=>{if(button)button.disabled=false;});
 }
 const count=(list,n)=>list.length+' '+n+(list.length===1?'':'s');
 function rail(){
  if(!state.studio||panels.mode||!$('quickInputs'))return;
  const cams=camList(),mics=allMics();
  const cam=sceneCameras().filter(s=>s.visible&&getDevice(s)&&!isHeld(s)).at(-1);
  const mic=liveMics().find(m=>m.kind==='audio_input'&&!m.muted&&current()?.items.some(i=>i.source.id===m.id));
  const active=[getDevice(cam||{}),mic?.settings?.device_id];
  const key=[signature,active,discoveryError,state.scale,state.preview?.droidcam_reachable].join('|');
  if(railKey===key)return;railKey=key;
  const {action,select,icon}=roomTools;
  const head=node('div','device-heading');
  const label=button('Devices','View cameras and microphones',()=>view(true));
  const scan=action('','Refresh devices','undo',e=>rescan(e.currentTarget),'quiet');
  head.append(label,node('span','spacer'),scan,panels.popButton('devices','Open devices in a separate window'));
  const rail=$('quickInputs');rail.replaceChildren(head);
  for(const [i,list,type,empty] of [[0,cams,'camera','Choose camera'],[1,mics,'mic','Choose microphone']]){
   const row=node('div','fast-switch');
   const present=list.some(d=>d.device_id===active[i]);
   const title=(i?'Switch microphone':'Switch camera');
   const choices=[['',list.length?empty:i?'No microphones':'No cameras'],...list.map(d=>[getKey(d.device_id),d.name])];
   const input=select(title,choices,present?getKey(active[i]):'',async value=>{
    const device=list.find(d=>getKey(d.device_id)===value);
    input.value=present?getKey(active[i]):'';
    if(device)await route(device,i?'microphone':'camera','switch',current());
   });
   input.title=title+(present?' · '+input.selectedOptions[0].textContent:'');input.disabled=!list.length;
   input.id=i?'switchMic':'switchCamera';
   const test=action('Test',i?'Test microphones':'Test cameras',null,()=>i?openMics():view(true),'quiet quick-test');
   row.append(icon(type),input,test);rail.append(row);
  }
  const d=action('DroidCam','Set up DroidCam','phone',()=>phone(),'phone-shortcut quiet');
  d.id='quickPhone';
  d.append(node('span','spacer'),node('small','muted',state.preview?.droidcam_reachable?'Reachable':'Set up'),icon('M9 6l6 6-6 6'));
  rail.append(d);
 }
 // at: where it was dropped on the picture.
 async function route(d,kind,mode,scene,confirmed=false,at=null){
  if(!scene)throw Error('Create a scene first.');
  const output=state.streaming||state.studio.recording?.active;
  const mic=kind==='microphone',camera=kind==='camera';
  if(output&&!confirmed){
   const only=mic&&mode==='switch';
   return sourceLibrary.sure({scene,always:mode!=='add',sound:mic,yes:mode==='add'?'Add now':only?'Use it now':'Switch now',
    text:mode==='add'?'Add “'+d.name+'” to “'+scene.name+'”?':only?'Use only “'+d.name+'” in “'+scene.name+'”? Its other microphones are muted.':'Switch to “'+d.name+'” in “'+scene.name+'”?'},
    ()=>route(d,kind,mode,scene,true,at));
  }
  if(d.device_id==='droidcam_obs')return phone();
  const same=projectDesk.stay(),restart=mounted()&&camera,asked=$('modalBackdrop').hidden?null:$('modalBody').firstElementChild;
  if(restart)await endWall();
  if(mic)await stopMic();
  try{
   same();
   const now=()=>state.studio.scenes.find(g=>g.id===scene.id),before=new Set(now()?.items.map(i=>i.id));
   const ask=()=>api('device_route',{kind,device_id:d.device_id,scene:scene.id,mode}),result=await ask();
   if(!$('modalBackdrop').hidden&&$('modalBody').firstElementChild===asked)closeModal();
   await fullRefresh();
   const item=now()?.items.find(i=>i.source.id===result.id),fresh=mode==='add'&&!!item&&!before.has(item.id);
   if(fresh&&!mic){
    // The second request tells Studio to leave the picture where it is put. Without it, a camera of the
    // scene that is showing is fitted to the whole frame again when its first picture arrives.
    try{await ask();await sourceLibrary.settle(now(),item.id,at);}catch{same();toast('Added '+d.name+'. Check its placement.');}
   }
   railKey='';rail();await mixer.draw(true);await sources.draw(true);
   if(!panels.mode&&state.room==='design'){
    await sceneDesk.open(scene.id,item?.id);
    if(fresh)sceneDesk.routed(now(),item.id,()=>api('device_route',{kind,device_id:d.device_id,scene:scene.id,mode:'add'}));
   }else if(!panels.mode&&!opened&&scene.id===current()?.id){
    const active=liveSources().find(s=>s.id===result.id);
    if(active)roomTools.reveal(active,scene);
   }
   panels.refresh();
   if(fresh&&!panels.mode&&state.room!=='design')sourceLibrary.landed(scene.id,before);
   else if(!fresh||panels.mode)toast((mode==='switch'?(mic?'Using only ':'Switched to '):'Added ')+d.name+' · '+result.scene);
   return result;
  }finally{
   if(restart&&mounted()){wallKey='';renderWall();}
   else if(mounted())updateTiles();
  }
 }
 // Cameras stay off after Studio opens until the person connects one.
 const isHeld=s=>s?.settings?.studio_held===true;
 const heldCamera=()=>{
  const scene=state.studio?.scenes?.find(s=>s.name===(state.preview?.scene||state.studio.active_scene));
  return scene?.items.filter(i=>i.transform.visible&&isHeld(i.source)).at(-1)?.source;
 };
 // While the active camera is on or connecting, the monitor talks about that one.
 const monitorHeld=p=>p?.active_camera?.identity?null:heldCamera();
 let connecting=false,connected=-1e4;
 async function connect(source){
  // One press turns on one camera.
  if(connecting)return;
  connecting=true;
  try{
   const restart=mounted();
   if(restart)await endWall();
   try{
    await api('camera_connect',{source_id:source.id});
    await fullRefresh();railKey='';rail();panels.refresh();
   }finally{if(restart&&mounted()){wallKey='';renderWall();}}
  }finally{connecting=false;connected=performance.now();}
 }
 // The status bar and the monitor offer the next camera in the same place, so
 // a double press would turn on one that nobody chose. Pause before offering it.
 const offered=()=>connecting||performance.now()-connected<1500?null:heldCamera();
 async function connectNext(e){
  if(e?.detail>1)return;
  const source=offered();
  if(source)await connect(source);
 }
 // Remember the exact device behind a working camera, for the next launch.
 function remember(p){
  const id=p.camera_ready&&p.active_camera?.identity,last=state.settings?.lastCamera;
  if(!id||panels.mode||!state.settings||last?.kind===id.kind&&last.id===id.id)return;
  state.settings.lastCamera=id;saveSettings();
 }
 function connectNote(source,done){
  const row=node('div','camera-off');
  row.setAttribute('role','group');row.setAttribute('aria-label','Camera off');
  row.append(node('span','',source.name+' is off.'),roomTools.action('Connect camera','Connect '+source.name,'camera',async()=>{await connect(source);done?.();},'commit'));
  return row;
 }
 function deviceOption(d,type,scene){
  const {action}=roomTools;
  const item=node('div','device-option'),text=node('div','device-name');
  const key=type==='microphone'?'device_id':type==='display'?'monitor_id':'video_device_id';
  const attached=scene?.items.find(i=>i.source.settings?.[key]===d.device_id);
  const status=attached?(type==='microphone'?attached.source.audio.muted?'Muted':'In scene':isHeld(attached.source)?'Off':attached.transform.visible?'Visible':'Hidden'):'';
  text.append(node('strong','',d.name),node('small','muted',status||({microphone:'Microphone',camera:'Camera',display:'Screen'})[type]));
  text.title=d.name;
  item.append(sourceGlyph({kind:({microphone:'audio',camera:'camera',display:'display_capture'})[type]}),text);
  if(type==='microphone'){
   const test=action('Test','Test '+d.name,null,()=>testMic(d),'quiet');test.dataset.testMic=getKey(d.device_id);
   item.append(test);
  }
  if(isHeld(attached?.source))item.append(action('Connect','Connect '+d.name,null,async()=>{const asked=$('modalBackdrop').hidden?null:$('modalBody').firstElementChild;await connect(attached.source);if(!$('modalBackdrop').hidden&&$('modalBody').firstElementChild===asked)closeModal();},'quiet'));
  if(type!=='display'){
   const use=action(type==='microphone'?'Use only':'Switch','Switch to '+d.name,null,()=>route(d,type,'switch',scene),'quiet');
   if(type==='microphone')use.title='Unmute this input and mute the other microphones in this scene';
   item.append(use);
  }
  if(!attached)item.append(action('','Add '+d.name,'add',()=>route(d,type,'add',scene),'add-device'));
  else item.append(action('','Settings for '+d.name,'props',()=>{
   closeModal();if(panels.mode)panels.post('source',{id:attached.source.id,scene:scene.id});
   else roomTools.properties({...attached.source,item:attached},scene);
  },'quiet'));
  return item;
 }
 function noDevice(type){
  return node('p','muted empty-device',discoveryError||(!state.preview?.obs_live?'No physical '+type+' in a test session.':'No '+type+' found. Check the connection and Windows permissions.'));
 }
 function renderMics(host,scene){
  if(!host||!scene)return;
  host._scene=scene;host.replaceChildren();
  const meter=node('div','test-meter');meter.hidden=true;
  const value=node('output','mono'),bar=node('meter');value.dataset.liveNumber='';bar.dataset.liveSound='mic-test';
  bar.max=0;bar.min=-72;bar.value=-72;bar.setAttribute('aria-label','Test microphone peak');
  meter.append(node('strong','', 'Listening'),value,bar,node('small','muted',''));
  const list=node('div','mic-devices');
  for(const d of allMics())list.append(deviceOption(d,'microphone',scene));
  if(!list.childElementCount)list.append(noDevice('microphones'));
  host.append(meter,list);
  updateMeter(state.preview?.mic_test);
 }
 function updateMeter(signal){
  if(!testing&&$('multiMics')?.querySelector('.test-meter')?.hidden&&(!micDialog?.isConnected||micDialog.querySelector('.test-meter')?.hidden))return;
  const current=testing&&signal?.device_id===testing?signal:null;
  if(testing&&Date.now()>=micExpires){stopMic();return;}
  const heard=testing&&levels.on()?levels.level('mic-test'):null;
  const db=heard?(heard.peak>-90?heard.peak:null):Number.isFinite(current?.db)&&current.available!==false?current.db:null;
  if(db!==null)peak=Math.max(peak,db);
  for(const b of document.querySelectorAll('[data-test-mic]')){
   const active=!!testing&&b.dataset.testMic===getKey(testing);
   b.setAttribute('aria-pressed',String(active));b.textContent=active?'Stop':'Test';
  }
  for(const el of document.querySelectorAll('.test-meter')){
   el.hidden=!testing;if(!testing)continue;
   el.querySelector('strong').textContent=allMics().find(d=>d.device_id===testing)?.name||'Microphone';
   el.querySelector('output').textContent=db===null?'Waiting…':Math.round(db)+' dB';
   el.querySelector('meter').value=db??-72;
   const seconds=Math.max(0,Math.ceil((micExpires-Date.now())/1000));
   el.querySelector('small').textContent=(peak>=-1?'Clipping · lower gain':peak>-60?'Peak '+Math.round(peak)+' dBFS':'Speak to test')+' · '+seconds+' s left · Off air';
  }
 }
 async function testMic(d){
  if(micBusy)return;
  if(testing===d.device_id)return stopMic();
  micBusy=true;
  try{
   const v=await api('mic_test',{device_id:d.device_id});
   testing=d.device_id;micExpires=Date.now()+60000;peak=-96;
   if(!mounted()&&(!micDialog?.isConnected||$('modalBackdrop').hidden))return stopMic();
   updateMeter(v);
  }catch(e){testing=null;updateMeter(null);throw e;}
  finally{micBusy=false;}
 }
 async function stopMic(){
  if(!testing)return;
  testing=null;
  for(const b of document.querySelectorAll('[data-test-mic]')){b.textContent='Test';b.setAttribute('aria-pressed','false');}
  for(const el of document.querySelectorAll('.test-meter'))el.hidden=true;
  try{await api('mic_test',{stop:true});}catch(e){if(!state.closed)toast(e.message||e);}
 }
 async function openMics(scene=current()){
  if(!scene?.items)scene=current();
  const wrap=node('div','device-dialog');micDialog=node('div','mic-rack');micDialog._scene=scene;
  const title=node('div','device-heading');
  title.append(node('strong','',scene?.name),node('span','spacer'),roomTools.action('Refresh','Refresh microphones','undo',e=>rescan(e.currentTarget)));
  wrap.append(title,micDialog,node('p','muted','Test shows the level for a minute, and nobody hears it. Use only turns the other microphones in this scene off.'));
  modal('Microphones',wrap,{width:420,tall:420,home:'#micQuick'});renderMics(micDialog,scene);
  await refresh(true);
  if(micDialog?.isConnected)renderMics(micDialog,scene);
 }
 async function choose(scene=current(),displayOnly=false){
  if(!scene?.items)scene=current();
  const wrap=node('div','device-dialog');
  const head=node('div','device-heading'),list=node('div','device-list'),filter=node('input');
  filter.type='search';filter.placeholder='Search devices';filter.setAttribute('aria-label','Search cameras');
  const compare=roomTools.action('Multiview','Compare cameras','grid',()=>{closeModal();view(true);});
  const scan=roomTools.action('','Refresh cameras','undo',async e=>{await rescan(e.currentTarget);paint();},'quiet');
  head.append(filter,compare,scan);
  function paint(){
   list.replaceChildren();
   const q=filter.value.trim().toLowerCase();
   const add=(d,type)=>{if(!q||d.name.toLowerCase().includes(q))list.append(deviceOption(d,type,scene));};
   if(!displayOnly)for(const d of camList())add(d,'camera');
   for(const d of inventory.display_monitors)add(d,'display');
   if(!list.childElementCount)list.append(q?node('p','muted','No matching devices'):noDevice('devices'));
  }
  filter.oninput=paint;
  filter.onkeydown=e=>{if(e.key==='ArrowDown'){e.preventDefault();list.querySelector('button')?.focus();}};
  const foot=node('div','device-heading');
  foot.append(roomTools.action('DroidCam','DroidCam setup','phone',()=>phone()),node('span','spacer'),node('small','muted',scene?.name));
  wrap.append(head,list,foot);
  modal(displayOnly?'Choose a display':'Cameras and displays',wrap,{width:420,tall:420,home:'#headerInputs'});filter.focus();paint();await refresh(true);paint();
 }
 function updateTiles(){
  const active=new Set(sceneCameras().filter(s=>s.visible).map(getDevice));
  for(const [i,el]of [...$('tileGrid').children].entries()){
   const inScene=active.has(slots[i]?.device_id);
   el.classList.toggle('on-program',inScene);
   el.querySelector('.use-camera').textContent=inScene?'In scene':'Switch';
   el.querySelector('.use-camera').disabled=inScene&&active.size===1;
   const status=el.querySelector('.tile-status');
   const size=lastWallStatus?.slots?.[i];
   const ready=size?.width&&size?.height;
   const value=ready?size.width+' × '+size.height:size?.error||(Date.now()-started<7500?'Connecting…':'No signal');
   if(status.textContent!==value)status.textContent=value;
   el.classList.toggle('receiving',!!ready);
  }
 }
 function spotlight(index){
  const target=$('tileGrid'),photo=$('wallImage'),wrap=$('wallCanvas');
  focus=index;
  const cols=Number(target.dataset.cols),rows=Number(target.dataset.rows);
  wrap.style.aspectRatio=index<0?cols*16+' / '+rows*9:'16 / 9';
  wrap.style.setProperty('--ratio',index<0?cols*16/(rows*9):16/9);
  for(const [i,el]of [...target.children].entries()){
   el.hidden=index>=0&&index!==i;
   const b=el.querySelector('.tile-focus');
   b.setAttribute('aria-pressed',String(i===index));
   b.title=i===index?'View all cameras':'Enlarge preview';
  }
  target.classList.toggle('solo-tile',index>=0);
  photo.style.width=(index<0?1:cols)*100+'%';photo.style.height=(index<0?1:rows)*100+'%';
  photo.style.left=index<0?'0':-(index%cols)*100+'%';photo.style.top=index<0?'0':-Math.floor(index/cols)*100+'%';
  $('showGrid').hidden=index<0;
 }
 async function endWall(){
  ++changeId;clearInterval(heartbeat);heartbeat=null;
  const owner=wallOwner;wallOwner='';
  $('wallImage').removeAttribute('src');lastWallStatus=null;
  if(owner)try{await api('camera_wall_stop',{owner});}catch(e){if(!state.closed)toast(e.message||e);}
 }
 async function renderWall(force=false){
  if(!mounted())return;
  const list=cameras();
  page=Math.min(page,Math.max(0,Math.ceil(list.length/9)-1));
  const key=JSON.stringify([page,list,allMics(),current()?.id]);
  if(key===wallKey&&!force){updateTiles();return;}
  wallKey=key;
  const stop=endWall(),serial=changeId;
  slots=list.slice(page*9,page*9+9);
  setText('deviceCount',count(list,'camera')+' · '+count(allMics(),'microphone'));
  $('wallPager').hidden=list.length<=9;
  $('wallPrev').disabled=page===0;$('wallNext').disabled=(page+1)*9>=list.length;
  setText('wallPage',(page+1)+' / '+Math.ceil(list.length/9));
  const grid=$('tileGrid'),notice=$('wallNotice'),img=$('wallImage');
  grid.replaceChildren();notice.hidden=false;
  notice.textContent=list.length?'Preparing camera feeds…':discoveryError||'No cameras found';
  $('wallCanvas').hidden=!list.length;
  $('wallCanvas').classList.remove('loaded');started=Date.now();
  renderMics($('multiMics'),current());
  await stop;
  if(serial!==changeId||!slots.length||!mounted())return;
  wallOwner=crypto.randomUUID();const owner=wallOwner;
  try{
   const data=await api('camera_wall',{devices:slots.map(d=>d.device_id),owner});
   if(serial!==changeId||!mounted()){await api('camera_wall_stop',{owner});return;}
   if(!/^http:\/\/127\.0\.0\.1:\d+\/preview\.mjpg\?token=[a-f0-9-]{36}$/.test(data.preview_url||''))throw Error('Camera preview unavailable.');
   grid.dataset.cols=data.columns;grid.dataset.rows=data.rows;
   grid.style.setProperty('--cols',data.columns);grid.style.setProperty('--rows',data.rows);
   lastWallStatus=data;
   slots.forEach((d,i)=>{
    const tile=node('div','camera-tile'),name=node('span','camera-name',d.name);
    name.title=d.name;
    const zoom=button('','Enlarge '+d.name,()=>spotlight(focus===i?-1:i));
    zoom.className='tile-focus';
    zoom.append(node('small','camera-number',String(page*9+i+1).padStart(2,'0')),name,node('span','tile-status'));
    const use=button('Switch','Switch to '+d.name,()=>route(d,'camera','switch',current()));
    use.className='use-camera';use.title='Use this camera in '+current().name;
    tile.append(zoom,use);grid.append(tile);
   });
   spotlight(-1);updateTiles();
   img.onload=()=>{if(owner===wallOwner){$('wallCanvas').classList.add('loaded');notice.hidden=true;}};
   img.onerror=()=>{if(owner===wallOwner){notice.textContent='Preview stopped. Refresh to try again.';notice.hidden=false;}};
   img.src=data.preview_url;
   heartbeat=setInterval(async()=>{
    if(!mounted()||refreshing||owner!==wallOwner)return;
    refreshing=true;
    try{
     const status=await api('camera_wall_heartbeat',{owner});
     if(owner!==wallOwner)return;
     if(!status){await renderWall(true);return;}
     lastWallStatus=status;updateTiles();
     if(img.naturalWidth>0)notice.hidden=true;
    }catch{if(owner===wallOwner){notice.textContent='Waiting for camera feeds…';notice.hidden=false;}}
    finally{refreshing=false;}
   },1250);
  }catch(e){
   if(serial===changeId){
    notice.hidden=false;notice.textContent=e.message||String(e);$('wallCanvas').hidden=true;
   }
  }
 }
 function view(open=true){
  if(!panels.mode&&open&&panels.has('devices'))return panels.detach('devices');
  if(open&&state.room!=='inputs'&&!panels.mode)showRoom('inputs');
  opened=open;$('multiStage').hidden=!open;
  $('inputMonitor').hidden=open;$('multiview').setAttribute('aria-pressed',String(open));
  $('multiLabel').textContent=open?'Program':'Multiview';
  if(open){panels.hide(false);refresh().then(()=>renderWall());}
  else{wallKey='';endWall();stopMic();requestAnimationFrame(fitPicture);}
 }
 function tick(p){
  if(!state.studio)return;
  if(!panels.mode||panels.mode==='devices'){
   rail();updateMeter(p.mic_test);
   // The monitor hides its own prompt when graphics fill the picture.
   const off=offered();
   studioSafety.flag('cameraOff',off?'Connect '+off.name:'',guarded(connectNext),'camera');
   if(mounted())renderWall();
   if((['design','inputs','live','audio'].includes(state.room)||mounted())&&!document.hidden&&Date.now()-lastList>18000)refresh();
  }
  if(phoneStatus?.isConnected&&phoneDetail?.isConnected)phoneSignal(p);
 }
 function phoneSignal(p){
  if(!phoneStatus||!p)return;
  const active=p.active_camera?.kind==='droidcam_obs',size=p.active_camera?.source_status;
  const ready=active&&size?.width>0&&size?.height>0;
  const text=ready?'Video connected':p.droidcam_busy_by_obs?'Camera in use':!p.obs_live?'Test session':
   active&&p.camera_defaults?.droidcam?.activated===false?'Disconnected':p.droidcam_reachable?'Phone reachable':phoneRequested?'Waiting for video':'Ready to set up';
  phoneStatus.dataset.online=ready?'true':'false';phoneStatus.textContent=text;
  phoneDetail.textContent=ready?size.width+' × '+size.height:p.droidcam_busy_by_obs?'Disconnect the other capture app and retry.':
   !p.obs_live?'A live capture session is needed to connect.':phoneRequested?'Keep DroidCam open and the phone unlocked.':'';
 }
 function phone(source){
  if(!source?.settings)source=sceneCameras().find(s=>s.kind==='droid_cam');
  const settings=source?.settings||state.preview?.camera_defaults?.droidcam||{};
  const wrap=node('form','phone-setup'),modes=node('div','tab-pair'),wifi=node('div','phone-fields'),usb=node('div','phone-fields');
  const {field,action}=roomTools;
  const ip=node('input'),port=node('input'),choice=node('select'),help=node('p','muted'),error=node('p','source-error');
  phoneRequested=false;phoneStatus=node('strong','phone-status');phoneDetail=node('small','muted');
  const status=node('div','status-pair');status.append(phoneStatus,phoneDetail);
  const ipDefault=state.settings.appearance.phoneHost||settings.wifi_ip||'';
  ip.value=ipDefault;ip.placeholder='Address shown on phone';ip.required=true;ip.spellcheck=false;
  port.value=state.settings.appearance.phonePort||settings.app_port||4747;port.type='number';port.min=1;port.max=65535;port.required=true;
  wifi.append(field('Phone IP address',ip),field('Port',port));
  const selectedId=settings.cur_dev_id;
  const fill=v=>{
   const found=distinct(v.droidcam_devices).filter(d=>d.device_id!=='dev_id_wifi');
   const previous=choice._list?.[choice.value]?.device_id||selectedId;
   choice._list=found;
   choice.replaceChildren(...found.map((d,i)=>{const o=node('option','',d.name);o.value=i;return o;}));
   if(!found.length){choice.append(node('option','','No USB phones found'));choice.disabled=true;}
   else{choice.disabled=false;choice.value=Math.max(0,found.findIndex(d=>d.device_id===previous));}
  };
  fill(state.preview||{});
  const scan=action('Find USB phones','Find USB phones','undo',async()=>{
   scan.disabled=true;error.hidden=true;
   try{
    const v=await api('phone_discovery');fill(v);
    if(choice.disabled)throw Error('No USB phone found. Check the cable, trust the computer on your phone, then try again.');
   }catch(e){error.textContent=e.message||e;error.hidden=false;}
   finally{scan.disabled=false;}
  });
  usb.append(field('USB device',choice),scan);
  const main=node('button','commit','Connect');main.type='submit';
  const disconnect=button('Disconnect','Disconnect DroidCam',()=>connect(false));
  disconnect.hidden=!source||settings.activated===false;
  let method=[2,3].includes(settings.cur_dev_type)?'usb':'wifi';
  function mode(v){
   method=v;wifi.hidden=v!=='wifi';usb.hidden=!wifi.hidden;ip.disabled=port.disabled=wifi.hidden;
   for(const b of modes.children)b.setAttribute('aria-pressed',String(b.dataset.mode===method));
   help.textContent=v==='wifi'?'Open DroidCam on the same Wi-Fi network. Enter the IP address and port shown in the app.':'Connect the phone with a data cable. Unlock it, open DroidCam, then find the phone below.';
   error.hidden=true;
  }
  for(const [id,name] of [['wifi','Wi-Fi'],['usb','USB']]){
   const b=button(name,name,()=>mode(id));b.dataset.mode=id;modes.append(b);
  }
  mode(method);
  const footer=node('div','control-row');
  footer.append(disconnect,node('span','spacer'),main);error.setAttribute('role','alert');
  wrap.append(status,modes,help,wifi,usb,node('p','muted','Connect switches the camera in '+current().name+'.'),error,footer);
  async function connect(activate){
   if(main.disabled)return;
   error.hidden=true;
   let address=ip.value.trim(),socket=Number(port.value);
   if(activate&&method==='wifi'){
    try{const url=new URL(address.includes('://')?address:'http://'+address);
     if(url.port&&Number(url.port)>0)socket=Number(url.port);
     address=url.hostname.replace(/^\[|\]$/g,'');ip.value=address;port.value=socket;
    }catch{}
    if(!/^(?:\d{1,3}\.){3}\d{1,3}$/.test(address)&&!address.includes(':')){
     error.textContent='Enter the phone’s IP address from DroidCam.';error.hidden=false;ip.focus();return;
    }
   }
   const usbId=choice._list?.[choice.value]?.device_id;
   if(activate&&method==='usb'&&!usbId){error.textContent='Find and select a USB phone first.';error.hidden=false;return;}
   if(activate&&(state.streaming||state.studio.recording?.active)&&main.dataset.confirm!=='yes'){
    main.dataset.confirm='yes';main.textContent='Switch on air';error.textContent='An output is active. Connecting changes the program camera.';error.hidden=false;return;
   }
   main.disabled=scan.disabled=disconnect.disabled=true;main.dataset.confirm='';main.textContent=activate?'Connecting…':'Disconnecting…';
   try{
    if(activate){
     await api('tool',{tool:'obs_connect_droidcam',arguments:{wifi_ip:address||'127.0.0.1',wifi_port:socket||4747,mode:method,usb_device:method==='usb'?usbId:undefined,activate:true}});
     if(method==='wifi'&&!panels.mode){
      state.settings.appearance.phoneHost=address;state.settings.appearance.phonePort=socket;saveSettings();
     }
    }else await api('phone_disconnect');
    phoneRequested=activate;disconnect.hidden=!activate;
    await fullRefresh();panels.refresh();phoneSignal(state.preview);
   }catch(e){error.textContent=e.message||String(e);error.hidden=false;}
   finally{main.disabled=scan.disabled=disconnect.disabled=false;main.textContent=phoneRequested?'Reconnect':'Connect';}
  }
  wrap.onsubmit=e=>{e.preventDefault();connect(true);};
  modal('DroidCam',wrap,{width:440,home:'#headerInputs'});phoneSignal(state.preview);if(method==='wifi')ip.focus();else scan.focus();
 }
 function cameraSettings(s,edit,form){
  const {section,field,select,flag}=roomTools;
  const settings=edit.current,commit=edit.commit;
  const group=section('Camera'),options=node('div'),advanced=section('Capture');
  const device=settings.video_device_id;
  const camera=camList().find(c=>c.device_id===device);
  const deviceTitle=camera?.name||String(device||s.name).split(':')[0];
  const d=node('div','camera-identity');d.append(node('strong','',deviceTitle),
   roomTools.action('Switch','Compare cameras','grid',()=>{if(panels.mode)panels.post('devices');else view(true);},'quiet'));
  group.append(d,options);
  let req=0;
  const fpsName=n=>Number(n)===-1?'Match output':Number(n)===0?'Highest available':Number((10000000/Number(n)).toFixed(2))+' fps';
  async function build(){
   const index=++req;
   let data={};
   if(device&&state.preview?.obs_live){
    try{data=await api('camera_options',{device_id:device,resolution:settings.resolution||''});}catch{}
   }
   if(index!==req)return;
   options.replaceChildren();advanced.replaceChildren(node('h3','','Capture'));
   const res=settings.resolution||settings.last_resolution||'1920x1080';
   const sizes=Array.from(new Set([res,...(data.resolutions||[]).map(v=>v.device_id)])).filter(v=>/^\d+x\d+$/i.test(v));
   const auto=Number(settings.res_type||0)===0;
   const resolution=select('Resolution',[['auto','Device default'],...sizes.map(v=>[v,v.replace(/x/i,' × ')])],
    auto?'auto':res,v=>{
     commit(v==='auto'?{res_type:0}:{res_type:1,resolution:v,frame_interval:-1});
     return build();
    });
   const fps=settings.frame_interval??-1;
   const frameChoices=Array.from(new Set([fps,-1,0,...(data.rates||[]).map(v=>v.value)])).filter(v=>v>=-1);
   const frames=select('Frame rate',auto?[['auto','Device default']]:frameChoices.map(v=>[v,fpsName(v)]),auto?'auto':fps,v=>commit({frame_interval:Number(v)}));
   frames.disabled=auto;
   options.append(field('Resolution',resolution),field('Frame rate',frames));
   if(data.audio_modes?.length){
    const choices=data.audio_modes.map(v=>[v.value,v.name]);
    advanced.append(field('Camera audio',select('Camera audio',choices,settings.audio_output_mode??0,v=>commit({audio_output_mode:Number(v)}))));
   }
   if(data.audio_devices?.length){
    const choices=[['','Camera default'],...data.audio_devices.map((v,i)=>[i+1,v.name])];
    const current=settings.use_custom_audio_device?data.audio_devices.findIndex(d=>d.device_id===settings.audio_device_id)+1:0;
    advanced.append(field('Audio device',select('Audio device',choices,current||'',v=>{
     if(!v)commit({use_custom_audio_device:false});
     else commit({use_custom_audio_device:true,audio_device_id:data.audio_devices[Number(v)-1].device_id});
    })));
   }
   advanced.append(field('Hardware decoding',flag(settings.hw_decode,v=>commit({hw_decode:v}))),
    field('Release when hidden',flag(settings.deactivate_when_not_showing,v=>commit({deactivate_when_not_showing:v})),'Free the camera for other apps.'));
   if(!data.resolutions?.length)options.append(node('small','muted','Showing saved camera settings.'));
  }
  form.append(group,advanced);build();
 }
 function install(){
  const {action,icon}=roomTools;
  $('multiview').prepend(icon('grid'));
  $('multiview').onclick=()=>view(!opened);
  $('multiPop').append(panels.popButton('devices','Open multiview in a separate window'));
  $('multiRefresh').append(icon('undo'));
  $('multiRefresh').onclick=guarded(async e=>{const b=e.currentTarget;await rescan(b);if(!lastWallStatus)await renderWall(true);});
  $('wallPrev').onclick=()=>{page--;renderWall();};$('wallNext').onclick=()=>{page++;renderWall();};
  $('showGrid').onclick=()=>spotlight(-1);$('multiPhone').onclick=()=>phone();
  $('multiClose').onclick=()=>view(false);
  navigator.mediaDevices?.addEventListener?.('devicechange',()=>{
   clearTimeout(lastNotice);lastNotice=setTimeout(()=>refresh(true),600);
  });
  document.addEventListener('visibilitychange',()=>{
   if(document.hidden){endWall();stopMic();}
   else if(opened)refresh(true).then(()=>renderWall(true));
  });
  addEventListener('pagehide',()=>{endWall();stopMic();});
  document.addEventListener('keydown',e=>{
   if(e.defaultPrevented||!mounted()||e.key!=='Escape'||!$('modalBackdrop').hidden||openAt.isOpen()||!$('askMenu').hidden||panels.front())return;
   if(focus>=0)spotlight(-1);else if(!panels.mode)view(false);else return;
   e.preventDefault();
  },true);
 }
 return {install,refresh,tick,isHeld,heldCamera,monitorHeld,connect,connectNext,connectNote,remember,view,choose,phone,mics:openMics,deviceOption,cameraSettings,stopMic,route,
  dialogClosed:()=>{if(!mounted()&&micDialog?.isConnected)stopMic();micDialog=null;phoneStatus=null;},
  cameras:camList,microphones:allMics,displays:()=>inventory.display_monitors||[],here:()=>opened,room:()=>{if(state.room!=='inputs'&&opened&&!panels.mode)view(false);}};
})();
