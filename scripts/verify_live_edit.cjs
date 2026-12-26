'use strict';
// Several people edit one movie over a slow wire that delays, stops and comes back. In the end everybody
// must have the same movie, it must be a movie the app opens, and nobody's clip may be missing.
const path=require('node:path'),assert=require('node:assert/strict');
let state=1;
const random=()=>{state=(state+0x6D2B79F5)|0;let t=Math.imul(state^state>>>15,1|state);t=t+Math.imul(t^t>>>7,61|t)^t;return((t^t>>>14)>>>0)/4294967296;};
const hex=()=>Math.floor(random()*2**32).toString(16).padStart(8,'0');
Object.defineProperty(globalThis,'crypto',{value:{randomUUID:()=>hex()+'-'+hex().slice(4)+'-4'+hex().slice(5)+'-a'+hex().slice(5)+'-'+hex()+hex().slice(4)},configurable:true});
const ui=path.join(__dirname,'..','studio-ui'),M=require(path.join(ui,'movie-model.js')),L=require(path.join(ui,'live-edit.js'));
const int=(a,b)=>a+Math.floor(random()*(b-a+1)),pick=list=>{if(!list.length)throw Error('Nothing there.');return list[int(0,list.length-1)];},wire=v=>JSON.parse(JSON.stringify(v));

function movie(clips=24){
 const d=M.fresh('Interview',1920,1080,'30');
 d.assets.push(...[0,1,2].map(i=>({id:'file'+i,kind:i<2?'video':'audio',name:'Take '+i+'.mp4',duration:400,width:1920,height:1080,fps:'30',nativeRate:'30/1',audio:[{channels:2}],size:1000+i,
  path:'C:\\Users\\someone\\Private\\take'+i+'.mp4',grant:'secret-grant',modified:'1'+i})));
 const lane=role=>d.tracks.find(t=>t.role===role).id;
 for(let i=0;i<clips;i++){
  const a=d.assets[i%2],n=int(20,80),at=M.duration(d),g=M.uid();
  d.clips.push({...M.assetClip(d,a,lane('picture'),at,i%300,n/30),n,group:g},{...M.assetClip(d,a,lane('dialogue'),at,i%300,n/30),id:M.uid(),kind:'audio',n,group:g});
 }
 d.markers.push({id:M.uid(),at:40,name:'Start'});
 return M.validate(d,true);
}

