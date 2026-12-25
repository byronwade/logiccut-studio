'use strict';
// The header and every shortcut use one broadcast preflight. The program
// signal is independent of the clip or camera tests open on the desktop.
const liveDesk=(()=>{
 let active=[],since=0,tabState=false,statsValue={},ending=null,ticket=0,busy=false,signature='',lastConfig='',lastTools='',counting=false,returnTo=null,starting=null,heldKey='';
 let cancelEdit,rig,preview,detail,formatControl,frameControl,save,providers,routes,formToggle,stageStrip,airReason;
 const presets=[
  ['YouTube','YouTube','rtmps://a.rtmps.youtube.com:443/live2'],
  ['Twitch','Twitch','rtmps://ingest.global-contribute.live-video.net:443/app'],
  ['Kick','Kick','rtmps://fa723fc1b171.global-contribute.live-video.net:443/app'],
  ['Twitch · West','Twitch','rtmps://usw20.contribute.live-video.net/app/'],
  ['Twitch · East','Twitch','rtmps://use10.contribute.live-video.net/app/'],
  ['Twitch · Europe','Twitch','rtmps://euw30.contribute.live-video.net/app/'],
  ['Twitch · Asia','Twitch','rtmps://apn20.contribute.live-video.net/app/'],
  ['Custom','','']
 ];
 const status=()=>state.studio?.studio?.status||{},enabled=()=> (state.destinations||[]).filter(d=>d.enabled),
       names=ids=>ids.map(id=>state.destinations?.find(d=>d.id===id)?.name||'Stream').join(' · ');
 function format(){
  const v=status().video;
  if(!v)return 'Program';
  const size=v.output_height===2160?'4K':v.output_height+'p',fps=v.fps_num/v.fps_den;
  return size+' · '+Number(fps.toFixed(2))+' fps';
 }
 // 12:34, and 1:02:34 after an hour.
 function stamp(ms){
  const s=Math.max(0,Math.floor(ms/1000)),h=Math.floor(s/3600),two=n=>String(n).padStart(2,'0');
  return (h?h+':'+two(Math.floor(s/60)%60):Math.floor(s/60))+':'+two(s%60);
 }
 const output=id=>statsValue?.outputs?.['destination:'+id]||{};
 const connecting=()=>!!since&&Date.now()-since<4000;
 const enabledState=()=>enabled().map(d=>[d.id,d.name,d.server_url,d.key_present,d.revision]);
 function metrics(id){
  const v=output(id);
  const unit=Number.isFinite(v.rtt_ms)?'ping '+v.rtt_ms+' ms':'';
  const kb=Number.isFinite(v.bitrate_kbps)?Math.round(v.bitrate_kbps)+' kbps':'';
  return [v.reconnecting?'Trying again':v.active===false?connecting()?'Connecting':'Nothing is sent':v.backpressure?'Too slow':v.active?'Sending':status().simulated?'Test':'Connecting',kb,
    v.dropped_frames>0?v.dropped_frames+' frames lost':'',unit].filter(Boolean).join(' · ');
 }
 function summary(){
  const wrap=node('div','stream-summary');
  for(const id of active){
   const line=node('div','stream-line');
   line.dataset.streamId=id;line.append(node('b','',names([id])),node('span','muted',metrics(id)));wrap.append(line);
  }
  return wrap;
 }
 function reviewState(){
  const b=$('publishNow'),none=!active.length&&!enabled().length;
  b.disabled=none;
  b.title=none?(state.destinations?.length?'Turn on a destination first':'Add a destination first'):active.length?'':'Review before going live';
 }
 // The border around the window says that a stream is running. It must not say so while nothing is sent.
 let silentSince=0;
 function airBorder(isLive){
  const silent=isLive&&active.every(id=>output(id).reconnecting||output(id).active===false);
  if(!silent)silentSince=0;else silentSince||=Date.now();
  // A new stream needs a moment to connect.
  const say=!isLive?'':silent&&Date.now()-silentSince>4000?'lost':'live',root=document.documentElement;
  if((root.dataset.air||'')===say)return;
  if(say)root.dataset.air=say;else delete root.dataset.air;
 }
 // The places in the order of the list, the way a person would say them.
 function listed(ids){
  const all=(state.destinations||[]).filter(d=>ids.includes(d.id)).map(d=>d.name||'Stream');
  while(all.length<ids.length)all.push('Stream');
  return all.length<2?all.join(''):all.slice(0,-1).join(', ')+' and '+all.at(-1);
 }
 // ---- Is something wrong with the stream?
 // One look can be wrong. Trouble is said when it stays, and taken back when it stays away.
 const frames={},worse=['','weak','part','gone'];
 let said='',saidFor=[],since0=0,calm=0,hushed='';
 function remember(){
  const now=Date.now();
  for(const id of Object.keys(frames))if(!active.includes(id))delete frames[id];
  for(const id of active){
   const n=Number(output(id).dropped_frames)||0,list=frames[id]||=[];
   if(n<(list.at(-1)?.n||0))list.length=0;
   list.push({t:now,n});while(now-list[0].t>10000)list.shift();
  }
 }
 // More than two pictures of a hundred are lost on the way.
 function losing(id){
  const a=frames[id]?.[0],b=frames[id]?.at(-1),v=status().video,fps=v?v.fps_num/v.fps_den:30;
  return !!a&&b.t-a.t>=3000&&(b.n-a.n)/((b.t-a.t)/1000*fps)>.02;
 }
 function judge(){
  if(!active.length){said=hushed='';saidFor=[];since0=calm=0;return;}
  const now=Date.now(),down=active.filter(id=>output(id).reconnecting||output(id).active===false&&!connecting()),
   slow=active.filter(id=>!down.includes(id)&&(output(id).backpressure||losing(id))),kind=!down.length?slow.length?'weak':'':down.length===active.length?'gone':'part';
  if(!kind){
   since0=0;
   if(said&&now-(calm||=now)>=6000){
    const back=said==='weak'||panels.mode?'':listed(saidFor);
    said=hushed='';saidFor=[];if(back)toast('Live again on '+back+'.');
   }
   return;
  }
  calm=0;since0||=now;
  if(said||now-since0>=(kind==='weak'?5000:3000)){said=kind;saidFor=kind==='weak'?slow:down;}
 }
 // What viewers notice, and what helps. The numbers are in the menu of the sign.
 function signalWords(){
  const where=listed(saidFor),others=active.filter(id=>!saidFor.includes(id));
  if(said==='gone')return ['Viewers cannot see you','Nothing is reaching '+where+'. Studio keeps trying.'+(state.studio?.recording?.active?' Your recording goes on.':'')];
  if(said==='part')return ['Nothing is reaching '+where,'Studio keeps trying. '+listed(others)+(others.length>1?' are':' is')+' still live.'];
  return ['Weak signal','Viewers of '+where+' may see the picture stop. Pausing downloads and uploads here can help.'];
 }
 let signalCard,signalRecord,endCard,endKeep,endNowButton;
 function cards(){
  signalCard=node('section','air-card');signalCard.id='signalCard';signalCard.hidden=true;signalCard.setAttribute('aria-label','Connection');
  const title=node('b'),line=node('p'),buttons=node('div','air-buttons');title.id='airTitle';line.id='airStatus';line.setAttribute('role','status');
  signalRecord=button('Record','Record while the stream is away',()=>pressRecord());
  buttons.append(button('Details','Show each place',()=>places()),signalRecord,button('Hide','Hide this message',()=>{hushed=said;drawSignal();}));
  signalCard.append(title,line,buttons);
  endCard=node('section','air-card');endCard.id='endCard';endCard.hidden=true;endCard.setAttribute('role','group');endCard.setAttribute('aria-label','Ending the stream');
  const count=node('strong'),words=node('div'),head=node('b','','Ending the stream'),where=node('p'),row=node('div','air-buttons'),spoken=node('p','sr-only');
  count.id='endValue';count.setAttribute('aria-hidden','true');where.id='endWhere';spoken.id='endSpoken';spoken.setAttribute('role','alert');words.append(head,where);
  endKeep=button('Keep streaming','Keep streaming',()=>keep());endNowButton=button('End now','End the stream now',()=>endNow());endNowButton.className='end-now';
  row.append(endKeep,endNowButton);endCard.append(spoken,count,words,row);
  document.body.append(signalCard,endCard);addEventListener('resize',putCards);
 }
 // Below what they belong to, right edges in line. In a window of its own there is no such button.
 function putCards(){
  for(const [card,at] of [[endCard,$('goLive')],[signalCard,stageStrip]]){
   if(card.hidden)continue;
   const r=at.getBoundingClientRect(),there=r.width>0,right=there?innerWidth-r.right:12;
   card.style.top=(there?Math.round(r.bottom+8):12)+'px';card.style.right=Math.max(12,Math.min(right,innerWidth-card.offsetWidth-12))+'px';
  }
 }
 function drawSignal(){
  const show=!!said&&!ending&&worse.indexOf(said)>worse.indexOf(hushed)&&document.documentElement.dataset.window!=='audience',was=signalCard.hidden;
  signalCard.classList.toggle('trouble',show);
  if(show){
   const [title,line]=signalWords();setText('airTitle',title);setText('airStatus',line);
   signalRecord.hidden=said!=='gone'||!!state.studio?.recording?.active||!!panels.mode;
  }else setText('airStatus','');
  signalCard.hidden=!show;if(show&&was)putCards();
 }
 function telemetry(){
  const isLive=active.length>0,top=$('goLive'),label=isLive?'End stream':'Go live';
  judge();airBorder(isLive);
  setText('streamButton',label);setText('publishNow',isLive?'End stream':'Review stream');reviewState();
  setText('goLiveWord',ending?ending.stopping?'Ending…':'Ending in '+ending.left:label);
  if(top.getAttribute('aria-label')!==label){top.setAttribute('aria-label',label);top.title=label;}
  top.classList.toggle('on',isLive);top.disabled=!!ending?.stopping;
  stageStrip.hidden=!isLive;
  if(isLive){
   const time=since?stamp(Date.now()-since):'',names=listed(active);
   // Three pieces. In a narrow window only the middle one stays.
   const words=said?['',said==='weak'?'Weak':'Lost',' signal']:connecting()&&active.some(id=>output(id).active===false)?['','Starting','']:[status().simulated?'Test ':'Live ',time,''];
   [...stageStrip.lastChild.children].forEach((e,i)=>{if(e.textContent!==words[i])e.textContent=words[i];});
   if((stageStrip.dataset.say||'')!==said)stageStrip.dataset.say=said;
   const hint=(status().simulated?'Test stream to ':'Live on ')+names;
   if(stageStrip.title!==hint){stageStrip.title=hint;stageStrip.setAttribute('aria-label',hint+'. Show details');}
  }
  drawSignal();setText('programStageLabel',isLive?'Live':'Showing');
  for(const row of document.querySelectorAll('[data-stream-id]')){
   const id=row.dataset.streamId,line=active.includes(id)?metrics(id):'Offline';
   if(row.lastElementChild.textContent!==line)row.lastElementChild.textContent=line;
  }
  $('encoderTelemetry').hidden=!isLive;
  setText('encoderTelemetry',isLive?active.map(id=>names([id])+' · '+metrics(id)).join('\n'):format());
 }
 function redraw(){
  if(!routes)return;
  const ds=state.destinations||[],problem=state.destinationIssue;
  const next=JSON.stringify([ds,active,problem]);
  if(signature===next)return;
  signature=next;routes.replaceChildren();
  if(problem){
   formToggle.hidden=true;$('destinationForm').hidden=true;$('testStream').hidden=true;
   setText('vaultSummary','Changes paused');
   routes.append(node('p','muted',problem.message),roomTools.action('Review files','Review protected files','props',()=>settingsPage.open('files')));
   return;
  }
  for(const d of ds){
   const row=node('div','destination-line'),group=node('div'),on=active.includes(d.id);
   const check=roomTools.flag(d.enabled,async enabled=>{
    check.disabled=true;
    try{await update({...d,stream_key:'',enabled});}
    catch(e){check.checked=!enabled;throw e;}
    finally{check.disabled=on;}
   });
   check.setAttribute('aria-label','Enable '+d.name);check.disabled=on;
   group.append(node('b','',d.name),node('small','muted',on?metrics(d.id):(d.key_present?'Key saved':'Key needed')+' · '+d.server_url.split('/')[2]));
   if(on)group.dataset.streamId=d.id;
   const edit=roomTools.action('','Edit '+d.name,'props',()=>editDestination(d));
   const remove=roomTools.action('','Remove '+d.name,'remove',()=>{
    const box=node('div','simple-form');
    const del=button('Remove destination','Remove destination',async()=>{await perform('destination_remove',{id:d.id});editDestination();closeModal();});
    del.className='danger-commit';
    box.append(node('p','muted','Remove '+d.name+' and its saved stream key from this studio?'),del);
    modal('Remove destination',box);
   });
   edit.disabled=remove.disabled=on;
   row.append(check,group,edit,remove);decorate(row,'destination',d.name,d.id);routes.append(row);
  }
  if(enabled().length&&enabled().every(d=>d.key_present))airReason.hidden=true;
  formToggle.hidden=!ds.length;
  if(!ds.length)$('destinationForm').hidden=false;
  $('testStream').hidden=!ds.length;
  cancelEdit.hidden=!ds.length;
  setText('vaultSummary',ds.length?enabled().length+' of '+ds.length+' enabled':'No destinations yet');
 }
 function destinations(value={}){
  const was=active.length;
  state.destinations=value.targets||[];state.destinationIssue=value.unavailable||null;active=value.active||[];
  state.streaming=!!active.length;
  if(!active.length&&ending&&!ending.stopping)stopCount();
  if(!active.length){since=0;statsValue={};}
  else if(!was||value.started_ms)since=Number(value.started_ms)||Date.now();
  redraw();telemetry();syncConfig();
 }
 async function perform(op,data={}){
  try{destinations(await api(op,data));}
  catch(e){destinations(await api('destinations'));if(state.destinationIssue)await studioSafety.refreshHealth();throw e;}
  finally{panels.refresh();}
 }
 const update=args=>perform('destination_save',args);
 function editDestination(d=null){
  if(state.destinationIssue)return settingsPage.open('files');
  $('destinationId').value=d?.id||'';
  $('destinationName').value=d?.name||'';
  $('destinationUrl').value=d?.server_url||'';
  providers.value=String(d?Math.max(0,presets.findIndex(row=>row[2]===d.server_url)):-1);
  if(d&&!presets.some(row=>row[2]===d.server_url))providers.value=String(presets.length-1);
  const field=$('streamKey');field.value='';field.type='password';
  field.placeholder=d?.key_present?'Leave blank to keep the saved key':'Paste key';
  setText('showStreamKey','Show');$('showStreamKey').setAttribute('aria-pressed','false');
  save.textContent=d?'Save changes':'Save destination';
  $('destinationForm').hidden=false;
  if(d)$('destinationName').focus();
 }
 function addService(name){
  const n=presets.findIndex(([service])=>service===name);
  if(n<0)return;
  editDestination();providers.value=String(n);providers.dispatchEvent(new Event('change'));
 }
 function streamForm(){
  const el=$('streamingPanel'),form=$('destinationForm');
  routes=$('destinations');
  el.hidden=false;el.classList.remove('inspector-body');
  const header=el.querySelector('h3');
  formToggle=roomTools.action('Add','Add destination','add',()=>{editDestination();providers.focus();});
  const connect=roomTools.action('Channels','Account connections and live chat',channelDesk.icon,()=>channelDesk.open());
  header.replaceChildren(node('span','','Destinations'),connect,formToggle);
  // Says why Go live came here. A toast would cover the key.
  airReason=node('p','source-error');airReason.id='airReason';airReason.setAttribute('role','alert');airReason.hidden=true;
  routes.before(airReason);
  providers=roomTools.select('Platform',[['-1','Choose platform'],...presets.map(([name],i)=>[String(i),name])],'-1',v=>{
   if(v==='-1')return;
   const [,name,url]=presets[Number(v)];
   $('destinationName').value=name;$('destinationUrl').value=url;
   if(!url)$('destinationName').focus();else $('streamKey').focus();
  });
  providers.id='streamService';form.prepend(providers);
  $('destinationName').maxLength=90;$('destinationUrl').maxLength=512;$('streamKey').maxLength=2048;
  save=form.querySelector('.commit');
  const buttons=node('div','dialog-actions');cancelEdit=button('Cancel','Cancel destination changes',()=>{editDestination();form.hidden=!!state.destinations?.length;});
  buttons.append(cancelEdit,save);
  const issue=node('p','source-error');issue.setAttribute('role','alert');issue.hidden=true;
  const reject=text=>{issue.textContent=text;issue.hidden=!text;};
  form.addEventListener('input',()=>reject(''));form.append(node('p','muted','Paste the key from your channel’s live dashboard. It stays in the local Windows vault.'),issue,buttons);
  // The message appears beside the button. A toast would cover it.
  form.onsubmit=async e=>{
   e.preventDefault();
   if(save.disabled)return;
   reject('');
   try{await saveDestination();}catch(error){reject(error.message||String(error));}
  };
  const saveDestination=async()=>{
   const data={id:$('destinationId').value,name:$('destinationName').value.trim(),server_url:$('destinationUrl').value.trim(),stream_key:$('streamKey').value.trim()};
   const current=state.destinations?.find(d=>d.id===data.id);
   data.enabled=current?.enabled??true;
   if(!data.stream_key&&(!current?.key_present||data.server_url!==current.server_url)){
    $('streamKey').focus();throw Error(current?.key_present?'Enter a new key for a changed server.':'Enter the key from your streaming service.');
   }
   save.disabled=true;
   try{await update(data);editDestination();form.hidden=true;toast('Destination saved');}
   finally{save.disabled=false;}
  };
  bind('showStreamKey',()=>{
   const i=$('streamKey'),reveal=i.type==='password';
   i.type=reveal?'text':'password';setText('showStreamKey',reveal?'Hide':'Show');$('showStreamKey').setAttribute('aria-pressed',String(reveal));
  });
  bind('testStream',async()=>{
   const b=$('testStream');b.disabled=true;setText('streamTestResult','Checking server connections…');
   try{
    const result=await api('destination_test');
    setText('streamTestResult',result.map(r=>names([r.id])+' · '+(r.reachable?'Reachable'+(r.connect_ms!=null?' in '+r.connect_ms+' ms':''):'Unreachable')).join('\n')+'\nTCP connection only. No keys or video sent.');
   }catch(e){setText('streamTestResult','Unable to check the servers.');throw e;}
   finally{b.disabled=false;}
  });
  const links=node('div','stream-actions');
  links.append($('testStream'),$('streamTestResult'));
  el.append(links);
  const main=node('div','stream-main');
  main.append(header,routes,form,links);
  el.prepend(main);
  const more=node('details','control-group');more.append(node('summary','','Encoder settings'));
  const section=roomTools.section('Program quality');
  const build=(label,control)=>{
   const old=el.querySelector('label[for="'+control.id+'"]');old?.remove();
   more.append(roomTools.field(label,control));
  };
  build('Hardware',$('encoder'));build('Video · kbps',$('bitrate'));build('Preset',$('encoderPreset'));build('Keyframe · s',$('keyframeSeconds'));
  el.querySelector(':scope > h3')?.remove();
  formatControl=roomTools.select('Resolution',[[720,'720p · HD'],[1080,'1080p · Full HD'],[1440,'1440p · QHD'],[2160,'4K · UHD']],1080,()=>configure(true));
  frameControl=roomTools.select('Frame rate',[24,25,30,50,60].map(n=>[n,n+' fps']),30,()=>configure(true));
  const container=roomTools.select('Recording format',[['mkv','MKV'],['hybrid_mp4','Hybrid MP4'],['mp4','MP4'],['mov','MOV']],'mkv',()=>configure(false,'recordFormat'));
  container.id='recordFormat';
  formatControl.id='liveResolution';frameControl.id='liveFps';
  section.append(roomTools.field('Resolution',formatControl),roomTools.field('Frame rate',frameControl),roomTools.field('Recording',container),more,$('encoderStatus'),$('encoderTelemetry'));
  detail=node('div','stream-detail');detail.append(section);
  el.append(detail);
  for(const id of ['encoder','bitrate','encoderPreset','keyframeSeconds']){
   $(id).onchange=guarded(()=>configure(false,id));
  }
  $('encoderPreset').maxLength=40;
  $('streamHome').append(el);
  if(native)detail.append(panels.popButton('outputs','Move stream settings to a separate window'));
 }
 function syncConfig(){
  const {video:v,encoder:e,virtual_cam,replay_buffer}=status();
  if(!e||!v||busy)return;
  const locked=!!(state.streaming||state.studio?.recording?.active||state.studio?.recording?.finalize_pending||virtual_cam?.active||replay_buffer?.active);
  const key=JSON.stringify([v,e,locked]);if(key===lastConfig)return;
  lastConfig=key;
  for(const [control,value,label] of [[formatControl,v.output_height,v.output_width+' × '+v.output_height],[frameControl,v.fps_num/v.fps_den,Number((v.fps_num/v.fps_den).toFixed(3))+' fps'],[$('encoder'),e.encoder_id,e.encoder_id]]){
   if(![...control.options].some(x=>x.value===String(value)))control.add(new Option(label,String(value)));
   control.value=String(value);
  }
  $('recordFormat').value=status().recording_container||'mkv';
  for(const [id,key] of [['bitrate','bitrate_kbps'],['encoderPreset','preset'],['keyframeSeconds','keyframe_seconds']])$(id).value=e[key];
  for(const input of detail.querySelectorAll('select,input'))input.disabled=locked;
  setText('encoderStatus',locked?'Stop active outputs before changing quality.':'');
 }
 async function configure(video,id){
  if(busy)return;
  const {video:v,encoder:e}=status();busy=true;
  try{
   const config={...(video?v:e)};
   if(video){
    const h=Number(formatControl.value),fps=Number(frameControl.value);
    if(h!==v.output_height){config.output_height=h;config.output_width=Math.round(h*16/9);}
    if(fps!==v.fps_num/v.fps_den){config.fps_num=fps;config.fps_den=1;}
   }else{
    if(!$(id).reportValidity())return;
    const encoder_id=$('encoder').value;
    const preset=id==='encoder'?({obs_x264:'veryfast',amd_amf_h264:'quality'})[encoder_id]||'p5':$('encoderPreset').value.trim();
    Object.assign(config,{encoder_id,preset,container:$('recordFormat').value,bitrate_kbps:Number($('bitrate').value),rate_control:'CBR',keyframe_seconds:Number($('keyframeSeconds').value)});
   }
   for(const input of detail.querySelectorAll('select,input'))input.disabled=true;
   await tool(video?'obs_configure_video':'obs_configure_encoder',{config});panels.refresh();
   toast(video?'Program quality updated':'Encoder updated');
  }finally{busy=false;lastConfig='';syncConfig();telemetry();}
 }
 function tab(stream){
  if(state.room!=='deliver')return;
  if(stream&&panels.current()==='outputs')panels.hide(false);
  tabState=!!stream;
  $('deliveryDesk').hidden=tabState;
  document.querySelector('[data-view=deliver] .export-controls').hidden=tabState;
  $('streamSetup').hidden=!tabState;
  $('deliveryDestinations').hidden=!tabState;
  $('deliveryLibrary').hidden=tabState;
  $('outputFileTab').setAttribute('aria-pressed',String(!tabState));
  $('deliverDestinations').setAttribute('aria-pressed',String(tabState));
  $('showQueue').hidden=tabState;
  document.documentElement.classList.toggle('stream-page',tabState);
  if(tabState){$('deliverEdit').hidden=true;$('outputVideo')?.pause();redraw();}
  else timeline.outputChanged();
 }
 function room(){
  if(state.room==='deliver')tab(false);
  else document.documentElement.classList.remove('stream-page');
  if(state.room!=='deliver'||!tabState)$('deliveryDestinations').hidden=true;
 }
 function outputs(){
  if(panels.mode&&panels.mode!=='outputs')return panels.post('go-to',{room:'deliver',stream:true});
  if(panels.has('outputs'))return panels.detach('outputs');
  if(panels.current()==='outputs')return panels.bring();
  panels.utility('outputs','Streaming',$('streamingPanel'),{},()=>$('streamHome').append($('streamingPanel')));
 }
 function cancel(){
  if(panels.mode)return panels.post('cancel-live');
  if(!counting)return;
  const what=counting;++ticket;counting=false;
  $('countdown').hidden=true;setText('countSpoken','');tellWindows();
  $('cancelLive').blur();
  // The key that cancelled is still down. Focus returns once it is released.
  if(!heldKey)leaveCountdown();
  toast(what==='record'?'Not recording.':'You are not live.');
 }
 // The microphone key works until the last moment. What it changes needs no new review. Anything else does.
 let checked=[],micBusy=null,micLine=null;
 const look=free=>JSON.stringify([enabledState(),format(),state.studio?.active_scene,appAudio.routingStamp(free)]);
 // The same as before, or quieter. mics: a microphone may also have been turned on, by the person's own key.
 function fine(before,after,mics=false){
  const a=JSON.parse(before),b=JSON.parse(after),rest=v=>JSON.stringify([v.slice(0,3),v[3][1],v[3][0].map(([id,,tracks])=>[id,tracks])]);
  const mic=id=>appAudio.sources().find(m=>m.id===id)?.kind==='audio_input';
  return rest(a)===rest(b)&&a[3][0].every(([id,muted],i)=>{const now=b[3][0][i][1];return now===muted||now===true||mics&&mic(id);});
 }
 function countMic(){
  if(panels.mode)return panels.post('mic-key');
  micBusy=(micBusy||Promise.resolve()).then(async()=>{
   const before=look(),rest=look(true);
   await guarded(studioSidebar.pressMic)(true);
   if(checked.some(v=>fine(v,before))&&look(true)===rest)checked.push(look());
  });
  return micBusy;
 }
 // Other windows show the countdown too. Their scene buttons would otherwise
 // still change the picture that is about to go out.
 function countdownState(){
  return $('countdown').hidden?null:{word:$('countWord').textContent,targets:$('countTargets').textContent,format:$('countFormat').textContent,value:$('countValue').textContent,locked:$('cancelLive').disabled};
 }
 // Focus reads the destinations out. This line speaks the time left, but not
 // every second of a long count.
 function count(value){
  if($('countSpoken').textContent&&$('countValue').textContent===String(value))return;
  setText('countValue',value);
  const n=Number(value);
  if(n>0&&($('countSpoken').textContent===''||n===5||n<=3))
   setText('countSpoken',$('countSpoken').textContent===''?$('countWord').textContent+' '+n+' seconds. Press Escape to cancel.':String(n));
 }
 function tellWindows(){if(!panels.mode)panels.post('countdown',{state:countdownState()},'*');}
 function mirror(value){
  $('countdown').hidden=!value;
  if(!value){setText('countSpoken','');return $('cancelLive').blur();}
  setText('countWord',value.word);setText('countTargets',value.targets);setText('countFormat',value.format);count(value.value);
  $('cancelLive').disabled=value.locked;$('cancelLive').focus();
 }
 // Return a keyboard user to where they started. After a mouse press, leave
 // Space free for the room.
 function leaveCountdown(){
  $('cancelLive').blur();
  if(returnTo?.isConnected)returnTo.focus();
  returnTo=null;
 }
 function goTo(room,stream=false){
  if(panels.mode)return panels.post('go-to',{room,stream});
  showRoom(room);if(stream)tab(true);
 }
 async function launch(expected,seconds){
  if(projectDesk.leaving())throw Error('Studio is closing. The broadcast did not start.');
  closeModal();
  returnTo=document.activeElement===document.body?null:document.activeElement;
  // Hold the keyboard from the first moment, before anything is awaited.
  const id=++ticket;counting='live';checked=[expected];micBusy=null;
  const screen=$('countdown');
  screen.setAttribute('aria-label','Going live');setText('countWord','Going live in');setText('countTargets',listed(enabled().map(d=>d.id)));
  setText('countFormat',format()+'  ·  '+(state.studio?.active_scene||'Program'));
  setText('countSpoken','');screen.hidden=false;if(seconds)count(seconds);else setText('countValue','…');$('cancelLive').disabled=false;$('cancelLive').focus();tellWindows();
  try{
   await layerMotion.stop();
   if(ticket!==id)return;
   for(let s=seconds;s>0;s--){
    count(s);tellWindows();await new Promise(done=>setTimeout(done,1000));
    if(ticket!==id)return;
   }
   await micBusy;await fullRefresh();
   const updated=await api('destinations');
   await micBusy;
   if(ticket!==id)return;
   destinations(updated);
   const now=look();
   if(state.streaming||!checked.some(v=>fine(v,now)))throw Error('The program, mix or destinations changed. Review them again before going live.');
   if(projectDesk.leaving())throw Error('Studio is closing. The broadcast did not start.');
   counting=false;$('cancelLive').disabled=true;setText('countValue','…');tellWindows();
   // Closing waits for this request, then sees the stream that it started.
   starting=perform('destination_start',{expected:enabled().map(d=>({id:d.id,revision:d.revision||''}))});
   await starting;
   if(!panels.mode)showRoom('live');
  }finally{
   starting=null;
   if(ticket===id){counting=false;screen.hidden=true;setText('countSpoken','');tellWindows();leaveCountdown();}
  }
 }
 // Time to get ready before a recording. True: go on.
 async function ready(){
  const seconds=panels.mode?0:settingsPage.countdown('record');
  if(!seconds)return true;
  if(counting)return false;
  returnTo=document.activeElement===document.body?null:document.activeElement;
  const id=++ticket,screen=$('countdown');counting='record';checked=[look()];micBusy=null;
  screen.setAttribute('aria-label','Recording');setText('countWord','Recording in');setText('countTargets',state.studio?.active_scene||'');setText('countFormat',format());
  setText('countSpoken','');screen.hidden=false;$('cancelLive').disabled=false;count(seconds);$('cancelLive').focus();tellWindows();
  for(let s=seconds;s>0;s--){
   count(s);tellWindows();await new Promise(done=>setTimeout(done,1000));
   if(ticket!==id)return false;
  }
  counting=false;screen.hidden=true;setText('countSpoken','');tellWindows();leaveCountdown();
  return true;
 }
 // ---- Ending: one press, a few seconds to change your mind, and everything else keeps working. Viewers still see it all.
 function drawEnd(v){
  const was=endCard.hidden;endCard.hidden=!v;
  if(!v){setText('endSpoken','');return;}
  setText('endValue',v.stopping?'…':v.left);setText('endWhere',v.where);
  endKeep.disabled=endNowButton.disabled=!!v.stopping;
  if(was){setText('endSpoken','The stream ends in '+v.left+' seconds.');putCards();}
 }
 function showEnd(){
  const v=ending&&{left:ending.left,stopping:ending.stopping,where:ending.where};
  drawEnd(v);telemetry();if(!panels.mode)panels.post('ending',{state:v},'*');
 }
 function stopCount(){
  clearTimeout(ending?.timer);const inside=endCard.contains(document.activeElement);
  ending=null;showEnd();if(inside)$('goLive').focus();
 }
 function end(){
  if(panels.mode)return panels.post('live-review');
  if(!active.length||ending)return;
  const seconds=settingsPage.countdown('end'),keys=document.activeElement===$('goLive');
  if(!seconds)return ask();
  const until=performance.now()+seconds*1000;
  ending={left:seconds,where:listed(active),stopping:false,timer:0};showEnd();
  // Reached with a key: the way back is under the same finger. The mouse leaves the keyboard to the show.
  if(keys)endKeep.focus();
  const step=()=>{
   if(!ending||ending.stopping)return;
   const left=Math.ceil((until-performance.now())/1000);
   if(left<=0)return guarded(endNow)();
   if(left!==ending.left){ending.left=left;showEnd();}
   ending.timer=setTimeout(step,Math.max(20,until-performance.now()-(left-1)*1000));
  };
  step();
 }
 function keep(){
  if(panels.mode)return panels.post('keep-live');
  if(ending&&!ending.stopping)stopCount();
 }
 async function endNow(){
  if(panels.mode)return panels.post('end-now');
  if(ending?.stopping)return;
  clearTimeout(ending?.timer);ending={left:0,where:listed(active),timer:0,...ending,stopping:true};showEnd();
  const time=since?stamp(Date.now()-since):'';
  try{
   await perform('destination_stop');
   toast('Stream ended'+(time?' after '+time:'')+'.'+(state.studio?.recording?.active?' Still recording.':''));
  }finally{stopCount();}
 }
 // Without a countdown, and when the assistant was told to end it, a person confirms.
 function ask(){
  const form=node('div','simple-form air-review'),stop=button('End stream','End stream everywhere',async()=>{
   stop.disabled=true;try{await perform('destination_stop');closeModal();toast('Stream ended');}finally{stop.disabled=false;}
  }),buttons=node('div','dialog-actions');
  stop.className='danger-commit';buttons.append(button('Keep streaming','Keep streaming',closeModal),stop);
  form.append(node('p','muted','Viewers of '+listed(active)+' will see that it is over.'),buttons);modal('End the stream?',form);
 }
 const press=()=>state.streaming?end():preflight();
 async function preflight(){
  if(!$('countdown').hidden)return;
  if(panels.mode)return panels.post('live-review');
  if(projectDesk.leaving())return;
  destinations(await api('destinations'));
  const form=node('div','simple-form air-review');
  const route=button('Where to stream','Where to stream',()=>{closeModal();goTo('deliver',true);});
  if(state.streaming)return ask();
  const ds=enabled();
  if(!ds.length||ds.some(d=>!d.key_present)){
   goTo('deliver',true);
   airReason.textContent=!ds.length?'Add or enable a destination to go live.':'Enter a stream key for each enabled destination.';
   const form=$('destinationForm');
   if(form.hidden)routes.before(airReason);else form.prepend(airReason);
   airReason.hidden=false;
   return;
  }
  const reviewed=look();
  const quality=node('div','air-program');
  quality.append(node('strong','',state.studio.active_scene||'Program'),node('span','muted',format()));
  form.append(quality,node('p','muted',status().simulated?'Test session. No media will be sent.':'Anyone with access to these channels may see and hear your program.'));
  for(const d of ds){
   const target=node('div','air-line');
   target.append(roomTools.icon('ok'),node('b','',d.name));target.title=d.server_url.split('/')[2];form.append(target);
  }
  const kick=ds.some(d=>d.server_url.includes('fa723fc1b171.global-contribute.live-video.net'));
  if(kick){
   const v=status().video,e=status().encoder;
   if(v?.output_height>1080||v?.fps_num/v?.fps_den>60||e?.bitrate_kbps>8000)
    form.append(node('p','signal-note','Kick supports up to 1080p at 60 fps and 8,000 kbps. Adjust Program quality before going live.'));
   if(ds.length>1)form.append(node('p','muted','Kick Partners can check multistream settings in their channel dashboard.'));
  }
  if(ds.some(d=>d.server_url.startsWith('rtmp://')))form.append(node('p','signal-note','One or more servers use unencrypted RTMP. Use RTMPS when available.'));
  appAudio.preflight(form);
  const voice=node('p','signal-note'),picture=node('p','signal-note');form.append(voice);
  // One line, one button. A button that leads to another window closes this question, "Turn on" stays in it.
  // It is asked for again with every refresh. The same button stays, or a press that is under way would be lost.
  const line=(p,text,gap)=>{
   const says=[text,gap?.word,gap?.id].join('|');if(p.dataset.says===says)return;
   p.dataset.says=says;p.textContent=text;
   if(gap?.word)p.append(button(gap.word,gap.word,()=>{if(!gap.on)closeModal();return gap.run();}));
  };
  micLine=()=>{
   const all=studioSidebar.micsHere(),on=all.filter(appAudio.audible);voice.hidden=on.some(m=>m.audio.tracks.includes(1));
   line(voice,!all.length?'There is no microphone in this scene.':on.length?'Your microphone is only recorded. Viewers do not hear it.':'Your microphone is off.',
    on.length?{word:'Microphone settings',id:on[0].id,run:()=>roomTools.properties(on[0],studioSidebar.homeOf(on[0].id))}:gaps.microphone());
  };
  micLine();
  const empty=gaps.picture();
  if(empty){line(picture,'Viewers would see an empty picture.',empty);form.append(picture);}
  else if(!status().simulated&&!state.preview?.has_non_black_frame)form.append(node('p','signal-note','There is no picture yet.'));
  const delay=roomTools.select('Countdown',settingsPage.counts,settingsPage.countdown('live'),v=>settingsPage.countdown('live',v));
  const buttons=node('div','dialog-actions'),go=button('Go live','Go live',async()=>{
   await studioSidebar.micSettled();
   if(!fine(reviewed,look(),true)){toast('Something changed. Look at it again.');return preflight();}
   return launch(look(),Number(delay.value));
  });
  go.id='startCountdown';go.className='commit';
  buttons.append(route,go);form.append(roomTools.field('Countdown',delay),buttons);modal('Ready to go live?',form);
 }
 function mountLive(){
  $('liveScenes').setAttribute('aria-label','Switch scene');
  telemetry();
 }
 // In Studio, More is a menu at its own button with only what is not on the screen already.
 // Its own window has no other buttons, so there it is the whole desk.
 function controls(){
  if(!panels.mode){if(state.room!=='live')showRoom('live');return more();}
  if(panels.current()==='live')return;
  rig=node('div','stream-controls');lastTools='';updateControls();
  panels.utility('live','Live controls',rig,{},()=>{rig=null;});
 }
 let usualGuides='thirds';
 function more(){
  const camera=!!status().virtual_cam?.active,look=state.settings.appearance,guides=look.guides||'off',before=streamer.breakActive()?'':director.before(),keys=state.settings.shortcuts;
  appMenu.open($('liveMore'),[
   ...(before?[{text:'Back to '+before,key:'Alt+0',run:()=>director.go(before)},null]:[]),
   {text:'Preview first',key:keys.studio,checked:state.studio?.studio?.transitions?.studio_mode===true,run:toggleStudio},
   {text:'Instant replay',checked:!!state.replay,run:()=>$('replayButton').click()},
   {text:'Virtual camera',checked:camera,run:async()=>{await tool(camera?'obs_stop_virtual_cam':'obs_start_virtual_cam');await refreshStudio();toast(camera?'The virtual camera is off':'Other apps can use your picture as a camera now');}},
   {text:'Guides',checked:guides!=='off',run:()=>{if(guides!=='off')usualGuides=guides;look.guides=guides==='off'?usualGuides:'off';updateGuides();saveSettings();}},
   {text:'Mixer',checked:streamer.mixerOpen(),run:streamer.toggleMixer},null,
   ...(native?[{text:'Separate feeds',run:()=>isolatedDesk.open()}]:[]),
   {text:'Add a character',run:()=>streamer.voice()},null,
   {text:'Choose buttons',run:streamer.customize},
   {text:'Keys for other apps',run:()=>settingsPage.open('shortcuts','apps-on')},
   ...(native?[{text:panels.has('live')?'Show its own window':'Open in its own window',run:()=>panels.detach('live')}]:[])
  ],'More','above');
 }
 // Where the stream goes, one line for each place, at the names in the top bar.
 function places(){
  appMenu.open(stageStrip,[...active.map(id=>({heading:listed([id]),detail:metrics(id)})),null,
   {text:'Where to stream',run:outputs},{text:'End stream',danger:true,run:end}],'Where the stream goes');
 }
 function updateControls(){
  if(!rig)return;
  const s=status(),rec=state.studio?.recording?.active,retry=state.studio?.recording?.finalize_pending;
  const key=JSON.stringify([active,rec,retry,state.replay,s.virtual_cam?.active,state.studio?.studio?.transitions?.studio_mode,state.studio?.active_scene,state.studio?.scenes?.map(s=>s.name),format()]);
  if(lastTools===key)return;lastTools=key;
  const actions=node('div','quick-tools');
  function add(label,icon,run,pressed){
   const b=roomTools.action(label,label,icon,run);actions.append(b);
   if(pressed!==undefined)b.setAttribute('aria-pressed',String(pressed));return b;
  }
  if(!panels.mode||panels.mode==='live'){
   add(state.streaming?'End stream':'Go live','scene',press).dataset.outputControl='';
   add('Where to stream','props',outputs);
   add(retry?'Retry Stop':rec?'Stop recording':'Record','camera',e=>panels.mode?panels.post('toggle-record'):pressRecord(e)).dataset.outputControl='';
   add('Mark this moment','mark',async()=>{
    await api('recording_marker',{label:'Highlight'});toast('Highlight added');
   }).disabled=!rec||!!retry;
   add('Instant replay','undo',()=>$('replayButton').click(),!!state.replay);
   add('Save replay','copy',()=>$('saveReplay').click()).disabled=!state.replay;
   const on=!!s.virtual_cam?.active;
   add('Virtual camera','camera',async()=>{await tool(on?'obs_stop_virtual_cam':'obs_start_virtual_cam');panels.refresh();},on);
   add('Preview first','cut',async()=>{await toggleStudio();panels.refresh();},!!state.studio?.studio?.transitions?.studio_mode);
  }
  const scenes=roomTools.section('Scenes');
  for(const scene of state.studio?.scenes||[]){
   const b=roomTools.action(scene.name,'Switch to '+scene.name,'layers',async()=>{await switchScene(scene.name);panels.refresh();});
   b.setAttribute('aria-pressed',String(scene.name===state.studio?.active_scene));scenes.append(b);
  }
  const consoleButton=button('Show in Studio','Show in Studio',()=>goTo('live'));
  rig.replaceChildren(node('p','muted',format()),summary(),actions,scenes,consoleButton);
 }
 function tick(p){
  const rec=p?.recording||{};
  const b=$('recordQuick'),text=rec.finalize_pending?'Retry Stop':rec.active?'Stop recording':'Record';
  b.classList.toggle('needs-retry',!!rec.finalize_pending);
  b.classList.toggle('on',!!rec.active);b.title=text;b.setAttribute('aria-label',text);
  b.querySelector('b').textContent=rec.finalize_pending?'Retry Stop':rec.active?'Stop '+stamp(Date.now()-(Date.parse(rec.started_utc)||Date.now())):'Record';
  if(p?.studio?.status?.replay_buffer){
   state.replay=!!p.studio.status.replay_buffer.active;
   $('saveReplay').hidden=!state.replay;$('replayButton').hidden=state.replay;
  }
  if(native&&!panels.mode)isolatedDesk.tick(p);
  if(active.length)telemetry();syncConfig();updateControls();
 }
 function stats(v){statsValue=v;remember();telemetry();}
 function install(){
  stageStrip=node('button','air-sign');stageStrip.type='button';stageStrip.hidden=true;stageStrip.onclick=guarded(places);stageStrip.append(node('i'),node('span'));stageStrip.lastChild.append(node('em'),node('b'),node('em'));cards();
  const names=node('div');names.id='airNames';names.append(stageStrip);$('airSlot').before(names);
  streamForm();
  bind('deliverDestinations',()=>tab(true));bind('outputFileTab',()=>tab(false));
  bind('goLive',press);bind('cancelLive',cancel);bind('recordQuick',pressRecord);bind('liveMore',controls);
  bind('liveFromOutput',()=>showRoom('live'));
  window.addEventListener('keydown',e=>{
   if(!endCard.hidden&&!endKeep.disabled&&e.key==='Escape'&&!e.repeat&&$('countdown').hidden&&$('modalBackdrop').hidden&&$('askMenu').hidden&&!openAt.isOpen()&&!e.target.closest?.('input,textarea,[contenteditable=true]')){
    e.preventDefault();e.stopImmediatePropagation();return keep();
   }
   if($('countdown').hidden&&!(heldKey&&heldKey===e.code&&e.repeat))return;
   if(studioSidebar.micKey(e,countMic))return;
   e.preventDefault();e.stopImmediatePropagation();
   if($('countdown').hidden||e.repeat||!['Escape','Enter',' '].includes(e.key))return;
   if(!panels.mode&&counting)heldKey=e.code;
   cancel();
  },true);
  const released=e=>{
   if(!heldKey||e.type==='keyup'&&e.code!==heldKey)return;
   heldKey='';
   if(e.type==='keyup')e.preventDefault();
   if($('countdown').hidden)leaveCountdown();
  };
  window.addEventListener('keyup',released,true);window.addEventListener('blur',released);
 }
 return {sending:id=>active.includes(id),cancel,countMic,micChanged:()=>{micLine?.();voiceBack();},countdownState,mirror,mirrorEnd:v=>document.documentElement.dataset.window==='audience'||drawEnd(v),press,ready,keep,endNow,counting:()=>counting,starting:()=>starting,addService,controls,destinations,format,install,mountLive,outputs,preflight,room,stats,tab,tick,isStream:()=>state.room==='deliver'&&tabState};
})();
