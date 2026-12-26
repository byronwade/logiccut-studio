'use strict';
// The soundboard: a place of its own for sounds, right where the live board is. Settings, Streaming turns it on.
// Off, it has no place on the page, its keys do nothing and no sound is loaded. The sounds stay in the project.
//
// In the project: {v:1,at,sets:[{id,name,list:[{id,name,file or sound,db,key,again}]}]}. The set number “at” is in use.
// What this version does not know is kept as it is, so a newer Studio finds it again.
const soundboard=(()=>{
 // The program keeps nine sounds ready and plays four at once.
 const SEATS=9,VOICES=4,SEARCH=20,MOST=500,MEMORY='logiccut.live.sounds.v1';
 const icons={sound:'M4 9.5v5h4l5 4v-13l-5 4zM16.5 9.5q2 2.5 0 5M19 7q4 5 0 10',stop:'M7 7h10v10H7z',
  again:'M4 12V9.5A3.5 3.5 0 0 1 7.5 6H19M16 3l3 3-3 3M20 12v2.5a3.5 3.5 0 0 1-3.5 3.5H5M8 21l-3-3 3-3'};
 const playable=/\.(wav|flac|mp3|m4a|aac|ogg|mp4|mkv|mov|webm|avi)$/i;
 const stock=()=>[['signal','Spark'],['clear','All clear'],['drop','Drop'],['button','Click']].map(([sound,name])=>({sound,name}));
 const uid=()=>crypto.randomUUID(),counting=()=>!$('countdown').hidden,calm=()=>matchMedia('(prefers-reduced-motion:reduce)').matches||document.documentElement.dataset.motion==='less';
 const titled=(text,other)=>String(text||'').trim().slice(0,36)||other;
 let prefs={view:'controls'},data=clean(),epoch=0,filled=false,seek='',several=true;
 let row=null,pills=null,panel=null,rack=null,halt=null,plus=null,field=null,was=null,open=null;
 const on=()=>prefs.on===true,set=()=>data.sets[data.at],list=()=>set().list,find=id=>list().find(v=>v.id===id);
 const remember=()=>localStorage.setItem(MEMORY,JSON.stringify(prefs));

 // ---- In the project
 function one(v){
  const {id,name,file,sound,db,key,...more}=structuredClone(v);
  return {...more,id:typeof id==='string'&&id?id:uid(),name:titled(name,'Sound'),...(typeof file==='string'&&file?{file}:{sound:String(sound||'')}),
   db:Math.max(-50,Math.min(0,Number(db)||0)),key:typeof key==='string'?key:''};
 }
 function clean(d){
  const {sets,at,...more}=d&&typeof d==='object'?structuredClone(d):{},there=v=>v&&typeof v==='object';
  const good=(Array.isArray(sets)?sets:[]).filter(there).map(s=>({...s,id:typeof s.id==='string'&&s.id?s.id:uid(),name:titled(s.name,'Sounds'),list:(Array.isArray(s.list)?s.list:[]).filter(there).map(one)}));
  if(!good.length)good.push({id:uid(),name:'Sounds',list:[]});
  return {...more,v:1,at:good[at]?at:0,sets:good};
 }
 const serialize=()=>structuredClone({...data,sets:data.sets.map(s=>({...s,list:s.list.filter(v=>!fresh.has(v.id))}))});
 function empty(){
  epoch++;for(const r of runs.values())clearTimeout(r.timer);
  if(open)closeModal();
  for(const m of [runs,ready,loading,bad,els])m.clear();
  fresh.clear();voices.fill(null);ghost=false;seek='';if(field)field.value='';data=clean();
 }
 // d: all that the project keeps for a show. Sounds were buttons of the live board before, and pads before that. They move
 // into the first set with their name, key, volume and order. A sound keeps its id, so it can move only once.
 function restore(d){
  empty();data=clean(d?.sounds);
  const pads=Array.isArray(d?.pads)?d.pads:null,tiles=Array.isArray(d?.board?.tiles)?d.board.tiles:null,first=data.sets[0].list;
  const there=new Set(data.sets.flatMap(s=>s.list.map(v=>v.id)));
  if(tiles)for(const t of tiles){
   const p=t?.kind==='sound'&&!there.has(t.id)?pads?.[t.pad]:null;
   if(p&&(p.file||p.sound))first.push(one({...p,id:t.id,key:t.key}));
  }
  else if(!d?.sounds){
   const old=liveBoard.before(),list=pads||stock().map(v=>({...v,db:-10})),plain=v=>JSON.stringify(v.filter(p=>p&&(p.file||p.sound)).map(p=>[p.sound||'',p.file||'',p.name,Number(p.db)]));
   // The four sounds that come with Studio count only when somebody had changed them, shown them or given them a key.
   if(plain(list)!==plain(stock().map(v=>({...v,db:-10})))||old.shown||list.some((p,n)=>p&&old.key(n)))list.forEach((p,n)=>{
    if(!p||!p.file&&!p.sound)return;
    const v=one({...p,name:p.name||'Pad '+(n+1),id:uid(),key:''}),own=old.key(n);first.push(v);v.key=own&&!liveBoard.keys.holder(own)?own:liveBoard.freeKey();
   });
  }
  if(prefs.on===undefined&&list().length){prefs.on=true;remember();}
  forget().then(warm);liveBoard.renew();render();
 }

 // ---- The sounds in the program
 const sound=(action,args={})=>native('studio_sound',{action,args});
 // Play and stop reach the program in the order in which they were pressed.
 let line=Promise.resolve();
 const say=(action,args)=>line=line.catch(()=>{}).then(()=>sound(action,args));
 const runs=new Map(),ready=new Map(),loading=new Map(),bad=new Map(),fresh=new Set(),voices=Array(VOICES).fill(null);
 let next=0,ghost=false;
 async function forget(){if(filled&&native){filled=false;await sound('clear').catch(toast);}}
 // A place for one more sound. When all are taken, the one that was played longest ago makes room. It is loaded again at its next press.
 function seat(){
  const taken=new Set([...ready.values(),...loading.values()].map(r=>r.slot));
  for(let n=0;n<SEATS;n++)if(!taken.has(n))return n;
  const old=[...ready].filter(([id])=>!runs.has(id)).sort((a,b)=>a[1].used-b[1].used)[0];
  if(!old)return -1;
  ready.delete(old[0]);return old[1].slot;
 }
 function prime(v){
  if(ready.has(v.id))return Promise.resolve(ready.get(v.id));
  if(loading.has(v.id))return loading.get(v.id).job;
  const date=epoch,me={slot:-1};
  me.job=(async()=>{
   try{
    while((me.slot=seat())<0){
     const others=[...loading.values()].filter(x=>x!==me&&x.slot>=0);if(!others.length)throw Error('Wait until a sound has ended.');
     await Promise.race(others.map(x=>x.job.catch(()=>{})));
    }
    filled=true;
    const got=await sound('load',{slot:me.slot,...(v.file?{file:v.file}:{sound:v.sound})});
    if(date!==epoch||loading.get(v.id)!==me)return null;
    const r={slot:me.slot,play:got.id,long:got.duration,used:-list().indexOf(v)};
    ready.set(v.id,r);bad.delete(v.id);return r;
   }catch(e){if(date===epoch&&loading.get(v.id)===me)bad.set(v.id,String(e.message||e));throw e;}
   finally{if(loading.get(v.id)===me)loading.delete(v.id);if(date===epoch)dress(v);}
  })();
  loading.set(v.id,me);return me.job;
 }
 // The first nine are read with the project, one after another, so that a press is heard at once.
 async function warm(){
  const date=epoch;
  for(const v of list().slice(0,SEATS)){
   if(!native||!on()||date!==epoch)return;
   if(!bad.has(v.id)&&ready.size+loading.size<SEATS)await prime(v).catch(()=>{});
  }
 }
 const alive=(v,run)=>runs.get(v.id)===run;
 function play(v){
  if(!native)throw Error('Open the Windows app to use sounds.');
  if(streamer.breakActive())throw Error('End the break first.');
  if(counting())return;
  const run={sent:false,end:0,timer:0,first:true};runs.set(v.id,run);dress(v);
  // Not awaited: the button must be free for the press that stops it.
  round(v,run).catch(e=>failed(v,run,e));
 }
 function failed(v,run,e){if(alive(v,run)){over(v.id);toast(e);}}
 async function round(v,run){
  const r=await prime(v);
  if(!r||!alive(v,run))return;
  if(streamer.breakActive()||counting())return over(v.id);
  Object.assign(run,{sent:true,slot:r.slot,play:r.play});
  const answer=await say('play',{slot:r.slot,id:r.play,db:v.db});
  if(!alive(v,run))return;
  run.long=r.long;run.end=r.used=performance.now()+r.long;voice(r.slot,v.id,run.end);
  run.timer=setTimeout(()=>{
   if(!alive(v,run))return;
   if(v.again&&find(v.id)===v)round(v,run).catch(e=>failed(v,run,e));else over(v.id);
  },Math.max(20,r.long+(v.again?-10:15)));
  dress(v);liveBoard.update();
  if(answer?.simulated&&run.first)toast('Test sound · '+v.name);
  run.first=false;
 }
 // A fifth sound takes the place of another one in the program, so that one is over here, too.
 function voice(slot,id,end){
  const now=performance.now();let at=voices.findIndex(x=>x?.slot===slot);
  if(at<0)at=voices.findIndex(x=>!x||x.end<=now);
  if(at<0)at=next;
  const old=voices[at];voices[at]={slot,id,end};next=(at+1)%VOICES;
  if(old&&old.id&&old.id!==id&&old.end>now)over(old.id);
 }
 function over(id){
  const run=runs.get(id);if(!run)return;
  clearTimeout(run.timer);runs.delete(id);
  if(ghost&&!runs.size){ghost=false;voices.fill(null);say('stop').catch(()=>{});}
  const v=find(id);if(v)dress(v);
  liveBoard.update();
 }
 // The second press. The program can only stop all sounds at once. While others play, this one starts again so low
 // that nobody hears it (-50 dB), and it really ends together with the last of the others.
 async function end(id){
  const run=runs.get(id);if(!run)return;
  const others=[...runs].some(([k,r])=>k!==id&&r.sent);
  if(run.sent&&others){
   ghost=true;over(id);voice(run.slot,'',performance.now()+(run.long||0));
   return say('play',{slot:run.slot,id:run.play,db:-50});
  }
  if(run.sent){ghost=false;voices.fill(null);}
  over(id);if(run.sent)return say('stop');
 }
 // All of them at once: “Stop all”, a break, and everything that mutes the whole show.
 async function stop(){
  hush();if(native&&filled)await say('stop');
 }
 function hush(){
  ghost=false;voices.fill(null);
  for(const id of [...runs.keys()])over(id);
 }

 // ---- Pressing
 function run(id){
  const v=find(id.replace('sound:',''));if(!v||!on()||fresh.has(v.id))return;
  if(bad.has(v.id))return toast('“'+v.name+'” cannot be played. '+bad.get(v.id));
  return runs.has(v.id)?end(v.id):play(v);
 }
 function tap(v){
  const o=els.get(v.id),now=performance.now();
  if(o?.held){o.held=false;return;}
  // The second half of a double press belongs to the first.
  if(!state.studio||projectDesk.loading()||now-(o?.pressed||-1e3)<300)return;
  if(o)o.pressed=now;
  return bad.has(v.id)?change(v):run(v.id);
 }

 // ---- On the page
 const els=new Map(),visible=()=>on()&&prefs.view==='sounds'&&!streamer.breakActive()&&!liveBoard.editing();
 function build(v){
  const el=node('div','board-tile'),b=button('','',()=>tap(v)),more=button('','',()=>change(v)),label=node('span','board-name'),line=node('i','board-run');
  el.dataset.sound=v.id;b.className='board-press';more.className='board-more';more.append(roomTools.icon('more'));b.append(label);el.append(b,more,line);
  el.oncontextmenu=e=>{e.preventDefault();e.stopPropagation();if(!open)change(v);};
  const o={el,b,more,label,line,icon:'',last:'',end:0,pressed:0,held:false};
  // A finger that stays opens the settings of the sound.
  let held=0;const off=()=>clearTimeout(held);
  el.addEventListener('pointerdown',e=>{if(e.pointerType==='touch')held=setTimeout(()=>{o.held=true;setTimeout(()=>{o.held=false;},900);change(v);},450);});
  for(const on of ['pointerup','pointercancel','pointerleave'])el.addEventListener(on,off);
  els.set(v.id,o);return o;
 }
 function dress(v,keys=liveBoard.keys.now()){
  if(!panel||panel.hidden)return;
  const o=els.get(v.id);if(!o)return;
  const run=runs.get(v.id),why=bad.get(v.id),wait=fresh.has(v.id)||run&&!run.end,key=keys.get('sound:'+v.id)||'';
  const look=[v.name,v.again===true,run?'playing':why&&!wait?'lost':'',wait?'One moment':why?'Choose again':key,run?.end||0,key,why||''],text=JSON.stringify(look);
  if(o.last===text)return;
  o.last=text;const [name,again,state,line,until]=look,icon=again?icons.again:icons.sound;
  if(o.icon!==icon){o.icon=icon;o.b.querySelector('svg')?.remove();o.b.prepend(roomTools.icon(icon));}
  if(o.label.textContent!==name)o.label.textContent=name;
  o.el.dataset.state=state;o.b.dataset.line=line;
  o.b.title=[name,why||(run?'Press to stop':again?'Repeats until you stop it':''),line!==key&&key].filter(Boolean).join(' · ');
  o.b.setAttribute('aria-label',[name,why&&line].filter(Boolean).join('. '));o.b.setAttribute('aria-pressed',String(!!run));
  if(key)o.b.setAttribute('aria-keyshortcuts',key.replace('Ctrl','Control'));else o.b.removeAttribute('aria-keyshortcuts');
  o.more.setAttribute('aria-label','Change '+name);o.more.title='Change this sound';
  if(o.end!==until){
   o.end=until;o.line.getAnimations().forEach(a=>a.cancel());
   if(until){const rest=until-performance.now();o.line.animate([{transform:`scaleX(${Math.min(1,rest/run.long)})`},{transform:'scaleX(0)'}],{duration:Math.max(1,rest),fill:'forwards'});}
  }
 }
 const found=()=>{const q=seek.trim().toLowerCase();return q?list().filter(v=>v.name.toLowerCase().includes(q)):list();};
 function render(){
  if(!panel||panel.hidden)return;
  const keys=liveBoard.keys.now(),all=list(),hits=found(),searching=all.length>=SEARCH;
  if(!searching&&seek){seek='';field.value='';return render();}
  field.hidden=!searching;panel.classList.toggle('search',searching);
  for(const id of [...els.keys()])if(!find(id)){els.get(id).el.remove();els.delete(id);}
  const want=hits.map(v=>(els.get(v.id)||build(v)).el);
  if(!hits.length)want.push(all.length?said('No sound has this name.','Clear the search',()=>{seek=field.value='';render();field.focus();}):
   said('Drop sound files here, or press + to choose them.','Add four to start',()=>add(stock())));
  if(want.length!==rack.children.length||want.some((el,i)=>el!==rack.children[i]))rack.replaceChildren(...want);
  for(const v of hits)dress(v,keys);
  halted(keys);rove();edges();
 }
 function said(text,word,fn){const box=node('div','sounds-said'),b=button(word,word,fn);box.append(node('p','',text),b);return box;}
 function halted(keys=liveBoard.keys.now()){
  const b=halt.firstChild,key=keys.get('pads-stop')||'';
  b.dataset.line=key;b.title=['Stop all sounds',key].filter(Boolean).join(' · ');halt.classList.toggle('quiet',!runs.size);
 }
 // Called with every news of the live board. Costs nothing while the soundboard is off.
 function sync(){
  if(!row)return;
  const board=$('liveBoard'),is=visible(),busy=runs.size>0,pause=streamer.breakActive(),now=JSON.stringify([on(),board.hidden,is,busy,pause]);
  if(now===was)return;
  was=now;row.hidden=!on()||board.hidden;board.classList.toggle('with-sounds',on());
  const [controls,sounds]=pills;
  controls.setAttribute('aria-pressed',String(!is));sounds.setAttribute('aria-pressed',String(is));
  // During a break no sound can play, and the way back is on the live board.
  sounds.title=pause?'End the break first.':'';if(pause)sounds.setAttribute('aria-disabled','true');else sounds.removeAttribute('aria-disabled');
  if(panel.hidden===is){panel.hidden=!is;board.classList.toggle('sounds-on',is);if(is)render();}
  else if(is)halted();
 }
 function show(view){
  if(!on())return;
  if(view==='sounds'&&streamer.breakActive())return toast('End the break first.');
  prefs.view=view;remember();if(view==='sounds'&&liveBoard.editing())liveBoard.edit(false);
  liveBoard.fit();sync();
 }
 // Two rows as soon as one is not enough. Both places have the same height, so the picture never moves when somebody changes between them.
 const long=(room,tile)=>on()&&tile+56+(list().length>=SEARCH?tile:0)+list().length*tile>room;
 const more=columns=>on()&&list().length>Math.max(1,columns-1)*2;
 function edges(){
  const x=rack.scrollLeft,y=rack.scrollTop,two=$('liveBoard').dataset.rows==='2';
  rack.classList.toggle('more-up',two&&y>2);rack.classList.toggle('more-down',two&&rack.scrollHeight-rack.clientHeight-y>2);
  rack.classList.toggle('more-left',!two&&x>2);rack.classList.toggle('more-right',!two&&rack.scrollWidth-rack.clientWidth-x>2);
 }

 // ---- Keyboard: one stop for the Tab key, the arrows go from sound to sound
 const stops=()=>[halt.firstChild,plus,...rack.querySelectorAll('.board-press,.sounds-said button')];
 function rove(){
  const all=stops(),at=all.find(b=>b===document.activeElement||b.parentElement.matches('.board-tile')&&b.parentElement.contains(document.activeElement))||all.find(b=>b.tabIndex===0)||all[0];
  for(const b of all){b.tabIndex=b===at?0:-1;const m=b.nextElementSibling;if(m?.matches('.board-more'))m.tabIndex=b.tabIndex;}
 }
 function walk(e){
  const v=find(e.target.closest('.board-tile')?.dataset.sound);
  if(v&&(e.key==='ContextMenu'||e.key==='F10'&&e.shiftKey&&!e.ctrlKey)){e.preventDefault();e.stopPropagation();return void change(v);}
  if(e.target===field){
   if(e.key==='Escape'&&seek){e.preventDefault();e.stopPropagation();seek=field.value='';return render();}
   if(e.key==='Enter'&&!e.isComposing){const first=found()[0];if(first&&seek.trim()){e.preventDefault();guarded(()=>tap(first))();}}
   if(e.key==='ArrowDown'&&rack.querySelector('.board-press')){e.preventDefault();for(const x of stops())x.tabIndex=-1;rack.querySelector('.board-press').focus();rove();}
   return;
  }
  if(e.ctrlKey||e.metaKey||e.shiftKey||e.altKey)return;
  const all=stops(),at=all.indexOf(e.target.closest('.board-tile')?.querySelector('.board-press')||e.target);if(at<0)return;
  const me=all[at].getBoundingClientRect(),beside=way=>all.map(b=>[b,b.getBoundingClientRect()]).filter(([,r])=>way*(r.top-me.top)>8).sort((a,b)=>Math.abs(a[1].top-me.top)*9+Math.abs(a[1].left-me.left)-Math.abs(b[1].top-me.top)*9-Math.abs(b[1].left-me.left))[0]?.[0];
  const to={ArrowRight:all[at+1],ArrowLeft:all[at-1],ArrowDown:beside(1),ArrowUp:beside(-1),Home:all[0],End:all.at(-1)};
  if(!(e.key in to))return;
  e.preventDefault();e.stopPropagation();
  const b=to[e.key];if(b){for(const x of all)x.tabIndex=-1;b.tabIndex=0;b.focus();rove();}
 }

 // ---- Adding
 const touch=()=>{liveBoard.touch();render();};
 // Windows gives several files at once as soon as the program can ask for them. Until then it is one at a time.
 async function pick(){
  if(!native)throw Error('Use the desktop app to choose a sound.');
  if(several)try{return await native('studio_choose_sounds')||[];}catch(e){if(!/not found|not allowed/i.test(String(e.message||e)))throw e;several=false;}
  const file=await native('studio_choose_media',{videoOnly:false,imageOnly:false});return file?[file]:[];
 }
 const named=file=>({file,name:baseName(file).replace(/\.[^.]*$/,'')});
 async function choose(){const stay=projectDesk.stay(),files=await pick();if(files.length){stay();return take(files);}}
 function take(files){
  const good=files.filter(f=>playable.test(f)),rest=files.length-good.length;
  if(!good.length)throw Error('Use MP3, WAV, OGG, M4A or FLAC files.');
  return add(good.map(named),rest);
 }
 // Every sound has its place at once. What the program cannot play goes away again, and one sentence says why.
 async function add(things,rest=0){
  const into=list(),stay=projectDesk.stay(),date=epoch,lost=[],made=[];
  if(into.length+things.length>MOST)throw Error('A soundboard holds '+MOST+' sounds. Remove some first.');
  for(const t of things){const v=one({...t,db:-10});into.push(v);fresh.add(v.id);v.key=liveBoard.freeKey();made.push(v);}
  seek='';field.value='';render();liveBoard.fit();
  els.get(made[0].id)?.el.scrollIntoView({block:'nearest',inline:'nearest',behavior:calm()?'auto':'smooth'});
  for(const v of made){
   try{await prime(v);}catch(e){lost.push([v.name,String(e.message||e)]);}
   if(date!==epoch)return;
   fresh.delete(v.id);
   const at=into.indexOf(v);
   if(at>=0&&bad.has(v.id)){bad.delete(v.id);into.splice(at,1);render();}else dress(v);
  }
  stay();touch();
  if(lost.length)return toast((lost.length>1?lost.length+' files were not added: '+lost.slice(0,3).map(([n])=>'“'+n+'”').join(', ')+(lost.length>3?' and more':''):'“'+lost[0][0]+'” was not added')+'. '+lost[0][1]);
  if(rest)return toast(rest>1?rest+' files are no sounds. They were left out.':'One file is no sound. It was left out.');
  if(!prefs.told&&made.some(v=>v.file)){prefs.told=true;remember();toast('Use only sounds that you may play in a stream.');}
 }
 function remove(v){
  const from=list(),at=from.indexOf(v),stay=projectDesk.stay();if(at<0)return;
  if(open?.id===v.id)closeModal();
  const gone=runs.has(v.id)?end(v.id):null;
  from.splice(at,1);ready.delete(v.id);bad.delete(v.id);touch();
  (els.get(from[Math.min(at,from.length-1)]?.id)?.b||plus)?.focus({preventScroll:true});
  studioSidebar.undo('“'+v.name+'” removed',guarded(async()=>{
   stay();if(v.key&&(liveBoard.keys.holder(v.key)||liveBoard.keys.studio(v.key)))v.key=liveBoard.freeKey();
   from.splice(Math.min(at,from.length),0,v);touch();els.get(v.id)?.b.focus({preventScroll:true});
   if(native&&on())await prime(v);
  }));
  return gone;
 }
 // Another file for the same button. When it cannot be played, everything is as before.
 async function swap(v,to){
  const before={file:v.file,sound:v.sound},use=x=>{delete v.file;delete v.sound;if(x.file)v.file=x.file;else v.sound=x.sound;ready.delete(v.id);loading.delete(v.id);bad.delete(v.id);};
  if(runs.has(v.id))await end(v.id);
  use(to);try{await prime(v);}catch(e){use(before);prime(v).catch(()=>{});throw e;}
  touch();if(open?.id===v.id)change(v);
 }

 // ---- The small window at a sound. Everything in it counts at once
 function change(v){
  if(!find(v.id))return;
  const root=node('div','simple-form board-form'),field=(label,...what)=>{const line=node('div','setting-line');line.append(node('span','',label),...what);root.append(line);return line;};
  const name=node('input');name.type='text';name.maxLength=36;name.value=v.name;name.setAttribute('aria-label','Name');
  name.oninput=()=>{const text=name.value.trim();if(!text)return;v.name=text;touch();$('modalTitle').textContent=text;};
  name.onkeydown=e=>{if(e.key==='Enter'){e.preventDefault();closeModal();}};
  field('Name',name);
  const keys=liveBoard.keyField(root,field,()=>'sound:'+v.id);keys.row();
  const file=button(v.file?baseName(v.file):stock().find(x=>x.sound===v.sound)?.name||'Choose…','Choose the sound',()=>appMenu.open(file,[
   {text:'Choose a file…',run:async()=>{const stay=projectDesk.stay(),[got]=await pick();if(got){stay();await swap(v,{file:got});}}},null,...stock().map(x=>({text:x.name,run:()=>swap(v,x)}))],'Sound','above'));
  file.className='board-pick';file.title=v.file||'';file.setAttribute('aria-haspopup','menu');field('Sound',file);
  if(bad.has(v.id))root.append(node('p','muted',bad.get(v.id)));
  const gain=node('input'),db=node('output','',v.db+' dB'),level=node('span','board-gain');
  gain.type='range';gain.min=-50;gain.max=0;gain.step=1;gain.value=v.db;gain.setAttribute('aria-label','Volume');gain.setAttribute('aria-valuetext',v.db+' dB');
  gain.oninput=()=>{v.db=Number(gain.value);db.textContent=v.db+' dB';gain.setAttribute('aria-valuetext',db.textContent);touch();};
  level.append(gain,db);field('Volume',level);
  const again=roomTools.flag(v.again===true,yes=>{if(yes)v.again=true;else delete v.again;touch();});again.setAttribute('aria-label','Repeat until you stop it');field('Repeat until you stop it',again);
  keys.foot();
  const gone=button('Remove','Remove this sound',()=>remove(v));gone.className='board-gone danger';root.append(gone);
  const el=els.get(v.id)?.el,me={id:v.id};
  keys.start();modal(v.name,root,{at:el||undefined,home:`.board-tile[data-sound="${v.id}"]`,width:316,saved:true,sides:['above','below','right','left']});
  open=me;el?.classList.add('chosen');
  const seen=new MutationObserver(()=>{if($('modalBackdrop').hidden||!root.isConnected){seen.disconnect();keys.end();if(open===me)open=null;if(open?.id!==v.id)el?.classList.remove('chosen');}});
  seen.observe($('modalBackdrop'),{attributes:true,attributeFilter:['hidden'],childList:true,subtree:true});
 }

 // ---- On and off, and the ways in
 async function turn(yes){
  prefs.on=!!yes;remember();
  if(!on()){if(open)closeModal();epoch++;if(fresh.size){fresh.clear();liveBoard.touch();}const busy=filled;await stop();for(const m of [ready,loading,bad])m.clear();if(busy)await forget();}
  liveBoard.renew();liveBoard.fit();render();
  if(on())warm();
 }
 function enter(){
  if(!on())return settingsPage.open('streaming','soundboard');
  if(state.room!=='live')showRoom('live');
  if(liveBoard.hidden())liveBoard.show();
  show('sounds');
 }
 function commands(add){
  if(!on())return add('Turn on the soundboard','Live',enter,'sounds|pads|sound effects|stinger|audio cue');
  add('Open the soundboard','Live',enter,'sounds|pads|sound effects|stinger|audio cue');
  if(runs.size)add('Stop all sounds','Live',stop,'soundboard|quiet');
 }
 function install(){
  const board=$('liveBoard');if(panels.mode||!board)return;
  row=node('div','deck-row');row.hidden=!on();
  const group=node('div','deck-pills');group.setAttribute('role','group');group.setAttribute('aria-label','What the board shows');
  pills=[['controls','Controls'],['sounds','Sounds']].map(([view,text])=>{const b=button(text,text,()=>show(view));b.className='deck-pill';return b;});
  group.append(...pills);row.append(group);board.before(row);
  panel=node('div','sounds');panel.hidden=true;panel.setAttribute('role','group');panel.setAttribute('aria-label','Soundboard');
  halt=node('div','board-tile');const b=button('','Stop all sounds',stop);b.className='board-press';b.append(roomTools.icon(icons.stop),node('span','board-name','Stop all'));halt.append(b);
  plus=button('','Add sounds',choose);plus.className='sounds-plus';plus.title='Add sounds';plus.append(roomTools.icon('add'),node('span','','Add sounds'));
  field=node('input');field.type='search';field.placeholder='Search';field.setAttribute('aria-label','Search sounds');field.hidden=true;field.oninput=()=>{seek=field.value;rack.scrollTo(0,0);render();};
  const first=node('div','sounds-first'),tools=node('div','sounds-tools');tools.append(field,plus);first.append(halt,tools);
  rack=node('div','sounds-list');panel.append(first,rack);board.append(panel);
  panel.addEventListener('keydown',walk);panel.addEventListener('focusin',rove);rack.addEventListener('scroll',edges,{passive:true});
  rack.addEventListener('wheel',e=>{if(board.dataset.rows==='1'&&!e.deltaX&&rack.scrollWidth>rack.clientWidth){e.preventDefault();rack.scrollLeft+=e.deltaY;}},{passive:false});
  new ResizeObserver(()=>{if(!panel.hidden)edges();}).observe(rack);
  was=null;sync();liveBoard.fit();
 }
 try{const p=JSON.parse(localStorage.getItem(MEMORY)||'{}');if(p&&typeof p==='object')prefs={...prefs,...p};}catch{}
 return {install,serialize,restore,empty,sync,render,run,stop,hush,busy:()=>runs.size>0,on,turn,open:enter,commands,long,more,
  // Files from Windows that are held over it or dropped on it.
  place:hit=>panel&&!panel.hidden&&hit.closest?.('.sounds')?panel:null,take,
  // Its keys belong to the one list of the live board.
  keys:()=>on()?list().map(v=>({id:'sound:'+v.id,name:v.name,base:v.key,key:v.key,group:'Sounds'})):[],own:()=>list(),find:id=>find(id.replace('sound:',''))};
})();