// What a person can do on the Edit page, through the same calls the page makes.
const acts={
 move(s){const c=pick(s.data.clips);s.mutate('Move clip',d=>M.move(d,c.id,int(0,2400)));},
 drag(s){const c=pick(s.data.clips);s.begin('Move clip');let ok=false;try{for(let i=0;i<4;i++)s.drag(d=>M.move(d,c.id,c.at+i*5));ok=true;}finally{s.finish(ok);}},
 trim(s){const c=pick(s.data.clips);s.mutate('Trim clip',d=>M.trim(d,c.id,c.at+int(0,3),M.end(c)-int(0,8)));},
 rippleTrim(s){const c=pick(s.data.clips);s.mutate('Trim clip',d=>M.trim(d,c.id,c.at,M.end(c)-int(1,5),'ripple'));},
 remove(s){const c=pick(s.data.clips);const g=M.group(s.data,c.id);s.mutate('Remove clip',d=>M.remove(d,c.id));return {gone:g.map(c=>c.id)};},
 close(s){
  const c=pick(s.data.clips),was=new Set(s.data.clips.map(c=>c.id));
  s.mutate('Delete and close gap',d=>M.remove(d,c.id,true));
  const now=new Set(s.data.clips.map(c=>c.id));return {gone:[...was].filter(id=>!now.has(id))};
 },
 split(s){const c=pick(s.data.clips.filter(c=>c.n>4));s.mutate('Split clip',d=>M.splitGroup(d,c.id,c.at+int(1,c.n-1)));},
 title(s){const at=int(0,1500);s.mutate('Add title',d=>{const t=M.titleClip(d,null,at,'Title '+at);t.track=M.placementTrack(d,'title',at,t.n);return M.insert(d,t);});},
 text(s){const c=pick(s.data.clips.filter(c=>c.kind==='title'));s.mutate('Edit title',d=>M.patchClip(d,c.id,{text:'Words '+int(1,999)}));},
 insert(s){const at=pick(s.data.clips).at;s.mutate('Insert',d=>M.placement(d,M.get(d.assets,'file0'),at,'picture','insert',undefined));},
 place(s){const at=int(0,2000);s.mutate('Place media',d=>{const c={...M.assetClip(d,M.get(d.assets,'file1'),null,at,2,2)};c.track=M.placementTrack(d,'picture',at,c.n);return M.insert(d,c);});},
 grade(s){const c=pick(s.data.clips.filter(c=>c.kind==='video'));for(let i=1;i<6;i++)s.mutate('Adjust exposure',d=>M.patchClip(d,c.id,{grade:{...M.get(d.clips,c.id).grade,[pick(['exposure','contrast'])]:i/10}}),'grade'+c.id);},
 gain(s){const c=pick(s.data.clips);for(let i=0;i<8;i++)s.mutate('Volume',d=>M.patchClip(d,c.id,{gain:-i}),'gain'+c.id);},
 fade(s){const c=pick(s.data.clips);const n=int(1,c.n);s.mutate('Fade clip',d=>M.patchClip(d,c.id,{fadeIn:n,fadeOut:n}));},
 speed(s){const c=pick(s.data.clips.filter(c=>c.asset));s.mutate('Change speed',d=>M.retime(d,c.id,pick([.5,1,2])));},
 keys(s){const c=pick(s.data.clips);s.mutate('Add key',d=>M.addKey(d,c.id,'x',c.at+int(0,c.n-1),int(0,300)));},
 marker(s){s.mutate('Add marker',d=>{d.markers.push({id:M.uid(),at:int(0,2000),name:'Mark '+int(1,99)});});},
 track(s){s.mutate('Add track',d=>{M.addTrack(d,pick(['picture','title','music']),'Track '+int(1,99));});},
 dropTrack(s){
  const empty=s.data.tracks.filter(t=>!s.data.clips.some(c=>c.track===t.id));
  if(empty.length)s.mutate('Remove track',d=>{d.tracks=d.tracks.filter(t=>t.id!==empty[0].id);});
 },
 mute(s){const t=pick(s.data.tracks);s.mutate('Mute',d=>M.updateTrack(d,t.id,{mute:!t.mute}));},
 lock(s){const t=pick(s.data.tracks);s.mutate('Lock',d=>M.updateTrack(d,t.id,{locked:!t.locked}));},
 name(s){s.mutate('Rename',d=>{d.title='Interview '+int(1,9);});},
 size(s){if(random()<.15)s.mutate('Change frame',d=>M.sceneSize(d,...pick([[1920,1080,'30'],[1280,720,'60'],[1920,1080,'24']])));},
 cameras(s){
  if(s.data.angles)return s.mutate('Change camera',d=>M.switchCamera?.(d,pick(d.angles.tracks),int(0,300)));
 },
 undo(s){s.history(false);},undo2(s){s.history(false);},redo(s){s.history(true);}
};

