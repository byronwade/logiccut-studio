'use strict';
// Solo controls operate on the same scenes, pads and Program as the editor.
// No global shortcuts are registered until the operator enables them.
const streamer=(()=>{
 const padIcon='M3 3h7v7H3zM14 3h7v7h-7zM3 14h7v7H3zM14 14h7v7h-7z';
 const restIcon='M8 5v14M16 5v14',playIcon='M6 4v16l13-8z';
 const keyIcon='M2 5h20v14H2zM5 9h1m3 0h1m3 0h1m3 0h1M5 12h1m3 0h1m3 0h1m3 0h1M8 15h8';
 const maskIcon='M4 7q8-5 16 0v4q-2 10-8 10T4 11zM7 10l2 1m8-1-2 1m-5 4q2 2 4 0';
 const micIcon='M9 5a3 3 0 0 1 6 0v6a3 3 0 0 1-6 0zM5 10q0 8 7 8t7-8M12 18v4';
 const formats=[['mic','Microphone'],['discord','Discord'],['break','Break'],['record','Mark'],['pad','Sounds'],['avatar','Character'],['keys','Keys']];
 const shortcuts=[['break','Go to break','Ctrl+Shift+B'],['silence','Mute everything','Ctrl+Shift+F10'],
   ['mute-call','Mute Discord and PC sound','Ctrl+Shift+D'],['mute-mic','Mute microphones','Ctrl+Shift+M'],
   ['clip','Save replay','Ctrl+Shift+R'],['mark','Mark this moment','Ctrl+Shift+H'],['next','Next scene',''],
   ['back','Previous scene',''],['take','Show the next scene now',''],['pads-stop','Stop sounds','Ctrl+Shift+X'],
   ...Array.from({length:9},(_,i)=>['shot-'+(i+1),'Scene '+(i+1),'']),...Array.from({length:9},(_,i)=>['pad-'+(i+1),'Sound '+(i+1),''])];
 const initPads=()=>[['signal','Spark'],['clear','All clear'],['drop','Drop'],['button','Click']].map(([sound,name])=>({sound,name,db:-10})).concat(Array(5).fill(null));
 const sound=(action,args={})=>native('studio_sound',{action,args});
 const enabled=()=>state.room==='live'&&!panels.mode;
 const memory='logiccut.live.console.v1';
 const idOf=k=>$('solo-'+k);
 const byName=n=>state.studio?.scenes.find(s=>s.name===n);
 const present=(s,id)=>appAudio.linked(s,id);
 const action=(...a)=>roomTools.action(...a);
 const controls=()=>state.studio?.studio?.transitions||{};
 const picks=()=>studioSidebar.micsHere();
 const channels=()=>{
  const mics=picks(),voices=liveMics().filter(s=>s.kind==='audio_input'?mics.some(m=>m.id===s.id):present(current(),s.id)||s.kind==='audio_output');
  for(const i of current()?.items||[]){
   const s=i.source;
   if(i.transform.visible&&(s.kind==='media'||s.settings.capture_audio===true))voices.push({...s,muted:s.audio.muted});
  }
  return voices;
 };
 const off=()=>!$('countdown').hidden;
 const timeText=ms=>(ms/1000).toFixed(ms<1000?2:1)+' s';
 let rack,bar,streamKey='',mixerOpen=false,breakState=null,breaking=false;
 // What most people need. Someone who chose their own buttons in Settings gets exactly those.
 const usual=['break','record','pad'];
 let prefs={visible:[...usual],chosen:false,keys:Object.fromEntries(shortcuts.map(([n,,v])=>[n,v]))};
 let registered=false,pads=initPads(),cards=new Map(),epoch=0,cueLoader=[],playing=new Map(),padUI=null,editing=0;
 function serialize(){
  return {pads:pads.map(v=>v?{sound:v.sound||'',name:v.name,file:v.file||'',db:v.db}:null)};
 }
 function restore(data){
  epoch++;cueLoader=[];playing.clear();cards.clear();breakState=null;streamKey='';
  appAudio.cancelSolo();
  if(native)sound('clear').catch(toast);
  pads=initPads();
  if(Array.isArray(data?.pads)){
   pads=Array.from({length:9},(_,i)=>{
    const v=data.pads[i];
    if(!v||!v.sound&&!v.file)return null;
    return {file:typeof v.file==='string'?v.file:'',sound:typeof v.sound==='string'?v.sound:'',
     name:String(v.name||'Pad '+(i+1)).slice(0,36),db:Math.max(-50,Math.min(0,Number(v.db)||0))};
   });
  }
 }
 function savePrefs(){localStorage.setItem(memory,JSON.stringify(prefs));streamKey='';update();}
 async function prime(n){
  const v=pads[n];
  if(!native||!v)return null;
  if(v.id)return v;
  if(cueLoader[n])return cueLoader[n];
  const date=epoch;
  const job=(async()=>{
   try{
    const data=await sound('load',{slot:n,...(v.file?{file:v.file}:{sound:v.sound})});
    if(date!==epoch||pads[n]!==v)return null;
    Object.assign(v,data);v.error=false;padUI?.refresh();return v;
   }catch(e){v.error=String(e.message||e);padUI?.refresh();throw e;}
   finally{if(date===epoch)cueLoader[n]=null;}
  })();
  cueLoader[n]=job;return job;
 }
 function warm(){
  if(!native)return;
  pads.forEach((pad,n)=>{if(pad&&!pad.error&&!pad.id&&!cueLoader[n])prime(n).catch(()=>{});});
 }
 async function stop(){
  playing.clear();padUI?.refresh();
  if(native)await sound('stop');
 }
 async function fire(n){
  if(!native)throw Error('Open the Windows app to use sounds.');
  if(breakState||breaking)throw Error('Resume your show before playing sounds.');
  const pad=await prime(n);
  if(!pad||pad!==pads[n])return;
  if(breakState||breaking||off())return;
  const result=await sound('play',{slot:n,id:pad.id,db:pad.db});
  const until=performance.now()+pad.duration;
  playing.set(n,until);padUI?.refresh();
  setTimeout(()=>{if(playing.get(n)===until){playing.delete(n);padUI?.refresh();}},pad.duration+15);
  if(result.simulated)toast('Test cue · '+pad.name);
 }
 async function assign(n){
  if(!native)throw Error('Use the desktop app to choose a sound.');
  const same=projectDesk.stay(),path=await native('studio_choose_media',{videoOnly:false,imageOnly:false});if(!path)return;
  if(cueLoader[n])await cueLoader[n].catch(()=>{});
  same();const saved=pads[n];
  const temp={file:path,name:baseName(path).replace(/\.[^.]*$/,'').slice(0,36),db:-10};
  pads[n]=temp;editing=n;
  try{
   await prime(n);projectDesk.touch();padUI?.draw();
  }catch(e){if(pads[n]===temp)pads[n]=saved;padUI?.draw();throw e;}
 }
 function soundboard(){
  if(!native)return toast('Use sounds in the Windows app.');
  const body=node('div','cue-pads'),grid=node('div','pad-grid'),detail=node('section','pad-setting');
  const top=node('div','pad-head'),time=node('small','muted');
  const stopButton=action('Stop all','Stop all sounds','M6 6h12v12H6z',stop);
  top.append(time,stopButton);
  const refresh=()=>{
   if(!body.isConnected)return;
   time.textContent=playing.size?playing.size+' playing':'Program + track 6';
   stopButton.disabled=!playing.size;
   for(const [n,tile]of [...grid.children].entries()){
    const v=pads[n],button=tile.firstChild;
    tile.classList.toggle('running',playing.has(n));
    tile.classList.toggle('editing',n===editing);
    tile.querySelector('small').textContent=v?.error?'Relink':v?.duration?timeText(v.duration):v?'Load':'Add sound';
    button.title=v?.error||v?.name||'Add sound';button.disabled=!!v&&!!(breaking||breakState);
   }
  };
  const edit=n=>{
   editing=n;detail.replaceChildren();const v=pads[n];refresh();
   if(!v){detail.append(button('Choose a sound','Choose sound for pad '+(n+1),()=>assign(n)));return;}
   const name=node('input'),gain=node('input'),label=node('output','mono'),row=node('div','app-gain');
   name.value=v.name;name.maxLength=36;name.setAttribute('aria-label','Pad name');
   name.onchange=()=>{v.name=name.value.trim()||v.name;projectDesk.touch();draw();};
   gain.type='range';gain.min=-50;gain.max=0;gain.step=1;gain.value=v.db;gain.setAttribute('aria-label','Cue volume');
   gain.oninput=()=>{v.db=Number(gain.value);label.textContent=v.db+' dB';projectDesk.touch();};
   label.textContent=v.db+' dB';row.append(gain,label);
   const actions=node('div','pad-head'),stock=roomTools.select('Built-in sounds',[['','Built-in…'],...initPads().filter(Boolean).map(s=>[s.sound,s.name])],v.sound||'',async id=>{
    if(!id)return;if(cueLoader[n])await cueLoader[n].catch(()=>{});
    pads[n]=initPads().find(s=>s?.sound===id);projectDesk.touch();draw();await prime(n);
   });
   actions.append(stock,button('Replace','Replace sound',()=>assign(n)),button('Clear','Clear pad',()=>{pads[n]=null;projectDesk.touch();draw();}));
   detail.append(name,row,actions);
  };
  const draw=()=>{
   grid.replaceChildren();
   pads.forEach((v,n)=>{
    const tile=node('div','cue-tile'),b=button('',v?'Play '+v.name:'Add sound '+(n+1),()=>v?fire(n):assign(n));
    b.append(node('kbd','',String(n+1).padStart(2,'0')),node('strong','',v?.name||'+'),node('small','muted'));
    tile.append(b,action('','Edit sound '+(n+1),'M5 19l4-1L20 7l-3-3L6 15zM14 7l3 3',()=>edit(n)));
    tile.oncontextmenu=e=>{e.preventDefault();edit(n);};
    grid.append(tile);
   });
   edit(editing);
  };
  body.append(top,grid,detail,node('small','muted','Tap a pad to play to Program. A new tap restarts it. Choose local sounds up to 20 seconds.'));
  panels.utility('pads','Soundboard',body,{},()=>{padUI=null;});
  padUI={draw,refresh};draw();warm();
 }
 const voiceName='voice',clamp=(v,l,r)=>Math.max(l,Math.min(r,v));
 const esc=t=>String(t??'').replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&apos;'}[c]));
 function voiceMarkup(s,{a,ink,bg}){
  const q=clamp(Number(s.pulse)||0,0,5),h=7+q*8,y=148-Math.round(q*2.8),blink=!!s.blink;
  const name=esc(String(s.title||'').slice(0,35));
  const signal=s.badge==='label';
  const label='<span style="font-size:'+Math.round(Math.min(36*(s.size||100)/100,(signal?307:326)/Math.max(1,(s.title||'').length*.56)))+'px;line-height:1.18;font-weight:650;color:'+ink+'">'+name+'</span>';
  if(signal)return '<div style="height:100%;display:flex;justify-content:flex-start;align-items:center;gap:22px;padding:0 30px;background:'+bg+';border-radius:58px"><div style="height:60px;display:flex;gap:6px;align-items:center">'+
   [0,1,2,3,4].map((i)=>'<span style="display:block;background:'+a+';border-radius:5px;opacity:'+(q ? .95 : .48)+';width:8px;height:'+(7+q*(i===2?9:i%2?6:3))+'px"></span>').join('')+'</div>'+label+'</div>';
  const eyes=blink?'<path d="M112 134h30m64 0h30" stroke="'+ink+'" stroke-width="7" stroke-linecap="round"/>':
   '<g fill="'+ink+'"><ellipse cx="129" cy="132" rx="11" ry="'+(18+q)+'"/><ellipse cx="221" cy="132" rx="11" ry="'+(18+q)+'"/></g>';
  return '<div style="display:flex;height:100%;width:100%;align-items:center;justify-content:flex-end;flex-direction:column">'+
   '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 350 280" width="100%" height="79%">'+
   '<defs><linearGradient id="shell" x1=".18" y1="0" x2=".7" y2="1"><stop stop-color="#fff"/><stop stop-color="'+a+'" offset=".32"/><stop offset="1" stop-color="#423338"/></linearGradient>'+
   '<radialGradient id="face" cx=".3" cy=".2" r="1"><stop stop-color="#303343"/><stop offset="1" stop-color="#080910"/></radialGradient></defs>'+
   '<ellipse cx="175" cy="262" fill="#141017" opacity=".24" rx="'+(76-q*4)+'" ry="9"/>'+
   '<g transform="translate(0 '+(y-144)+') rotate('+(q-.5)+' 175 150)">'+
   '<path d="M175 69Q158 35 196 34" fill="none" stroke="'+ink+'" stroke-width="6"/><circle cx="201" cy="34" r="'+(8+q)+'" fill="'+a+'"/>'+
   '<rect x="38" y="106" width="274" height="77" rx="27" fill="url(#shell)"/>'+
   '<path d="M175 54C92 54 58 85 58 154C58 217 112 233 175 233S292 217 292 154C292 85 258 54 175 54Z" fill="url(#shell)"/>'+
   '<rect x="77" y="82" width="196" height="123" rx="58" fill="url(#face)" stroke="#fff" stroke-opacity=".35" stroke-width="3"/>'+eyes+
   '<rect x="'+(156-q)+'" y="'+(159-q*2)+'" rx="'+(h/2)+'" width="'+(38+q*2)+'" height="'+h+'" fill="'+a+'"/>'+
   '<path d="M90 89Q110 64 170 64" fill="none" stroke="#fff" stroke-width="5" opacity=".5" stroke-linecap="round"/></g></svg>'+
   (name?'<div style="max-width:98%;min-height:18%;padding:5px 20px;border-radius:48px;background:'+bg+';display:grid;place-items:center;margin-bottom:2%">'+label+'</div>':'')+'</div>';
 }
 function voiceFields(wrap,fields,s,change){
  const choices=[['','First active microphone'],...appAudio.sources().filter(a=>sourceType(a)==='audio'||a.kind==='media').map(a=>[a.name,a.name])];
  if(s.voiceSource&&!choices.some(([v])=>v===s.voiceSource))choices.push([s.voiceSource,s.voiceSource+' · Missing']);
  const select=roomTools.select('Voice source',choices,s.voiceSource||'',value=>change({voiceSource:value},'voiceSource'));
  fields.set('voiceSource',select);
  const style=roomTools.select('Appearance',[['orb','Orbit'],['label','Voice badge']],s.badge||'orb',badge=>change({badge,width:badge==='label'?456:380,height:badge==='label'?100:356}));
  fields.set('badge',style);
  const threshold=roomTools.number(s.voiceFloor??-45,-64,-12,voiceFloor=>change({voiceFloor},'voiceFloor'));
  fields.set('voiceFloor',threshold);
  wrap.append(roomTools.field('Voice source',select),roomTools.field('Appearance',style),roomTools.field('Reacts above · dB',threshold),
    node('small','muted','Only follows the level of an unmuted source. No camera or face tracking is needed.'));
 }
 async function voice(scene=current(),name='',title=''){
  const badge=title?'label':'orb',[w,h]=roomTools.frame();
  const settings=title?{width:456,height:100}:{width:380,height:356};
  return webGraphics.add(voiceName,scene,{...settings,badge,title:title||'Orbit',voiceSource:name,voiceFloor:-45,accent:'#8adbc4',opacity:90},
   {x:w*.16,y:h*(title ? .855 : .758)});
 }
 function voiceBinding(source){
  const s=state.studio.scenes.find(s=>s.items.some(i=>i.source.id===source.id)),name=source.settings.voiceSource;
  return s?.items.find(i=>i.transform.visible&&(name?i.source.name===name:i.source.kind==='audio_input'&&!i.source.audio.muted))?.source.id||'';
 }
 function react(p){
  if(!state.studio||panels.mode)return;
  const items=current()?.items||[];
  for(const i of items){
   if(!i.transform.visible||i.source.settings?.template!==voiceName||!webGraphics.is(i.source))continue;
   const {id,settings}=i.source;
   const source=settings.voiceSource?appAudio.sources().find(a=>a.name===settings.voiceSource):picks().find(appAudio.audible);
   const data=source&&p.source_levels_db?.find(v=>v.id===source.id);
   const floor=settings.voiceFloor??-45;
   const level=data?.available&&appAudio.audible(source)?(data.db??-96):-96;
   const pulse=clamp(Math.ceil((level-floor)/Math.max(3,(-10-floor)/5)),0,5);
   const blink=settings.badge!=='label'&&performance.now()%3900<192;
   const key=pulse+':'+blink;
   if(cards.get(id)===key)continue;cards.set(id,key);
   const motion={pulse,blink};
   if(!p.obs_live)webGraphics.paint({...i.source,settings:{...settings,...motion}},true).catch(()=>cards.delete(id));
  }
 }
 async function marker(){
  if(!state.studio.recording?.active)return toast('Start a recording to mark highlights.');
  await api('recording_marker',{label:'Highlight'});toast('Highlight saved');
 }
 const returnScene=()=>breakState&&byName(breakState.previous);
 async function goBreak(){
  if(breaking||breakState||projectDesk.loading())return;
  breaking=true;
  const sid=current().id,same=projectDesk.stay();
  try{
   const previous=current().name,mix=appAudio.sources().filter(s=>appAudio.audible(s)&&!['graphic','scene','image','color','text'].includes(sourceType(s))).map(s=>({id:s.id,name:s.name}));
   await stop();
   await appAudio.mute('all');same();
   // Reuse only a checked graphic scene with no other layers. The native
   // cut checks the scene again on the capture thread.
   let target=state.studio.scenes.find(s=>s.id!==sid&&s.items.length===1&&webGraphics.is(s.items[0].source)&&s.items[0].source.settings?.safetyCard===true&&s.items[0].transform.visible);
   if(!target){
    const name=workspaceUI.distinct('Be right back');
    await tool('obs_create_scene',{name});same();target=byName(name);
    await webGraphics.add('break',target,{title:'Be right back',subtitle:'',safetyCard:true},null,false);
   }
   same();await director.go(target.name,{action:'switch',expected:sid,transition:'cut',safe:true});
   breakState={previous,mix,id:target.id};streamKey='';toast('Break. Everything is muted.');
  }catch(e){toast('Check what viewers see. '+String(e.message||e));throw e;}
  finally{breaking=false;update();}
 }
 async function resume(){
  if(!breakState||breaking)return;
  const previous=returnScene(),saved=breakState;
  const root=node('div','simple-form'),buttons=node('div','dialog-actions'),ways=[];
  const review=saved.mix.filter(m=>appAudio.sources().some(s=>s.id===m.id&&s.name===m.name&&s.audio.muted));
  root.append(node('p','muted',previous?'Viewers will see '+previous.name+'.':'The scene from before the break is gone. Choose another one after this.'));
  // Cameras and windows have a sound switch, too. Name only what people really listen to.
  const heard=review.filter(m=>{const s=appAudio.sources().find(s=>s.id===m.id);return ['audio_input','audio_output','media'].includes(s.kind)||appAudio.app(s)||s.settings?.capture_audio===true;}).map(m=>m.name);
  if(heard.length)root.append(node('p','muted','On before the break: '+(heard.length>4?heard.slice(0,3).concat(heard.length-3+' more'):heard).join(', ')+'.'));
  // The button says what will happen to the sound.
  const way=(text,sound)=>{
   const b=button(text,text,async()=>{
    if(saved!==breakState)return;
    for(const x of ways)x.disabled=true;breaking=true;
    try{
     // Somebody can have turned a microphone on during the break. The button says muted, so it is muted before viewers are back.
     if(!sound&&review.length)await appAudio.mute('all');
     // Whoever mutes from here on wins, also while the scene changes.
     const n=appAudio.hushes(),hushed=()=>appAudio.hushes()!==n;
     if(previous)await director.go(previous.name,{action:'switch',transition:'cut',expected:saved.id,safeReturn:true});
     breakState=null;closeModal();
     if(sound){
      for(const m of review){
       if(hushed())break;
       const s=appAudio.sources().find(s=>s.id===m.id&&s.name===m.name);
       if(s?.audio.muted)await tool('obs_set_audio_mixer',{source:s.id,patch:{muted:false}});
      }
      if(hushed())await appAudio.mute('all');
      await fullRefresh();
     }
     toast((sound?hushed():review.length)?'You are back. The sound is still off.':'You are back'+(studioSidebar.micsHere().length?'. '+studioSidebar.micSays().replace(/\.$/,'')+'.':''));
    }finally{breaking=false;for(const x of ways)x.disabled=false;streamKey='';update();}
   });
   ways.push(b);return b;
  };
  buttons.append(button('Cancel','Cancel',closeModal),way(review.length?'Go back muted':'Go back',false));
  if(review.length)buttons.append(way('Go back with sound',true));
  ways.at(-1).className='commit';
  root.append(buttons);modal('End the break?',root);
 }
 function check(opts={}){
  if(breaking&&!opts.safe&&!opts.safeReturn||breakState&&!opts.safeReturn)throw Error('Come back from the break first.');
 }
 async function mic(onlyMute=false){
  const active=picks();
  if(onlyMute||active.some(appAudio.audible))return appAudio.mute('mic');
  if(active.length!==1)return deviceDesk.mics(current());
  await patchMic(active[0],{muted:false});await fullRefresh();
 }
 async function call(){
  const unmuted=appAudio.callSources().some(appAudio.audible);
  if(unmuted||appAudio.risk().length)return appAudio.mute();
  return appAudio.call();
 }
 async function dispatch(id){
  if(!state.studio||panels.mode||projectDesk.loading())return;
  if(id==='mute-call')return appAudio.mute();
  if(id==='mute-mic')return mic(true);
  if(id==='silence')return appAudio.mute('all');
  if(id==='pads-stop')return stop();
  if(off())return;
  if(id==='break')return goBreak();
  if(id==='clip')return state.replay?saveReplay():toast('Turn on Instant replay in Studio first.');
  if(id==='mark')return marker();
  if(id==='next')return director.jump(1);
  if(id==='back')return $('backShot').click();
  if(id==='take')return director.take();
  const n=Number(id.at(-1))-1;
  if(id.startsWith('shot-')&&director.ordered()[n])return director.go(director.ordered()[n].name);
  if(id.startsWith('pad-'))return fire(n);
 }
 async function register(on){
  registered=false;
  if(!native)return;
  const bindings=on?shortcuts.map(([action])=>({action,key:prefs.keys[action]})).filter(v=>v.key):[];
  if(on&&!bindings.length)throw Error('Set at least one shortcut first.');
  await native('studio_hotkeys',{bindings});registered=on;
 }
 const customize=()=>settingsPage.open('layout','live-buttons');
 // What Settings shows of this desk: the buttons under the picture, and the keys for other apps.
 const options={
  buttons:formats,shown:()=>formats.map(([id])=>id).filter(id=>prefs.visible.includes(id)),
  show(ids){prefs.visible=formats.map(([id])=>id).filter(id=>ids.includes(id));prefs.chosen=true;savePrefs();},
  // Back to the usual ones. Returns how to undo it.
  usual(){const {visible,chosen}=prefs;prefs.visible=[...usual];prefs.chosen=false;savePrefs();return ()=>{Object.assign(prefs,{visible,chosen});savePrefs();};},
  keys:()=>shortcuts.map(([id,name,base])=>({id,name,base,key:prefs.keys[id]||''})),key:id=>prefs.keys[id]||'',
  read(e){
   const k=e.code.replace(/^Digit|^Key/,'');
   if(!/^(?:[A-Z0-9]|F(?:[1-9]|1[013-9]|2[0-4]))$/.test(k)||(!e.ctrlKey&&!e.altKey)||e.metaKey||k==='F4'&&e.altKey)throw Error('Use Ctrl or Alt with a letter, a number or a function key.');
   return [e.ctrlKey&&'Ctrl',e.altKey&&'Alt',e.shiftKey&&'Shift',k].filter(Boolean).join('+');
  },
  on:()=>registered,
  async turn(on){try{await register(on);}catch(e){await register(false).catch(()=>{});throw e;}},
  // Another program can already own a key. Then the keys from before come back.
  async setKeys(change){
   const before=prefs.keys,was=registered;prefs.keys={...before,...change};
   if(was)try{await options.turn(true);}catch(e){prefs.keys=before;await register(true).catch(()=>{});throw e;}
   savePrefs();
  }
 };
 function showRack(items){
  const wrap=node('div','live-audio-list');
  for(const s of items){
   const b=button('','Mix '+s.name,()=>appAudio.app(s)?appAudio.open(s):roomTools.properties(s,studioSidebar.homeOf(s.id)||current()));b.className='live-channel-info';
   const meter=node('meter');meter.dataset.streamMeter=s.id;meter.min=-72;meter.max=0;meter.value=-72;meter.setAttribute('aria-label',s.name+' level');
   const name=node('strong','',s.name),route=node('small','muted',s.audio.muted?'Muted':s.audio.tracks.includes(1)?'':s.audio.tracks.length?'Recording only':'Off');
   b.append(name,route,meter);
   const row=node('div','live-channel');row.classList.toggle('muted',s.audio.muted);
   const turn=action('',(s.audio.muted?'Unmute ':'Mute ')+s.name,s.audio.muted?appAudio.muteIcon:appAudio.app(s)?appAudio.discord(s)?appAudio.callIcon:appAudio.levelIcon:micIcon,
    e=>pressMute(s,e));
   row.append(turn,b);wrap.append(row);
  }
  const head=node('div','live-audio-head');
  const plus=action('','Add sound','add',()=>appMenu.open(plus,[{text:'Microphone',run:()=>deviceDesk.mics(current())},{text:'App sound',run:()=>appAudio.catalog()}],'Add sound','above'));
  plus.setAttribute('aria-haspopup','menu');head.append(node('strong','','Sound'),node('span','spacer'),plus);
  if(!items.length){
   head.querySelectorAll('button').forEach(b=>b.hidden=true);
   const types=node('div','live-inputs');
   types.append(action('Microphone','Add a microphone',micIcon,()=>deviceDesk.mics(current())),action('App sound','Add app sound',appAudio.levelIcon,()=>appAudio.catalog()));
   wrap.append(types);
  }
  const word=mixerOpen?'Close mixer':'Open mixer',mix=action(word,word,appAudio.levelIcon,toggleMixer);
  const bottom=node('div','live-audio-end');
  bottom.append(mix,button('Mute all','Mute all capture audio',()=>appAudio.mute('all')));
  // A short window has no room for the lower row, so mute moves up here and
  // the mixer is in More.
  const quick=action('','Mute all capture audio',appAudio.muteIcon,()=>appAudio.mute('all'),'mute-all-short');
  head.append(quick);
  quick.disabled=bottom.lastChild.disabled=idOf('silence').disabled=!items.some(appAudio.audible)&&!playing.size&&!appAudio.sources().some(s=>appAudio.audible(s)&&sourceType(s)==='audio');
  // The list is made anew after each change. Whoever works with the keyboard stays where they were.
  const at=[...rack.querySelectorAll('button')].indexOf(document.activeElement);
  rack.replaceChildren(head,wrap,bottom);
  if(at>=0)[...rack.querySelectorAll('button')][at]?.focus({preventScroll:true});
 }
 function toggleMixer(){
  mixerOpen=!mixerOpen;streamKey='';
  if(mixerOpen&&state.settings.layout.bottom_open===false){state.settings.layout.bottom_open=true;applyLayout();saveSettings();}
  update();if(mixerOpen)requestAnimationFrame(()=>mixer.draw(true));
 }
 function update(){
  if(!enabled()||!state.studio||!rack)return;
  const items=channels(),dual=!!controls().studio_mode;
  const key=JSON.stringify([current()?.id,items.map(v=>[v.id,v.audio.muted,v.audio.tracks,v.name]),prefs.visible,state.replay,
   state.studio.recording?.active,breakState?.id,breaking,mixerOpen,playing.size,dual]);
  if(key===streamKey)return;streamKey=key;
  $('liveMixer').hidden=!mixerOpen;
  document.querySelector('[data-view=live]').classList.toggle('showing-mix',mixerOpen);
  showRack(items);
  const voice=picks(),unmuted=voice.some(appAudio.audible),calls=appAudio.callSources(),callActive=calls.some(appAudio.audible);
  const go=idOf('break');go.classList.toggle('on-break',!!breakState);
  go.querySelector('span').textContent=breakState?'End break':'Break';$('nextShot').disabled=$('quickTransition').disabled=!!breakState||breaking;
  const status=(id,name,icon,active,muted=false)=>{
   const b=idOf(id);b.title=name;b.setAttribute('aria-label',name);b.classList.toggle('channel-on',!!active);b.classList.toggle('silent',muted);
   b.querySelector('svg').replaceWith(roomTools.icon(icon));
  };
  status('mic',unmuted?'Mute microphones':voice.length===1?'Unmute microphone':'Choose a microphone',unmuted||!voice.length?micIcon:appAudio.muteIcon,unmuted,!unmuted&&voice.length>0);
  status('discord',callActive||appAudio.risk().length?'Mute Discord and desktop capture':calls.length?'Review Discord audio':'Add Discord audio',appAudio.callIcon,callActive,calls.length>0&&!callActive);
  status('break',breakState?'End the break':'Show a break screen and mute everything',breakState?playIcon:restIcon,false);
  for(const [k]of formats){
   const b=idOf(k),show=prefs.visible.includes(k)||!prefs.chosen&&k==='discord'&&calls.length>0;
   b.hidden=k==='break'&&breakState?false:!show;
   if(k==='record')b.classList.toggle('waiting',!state.studio.recording?.active);
   b.disabled=breaking||!!breakState&&!['keys','break','record'].includes(k);
  }
  rack.classList.toggle('break-lock',!!breakState);rack.inert=!!breakState;
  $('liveMore').title='Preview first, virtual camera, mixer and more';
  $('replayButton').title='Keeps the last moments ready, so you can save them after they happened';
 }
 function createBar(){
  bar=node('div','solo-tools');bar.id='soloTools';
  const bind=(id,text,title,shape,run)=>{
   const b=action(text,title,shape,run,'solo-tool');
   b.id='solo-'+id;bar.append(b);return b;
  };
  const micro=bind('mic','Mic','Choose a microphone',micIcon,()=>mic());
  micro.oncontextmenu=e=>{e.preventDefault();e.stopPropagation();deviceDesk.mics(current());};
  const callBtn=bind('discord','Discord','Add Discord audio',appAudio.callIcon,call);
  callBtn.oncontextmenu=e=>{e.preventDefault();e.stopPropagation();appAudio.setup();};
  bind('break','Break','Show a break screen and mute everything',restIcon,()=>breakState?resume():goBreak());
  // Where the Audio panel has no space, its Mute all is here instead.
  bind('silence','Mute all','Mute all capture audio',appAudio.muteIcon,()=>appAudio.mute('all'));
  bind('pad','Sounds','Sounds',padIcon,soundboard);
  bind('avatar','Character','Add a voice character',maskIcon,()=>voice());
  bind('keys','Keys','Keys for other apps',keyIcon,()=>settingsPage.open('shortcuts','apps-on'));
  bind('record','Mark','Mark this moment', 'mark',marker);
  const line=$('cutButton').parentElement;
  $('transitionDuration').after(bar);
  $('liveDestinations').hidden=true;
  const head=document.querySelector('[data-view=live] .room-heading');
  $('liveMore').textContent='More';$('liveMore').setAttribute('aria-haspopup','menu');
  line.append($('studioMode'),$('liveMore'));
  // As many words as fit: the small tools lose theirs first.
  const fit=()=>{if(line.clientWidth)for(let n=0;n<5;n++){line.dataset.tight=n;if(line.scrollWidth<=line.clientWidth)break;}};
  new ResizeObserver(fit).observe(line);
  new MutationObserver(fit).observe(line,{subtree:true,childList:true,characterData:true,attributes:true,attributeFilter:['hidden']});
  head.hidden=true;
  const order=$('showOrder');
  rack=node('section','live-audio');rack.id='liveAudio';order.append(rack);
  const header=order.querySelector('.order-heading');
  header.append(action('','Hide scenes','M3 4h18v16H3zM9 4v16',()=>toggleDock('left')));
 }
 function install(){
  if(panels.mode)return;
  try{
   const p=JSON.parse(localStorage.getItem(memory)||'{}');
   // Before, all seven were the standard. Only another list was a choice.
   if(Array.isArray(p.visible)&&(p.chosen??p.visible.length!==formats.length)){prefs.visible=p.visible;prefs.chosen=true;}
   if(p.keys)prefs.keys={...prefs.keys,...p.keys};
  }catch{}
  createBar();
  if(window.__TAURI__?.event)window.__TAURI__.event.listen('studio-hotkey',e=>{if(registered)guarded(()=>dispatch(e.payload))();}).catch(toast);
 }
 function commands(add){
  add('Soundboard','Live',soundboard,'pads sound effects stinger audio cue');
  add('Add voice character','Scenes',()=>{const s=current();return sourceLibrary.sure({text:'Add a talking character to “'+s.name+'”?',scene:s},()=>voice(s));},'avatar reactive mic pngtuber');
  add('Show break screen and mute','Live',goBreak,'brb|break|pause|away|be right back|emergency|privacy|hide');
  if(breakState)add('Return from break','Live',resume,'resume');
  add('Mark a highlight','Live',marker,'clip marker replay');
 }
 function tick(p){if(!panels.mode){update();react(p);}}
 function reaction(id){
  const key=cards.get(id)?.split(':');return key?{pulse:Number(key[0]),blink:key[1]==='true'}:{};
 }
 return {options,install,update,commands,toggleMixer,mixerOpen:()=>mixerOpen,tick,serialize,restore,check,customize,goBreak,resume,soundboard,voice,voiceFields,voiceMarkup,dispatch,reaction,voiceBinding,breakActive:()=>!!breakState||breaking};
})();
