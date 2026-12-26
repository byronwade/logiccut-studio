'use strict';

// Rules for a movie that several people edit at the same time. This file runs on every PC and on the
// server that puts the changes in order, so it knows no page, no clock and no connection.
//
// A change says what one person did, as small steps on rows with permanent IDs. settle() decides what
// becomes of it on the movie as it is now: kept, adjusted or turned down. It never throws a clip away.
const liveEdit=(M=>{
 const RULES=1;
 // Facts about a file that everyone may know. Where it is on somebody's PC is not one of them.
 const FILE=['id','kind','name','duration','width','height','timecode','fps','nativeRate','frames','color','transfer','pixel','format','alpha','codec','audio','size','bin','tags','credit','rightsNote'];
 // A small copy of a file differs from its original in these. The original's own values stay in small.of.
 const COPY=['size','color','transfer','pixel','format','alpha','codec','audio'];
 const LISTS=['assets','tracks','clips','markers','nests'];
 // These belong together: one person's start is never mixed with another person's length.
 const PLACE=['track','at'],CUT=['n','src','speed','reverse'],GROUPS=[PLACE,CUT];
 const FADES=['fadeIn','fadeOut','audioIn','audioOut','slideIn'];
 const PATH=/^[a-zA-Z]\w{0,47}(?:\/[a-zA-Z]\w{0,47})?$/;
 const box=v=>v===undefined?[]:[v];
 const plain=v=>!!v&&typeof v==='object'&&!Array.isArray(v);
 const names=(a,b)=>new Set([...Object.keys(a),...Object.keys(b)]);
 const frame=d=>d.rate+' '+d.width+'x'+d.height;
 const refuse=(code,text)=>{throw Object.assign(Error(text||code),{code});};
 function same(a,b){
  if(a===b)return true;
  if(!a||!b||typeof a!=='object'||typeof b!=='object'||Array.isArray(a)!==Array.isArray(b))return false;
  if(Array.isArray(a))return a.length===b.length&&a.every((v,i)=>same(v,b[i]));
  for(const k in a)if(!same(a[k],b[k]))return false;
  for(const k in b)if(!(k in a)&&b[k]!==undefined)return false;
  return true;
 }

 // What leaves this PC.
 const stripped=new WeakMap();
 function strip(a){
  if(!stripped.has(a)){
   const row={};
   for(const k of FILE){const from=a.small?.of&&COPY.includes(k)?a.small.of:a;if(from[k]!==undefined)row[k]=from[k];}
   stripped.set(a,row);
  }
  return stripped.get(a);
 }
 const shared=data=>({...data,assets:data.assets.map(strip)});
 // The same movie has the same stamp on every PC, in whatever order its settings were made.
 const written=new WeakMap();
 function write(v){
  if(Array.isArray(v))return '['+v.map(write)+']';
  if(!v||typeof v!=='object')return JSON.stringify(v)??'null';
  if(!written.has(v))written.set(v,'{'+Object.keys(v).filter(k=>v[k]!==undefined).sort().map(k=>k+':'+write(v[k]))+'}');
  return written.get(v);
 }
 const stamps=new WeakMap();
 function stamp(data){
  if(stamps.has(data))return stamps.get(data);
  const text=write(shared(data));
  let a=0x9e3779b9,b=0x243f6a88;
  for(let i=0;i<text.length;i++){const c=text.charCodeAt(i);a=Math.imul(a^c,0x9e3779b1);b=Math.imul(b^c,0x5f356495);a^=b>>>15;b^=a>>>13;}
  stamps.set(data,'s-'+(a>>>0).toString(36)+'-'+(b>>>0).toString(36)+'-'+text.length.toString(36));
  return stamps.get(data);
 }

 // One row, or the movie itself, as a list of settings that differ. A setting is [value], or [] when it is gone.
 const look=(row,path)=>{const [k,part]=path.split('/');return box(part===undefined?row[k]:plain(row[k])?row[k][part]:undefined);};
 function put(row,path,value){
  const [k,part]=path.split('/');
  if(part===undefined){if(value.length)row[k]=value[0];else delete row[k];return;}
  const inner={...(plain(row[k])?row[k]:{})};
  if(value.length)inner[part]=value[0];else delete inner[part];
  row[k]=inner;
 }
 function settings(a,b,{groups=[],deep=[],skip=()=>false}={}){
  const list=new Set();
  for(const k of names(a,b)){
   if(k==='id'||skip(k)||same(a[k],b[k]))continue;
   if(deep.includes(k)&&plain(a[k])&&plain(b[k])){
    for(const part of names(a[k],b[k]))if(!same(a[k][part],b[k][part]))list.add(k+'/'+part);
   }else for(const name of groups.find(g=>g.includes(k))||[k])if(a[name]!==undefined||b[name]!==undefined)list.add(name);
  }
  return [...list];
 }
 const HOW={
  clips:{groups:GROUPS,deep:['grade','crop','keys']},
  assets:{skip:k=>k!=='name'},
  movie:{deep:['angles'],skip:k=>k==='format'||LISTS.includes(k)}
 };
 function change(t,a,b,guard,id){
  const list=settings(a,b,HOW[t]).filter(path=>path!=='angles/cuts');
  if(!list.length)return null;
  const op={o:'set',t,...(id?{i:id}:{}),v:{}};
  for(const path of list)op.v[path]=look(b,path);
  if(guard){op.w={};for(const path of list)op.w[path]=look(a,path);}
  return op;
 }
 // Every step that turns one movie into the other. Tracks and files go last, when nothing uses them any more.
 function steps(a,b,guard=false){
  const first=[],then=[],last=[];
  const movie=change('movie',a,b,guard);
  if(movie)first.push(movie);
  for(const t of LISTS){
   const from=a[t]||[],to=b[t]||[];
   if(from===to)continue;
   const old=new Map(from.map(r=>[r.id,r])),now=new Set(to.map(r=>r.id)),early=t==='tracks'||t==='assets';
   for(const r of from)if(!now.has(r.id))(early?last:first).push({o:'del',t,i:r.id});
   to.forEach((r,i)=>{
    const was=old.get(r.id);
    if(!was){
     const op={o:'add',t,r};
     if(t==='tracks')op.b=to.slice(i+1).find(v=>old.has(v.id))?.id||null;
     (early?first:then).push(op);
    }else if(!same(was,r)){
     const op=change(t,was,r,guard,r.id);
     if(op)(early?first:then).push(op);
    }
   });
   if(t==='tracks'){
    const order=to.filter(r=>old.has(r.id)).map(r=>r.id),before=from.filter(r=>now.has(r.id)).map(r=>r.id);
    if(!same(order,before))then.push({o:'order',l:to.map(r=>r.id)});
   }
  }
  const cuts=a.angles&&b.angles&&!same(a.angles.cuts,b.angles.cuts)&&[a,b].map(d=>new Map(d.angles.cuts.map(c=>[c.at,c.track])));
  if(cuts){
   const [old,now]=cuts,op={o:'cuts',s:[]};
   for(const at of old.keys())if(!now.has(at))op.s.push([at,null,...(guard?[old.get(at)]:[])]);
   for(const [at,track] of now)if(old.get(at)!==track)op.s.push([at,track,...(guard?[old.get(at)??null]:[])]);
   then.push(op);
  }
  return [...first,...then,...last];
 }
 const whole=op=>op.o==='shift'||op.o==='size';
 // Closing a gap moves everything after it. Said as one step it stays small, and it also carries along
 // what somebody else added there a moment ago.
 function difference(a,b,hints=[],guard=false){
  let from=a;const used=[];
  for(const hint of hints)try{from=apply(from,[hint]).data;used.push(hint);}catch{}
  const rest=steps(from,b,guard);
  if(!used.length||rest.length<9)return used.concat(rest);
  const all=steps(a,b,guard);
  return all.length<rest.length?all:[...used,...rest];
 }
 // The way back over the same steps.
 const back=(a,hints)=>[...hints].reverse().map(h=>h.o==='shift'?{o:'shift',f:h.f+h.d,d:-h.d}:{o:'size',w:a.width,h:a.height,r:a.rate});

 function apply(data,ops){
  const next={...data},maps={},placed=new Set(),touched=new Set(),moved=new Set(),lost=[],kept=[];
  let uses=null;
  const list=t=>maps[t]||(maps[t]=new Map((next[t]||[]).map(r=>[r.id,r])));
  const write=()=>{for(const t in maps){next[t]=[...maps[t].values()];delete maps[t];}};
  const used=(t,id)=>{
   if(!uses){uses=new Set();for(const c of list('clips').values()){uses.add(c.track);if(c.asset)uses.add(c.asset);}}
   return uses.has(id);
  };
  // A list of tracks reads from bottom to top, so a new one has a place in it.
  function between(row,before){
   const rows=[...list('tracks').values()],i=rows.findIndex(t=>t.id===before);
   rows.splice(i<0?rows.length:i,0,row);
   maps.tracks=new Map(rows.map(r=>[r.id,r]));
  }
  for(const op of ops){
   if(op.t==='clips'||whole(op))uses=null;
   if(op.o==='add'){
    if(list(op.t).has(op.r.id)){lost.push(op);continue;}
    if(op.t==='tracks')between(op.r,op.b);else list(op.t).set(op.r.id,op.t==='assets'?strip(op.r):op.r);
    if(op.t==='clips'){placed.add(op.r.id);touched.add(op.r.id);}
   }else if(op.o==='del'){
    if(!list(op.t).has(op.i)){lost.push(op);continue;}
    // Somebody else put a clip there in the meantime.
    if((op.t==='tracks'||op.t==='assets')&&used(op.t,op.i)){kept.push(op.i);continue;}
    list(op.t).delete(op.i);
   }else if(op.o==='set'){
    const movie=op.t==='movie',was=movie?next:list(op.t).get(op.i);
    if(!was){lost.push(op);continue;}
    const row=movie?next:{...was},other=path=>op.w&&!same(look(was,path),op.w[path]);
    let any=false;
    for(const path in op.v){
     if((GROUPS.find(g=>op.t==='clips'&&g.includes(path))||[path]).some(p=>p in op.v&&other(p)))continue;
     put(row,path,op.v[path]);any=true;touched.add(op.i);
     if(op.t==='clips'&&(PLACE.includes(path)||CUT.includes(path)||path==='asset'))placed.add(op.i);
    }
    if(!any)lost.push(op);else if(!movie)list(op.t).set(op.i,row);
   }else if(op.o==='order'){
    const rows=list('tracks'),rank=new Map(op.l.map((id,i)=>[id,i]));let at=-1;
    const place=new Map([...rows.keys()].map(id=>[id,at=rank.has(id)?rank.get(id):at]));
    maps.tracks=new Map([...rows.values()].map((r,i)=>[r,i]).sort(([a,i],[b,j])=>place.get(a.id)-place.get(b.id)||i-j).map(([r])=>[r.id,r]));
   }else if(op.o==='cuts'){
    if(!next.angles){lost.push(op);continue;}
    const cuts=new Map(next.angles.cuts.map(c=>[c.at,c.track]));
    for(const [at,track,was] of op.s){
     if(was!==undefined&&(cuts.get(at)??null)!==was)continue;
     if(track)cuts.set(at,track);else cuts.delete(at);
    }
    next.angles={...next.angles,cuts:[...cuts].sort((a,b)=>a[0]-b[0]).map(([at,track])=>({at,track}))};
   }else if(op.o==='shift'){
    const {f,d}=op,nests=[...list('nests').values()],inside=new Map([...list('tracks').values()].filter(t=>t.nest).map(t=>[t.id,t.nest]));
    if(nests.some(n=>n.at<f&&M.end(n)>f))refuse('nest','This edit crosses a nested movie. Trim the nested movie or detach it first.');
    const go=new Set(nests.filter(n=>n.at>=f).map(n=>n.id));
    for(const n of nests)if(go.has(n.id))list('nests').set(n.id,{...n,at:n.at+d});
    for(const c of list('clips').values()){
     const nest=inside.get(c.track);
     if(nest?go.has(nest):c.at>=f){list('clips').set(c.id,{...c,at:c.at+d});moved.add(c.id);}
    }
    for(const m of list('markers').values())if(m.at>=f)list('markers').set(m.id,{...m,at:Math.max(0,m.at+d)});
    if(!next.nests&&!maps.nests.size)delete maps.nests;
    if(next.angles){
     const cuts=new Map(next.angles.cuts.map(c=>[c.at>=f&&c.at>0?Math.max(0,c.at+d):c.at,c.track]));
     next.angles={...next.angles,cuts:[...cuts].sort((a,b)=>a[0]-b[0]).map(([at,track])=>({at,track}))};
    }
   }else if(op.o==='size'){
    write();
    next.clips=next.clips.slice();M.sceneSize(next,op.w,op.h,op.r);
   }else refuse('rules','Update LogicCut to keep working together.');
  }
  write();
  return {data:next,placed,touched,moved,lost,kept};
 }

 // Clips that lie over each other on one track, as far as they touch the given ones.
 const couple=(a,b)=>a<b?a+' '+b:b+' '+a;
 function clashes(data,ids){
  const lanes=new Map(),out=new Map();
  if(!ids.size)return out;
  for(const c of data.clips)if(ids.has(c.id))lanes.set(c.track,[]);
  for(const c of data.clips)lanes.get(c.track)?.push(c);
  for(const t of data.tracks)if(t.nest)lanes.delete(t.id);
  for(const lane of lanes.values()){
   let open=[];
   for(const c of lane.sort((a,b)=>a.at-b.at)){
    open=open.filter(v=>M.end(v)>c.at);
    for(const v of open)if(ids.has(v.id)||ids.has(c.id))out.set(couple(v.id,c.id),[v,c]);
    open.push(c);
   }
  }
  return out;
 }
 // After a gap closed, a clip that stayed behind can lie under one that moved.
 function near(r,ops){
  const ids=new Set(r.placed);
  for(const op of ops)if(op.o==='shift')for(const c of r.data.clips)if(!r.moved.has(c.id)&&M.end(c)>Math.min(op.f,op.f+op.d)&&c.at<Math.max(op.f,op.f+op.d))ids.add(c.id);
  return ids;
 }
 // What the others need to know about a change besides its steps.
 function describe(before,ops){
  const r=apply(before,ops),tracks=new Map(r.data.tracks.map(t=>[t.id,t])),files=new Map(r.data.assets.map(a=>[a.id,a]));
  const fresh=new Set(ops.filter(op=>op.o==='add').map(op=>op.r.id)),need={tracks:new Set(),assets:new Set()},locked=new Set();
  const clips=new Map([...before.clips,...r.data.clips].map(c=>[c.id,c]));
  for(const op of ops)if(op.t==='clips'){
   const c=op.r||clips.get(op.i);
   if(op.o==='add'||op.v&&('track' in op.v||'asset' in op.v)){
    const now=clips.get(c.id);
    if(!fresh.has(now.track))need.tracks.add(now.track);
    if(now.asset&&!fresh.has(now.asset))need.assets.add(now.asset);
   }
   const t=before.tracks.find(t=>t.id===c.track);
   if(t?.locked&&!t.nest)locked.add(t.id);
  }
  const rows=(set,from)=>[...set].map(id=>from.get(id)).filter(Boolean);
  const out={g:frame(before),ops},over=[...clashes(r.data,near(r,ops)).keys()];
  if(need.tracks.size)out.need={tracks:rows(need.tracks,tracks),assets:rows(need.assets,files)};
  if(over.length)out.over=over;
  if(locked.size)out.held=[...locked];
  return out;
 }

 function spare(data,c,role,id){
  const cameras=new Set(data.angles?.tracks),like=data.tracks.filter(t=>t.role===role);
  const open=like.find(t=>!t.locked&&!t.hidden&&!t.mute&&!t.nest&&!cameras.has(t.id)&&
   !data.clips.some(v=>v.track===t.id&&v.id!==c.id&&M.end(v)>c.at&&v.at<M.end(c)));
  if(open)return open.id;
  above(data,{...M.track(role,M.roles[role]+(like.length?' '+(like.length+1):'')),id});
  return id;
 }
 function above(data,track){
  const top=track.role==='picture'?data.tracks.findIndex(t=>t.role==='title'):-1;
  data.tracks=data.tracks.slice();
  data.tracks.splice(top<0?data.tracks.length:top,0,track);
 }

 // The heart of it: one change on the movie as it is now.
 // Returns the movie after it and the exact steps, or why it was turned down.
 function settle(state,item){
  const notes=[];
  try{
   if(item.g!==frame(state))refuse('size','The frame size or frame rate of this movie was changed at the same time.');
   const r=apply(state,item.ops),d=r.data,open=new Set(item.held);
   for(const op of item.ops)if(op.t==='tracks'&&op.v?.locked)open.add(op.i);
   const was=new Map(state.tracks.map(t=>[t.id,t]));
   const shut=id=>{const t=was.get(id);return t?.locked&&!t.nest&&!open.has(id);};
   const rows=item.ops.some(op=>op.t==='clips'||whole(op))?new Map(state.clips.map(c=>[c.id,c])):new Map();
   for(const op of item.ops)if(op.t==='clips'){
    const c=op.r||rows.get(op.i);
    if(c&&(shut(c.track)||op.v?.track&&shut(op.v.track[0])))refuse('locked','This track is locked.');
   }
   for(const id of r.moved)if(shut(rows.get(id)?.track))refuse('locked','A locked track crosses this edit. Unlock it first.');
   for(const id of r.kept)notes.push({k:'kept',i:id});

   // Bring back a track or a file that somebody removed while this clip was on its way.
   const files=new Set(d.assets.map(a=>a.id)),lanes=new Map(d.tracks.map(t=>[t.id,t]));
   let clips=null,count=0;
   const set=(id,patch)=>{
    clips=clips||new Map(d.clips.map(c=>[c.id,c]));
    clips.set(id,{...clips.get(id),...patch});
   };
   const flush=()=>{if(clips){d.clips=[...clips.values()];clips=null;}};
   for(const c of d.clips)if(r.touched.has(c.id)){
    if(c.asset&&!files.has(c.asset)){
     const file=item.need?.assets?.find(a=>a.id===c.asset);
     if(!file)refuse('file','The media of this clip was removed.');
     d.assets=[...d.assets,strip(file)];files.add(file.id);
    }
    if(!lanes.has(c.track)){
     const t=item.need?.tracks?.find(t=>t.id===c.track);
     if(!t)refuse('track','The track of this clip was removed.');
     above(d,t);lanes.set(t.id,t);notes.push({k:'back',i:t.id});
    }
    const cap={};
    for(const k of FADES)if(c[k]>c.n)cap[k]=c.n;
    if(Object.keys(cap).length){set(c.id,cap);notes.push({k:'fade',i:c.id});}
   }
   flush();
   // Two people used the same place. Both clips stay: the later one goes to a free track.
   const over=new Set(item.over),gone=new Set();
   for(const [key,[a,b]] of clashes(d,near(r,item.ops))){
    if(over.has(key)||gone.has(a.id)||gone.has(b.id))continue;
    const c=r.placed.has(b.id)?b:r.placed.has(a.id)?a:r.moved.has(a.id)?b:a;
    if(shut(c.track))continue;
    set(c.id,{track:spare(d,c,lanes.get(c.track).role,item.id+'n'+count++)});flush();
    gone.add(c.id);notes.push({k:'track',i:c.id});
   }
   if(item.ops.some(op=>op.t==='markers'))marks(d);
   M.validate(d);
   const hints=item.ops.filter(whole),ops=difference(state,d,hints);
   if(!ops.length&&r.lost.length)refuse(item.undo?'since':'gone',item.undo?'Someone changed this after you.':'Someone removed this.');
   return {ok:true,data:d,ops,notes,lost:r.lost.length};
  }catch(e){return {ok:false,why:e.message||String(e),code:e.code||'fit'};}
 }

 function marks(d){
  const last=Math.floor(M.rate(d.rate)*M.LIMIT);
  if(d.markers.length>5000||!d.markers.every(m=>M.safe(m.id)&&M.integer(m.at,0,last)&&typeof m.name==='string'&&m.name.length<=200))refuse('fit','Check the name and time of this marker.');
 }
 // Anything that comes in from outside is read with care before it is used.
 const NUMBERS=new Set(['at','n','src','speed','x','y','w','h','size','opacity','rotation','gain','pan','outline','backgroundOpacity','audioTrack','width','height','duration','master',...FADES]);
 function vet(item){
  const ok=v=>{if(!v)refuse('shape','This change cannot be read.');};
  const value=(v,depth=0)=>{
   if(typeof v==='string')return ok(v.length<=8192);
   if(v===null||typeof v==='boolean'||Number.isFinite(v))return;
   ok(typeof v==='object'&&depth<9);
   for(const k of Object.keys(v)){ok(!['__proto__','prototype','constructor'].includes(k)&&k.length<=96);value(v[k],depth+1);}
  };
  const row=r=>{ok(plain(r)&&M.safe(r.id));value(r);for(const k in r)if(NUMBERS.has(k))ok(typeof r[k]==='number');};
  const table=v=>{ok(plain(v));for(const path in v){ok(PATH.test(path)&&path!=='id'&&Array.isArray(v[path])&&v[path].length<2);value(v[path]);if(NUMBERS.has(path))ok(!v[path].length||typeof v[path][0]==='number');}};
  ok(plain(item)&&M.safe(item.id)&&M.safe(item.movie)&&typeof item.name==='string'&&item.name.length<=200&&Array.isArray(item.ops)&&item.ops.length<=60000);
  for(const op of item.ops){
   ok(plain(op));
   if(op.o==='open'){ok(item.ops.length===1&&plain(op.r));continue;}
   if(op.t!=null)ok(LISTS.includes(op.t)||op.t==='movie'&&op.o==='set');
   if(op.o==='add'){row(op.r);ok(op.t&&(op.b==null||M.safe(op.b)));}
   else if(op.o==='del')ok(op.t&&M.safe(op.i));
   else if(op.o==='set'){ok(op.t&&(op.t==='movie'||M.safe(op.i)));table(op.v);if(op.w)table(op.w);if(op.t==='movie')ok(!Object.keys(op.v).some(p=>p==='format'||LISTS.includes(p.split('/')[0])));}
   else if(op.o==='order')ok(Array.isArray(op.l)&&op.l.length<=256&&op.l.every(M.safe));
   else if(op.o==='cuts')ok(Array.isArray(op.s)&&op.s.length<=20000&&op.s.every(c=>Array.isArray(c)&&c.length<=3&&M.integer(c[0],0,1e9)&&c.slice(1).every(t=>t===null||M.safe(t))));
   else if(op.o==='shift')ok(M.integer(op.f,0,1e9)&&M.integer(op.d,-1e9,1e9));
   else if(op.o==='size')ok(M.integer(op.w,16,8192)&&M.integer(op.h,16,8192)&&M.rates.includes(op.r));
   else ok(false);
  }
  if(item.need!=null){ok(plain(item.need));for(const t of ['tracks','assets']){ok(Array.isArray(item.need[t]));item.need[t].forEach(row);}}
  if(item.over!=null)ok(Array.isArray(item.over)&&item.over.every(v=>typeof v==='string'&&v.length<=200));
  if(item.held!=null)ok(Array.isArray(item.held)&&item.held.every(M.safe));
  return item;
 }

 // A change that was made before somebody closed or opened a gap means the same picture, not the same number.
 const slide=(at,{f,d})=>Math.max(0,at>=f?at+d:d<0&&at>f+d?f+d:at);
 // Two people closed the same gap: it closes once.
 const narrow=(a,b)=>{const f=slide(a.f,b);return {...a,f,d:a.d<0&&b.d<0?slide(a.f+a.d,b)-f:a.d};};
 function carry(ops,shift){
  const move=at=>slide(at,shift),cut=at=>at?move(at):0;
  const at=v=>v?.at?.length?{...v,at:[move(v.at[0])]}:v;
  return ops.map(op=>{
   if(op.o==='shift')return narrow(op,shift);
   if(op.o==='cuts')return {...op,s:op.s.map(([t,...rest])=>[cut(t),...rest])};
   if(op.o==='add'&&op.r.at!=null)return {...op,r:{...op.r,at:move(op.r.at)}};
   if(op.o==='set'&&op.v.at)return {...op,v:at(op.v),...(op.w?{w:at(op.w)}:{})};
   return op;
  }).filter(op=>op.o!=='shift'||op.d);
 }
 // The changes were made one after the other, so the shift is seen through each of them.
 function rebase(items,shifts){
  for(const start of shifts){
   const by=new Map();
   for(const item of items){
    if(item.movie!==start.movie)continue;
    let s=by.get(item.movie)||start;
    const own=item.ops.filter(op=>op.o==='shift');
    item.ops=carry(item.ops,s);
    for(const o of own)s=narrow(s,o);
    by.set(item.movie,s);
   }
  }
  return items;
 }

 // Steps of one slider drag become one step.
 function squash(ops){
  const out=[],open=new Map();
  for(const op of ops){
   if(op.o!=='set'){open.clear();out.push(op);continue;}
   const key=op.t+' '+(op.i||''),was=open.get(key);
   // A whole setting and a part of it are different steps.
   const mixed=was&&Object.keys(op.v).some(p=>Object.keys(was.v).some(q=>p!==q&&(p.startsWith(q+'/')||q.startsWith(p+'/'))));
   if(!was||mixed){const copy={...op,v:{...op.v},...(op.w?{w:{...op.w}}:{})};open.set(key,copy);out.push(copy);continue;}
   for(const path in op.v){
    if(!(path in was.v)&&op.w)was.w={...was.w,[path]:op.w[path]};
    was.v[path]=op.v[path];
   }
  }
  return out;
 }
 const simple=ops=>ops.every(op=>op.o==='set');

 // The place where the order is decided. Everybody gets the same steps in the same order.
 function hub({seq=0,movies=[],shifts=[]}={}){
  const all=new Map(movies.map(m=>[m.id,m.data])),log=[...shifts];
  function one(by,item,allow){
   try{
    vet(item);
    const why=allow?.(item);if(why)return {no:item.id,why,code:'typing'};
    if(item.ops[0]?.o==='open'){
     if(all.has(item.movie))return {no:item.id,why:'This movie is shared already.',code:'open'};
     if(all.size>=64)refuse('fit','Use a new production for more edits.');
     const data=shared(M.validate(item.ops[0].r,true));marks({...data,markers:data.markers||[]});
     all.set(item.movie,data);
     return {seq:++seq,by,id:item.id,movie:item.movie,name:item.name,ops:[{o:'open',r:data}]};
    }
    const state=all.get(item.movie);
    if(!state)refuse('movie','This movie is no longer shared.');
    const r=settle(state,item);
    if(!r.ok)return {no:item.id,why:r.why,code:r.code};
    if(!r.ops.length)return {seq,by,id:item.id,movie:item.movie,name:item.name,ops:[],quiet:true};
    all.set(item.movie,r.data);seq++;
    for(const op of r.ops)if(op.o==='shift')log.push({seq,by,movie:item.movie,f:op.f,d:op.d});
    return {seq,by,id:item.id,movie:item.movie,name:item.name,ops:r.ops,...(item.undo?{undo:item.undo}:{}),...(r.notes.length?{notes:r.notes}:{})};
   }catch(e){return {no:item?.id,why:e.message||String(e),code:e.code||'fit'};}
  }
  return {
   get seq(){return seq;},movies:all,get shifts(){return log;},
   since:(at,by)=>log.filter(s=>s.seq>at&&s.by!==by),
   take(by,{seen,changes},allow){
    try{rebase(changes,log.filter(s=>s.seq>seen&&s.by!==by));}catch{}
    return changes.map(item=>one(by,item,allow));
   },
   jump(to){seq=to;},
   trim(before){const i=log.findIndex(s=>s.seq>=before);log.splice(0,i<0?log.length:i);}
  };
 }

 // The side of one person: what the server has confirmed, what is still on its way, and their own undo.
 function client({id=M.uid,limit=80,now=()=>performance.now()}={}){
  const movies=new Map();
  let queue=[],flying=0,seq=0,sure=false;
  const get=key=>movies.get(key)||refuse('movie','This movie is not shared.');
  const blank=(data,local=new Map())=>({base:data,view:data,undo:[],redo:[],local,worn:new WeakMap()});

  // The movie as this PC shows it: the shared part, with this person's own files.
  function dress(m){
   return {...m.view,assets:m.view.assets.map(a=>{
    const own=m.local.get(a.id),was=m.worn.get(a);
    if(was&&was.own===own)return was.row;
    const row=own?.path?{...a,...own}:{...a,...own,offline:true,away:true};
    m.worn.set(a,{own,row});stripped.set(row,a);return row;
   })};
  }
  function keep(m,assets){
   for(const a of assets){
    const own={},was=m.local.get(a.id);
    for(const k in a)if(!FILE.includes(k)&&k!=='away')own[k]=a[k];
    if(a.path&&a.size!=null)own.size=a.size;
    if(a.small?.of)for(const k of COPY)own[k]=a[k];
    if(own.offline&&!own.path)delete own.offline;
    if(!same(own,was||{}))m.local.set(a.id,own);
   }
  }
  function replay(m,key){
   let d=m.base;
   for(const item of queue)if(item.movie===key){
    const r=item.ops[0]?.o==='open'?{ok:true,data:d}:settle(d,item);
    item.shown=r.ok&&(!r.ops||same(r.ops,item.ops));
    if(r.ok)d=r.data;
   }
   m.view=d;
  }
  const part=(item,before,after,hints)=>({id:item.id,...describe(after,difference(after,before,back(before,hints),true))});
  // The newest change that has not been sent yet can still grow.
  function joins(item,key){
   const last=queue.at(-1);
   return !!key&&queue.length>flying&&last.movie===item.movie&&last.key===key&&!last.undo&&simple(last.ops)&&simple(item.ops)&&last.g===item.g;
  }
  function step(m,entry,name,key,at){
   const last=m.undo.at(-1);
   if(key&&last?.key===key&&now()-last.stamp<=600){last.stamp=now();return last;}
   m.undo.push({name,key,stamp:now(),parts:[],...at});
   if(m.undo.length>limit)m.undo.shift();
   return m.undo.at(-1);
  }
  function commit(key,name,before,after,{coalesce='',hints=[],at={}}={}){
   const m=get(key);
   keep(m,after.assets);
   const a=m.view,b=shared(after),ops=difference(a,b,hints);
   if(!ops.length)return dress(m);
   const item={id:id(),movie:key,name,key:coalesce,...describe(a,ops)};
   const undo=part(item,a,b,ops.filter(whole));
   if(joins(item,coalesce)){
    const last=queue.at(-1);
    last.ops=squash([...last.ops,...item.ops]);
    if(item.need)last.need=item.need;
    if(item.over)last.over=[...new Set([...(last.over||[]),...item.over])];
    const old=m.undo.at(-1)?.parts.find(p=>p.id===last.id);
    if(old){old.ops=squash([...undo.ops,...old.ops]);m.undo.at(-1).stamp=now();}
   }else{
    queue.push(item);
    step(m,item,name,coalesce,at).parts.push(undo);
   }
   m.redo=[];m.view=b;
   return dress(m);
  }
  function history(key,forward,at={}){
   const m=get(key),from=forward?m.redo:m.undo,to=forward?m.undo:m.redo,entry=from.pop();
   if(!entry)return null;
   const list=[...entry.parts].reverse(),before=m.view;
   const over=list.flatMap(p=>p.over||[]),need={tracks:list.flatMap(p=>p.need?.tracks||[]),assets:list.flatMap(p=>p.need?.assets||[])};
   const item={id:id(),movie:key,name:entry.name,undo:forward?2:1,g:list[0]?.g||frame(before),ops:squash(list.flatMap(p=>p.ops))};
   if(over.length)item.over=over;
   if(need.tracks.length||need.assets.length)item.need=need;
   const r=settle(before,item);
   if(!r.ok||!r.ops.length)return {name:entry.name,why:r.why||'Someone changed this after you.',code:r.code||'since'};
   queue.push(item);m.view=r.data;
   to.push({name:entry.name,key:'',stamp:0,parts:[part(item,before,r.data,r.ops.filter(whole))],...at});
   return {name:entry.name,at:entry,part:r.lost};
  }
  function follow(m,key,shifts){
   if(!shifts.length)return;
   rebase(queue,shifts);
   for(const s of shifts)for(const entry of [...m.undo,...m.redo])for(const p of entry.parts)p.ops=carry(p.ops,s);
  }
  const forget=(m,id)=>{
   for(const stack of [m.undo,m.redo])for(const entry of stack)entry.parts=entry.parts.filter(p=>p.id!==id);
   m.undo=m.undo.filter(e=>e.parts.length);m.redo=m.redo.filter(e=>e.parts.length);
  };
  function settled(id){
   const i=queue.findIndex(item=>item.id===id);
   if(i<0)return null;
   if(i<flying)flying--;
   return queue.splice(i,1)[0];
  }
  // A change the server put in its place, mine or somebody else's. Returns the movie it belongs to, or
  // nothing when my picture of it does not change.
  function receive(edit){
   seq=edit.seq;
   const mine=settled(edit.id),open=edit.ops[0]?.o;
   if(open==='open'){
    if(mine){get(edit.movie).base=edit.ops[0].r;return null;}
    movies.set(edit.movie,blank(edit.ops[0].r));return {movie:edit.movie,opened:true};
   }
   const m=movies.get(edit.movie);
   if(!m)return null;
   const before=m.base;
   m.base=apply(before,edit.ops).data;
   if(mine){
    if(edit.ops.length&&mine.shown!==false&&same(mine.ops,edit.ops))return null;
    const entry=[...m.undo,...m.redo].find(e=>e.parts.some(p=>p.id===edit.id));
    if(!edit.ops.length)forget(m,edit.id);
    else if(entry){const i=entry.parts.findIndex(p=>p.id===edit.id);entry.parts[i]=part({id:edit.id},before,m.base,edit.ops.filter(whole));}
   }else follow(m,edit.movie,edit.ops.filter(op=>op.o==='shift').map(op=>({...op,movie:edit.movie})));
   replay(m,edit.movie);
   return {movie:edit.movie,ops:edit.ops,mine:!!mine};
  }
  function refused(id){
   const item=settled(id);
   if(!item)return null;
   const m=movies.get(item.movie);
   if(m){forget(m,id);replay(m,item.movie);}
   return item;
  }
  function adopt(m,entries){
   let after=m.view;
   m.undo=entries.slice().reverse().map(e=>{
    const before=shared(e.data),ops=difference(after,before,[],true);
    const entry={name:e.name,key:'',stamp:0,selected:e.selected,at:e.at,parts:ops.length?[{id:'',...describe(after,ops)}]:[]};
    after=before;return entry;
   }).reverse().filter(e=>e.parts.length);
  }
  function release(m){
   const out=[];
   let d=m.view;
   for(const e of [...m.undo].reverse()){
    try{for(const p of [...e.parts].reverse())d=apply(d,p.ops).data;M.validate(d);}catch{break;}
    out.unshift({name:e.name,selected:e.selected,at:e.at,data:dress({...m,view:d,worn:new WeakMap()})});
   }
   return out;
  }
  return {
   get seq(){return seq;},get sure(){return sure;},get waiting(){return queue.length;},get queue(){return queue;},
   has:key=>movies.has(key),movies:()=>[...movies.keys()],data:key=>dress(get(key)),shared:key=>get(key).view,base:key=>get(key).base,
   // Opened again without a connection: what is on this PC already has my waiting changes in it.
   resume(key,data){const m=blank(shared(data));keep(m,data.assets);movies.set(key,m);return dress(m);},
   waitFor(items,at){queue=items;flying=0;seq=at;sure=false;},
   receive,refused,
   // The file this PC uses for an asset now, in every movie that has it. Nothing of it is sent.
   put(id,own){return [...movies].filter(([,m])=>m.view.assets.some(a=>a.id===id)).map(([key,m])=>{m.local.set(id,own);return key;});},
   // Everything as the server has it. `done` are waiting changes it already took, `shifts` what others moved meanwhile.
   load({seq:at,movies:list,done=[],shifts=[]}){
    for(const id of done)settled(id);
    flying=0;seq=at;sure=true;
    const all=new Set(list.map(m=>m.id)),fresh=[];
    for(const {id:key,data} of list){
     const m=movies.get(key);
     if(m)m.base=data;else{movies.set(key,blank(data));fresh.push(key);}
    }
    for(const key of [...movies.keys()])if(!all.has(key)&&!queue.some(i=>i.movie===key&&i.ops[0]?.o==='open'))movies.delete(key);
    for(const [key,m] of movies){follow(m,key,shifts.filter(s=>s.movie===key));replay(m,key);}
    return fresh;
   },
   // One bundle is on its way at a time, so the server and this PC agree on what each of them had seen.
   next(max=64){
    if(flying||!queue.length||!sure)return null;
    const items=queue.slice(0,max);flying=items.length;
    return {seen:seq,changes:items.map(({key,shown,...item})=>item)};
   },
   dropped(){flying=0;},
   // What a movie on the Edit page needs while it is shared (sequence() in movie-model.js). Undo steps from
   // before the movie was shared stay, and they are ordinary steps again when it is no longer shared.
   link:(key,changed=()=>{})=>({
    start(data,entries){
     if(movies.has(key))return dress(get(key));
     const m=blank(shared(data));keep(m,data.assets);movies.set(key,m);adopt(m,entries);
     queue.push({id:id(),movie:key,name:'New movie',ops:[{o:'open',r:m.view}]});changed();
     return dress(m);
    },
    commit(...rest){const next=commit(key,...rest);changed();return next;},
    history(forward,at){
     const done=history(key,forward,at);
     if(done&&!done.why)changed();
     return done&&(done.why?done:{name:done.name,at:done.at,data:dress(get(key))});
    },
    label:forward=>(forward?get(key).redo:get(key).undo).at(-1)?.name||'',
    // Which file this PC uses is nobody else's business, so nothing is sent.
    local(data){const m=get(key);keep(m,data.assets);return dress(m);},
    stop:()=>release(get(key))
   })
  };
 }
 return {RULES,FILE,COPY,same,strip,shared,stamp,slide,frame,steps,difference,describe,apply,settle,carry,rebase,squash,vet,hub,client};
})(typeof movieModel!=='undefined'?movieModel:require('./movie-model.js'));
if(typeof module!=='undefined'&&module.exports)module.exports=liveEdit;