function run(seed,{people=3,rounds=60,clips=24,cut=.02,watch=()=>{}}={}){
 state=seed;
 const hub=L.hub(),tally={kept:0,no:{},notes:{},undone:0,since:0},gone=new Set(),added=new Map();
 let now=0;const line=[];
 const later=(ms,fn)=>{line.push({at:now+ms,n:line.length+random()/2,fn});};
 const log=[],team=[];
 function person(name){
  const p={name,on:false,box:[],client:L.client({now:()=>now}),line:0};
  // The wire keeps its order in each direction, like a real connection.
  const send=(dir,fn)=>{const key='last'+dir,at=Math.max(p[key]||0,now+int(5,400));p[key]=at+.001;const live=p.line;later(at-now,()=>{if(p.line===live)fn();});};
  const flush=()=>{if(!p.on)return;const b=p.client.next();if(!b)return;const copy=wire(b);send('up',()=>serve(copy));};
  function serve(b){
   for(const out of hub.take(name,b)){
    watch(out,b);
    if(out.no){tally.no[out.code]=(tally.no[out.code]||0)+1;const o=wire(out);send('down',()=>{p.client.refused(o.no);refresh(null);flush();});continue;}
    if(!out.quiet)log.push(wire(out));
    for(const n of out.notes||[])tally.notes[n.k]=(tally.notes[n.k]||0)+1;
    tally.kept++;
    for(const q of team)if(q.on&&(q===p||!out.quiet)){const o=wire(out);q.send('down',()=>q.hear(o));}
   }
  }
  function refresh(done){
   if(!p.seq||!p.client.has('movie'))return;
   p.seq.receive(p.client.data('movie'));
  }
  p.send=send;
  p.check=why=>{if(p.seq)assert(L.same(L.shared(p.seq.data),p.client.shared('movie')),why+': the page shows what the client holds');};
  p.hear=edit=>{const done=p.client.receive(edit);if(done){if(done.opened&&!p.seq){p.seq=M.sequence(p.client.data('movie'));p.seq.share(p.client.link('movie',flush));}else refresh(done);}p.check('receive');flush();};
  p.join=()=>{
   if(p.on)return;
   p.on=true;p.line++;p.lastup=p.lastdown=0;
   const at=p.client.seq,all=random()<.3||!p.client.sure,ids=p.client.queue.map(i=>i.id),answer=wire(all?
    {seq:hub.seq,movies:[...hub.movies].map(([id,data])=>({id,data})),done:ids.filter(id=>log.some(e=>e.id===id)),shifts:hub.since(at,name)}:
    {edits:log.filter(e=>e.seq>at),done:ids.filter(id=>log.some(e=>e.id===id))});
   send('down',()=>{
    if(all){
     p.client.load(answer);
     if(!p.seq&&p.client.has('movie')){p.seq=M.sequence(p.client.data('movie'));p.seq.share(p.client.link('movie',flush));}else refresh(null);
    }else for(const e of answer.edits){const done=p.client.receive(e);if(done)refresh(done);}
    flush();
   });
  };
  p.leave=()=>{p.on=false;p.line++;p.client.dropped();};
  p.act=()=>{
   if(!p.seq)return;
   const before=new Set(p.seq.data.clips.map(c=>c.id)),name=pick(Object.keys(acts));
   try{
    const out=acts[name](p.seq);
    for(const id of out?.gone||[])gone.add(id);
    if(name.startsWith('undo')||name==='redo')tally.undone++;
    // Undoing an insert takes that clip away, and so does redoing a delete.
    if(name.startsWith('undo')||name==='redo'){const now=new Set(p.seq.data.clips.map(c=>c.id));for(const id of before)if(!now.has(id))gone.add(id);}
    for(const c of p.seq.data.clips)if(!before.has(c.id))added.set(c.id,p.name);
   }catch(e){if(/after you|removed this/.test(e.message))tally.since++;else if(!(e instanceof Error)||e.constructor!==Error)throw e;}
   M.validate(p.seq.data);p.check(name);
  };
  p.flush=flush;return p;
 }
 for(let i=0;i<people;i++)team.push(person('P'+i));
 const first=team[0];
 first.client.load({seq:0,movies:[]});first.on=true;
 first.seq=M.sequence(movie(clips));first.seq.mutate('Rename',d=>{d.title='Before';});
 first.seq.share(first.client.link('movie',first.flush));
 const spin=until=>{while(line.length){line.sort((a,b)=>a.at-b.at||a.n-b.n);if(line[0].at>until)break;const e=line.shift();now=e.at;e.fn();}now=Math.max(now,until);};
 spin(3000);for(const p of team.slice(1))p.join();spin(6000);
 for(let r=0;r<rounds;r++){
  for(const p of team){
   if(p.on&&random()<cut)p.leave();else if(!p.on&&random()<.25)p.join();
   if(random()<.8)p.act();
  }
  spin(now+int(0,300));
 }
 for(const p of team)p.join();
 for(let i=0;i<400&&(line.length||team.some(p=>p.client.waiting));i++){spin(now+1000);for(const p of team)p.flush();}
 const truth=wire(hub.movies.get('movie'));
 M.validate(truth,true);
 for(const p of team){
  assert.equal(p.client.waiting,0,'every change was answered');
  assert.deepEqual(wire(p.client.shared('movie')),truth,p.name+' has the same movie');
  const own=p.seq.data;M.validate(own);
  assert.deepEqual(wire(L.shared(own)),truth,p.name+' sees the same movie');
  assert.equal(own.assets.every(a=>!!a.path),p===first,'files are only found on the PC that has them');
 }
 // Nothing disappears unless somebody took it away.
 const ids=new Set(truth.clips.map(c=>c.id));
 for(const e of log)for(const op of e.ops)if(op.o==='del'&&op.t==='clips')gone.add(op.i);
 const missing=log.flatMap(e=>e.ops).filter(op=>op.o==='add'&&op.t==='clips'&&!ids.has(op.r.id)&&!gone.has(op.r.id));
 assert.equal(missing.length,0,'no clip is lost');
 assert(!/Private|secret-grant|C:\\\\/.test(JSON.stringify(log)),'no file location leaves the PC');
 // Two clips lie over each other only where one person made it so.
 return {tally,edits:log.length,clips:truth.clips.length,bytes:Buffer.byteLength(JSON.stringify(log.slice(1)))};
}

