'use strict';
// Settings, as a place of its own. Its list stands where the sidebar is, and the page covers the
// work but never the chat. Each section is one entry in `sections`: search, the tests and the parts
// that come from other files all read it there.
// This file loads before the others, because its key guard has to come first.
const settingsPage=(()=>{
 const root=document.documentElement,NS='http://www.w3.org/2000/svg',windowsLight=matchMedia('(prefers-color-scheme: light)');
 const all=()=>state.settings,look=()=>state.settings.appearance,engine=()=>state.studio?.studio?.status||{};
 let nav,list,find,page,column,shown=false,now=null,live=[],blocks=[],part=null,from=null,place='',held=0,timer=0,ids=0;
 let taking=null,offer=null,hits=[],spot=0;

 const where=()=>state.room+' '+animationDesk.active();
 const keep=()=>{applyLayout();saveSettings();};
 // A choice here may change the room behind the page. The page itself stays.
 function stay(fn){held++;try{fn();}finally{held--;place=where();}}
 const listed=names=>names.length<2?names.join(''):names.slice(0,-1).join(', ')+' and '+names.at(-1);
 const thousands=n=>Number(n).toLocaleString('en-US');

 // ---- Drawings. A choice of look is drawn as the thing it changes.
 const shape=([tag,values,inside=[]])=>{
  const n=document.createElementNS(NS,tag);
  for(const [k,v] of Object.entries(values))n.setAttribute(k,v);
  n.append(...inside.map(shape));return n;
 };
 const art=(w,h,parts)=>shape(['svg',{viewBox:'0 0 '+w+' '+h,'aria-hidden':'true'},parts]);
 const box=(klass,x,y,width,height,rx=0)=>['rect',{class:klass,x,y,width,height,rx}];
 const dot=(klass,cx,cy,r)=>['circle',{class:klass,cx,cy,r}];
 const line=d=>['path',{class:'guide',d}];
 const skies={
  dusk:{sky:[[0,'#1a2033'],[.2,'#4b4560'],[.38,'#a96f78'],[.55,'#f6aa75'],[1,'#ef945c']],sun:'#fff3cf',hills:['#80566a','#43374d','#171b28']},
  night:{sky:[[0,'#04060c'],[.5,'#14203a'],[1,'#2c4161']],sun:'#e6eef8',hills:['#1f2d49','#131c30','#080c15']}
 };
 // The picture an empty monitor shows.
 function picture(x,y,w,h,kind='dusk'){
  const s=skies[kind];if(!s)return [box('black',x,y,w,h,2)];
  const id='set-sky-'+(++ids),X=n=>(x+w*n).toFixed(1),Y=n=>(y+h*n).toFixed(1);
  const hill=(fill,points)=>['path',{fill,d:'M'+points.map(([a,b])=>X(a)+' '+Y(b)).join('L')+'V'+Y(1)+'H'+X(0)+'Z'}];
  return [['linearGradient',{id,x1:0,y1:0,x2:0,y2:1},s.sky.map(([offset,color])=>['stop',{offset,'stop-color':color}])],
   ['rect',{fill:'url(#'+id+')',x,y,width:w,height:h,rx:2}],['circle',{fill:s.sun,cx:X(.66),cy:Y(.46),r:h*.075}],
   hill(s.hills[0],[[0,.58],[.16,.5],[.3,.6],[.47,.54],[.62,.63],[.8,.55],[1,.64]]),
   hill(s.hills[1],[[0,.7],[.2,.64],[.4,.75],[.58,.68],[.78,.77],[1,.7]]),
   hill(s.hills[2],[[0,.84],[.26,.8],[.5,.88],[.74,.82],[1,.88]])];
 }
 function studioFrame({left_open:left=true,bottom_open:mixer=true,right_open:chat=false}={},kind=''){
  const x=(left?64:30)+6,w=(chat?134:176)-6-x,levels=!mixer?[]:kind==='color'?[.72,.5,.34,.62,.44]:[.72,.5,.34];
  const top=mixer?96.5-levels.length*4.5:102,foot=top-(mixer?6:0)-({live:12,color:17}[kind]||0);
  const parts=[box('bg',0,0,176,108),box('rail',0,0,30,108),box('rail',30,0,146,11),box('ink',5,5,13,3,1.5),
   box('pick',3,14,24,7,2),box('line',6,16.5,15,2,1),...[25,32,39].map((y,i)=>box('dim',6,y,[17,12,15][i],2,1)),dot('dim',8,100,3),
   dot('rec',150,5.5,1.8),box(kind==='live'?'rec':'pick',155,3,15,5,2.5)];
  if(left)parts.push(box('rail',30.5,11.5,33.5,97),...[18,26,34,42].map((y,i)=>box(i?'dim':'line',35,y,[20,24,17,22][i],2,1)));
  parts.push(...picture(x,17,w,foot-17));
  if(kind==='live')parts.push(...[0,1,2,3,4].map(i=>box(i?'pick':'line',x+i*w/5,foot+5,w/5-3,7,2)));
  if(kind==='color')parts.push(...[0,1,2].flatMap(i=>{const cx=x+w*(i+.5)/3,cy=foot+10.5;return [dot('ring',cx,cy,6.5),dot('ink',cx+[1.8,-1.2,2.2][i],cy+[-1,1.6,1][i],1.1)];}));
  if(mixer)parts.push(box('panel',x,top,w,102-top,3),...levels.flatMap((v,i)=>{const y=top+4.5+i*4.5;return [box('dim',x+5,y,10,1.8,.9),box('pick',x+19,y,w-25,1.8,.9),box('ok',x+19,y,(w-25)*v,1.8,.9)];}));
  if(chat)parts.push(box('rail',134.5,11.5,41.5,97),box('pick',147,18,24,7,3.5),...[31,35,39].map((y,i)=>box('dim',139,y,[28,31,19][i],2,1)),box('pick',138,92,34,11,5));
  return art(176,108,parts);
 }
 function themeArt(key){
  const one=theme=>{const pic=studioFrame();pic.dataset.look=theme;return pic;};
  if(key!=='auto')return one(key);
  const pair=node('span','set-pair');pair.append(one('light'),one('dark'));return pair;
 }
 const guideArt=key=>art(96,54,[...picture(0,0,96,54),
  ...(['thirds','both'].includes(key)?[line('M32 0V54M64 0V54M0 18H96M0 36H96')]:[]),
  ...(['safe','both'].includes(key)?[line('M4.8 2.7H91.2V51.3H4.8ZM9.6 5.4H86.4V48.6H9.6Z')]:[])]);

 // ---- Recording quality. The program keeps it only while it runs, so the page keeps it and
 // sends it again at the next start.
 const good={720:7500,1080:12000,1440:24000,2160:45000},levels={small:.5,good:1,best:2};
 const presets3={jim_nvenc:[['p1','Fastest'],['p3','Fast'],['p5','Good'],['p7','Best']],amd_amf_h264:[['speed','Fastest'],['balanced','Good'],['quality','Best']],
  obs_x264:[['ultrafast','Fastest'],['veryfast','Fast'],['fast','Good'],['medium','Best']]};
 const usual={jim_nvenc:'p5',amd_amf_h264:'quality',obs_x264:'veryfast'};
 // More than 30 frames a second needs half as much again.
 const rate=(level,h,fps)=>Math.round((good[h]||good[1080]*h*h/1166400)*(fps>30?1.5:1)*levels[level]/100)*100;
 function quality(){
  const {video:v,encoder:e,recording_container:file}=engine();
  return v&&e?{height:v.output_height,fps:Number((v.fps_num/v.fps_den).toFixed(3)),kbps:e.bitrate_kbps,file:file||'mkv',encoder:e.encoder_id,preset:e.preset,keyframe:e.keyframe_seconds}:null;
 }
 const level=q=>Object.keys(levels).find(l=>rate(l,q.height,q.fps)===q.kbps)||'own';
 const hourly=q=>q.kbps*3600/8/1e6;
 const sizeName=h=>h===2160?'4K':h+'p',fileName=f=>({mkv:'MKV',hybrid_mp4:'MP4+',mp4:'MP4',mov:'MOV'})[f]||f;
 function recordingBusy(){
  const s=engine(),r=state.studio?.recording;
  return r?.active?'Stop recording to change this.':r?.finalize_pending?'The last recording is still being finished.':state.streaming?'End the stream to change this.':
   s.replay_buffer?.active||state.replay?'Stop instant replay to change this.':s.virtual_cam?.active?'Stop the virtual camera to change this.':'';
 }
 async function setQuality(change){
  const old=quality();if(!old)throw Error('Studio is still starting. Try again in a moment.');
  const next={...old,...change},was=level(old),{video:v,encoder:e}=engine();
  if(!('kbps' in change)&&was!=='own')next.kbps=rate(was,next.height,next.fps);
  if(change.encoder&&!change.preset)next.preset=usual[next.encoder]||old.preset;
  if(next.height!==old.height||next.fps!==old.fps)
   await tool('obs_configure_video',{config:{...v,output_width:Math.round(next.height*16/9),output_height:next.height,...(next.fps===old.fps?{}:{fps_num:next.fps,fps_den:1})}});
  if(['kbps','file','encoder','preset','keyframe'].some(k=>next[k]!==old[k]))
   await tool('obs_configure_encoder',{config:{...e,encoder_id:next.encoder,preset:next.preset,container:next.file,bitrate_kbps:next.kbps,rate_control:'CBR',keyframe_seconds:next.keyframe}});
  panels.refresh();
 }
 // Runs with every refresh, so a change made by the chat or in another window is kept as well.
 // Nothing is written until something changes.
 let kept='';
 function remember(){
  const q=kept&&quality();if(!q)return;
  const text=JSON.stringify(q);if(text===kept)return;
  kept=text;all().recording=q;saveSettings();
 }
 async function restore(){
  const want=all().recording;
  try{if(want&&!recordingBusy())await bringBack(want);}
  finally{kept=JSON.stringify(quality())||'none';}
 }
 async function bringBack(want){
  const known={};
  for(const [key,ok] of [['height',[720,1080,1440,2160].includes(want.height)],['fps',want.fps>=1&&want.fps<=240],['kbps',want.kbps>=50&&want.kbps<=1000000],
   ['file',['mkv','hybrid_mp4','mp4','mov'].includes(want.file)],['encoder',!!usual[want.encoder]],['preset',typeof want.preset==='string'&&want.preset.length<=40],['keyframe',want.keyframe>=1&&want.keyframe<=20]])if(ok)known[key]=want[key];
  try{await setQuality(known);}
  catch{toast('Studio could not bring back your recording quality. Check it in Settings.');}
 }
 // Seconds to get ready, or to change your mind. 0: none.
 const counts=[[0,'Off'],[3,'3 seconds'],[5,'5 seconds'],[10,'10 seconds'],[15,'15 seconds'],[30,'30 seconds'],[60,'1 minute']],
  countKeys={live:['countdown',3],record:['countdownRecord',0],end:['countdownEnd',5]};
 function countdown(what='live',seconds){
  const [key,usual]=countKeys[what];
  if(seconds!==undefined){all()[key]=Number(seconds);saveSettings();}
  const v=all()?.[key];return counts.some(([n])=>n===v)?v:usual;
 }
 const countRow=(what,id,title,note)=>({id,title,note,words:'countdown seconds timer start stop cancel',kind:'menu',choices:counts,value:()=>countdown(what),change:v=>countdown(what,v)});
 const replaySeconds=()=>Math.max(5,Math.min(3600,Number(all()?.replay?.seconds)||20));
 const replayMemory=()=>Math.max(128,Math.ceil(replaySeconds()*((quality()?.kbps||12000)+320)/8000*1.25));

 // ---- Streaming places
 const services=[
  ['YouTube','rtmps://a.rtmps.youtube.com:443/live2','In YouTube Studio choose Create, then Go live. Copy the stream key.'],
  ['Twitch','rtmps://ingest.global-contribute.live-video.net:443/app','In your Twitch dashboard open Settings, then Stream. Copy the primary stream key.'],
  ['Kick','rtmps://fa723fc1b171.global-contribute.live-video.net:443/app','In your Kick dashboard open Settings, then Stream URL and key. Copy the stream key.'],
  ['Facebook','rtmps://rtmp-api.facebook.com:443/rtmp/','In Facebook Live Producer choose Streaming software. Turn on Persistent stream key to keep one key.'],
  ['X','','X Live Studio shows an address and a key. Paste both here.'],
  ['Other','','Paste the server address and the key your service gives you.']
 ];
 const host=url=>String(url||'').split('/')[2]?.split(':')[0]||'';
 const marks=()=>({...channelDesk.marks,facebook:'M14 21v-8h3l.5-3.5H14V7.7Q14 6 15.7 6H18V3h-3q-4.5 0-4.5 4.5v2h-3V13h3v8z',x:'M4 4h4.6L20 20h-4.6zM4.4 20l6.3-6.9M13.4 10.3 19.2 4',
  other:'M12 12h.01M8.5 8.5a5 5 0 0 0 0 7M15.5 8.5a5 5 0 0 1 0 7M5.6 5.6a9 9 0 0 0 0 12.8M18.4 5.6a9 9 0 0 1 0 12.8'});
 function brandOf(d){
  const h=host(d.server_url);
  return /youtube\.com$/.test(h)?'youtube':/facebook\.com$/.test(h)?'facebook':h.startsWith('fa723fc1b171.')?'kick':/live-video\.net$/.test(h)?'twitch':
   /(^|\.)(pscp\.tv|x\.com)$/.test(h)||d.name.trim().toLowerCase()==='x'?'x':'other';
 }
 const badge=brand=>{const el=node('i','set-badge'),mark=roomTools.icon(marks()[brand]);mark.dataset.brand=brand;el.append(mark);return el;};
 // The most a service says it takes, in kbps. 0 when it is not known.
 function most(d,q){
  const h=host(d.server_url);
  if(/youtube\.com$/.test(h))return 51000;
  if(/facebook\.com$/.test(h))return q.height>=1080?q.fps>30?9000:6000:q.fps>30?6000:4000;
  if(h.startsWith('fa723fc1b171.'))return 8000;
  return /live-video\.net$/.test(h)?6000:0;
 }
 async function placeDo(op,args={}){
  try{renderDestinations(await api(op,args));}
  catch(e){renderDestinations(await api('destinations'));throw e;}
  finally{panels.refresh();}
 }
 function streaming(hostBox){
  let editing=null,removing='',said={},key='';
  const field=(label,value,more={})=>{
   const row=node('label','set-field'),input=node('input');Object.assign(input,{value,spellcheck:false,autocomplete:'off'},more);
   input.setAttribute('aria-label',label);row.append(node('span','',label),input);row.input=input;return row;
  };
  function form(){
   const {place,service}=editing,wrap=node('form','set-form'),bad=node('p','set-bad'),[,url,help]=services.find(s=>s[0]===service)||services.at(-1);
   bad.setAttribute('role','alert');bad.hidden=true;
   const name=field('Name',place?.name??(service==='Other'?'':service),{maxLength:90}),server=field('Server address',place?.server_url??url,{maxLength:512,placeholder:'rtmps://'});
   const secret=field('Stream key','',{type:'password',maxLength:2048,placeholder:place?.key_present?'Saved. Leave empty to keep it':''});
   const reveal=act('Show',()=>{const hide=secret.input.type==='text';secret.input.type=hide?'password':'text';reveal.textContent=hide?'Show':'Hide';},'quiet');secret.append(reveal);
   // A service whose address is known needs only the key.
   if(!place&&url){name.hidden=server.hidden=true;}
   const save=act(place?'Save':'Add '+(service==='Other'?'place':service),()=>{},'set-main');save.type='submit';save.onclick=null;
   const row=node('div','set-acts');row.append(act('Cancel',()=>{editing=null;draw(true);},'quiet'),save);
   wrap.onsubmit=async e=>{
    e.preventDefault();if(save.disabled)return;
    const data={id:place?.id||'',name:name.input.value.trim(),server_url:server.input.value.trim(),stream_key:secret.input.value.trim(),enabled:place?.enabled??true};
    const say=(text,at)=>{bad.textContent=text;bad.hidden=false;at?.focus();};
    if(!data.name)return say('Give this place a name.',name.input);
    if(!/^rtmps?:\/\/[^/]/.test(data.server_url))return say('The server address starts with rtmp:// or rtmps://',server.input);
    if(!data.stream_key&&(!place?.key_present||data.server_url!==place.server_url))return say(place?.key_present?'A new server needs a new key.':'Paste the stream key.',secret.input);
    save.disabled=true;
    try{await placeDo('destination_save',data);editing=null;draw(true);}
    catch(error){say(error.message||String(error));}
    finally{save.disabled=false;}
   };
   wrap.append(...(place?[]:[node('p','set-about',help)]),name,server,secret,bad,row);
   queueMicrotask(()=>wrap.querySelector('label:not([hidden]) input')?.focus());
   return wrap;
  }
  function placeRow(d){
   const on=!!state.streaming&&!!liveDesk.sending?.(d.id),row=node('div','set-row place'),text=node('div','set-text'),acts=node('div','set-acts');
   row.dataset.row='place-'+d.id;
   text.append(node('b','',d.name),node('small','',said[d.id]||(d.key_present?'Key saved':'Needs a key')+' · '+host(d.server_url)));
   if(removing===d.id){
    text.lastChild.textContent='Remove '+d.name+' and its saved key?';
    acts.append(act('Keep',()=>{removing='';draw(true);},'quiet'),act('Remove',async()=>{await placeDo('destination_remove',{id:d.id});removing='';draw(true);},'danger'));
   }else{
    const more=roomTools.action('','More for '+d.name,'M5 12h.01M12 12h.01M19 12h.01',()=>appMenu.open(more,[
     {text:'Edit',run:()=>{editing={place:d};draw(true);}},{text:'Check connection',run:check},{text:'Remove',danger:true,run:()=>{removing=d.id;draw(true);}}],d.name,'end'),'set-more');
    const flag=roomTools.flag(d.enabled,async enabled=>{try{await placeDo('destination_save',{...d,stream_key:'',enabled});}finally{draw(true);}});
    flag.setAttribute('aria-label','Go live on '+d.name);flag.disabled=more.disabled=on;
    acts.append(more,flag);
   }
   row.append(badge(brandOf(d)),text,acts);return row;
  }
  async function check(){
   for(const d of state.destinations)said[d.id]='Checking…';draw(true);
   try{for(const r of await api('destination_test'))said[r.id]=r.reachable?'The server answers. The key is only checked when you go live':'The server does not answer';}
   catch(e){said={};throw e;}
   finally{draw(true);setTimeout(()=>{said={};draw(true);},9000);}
  }
  function draw(force){
   if(!hostBox.isConnected)return;
   const places=state.destinations||[],q=quality(),issue=state.destinationIssue,next=JSON.stringify([places,q,issue,state.streaming]);
   if(!force&&(next===key||editing))return;
   key=next;
   const parts=[];
   if(issue){
    const card=node('div','set-card'),row=node('div','set-row'),text=node('div','set-text');
    text.append(node('b','','Studio cannot read your streaming places'),node('small','',issue.message||''));row.append(text,act('See files',()=>show('files')));card.append(row);
    hostBox.replaceChildren(card);return;
   }
   if(places.length){
    const card=node('div','set-card');
    for(const d of places){card.append(placeRow(d));if(editing?.place?.id===d.id)card.append(form());}
    parts.push(card);
    const tight=q?places.filter(d=>d.enabled&&most(d,q)&&most(d,q)<q.kbps):[];
    if(tight.length){
     const least=Math.min(...tight.map(d=>most(d,q))),note=node('div','set-hint'),busy=recordingBusy();
     note.append(node('p','','Every place gets the same picture. Yours is set to '+thousands(q.kbps)+' kbps, and '+listed(tight.map(d=>d.name+' takes up to '+thousands(most(d,q))))+'.'),
      ...(busy?[]:[act('Use '+thousands(least),async()=>{await setQuality({kbps:least});draw(true);})]));
     parts.push(note);
    }
   }
   const adding=node('section','set-group'),chips=node('div','set-services'+(places.length?'':' first'));
   adding.append(node('h3','',places.length?'Add a place':'Where do you want to go live?'),chips);
   for(const [name] of services){
    const chip=button('','Add '+(name==='Other'?'another service':name),()=>{editing={service:name};draw(true);},editing?.service===name),words=node('span');chip.disabled=places.length>=8;
    words.append(node('b','',name==='Other'?'Another service':name),...(places.length?[]:[node('small','',name==='X'||name==='Other'?'Address and key':'Stream key')]));
    chip.append(badge(name.toLowerCase()),words);chips.append(chip);
   }
   if(places.length>=8)adding.append(node('p','set-about','Studio can send to 8 places at once. Remove one to add another.'));
   if(editing?.service){const card=node('div','set-card');card.append(form());adding.append(card);}
   parts.push(adding);hostBox.replaceChildren(...parts);
  }
  draw(true);
  return {sync:()=>draw(),back(){if(!editing&&!removing)return false;editing=null;removing='';draw(true);return true;}};
 }

 // ---- Shortcuts
 const usualKeys={projects:'Ctrl+O',save_version:'Ctrl+S',palette:'Ctrl+K',new_chat:'Ctrl+N',ai:'Ctrl+Shift+A',ai_alt:'Ctrl+/',record:'Ctrl+Shift+R',stream:'Ctrl+Shift+S',mute:'Ctrl+M',studio:'Ctrl+Shift+T',transition:'Space',
  help:'?',sidebar:'Ctrl+\\',left_drawer:'[',right_drawer:']',theme:'Ctrl+Alt+T',scene_text:'T',scene_shape:'R',scene_insert:'/',scene_all:'Shift+1',scene_active:'Shift+2',cinema:'F',
  room_inputs:'7',room_design:'1',room_edit:'2',room_live:'3',room_color:'4',room_audio:'5',room_deliver:'6'};
 const keyNames={projects:'Open a project',save_version:'Save a version',palette:'Search',new_chat:'New chat',ai:'Show or hide the chat',ai_alt:'Show or hide the chat, second key',right_drawer:'Show or hide the chat, third key',
  sidebar:'Show or hide the sidebar',left_drawer:'Show or hide the left panel',cinema:'Cinema mode',theme:'Dark or light',help:'List of shortcuts',scene_insert:'Add to the scene',scene_text:'Add text',scene_shape:'Add a shape',scene_all:'See all scenes',scene_active:'See all sources',
  room_design:'Scenes',room_edit:'Edit',room_live:'Record & live',room_color:'Color',room_audio:'Sound',room_deliver:'Exports and stream',room_inputs:'Devices',
  record:'Start or stop recording',stream:'Go live or end the stream',mute:'Mute the microphone',studio:'Preview first',transition:'Show the next scene'};
 const keyGroups=[['Studio',['palette','projects','save_version','new_chat','ai','ai_alt','right_drawer','sidebar','left_drawer','cinema','theme','help']],['Recording and live',['record','stream','mute','studio','transition']],
  ['Places',['room_design','room_edit','room_live','room_color','room_audio','room_deliver','room_inputs']],['Scenes',['scene_insert','scene_text','scene_shape','scene_all','scene_active']]];
 const caps=text=>{const box=node('span','set-keys');for(const k of text==='+'?['+']:text.split(/\+(?=.)/))box.append(node('kbd','',({ArrowUp:'↑',ArrowDown:'↓',ArrowLeft:'←',ArrowRight:'→'})[k]||k));return box;};
 async function saveKeys(change){
  const next=structuredClone(all());Object.assign(next.shortcuts,change);
  if(!studioSafety.settingsReadOnly())await api('settings',next);
  state.settings=next;panels.preferences();commandDesk.bindings();if(state.room==='design')sceneDesk.refreshOutline();studioHeader.layout();
 }
 const same=(a,b)=>String(a||'').toLowerCase()===String(b||'').toLowerCase();
 const movieKeys=()=>movieModel.keyMap(all().movieShortcuts||{},all().shortcuts);
 // `read` turns a press into a key and says why when it can't. `taken` finds who has it already.
 const books={
  studio:{get:k=>all().shortcuts[k]||'',name:k=>keyNames[k],read:e=>shortcutText(e),save:saveKeys,
   taken(key,text,only=false){
    if(/^Alt\+\d$/.test(text))return {why:text+' always shows a scene.'};
    if(['Ctrl+W','Ctrl+Tab','Ctrl+Shift+Tab'].includes(text))return {why:text+' always works on the tabs.'};
    const board=!only&&liveBoard.keys.holder(text);if(board)return {why:text+' is “'+board.name+'” on the '+(board.group==='Sounds'?'soundboard':'live board')+'.'};
    const keys=all().shortcuts,other=Object.keys(keys).find(k=>k!==key&&same(keys[k],text));return other&&{other};
   },
   async reset(){const old={...all().shortcuts};await saveKeys(usualKeys);return ()=>saveKeys(old);}},
  movie:{get:k=>movieKeys().byAction.get(k).binding,name:k=>movieKeys().byAction.get(k).name,read:e=>movieModel.chord(shortcutText(e)),
   taken(key,text){
    const board=liveBoard.keys.holder(text);if(board)return {why:text+' is “'+board.name+'” on the '+(board.group==='Sounds'?'soundboard':'live board')+'.'};
    let found;try{found=movieModel.keyOverride(all().movieShortcuts||{},all().shortcuts,key,text).taken;}catch(e){return {why:e.message};}
    return !found?null:found.global?{why:text+' is a Studio key: '+keyNames[found.global]+'.'}:movieKeys().byAction.has(found.id)?{other:found.id}:{why:text+' always does the same thing here.'};
   },
   save(change){
    const next={...all().movieShortcuts},usual=movieKeys().byAction;
    for(const [k,text] of Object.entries(change))if(text===usual.get(k).base)delete next[k];else next[k]=text;
    all().movieShortcuts=next;saveSettings();editorDesk.keyTitles();
   },
   reset(){
    const old=all().movieShortcuts||{},put=v=>{all().movieShortcuts=v;saveSettings();editorDesk.keyTitles();};
    put({});return ()=>put(old);
   }},
  apps:{clears:true,get:k=>liveBoard.keys.key(k),name:k=>liveBoard.keys.list().find(x=>x.id===k).name,read:e=>liveBoard.keys.read(e),save:v=>liveBoard.keys.save(v),
   taken(key,text){
    const studio=books.studio.taken('',text,true);if(studio)return {why:studio.why||text+' is a Studio key: '+keyNames[studio.other]+'.'};
    const other=liveBoard.keys.holder(text,key);return other&&{other:other.id};
   },
   async reset(){const all=liveBoard.keys.list(),old=Object.fromEntries(all.map(k=>[k.id,k.key]));await liveBoard.keys.save(Object.fromEntries(all.map(k=>[k.id,k.base])));return ()=>liveBoard.keys.save(old);}}
 };
 function keyControl(r){
  const book=books[r.book],el=node('span','set-key'),b=button('','',()=>{offer=null;taking=taking===r.id?null:r.id;repaint();});
  el.append(b);
  el.put=()=>{
   const text=book.get(r.key),mine=taking===r.id;
   b.replaceChildren(mine?node('span','','Press the new keys'):text?caps(text):node('span','','None'));
   b.setAttribute('aria-label',r.title+' · '+(mine?'press the new keys':text||'no key')+' · change');b.classList.toggle('taking',mine);
   el.querySelector('.set-offer')?.remove();
   if(offer?.id===r.id){
    const ask=node('span','set-offer'),other=offer.other;ask.setAttribute('role','alert');
    ask.append(node('span','',other?offer.text+' is '+book.name(other)+'.':offer.why));
    if(other)ask.append(act('Swap',async()=>{const {text}=offer;await book.save({[r.key]:text,[other]:book.get(r.key)});offer=null;repaint();}));
    ask.append(act('Cancel',()=>{offer=null;repaint();},'quiet'));el.prepend(ask);
   }
  };
  return el;
 }
 function takeKey(e){
  if(e.key==='Escape'||e.key==='Tab'){taking=null;repaint();return;}
  if(e.repeat||e.isComposing||['Control','Shift','Alt','AltGraph','Meta','Dead','Process'].includes(e.key))return;
  const r=live.find(x=>x.r.id===taking)?.r,book=books[r?.book];taking=null;if(!book)return;
  const save=text=>guarded(async()=>{try{await book.save({[r.key]:text});}finally{repaint();}})();
  if(book.clears&&['Backspace','Delete'].includes(e.key))return save('');
  let text;try{text=book.read(e);}catch(error){offer={id:r.id,why:error.message};return repaint();}
  if(same(book.get(r.key),text))return repaint();
  const found=book.taken(r.key,text);
  if(found){offer={id:r.id,text,...found};return repaint();}
  save(text);
 }
 const keyRow=(book,key,title,more={})=>{const id=(book==='studio'?'key':book)+'-'+key;return {id,title,words:'shortcut key',kind:'key',book,key,value:()=>JSON.stringify([books[book].get(key),taking===id,offer]),...more};};
 const still=(tab,rows)=>({tab,title:'Always the same',rows:rows.map(([title,key],i)=>({id:'fixed-'+tab+'-'+i,title,kind:'own',make:()=>caps(key)}))});
 function movieGroups(){
  const out=[];
  for(const r of movieKeys().byAction.values()){
   if(r.group)out.push({tab:'movie',title:r.group,rows:[]});
   out.at(-1).rows.push(keyRow('movie',r.id,r.name,{note:()=>{const c=movieKeys().byAction.get(r.id).conflict;return !c?'':'Does nothing now. '+(c.global?'Studio uses this key: '+keyNames[c.global]+'.':'Another action has this key.');}}));
  }
  return out;
 }
 const appGroups=()=>[['Live','Live','Work on the live board, too.'],['Board','Buttons of this board',''],['Sounds','Sounds','Work while the soundboard is on.'],['Scenes','Scenes by their number','']].map(([group,title,note])=>({tab:'apps',title,note,rows:liveBoard.keys.list().filter(k=>k.group===group).map(k=>keyRow('apps',k.id,k.name))})).filter(g=>g.rows.length);

 // ---- Saved layouts
 function slot(key){
  const slots=all().workspaceSlots||={},el=node('div','set-slot');let sure=false;
  el.put=()=>{
   const s=slots[key],a=s?.appearance,pic=node('span','set-art');
   if(s)pic.append(studioFrame(s.layout,{live:'live',color:'color',audio:'color'}[a.room]));
   const save=act(!s?'Save this layout':sure?'Replace it?':'Replace',()=>{
    if(s&&!sure){sure=true;el.put();setTimeout(()=>{sure=false;if(el.isConnected)el.put();},3000);return;}
    sure=false;slots[key]={name:s?.name||'',layout:{...all().layout},appearance:{...look()}};saveSettings();el.put();
   },s?'quiet':'');
   const text=node('div','set-text');
   if(s){
    const name=node('input','set-name');name.value=name.defaultValue=s.name||'';name.placeholder='Layout '+key;name.maxLength=40;name.setAttribute('aria-label','Name of layout '+key);
    name.onchange=()=>{slots[key].name=name.value.trim();saveSettings();};
    text.append(name,node('small','',[keyNames['room_'+a.room]||'Plugins',themes.find(t=>t[0]===a.theme)?.[1]].filter(Boolean).join(' · ')));
   }else text.append(node('b','','Layout '+key),node('small','','Empty'));
   const acts=node('div','set-acts');acts.append(save);
   if(s)acts.append(act('Use',()=>stay(()=>recallSlot(key))));
   el.replaceChildren(pic,text,acts);
  };
  el.put();return el;
 }

 // ---- Account, files, privacy and the parts of other files
 function account(hostBox){
  let key='',error='';
  const run=fn=>async()=>{error='';try{await fn();}catch(e){error=e.message||String(e);}finally{draw(true);}};
  function draw(force){
   const v=state.subscription||{},now=says.now(),next=JSON.stringify([v,error,now,says.looking()]);
   if(!hostBox.isConnected||!force&&next===key)return;
   key=next;
   const card=node('div','set-card'),head=node('div','set-row person'),text=node('div','set-text'),mail=String(v.account_label||''),name=mail.split('@')[0]||says.name;
   text.append(node('b','',v.connected&&mail||says.name),node('small','',now?now.text:'Signed in'+(says.plan()?' · '+says.plan():'')));
   const face=node('i','set-initial',v.connected?name[0].toUpperCase():'');if(!v.connected)face.append(roomTools.icon('M8 8a4 4 0 1 0 8 0 4 4 0 1 0-8 0M4 21a8 7 0 0 1 16 0'));
   head.append(face,text);
   // What solves it. "See usage" leads here, and trying again is the button beside it.
   if(now&&!['usage','ask'].includes(now.act)||now?.code==='storage'){
    const solve=act(now.label,run(()=>says.run(now.act)),'set-main');
    if(now.act==='sign_in'){solve.id='browserSignIn';solve.setAttribute('aria-label',now.label+' with '+says.name);}
    head.append(solve);
   }
   if(v.connected)head.append(act(says.looking()?'Checking…':'Check again',run(()=>says.run('ask')),'quiet'),act('Sign out',run(async()=>{subscription(await api('auth',{action:'logout'}));})));
   card.append(head);
   const choice=(id,title,note,label,fn)=>{
    const row=node('div','set-row'),t=node('div','set-text'),b=act(label,run(fn));b.id=id;b.setAttribute('aria-label',title);
    t.append(node('b','',title),node('small','',note));row.append(t,b);card.append(row);
   };
   if(!v.connected&&v.storage!=='unavailable'){
    const use=previous=>async()=>subscription(await native('studio_use_codex_sign_in',{previous}));
    if(native&&v.can_import&&v.has_current_codex)choice('importCodexSession','Use the sign-in Codex has on this PC','Studio makes its own copy. Codex stays as it is.','Use it',use(false));
    if(native&&v.can_import&&v.needs_consent)choice('importPreviousSession','Use the sign-in of an earlier Studio','It was kept locked to your Windows account.','Use it',use(true));
   }
   const kept=node('p','set-about',now?.code==='limit'?'It works again by itself after that. Models with your own key are not affected.':v.connected?'Signing out here leaves your browser and other apps signed in.':'Recording, editing and going live work without it. Signing in opens your browser, and your messages count toward your '+says.name+' plan.');
   const bad=node('p','set-bad',error);bad.setAttribute('role','alert');bad.hidden=!error;
   hostBox.replaceChildren(card,bad,kept);
  }
  draw(true);return {sync:()=>draw()};
 }
 let store=null,tools=null;
 const problem=which=>store?.[which];
 const folder=placeName=>()=>native('studio_show_storage',{place:placeName});
 async function readFiles(){
  [store,tools]=await Promise.all([api('storage_status'),api('logiccut_inspect').catch(()=>null)]);
  if(tools)logiccutHealth(tools);
  if(shown&&now?.id==='files'){sync();studioSafety.noted(store);}
 }
 function privacy(hostBox){
  const card=node('div','set-card set-words');card.append(studioSafety.noticeBody());hostBox.append(card);return {};
 }

 // ---- The sections
 const themes=[['dark','Dark'],['obsidian','Black'],['light','Light']];
 const accents=[['amber','Amber'],['cobalt','Blue'],['emerald','Green'],['steel','Gray']];
 const panel=(id,title,note)=>({id,title,note,kind:'flag',value:()=>all().layout[id]!==false&&(id!=='right_open'||all().layout[id]===true),change:v=>{all().layout[id]=v;if(id!=='side_open')look().preset='Custom';keep();}});
 const choice=(id,title,choices,usualValue,more={})=>({id,title,kind:'pick',choices,value:()=>look()[id]||usualValue,change:v=>{look()[id]=v;if(id==='mixerStyle')$('mixer').classList.remove('folded');keep();},...more});
 const rec=(id,title,more)=>({id:'recording-'+id,title,value:()=>quality()?.[id],change:v=>setQuality({[id]:v}),...more});
 const sections=[
  {id:'look',group:'App',title:'Look',icon:'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18M12 3v18M15.5 4.7v14.6M19 7v10',words:'appearance theme display',
   groups:()=>[
    {bare:true,rows:[{id:'theme',title:'Theme',quiet:true,words:'dark light black obsidian windows color mode night',kind:'cards',choices:[...themes,['auto','Match Windows']],draw:themeArt,
     value:()=>look().themeAuto?'auto':look().theme||'dark',change:v=>{look().themeAuto=v==='auto';if(v!=='auto')look().theme=v;keep();}}]},
    {rows:[
     {id:'accent',title:'Highlight color',note:'Marks the thing you are working on.',words:'accent amber cobalt emerald steel',kind:'swatches',choices:accents,value:()=>look().accent||'amber',change:v=>{look().accent=v;keep();}},
     {id:'size',title:'Size',note:'Text, rows and buttons together.',words:'density text large small zoom reading',kind:'pick',choices:[['compact','Compact'],['standard','Standard'],['large','Large']],
      value:()=>{const {reading:r,density:d}=look();return r==='large'||d==='spacious'?'large':r==='fine'||d==='compact'?'compact':'standard';},
      change:v=>{[look().density,look().reading]={compact:['compact','fine'],standard:['comfortable','normal'],large:['spacious','large']}[v];keep();}}]},
    {title:'Easier to see',rows:[
     {id:'contrast',title:'Stronger contrast',note:'Brighter gray text and clearer lines.',words:'accessibility readable',kind:'flag',value:()=>all().contrast==='more',change:v=>{all().contrast=v?'more':'';keep();}},
     {id:'motion',title:'Less motion',note:'Panels and menus change without sliding.',words:'accessibility animation reduce',kind:'flag',value:()=>all().motion==='less',change:v=>{all().motion=v?'less':'';keep();}}]},
    {title:'Monitor',rows:[
     {id:'guides',title:'Guide lines',note:'On your monitor only. Never in a recording or a stream.',words:'thirds safe area composition grid',kind:'cards',size:'small',choices:[['off','Off'],['thirds','Thirds'],['safe','Safe areas'],['both','Both']],draw:guideArt,value:()=>look().guides||'off',change:v=>{look().guides=v;keep();}},
     {id:'scenery',title:'Empty monitor',note:'What you see before a camera is on.',words:'idle picture dusk moonlight',kind:'cards',size:'small',choices:[['dusk','Dusk'],['night','Moonlight'],['black','Black']],draw:k=>art(96,54,picture(0,0,96,54,k)),value:()=>look().scenery||'dusk',change:v=>{look().scenery=v;keep();}},
     choice('chrome','Monitor buttons',[['auto','On hover'],['fixed','Always']],'auto',{words:'controls visible'})]}],
   reset(){const undo=takeBack();Object.assign(look(),{theme:'dark',themeAuto:false,accent:'amber',density:'comfortable',reading:'normal',guides:'off',scenery:'dusk',chrome:'auto'});all().motion=all().contrast='';keep();return undo();}},

  {id:'layout',group:'App',title:'Layout',icon:'M3 4h18v16H3zM9 4v16M9 14h12',words:'workspace panels arrange',
   groups:()=>[
    {bare:true,rows:[{id:'preset',title:'Workspace',quiet:true,words:'director canvas live chat preset',kind:'cards',size:'five',
     choices:[['Director','Director'],['Minimal Canvas','Picture only'],['Live Switcher','Live'],['Audio & Color','Sound and color'],['AI-First','With chat']],draw:k=>studioFrame(presets[k],{'Live Switcher':'live','Audio & Color':'color'}[k]),
     value:()=>look().preset||'Director',change:v=>stay(()=>applyPreset(v))}]},
    {title:'Panels',rows:[panel('side_open','Sidebar names','Off keeps only the icons.'),panel('left_open','Room panel','Scenes, sources and files, at the left.'),panel('bottom_open','Mixer','Sound levels, under the monitor.'),panel('right_open','Chat','Beside your work.'),
     choice('mixerStyle','Mixer height',[['auto','Automatic'],['full','Full'],['fold','Folded']],'auto',{words:'sound'}),choice('sourceStyle','Source list',[['detail','Name and type'],['simple','Name only']],'detail')]},
    {rows:[{id:'startRoom',title:'Open Studio in',note:'The place you see first.',words:'startup launch start room when studio opens',kind:'menu',choices:[['','Where I left off'],...['design','live','edit','color','audio','inputs','deliver'].map(r=>[r,keyNames['room_'+r]])],
     value:()=>all().startRoom||'',change:v=>{all().startRoom=v;saveSettings();}},
     {id:'live-buttons',title:'Live board',note:'The buttons under the picture in Record & live.',words:'customize live mic microphone discord break mark character controls buttons',kind:'do',text:'Edit',run:()=>{close(false);liveBoard.edit(true);}}]},
    {title:'Saved layouts',note:'Each one keeps the panels, the place and the look.',rows:['A','B','C'].map(k=>({id:'slot-'+k,title:'Saved layout '+k,quiet:true,words:'workspace recall',kind:'own',make:()=>slot(k)}))}],
   reset(){
    const undo=takeBack(),gone=liveBoard.hidden();liveBoard.show();
    look().mixerStyle='auto';look().sourceStyle='detail';all().startRoom='';all().layout.side_open=true;stay(()=>applyPreset('Director'));
    const back=undo();return ()=>{liveBoard.show(!gone);back();};
   }},

  {id:'shortcuts',group:'App',title:'Shortcuts',icon:'M2 6h20v12H2zM6 10h.01M10 10h.01M14 10h.01M18 10h.01M8 14h8',words:'keyboard keys hotkeys',tab:'studio',tabs:[['studio','Studio'],['movie','Movie editing'],['apps','Live board']],
   about:tab=>({studio:'Click a key to change it.',movie:'These work while you edit a movie. Click a key to change it.',
    apps:'These work everywhere in Studio, except while you type. Click a key to change it, then press Backspace if you want none.'})[tab],
   groups:()=>[...keyGroups.map(([title,keys])=>({tab:'studio',title,rows:keys.map(key=>keyRow('studio',key,keyNames[key]))})),
    still('studio',[['Next tab','Ctrl+Tab'],['Close a tab','Ctrl+W'],['Show a scene by its number','Alt+1'],['Back to the scene before','Alt+0'],['Close or go back','Esc']]),
    ...movieGroups(),still('movie',[['Switch cameras','1–9'],['Undo','Ctrl+Z'],['Redo','Ctrl+Y'],['Copy a clip','Ctrl+C'],['Paste a clip','Ctrl+V'],['Remove a clip','Delete'],['Remove it and close the gap','Shift+Delete'],['Trim and move what follows','Shift+Drag an edge'],['Move the cut between two clips','Alt+Drag an edge'],['Drag without snapping','Alt+Drag']]),
    {tab:'apps',lock:()=>native?'':'Open the Studio app to use these keys.',rows:[{id:'apps-on',title:'Also in other apps',note:'Studio listens for them until you close it. They start turned off.',words:'global hotkeys game',kind:'flag',value:()=>liveBoard.keys.on(),change:v=>liveBoard.keys.turn(v)}]},
    ...appGroups()],
   resetText:'Reset all',reset(){taking=offer=null;return books[this.tab].reset();}},

  {id:'recording',group:'Studio',title:'Recording',icon:'M12 3.5a8.5 8.5 0 1 0 0 17 8.5 8.5 0 0 0 0-17M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6',words:'video quality file record',
   groups:()=>[
    {bare:true,rows:[{id:'recording-now',title:'Your recordings now',quiet:true,kind:'own',value:()=>JSON.stringify(quality()),make:slate}]},
    {lock:recordingBusy,rows:[
     rec('height','Picture size',{words:'resolution 1080p 4k 720p',kind:'pick',choices:[[720,'720p'],[1080,'1080p'],[1440,'1440p'],[2160,'4K']]}),
     rec('fps','Frames a second',{words:'frame rate fps 60 30',kind:'pick',choices:[24,25,30,50,60].map(n=>[n,String(n)])}),
     {id:'recording-level',title:'Detail',note:()=>{const q=quality();return !q?'':level(q)==='own'?thousands(q.kbps)+' kbps, set by you under Advanced.':'More detail makes bigger files.';},words:'quality bitrate size',kind:'pick',choices:[['small','Small files'],['good','Good'],['best','Best']],
      value:()=>quality()?level(quality()):'',change:v=>{const q=quality();return setQuality({kbps:rate(v,q.height,q.fps)});}},
     rec('file','File type',{note:()=>({mkv:'Stays whole if the PC stops suddenly.',hybrid_mp4:'Plays almost anywhere, and stays whole if the PC stops suddenly.',mp4:'Plays almost anywhere. Lost if the PC stops while recording.',mov:'For Apple editing apps. Lost if the PC stops while recording.'})[quality()?.file]||'',
      words:'mkv mp4 mov format container',kind:'menu',choices:[['mkv','MKV'],['hybrid_mp4','MP4, protected'],['mp4','MP4'],['mov','MOV']]})]},
    {lock:()=>engine().replay_buffer?.active||state.replay?'Stop instant replay to change this.':'',rows:[{id:'replay',title:'Instant replay',note:()=>'How far back Save replay reaches. Uses about '+thousands(replayMemory())+' MB of memory.',words:'replay buffer clip seconds',kind:'menu',
     choices:[[10,'10 seconds'],[20,'20 seconds'],[30,'30 seconds'],[60,'1 minute'],[120,'2 minutes'],[300,'5 minutes']],value:replaySeconds,change:v=>{all().replay={seconds:Number(v)};saveSettings();}}]},
    {title:'Advanced',fold:true,lock:recordingBusy,rows:[
     rec('encoder','Encoder',{note:'The part of this PC that makes the video.',words:'nvenc amf x264 graphics card hardware cpu',kind:'menu',choices:[['jim_nvenc','NVIDIA card'],['amd_amf_h264','AMD card'],['obs_x264','Processor']]}),
     rec('preset','Encoder effort',{note:'Best looks better and works the PC harder.',words:'preset p5 veryfast',kind:'menu',choices:()=>presets3[quality()?.encoder]||[]}),
     rec('kbps','Data rate',{note:'Your stream uses the same number.',words:'bitrate kbps',kind:'number',least:500,most:200000,step:500,unit:'kbps'}),
     rec('keyframe','Full picture every',{note:'Streaming services ask for 2 seconds.',words:'keyframe interval gop',kind:'number',least:1,most:10,unit:'seconds'})]}],
   async reset(){const old=quality();await setQuality({height:1080,fps:30,kbps:rate('good',1080,30),file:'mkv',keyframe:2});return ()=>setQuality(old);},resetOff:recordingBusy},

  {id:'streaming',group:'Studio',title:'Streaming',icon:'M12 12h.01M8.5 8.5a5 5 0 0 0 0 7M15.5 8.5a5 5 0 0 1 0 7M5.6 5.6a9 9 0 0 0 0 12.8M18.4 5.6a9 9 0 0 1 0 12.8',words:'live youtube twitch kick facebook x destinations stream key rtmp places go live',mount:streaming,
   about:'Turn on every place you want. Go live sends to all of them at once.',
   groups:()=>[{title:'Countdown',rows:[countRow('live','countdown','Before you go live','Time to get ready. Cancel stops it.'),countRow('record','countdown-record','Before a recording','The same, when you press Record.'),countRow('end','countdown-end','Before the stream ends','Time to change your mind, or to say goodbye. Viewers still see you.')]},
    {title:'While you are live',rows:[{id:'soundboard',title:'Soundboard',note:'Your own sounds, one press away under the picture in Record & live. Turned off, its keys do nothing and your sounds stay saved.',words:'sounds pads sound effects music jingle stinger',kind:'flag',value:()=>soundboard.on(),change:v=>soundboard.turn(v)}]}]},

  {id:'devices',group:'Studio',title:'Devices',icon:'M3 6h12v12H3zM15 10l6-3v10l-6-3',words:'cameras microphones phone inputs',
   groups:()=>[{rows:[
    {id:'reconnect',title:'Bring back my last camera',note:'Only the same camera, and never a phone on USB.',words:'reconnect start webcam',kind:'flag',value:()=>all().reconnectCamera===true,change:v=>{all().reconnectCamera=v;saveSettings();}},
    {id:'devices-open',title:'Cameras, microphones and phones',note:'Connect them and see what each one shows.',kind:'do',text:'Open Devices',run:()=>showRoom('inputs')}]}]},

  {id:'account',group:'AI',title:'Account',icon:'M8 8a4 4 0 1 0 8 0 4 4 0 1 0-8 0M4 21a8 7 0 0 1 16 0',words:'chatgpt sign in sign out login openai codex plan',mount:account},
  {id:'chat',group:'AI',title:'Chat',icon:'M3 4h18v13H9l-6 4zM7 9h10M7 13h5',words:'assistant ai messages',
   groups:()=>[{rows:[
    choice('sendMode','Send with',[['enter','Enter'],['modified','Ctrl+Enter']],'enter',{note:()=>look().sendMode==='modified'?'Enter starts a new line.':'Shift+Enter starts a new line.',words:'keyboard message'}),
    choice('chatText','Message size',[['compact','Small'],['regular','Standard'],['large','Large']],'regular',{words:'text font'}),
    choice('chatTools','Steps the chat takes',[['compact','Folded'],['open','Open']],'compact',{note:'What it did in Studio, under each answer.',words:'tool details'})]}],
   reset(){const undo=takeBack();Object.assign(look(),{sendMode:'enter',chatText:'regular',chatTools:'compact'});keep();return undo();}},
  {id:'models',group:'AI',title:'Models and keys',icon:'M12 3l2.2 6.8L21 12l-6.8 2.2L12 21l-2.2-6.8L3 12l6.8-2.2z',words:'openai anthropic google own api key provider',when:()=>!!window.studioModelKeys,
   mount(hostBox){const made=window.studioModelKeys.mount(hostBox);return {unmount:()=>made.unmount()};}},
  {id:'apps',group:'AI',title:'Connected apps',icon:'M9 14a4 4 0 0 0 6 0l5-5a4 4 0 0 0-6-6l-3 3M15 10a4 4 0 0 0-6 0l-5 5a4 4 0 0 0 6 6l3-3',words:'mcp codex agents external control permission',when:()=>!!native&&!!studioMcp.mount,mount:hostBox=>studioMcp.mount(hostBox)},

  {id:'files',group:'This PC',title:'Files',icon:'M3 6h7l2 2h9v11H3z',words:'storage library folders recordings backup',mount(){store=tools=null;guarded(readFiles)();},
   groups:()=>[
    {title:'Folders',rows:[
     {id:'library',title:'Library',note:'Your projects, scenes and settings.',kind:'do',text:'Show folder',run:folder('library'),when:()=>!!native},
     {id:'recordings',title:'Recordings',note:'Every recording and saved replay.',kind:'do',text:'Show folder',run:folder('recordings'),when:()=>!!native},
     {id:'previous',title:'Earlier version',note:()=>[...(store?.migration?.warnings||[]),...(store?.migration?.notes||[])].join(' ')||'Its files are still where they were.',kind:'do',text:'Show folder',run:folder('previous'),when:()=>!!native&&!!store?.migration?.previous}]},
    {title:'Saved on this PC',rows:[
     {id:'settings-file',title:'Settings',note:()=>!store?'Checking…':problem('settings')?'Studio could not read this file and left it as it is. Changes last until you close Studio.':'Saved. Studio can read and write them.',kind:'own',make:()=>node('span')},
     {id:'places-file',title:'Streaming places and keys',note:()=>!store?'Checking…':problem('destinations')?problem('destinations').message||'Studio could not read this file and left it as it is.':'Saved, and locked to your Windows account.',kind:'own',make:()=>node('span')}]},
    {title:'Capture engine',rows:[{id:'modules',title:'Modules',note:'What the engine for cameras, screens and sound has loaded.',words:'obs capture plugins',kind:'do',text:'Show list',run:async()=>{
     const found=await api('tool',{tool:'obs_list_plugins',arguments:{}}).catch(()=>[]),box=node('div','simple-form'),ul=node('ul','module-list');
     for(const m of Array.isArray(found)?found:[])ul.append(node('li','',m.name));
     box.append(ul.childElementCount?ul:node('p','muted','The engine reports no modules in this session.'));modal('Capture engine modules',box);}}]},
    {title:'Editing tools',rows:[{id:'tools',title:'Tools folder',note:()=>!tools?'Checking…':tools.chosen?(tools.available?'Ready · ':'These tools do not start · ')+tools.path:'Speech cleanup, speaker switching and silence trim run from this folder. Choose one you trust.',words:'processing crispvoice',kind:'do',text:'Choose folder',
     run:async()=>{const v=await studioSafety.chooseProcessing();if(v){tools=v;repaint();}},lock:()=>native?'':'Open the Studio app to choose a folder.'}]}]},
  {id:'privacy',group:'This PC',title:'Privacy',icon:'M5 10h14v11H5zM8 10V7a4 4 0 0 1 8 0v3',words:'data sends consent openai',mount:privacy,
   groups:()=>[{rows:[{id:'notice',title:'Show this before I send a message',note:()=>all().assistantNotice?'You have read it. Studio does not ask again.':'Studio shows it before your next message.',words:'ask again consent',kind:'do',text:'Show it again',run:()=>{all().assistantNotice=0;saveSettings();repaint();},lock:()=>all().assistantNotice?'':'Studio shows it before your next message.'}]}]},
  {id:'about',group:'This PC',title:'About',icon:'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18M12 11v5.5M12 7.5h.01',words:'version help features',mount:about}
 ];
 function slate(){
  const el=node('div','set-slate');
  el.put=()=>{
   const q=quality();
   el.replaceChildren(...(q?[[sizeName(q.height),'Picture'],[String(q.fps),'Frames a second'],[fileName(q.file),'File'],['~ '+hourly(q).toFixed(hourly(q)<10?1:0)+' GB','An hour of video']]:[['–','Studio is starting']])
    .map(([value,label])=>{const cell=node('div');cell.append(node('b','',value),node('small','',label));return cell;}));
  };
  return el;
 }
 function about(hostBox){
  const card=node('div','set-card'),row=node('div','set-row person'),logo=node('img'),text=node('div','set-text');
  logo.src='logo-mark.svg';logo.alt='';const version=node('small','','Free and open source');text.append(node('b','','LogicCut Studio'),version);
  window.__TAURI__?.app?.getVersion?.().then(v=>{version.textContent='Version '+v;}).catch(()=>{});
  row.append(logo,text);card.append(row);hostBox.append(card);
  if(native){const inside=node('section','set-group set-features');inside.append(node('h3','','Everything in this build'));hostBox.append(inside);guarded(()=>featureList.mount(inside))();}
  return {};
 }
 const usable=s=>!s.when||s.when();
 const rowsOf=s=>(s.groups?.()||[]).flatMap(g=>g.rows).filter(r=>!r.when||r.when());

 // ---- Controls
 function act(text,run,klass=''){const b=button(text,text,run);b.className=('set-button '+klass).trim();return b;}
 const choicesOf=r=>typeof r.choices==='function'?r.choices():r.choices;
 function radios(r,change){
  const drawn=r.kind==='cards',el=node('div',({cards:'set-cards '+(r.size||''),swatches:'set-swatches',pick:'set-pick'})[r.kind].trim()),name='set-choice-'+(++ids);
  el.setAttribute('role','radiogroup');el.setAttribute('aria-label',r.title);
  for(const [key,text] of choicesOf(r)){
   const item=node('label'),input=node('input');input.type='radio';input.name=name;input.value=key;input.onchange=guarded(()=>change(key));item.append(input);
   if(drawn){const pic=node('span','set-art');pic.append(r.draw(key));item.append(pic);}
   if(r.kind==='swatches'){item.title=text;item.dataset.color=key;item.append(node('i'),node('span','sr-only',text));}
   else item.append(node('span','',text));
   el.append(item);
  }
  el.put=v=>{for(const i of el.querySelectorAll('input'))i.checked=i.value===String(v);};
  return el;
 }
 function many(r,change){
  const el=node('div','set-many');el.setAttribute('role','group');el.setAttribute('aria-label',r.title);
  for(const [key,text] of choicesOf(r)){const item=node('label'),input=node('input');input.type='checkbox';input.value=key;input.onchange=guarded(()=>change([...el.querySelectorAll('input:checked')].map(i=>i.value)));item.append(input,node('span','',text));el.append(item);}
  el.put=v=>{const on=String(v).split(',');for(const i of el.querySelectorAll('input'))i.checked=on.includes(i.value);};
  return el;
 }
 function control(r,change){
  if(r.kind==='many')return many(r,change);
  if(['pick','cards','swatches'].includes(r.kind))return radios(r,change);
  if(r.kind==='flag'){const el=roomTools.flag(false,change);el.put=v=>{el.checked=!!v;};return el;}
  if(r.kind==='menu'){
   const el=node('span','set-menu'),s=roomTools.select(r.title,choicesOf(r),'',v=>change(v));el.append(s,roomTools.icon('M7 10l5 5 5-5'));let had=JSON.stringify(choicesOf(r));
   el.put=v=>{
    const next=choicesOf(r),same=JSON.stringify(next);
    if(same!==had){had=same;s.replaceChildren(...next.map(([k,t])=>new Option(t,k)));}
    if(![...s.options].some(o=>o.value===String(v)))s.add(new Option(String(v),String(v)));
    s.value=String(v);
   };
   return el;
  }
  if(r.kind==='number'){
   const el=node('span','set-number'),i=node('input');Object.assign(i,{type:'number',min:r.least,max:r.most,step:r.step||1});i.setAttribute('aria-label',r.title+', '+r.unit);
   i.onchange=guarded(async()=>{
    const n=i.valueAsNumber;
    if(!(n>=r.least&&n<=r.most)){el.put(r.value());throw Error('Enter a number from '+thousands(r.least)+' to '+thousands(r.most)+'.');}
    await change(n);
   });
   el.append(i,node('span','',r.unit));el.put=v=>{i.value=v??'';};return el;
  }
  if(r.kind==='do')return act(r.text,r.run);
  return r.kind==='key'?keyControl(r):r.make();
 }
 function row(r,g,why){
  const el=node(r.kind==='flag'?'label':'div','set-row '+r.kind+(r.quiet?' quiet':'')),text=node('div','set-text'),note=node('small');
  el.dataset.row=r.id;if(!r.quiet)text.append(node('b','',r.title),note);
  const entry={r,g,why,el,note};
  entry.control=control(r,async v=>{try{await r.change(v);}finally{delete entry.last;paint(entry);sync();}});
  if(r.kind==='flag')entry.control.setAttribute('aria-label',r.title);
  if(!r.quiet)el.append(text);el.append(entry.control);live.push(entry);
  return el;
 }
 function group(g){
  const rows=g.rows||[];if(!rows.length)return '';
  const el=node(g.fold?'details':'section','set-group'),card=node('div',g.bare?'set-bare':'set-card'),why=g.lock?node('p','set-lock'):null;
  if(g.title)el.append(node(g.fold?'summary':'h3','',g.title));
  if(g.note)el.append(node('p','set-about',g.note));
  if(why){why.hidden=true;el.append(why);}
  card.append(...rows.map(r=>row(r,g,why)));el.append(card);blocks.push([el,live.slice(-rows.length)]);return el;
 }
 // Writes only what changed, so an open list or a half typed number is left alone.
 function paint(e){
  const {r,g,why,note,control:c}=e,text=typeof r.note==='function'?r.note():r.note||'';
  e.el.hidden=!!r.when&&!r.when();
  if(note.textContent!==text)note.textContent=text;note.hidden=!text;
  if(r.value){const v=r.value();if(!('last' in e)||v!==e.last){e.last=v;c.put?.(v);}}
  const shut=g.lock?.()||r.lock?.()||'';
  if(e.shut===shut)return;
  e.shut=shut;c.title=shut;
  for(const i of [c,...c.querySelectorAll('input,select,button')])if('disabled' in i)i.disabled=!!shut;
  if(why){why.replaceChildren(roomTools.icon('M5 10h14v11H5zM8 10V7a4 4 0 0 1 8 0v3'),node('span','',shut));why.hidden=!shut;}
 }
 function repaint(){for(const e of live){delete e.last;paint(e);}}
 function sync(){
  if(!shown)return;
  // Something else opened a room, such as the chat. That is where the person is going.
  if(!held&&where()!==place)return close(false);
  for(const e of live)paint(e);
  for(const [el,rows] of blocks)el.hidden=rows.every(e=>e.el.hidden);
  part?.does?.sync?.();
  const reset=column.querySelector('.set-reset');if(reset)reset.disabled=!!now.resetOff?.();
 }

 // ---- The page
 function drop(){part?.does?.unmount?.();part=null;taking=offer=null;live=[];blocks=[];}
 // Notes the settings before a reset. Its answer, asked for after the reset, gives back only what
 // the reset changed, so a choice made later stays.
 function takeBack(){
  const parts=()=>[all(),all().layout,look()],before=parts().map(o=>({...o}));
  return ()=>{
   const changed=parts().map((o,i)=>Object.keys({...before[i],...o}).filter(k=>typeof (before[i][k]??o[k])!=='object'&&before[i][k]!==o[k]));
   return ()=>{
    parts().forEach((o,i)=>{for(const k of changed[i])if(k in before[i])o[k]=before[i][k];else delete o[k];});
    commandDesk.bindings();keep();
   };
  };
 }
 function draw(s,rowId){
  drop();now=s;
  if(rowId&&s.tabs)s.tab=s.groups().find(g=>g.rows.some(r=>r.id===rowId))?.tab||s.tab;
  const head=node('header','set-head'),title=node('h2','',s.title);title.tabIndex=-1;title.id='settingsTitle';head.append(title);
  if(s.reset){
   const reset=act(s.resetText||'Reset',async()=>{
    const back=await s.reset();repaint();sync();
    studioSidebar.undo(s.title+' is back to standard',guarded(async()=>{await back();repaint();sync();}),{stays:true});
   },'quiet set-reset');
   reset.title='Put '+s.title.toLowerCase()+' back to standard';head.append(reset);
  }
  column.replaceChildren(head);
  if(s.about)column.append(node('p','set-about lead',typeof s.about==='function'?s.about(s.tab):s.about));
  if(s.tabs){
   const tabs=radios({kind:'pick',title:'Which '+s.title.toLowerCase(),choices:s.tabs},tab=>{s.tab=tab;draw(s);column.querySelector('.set-tabs input:checked').focus({preventScroll:true});});
   tabs.classList.add('set-tabs');tabs.put(s.tab);column.append(tabs);
  }
  if(studioSafety.settingsReadOnly()){
   const warn=node('div','set-hint');warn.append(node('p','','Studio cannot write your settings file. Changes last until you close Studio.'),act('See files',()=>show('files')));column.append(warn);
  }
  if(s.mount){const hostBox=node('div','set-part');column.append(hostBox);part={host:hostBox,does:null};}
  column.append(...(s.groups?.()||[]).filter(g=>!g.tab||g.tab===s.tab).map(group).filter(Boolean));
  if(part){
   const mine=part;Promise.resolve(s.mount(mine.host)).then(does=>{mine.does=does||{};if(part!==mine)mine.does.unmount?.();}).catch(toast);
  }
  page.scrollTop=0;column.classList.remove('arrived');void column.offsetWidth;column.classList.add('arrived');
  for(const b of list.querySelectorAll('[data-section]'))b.setAttribute('aria-current',b.dataset.section===s.id?'page':'false');
  sync();if(rowId)reveal(rowId);
 }
 function reveal(id){
  const el=column.querySelector('[data-row="'+CSS.escape(id)+'"]');if(!el)return;
  const fold=el.closest('details');if(fold)fold.open=true;
  el.scrollIntoView({block:'center'});el.classList.add('found');setTimeout(()=>el.classList.remove('found'),1600);
  el.querySelector('input:checked,input:not([type=radio]),select,button,input')?.focus({preventScroll:true});
 }
 const icon=path=>roomTools.icon(path);
 function sectionList(){
  const parts=[];let last='';
  for(const s of sections.filter(usable)){
   if(s.group!==last){parts.push(node('div','set-label',s.group));last=s.group;}
   const b=button('',s.title,()=>show(s.id));b.dataset.section=s.id;b.className='set-item';b.append(icon(s.icon),node('span','',s.title));
   if(now)b.setAttribute('aria-current',s===now?'page':'false');parts.push(b);
  }
  list.replaceChildren(...parts);
 }
 const clean=text=>String(text||'').toLowerCase().normalize('NFKD').replace(/[^\p{L}\p{N}+]+/gu,' ').trim();
 function search(){
  const words=clean(find.value).split(' ').filter(Boolean);hits=[];spot=0;
  if(!words.length){find.removeAttribute('aria-activedescendant');return sectionList();}
  for(const s of sections.filter(usable)){
   const add=(title,row,text)=>{
    const name=clean(title),whole=clean(title+' '+text+' '+s.title);
    if(words.every(w=>whole.includes(w)))hits.push({s,row,title,rank:name.startsWith(words[0])?0:words.every(w=>name.includes(w))?1:2});
   };
   add(s.title,'',s.words);
   for(const r of rowsOf(s))add(r.title,r.id,[r.words,typeof r.note==='string'?r.note:'',...(Array.isArray(r.choices)?r.choices.map(c=>c[1]):[])].join(' '));
  }
  hits.sort((a,b)=>a.rank-b.rank);hits=hits.slice(0,40);
  list.replaceChildren(...(hits.length?hits.map((h,i)=>{
   const b=button('',h.title+', '+h.s.title,()=>pick(i));b.className='set-item hit';b.id='set-hit-'+i;b.tabIndex=-1;
   const text=node('span');text.append(node('b','',h.title),...(h.row?[node('small','',h.s.title)]:[]));b.append(icon(h.s.icon),text);return b;
  }):[node('p','set-none','Nothing called “'+find.value.trim()+'”.')]));
  mark();
 }
 // The app's own search finds each section and each setting as well.
 function commands(add){
  for(const s of sections.filter(usable)){
   const words=text=>[text,...String(text||'').split(' ')].join('|');
   add(s.title+' settings','Settings',()=>show(s.id),words(s.words),'','set:'+s.id);
   for(const r of rowsOf(s))if(!['key','own'].includes(r.kind))add(r.title+' · '+s.title,'Settings',()=>show(s.id,r.id),words(r.words),'','set:'+s.id+':'+r.id);
  }
 }
 function mark(){
  list.querySelectorAll('.hit').forEach((b,i)=>b.classList.toggle('at',i===spot));
  if(hits.length){find.setAttribute('aria-activedescendant','set-hit-'+spot);$('set-hit-'+spot).scrollIntoView({block:'nearest'});}else find.removeAttribute('aria-activedescendant');
 }
 function pick(i){const h=hits[i];if(!h)return;find.value='';hits=[];draw(h.s,h.row);sectionList();if(!h.row)$('settingsTitle').focus({preventScroll:true});}
 function build(){
  if(nav)return;
  nav=node('nav');nav.id='settingsNav';nav.setAttribute('aria-label','Settings');
  const top=node('div','set-top'),back=button('','Back to work',()=>close());back.className='set-back';back.title='Back to work · Esc';back.append(icon('M14.5 6l-6 6 6 6'),node('span','','Back to work'));top.append(back);
  // The empty part of this bar moves the window, as in the sidebar it stands on.
  top.onpointerdown=e=>{if(native&&e.button===0&&!e.target.closest('button'))native('studio_window_start_dragging').catch(toast);};
  top.ondblclick=e=>{if(native&&!e.target.closest('button'))native('studio_window_toggle_maximize').catch(toast);};
  const seek=node('label','set-find');find=node('input');find.type='search';find.placeholder='Search settings';find.autocomplete='off';find.spellcheck=false;find.setAttribute('aria-label','Search settings');find.oninput=search;
  seek.append(icon('M4 10.5a6.5 6.5 0 1 0 13 0 6.5 6.5 0 1 0-13 0M15.5 15.5 21 21'),find);
  list=node('div','set-list');nav.append(top,seek,list);
  page=node('section');page.id='settingsPage';page.setAttribute('aria-label','Settings');column=node('div','set-column');page.append(column);
  $('side').after(nav);$('workspace').prepend(page);
 }
 function show(id,rowId){
  if(panels.mode)return panels.post('settings',{section:id,row:rowId});
  if(!all())return;
  build();
  const s=sections.find(x=>x.id===id&&usable(x))||(now&&usable(now)?now:sections[0]);
  if(!shown){
   closePalette();closeContext();appMenu.close();setAside();closeModal();
   if(look().cinema)toggleCinema(false);
   if(studioSidebar.isFull())studioSidebar.fullScreen(false);
   from=openedBy();place=where();shown=true;
   root.classList.add('settings-open');nav.hidden=page.hidden=false;
   for(const k of ['side','deck','main'])$(k).inert=true;
   for(const v of document.querySelectorAll('#main video,#main audio'))if(!v.paused)v.pause();
   applyLayout();studioTabs.sync();timer=setInterval(sync,400);
  }
  find.value='';hits=[];draw(s,rowId);sectionList();
  if(!rowId&&!nav.contains(document.activeElement))list.querySelector('[aria-current=page]')?.focus({preventScroll:true});
 }
 function close(back=true){
  if(!shown)return;
  drop();shown=false;clearInterval(timer);
  root.classList.remove('settings-open');nav.hidden=page.hidden=true;
  for(const k of ['side','deck','main'])$(k).inert=false;
  applyLayout();studioTabs.sync();requestAnimationFrame(()=>{sources.draw(true);mixer.draw(true);fitPicture();});
  if(back)returnFocus(from);from=null;
 }

 // ---- Keys. Nothing pressed here may reach the rooms behind: no recording, no scene, no other
 // place. Escape and the search keys belong to the page, muting still works, and every other key
 // does only what the browser does with the focused control.
 const ownsKeys=()=>shown&&!!all()&&$('countdown').hidden&&$('modalBackdrop').hidden&&!document.querySelector('dialog[open]')&&!appMenu.isOpen();
 function guard(e){
  if(!ownsKeys())return;
  const at=sel=>e.target.closest?.(sel),text=shortcutText(e).toLowerCase(),keys=all().shortcuts,is=id=>keys[id]?.toLowerCase()===text;
  const strong=(e.ctrlKey||e.altKey||e.metaKey)&&!e.getModifierState('AltGraph'),typing=at('input:not([type=radio],[type=checkbox]),textarea,select,[contenteditable=true]');
  const app=Object.values(keys).some(k=>k?.toLowerCase()===text)||/^alt\+\d$/.test(text);
  const own=()=>{e.preventDefault();e.stopImmediatePropagation();};
  if(taking){own();return takeKey(e);}
  if(liveBoard.key(e))return;
  // Three things stay possible from here: search, the chat beside the page and a mute in a hurry.
  const open=(strong?['mute','palette','new_chat','ai','ai_alt','right_drawer']:typing&&!/^F\d/.test(e.key)?[]:['mute']).find(is);
  if(open){own();if(!e.repeat)guarded(actions[open])();return;}
  if(at('#aiPanel,#ask')||!$('askMenu').hidden){
   // The chat and the app's search keep their own keys. A shortcut for the rooms behind does nothing.
   if(strong&&app)own();return;
  }
  if(text==='ctrl+f'||e.key==='/'&&!typing&&!strong){own();find.focus();find.select();return;}
  if(part?.host.contains(e.target)&&!strong){
   // A part from another file answers its own keys. Everything outside it sees a key that is used.
   Object.defineProperty(e,'defaultPrevented',{configurable:true,value:true});
   part.host.addEventListener('keydown',ev=>{delete ev.defaultPrevented;},{capture:true,once:true});
   page.addEventListener('keydown',ev=>{ev.stopPropagation();if(ev.key==='Escape'&&!ev.defaultPrevented){ev.preventDefault();if(!part?.does?.back?.())close();}},{once:true});
   return;
  }
  e.stopImmediatePropagation();
  // The rest of the app does not see this key, so what it notes about every key is noted here.
  if(!['Control','Shift','Alt','Meta'].includes(e.key))mouseLast=false;
  if(strong){
   // The browser's own Save, Open and Print must not appear when the app's shortcut does nothing.
   if((app||/^ctrl\+[gopsu]$/.test(text))&&!(typing&&/^ctrl\+[acvxyz]$/.test(text)))e.preventDefault();
   return;
  }
  // A held Enter must not press Record again and again.
  if(e.repeat&&e.key==='Enter'&&at('button'))e.preventDefault();
  if(e.isComposing)return;
  const step={ArrowDown:1,ArrowUp:-1}[e.key];
  if(e.target===find){
   if(step&&hits.length){e.preventDefault();spot=(spot+step+hits.length)%hits.length;return mark();}
   if(e.key==='Enter'){e.preventDefault();return pick(spot);}
   if(e.key==='Escape'&&find.value){e.preventDefault();find.value='';return search();}
  }
  if(e.key==='Escape'){
   e.preventDefault();
   if(offer){offer=null;return repaint();}
   // The first press leaves a field and takes back what was typed in it.
   if(typing&&typing.matches('input')&&page.contains(typing)){
    const entry=live.find(x=>x.el.contains(typing));
    if(entry?.r.value){delete entry.last;paint(entry);}else typing.value=typing.defaultValue;
    return typing.blur();
   }
   return close();
  }
  const items=[...list.querySelectorAll('[data-section]')],i=items.indexOf(document.activeElement);
  if(step&&i>=0){e.preventDefault();items[(i+step+items.length)%items.length].focus();}
 }
 addEventListener('keydown',guard,true);
 // A press anywhere else ends the wait for new keys.
 addEventListener('pointerdown',e=>{if(taking&&!e.target.closest?.('.set-key')){taking=null;repaint();}},true);

 // ---- What the rest of the app asks of the page
 // Runs with every change of layout, in every window.
 function apply(){
  const s=all(),a=look();
  root.dataset.motion=s.motion||'';root.dataset.contrast=s.contrast||'';
  if(a.themeAuto&&!panels.mode)a.theme=windowsLight.matches?'light':'dark';
 }
 windowsLight.addEventListener('change',()=>{if(typeof state!=='undefined'&&state.settings?.appearance?.themeAuto&&!panels.mode)keep();});
 return {open:show,close,leave:()=>{if(shown&&!held)close(false);},isOpen:()=>shown,taking:()=>!!taking,ownsKeys,focus:()=>$('settingsTitle').focus({preventScroll:true}),apply,restore,remember,commands,
  keyName:id=>keyNames[id]||id,
  countdown,counts,startRoom:()=>all().startRoom||look().room,replay:()=>({max_seconds:replaySeconds(),max_mb:replayMemory()}),
  sections:()=>sections.filter(usable).map(s=>({id:s.id,title:s.title,rows:rowsOf(s)})),usualKeys};
})();
