'use strict';

// The video, sound and picture files of a project that several people share. together.js keeps the connection
// and the Edit page shows the files. This file decides what this PC sends and fetches, and in which order:
// first small copies, so that everybody can start, and an original only when somebody asks for it.
// The program does the work itself (file_share.rs). Where a file is on this PC is never told to anybody.
const sharedFiles=(()=>{
 const COPY=liveEdit.COPY,FETCHES=2,AGAIN=[5,15,60,300];
 let host=null,timer=0,quick=0,ticking=false,known=false,closed=true,off=false,held=null,space=null,full=0;
 let order=null,orderKey=[],news=false;
 const marks=new Map(),rows=new Map(),names=new Map();     // What the server says: which content an asset has, and what is known about that content.
 const seen=new Map(),bad=new Map();                       // The content of the files on this PC, by place, size and time.
 const jobs=new Map(),claims=new Map(),later=new Map();    // What is on its way, what this PC offered to do, and what has to wait.
 const told=new Set(),other=new Set();

 const now=()=>performance.now();
 const run=(action,args={})=>native('studio_files',{action,args});
 const has=a=>!!a&&!a.offline&&typeof a.path==='string'&&!!a.path;
 const whole=a=>has(a)&&!a.small;
 const stamp=a=>a.path+'|'+a.size+'|'+a.modified;
 const entry=a=>({id:a.id,path:a.path,grant:a.grant||null});
 const content=a=>marks.get(a.id)||a.small?.mark||null;
 const pick=(a,keys)=>Object.fromEntries(keys.filter(k=>a[k]!==undefined).map(k=>[k,a[k]]));
 const busyLive=()=>!!(state.streaming||state.studio?.recording?.active);
 const working=()=>!!host&&known&&!closed&&!off&&typeof native==='function';
 const name=id=>names.get(id)||'Somebody';
 const label=a=>'“'+movieModel.takeLabel(a.name)+'”';
 const doing=(row,kind)=>row.doing.find(d=>d.kind===kind);

 // ── Which files the shared movies use. What the open movie needs first is first.
 function list(){
  const pages=host.pages(),key=[host.page().id,...pages.map(p=>p.seq.data)];
  if(order&&key.length===orderKey.length&&key.every((v,i)=>v===orderKey[i]))return order;
  const found=new Map();
  for(const p of pages){
   if(!p.seq.shared)continue;
   const first=new Map(),mine=p===host.page()?0:1e9;
   for(const c of p.seq.data.clips)if(c.asset&&!(first.get(c.asset)<=c.at))first.set(c.asset,c.at);
   for(const a of p.seq.data.assets){
    const at=first.has(a.id)?mine+first.get(a.id)/p.seq.fps:2e9+mine;
    if(!(found.get(a.id)?.at<=at))found.set(a.id,{a,at});
   }
  }
  orderKey=key;order=[...found.values()].sort((x,y)=>x.at-y.at).map(v=>v.a);
  return order;
 }

 // ── One round. It costs next to nothing while there is nothing to do.
 async function tick(){
  if(ticking||!host)return;
  ticking=true;const mine=host;
  try{
   if(!working()||!host.placed())return;
   const live=busyLive();
   if(held!==live){held=live;news=true;await run('hold',{yes:live});}
   if(jobs.size)await poll();
   if(host!==mine||!host.on())return;
   const all=list();
   await look(all);
   if(host!==mine||!host.on())return;
   for(const [kind,c] of claims)if(now()-c.at>6000)claims.delete(kind);
   if(!held){give(all);await get(all);}
  }catch(e){
   // A version of Studio without this part. Everybody keeps their own files then.
   if(/studio_files|not found|unknown/i.test(String(e?.message||e)))off=true;else console.warn('files',e);
  }finally{ticking=false;if(news&&host===mine){news=false;host.changed();}}
 }
 function soon(){if(!quick&&host)quick=setTimeout(()=>{quick=0;tick();},60);}
 const wait=(key,ms)=>{const w=later.get(key)||{n:0};later.set(key,{n:w.n+1,until:now()+(ms??AGAIN[Math.min(w.n,AGAIN.length-1)]*1000),why:w.why});};
 const waits=key=>(later.get(key)?.until||0)>now();

 // What each file is, by its content. Then the others hear which files belong together and who has them.
 async function look(all){
  const open=all.filter(a=>whole(a)&&!a.held&&!seen.has(stamp(a))&&!((bad.get(stamp(a))||0)>now())).slice(0,16);
  if(open.length){
   const r=await run('marks',{entries:open.map(entry)});
   for(const m of r.marks||[]){
    const a=open.find(a=>a.id===m.id);
    if(m.mark)seen.set(stamp(a),m.mark);else if(a)bad.set(stamp(a),now()+60000);
   }
   if(open.length===16)soon();
  }
  const pairs=[],have=new Set(),mine=new Set(),gone=new Set();
  for(const a of all){
   const mark=a.small?.mark||(whole(a)?seen.get(stamp(a)):null),given=marks.get(a.id);
   if(!mark){if(given&&(a.away||a.offline&&!a.held))gone.add(given);continue;}
   if(given&&given!==mark){if(!other.has(a.id)){other.add(a.id);news=true;}continue;}
   if(other.delete(a.id))news=true;
   if(!given&&!told.has(a.id+mark)){told.add(a.id+mark);pairs.push([a.id,mark]);}
   if(!whole(a)){gone.add(mark);continue;}
   mine.add(mark);
   if(!rows.get(mark)?.at.includes(host.me)&&!told.has(mark)){told.add(mark);have.add(mark);}
  }
  const lost=host.busy()?[]:[...gone].filter(m=>!mine.has(m)&&rows.get(m)?.at.includes(host.me));
  for(const m of lost){told.delete(m);const row=rows.get(m);row.at=row.at.filter(id=>id!==host.me);}
  if(!host.view()&&(pairs.length||have.size||lost.length))host.send({m:'files',marks:pairs,have:[...have],lost});
 }

 // ── Sending. One PC does one file at a time: it offers to, and begins when the server says it is the one.
 function give(all){
  if(host.view())return;
  for(const kind of ['original','small']){
   if(claims.has(kind)||kind==='small'&&full>now()||[...jobs.values()].some(j=>j.way==='send'&&j.kind===kind))continue;
   const a=all.find(a=>{
    const mark=whole(a)&&seen.get(stamp(a)),row=mark&&marks.get(a.id)===mark&&rows.get(mark);
    if(!row||row[kind]?.done||kind==='original'&&!row.want.length||waits('send '+kind+' '+mark))return false;
    return !row.doing.some(d=>d.kind===kind&&d.who!==host.me&&d.step!=='failed');
   });
   if(!a)continue;
   const mark=seen.get(stamp(a));
   claims.set(kind,{a,mark,kind,at:now()});
   host.send({m:'work',mark,kind,step:kind==='small'?'make':'send',done:0});
  }
 }
 async function begin({a,mark,kind}){
  const r=await run('send',{entry:entry(a),mark,kind,...host.where()}),key='send '+kind+' '+mark;
  if(r.error)return failed(key,{way:'send',kind,mark,name:a.name},r);
  jobs.set(key,{id:r.id,way:'send',kind,mark,name:a.name,step:'',done:0});news=true;
 }

 // ── Fetching
 async function get(all){
  const here=new Map(all.filter(whole).map(a=>[seen.get(stamp(a)),a])),counts={small:0,original:0},next=[];
  for(const j of jobs.values())if(j.way==='fetch')counts[j.kind]++;
  for(const a of all){
   if(whole(a)||a.held||!a.small&&!a.away)continue;
   const mark=content(a),row=rows.get(mark);
   if(!mark||!row)continue;
   // The same file is on this PC already, under another name or in another movie.
   if(here.has(mark)){put(a,facts(here.get(mark)));continue;}
   const wanted=row.want.includes(host.me)&&(row.original?.done||row.original?.have);
   if(wanted)next.push([a,mark,'original',row.original.done]);
   if(!has(a)&&(row.small?.done||row.small?.have))next.push([a,mark,'small',row.small.done]);
  }
  // What is online completely comes before what is still being sent.
  next.sort((x,y)=>y[3]-x[3]);
  for(const [a,mark,kind] of next){
   const key='fetch '+kind+' '+mark;
   if(jobs.has(key)||waits(key)||counts[kind]>=(kind==='small'?FETCHES:1))continue;
   counts[kind]++;
   const r=await run('fetch',{mark,kind,...host.where()});
   if(r.error){failed(key,{way:'fetch',kind,mark,name:a.name},r);continue;}
   jobs.set(key,{id:r.id,way:'fetch',kind,mark,name:a.name,step:'fetch',done:0});news=true;
  }
 }
 const facts=a=>pick(a,['path','grant','size','modified','captured']);
 function put(a,own){host.put(a.id,own);news=true;}
 async function arrived(key,j,path){
  const mine=host,[info]=await host.inspect([path]);
  if(host!==mine)return;
  if(!info||info.error)return failed(key,j,{code:'file',error:info?.error||'Studio could not open this file.'});
  const mark=(await run('marks',{entries:[entry(info)]})).marks?.[0]?.mark,same=mark===j.mark;
  if(host!==mine)return;
  if(j.kind==='original'&&!same)return failed(key,j,{code:'file',error:'This file arrived damaged.'});
  if(same)seen.set(stamp(info),mark);
  later.delete(key);
  for(const a of list())if(content(a)===j.mark&&!whole(a)&&(same||!has(a))){
   const own=facts(info);
   if(!same)Object.assign(own,pick(info,COPY),{small:{width:info.width,height:info.height,mark:j.mark,of:pick(liveEdit.strip(a),COPY)}});
   put(a,own);
  }
  if(j.kind==='original'){const row=rows.get(j.mark);if(row)row.want=row.want.filter(id=>id!==host.me);host.say('The original of '+label(j)+' is here.');}
 }

 // ── How far everything is
 async function poll(){
  const {jobs:states=[]}=await run('jobs'),by=new Map(states.map(s=>[s.id,s]));
  for(const [key,j] of [...jobs]){
   const s=by.get(j.id);
   if(!s){jobs.delete(key);continue;}
   if(s.state==='done'){
    jobs.delete(key);news=true;
    if(j.way==='send'){later.delete(key);host.send({m:'work',mark:j.mark,kind:j.kind});}else await arrived(key,j,s.path);
    if(!host)return;
    continue;
   }
   if(s.state==='failed'){jobs.delete(key);news=true;failed(key,j,s);continue;}
   const done=s.total?Math.floor(s.done/s.total*100)/100:0,text=s.step+done+s.state;
   Object.assign(j,{step:s.step||j.step,done,state:s.state});
   if(j.text!==text){j.text=text;news=true;}
   if(j.way==='send'&&host.on()&&j.said!==j.step+done){j.said=j.step+done;host.send({m:'work',mark:j.mark,kind:j.kind,step:j.step==='make'?'make':'send',done});}
  }
 }
 // Some troubles pass by themselves. The others stay until somebody presses “Try again” or the file changes.
 function failed(key,j,{code,error}){
  news=true;
  if(code==='stopped'){if(j.way==='send')host.send({m:'work',mark:j.mark,kind:j.kind});return;}
  if(code==='changed'){for(const [k,m] of seen)if(m===j.mark)seen.delete(k);told.delete(j.mark);}
  if(code==='space')full=now()+600000;
  const lasting=code==='file'||code==='disk';
  wait(key,lasting?1e12:undefined);
  if(lasting||code==='space')later.get(key).why={name:j.name,way:j.way,kind:j.kind,code,text:error};
  if(j.way==='send')host.send({m:'work',mark:j.mark,kind:j.kind,...(lasting?{step:'failed',why:error}:{})});
 }
 function again(){later.clear();full=0;bad.clear();news=true;soon();}

 // ── What the server says
 function take(m){
  if(!host)return;
  if(m.all){marks.clear();rows.clear();names.clear();told.clear();other.clear();claims.clear();known=true;closed=!!m.closed;for(const j of jobs.values())j.said='';}
  for(const [asset,mark] of m.marks||[])marks.set(asset,mark);
  for(const [id,text] of Object.entries(m.names||{}))names.set(id,text);
  if(m.space){if(space&&m.space.used<space.used)full=0;space=m.space;}
  for(const row of m.list||[]){
   rows.set(row.mark,row);
   for(const kind of ['small','original']){
    const d=row.doing.find(d=>d.kind===kind&&d.step!=='failed'),c=claims.get(kind),j=jobs.get('send '+kind+' '+row.mark);
    if(c?.mark===row.mark&&d){claims.delete(kind);if(d.who===host.me)begin(c).catch(e=>console.warn('files',e));}
    // Two PCs began while they could not hear each other. The one the server knows goes on.
    else if(j&&d&&d.who!==host.me)run('stop',{id:j.id}).catch(()=>{});
   }
  }
  news=true;soon();
 }
 function open(h,old=[]){
  close();host=h;held=null;known=false;closed=true;off=typeof native!=='function';
  for(const r of Array.isArray(old)?old.slice(0,8192):[])if(Array.isArray(r)&&typeof r[0]==='string'&&/^[0-9a-f]{64}$/.test(r[1]))seen.set(r[0],r[1]);
  timer=setInterval(tick,1000);
 }
 function close(){
  if(!host)return;
  clearInterval(timer);clearTimeout(quick);quick=0;host=null;order=null;orderKey=[];space=null;full=0;news=false;known=false;closed=true;
  if(jobs.size)run('stop').catch(()=>{});
  for(const m of [marks,rows,names,seen,bad,jobs,claims,later,told,other])m.clear();
 }
 // The files looked at already are not read again next time.
 const save=()=>host&&seen.size?{seen:list().filter(a=>whole(a)&&seen.has(stamp(a))).map(a=>[stamp(a),seen.get(stamp(a))])}:{};

 // ── Asking for originals
 const wantable=a=>{const row=working()&&!host.view()&&rows.get(content(a));return !!row&&!whole(a)&&(row.at.some(id=>id!==host.me)||!!row.original?.done);};
 const wanted=a=>!!(working()&&rows.get(content(a))?.want.includes(host.me));
 function want(assets,yes=true){
  const list=[...new Set(assets.filter(yes?wantable:wanted).map(content))];
  if(!list.length)return;
  if(!host.on())throw Error('Connect to the internet first, so that the others hear it.');
  host.send({m:'want',marks:list,yes});
  for(const mark of list){
   const row=rows.get(mark),j=jobs.get('fetch original '+mark);
   row.want=row.want.filter(id=>id!==host.me);later.delete('fetch original '+mark);
   if(yes)row.want.push(host.me);else if(j)run('stop',{id:j.id}).catch(()=>{});
  }
  news=true;soon();
 }

 // ── In words. `word` is for a short place, `note` for a full sentence.
 const percent=v=>Math.round((v||0)*100)+'%';
 function holder(row){
  const ids=row.at.filter(id=>id!==host.me),near=ids.find(host.here);
  return ids.length?{who:name(near||ids[0]),here:!!near}:null;
 }
 function coming(row,kind,what){
  const j=jobs.get('fetch '+kind+' '+row.mark),d=doing(row,kind),h=holder(row),trouble=later.get('fetch '+kind+' '+row.mark)?.why;
  if(trouble)return {word:'Not fetched',note:'The '+what+' could not be fetched. '+trouble.text};
  if(j)return {word:(kind==='small'?'Small copy ':'Original ')+percent(j.done),note:'The '+what+' is on its way: '+percent(j.done)+'.',part:j.done};
  if(row[kind]?.done)return {word:kind==='small'?'Small copy soon':'Original soon',note:'The '+what+' is next.',part:0};
  if(d?.step==='failed')return {word:'Waits for '+name(d.who),note:name(d.who)+' could not send the '+what+'. '+(d.why||'')};
  if(d)return {word:name(d.who)+(d.step==='make'?' prepares it ':' sends it ')+percent(d.done),note:name(d.who)+(d.step==='make'?' prepares the ':' is sending the ')+what+': '+percent(d.done)+'.',part:0};
  if(!h)return {word:'Nobody has it here',note:'Nobody in this project has this file on their PC any more.'};
  return h.here?{word:'Waits for '+h.who,note:h.who+' sends the '+what+' soon.',part:0}:
   {word:'Waits for '+h.who,note:h.who+' has this file. The '+what+' comes when their PC is on and this project is open there.'};
 }
 function about(a){
  if(a.small&&!working())return {word:'Small copy',note:'You edit with a small copy.',small:true};
  if(!working())return null;
  if(other.has(a.id))return {word:'Not the same file',note:'The others have a different file here, so the cuts may not match.'};
  const row=rows.get(content(a));
  if(!row||whole(a))return a.small?{word:'Small copy',note:'You edit with a small copy.',small:true}:null;
  const asked=row.want.includes(host.me);
  if(has(a))return asked?{...coming(row,'original','original'),small:true,asked}:
   {word:'Small copy',note:'You edit with a small copy.',small:true,get:wantable(a)};
  return a.away||a.small?{...coming(row,'small',a.kind==='video'?'small copy':'file'),asked,get:!asked&&wantable(a)}:null;
 }
 const bytes=n=>n>=1e12?(n/1e12).toFixed(1)+' TB':n>=1e9?(n/1e9).toFixed(n<1e10?1:0)+' GB':Math.max(1,Math.round(n/1e6))+' MB';
 // Everything the box says about files. Nothing while files cannot be sent.
 function summary(){
  if(!host||!known)return null;
  if(!working())return {closed:true};
  const lines=[],count=n=>n+(n===1?' file':' files'),left={give:new Set(),get:new Set(),wait:new Set()};
  for(const a of list()){
   const mark=content(a),row=rows.get(mark);
   if(!row)continue;
   if(whole(a)){if(!host.view()&&(!row.small?.done||row.want.some(id=>id!==host.me)&&!row.original?.done))left.give.add(mark);}
   else if(!has(a)&&(a.away||a.small))(row.small?.done||row.small?.have?left.get:left.wait).add(mark);
   else if(row.want.includes(host.me))(row.original?.done||row.original?.have?left.get:left.wait).add(mark);
  }
  const now1=(way,verb)=>{const j=[...jobs.values()].filter(j=>j.way===way).sort((x,y)=>y.done-x.done)[0];return j?' '+(j.step==='make'?'Preparing ':verb)+label(j)+' '+percent(j.done)+'.':'';};
  if(held&&(left.give.size||left.get.size))lines.push('Files wait while you are live or recording.');
  else{
   if(left.give.size)lines.push(count(left.give.size)+' left to send.'+now1('send','Sending '));
   if(left.get.size)lines.push(count(left.get.size)+' left to get.'+now1('fetch','Getting '));
  }
  if(left.wait.size)lines.push(count(left.wait.size)+(left.wait.size===1?' waits':' wait')+' for somebody else’s PC.');
  if(!lines.length)lines.push(list().length?'All files are ready.':'No files yet.');
  if(space)lines.push(bytes(space.used)+' of '+bytes(space.of)+' used online.');
  const trouble=full>now()?'The space online is full. New files wait until there is room, and nothing is deleted.':
   [...later.values()].filter(w=>w.why&&w.why.code!=='space').map(w=>label(w.why)+(w.why.way==='send'?' could not be sent. ':' could not be fetched. ')+w.why.text)[0]||'';
  return {lines,trouble};
 }
 return {open,close,take,save,tick,again,about,want,wantable,wanted,summary,bytes,get working(){return working();}};
})();