// Two people, and a server that gets their changes in the order the case asks for.
function pair(data=movie(6)){
 const hub=L.hub(),people=['Ana','Ben'].map(name=>({name,client:L.client(),box:[],told:[],sent:0}));
 const [a,b]=people;
 function send(p){
  for(let s=p.client.next();s;s=null){
   const text=JSON.stringify(s);p.sent+=text.length;
   for(const out of hub.take(p.name,JSON.parse(text)))for(const q of out.no||out.quiet?[p]:people)q.box.push(wire(out));
  }
 }
 function read(p){
  for(const out of p.box.splice(0)){
   if(out.no)p.told.push([out.code,out.why]);
   for(const n of out.id&&out.by===p.name&&out.notes||[])p.told.push([n.k]);
   const done=out.no?p.client.refused(out.no):p.client.receive(out);
   if(!p.seq&&p.client.has('m')){p.seq=M.sequence(p.client.data('m'));p.seq.share(p.client.link('m'));}
   else if(done)p.seq.receive(p.client.data('m'));
  }
 }
 const sync=(...order)=>{for(const p of order)send(p);for(let i=0;i<9;i++){people.forEach(read);people.forEach(send);}};
 people.forEach(p=>p.client.load({seq:0,movies:[]}));
 a.seq=M.sequence(data);a.seq.share(a.client.link('m'));sync(a,b);
 const done=()=>{
  const truth=wire(hub.movies.get('m'));M.validate(truth,true);
  for(const p of people){assert.equal(p.client.waiting,0);assert.deepEqual(wire(L.shared(p.seq.data)),truth,p.name+' has the same movie');}
  return truth;
 };
 return {a,b,hub,sync,done,clip:(p,id)=>M.get(p.seq.data.clips,id)};
}
const cases={
 'two settings of one clip are both kept'(){
  const {a,b,sync,done}=pair(),id=a.seq.data.clips[0].id;
  a.seq.mutate('Move',d=>M.patchClip(d,id,{at:5000}));b.seq.mutate('Volume',d=>M.patchClip(d,id,{gain:-6}));sync(a,b);
  const c=M.get(done().clips,id);assert.deepEqual([c.at,c.gain],[5000,-6]);
 },
 'for the same setting the latest wins'(){
  const {a,b,sync,done}=pair(),id=a.seq.data.clips[0].id;
  a.seq.mutate('Volume',d=>M.patchClip(d,id,{gain:-3}));b.seq.mutate('Volume',d=>M.patchClip(d,id,{gain:-9}));sync(b,a);
  assert.equal(M.get(done().clips,id).gain,-3);
 },
 'a fade that became too long is shortened'(){
  const {a,b,sync,done}=pair(),c=a.seq.data.clips[0];
  a.seq.mutate('Trim',d=>M.trim(d,c.id,c.at,c.at+10));b.seq.mutate('Fade',d=>M.patchClip(d,c.id,{fadeIn:20}));sync(a,b);
  assert.equal(M.get(done().clips,c.id).fadeIn,10);assert(b.told.some(t=>t[0]==='fade'));
 },
 'a deleted clip stays deleted, and undo brings it back'(){
  const {a,b,sync,done}=pair(),id=a.seq.data.clips[0].id;
  a.seq.mutate('Delete',d=>M.remove(d,id));b.seq.mutate('Volume',d=>M.patchClip(d,id,{gain:-9}));sync(a,b);
  assert(!M.get(done().clips,id));assert(b.told.some(t=>t[0]==='gone'));
  a.seq.history();sync(a);assert(M.get(done().clips,id));
 },
 'undo takes back your own last change and nobody else\'s'(){
  const {a,b,sync,done}=pair(),[x,,y]=a.seq.data.clips.map(c=>c.id);
  a.seq.mutate('Volume',d=>M.patchClip(d,x,{gain:-3}));sync(a);
  b.seq.mutate('Volume',d=>M.patchClip(d,y,{gain:-9}));sync(b);
  a.seq.history();sync(a);
  let d=done();assert.equal(M.get(d.clips,x).gain,undefined);assert.equal(M.get(d.clips,y).gain,-9);
  a.seq.history(true);sync(a);d=done();assert.equal(M.get(d.clips,x).gain,-3);
 },
 'undo leaves a setting alone that somebody changed after you'(){
  const {a,b,sync,done}=pair(),id=a.seq.data.clips[0].id;
  a.seq.mutate('Speed',d=>M.patchClip(d,id,{opacity:.5}));a.seq.mutate('Volume',d=>M.patchClip(d,id,{gain:-3}));sync(a);
  b.seq.mutate('Volume',d=>M.patchClip(d,id,{gain:-9}));sync(b);
  assert.throws(()=>a.seq.history(),/after you/);a.seq.history();sync(a);
  const c=M.get(done().clips,id);assert.deepEqual([c.gain,c.opacity],[-9,undefined]);
 },
 'what somebody adds later moves along when a gap closes'(){
  const {a,b,sync,done}=pair(),[first]=a.seq.data.clips,n=first.n;
  a.seq.mutate('Delete and close gap',d=>M.remove(d,first.id,true));
  b.seq.mutate('Add title',d=>M.insert(d,{...M.titleClip(d,d.tracks.find(t=>t.role==='title').id,300,'Later'),id:'later'}));sync(b,a);
  assert.equal(M.get(done().clips,'later').at,300-n);
 },
 'a gap that two people close closes once'(){
  const {a,b,sync,done}=pair(),[first]=a.seq.data.clips,all=a.seq.data.clips.length,total=a.seq.duration;
  for(const p of [a,b])p.seq.mutate('Delete and close gap',d=>M.remove(d,first.id,true));sync(a,b);
  const d=done();assert.equal(M.duration(d),total-first.n);assert.equal(d.clips.length,all-2);assert.equal(d.tracks.length,4);
  a.seq.history();sync(a);assert.equal(M.duration(done()),total);
 },
 'two clips in one place are both kept, on two tracks'(){
  const {a,b,sync,done}=pair(),lane=a.seq.data.tracks[1].id;
  for(const p of [a,b])p.seq.mutate('Add title',d=>M.insert(d,{...M.titleClip(d,lane,50,p.name),id:p.name}));sync(a,b);
  const d=done();assert.equal(M.get(d.clips,'Ana').track,lane);assert.notEqual(M.get(d.clips,'Ben').track,lane);assert.deepEqual(b.told,[['track']]);
 },
 'a dissolve one person makes stays a dissolve'(){
  const {a,sync,done}=pair(),c=a.seq.data.clips[2];
  a.seq.mutate('Dissolve',d=>M.transition(d,c.id,'dissolve',8));sync(a);
  assert.equal(done().tracks.length,4);assert.deepEqual(a.told,[]);
 },
 'a track that somebody still uses comes back'(){
  const {a,b,sync,done}=pair(),lane=a.seq.data.tracks.find(t=>t.role==='music').id;
  a.seq.mutate('Delete track',d=>{d.tracks=d.tracks.filter(t=>t.id!==lane);});
  b.seq.mutate('Add music',d=>M.insert(d,{...M.assetClip(d,d.assets[2],lane,0),id:'song'}));sync(a,b);
  const d=done();assert.equal(M.get(d.clips,'song').track,lane);assert(M.get(d.tracks,lane));
 },
 'a track somebody just used is not deleted'(){
  const {a,b,sync,done}=pair(),lane=a.seq.data.tracks.find(t=>t.role==='music').id;
  b.seq.mutate('Add music',d=>M.insert(d,{...M.assetClip(d,d.assets[2],lane,0),id:'song'}));
  a.seq.mutate('Delete track',d=>{d.tracks=d.tracks.filter(t=>t.id!==lane);});sync(b,a);
  assert(M.get(done().tracks,lane));
 },
 'a locked track stays as it is'(){
  const {a,b,sync,done}=pair(),c=a.seq.data.clips[0];
  a.seq.mutate('Lock',d=>M.updateTrack(d,c.track,{locked:true}));b.seq.mutate('Volume',d=>M.patchClip(d,c.id,{gain:-9}));sync(a,b);
  assert.equal(M.get(done().clips,c.id).gain,undefined);assert.equal(b.told[0][0],'locked');
 },
 'one drag of a slider is one step back'(){
  const {a,sync,done}=pair(),id=a.seq.data.clips[0].id;
  for(let i=1;i<90;i++)a.seq.mutate('Exposure',d=>M.patchClip(d,id,{grade:{...M.get(d.clips,id).grade,exposure:i/90}}),'exposure');
  sync(a);assert(a.sent<9000,'a slider sends little: '+a.sent);
  a.seq.history();sync(a);assert.equal(M.get(done().clips,id).grade,undefined);
 },
 'two people cut cameras at the same time'(){
  const d=movie(4),lane=M.addTrack(d,'picture','Camera 2'),one=d.clips.find(c=>c.kind==='video').track;
  d.clips.push({...M.assetClip(d,d.assets[1],lane,0,0,6)});M.cameras(d,[one,lane]);
  const {a,b,sync,done}=pair(d);
  a.seq.mutate('Change camera',v=>{v.angles={...v.angles,cuts:[...v.angles.cuts,{at:40,track:lane}]};});
  b.seq.mutate('Change camera',v=>{v.angles={...v.angles,cuts:[...v.angles.cuts,{at:60,track:lane}]};});sync(a,b);
  assert.deepEqual(done().angles.cuts.map(c=>c.at),[0,40,60]);
  a.seq.history();sync(a);assert.deepEqual(done().angles.cuts.map(c=>c.at),[0,60]);
 },
 'a nested movie moves as one'(){
  const {a,b,sync,done}=pair(),child=M.sequence(movie(3)).data;let nest;
  a.seq.mutate('Add nested movie',d=>{nest=M.attach(d,[{id:'child',data:child,version:'v1'},{id:'m',data:a.seq.data}],'m','child',{at:900});});sync(a);
  b.seq.mutate('Move nested movie',d=>M.moveNest(d,nest,1500));a.seq.mutate('Delete and close gap',d=>M.remove(d,d.clips[0].id,true));sync(a,b);
  assert(done().nests[0].at<1500);
 },
 'your own files stay on your PC'(){
  const {a,b,hub,sync,done}=pair();
  assert(!/Private|secret/.test(JSON.stringify([...hub.movies])));assert(b.seq.data.assets.every(f=>f.offline&&!f.path));assert(a.seq.data.assets.every(f=>f.path));
  const before=hub.seq;
  b.seq.mutate('Relink media',d=>{d.assets[0]={...d.assets[0],path:'D:\\\\Mine\\\\take0.mp4',size:1000,modified:'5',offline:false};});sync(b);
  assert.equal(hub.seq,before);assert.equal(b.seq.data.assets[0].path.slice(0,2),'D:');assert(!b.seq.data.assets[0].offline);
  a.seq.mutate('Volume',d=>M.patchClip(d,d.clips[0].id,{gain:-2}));sync(a);done();assert(b.seq.data.assets[0].path);assert(!b.seq.undoLabel);
 },
 'a small copy stays between you and your PC'(){
  const {a,b,hub,sync,done}=pair(),id='file0',real=wire(M.get(a.seq.data.assets,id)),online=()=>JSON.stringify(hub.movies.get('m').assets);
  const was=online(),of=Object.fromEntries(L.COPY.filter(k=>real[k]!==undefined).map(k=>[k,real[k]]));
  const give=own=>{assert.deepEqual(b.client.put(id,own),['m']);b.seq.receive(b.client.data('m'));sync(b,a);};
  const mine=()=>M.get(b.seq.data.assets,id);
  give({path:'D:\\Private\\small.mp4',grant:'secret-small',modified:'7',size:90,pixel:'yuv420p',codec:'h264',audio:[{channels:1}],small:{width:960,height:540,mark:'m',of}});
  // The picture keeps the size of the original, so crops and positions mean the same for everybody.
  assert.deepEqual([mine().size,mine().codec,mine().width,mine().offline,mine().away],[90,'h264',1920,undefined,undefined]);
  assert.equal(L.stamp(a.seq.data),L.stamp(b.seq.data));
  // Work goes on with it: cutting, a new name, taking that back, and an answer from the others.
  const clip=b.seq.data.clips.find(c=>c.asset===id);
  b.seq.mutate('Split clip',d=>M.splitGroup(d,clip.id,clip.at+5));b.seq.mutate('Rename',d=>{d.assets=d.assets.map(f=>f.id===id?{...f,name:'Beach'}:f);});sync(b,a);assert.equal(M.get(a.seq.data.assets,id).name,'Beach');
  a.seq.mutate('Volume',d=>M.patchClip(d,a.seq.data.clips[0].id,{gain:-3}));sync(a,b);b.seq.history(false);sync(b,a);
  assert.equal(mine().size,90);assert.equal(mine().small.width,960);assert(!M.get(a.seq.data.assets,id).small);assert.equal(online(),was);
  assert(!/small|secret|Private|yuv420p/.test(JSON.stringify([...hub.movies])));
  // A saved project opens with the small copy, and still nobody else hears of it.
  const again=L.client();again.load({seq:0,movies:[]});again.resume('m',wire(b.seq.data));
  assert.deepEqual([M.get(again.data('m').assets,id).size,M.get(again.data('m').assets,id).small.of.size],[90,real.size]);
  assert.equal(L.stamp(again.data('m')),L.stamp(a.seq.data));
  // The original arrives.
  give({path:'D:\\Private\\real.mp4',grant:'secret-real',modified:'8',size:real.size});
  assert.deepEqual([mine().size,mine().small,mine().audio],[real.size,undefined,real.audio]);assert.equal(online(),was);done();
 },
 'a drag goes on while others edit'(){
  const {a,b,sync,done}=pair(),x=a.seq.data.clips[0],y=a.seq.data.clips[4];
  a.seq.begin('Move clip');a.seq.drag(d=>M.move(d,x.id,4000));b.seq.mutate('Volume',d=>M.patchClip(d,y.id,{gain:-9}));sync(b);
  assert.equal(M.get(a.seq.data.clips,x.id).at,4000);assert.equal(M.get(a.seq.data.clips,y.id).gain,-9);a.seq.finish(true);sync(a);
  assert.equal(M.get(done().clips,x.id).at,4000);
 },
 'steps from before sharing can be undone, and after it too'(){
  const s=M.sequence(movie(6)),id=s.data.clips[0].id,start=wire(L.shared(s.data));
  s.mutate('Volume',d=>M.patchClip(d,id,{gain:-2}));s.mutate('Volume',d=>M.patchClip(d,id,{gain:-4}));
  const c=L.client();c.load({seq:0,movies:[]});s.share(c.link('m'));s.history();assert.equal(s.clip?.gain??M.get(s.data.clips,id).gain,-2);
  s.mutate('Opacity',d=>M.patchClip(d,id,{opacity:.3}));s.unshare();assert(s.data.assets[0].path);s.history();s.history();assert.deepEqual(wire(L.shared(s.data)),start);
 },
 'closing a gap in a long movie is one short message'(){
  const {a,sync,done}=pair(movie(5000));a.sent=0;
  const t=performance.now();a.seq.mutate('Delete and close gap',d=>M.remove(d,d.clips[0].id,true));const took=performance.now()-t;sync(a);done();
  assert(a.sent<900,a.sent+' bytes');return Math.round(took)+' ms, '+a.sent+' bytes for '+a.seq.data.clips.length+' clips';
 },
 'a change nobody can read is turned down'(){
  const hub=L.hub(),bad=ops=>hub.take('x',{seen:0,changes:[{id:'c1',movie:'m',name:'x',g:'30 1920x1080',ops}]})[0].no;
  hub.take('x',{seen:0,changes:[{id:'c0',movie:'m',name:'x',ops:[{o:'open',r:L.shared(movie(2))}]}]});
  const id=hub.movies.get('m').clips[0].id,was=JSON.stringify([...hub.movies]);
  for(const ops of [[{o:'set',t:'clips',i:id,v:{__proto__x:[1]}}],[{o:'set',t:'clips',i:id,v:{'__proto__/x':[1]}}],[{o:'set',t:'clips',i:id,v:{x:['1']}}],[{o:'set',t:'movie',v:{clips:[[]]}}],
   [{o:'set',t:'clips',i:id,v:{at:[-4]}}],[{o:'set',t:'clips',i:id,v:{track:['nowhere']}}],[{o:'nothing'}],[null],'x',[{o:'del',t:'tracks'}],[{o:'add',t:'markers',r:{id:'k',at:'soon',name:'x'}}],[{o:'shift',f:1.5,d:2}]])
   assert(bad(ops),JSON.stringify(ops));
  assert.equal(JSON.stringify([...hub.movies]),was);
 }
};

module.exports={run,pair,cases,movie,acts,M,L,wire};
if(require.main===module){
 for(const [name,test] of Object.entries(cases)){
  state=7;let more;
  try{more=test();}catch(e){console.error('FAILED: '+name);throw e;}
  console.log('ok  '+name+(more?' ('+more+')':''));
 }
 const args=process.argv.slice(2),n=Number(args[0]||60),from=Number(args[1]||1),total={edits:0,no:{},notes:{},undone:0,since:0,bytes:0},start=Date.now();
 for(let seed=from;seed<from+n;seed++){
  let out;
  try{out=run(seed,{people:2+seed%4,rounds:40+seed%50,clips:seed%5?8+seed%20:1,cut:seed%3?.03:.12});}catch(e){console.error('seed '+seed);throw e;}
  total.edits+=out.edits;total.bytes+=out.bytes;total.undone+=out.tally.undone;total.since+=out.tally.since;
  for(const k of ['no','notes'])for(const [c,v] of Object.entries(out.tally[k]))total[k][c]=(total[k][c]||0)+v;
 }
 console.log(JSON.stringify({sessions:n,seconds:(Date.now()-start)/1000,...total}));
}
