'use strict';

// Several people in one project at the same time, over the internet. live-edit.js knows how changes
// fit together and the Edit page shows the movies. This file keeps the connection, says who is here and
// draws what they do. Sign-ins, devices and the places of files on this PC never leave it. shared-files.js
// sends and fetches the files themselves, when the server can keep them.
const togetherDesk=(()=>{
 // Where people meet. While there is no address, nothing of this is shown anywhere.
 const SERVER='';
 const E=liveEdit,WAITS=[1,2,4,8,15,30],QUIET=45000;
 // None of them looks like Studio's own colour for what is chosen.
 const colours=['#80cdda','#e691ad','#93d1a3','#b3b0ed','#cdd674','#8db8ff','#f08a80','#d59be8'];
 const icons={people:'M3 20v-1a5 5 0 0 1 5-5h2a5 5 0 0 1 5 5v1M6 7a3.5 3.5 0 1 0 7 0 3.5 3.5 0 1 0-7 0M16 4q5 3 0 6m2 4q4 1 4 6',
  link:'M10 13a5 5 0 0 0 7.5.5l3-3a5 5 0 0 0-7-7L12 5M14 11a5 5 0 0 0-7.5-.5l-3 3a5 5 0 0 0 7 7L12 19',clock:'M3 11a9 9 0 1 1 3 8M3 5v6h6m3-4v5l4 2'};
 // What ends a connection for good, and what to say then.
 const ENDS={4000:'This project is open in another window.',4001:'This link no longer works. Ask for a new one.',4004:'This project is no longer shared.',4005:'You were removed from this project. It stays on this PC.',
  4006:'Twenty people are in this project already.',4007:'Sharing was stopped.',4010:'Update LogicCut to work on this project together.'};
 let ui=null,link=null,asleep=null,joining=false,box=null,sent='',hereTimer=0,spot,spotTimer=0,raf=0,flushing=false,invited=false,offer=null;
 const marks=new Map();

 const trial=()=>{let v='';try{v=localStorage.getItem('logiccut-meet')||'';}catch{}return /^http:\/\/127\.0\.0\.1:\d{2,5}$/.test(v)?v:'';};
 const server=()=>SERVER||trial();
 const available=()=>!!ui&&!panels.mode&&!!server();
 const on=()=>!!link?.ready;
 const myName=()=>String(state.settings?.togetherName||'').trim().slice(0,40);
 const colour=p=>colours[(p?.colour||0)%colours.length];
 const person=id=>link?.people.find(p=>p.id===id);
 const others=()=>link?link.people.filter(p=>p.id!==link.me):[];
 const count=(n,one,more=one+'s')=>n+' '+(n===1?one:more);
 const quoted=name=>'“'+name+'”';
 const say=text=>ui.active()?ui.signal(text):toast(text);

 // ── The connection
 const send=message=>{if(link?.ws?.readyState===1)link.ws.send(JSON.stringify(message));};
 function connect(){
  const me=link;
  if(!me||me.over||me.held)return;
  clearTimeout(me.timer);
  const ws=me.ws=new WebSocket(server().replace(/^http/,'ws')+'/projects/'+me.project),mine=()=>link===me&&me.ws===ws;
  me.heard=performance.now();me.ready=false;me.came=[];
  ws.onopen=()=>{
   if(!mine())return ws.close();
   const c=me.client,queue=c.queue.map(i=>i.id);
   // What the movies look like with the changes made without a connection, in case some no longer fit.
   if(!me.apart&&queue.length&&c.has(c.queue[0].movie)&&c.seq&&performance.now()-me.since>10000)
    me.apart={movies:c.movies().map(id=>({id,data:c.shared(id)})),ids:new Set(queue),lost:0};
   send({m:'hello',v:E.RULES,key:me.key,me:{id:me.me,name:myName()},ids:queue,...(c.seq?{since:c.seq,all:!c.sure}:{})});
  };
  ws.onmessage=e=>{
   if(!mine())return;
   me.heard=performance.now();
   if(e.data!=='pong')take(JSON.parse(e.data));
  };
  ws.onclose=e=>{if(mine())lost(e.code);};
 }
 function lost(code=1006){
  const me=link,ws=me.ws;
  me.ws=null;if(ws&&ws.readyState<2)ws.close();
  if(me.ready){me.since=performance.now();me.tries=0;}
  me.ready=false;me.client.dropped();me.people=me.people.filter(p=>p.id===me.me);clearMarks();
  if(code===4005&&!me.waited)return leave(ENDS[code]);
  if(code===4007||code===4004){leave(code===4007?(me.owner||'The owner')+' stopped sharing. The project stays on this PC.':'This project is no longer shared. It stays on this PC.');return;}
  if(ENDS[code]){me.over=code;if(me.waited)me.waited(ENDS[code]);else if(code!==4000)toast(ENDS[code]);paint();return;}
  // The server gave up on the same change three times. It must not keep everything else waiting.
  if(code===4500&&++me.fell>2&&me.client.queue[0]){me.fell=0;refuse({no:me.client.queue[0].id,code:'shape',why:'This change could not be sent.'});}
  if(me.waited&&me.tries>1)return me.waited('No connection. Check the internet and try again.');
  if(!me.held)me.timer=setTimeout(connect,WAITS[Math.min(me.tries++,WAITS.length-1)]*1000*(.8+Math.random()*.4));
  paint();
 }
 setInterval(()=>{
  if(!link?.ws)return;
  if(performance.now()-link.heard>QUIET)lost();
  else if(link.ws.readyState===1)link.ws.send('ping');
 },15000);
 addEventListener('online',()=>{if(link&&!link.ws&&!link.over){link.tries=0;connect();}});
 addEventListener('offline',()=>{if(link?.ws)lost();});

 function take(m){
  const c=link.client;
  if(m.m==='welcome'){
   Object.assign(link,{people:m.people,role:m.you.role,name:m.name,versions:m.versions,owner:m.people.find(p=>p.role==='owner')?.name||link.owner});
   marks.clear();sent='';
  }
  else if(m.m==='movie')link.came.push({id:m.id,data:m.data});
  else if(m.m==='state'){
   const fresh=c.load({seq:m.seq,movies:link.came,done:m.done,shifts:m.shifts});
   link.came=[];
   if(link.placed){
    for(const p of ui.pages())if(c.has(p.id)&&!fresh.includes(p.id))ui.received(p,c.data(p.id),m.shifts.filter(s=>s.movie===p.id).map(s=>({o:'shift',...s})));
    for(const id of fresh)arrived(id);
   }
  }
  else if(m.m==='edits'){for(const e of m.list)one(e);checkApart();}
  else if(m.m==='ready'){
   link.ready=true;link.tries=0;link.fell=0;
   checkApart();link.waited?.();sharedFiles.tick();
   moved(true);
  }
  else if(m.m==='files')return sharedFiles.take(m);
  else if(m.m==='no')for(const e of m.list)refuse(e);
  else if(m.m==='people'){
   link.people=m.list;
   if(m.left){link.near.delete(m.left);unmark(m.left);}
   if(m.joined){sent='';moved(true);if(!m.again)say(person(m.joined)?.name+' joined');}
   link.owner=m.list.find(p=>p.role==='owner')?.name||link.owner;
  }
  else if(m.m==='here'){
   const was=link.near.get(m.id);link.near.set(m.id,{...m.at,came:performance.now()});
   if(was?.movie!==m.at.movie||was?.room!==m.at.room)paint();
   return drawn();
  }
  else if(m.m==='taken'){
   if(ui.at().typing===m.clip){ui.dropText();say((person(m.id)?.name||'Somebody')+' is typing in this text.');}
  }
  else if(m.m==='versions'){
   link.versions=m.list;
   if(m.back)say(m.who===myName()?'Everybody is back at '+quoted(m.back)+'. What was here before is in Versions.':m.who+' went back to '+quoted(m.back)+'. What was here before is in Versions.');
   else if(m.saved&&m.who!==myName())say(m.who+' saved the version '+quoted(m.list[0].name));
  }
  else if(m.m==='version'){if(link.wanted?.id===m.id)openVersion(m);}
  else if(m.m==='links')link.keys={...link.keys,...m.keys};
  else if(m.m==='key')link.key=m.key;
  else if(m.m==='name')link.name=m.name;
  else if(m.m==='sorry')say(m.why);
  if(['ready','links','key','name'].includes(m.m)&&link?.placed)ui.remember();
  flush();paint();
 }
 function arrived(id){
  const p=ui.find(id);
  if(p)p.seq.share(link.client.link(id,changed));else ui.add(id,link.client.data(id),link.client.link(id,changed));
 }
 function show(id,ops){const p=link.placed&&ui.find(id);if(p?.seq.shared)ui.received(p,link.client.data(id),ops);}
 // One change, in the order the server gave it.
 function one(e){
  const c=link.client,who=person(e.by)?.name;
  if(e.no)return refuse(e);
  if(e.by!==link.me&&who)for(const op of e.ops)if(op.i)link.last.set(e.movie+' '+op.i,who);
  if(link.last.size>4000)link.last=new Map([...link.last].slice(-2000));
  // Somebody may remove just what this person is dragging or typing in.
  const at=e.by!==link.me&&link.placed?ui.at():{},mine=at.hold?.id||at.typing,lost=mine&&at.movie===e.movie&&e.ops.some(op=>op.o==='del'&&op.i===mine)&&ui.named(mine);
  const r=c.receive(e);
  if(link.apart)link.apart.ids.delete(e.id);
  if(r?.opened){if(link.placed)arrived(r.movie);}
  else if(r)show(r.movie,r.ops);
  if(lost)say((who||'Somebody')+' removed '+quoted(lost)+'.');
  if(e.by===link.me&&e.notes&&!link.apart)adjusted(e);
 }
 function refuse(e){
  const item=link.client.refused(e.no);
  if(!item)return;
  if(link.client.has(item.movie))show(item.movie,[]);
  if(link.apart?.ids.delete(item.id)){link.apart.lost++;return;}
  const row=item.ops.find(op=>op.i)?.i,who=row&&link.last.get(item.movie+' '+row),page=ui.find(item.movie),name=row&&page?ui.named(row,page):'';
  const why=who&&e.code==='gone'?who+' removed '+(name?quoted(name):'this')+'.':who&&e.code==='since'?who+' changed '+(name?quoted(name):'this')+' after you.':e.why;
  say((item.undo?'Not undone. ':'Not changed. ')+why);
 }
 // My change was kept, but a little different from how I made it.
 function adjusted(e){
  const page=ui.find(e.movie),n=e.notes.find(n=>['track','back','kept'].includes(n.k));
  if(!page||!n)return;
  const name=ui.named(n.i,page);
  say(n.k==='track'?quoted(name)+' went to another track, because its place was taken.':
   n.k==='back'?quoted(name)+' is back, because a clip still needs it.':quoted(name)+' stays, because somebody uses it.');
 }
 // Changes made without a connection that no longer fit are kept as a version of their own.
 function checkApart(){
  const a=link?.apart;
  if(!a||!link.ready&&!a.lost)return;
  if(link.client.queue.some(i=>a.ids.has(i.id)))return;
  link.apart=null;
  if(!a.lost)return;
  const name=myName()+', without a connection';
  send({m:'aside',name,movies:a.movies});
  ui.offer((a.own?'You changed this project while it was not connected. You see what everybody has now.':count(a.lost,'change')+' you made without a connection no longer '+(a.lost===1?'fits':'fit')+'.')+' Your movie as it was is kept in Versions.','Versions',()=>open('versions'));
 }
 function changed(){
  if(flushing)return;flushing=true;
  queueMicrotask(()=>{flushing=false;flush();paint();});
 }
 function flush(){
  if(!on())return;
  const next=link.client.next();
  if(next)send({m:'edit',...next});
 }

 // ── Starting, joining, leaving
 const fresh=(more,seen)=>{
  const me={me:movieModel.uid(),client:E.client(),people:[],versions:[],near:new Map(),last:new Map(),tries:0,fell:0,since:performance.now(),ready:false,over:0,placed:false,came:[],...more};
  sharedFiles.open({me:me.me,on:()=>link===me&&on(),placed:()=>me.placed,view:()=>me.role==='view',busy:()=>ui.busy(),pages:()=>ui.pages(),page:()=>ui.page(),send,say,
   here:id=>me.people.some(p=>p.id===id),where:()=>({server:server(),project:me.project,key:me.key}),inspect:paths=>ui.inspect(paths),changed:filesMoved,
   put(id,own){for(const key of me.client.put(id,own)){const p=ui.find(key);if(p?.seq.shared)ui.received(p,me.client.data(key));}}},seen);
  return me;
 };
 // Resolves once the project is here, or says why not.
 const ready=me=>new Promise((done,fail)=>{
  const timer=setTimeout(()=>me.waited?.('No connection. Check the internet and try again.'),20000);
  me.waited=why=>{clearTimeout(timer);me.waited=null;if(why)fail(Error(why));else done();};
 });
 function cut(){
  const me=link;link=null;
  if(!me)return;
  sharedFiles.close();
  clearTimeout(me.timer);clearMarks();
  const ws=me.ws;me.ws=null;ws?.close(1000);
 }
 // While sharing is open to invited people only, their code stays on this PC and goes nowhere else.
 const invite=()=>{try{return localStorage.getItem('logiccut-invite')||'';}catch{return '';}};
 async function start(name,code=invite()){
  setName(name);ui.idle();code=code.trim();
  let made;
  try{
   const title=typeof projectDesk!=='undefined'&&projectDesk.available()?projectDesk.title():ui.page().seq.data.title;
   const r=await fetch(server()+'/projects',{method:'POST',headers:{'content-type':'application/json',...(code?{authorization:'Bearer '+code}:{})},body:JSON.stringify({name:title})});
   made=await r.json();
   if(made.code==='invite')invited=true;
   if(!r.ok)throw Error(made.error);
   if(code)try{localStorage.setItem('logiccut-invite',code);}catch{}
  }catch(e){throw Object.assign(Error(e.name==='TypeError'?'No connection. Check the internet and try again.':e.message),{invite:made?.code==='invite'});}
  if(link)throw Error('This project is shared already.');
  ui.idle();ui.settleNests();
  link=fresh({project:made.project,key:made.keys.owner,keys:made.keys,role:'owner',name:made.name,placed:true});
  for(const p of ui.pages())p.seq.share(link.client.link(p.id,changed));
  ui.remember();connect();
  try{await ready(link);}catch(e){leave();throw e;}
 }
 function address(text){
  const m=/^(https?:\/\/[^/\s]+)\/join\/([0-9a-f]{32})\/?#([\w-]{20,80})$/.exec(String(text).trim());
  if(!m||m[1]!==server())throw Error('Paste the whole link you got. It ends with a long code.');
  return {project:m[2],key:m[3]};
 }
 async function join(name,text){
  setName(name);
  const to=address(text);
  if(link)throw Error('Stop working on this project together first.');
  const me=link=fresh(to);
  joining=true;
  try{
   connect();await ready(me);
   // It opens as a project of its own. The one that was open is saved as it is.
   if(typeof projectDesk!=='undefined'&&projectDesk.available())await projectDesk.open(null,null,me.name);
   if(link!==me)throw Error('The project was closed.');
   const c=me.client;
   await ui.put(c.movies().map(id=>({id,data:c.data(id)})));
   me.placed=true;
   for(const p of ui.pages())if(c.has(p.id))p.seq.share(c.link(p.id,changed));
   for(const id of c.movies())if(!ui.find(id))arrived(id);
  }catch(e){if(link===me)cut();throw e;}
  finally{joining=false;}
  ui.open();ui.refresh();ui.remember();moved(true);paint();
 }
 // The project stays here as it is now. It only stops following the others.
 function leave(text=''){
  if(!link)return;
  if(link.placed)for(const p of ui.pages())if(p.seq.shared)ui.apart(p);
  cut();
  if(ui.active())ui.refresh();
  ui.remember();paint();if(text)toast(text);
 }
 function stop(){
  if(link.role==='owner'&&!link.over){
   if(!on())throw Error('Connect to the internet first, so the others hear that you stop.');
   send({m:'end'});
  }
  leave('This project is yours alone again.');
 }
 // While Studio saves everything to close or to open another project, nothing new may come in.
 function hold(yes){
  if(!link?.placed||!!link.held===yes)return;
  link.held=yes;
  if(yes){clearTimeout(link.timer);if(link.ws)lost();}else{link.tries=0;connect();}
 }
 function setName(name){
  name=String(name||'').trim().slice(0,40);
  if(!name)throw Error('Enter the name the others see.');
  if(name!==myName()){state.settings.togetherName=name;saveSettings();}
 }
 async function copyLink(role){
  const key=link.keys?.[role];
  if(!key)throw Error('Ask '+(link.owner||'the owner')+' for a link.');
  await navigator.clipboard.writeText(server()+'/join/'+link.project+'#'+key);
  toast(role==='edit'?'Link copied. Everybody who has it can edit this project.':'Link copied. Everybody who has it can look at this project.');
 }

 // ── Kept with the project, so it goes on where it was, also without a connection
 function save(){
  if(!link?.placed)return asleep?{live:asleep}:null;
  const {project,key,keys,role,name,me,owner}=link,{queue,seq}=link.client;
  return {live:{server:server(),project,key,keys,role,name,me,owner,seq,queue:queue.map(({shown,...item})=>item),...sharedFiles.save()}};
 }
 function restore(live){
  if(joining||!live)return;
  const good=/^[0-9a-f]{32}$/.test(live.project)&&typeof live.key==='string'&&movieModel.safe(live.me)&&Array.isArray(live.queue);
  if(!good)return;
  // The address may be missing in this version of Studio. The project still remembers it, and how its movies
  // were then: what is changed until it connects again is in no list of changes.
  const pages=ui.pages(),rest=()=>{asleep={...live,was:live.was||Object.fromEntries(pages.map(p=>[p.id,E.stamp(p.seq.data)]))};};
  if(!available()||live.server!==server())return rest();
  const was=live.was||null,own=!!was&&(pages.some(p=>was[p.id]!==E.stamp(p.seq.data))||Object.keys(was).some(id=>!ui.find(id)));
  if(own&&live.role==='view'){ui.remember();ui.offer('You changed this project while it was not connected, so it is yours alone now. Open the link again to see what the others did.','Work together',()=>open());return;}
  try{
   link=fresh({project:live.project,key:live.key,keys:live.keys,role:live.role,name:live.name,me:live.me,owner:live.owner,placed:true,since:-1e9},live.seen);
   const c=link.client;
   if(own)link.apart={movies:pages.map(p=>({id:p.id,data:E.shared(p.seq.data)})),ids:new Set(live.queue.map(i=>i.id)),lost:1,own};
   for(const p of pages)if(!was||was[p.id])c.resume(p.id,p.seq.data);
   c.waitFor(live.queue,live.seq);
   for(const p of pages)p.seq.share(c.link(p.id,changed));
   connect();paint();
  }catch(e){leave();rest();toast('This project could not connect. '+(e.message||e));}
 }
 function reset(){if(!joining){cut();asleep=null;paint();}}
 // Somebody made another movie in this project.
 function pages(){
  if(!link?.placed||joining||link.role==='view')return;
  for(const p of ui.pages())if(!p.seq.shared&&!p.seq.busy)p.seq.share(link.client.link(p.id,changed));
 }

 // ── What the others see of me
 function moved(now=false){
  if(!on()||!link.placed||!others().length)return;
  if(now===true){clearTimeout(hereTimer);hereTimer=0;}
  if(hereTimer)return;
  const tell=()=>{
   hereTimer=0;
   if(!on())return;
   const at={...ui.at(),point:spot,room:state.room==='edit'?undefined:state.room};
   // The others count along while a movie plays, so the time itself is not sent again and again.
   const text=JSON.stringify(at.play?{...at,head:0}:at);
   if(text!==sent){sent=text;send({m:'here',at});}
  };
  if(now===true)tell();else hereTimer=setTimeout(tell,80);
 }
 function pointed(e){
  if(!on()||!others().length)return;
  const plane=ui.plane(),content=ui.content(),r=plane.getBoundingClientRect();
  if(e.type==='pointerleave')spot=undefined;
  else if(ui.rail().contains(e.target)){
   const lane=e.target.closest('.movie-lane[data-track]'),b=(lane||content).getBoundingClientRect();
   spot=['time',Math.round((e.clientX-content.getBoundingClientRect().left-ui.pad())/Math.max(1e-6,ui.x(1)-ui.x(0))),lane?Math.round((e.clientY-b.top)/b.height*100)/100:Math.round(e.clientY-b.top),lane?.dataset.track];
   if(spot[1]<0)spot=undefined;
  }else if(plane.contains(e.target)&&r.width)spot=['picture',Math.round((e.clientX-r.left)/r.width*1000)/1000,Math.round((e.clientY-r.top)/r.height*1000)/1000];
  else spot=undefined;
  moved();
 }
 const typist=clip=>{
  for(const p of others()){const near=link.near.get(p.id);if(near?.typing===clip&&near.movie===ui.page().id)return p.name;}
  return '';
 };

 // ── What I see of the others
 function unmark(id){for(const n of marks.get(id)?.values()||[])n.remove();marks.delete(id);}
 function clearMarks(){
  for(const id of [...marks.keys()])unmark(id);
  for(const n of document.querySelectorAll('#movieDesk .with-person')){n.classList.remove('with-person');n.querySelector('.person-tag')?.remove();}
  for(const n of document.querySelectorAll('#movieDesk .person-hold'))n.remove();
 }
 function mark(p,kind,host,make){
  if(!marks.has(p.id))marks.set(p.id,new Map());
  const list=marks.get(p.id);
  let n=list.get(kind);
  if(!n){n=make();list.set(kind,n);}
  n.style.setProperty('--person',colour(p));
  if(n.parentNode!==host)host.append(n);
  return n;
 }
 const hideMark=(p,kind)=>{const n=marks.get(p.id)?.get(kind);if(n)n.remove();};
 const headOf=near=>{
  const page=ui.page(),end=page.seq.duration;
  return Math.max(0,Math.min(end,near.play?near.head+(performance.now()-near.came)/1000*page.seq.fps*near.play:near.head||0));
 };
 function drawn(){
  if(!link||!ui.active())return;
  const content=ui.content(),lanes=content.querySelector('.movie-lanes');
  if(!lanes)return;
  // Everything is measured before anything is drawn, so a long movie is not laid out again for every name.
  const pad=ui.pad(),one=ui.x(1)-pad,x=f=>pad+f*one,left=ui.rail().scrollLeft,height=content.offsetHeight;
  const lane=id=>id?lanes.querySelector('.movie-lane[data-track="'+CSS.escape(id)+'"]'):null,rows=new Map();
  for(const near of link.near.values()){const at=near.point,n=at?.[0]==='time'&&lane(at[3]);if(n&&!rows.has(at[3]))rows.set(at[3],[n.offsetTop+lanes.offsetTop,n.offsetHeight]);}
  for(const n of lanes.querySelectorAll('.with-person')){n.classList.remove('with-person');n.querySelector('.person-tag')?.remove();}
  for(const n of lanes.querySelectorAll('.person-hold'))n.remove();
  let playing=false;
  for(const p of others()){
   const near=link.near.get(p.id),here=near?.movie===ui.page().id&&!near.room;
   if(!here){unmark(p.id);continue;}
   near.pick.forEach((id,i)=>{
    const n=lanes.querySelector('[data-item="'+CSS.escape(id)+'"]');
    if(!n)return;
    n.classList.add('with-person');n.style.setProperty('--person',colour(p));
    if(!i&&!near.hold&&!n.querySelector('.person-tag'))n.append(ui.el('span','person-tag',near.typing===id?p.name+' is typing':p.name));
   });
   if(near.hold){
    const row=lane(near.hold.track);
    if(row){
     const n=ui.el('div','person-hold');n.style.setProperty('--person',colour(p));
     n.style.left=x(near.hold.at)+'px';n.style.width=Math.max(3,near.hold.n*one)+'px';
     if(!near.point)n.append(ui.el('span','',p.name));
     row.append(n);
    }
   }
   const head=mark(p,'head',content,()=>{const n=ui.el('div','person-head');n.append(ui.el('span','',p.name));return n;});
   const at=x(headOf(near));head.style.left=at+'px';head.hidden=at-left<pad-1;
   playing=playing||!!near.play;
   pointer(p,near,x,rows,height);
  }
  if(playing&&!raf)raf=requestAnimationFrame(follow);
  pictured();
 }
 function follow(){
  raf=0;
  if(!link||!ui.active())return;
  let playing=false;
  for(const p of others()){
   const near=link.near.get(p.id),n=marks.get(p.id)?.get('head');
   if(!near?.play||!n)continue;
   playing=true;n.style.left=ui.x(headOf(near))+'px';
  }
  if(playing)raf=requestAnimationFrame(follow);
 }
 function pointer(p,near,x,rows,height){
  const at=near.point;
  if(!at)return hideMark(p,'pointer');
  const make=()=>{const n=ui.el('div','person-pointer');n.append(ui.el('span','',p.name));return n;};
  if(at[0]==='picture'){
   const n=mark(p,'pointer',ui.plane(),make);
   n.style.left=at[1]*100+'%';n.style.top=at[2]*100+'%';
  }else{
   const row=rows.get(at[3]),n=mark(p,'pointer',ui.content(),make);
   n.style.left=x(at[1])+'px';n.style.top=(row?row[0]+at[2]*row[1]:Math.min(at[2],height-10))+'px';
  }
 }
 function pictured(){
  if(!link||!ui.active())return;
  const data=ui.data(),frame=ui.page().seq.at,plane=ui.plane();
  for(const p of others()){
   const near=link.near.get(p.id),c=near?.movie===ui.page().id&&!near.room&&!ui.at().play&&movieModel.get(data.clips,near.pick[0]);
   if(!c||!movieModel.visKinds.includes(c.kind)||c.hidden||frame<c.at||frame>=movieModel.end(c)){hideMark(p,'bounds');continue;}
   const g=ui.picture(c),n=mark(p,'bounds',plane,()=>{const n=ui.el('div','person-bounds');n.append(ui.el('span','',p.name));return n;});
   Object.assign(n.style,{left:g.x/data.width*100+'%',top:g.y/data.height*100+'%',width:g.w/data.width*100+'%',height:g.h/data.height*100+'%',transform:'rotate('+g.rotation+'deg)'});
   n.firstChild.textContent=near.typing===c.id?p.name+' is typing':p.name;
  }
 }
 function visit(p){
  const near=link.near.get(p.id),page=near&&ui.find(near.movie);
  if(!page)throw Error(p.name+' is not on the Edit page now.');
  closeModal();ui.show(page,near.movie===ui.page().id?headOf(near):near.head||0);
 }

 // ── The button and its box
 const face=p=>{const n=ui.el('span','person-face',(p.name.match(/\p{L}|\p{N}/u)?.[0]||'?').toUpperCase());n.style.setProperty('--person',colour(p));n.title=p.name;return n;};
 const waiting=()=>link.client.waiting;
 function status(){
  if(link.over)return ENDS[link.over];
  if(on())return link.role==='view'?'Connected. You can look, not change.':'Connected';
  return 'Not connected. Your changes are safe on this PC'+(waiting()?' and join when the connection is back.':'.');
 }
 function paint(){
  const b=$('headerTogether');
  if(b){
   const here=others(),label=b.querySelector('.action-label'),off=link&&!on(),key=JSON.stringify([!!link,off,here.map(p=>[p.name,p.colour])]);
   if(b.dataset.now!==key){
    b.dataset.now=key;
    b.querySelector('.person-faces')?.remove();
    label.textContent=!link?'Work together':off?'Not connected':here.length?'':'Shared';
    label.hidden=!label.textContent;b.classList.toggle('linked',!!link&&!off);b.classList.toggle('unlinked',!!off);
    if(link&&!off&&here.length){
     const faces=ui.el('span','person-faces');faces.append(...here.slice(0,3).map(face));
     if(here.length>3)faces.append(ui.el('span','person-more','+'+(here.length-3)));
     b.append(faces);
    }
    b.title=!link?'Work on this project with other people':off?'Not connected. Your changes are safe on this PC.':here.length?'Working together with '+here.map(p=>p.name).join(', '):'Shared. Nobody else is here now.';
    b.setAttribute('aria-label',b.title);studioHeader.fit();
   }
  }
  if(box?.isConnected&&!$('modalBackdrop').hidden){if(!box.contains(document.activeElement)||!document.activeElement.matches('input'))draw();}
  else box=null;
 }
 const act=(text,shape,fn,cls='')=>roomTools.action(text,text,shape,fn,cls);
 let page='';
 // What the server offers, so that this box says what will be sent before anything is shared.
 async function ask(){
  try{
   const r=await fetch(server()+'/about'),said=r.ok?await r.json():{};
   offer={files:!!said.files};if(said.invited&&!invite())invited=true;
  }catch{return;}
  if(!link)paint();
 }
 const SENT='Videos go in a smaller size first, everything else as it is. An original video follows when somebody needs it.',KEPT='Your video and sound files stay on this PC.';
 function open(which=''){
  if(!available())throw Error('Working together over the internet is not open yet.');
  page=which;box=ui.el('div','together');draw();if(!link)ask();
  modal('Work together',box,{home:'#headerTogether',width:372,saved:true});
 }
 function input(label,value,placeholder,limit){
  const n=ui.el('input');n.type='text';n.value=value;n.placeholder=placeholder;n.maxLength=limit;n.setAttribute('aria-label',label);n.spellcheck=false;
  return n;
 }
 async function during(b,fn){
  if(b.disabled)return;
  b.disabled=true;b.setAttribute('aria-busy','true');
  try{await fn();}finally{b.disabled=false;b.removeAttribute('aria-busy');}
 }
 function draw(){
  const old=box.querySelector('.together-page')?.scrollTop||0,wrap=ui.el('div','together-page');
  if(!link)outside(wrap);else if(page==='versions')history(wrap);else inside(wrap);
  box.replaceChildren(wrap);wrap.scrollTop=old;
 }
 function outside(wrap){
  const name=input('Your name',myName(),'Your name',40),paste=input('Link to a shared project','','Paste the link you got',300);
  const code=invited&&input('Invite code',invite(),'Invite code',60);
  const share=act('Share this project',icons.people,async()=>{
   const asked=invited;
   try{await during(share,()=>start(name.value,code?code.value:undefined));}
   catch(e){if(invited===asked){if(code&&e.invite)code.focus();throw e;}draw();box.querySelector('[aria-label="Invite code"]')?.focus();return;}
   draw();
  },'commit');
  const enter=act('Join',null,async()=>{await during(enter,()=>join(name.value,paste.value));closeModal();toast('You are in '+quoted(link.name));});
  enter.disabled=true;paste.oninput=()=>{enter.disabled=!paste.value.trim();};
  paste.onkeydown=e=>{if(e.key==='Enter'&&!enter.disabled)enter.click();};
  const line=ui.el('div','together-line');line.append(paste,enter);
  wrap.append(ui.el('p','muted','Edit this project with other people at the same time. '+(!offer?'They get the cuts, titles, names and settings.':offer.files?'They get the cuts, titles, names and settings, and the video, sound and picture files in it. '+SENT:'They get the cuts, titles, names and settings. '+KEPT)),
   roomTools.field('Your name',name),...(code?[roomTools.field('Invite code',code),ui.el('p','muted','For now, only invited people can share a project. Everybody you send a link can join without a code.')]:[]),share,ui.el('h3','','Join a project'),line);
 }
 function inside(wrap){
  const say=ui.el('p',on()?'together-state on':'together-state',status());say.setAttribute('role','status');
  wrap.append(say);
  const people=ui.el('div','together-people');
  for(const p of [...link.people].sort((a,b)=>(b.id===link.me)-(a.id===link.me))){
   const me=p.id===link.me,near=link.near.get(p.id),there=near&&ui.find(near.movie),row=ui.el('div','together-person');
   const where=me?'You':near?.room?'Not on the Edit page':there?there.seq.data.title:'';
   const text=ui.el('span','together-who');text.append(ui.el('strong','',p.name),ui.el('small','muted',[where,p.role==='view'?'can look':''].filter(Boolean).join(' · ')));
   row.append(face(p),text);
   if(!me&&there)row.append(act('Go there',null,()=>visit(p)));
   if(!me&&link.role==='owner'){row.append(roomTools.action('','Remove '+p.name,'remove',()=>{page=page===p.id?'':p.id;draw();}));}
   people.append(row);
  }
  if(link.people.length)wrap.append(people);
  const out=link.role==='owner'&&on()&&others().find(p=>p.id===page);
  if(out){
   const sure=ui.el('div','together-sure');
   sure.append(ui.el('p','',out.name+' keeps a copy as the project is now. The links you sent stop working, so copy a new one for anybody else you want to invite.'),
    act('Remove '+out.name+' now',null,()=>{page='';send({m:'remove',id:out.id});draw();},'commit'));
   wrap.append(sure);
  }
  if(link.role==='owner'&&on()){
   const line=ui.el('div','together-line');
   line.append(act('Copy link to edit',icons.link,()=>copyLink('edit'),out||page==='end'?'':'commit'),act('Copy link to look',icons.link,()=>copyLink('view')));
   wrap.append(line);
  }
  const files=filesPart();if(files)wrap.append(files);
  const line=ui.el('div','together-line');
  if([4000,4006].includes(link.over))line.append(act('Try again',null,()=>{link.over=0;link.tries=0;connect();paint();},'commit'));
  if(on())line.append(act('Versions',icons.clock,()=>{page='versions';draw();}));
  const end=link.role==='owner'?'Stop sharing':'Leave';
  line.append(act(end,null,()=>{page=page==='end'?'':'end';draw();}));
  wrap.append(line);
  if(page==='end'){
   const sure=ui.el('div','together-sure');
   sure.append(ui.el('p','',link.role==='owner'?'The others keep the project as it is now, each on their own PC. Shared versions are deleted.':'You keep the project as it is now on this PC. The others go on without you.'),
    act(end+' now',null,()=>{page='';stop();closeModal();},'commit'));
   wrap.append(sure);
  }
 }
 // How far the files of this project are, on this PC.
 function filesPart(){
  const now=link.placed&&sharedFiles.summary();
  if(!now)return null;
  const part=ui.el('div','together-files');part.dataset.now=JSON.stringify(now);
  part.append(ui.el('h3','','Files'));
  if(now.closed)part.append(ui.el('p','muted',KEPT));
  else{
   for(const line of now.lines)part.append(ui.el('p','muted',line));
   if(now.trouble)part.append(ui.el('p','',now.trouble),act('Try again',null,()=>sharedFiles.again()));
  }
  return part;
 }
 function filesMoved(){
  if(!link?.placed)return;
  ui.filesMoved();
  const old=box?.isConnected&&!$('modalBackdrop').hidden&&box.querySelector('.together-files');
  if(!old)return;
  const next=filesPart();
  if(!next)old.remove();else if(next.dataset.now!==old.dataset.now)old.replaceWith(next);
 }
 const when=at=>new Date(at).toLocaleString(undefined,{month:'short',day:'numeric',hour:'numeric',minute:'2-digit'});
 function history(wrap){
  const line=ui.el('div','together-line');
  line.append(act('Back',null,()=>{page='';draw();}));
  const edits=link.role!=='view'&&on();
  if(edits){
   const name=input('Name of the version','','Name',120),keep=act('Save version',null,()=>{send({m:'save',name:name.value.trim()||'Version'});name.value='';name.blur();},'commit');
   name.onkeydown=e=>{if(e.key==='Enter')keep.click();};
   line.append(name,keep);
  }
  wrap.append(line);
  const list=ui.el('div','together-versions');
  for(const v of link.versions){
   const row=ui.el('div','together-person'),text=ui.el('span','together-who');
   text.append(ui.el('strong','',v.name),ui.el('small','muted',v.who+' · '+when(v.at)));row.append(text);
   if(edits){
    row.append(act('Open beside',null,()=>{link.wanted={id:v.id};send({m:'version',id:v.id});closeModal();}));
    if(v.kind!=='aside')row.append(act('Go back',null,()=>{ui.idle();send({m:'back',id:v.id});page='';closeModal();}));
   }
   list.append(row);
  }
  if(!link.versions.length)list.append(ui.el('p','muted','Save a version to return to it later. Everybody in this project sees it.'));
  wrap.append(list);
 }
 function openVersion(m){
  const id=movieModel.uid(),title=movieModel.clean(m.data.title+' · '+m.name,160);
  const p=ui.add(id,{...m.data,title,assets:m.data.assets.map(a=>({...link.client.data(m.movie)?.assets.find(x=>x.id===a.id)||{offline:true,away:true},...a}))},link.client.link(id,changed));
  if(link.wanted&&!link.wanted.shown){link.wanted.shown=true;ui.show(p,0);}
 }
 // "Save version" anywhere in Studio saves one for everybody too.
 function checkpoint(){if(on()&&link.role!=='view')send({m:'save',name:'Version'});}

 function install(){
  if(panels.mode||ui)return;
  editorDesk.shareBridge(bridge=>{
   ui=bridge;
   return {save,restore,reset,pages,moved,drawn,pictured,typist,looking:()=>link?.role==='view',
    file:sharedFiles.about,want:sharedFiles.want,wanted:sharedFiles.wanted,wantable:sharedFiles.wantable};
  });
  const root=ui.root();
  root.addEventListener('pointermove',pointed);root.addEventListener('pointerleave',pointed);
 }
 return {install,available,open,paint,checkpoint,hold,copied:()=>leave(),
  commands(add){if(available())add('Work together over the internet','Crew',()=>{showRoom('edit');open();},'share|collaborate|team|join|link|live');}};
})();
