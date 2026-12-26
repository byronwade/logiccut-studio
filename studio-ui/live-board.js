'use strict';
// The live board: the buttons right under the picture of Record & live. One press or one key does the thing,
// a second press takes it back, and each button can be changed where it is, also while viewers watch.
//
// A button (tile) is {id,kind,name,key,…}:  screen: 'break' 'start' 'end' 'scene', and the name of its scene
//                                           action: what it does, one of ACTIONS
// A kind that this version does not know is kept as it is, so a newer Studio finds it again.
const liveBoard=(()=>{
 const MOST=40,WIDTH=164,GAP=8,SIDE=12,DONE=76; // DONE: the place of “Done” while the board is changed
 const icons={clock:'M3 12a9 9 0 1 0 18 0 9 9 0 1 0-18 0M12 7v5l4 2',flag:'M5 21V4M5 5h13l-3 4 3 4H5',back:'M4 5v6h6M4 11a8 8 0 1 1 2 7',
  sound:'M4 9.5v5h4l5 4v-13l-5 4zM16.5 9.5q2 2.5 0 5M19 7q4 5 0 10',replay:'M3.5 12a8.5 8.5 0 1 0 2.6-6.1M3.5 4v4.5H8M12 8v4.5l3 1.8',
  next:'M19 5v14M5 5l11 7-11 7z',before:'M5 5v14M19 5L8 12l11 7z',mask:'M4 7q8-5 16 0v4q-2 10-8 10T4 11zM7 10l2 1m8-1-2 1m-5 4q2 2 4 0',odd:'M4 5h16v14H4z',
  mute:'M9 6a3 3 0 1 1 6 0v6a3 3 0 0 1-6 0zM5 11a7 7 0 0 0 14 0M12 18v3M4 3l16 18'};
 const SCREENS={break:['Be right back','pause'],start:['Starting soon',icons.clock],end:['Stream ending',icons.flag]};
 const ACTIONS=()=>({silence:['Mute everything',appAudio.muteIcon],'mute-mic':['Mute microphones',icons.mute],'mute-call':['Mute Discord',appAudio.callIcon],
  clip:['Save replay',icons.replay],mark:['Mark this moment','mark'],next:['Next scene',icons.next],back:['Previous scene',icons.before],voice:['Character',icons.mask]});
 // These work at any moment: while somebody types, in the countdown, and during a break.
 const SAFE=['break','silence','mute-mic'],RESTING=[...SAFE,'mark'];

 // ---- The keys. One list for the buttons, the small window and Settings
 // The keys of the soundboard stand in the same list, as long as it is on.
 const SHOW=[['break','Be right back','Ctrl+Shift+B'],['silence','Mute everything','Ctrl+Shift+F10'],['mute-call','Mute Discord and PC sound','Ctrl+Shift+D'],
  ['mute-mic','Mute microphones','Ctrl+Shift+M'],['clip','Save replay','Ctrl+Shift+L'],['mark','Mark this moment','Ctrl+Shift+H'],['next','Next scene',''],
  ['back','Previous scene',''],['take','Show the next scene now',''],['pads-stop','Stop all sounds','Ctrl+Shift+X'],...Array.from({length:9},(_,i)=>['shot-'+(i+1),'Scene '+(i+1),''])];
 // The program knows only these names for keys that work in other apps. A button of the board borrows one that is free.
 const NAMES=[...SHOW.map(([id])=>id),...Array.from({length:9},(_,i)=>'pad-'+(i+1))];
 const MEMORY='logiccut.live.console.v1',LAST='logiccut.live.board.v1',SHARED='logiccut.live.keys.v1';
 let prefs={keys:{},hidden:false},tiles=[],skipped=[],board=null,rack=null,plus=null,done=null,editing=false,moving=null,taking=null,open=null;
 let outside=false,slots={},failed=[],left=[],queue=Promise.resolve(),again=0,drawn='',came=new Map(),showing='',mine='',since=0,clock=0,arrived=null;
 const els=new Map();
 const typing=el=>!!el?.closest?.('input:not([type=checkbox],[type=radio],[type=range]),textarea,select,[contenteditable=true]');
 const same=(a,b)=>!!a&&!!b&&a.toLowerCase()===b.toLowerCase();
 const sceneOf=n=>state.studio?.scenes.find(s=>s.name===n);
 // A button whose thing has a key of its own in Settings uses that one. All others carry theirs.
 const fixed=t=>t.kind==='screen'&&t.screen==='break'?'break':t.kind==='action'&&t.action!=='voice'?t.action:'';
 const keyId=t=>fixed(t)||'tile:'+t.id;
 const rows=()=>[...SHOW.filter(([id])=>id!=='pads-stop'||soundboard.on()).map(([id,name,base])=>({id,name,base,key:prefs.keys[id]??base,group:id.startsWith('shot-')?'Scenes':id==='pads-stop'?'Sounds':'Live'})),
  ...tiles.filter(t=>!fixed(t)).map(t=>({id:'tile:'+t.id,name:nameOf(t),base:t.key||'',key:t.key||'',group:'Board'})),...soundboard.keys()];
 const studioKey=text=>{const id=Object.entries(state.settings?.shortcuts||{}).find(([,k])=>same(k,text))?.[0];return id?settingsPage.keyName(id):'';};
 // The keys as they work now. Studio's own keys win, then the first one in the list.
 function working(){
  const used=new Set(Object.values(state.settings?.shortcuts||{}).map(k=>String(k||'').toLowerCase()));
  return new Map(rows().filter(r=>{const k=r.key.toLowerCase();return k&&!used.has(k)&&used.add(k);}).map(r=>[r.id,r.key]));
 }
 function chord(e){
  const k=String(e.code||'').replace(/^Digit|^Key/,'');
  if(!/^(?:[A-Z0-9]|F(?:[1-9]|1[013-9]|2[0-4]))$/.test(k)||!e.ctrlKey&&!e.altKey||e.metaKey||k==='F4'&&e.altKey||e.getModifierState?.('AltGraph'))return '';
  return [e.ctrlKey&&'Ctrl',e.altKey&&'Alt',e.shiftKey&&'Shift',k].filter(Boolean).join('+');
 }
 // Never Ctrl+Shift+0: Windows can keep it for the input language.
 function freeKey(){
  const used=new Set([...Object.values(prefs.keys),...rows().map(r=>r.key),...Object.values(state.settings?.shortcuts||{}),...movieModel.keyMap(state.settings?.movieShortcuts||{},state.settings?.shortcuts).occupied.keys()].filter(Boolean).map(k=>k.toLowerCase()));
  for(const start of ['Ctrl+Shift+','Ctrl+Alt+'])for(let n=1;n<10;n++)if(!used.has((start+n).toLowerCase()))return start+n;
  return '';
 }
 function remember(){
  localStorage.setItem(MEMORY,JSON.stringify(prefs));share();
 }
 // Studio's separate windows look here which keys belong to the board.
 let shared='';
 function share(){
  const text=JSON.stringify([...working()].map(([id,key])=>[key,SAFE.includes(id)]));
  if(text!==shared){shared=text;localStorage.setItem(SHARED,text);}
  soundboard.render();
 }
 // Every change of a key goes through here, from Settings and from the small window.
 async function saveKeys(change){
  const keysBefore={...prefs.keys},tilesBefore=[...tiles,...soundboard.own()].map(t=>[t,t.key]);
  let own=false;
  for(const [id,text] of Object.entries(change)){
   const t=id.startsWith('tile:')?tiles.find(t=>'tile:'+t.id===id):id.startsWith('sound:')?soundboard.find(id):null;
   if(t){own=own||(t.key||'')!==text;t.key=text;}else if(NAMES.includes(id))prefs.keys[id]=text;
  }
  if(outside)try{
   await register();
   const lost=Object.values(change).find(k=>failed.includes(k));if(lost)throw Error('Another program already uses '+lost+'. Choose another key.');
  }catch(e){
   prefs.keys=keysBefore;for(const [t,key] of tilesBefore)t.key=key;
   await register().catch(()=>{});throw e;
  }
  remember();if(own)touch();else paint();
 }
 // Keys that work while a game or another program is in front. One key that belongs to another program must not stop the others.
 function register(){
  queue=queue.catch(()=>{}).then(async()=>{
   slots={};failed=[];left=[];
   if(!native)return;
   if(!outside)return native('studio_hotkeys',{bindings:[]});
   const list=[...working()],free=NAMES.filter(n=>!list.some(([id])=>id===n)),bindings=[];
   for(const [id,key] of list){
    const action=NAMES.includes(id)?id:free.shift();
    if(!action){left.push(key);continue;}
    slots[action]=id;bindings.push({action,key});
   }
   try{
    if(!bindings.length)throw Error('Give a button a key first.');
    for(;;)try{return await native('studio_hotkeys',{bindings});}catch(e){
     const at=bindings.findIndex(b=>String(e.message||e).startsWith(b.key+' '));
     if(at<0||bindings.length<2)throw e;
     failed.push(bindings.splice(at,1)[0].key);
    }
   }catch(e){outside=false;slots={};await native('studio_hotkeys',{bindings:[]}).catch(()=>{});throw e;}
  });
  return queue;
 }
 const limits=()=>[failed.length?failed.join(', ')+(failed.length>1?' belong':' belongs')+' to another program and work'+(failed.length>1?'':'s')+' only in Studio.':'',
  left.length?'Only '+NAMES.length+' keys can work in other apps. '+left.join(', ')+(left.length>1?' work':' works')+' only in Studio.':''].filter(Boolean).join(' ');
 async function turn(on){
  outside=on;
  try{await register();}finally{open?.sync();}
  if(on&&limits())toast(limits());
 }
 const keys={list:rows,key:id=>rows().find(r=>r.id===id)?.key||'',on:()=>outside,turn,save:saveKeys,limits,
  now:working,studio:studioKey,holder(text,except=''){return rows().find(r=>r.id!==except&&same(r.key,text))||null;},
  read(e){const text=chord(e);if(!text)throw Error('Use Ctrl or Alt with a letter, a number or a function key.');return text;}};
 // One press of a key inside Studio. Says whether the key belonged to the board.
 function key(e){
  if(taking)return take(e);
  const text=chord(e);
  if(!text||e.isComposing||e.defaultPrevented)return false;
  const counting=!$('countdown').hidden;
  let id='',safe=false;
  if(panels.mode){
   let list=[];try{list=JSON.parse(localStorage.getItem(SHARED)||'[]');}catch{}
   const hit=list.find(([k])=>same(k,text));if(!hit)return false;
   [id,safe]=hit;
  }else{
   id=[...working()].find(([,k])=>same(k,text))?.[0];if(!id)return false;
   safe=SAFE.includes(id);
  }
  if(!safe&&(counting||typing(e.target)))return false;
  e.preventDefault();e.stopImmediatePropagation();
  if(!e.repeat)if(panels.mode)panels.post('board-key',{key:id});else guarded(()=>run(id))();
  return true;
 }
 function run(id){
  if(!state.studio||panels.mode||projectDesk.loading())return;
  const t=id.startsWith('tile:')?tiles.find(t=>'tile:'+t.id===id):null;
  if(t)return $('countdown').hidden?press(t):undefined;
  if(id.startsWith('sound:'))return soundboard.run(id);
  return streamer.dispatch(id);
 }
 // A key pressed while another program is in front.
 function fromOutside(name){
  const id=slots[name]||name;if(!outside)return;
  // The program took this key before the page could see it. A field that waits for new keys gets it all the same.
  if(taking||settingsPage.taking()){
   const [k,...held]=(working().get(id)||'').split('+').reverse(),code=/^\d$/.test(k)?'Digit'+k:/^[A-Z]$/.test(k)?'Key'+k:k;
   return void document.body.dispatchEvent(new KeyboardEvent('keydown',{key:k,code,ctrlKey:held.includes('Ctrl'),altKey:held.includes('Alt'),shiftKey:held.includes('Shift'),bubbles:true,cancelable:true}));
  }
  if(!(typing(document.activeElement)&&document.hasFocus()&&!SAFE.includes(id)))guarded(()=>run(id))();
 }
 // A key pressed in one of Studio's separate windows.
 function fromWindow(text){const id=[...working()].find(([,k])=>same(k,text))?.[0];if(id)guarded(()=>run(id))();}

 // ---- What is on the board
 function nameOf(t){
  if(t.kind==='screen')return t.name||(t.screen==='scene'?t.scene||'Scene':SCREENS[t.screen][0]);
  return t.name||(t.kind==='action'?ACTIONS()[t.action][0]:'New button');
 }
 const known=t=>t.kind==='screen'&&(t.screen==='scene'||!!SCREENS[t.screen])||t.kind==='action'&&!!ACTIONS()[t.action];
 const make=(kind,more,key)=>({id:crypto.randomUUID(),kind,...more,...(key===undefined?{}:{key})});
 // Two buttons for the same thing help nobody, so the menus offer only what is missing.
 const has=more=>tiles.some(t=>Object.entries(more).every(([k,v])=>t[k]===v));
 function starting(chosen){
  const list=[],add=(kind,more)=>{const t=make(kind,more);if(!fixed(t)){tiles=list;t.key=freeKey();}list.push(t);};
  if(chosen){
   for(const id of chosen){
    if(id==='break')add('screen',{screen:'break'});
    else if({mic:1,discord:1,record:1,avatar:1}[id])add('action',{action:{mic:'mute-mic',discord:'mute-call',record:'mark',avatar:'voice'}[id]});
   }
  }else{
   add('screen',{screen:'start'});add('screen',{screen:'break'});add('screen',{screen:'end'});add('action',{action:'mark'});
  }
  return list;
 }
 const clean=t=>{const {id,kind,...more}=structuredClone(t);return {id:typeof id==='string'?id:crypto.randomUUID(),kind:String(kind||''),...more,key:typeof more.key==='string'?more.key:''};};
 const serialize=()=>({v:1,tiles:structuredClone(tiles),skipped:[...skipped]});
 // data: the board of the project. Without it the project is older than the board: the buttons
 // that the person had chosen for the old line are the first board.
 // Sounds that are still among them move to the soundboard (soundboard.restore).
 function restore(data){
  // Two projects can have a button with the same name inside. Each gets new ones, and a small window of the old project closes.
  if(open)closeModal();
  els.clear();came.clear();mine=showing='';since=0;editing=false;open=moving=taking=arrived=null;
  const list=Array.isArray(data?.tiles)?data.tiles.filter(t=>t&&typeof t==='object'&&t.kind!=='sound').slice(0,MOST).map(clean):null;
  skipped=Array.isArray(data?.skipped)?data.skipped.filter(v=>typeof v==='string'):[];
  tiles=list||[];
  if(!list){
   tiles=starting(prefs.chosen&&Array.isArray(prefs.visible)?prefs.visible:null);
  }
  keep();drawn='';render();changed();
 }
 // What a person used of the old sounds before there was a live board.
 const before=()=>({shown:!!prefs.chosen&&Array.isArray(prefs.visible)&&prefs.visible.includes('pad'),key:n=>prefs.keys['pad-'+(n+1)]||''});
 // The next new project starts with this board and its sounds.
 function keep(){localStorage.setItem(LAST,JSON.stringify(streamer.serialize()));}
 function last(){try{return JSON.parse(localStorage.getItem(LAST)||'null')||undefined;}catch{return undefined;}}
 function changed(){
  share();
  if(!outside)return;
  clearTimeout(again);again=setTimeout(guarded(async()=>{await register();if(limits())toast(limits());}),400);
 }
 function renew(){keep();changed();render();}
 function touch(){projectDesk.touch();renew();}

 // ---- What one press does
 async function press(t){
  if(!state.studio||projectDesk.loading())return;
  const why=locked(t);if(why)return toast(why);
  if(!known(t))return toast('This button needs a newer Studio.');
  if(t.kind==='action')return t.action==='voice'?character():t.action==='clip'&&!state.replay?$('replayButton').click():streamer.dispatch(t.action,true);
  if(t.screen==='break')return streamer.dispatch('break');
  return screen(t);
 }
 function locked(t){
  if(!streamer.breakActive()||RESTING.includes(fixed(t)))return '';
  return 'End the break first.';
 }
 const target=t=>sceneOf(t.scene)||(t.screen==='end'?sceneOf('Stream ending')||sceneOf('Thanks for watching'):t.screen==='start'?sceneOf('Starting soon'):null);
 let building=false,waiting=false;
 async function screen(t){
  if(building||waiting)return;
  // A scene change that is just ending must not swallow this press.
  waiting=true;try{await director.still();}finally{waiting=false;}
  const now=current();if(!now||!tiles.includes(t))return;
  let to=target(t);
  if(to&&to.id===now.id){
   const back=[came.get(t.id),director.before()].find(n=>n&&n!==now.name&&sceneOf(n));
   if(!back)return toast('Nothing was showing before “'+now.name+'”. Choose the next scene on the left.');
   mine=back;return director.go(back,{action:'switch'});
  }
  if(!to&&t.screen==='scene')return change(t);
  if(!to){
   // Made only now, and ready before viewers see it.
   building=true;const stay=projectDesk.stay();
   try{to=await streamSetup.card(t.screen);stay();t.scene=to.name;touch();}finally{building=false;}
  }
  if(!to.items.some(i=>i.transform.visible))throw Error('“'+to.name+'” is empty. Add something to it first.');
  const from=current().name;came.set(t.id,from);mine=to.name;
  try{return await director.go(to.name,{action:'switch'});}catch(e){came.delete(t.id);throw e;}
 }
 const figure=()=>current()?.items.find(i=>webGraphics.is(i.source)&&i.source.settings?.template==='voice');
 async function character(){
  const s=current(),i=figure();if(!s)return;
  if(!i)return sourceLibrary.sure({text:'Add a talking character to “'+s.name+'”?',scene:s},()=>streamer.voice(s));
  await tool('obs_set_scene_item_state',{scene:s.name,source:i.source.name,state:{visible:!i.transform.visible}});await fullRefresh();
 }

 // ---- How a button looks now
 const time=ms=>{const s=Math.max(0,Math.floor(ms/1000)),h=Math.floor(s/3600);return (h?h+':'+String(Math.floor(s/60)%60).padStart(2,'0'):Math.floor(s/60))+':'+String(s%60).padStart(2,'0');};
 function look(t,live){
  const v={icon:icons.odd,name:nameOf(t),line:live.keys.get(keyId(t))||'',state:'',lock:locked(t),title:'',quiet:''};
  const on=(icon,name,ms)=>{v.state='on';v.icon=icon;if(name)v.name=name;if(ms!=null)v.line=time(ms);};
  const setUp=(line,state='unset')=>{v.state=state;v.line=line;};
  if(!known(t)){v.name=t.name||'New button';v.quiet='This button needs a newer Studio.';v.line='';return v;}
  if(t.kind==='screen'){
   const to=target(t),here=!!to&&to.id===live.scene;
   v.icon=SCREENS[t.screen]?.[1]||'scene';
   if(t.screen==='break'){
    v.title='Shows a break screen and mutes everything';
    // Lit only when viewers really see it. Until then it says that the press counted.
    if(streamer.breakOn())on(icons.back,'End break',live.on);else if(streamer.breakActive())v.line='One moment';
   }else if(!to&&t.screen==='scene')setUp(t.scene?'Choose again':'Choose a scene',t.scene?'lost':'unset');
   else if(here){on(icons.back,'',live.on);v.title='Showing. Press to go back to the scene from before';}
   else v.title=to?'Shows “'+to.name+'”':'Makes this screen and shows it';
  }else{
   [,v.icon]=ACTIONS()[t.action];
   const mics=live.mics;
   if(t.action==='silence'){
    if(streamer.silenced()&&!streamer.breakActive())on(icons.sound,t.name||'Unmute everything');else if(!live.heard&&!streamer.breakActive())v.quiet='Nothing can be heard now.';
   }else if(t.action==='mute-mic'){
    if(!mics.length){if(!streamer.breakActive())setUp('Add a microphone');}
    else if(!mics.some(appAudio.audible)&&!streamer.breakActive())on('mic',t.name||(mics.length>1?'Unmute mics':'Unmute mic'));
    else if(mics.length===1)v.name=t.name||'Mute microphone';
   }else if(t.action==='mute-call'){
    const calls=appAudio.callSources();
    if(!calls.length)setUp('Add Discord');
    else if(!calls.some(appAudio.audible)&&!appAudio.risk().length)on(appAudio.callIcon,t.name||'Discord is muted');
   }else if(t.action==='clip'){if(!state.replay)setUp('Turn on Instant replay');}
   else if(t.action==='mark'){if(!state.studio.recording?.active)v.quiet='Works while you record.';}
   else if(t.action==='voice'&&figure()?.transform.visible)on(icons.mask,t.name||'Hide character');
  }
  return v;
 }
 function build(t){
  const el=node('div','board-tile'),b=button('','',e=>tap(t,e)),more=button('','',()=>change(t)),cut=button('','',()=>remove(t));
  el.dataset.tile=t.id;b.className='board-press';more.className='board-more';cut.className='board-cut';
  more.append(roomTools.icon('more'));cut.append(roomTools.icon('M6 12h12'));
  // Its text is only the name. The key or the time stands under it through data-line.
  const label=node('span','board-name');
  b.append(label);el.append(b,more,cut);
  if(fixed(t)==='break')b.id='solo-break';
  el.oncontextmenu=e=>{e.preventDefault();e.stopPropagation();if(!moving&&!open)change(t);};
  drag(el,t);
  const o={el,b,more,cut,label,icon:null,last:'',pressed:0,held:false};els.set(t.id,o);return o;
 }
 function dress(t,live){
  const o=els.get(t.id)||build(t),v=look(t,live),text=JSON.stringify([v,editing]);
  if(o.last===text)return o;
  o.last=text;
  const {el,b}=o;
  // Switched on by its key while it was scrolled away: it comes into sight, because the next press takes it back.
  if(v.state==='on'&&el.dataset.state!=='on')arrived=o;
  if(o.icon!==v.icon){o.icon=v.icon;b.querySelector('svg')?.remove();b.prepend(roomTools.icon(v.icon));}
  if(o.label.textContent!==v.name)o.label.textContent=v.name;
  el.toggleAttribute('data-pin',t.kind==='action'&&t.action==='silence');el.dataset.state=v.state;el.classList.toggle('quiet',!!(v.quiet||v.lock));
  b.dataset.line=v.line;
  const why=v.lock||v.quiet,hint=why||v.title,shown=live.keys.get(keyId(t));
  b.title=why?why+(shown?' '+shown:''):[v.name,hint,v.line!==shown&&shown].filter(Boolean).join(' · ');
  b.setAttribute('aria-label',editing?'Change '+v.name:[v.name,['unset','lost'].includes(v.state)&&v.line].filter(Boolean).join('. '));
  if(!editing&&why)b.setAttribute('aria-disabled','true');else b.removeAttribute('aria-disabled');
  if(['silence','break','mute-mic','mute-call'].includes(fixed(t))||t.kind==='screen')b.setAttribute('aria-pressed',String(v.state==='on'));else b.removeAttribute('aria-pressed');
  if(shown)b.setAttribute('aria-keyshortcuts',shown.replace('Ctrl','Control'));else b.removeAttribute('aria-keyshortcuts');
  o.more.setAttribute('aria-label','Change '+v.name);o.more.title='Change this button';
  o.cut.setAttribute('aria-label','Remove '+v.name);o.cut.title='Remove';
  return o;
 }
 // The buttons are made once and then only change. A press, the focus and a drag survive every news from the program.
 function render(){
  if(!board||!state.studio)return;
  // During a break the way back is always here, also when somebody removed its button or hid the board.
  const list=[...tiles.filter(t=>!t.auto||appAudio.callSources().length)];
  if(streamer.breakActive()&&!list.some(t=>fixed(t)==='break'))list.unshift(away);
  board.hidden=prefs.hidden&&!streamer.breakActive()&&!editing;
  board.classList.toggle('editing',editing);done.hidden=!editing;
  const live={keys:working(),scene:current()?.id,on:since?performance.now()-since:0,mics:streamer.mics(),heard:streamer.heard()};
  const want=list.map(t=>dress(t,live).el);
  if(!moving){
   const now=[...rack.querySelectorAll('.board-tile')];
   if(want.length!==now.length||want.some((el,i)=>el!==now[i])){
    for(const el of now)if(!want.includes(el))el.remove();
    want.forEach((el,i)=>{if(plus.parentElement.children[i]!==el)plus.parentElement.insertBefore(el,plus.parentElement.children[i]||null);});
   }
   for(const id of [...els.keys()])if(!list.some(t=>t.id===id))els.delete(id);
  }
  soundboard.sync();fit();rove();
  if(arrived&&!moving){const o=arrived;arrived=null;reveal(o.el);}
  clearTimeout(clock);
  if(!board.hidden&&want.some(el=>el.dataset.state==='on'))clock=setTimeout(paint,250);
 }
 const paint=()=>{if(state.room==='live'&&!panels.mode)render();};
 const away={id:'away',kind:'screen',screen:'break'};
 function update(){
  if(panels.mode||!state.studio)return;
  const now=current()?.name||'',key=now+(streamer.breakActive()?'*':'');
  if(key!==showing){
   // Somebody went on in another way, so the way back from before is no longer true.
   if(now!==mine&&showing.replace('*','')!==now)came.clear();
   mine='';showing=key;since=performance.now();
  }
  // A call in the project is private until somebody wants it. Its mute button comes by itself, as it always did.
  if(!skipped.includes('mute-call')&&!has({action:'mute-call'})&&appAudio.callSources().length&&!prefs.chosen){tiles.push(make('action',{action:'mute-call',auto:true}));drawn='';}
  paint();
 }

 // ---- Its size. The picture keeps its own, as long as the window is not very low
 const reveal=el=>el.scrollIntoView({block:'nearest',inline:'nearest',behavior:calm()?'auto':'smooth'});
 // “Mute everything” is for an emergency. When not all buttons fit, it is the first one and stays while the others scroll.
 const pinned=el=>board.classList.contains('over')&&el?.matches('[data-pin]');
 let columns=1,wide=0;
 const columnsIn=room=>Math.max(1,Math.floor((room+GAP)/(WIDTH+GAP)));
 function fit(){
  const view=board.parentElement;if(!view?.clientWidth)return;
  const [fw,fh]=roomTools.frame(),dual=state.studio?.studio?.transitions?.studio_mode===true;
  let height=view.clientHeight;
  for(const el of view.children)if(el!==board&&el.id!=='liveMonitor')height-=el.offsetHeight;
  const free=height-Math.min(height,view.clientWidth/(dual?2:1)*fh/fw),n=rack.querySelectorAll('.board-tile').length;
  const room=view.clientWidth-2*SIDE-(editing?DONE:0),own=n*(WIDTH+GAP)+48>room,long=own||soundboard.long(room,WIDTH+GAP),two=free>=128&&long,over=two?n+1>columnsIn(room)*2:own;
  columns=columnsIn(room);
  board.style.setProperty('--tile',Math.floor((room-(columns-1)*GAP)/columns)+'px');
  board.dataset.rows=two?'2':'1';board.classList.toggle('low',free<72);board.classList.toggle('over',over);
  // The third row shows its upper edge, where the picture leaves room for it.
  board.classList.toggle('peek',two&&(over||soundboard.more(columns))&&free>=136);
  // In two rows “Mute everything” has the first column for itself.
  if(two&&over&&rack.querySelector('[data-pin]'))columns=Math.max(1,columns-1);
  edges();
  if(wide!==room){wide=room;const on=rack.querySelector('.board-tile[data-state=on]:not([data-pin])');if(on)reveal(on);}
 }
 function edges(){
  const list=board.firstElementChild,x=list.scrollLeft,y=list.scrollTop,pin=rack.querySelector('[data-pin]');
  board.style.setProperty('--pin',pin&&pinned(pin)?SIDE+pin.offsetWidth+'px':'0px');
  board.classList.toggle('more-left',x>2);board.classList.toggle('more-right',list.scrollWidth-list.clientWidth-x>2);
  const two=board.dataset.rows==='2';board.classList.toggle('more-up',two&&y>2);board.classList.toggle('more-down',two&&list.scrollHeight-list.clientHeight-y>2);
 }

 // ---- Pressing, keyboard and moving
 function tap(t,e){
  const o=els.get(t.id),now=performance.now();
  if(o?.held){o.held=false;return;}
  if(editing)return change(t);
  // The second half of a double press belongs to the first.
  if(now-(o?.pressed||-1e3)<300)return;
  if(o)o.pressed=now;
  return press(t);
 }
 const stops=()=>{
  const all=[...rack.querySelectorAll('.board-press'),plus,...(editing?[done]:[])],first=all.findIndex(b=>pinned(b.parentElement));
  if(first>0)all.unshift(...all.splice(first,1));return all;
 };
 // One stop for the Tab key. The arrows go from button to button.
 function rove(){
  const all=stops(),at=all.find(b=>b===document.activeElement||b.parentElement.contains(document.activeElement)&&b.parentElement.matches('.board-tile'))||all.find(b=>b.tabIndex===0)||all[0];
  for(const b of all){
   const mineNow=b===at;b.tabIndex=mineNow?0:-1;
   const o=b.parentElement.matches('.board-tile')&&b.parentElement;if(o)for(const x of o.querySelectorAll('.board-more,.board-cut'))x.tabIndex=mineNow?0:-1;
  }
 }
 function walk(e){
  const tile=e.target.closest('.board-tile'),t=tile&&tiles.find(t=>t.id===tile.dataset.tile);
  if(t&&(e.key==='ContextMenu'||e.key==='F10'&&e.shiftKey&&!e.ctrlKey)){e.preventDefault();e.stopPropagation();return void change(t);}
  if(e.key==='Escape'&&editing){e.preventDefault();e.stopPropagation();return edit(false);}
  if(e.ctrlKey||e.metaKey||e.shiftKey)return;
  const all=stops(),at=all.findIndex(b=>b===e.target||tile&&b.parentElement===tile);if(at<0)return;
  const across=board.dataset.rows==='2'?columns:0;
  const to={ArrowRight:at+1,ArrowLeft:at-1,ArrowDown:across?at+across:-1,ArrowUp:across?at-across:-1,Home:0,End:all.length-1}[e.key];
  if(to==null)return;
  e.preventDefault();e.stopPropagation();
  if(e.altKey){if(t&&!pinned(tile))move(t,tiles.indexOf(t)+(to-at));}
  else if(all[to]){for(const b of all)b.tabIndex=-1;all[to].tabIndex=0;all[to].focus();rove();}
 }
 function move(t,to){
  const from=tiles.indexOf(t);if(from<0||to<0||to>=tiles.length||from===to)return;
  const before=[...tiles],stay=projectDesk.stay(),focus=document.activeElement;
  tiles.splice(from,1);tiles.splice(to,0,t);touch();focus?.focus?.({preventScroll:false});
  studioSidebar.undo('“'+nameOf(t)+'” moved',guarded(()=>{stay();const rest=tiles.filter(x=>!before.includes(x));tiles=[...before.filter(x=>tiles.includes(x)),...rest];touch();}));
 }
 const calm=()=>document.documentElement.dataset.motion==='less'||matchMedia('(prefers-reduced-motion:reduce)').matches;
 // The window keeps the browser's own dragging for files, so this one follows the pointer itself.
 function drag(el,t){
  el.addEventListener('pointerdown',e=>{
   if(e.button!==0||moving||t===away||e.target.closest('.board-more,.board-cut'))return;
   const id=e.pointerId,start={x:e.clientX,y:e.clientY},touching=e.pointerType==='touch',o=els.get(t.id);
   const before=[...tiles];let base=null,held=0;
   // A long press opens the settings of the button. The rest of that press does nothing.
   if(touching&&!editing)held=setTimeout(()=>{finish();if(o)o.held=true;setTimeout(()=>{if(o)o.held=false;},900);change(t);},450);
   const place=e=>{el.style.transform=`translate(${Math.round(e.clientX-start.x-base.x)}px,${Math.round(e.clientY-start.y-base.y)}px)`;};
   const go=e=>{
    if(e.pointerId!==id)return;
    if(!tiles.includes(t))return finish();
    if(!moving){
     if(Math.hypot(e.clientX-start.x,e.clientY-start.y)<(touching?10:4))return;
     clearTimeout(held);if(touching&&!editing||pinned(el))return finish();
     moving=t;base={x:0,y:0};el.classList.add('moving');board.classList.add('sorting');el.setPointerCapture(id);
    }
    place(e);
    const list=board.firstElementChild,box=list.getBoundingClientRect();
    if(e.clientX>box.right-24)list.scrollBy(12,0);else if(e.clientX<box.left+24)list.scrollBy(-12,0);
    if(e.clientY>box.bottom-14)list.scrollBy(0,8);else if(e.clientY<box.top+14)list.scrollBy(0,-8);
    const over=[...rack.querySelectorAll('.board-tile')].find(x=>{if(x===el)return false;const r=x.getBoundingClientRect();return e.clientX>r.left&&e.clientX<r.right&&e.clientY>r.top-6&&e.clientY<r.bottom+6;});
    const other=over&&tiles.find(x=>x.id===over.dataset.tile);if(!other||over.dataset.sliding)return;
    // The others make room at once, so the place where it will land is always in sight.
    const all=[...rack.querySelectorAll('.board-tile')],was=new Map(all.map(x=>[x,[x.offsetLeft,x.offsetTop]])),from=tiles.indexOf(t),to=tiles.indexOf(other);
    tiles.splice(from,1);tiles.splice(to,0,t);
    if(to>from)over.after(el);else over.before(el);
    for(const x of all){
     const [l,top]=was.get(x),dx=l-x.offsetLeft,dy=top-x.offsetTop;
     if(x===el){base.x-=dx;base.y-=dy;}
     else if((dx||dy)&&!calm()){x.dataset.sliding='1';x.animate([{transform:`translate(${dx}px,${dy}px)`},{transform:'none'}],{duration:160,easing:'cubic-bezier(.23,1,.32,1)'}).finished.catch(()=>{}).then(()=>{delete x.dataset.sliding;});}
    }
    place(e);
   };
   const end=e=>{if(e?.pointerId===undefined||e.pointerId===id)finish(e?.type==='pointerup');};
   const stop=e=>{if(e.key==='Escape'&&moving){e.preventDefault();e.stopImmediatePropagation();finish(false);}};
   function finish(good=false){
    clearTimeout(held);
    for(const [on,fn] of [['pointermove',go],['pointerup',end],['pointercancel',end],['blur',end]])window.removeEventListener(on,fn);
    window.removeEventListener('keydown',stop,true);
    if(!moving)return;
    moving=null;el.classList.remove('moving');board.classList.remove('sorting');el.style.transform='';
    // The press that moved a button is not a press on it.
    const swallow=e=>{e.preventDefault();e.stopImmediatePropagation();};
    window.addEventListener('click',swallow,true);setTimeout(()=>window.removeEventListener('click',swallow,true),0);
    const order=[...tiles],to=order.indexOf(t);tiles=before;
    if(good&&to!==before.indexOf(t))move(t,to);else render();
   }
   for(const [on,fn] of [['pointermove',go],['pointerup',end],['pointercancel',end],['blur',end]])window.addEventListener(on,fn);
   window.addEventListener('keydown',stop,true);
  });
 }

 // ---- Adding
 function append(t,at=tiles.length){
  if(tiles.length>=MOST)throw Error('A board holds '+MOST+' buttons. Remove one first.');
  if(!fixed(t)&&t.key===undefined)t.key=freeKey();
  skipped=skipped.filter(v=>v!==fixed(t));tiles.splice(at,0,t);touch();
  const o=els.get(t.id);o?.el.scrollIntoView({block:'nearest',inline:'nearest'});
  if(!calm())o?.el.animate([{opacity:0,transform:'scale(.96)'},{opacity:1,transform:'none'}],{duration:160,easing:'cubic-bezier(.23,1,.32,1)'});
  o?.b.focus({preventScroll:true});return t;
 }
 const add=(kind,more)=>append(make(kind,more));
 const menu=(items,label)=>appMenu.open(plus,items,label,'above');
 function adding(){
  menu([{text:'Screen',key:'›',run:screens},{text:'Action',key:'›',run:actions}],'Add a button');
 }
 function screens(){
  const own=Object.entries(SCREENS).filter(([id])=>!has({kind:'screen',screen:id})).map(([id,[text]])=>({text,run:()=>add('screen',{screen:id})}));
  const made=tiles.map(t=>t.kind==='screen'&&target(t)?.id),free=director.ordered().filter(s=>!made.includes(s.id)&&!has({kind:'screen',scene:s.name})&&!s.items.some(i=>i.source.settings?.safetyCard));
  const room=7-own.length,list=free.slice(0,free.length>room+1?room:room+1).map(s=>({text:s.name,run:()=>add('screen',{screen:'scene',scene:s.name})}));
  menu([...own,...(own.length&&list.length?[null]:[]),...list,...(free.length>list.length?[{text:'Another scene…',run:()=>change(add('screen',{screen:'scene',scene:''}))}]:[])],'Screens');
 }
 function actions(){
  menu(Object.entries(ACTIONS()).filter(([id])=>!has({kind:'action',action:id})).map(([id,[text]])=>({text,run:()=>add('action',{action:id})})),'Actions');
 }
 function remove(t){
  const at=tiles.indexOf(t);if(at<0)return;
  const name=nameOf(t),stay=projectDesk.stay();
  if(open?.id===t.id)closeModal();
  tiles.splice(at,1);if(t.auto)skipped.push('mute-call');touch();
  (stops()[Math.min(at,tiles.length)]||plus).focus({preventScroll:true});
  studioSidebar.undo('“'+name+'” removed',guarded(async()=>{
   stay();
   if(t.key&&(keys.holder(t.key)||studioKey(t.key)))t.key=freeKey();
   delete t.auto;append(t,Math.min(at,tiles.length));
  }));
 }

 // ---- The small window at a button. Everything in it counts at once, and nothing viewers see or hear starts or stops by it
 const caps=text=>{const box=node('span','board-caps');for(const k of text.split('+'))box.append(node('kbd','',k));return box;};
 // The row with the key, and the switch for other apps. id: says which key it is.
 function keyField(root,field,id){
  const press=button('','',()=>{taking=taking?null:{id:id(),b:press,done:sync};ask.hidden=true;sync();}),ask=node('div','board-ask');
  press.className='board-key';ask.setAttribute('role','alert');ask.hidden=true;
  function sync(offer){
   if(!root.isConnected&&root.dataset.ready){taking=null;return;}
   const text=working().get(id())||'',mineNow=!!taking;
   press.replaceChildren(mineNow?node('span','','Press the new keys'):text?caps(text):node('span','','None'));press.classList.toggle('taking',mineNow);
   press.setAttribute('aria-label','Key. '+(mineNow?'Press the new keys':text||'None')+'. Change');
   if(offer!==undefined){
    ask.hidden=!offer;
    if(offer)ask.replaceChildren(node('span','',offer.text),...(offer.use?[button('Use it here instead','Use it here instead',async()=>{ask.hidden=true;await offer.use();sync(null);press.focus();})]:[]));
   }
   also.checked=outside;note.textContent=limits();note.hidden=!note.textContent;
  }
  const also=roomTools.flag(outside,async on=>{try{await turn(on);}finally{sync();}}),note=node('p','muted board-note');
  also.setAttribute('aria-label','Keys also work in other apps');also.disabled=!native;
  return {sync:()=>sync(),row(){field('Key',press);root.append(ask);},foot(){field('Keys also work in other apps',also).classList.add('board-also');root.append(note);},
   start(){taking=null;sync();root.dataset.ready='1';},end(){if(taking?.b===press)taking=null;}};
 }
 function change(t){
  if(t===away||!tiles.includes(t))return;
  const root=node('div','simple-form board-form'),field=(label,...els)=>{const row=node('div','setting-line');row.append(node('span','',label),...els);root.append(row);return row;};
  const name=node('input');name.type='text';name.maxLength=36;name.value=nameOf(t);name.setAttribute('aria-label','Name');
  name.oninput=()=>{
   const text=name.value.trim();
   if(text)t.name=text;else delete t.name;
   touch();$('modalTitle').textContent=nameOf(t);
  };
  name.onkeydown=e=>{if(e.key==='Enter'){e.preventDefault();closeModal();}};
  name.disabled=!known(t);
  if(known(t))field('Name',name);
  const keyRow=keyField(root,field,()=>keyId(t));if(known(t))keyRow.row();
  // The thing itself.
  if(t.kind==='screen'){
   const list=[...Object.entries(SCREENS).filter(([id])=>id===t.screen||!has({kind:'screen',screen:id})).map(([id,[text]])=>[id,text]),...director.ordered().map(s=>['scene:'+s.name,s.name])];
   const value=t.screen==='scene'?t.scene?'scene:'+t.scene:'':t.screen;
   if(!list.some(([id])=>id===value))list.unshift([value,t.scene?t.scene+' · Not there':'Choose…']);
   field('Shows',roomTools.select('Shows',list,value,v=>{
    if(!v)return;
    const wasFixed=fixed(t),old=t.key;came.delete(t.id);delete t.name;
    if(v.startsWith('scene:')){t.screen='scene';t.scene=v.slice(6);}else{t.screen=v;delete t.scene;}
    if(!fixed(t)&&(wasFixed||!old))t.key=freeKey();
    els.delete(t.id);rack.querySelector(`[data-tile="${t.id}"]`)?.remove();
    touch();change(t);
   }));
   const to=target(t);
   if(to&&t.screen!=='break'){const go=button('Edit the scene','Edit “'+to.name+'”',()=>{closeModal();showRoom('design');return sceneDesk.open(to.id);});go.className='board-link';field('',go);}
  }
  if(t.kind==='action'&&known(t))field('Does',roomTools.select('Does',Object.entries(ACTIONS()).filter(([id])=>id===t.action||!has({kind:'action',action:id})).map(([id,[text]])=>[id,text]),t.action,v=>{
   t.action=v;delete t.name;delete t.auto;t.key=fixed(t)?undefined:freeKey();if(t.key===undefined)delete t.key;els.delete(t.id);rack.querySelector(`[data-tile="${t.id}"]`)?.remove();touch();change(t);
  }));
  keyRow.foot();
  const gone=button('Remove','Remove this button',()=>remove(t));gone.className='board-gone danger';root.append(gone);
  const me={id:t.id,sync:keyRow.sync,root};
  keyRow.start();
  modal(nameOf(t),root,{at:els.get(t.id)?.el||undefined,home:`.board-tile[data-tile="${t.id}"]`,width:316,saved:true,sides:['above','below','right','left']});
  open=me;els.get(t.id)?.el.classList.add('chosen');
  const seen=new MutationObserver(()=>{if($('modalBackdrop').hidden||!root.isConnected){seen.disconnect();if(open===me){open=null;taking=null;}if(open?.id!==t.id)els.get(t.id)?.el.classList.remove('chosen');}});
  seen.observe($('modalBackdrop'),{attributes:true,attributeFilter:['hidden'],childList:true,subtree:true});
 }
 // The next keys belong to the field in the small window, and to nothing else.
 function take(e){
  e.preventDefault();e.stopImmediatePropagation();
  const {id,b,done}=taking;
  if(!b.isConnected){taking=null;return true;}
  if(e.key==='Escape'||e.key==='Tab'){taking=null;done(null);return true;}
  if(e.repeat||e.isComposing||['Control','Shift','Alt','AltGraph','Meta','Dead','Process'].includes(e.key))return true;
  taking=null;
  const save=change=>guarded(async()=>{try{await saveKeys(change);}finally{done(null);}})();
  if(['Backspace','Delete'].includes(e.key)&&!e.ctrlKey&&!e.altKey){save({[id]:''});return true;}
  const text=chord(e);
  if(!text){done({text:'Use Ctrl or Alt with a letter, a number or a function key.'});return true;}
  const studio=studioKey(text),other=keys.holder(text,id),movie=[...movieModel.keyMap(state.settings?.movieShortcuts||{},state.settings?.shortcuts).byAction.values()].find(r=>same(r.binding,text));
  if(studio||/^Alt\+\d$/.test(text))done({text:text+' is '+(studio?'“'+studio+'” in Studio':'for the scenes')+'. Choose another key.'});
  else if(other)done({text:text+' is “'+other.name+'”.',use:()=>saveKeys({[other.id]:'',[id]:text})});
  else if(movie)done({text:text+' is “'+movie.name+'” in Edit. The board would win.',use:()=>saveKeys({[id]:text})});
  else save({[id]:text});
  return true;
 }

 // ---- The whole board
 function edit(on=!editing){
  if(state.room!=='live')showRoom('live');
  editing=!!on;drawn='';render();
  (editing?stops()[0]:$('liveMore'))?.focus({preventScroll:true});
 }
 const hidden=()=>prefs.hidden;
 function show(on=true){prefs.hidden=!on;remember();render();}
 function commands(add){
  add('Edit the live board','Live',()=>edit(true),'buttons|customize|break mark character|stream deck');
 }
 // Read before the first project opens, because it decides what the first board is.
 function recall(){
  try{const p=JSON.parse(localStorage.getItem(MEMORY)||'{}');if(p&&typeof p==='object')prefs={...prefs,...p,keys:{...p.keys}};}catch{}
  // Before, all seven were the standard. Only another list was a choice.
  prefs.chosen=Array.isArray(prefs.visible)&&(prefs.chosen??prefs.visible.length!==7);
  // Its old key is the one that starts and stops a recording.
  if(same(prefs.keys.clip,'Ctrl+Shift+R'))delete prefs.keys.clip;
 }
 function install(){
  addEventListener('keydown',key,true);
  if(panels.mode)return;
  board=node('div','live-board');board.id='liveBoard';board.setAttribute('role','toolbar');board.setAttribute('aria-label','Live board');
  const list=node('div','board-list');
  plus=button('','Add a button',adding);plus.className='board-plus';plus.title='Add a button';plus.setAttribute('aria-haspopup','menu');plus.append(roomTools.icon('add'));
  done=button('Done','Done',()=>edit(false));done.className='board-done';done.hidden=true;
  rack=list;list.append(plus);board.append(list,done);$('liveMonitor').after(board);
  board.addEventListener('keydown',walk);board.addEventListener('focusin',rove);
  list.addEventListener('scroll',edges,{passive:true});
  list.addEventListener('wheel',e=>{if(board.dataset.rows==='1'&&!e.deltaX&&list.scrollWidth>list.clientWidth){e.preventDefault();list.scrollLeft+=e.deltaY;}},{passive:false});
  const watch=new ResizeObserver(()=>{if(state.room==='live')fit();});watch.observe(board.parentElement);
  addEventListener('pointerdown',e=>{if(taking&&!e.target.closest?.('.board-key')){const {done}=taking;taking=null;done(null);}},true);
  if(window.__TAURI__?.event)window.__TAURI__.event.listen('studio-hotkey',e=>fromOutside(e.payload)).catch(toast);
  // Until a project opens: the board of the last one, or the first board.
  if(!tiles.length)streamer.restore();
 }
 recall();
 return {install,serialize,restore,last,before,renew,touch,update,edit,show,hidden,editing:()=>editing,fit,freeKey,keyField,commands,key,keys,fromWindow,tiles:()=>structuredClone(tiles)};
})();
