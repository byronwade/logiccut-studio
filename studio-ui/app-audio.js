'use strict';
// Each Windows app is one OBS loopback source, reused between scenes. The
// studio mix does not control playback in the caller's headphones.
const appAudio=(()=>{
 const callIcon='M5 18v-2C3 13 3 10 6 5l4-1m4 0 4 1c3 5 3 8 1 11v2l-4-2M5 18l4-2m-2-2q5 3 10 0M9 10h.1M15 10h.1';
 const levelIcon='M4 10v4m4-8v12m4-15v18m4-14v10m4-7v4';
 const muteIcon='M3 3l18 18M4 9H2v6h5l5 4v-5m0-5V5L9 7m7 1q3 1 2 5m0-9q5 3 4 11';
 const app=s=>s?.kind==='application_audio'||s?.kind?.custom==='wasapi_process_output_capture';
 const exe=s=>s?.settings?.window?.split?.(':')?.at(-1)?.toLowerCase()||'';
 const discord=s=>/^discord(?:ptb|canary|development)?\.exe$/.test(exe(s));
 const sources=()=>state.studio?.studio?.audio_sources||[];
 const src=id=>sources().find(s=>s.id===id);
 const currentScene=s=>state.studio.scenes.find(a=>a.id===s?.id);
 const callSources=()=>sources().filter(s=>app(s)&&discord(s));
 const linked=(s,id)=>!!s?.items?.some(i=>i.source.id===id);
 const owners=id=>state.studio.scenes.filter(s=>linked(s,id));
 const audible=s=>!s.audio.muted&&s.audio.tracks.length>0;
 const risk=()=>sources().filter(s=>s.kind==='audio_output'&&audible(s));
 const extraCalls=()=>sources().filter(s=>!app(s)&&discord(s)&&s.settings?.capture_audio===true&&audible(s));
 const isOut=()=>state.streaming||!!state.studio?.recording?.active||state.replay;
 const bus=s=>s.audio.tracks.find(t=>t>1)||(discord(s)?4:/music|spotify/i.test(exe(s))?5:2);
 const route=s=>!audible(s)?'off':s.audio.tracks.includes(1)?(s.audio.tracks.length>1?'both':'mix'):'record';
 const label=s=>({off:'Muted',record:'Recording only',mix:'Program',both:'Program + separate'})[route(s)];
 const tracks=[[2,'2 · Apps'],[3,'3 · Microphones'],[4,'4 · Calls'],[5,'5 · Music'],[6,'6 · Spare']];
 const methods=[['off','Muted','No audio in the mix or recording'],['record','Recording only','On a separate track, out of Program'],['mix','Program','Stream and main recording mix'],['both','Program + separate','Also keep an isolated recording track']];
 const action=(...args)=>roomTools.action(...args);
 let opened=null,draw,signature='',working=new Set();
 function preflight(form){
  const desktop=risk().length>0;
  const calls=callSources(),send=calls.filter(s=>s.audio.tracks.includes(1)&&audible(s));
  if(desktop)form.append(node('p','signal-note','Desktop audio can include calls, alerts and apps that you muted separately.'));
  if(extraCalls().length)form.append(node('p','signal-note','A Discord window also has audio capture enabled.'));
  if(send.length)form.append(node('p','signal-note','Discord audio is in the Program mix for '+[...new Set(send.flatMap(s=>owners(s.id).map(a=>a.name)))].slice(0,3).join(', ')+'.'));
  if(desktop||send.length||extraCalls().length)form.append(action('Review audio','Review audio before broadcast',levelIcon,()=>{closeModal();send.length?open(send[0]):showRoom('audio');}));
 }
 // free: without whether a microphone is on.
 function routingStamp(free){
  return [sources().filter(s=>app(s)||s.kind==='audio_input'||s.kind==='audio_output'||s.settings?.capture_audio===true)
   .map(s=>[s.id,free&&s.kind==='audio_input'?null:s.audio.muted,s.audio.tracks]).sort((a,b)=>String(a[0]).localeCompare(b[0])),
   state.studio.scenes.map(s=>[s.id,s.items.filter(i=>app(i.source)||i.source.kind==='audio_output').map(i=>i.source.id)])];
 }
 async function sync(){
  await fullRefresh();await mixer.draw(true);panels.refresh();
  if(state.room==='design')await sceneDesk.reconcile();
  if(opened&&draw)draw();
 }
 // How often somebody asked for silence. Whoever turns things on looks at it before each step.
 let hushed=0;
 const hush=()=>{hushed++;return studioSidebar.remember();};
 async function mute(group='discord'){
  if(group==='mic'||group==='all')hush();
  if(group==='all')soundboard.hush();
  try{
   const result=await api('silence_capture',{group});
   const what={mic:result.muted>1?'All microphones':'Microphone',all:'Everything',discord:'Discord and PC sound',desktop:'PC sound'}[group]||'Sound';
   toast(result.muted?what+' muted':'Already muted');
  }finally{cancelSolo();await sync();}
 }
 async function mix(s,to,track=bus(s)){
  if(working.has(s.id)&&to!=='off')return;
  working.add(s.id);
  try{
   await api('app_audio_mix',{source:s.id,route:to,track,expected:s.audio});
   cancelSolo();
  }finally{working.delete(s.id);await sync();}
 }
 function confirm(title,text,yes,fn){
  const body=node('div','simple-form'),actions=node('div','dialog-actions');
  const ok=button(yes,yes,async()=>{ok.disabled=true;try{closeModal();await fn();}finally{ok.disabled=false;}});
  ok.className='commit';actions.append(button('Cancel','Cancel',closeModal),ok);
  body.append(node('p','muted',text),actions);modal(title,body);
 }
 async function choose(s,to,track){
  if(!s)return;
  if(to==='off')return discord(s)?mute():mix(s,to,track);
  const message=(to==='record'?s.name+' will be captured on recording track '+track+'.':s.name+' will be audible on the stream and main recording mix.')+
    (discord(s)?' Make sure everyone on the call agrees.':'')+' This applies wherever the source is used.';
  if((discord(s)||isOut())&&(route(s)!==to||bus(s)!==track)){
   confirm(to==='record'?'Record this audio?':'Send to Program?',message,to==='record'?'Record separately':'Send to Program',()=>mix(s,to,track));return;
  }
  await mix(s,to,track);
 }
 function catalog(scene=current(),wantCall=false){
  if(!scene)return roomTools.createScene();
  const wrap=node('div','device-dialog apps-picker'),head=node('div','device-heading'),list=node('div','device-list'),
    search=node('input'),notice=node('p','muted','Finding applications…');
  let result=[],simulated=false,loading=false;
  const everywhere=roomTools.flag(false,()=>show());
  search.type='search';search.placeholder='Find an app or game';search.setAttribute('aria-label','Find an app or game');
  const sceneLabel=node('div','muted');sceneLabel.textContent='Add to '+scene.name;
  async function add(choice){
   const existing=sources().find(s=>app(s)&&exe(s)===choice.id),active=existing&&audible(existing);
   const perform=async()=>{
    const result=await api('app_audio_add',{scene:scene.id,id:choice.id,every_scene:everywhere.checked,confirm_active:!!active});
    closeModal();await sync();open(result.id,currentScene(scene));
   };
   if(active)confirm('Link active audio?',existing.name+' is already audible. Its routing is shared across scenes.','Link audio',perform);
   else await perform();
  }
  function show(){
   list.replaceChildren();
   const q=search.value.trim().toLowerCase();
   for(const choice of result.filter(s=>(s.name+' '+s.id).toLowerCase().includes(q))){
    const existing=sources().find(s=>app(s)&&exe(s)===choice.id);
    const connected=existing&&linked(currentScene(scene),existing.id)&&!everywhere.checked;
    const row=button('',(connected?'Manage ':'Add ')+choice.name,async()=>{
     if(connected){closeModal();open(existing.id,currentScene(scene));return;}
     row.disabled=true;try{await add(choice);}finally{row.disabled=false;}
    });
    row.className='app-option';
    const text=node('span','source-option-text');
    text.append(node('strong','',choice.name),node('small','',existing?label(existing):choice.call?'Call audio and sounds':choice.exe));
    row.append(roomTools.icon(choice.call?callIcon:levelIcon),text,node('span','spacer'),roomTools.icon(connected?'props':'add'));
    list.append(row);
   }
   if(!list.childElementCount)list.append(node('p','muted',q?'No match. Open the app and refresh.':'Open Discord, a game or a player, then refresh.'));
   const noDiscord=wantCall&&!result.some(s=>s.call);
   notice.textContent=simulated?'Test applications · no sound will be captured.':
    noDiscord?'Open the Discord desktop app and refresh. App audio works on Windows 10 version 2004 and newer.':
    'Each app starts muted. Captures all sounds from that app, including notifications.';
  }
  async function scan(){
   if(loading)return;loading=true;refresh.disabled=true;
   try{
    const data=await api('app_audio_list');if(!wrap.isConnected)return;
    result=data.apps.sort((a,b)=>Number(b.call)-Number(a.call)||a.name.localeCompare(b.name));simulated=data.simulated;show();
   }catch(e){list.replaceChildren();notice.textContent=e.message||e;}
   finally{refresh.disabled=loading=false;}
  }
  const refresh=action('Refresh','Refresh applications','undo',scan);
  search.oninput=show;head.append(search,refresh);
  wrap.append(head,roomTools.field('Add to all current scenes',everywhere,sceneLabel.textContent),list,notice);
  if(wantCall)wrap.append(button('Discord setup','Open Discord setup',()=>{closeModal();discordSetup();}));
  modal('App sound',wrap,{width:420,tall:420,home:'#deck [aria-label="Add app sound"]'});search.focus();return scan();
 }
 function duckField(s,target,group){
  const all=sources().filter(a=>a.kind==='audio_input');
  if(!all.length)return;
  const name='Voice priority';
  const existing=s.filters?.find(f=>f.name===name);
  const select=roomTools.select('Lower volume when talking',[['','Off'],...all.map(a=>[a.name,a.name])],existing?.settings?.sidechain_source||'',async(value)=>{
   if(!existing&&!value)return;
   const settings={sidechain_source:value,ratio:5,threshold:-28,attack_time:45,release_time:390,output_gain:0};
   try{await tool('obs_manage_filter',{scene:target.id,source:s.id,action:value?existing?'update':'add':'remove',name,kind:'compressor_filter',enabled:true,settings});}
   finally{await sync();}
  });
  group.append(roomTools.field('Lower when I speak',select,'Use this microphone to turn the app down during speech.'));
 }
 function routingKey(id){
  const s=src(id);return JSON.stringify([s?.audio,s?.filters,owners(id).map(s=>s.name),risk().length,extraCalls().length,state.replay,state.streaming,state.studio?.recording?.active]);
 }
 function open(input,scene=current()){
  const id=input?.id||input;
  if(!app(src(id)))return catalog(scene);
  let track=bus(src(id));
  const wrap=node('div','app-router');
  panels.utility('appmix',src(id).name+' audio',wrap,{id,scene:scene?.id},()=>{opened=null;draw=null;signature='';});
  opened=id;
  const render=()=>{
   if(!wrap.isConnected)return;
   const s=src(id);
   if(!s){if(rightColumn.following())rightColumn.settle();else panels.hide();return;}
   const own=owners(id),target=own.find(a=>a.id===scene?.id)||own[0],call=discord(s);
   signature=routingKey(id);
   const top=node('div','router-head');
   const level=node('meter');level.max=0;level.min=-72;level.value=-72;level.dataset.streamMeter=id;
   level.setAttribute('aria-label',s.name+' level');
   const k=route(s);if(s.audio.tracks.some(n=>n>1))track=bus(s);top.append(roomTools.icon(call?callIcon:levelIcon),node('strong','',label(s)),level);
   const title=node('h3','','Where should this play?');
   const notes=node('p','muted',own.length<2?target?.name||'No scene':own.length+' linked scenes · one mix');
   const list=node('div','route-list');
   const conflict=risk().length>0;
   for(const [key,hint,details] of methods){
    const row=button('',hint,()=>choose(s,key,track),k===key);row.className='route-choice';
    const info=node('span','source-option-text');
    info.append(node('strong','',hint),node('small','muted',details));
    row.disabled=key!=='off'&&conflict;
    row.append(info,node('span','spacer'));if(k===key)row.append(roomTools.icon('ok'));
    list.append(row);
   }
   const advanced=roomTools.section('Sound');
   const channel=roomTools.select('Separate track',tracks,track,next=>{
    if(k==='both'||k==='record')return choose(s,k,Number(next)).finally(()=>{channel.value=String(track);});
    track=Number(next);
   });
   const volume=node('input'),value=node('output','mono');
   volume.type='range';volume.min=-60;volume.max=12;volume.step=.5;volume.value=s.audio.volume_db;volume.setAttribute('aria-label','Application volume');
   const row=node('div','app-gain');
   let queue=null,busy=false,delay;
   const send=async()=>{
    clearTimeout(delay);if(busy)return;busy=true;
    try{while(queue!==null){const gain_db=queue;queue=null;await patchMic(s,{gain_db});}}
    finally{busy=false;}
   };
   volume.oninput=()=>{
    value.textContent=Number(volume.value).toFixed(1)+' dB';queue=+volume.value;clearTimeout(delay);delay=setTimeout(guarded(send),24);
   };
   volume.onchange=guarded(send);
   value.textContent=Number(volume.value).toFixed(1)+' dB';
   row.append(volume,value);
   advanced.append(row,roomTools.field('Separate track',channel),roomTools.field('Sync offset · ms',
    roomTools.number(s.audio.sync_offset_ms,-950,20000,v=>patchMic(s,{sync_offset_ms:v}))));
   if(target)duckField(s,target,advanced);
   wrap.replaceChildren(top,notes);
   if(conflict||call&&extraCalls().length){
    const warning=node('div','mix-warning');
    warning.append(node('p','','A second capture can still carry this app, even when muted.'),
     button('Mute duplicate routes','Mute duplicate audio routes',()=>mute(call?'discord':'desktop')));
    wrap.append(warning);
   }
   wrap.append(title,list,advanced);
   if(call){
    wrap.append(node('small','muted','This controls Studio’s copy of Discord. You can still hear the call. Enable Streamer Mode in Discord to suppress notification sounds.'),
     action('Discord setup','Open Discord setup',callIcon,discordSetup));
   }
   wrap.append(button('Add another app','Add another application',()=>catalog(target||scene)));
  };
  draw=render;render();
 }
 function call(scene=current()){
  const all=callSources(),s=all.find(v=>linked(scene,v.id))||all[0];
  if(!s)return catalog(scene,true);
  if(!linked(scene,s.id))return catalog(scene,true);
  return open(s,scene);
 }
 function discordSetup(){
  if(panels.mode){panels.post('go-to',{room:'live'});return;}
  const root=node('div','discord-setup'),link=node('div','discord-intro');
  const scenes=callSources(),s=scenes.find(v=>linked(current(),v.id))||scenes[0];
  const app=roomTools.section('Call audio');
  link.append(roomTools.icon(callIcon),node('strong','',s?label(s):'Discord desktop'),node('span','spacer'),
   button(s?'Routing':'Add audio','Discord audio routing',()=>s?open(s):catalog(current(),true)));
  app.append(link,node('p','muted','Capture the desktop app as one stereo source. Use headphones and turn off Discord notifications before the show.'));
  if(risk().length||extraCalls().length)app.append(node('p','signal-note','Desktop or window audio may also carry private calls.'),button('Mute duplicate routes','Mute duplicate routes',async()=>{await mute();discordSetup();}));
  if(s){
   app.append(roomTools.field('In this scene',node('span','muted',linked(current(),s.id)?'Yes':'No')));
   if(owners(s.id).length!==state.studio.scenes.length)app.append(button('Use in more scenes','Use Discord in more scenes',()=>catalog(current(),true)));
   app.append(action('Mute call in Studio','Mute Discord and desktop capture',muteIcon,()=>mute()));
  }
  const camera=roomTools.section('Send picture to the call');
  const status=state.studio.studio.status,enabled=!!status.virtual_cam?.active;
  const send=async()=>{
   await tool(enabled?'obs_stop_virtual_cam':'obs_start_virtual_cam');
   await sync();discordSetup();
  };
  camera.append(node('p','muted','Select OBS Virtual Camera in Discord’s Voice & Video settings. Use your microphone there to avoid sending the call back to itself.'),
   action(enabled?'Stop virtual camera':'Start virtual camera','Share Program through the virtual camera','camera',()=>enabled?send():confirm('Enable virtual camera?','Other apps can use your Program picture, including any scene changes.','Enable camera',send)));
  const kit=roomTools.section('On screen');
  kit.append(node('p','muted','A voice badge reacts to the level of the whole call. It uses your label and keeps channel and member names private.'));
  const badge=action('Add voice badge','Add a voice badge for the call',levelIcon,()=>streamer.voice(current(),s?.name,'Squad'));
  badge.disabled=!s||!linked(current(),s.id);
  kit.append(badge,action('Add a guest','Invite a collaborator on the same network','layers',crewDesk.open));
  root.append(app,camera,kit,action('Announcements','Discord announcements',channelDesk.icon,()=>channelDesk.open('discord')));
  if(native){
   const docs=node('div','help-links');
   for(const [id,name] of [['discord-streamer','Streamer Mode'],['discord-overlay','Streamkit guide'],['discord','Open Discord']])
    docs.append(button(name,name,()=>native('studio_resource',{id})));
   root.append(docs);
  }
  panels.utility('discord','Discord',root);
 }
 function tick(p){
  if(opened&&draw&&document.activeElement?.closest('.app-router')==null&&routingKey(opened)!==signature)draw();
  if(!opened&&state.room!=='live')return;
  const nodes=document.querySelectorAll('[data-stream-meter]');
  if(!nodes.length)return;
  const map=new Map((p?.source_levels_db||[]).map(v=>[v.id,v]));
  for(const meter of nodes){
   const id=meter.dataset.streamMeter,r=map.get(id),v=r?.available&&audible(src(id)||{audio:{muted:true}})?r.smooth_db??r.db:-72;
   meter.value=Number.isFinite(v)?Math.max(-72,Math.min(v,0)):-72;
   meter.title=r?.available?(r.db?.toFixed?.(1)??'—')+' dBFS':'Waiting for audio';
   meter.classList.toggle('clipped',!!r?.clipping);
  }
 }
 function cancelSolo(){
  state.bulkSoloSaved=state.micSoloId=state.micSoloSaved=null;
  $('soloAll').setAttribute('aria-pressed','false');
 }
 function commands(add){
  add('Discord','Live',discordSetup,'call voice channels app chat friends');
  add('Mute Discord and desktop capture','Live',()=>mute(),'call privacy');
  add('Mute all capture audio','Live',()=>mute('all'),'panic silence');
 }
 return {hush,hushes:()=>hushed,cancelSolo,app,callIcon,levelIcon,muteIcon,discord,setup:discordSetup,call,callSources,sources,audible,route,label,linked,open,catalog,mute,mix,choose,tick,commands,preflight,routingStamp,risk,bus};
})();
