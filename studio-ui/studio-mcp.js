'use strict';
// One expiring connection. The Rust owner authenticates requests and hands
// the main editor a single-use ticket. No secondary capture session exists.
const studioMcp=(()=>{
 const glyphs={
  bridge:'M9 14a4.5 4.5 0 0 0 6.3 0l4.2-4.2a4.5 4.5 0 0 0-6.3-6.3l-2.4 2.4M15 10a4.5 4.5 0 0 0-6.3 0l-4.2 4.2a4.5 4.5 0 0 0 6.3 6.3l2.4-2.4',
  stop:'M6 6h12v12H6z',clock:'M12 3a9 9 0 1 0 0 18a9 9 0 1 0 0-18M12 7v5l3 2',
  type:'M4 8V5h16v3M12 5v14M8 19h8',cube:'M3 7l9-5 9 5v10l-9 5-9-5zM3 7l9 5 9-5M12 12v10',
  terminal:'M3 5l7 7-7 7m10 0h8',deny:'M6 6l12 12M6 18L18 6'
 };
 const modeNames={inspect:'View only',review:'Review each edit',edit:'Allow direct edits'};
 const modeHelp={
  inspect:'Share layout, timing, character movements and render progress. Edits stay off.',
  review:'Share layout and timing. Approve or decline each change.',
  edit:'Allow direct edits. Scenes, motion, Blender jobs and sensitive changes still need approval.'
 };
 const kinds={plain:'Text',shape:'Shape',lower:'Name tag',badge:'Badge',meter:'Goal',timer:'Timer',score:'Scoreboard',clock:'Clock',break:'Be right back',end:'Ending screen',title:'Big title',countdown:'Starting soon',chat:'Live chat'};
 const graphics=new Set(Object.keys(kinds)),visual=new Set(['camera','display_capture','window_capture','media','image','scene','color','game_capture','browser']);
 const verbs={studio_scene:'Scene',studio_layer:'Edit layer',studio_compose:'Add graphics',studio_movie:'Edit timeline',studio_grade:'Adjust color',studio_shot:'Blender',studio_undo:'Undo change',studio_inspect:'Read layout'};
 const toolIcons={studio_scene:'scene',studio_layer:'props',studio_motion:'clock',studio_direct:'cube',studio_performance:'eye',studio_compose:'layers',studio_movie:'cut',studio_grade:'color',studio_shot:'cube',studio_model:'cube',studio_undo:'undo',studio_inspect:'eye'};
 const conn=()=>session?.session;
 const call=(action,args={})=>native('studio_mcp',{action,args:{session:conn(),...args}});
 const fail=reason=>{const e=Error(reason);e.reason=reason;throw e;};
 const safeNumber=v=>typeof v==='number'&&Number.isFinite(v)?Math.round(v*1000)/1000:0;
 const trim=(v,n=100)=>typeof v==='string'?v.replace(/[\u0000-\u001f\u007f-\u009f\u202a-\u202e\u2066-\u2069]/g,' ').trim().slice(0,n):'';
 const label=v=>typeof v!=='string'||/[\\/]|(?:https?|rtmps?|file|data):|(?:bearer|oauth|credential|token|key|secret|password)[\s:=_-]|(?:sk-|ghp_|github_pat_|AIza|AKIA)[a-z\d_-]{8,}|[a-z\d_-]{32,}|\.(?:mp4|mkv|mov|wav|zip|jpg|png|json|blend)\b/i.test(v)?'':trim(v,72);
 const stamp=()=>Array.from(crypto.getRandomValues(new Uint8Array(10)),v=>v.toString(16).padStart(2,'0')).join('');
 const icon=name=>roomTools.icon(glyphs[name]||name);
 const act=(text,label,key,fn,klass='')=>roomTools.action(text,label,glyphs[key]||key,fn,klass);
 const mapped=new Map(),next=new Map();
 let session=null,pending=null,busy=false,editing=null,started=false,epoch=0,clock=0,until=0;
 let mode='review',minutes=15,labels=false,config=null,setupOpen=false,preview=null;
 let body,marker,watch,within=null,manual=false,history=[],undoStack=[],revision='',signature='';
 const active=()=>session&&session.status==='connected';
 const owns=t=>!!session&&epoch===t.epoch&&conn()===t.session&&pending===t&&Date.now()<t.until;
 function token(type,id){
  const key=type+':'+id;
  if(!mapped.has(key)){
   const n=(next.get(type)||0)+1;next.set(type,n);
   mapped.set(key,type+n);
  }
  return mapped.get(key);
 }
 const sceneId=s=>token('s',s.id),layerId=(s,i)=>token('l',s.id+':'+i.id);
 const movie=()=>typeof editorDesk!=='undefined'?editorDesk.context?.():null;
 const shots=()=>typeof shotDesk!=='undefined'?shotDesk.summary?.():null;
 function output(){
  const status=state.studio?.studio?.status||{};
  return !!(state.streaming||state.replay||state.studio?.recording?.active||status.stream?.active||status.virtual_cam?.active||
    status.replay_buffer?.active||$('countdown')&&!$('countdown').hidden);
 }
 const motion=()=>typeof layerMotion==='undefined'?null:layerMotion;
 const working=()=>projectDesk.loading()||sceneDesk.busy()||motion()?.occupied?.()||streamer.breakActive()||state.closed;
 const scenes=()=>state.studio?.scenes||[];
 const scene=k=>scenes().find(s=>sceneId(s)===k);
 const item=(s,k)=>s?.items.find(i=>layerId(s,i)===k);
 const publicKind=i=>{
   const k=studioActions.kind(i);
   return graphics.has(k)||visual.has(k)||k==='audio'?k:'source';
 };
 const shares=i=>scenes().reduce((n,s)=>n+s.items.filter(v=>v.source.id===i.source.id).length,0);
 const editable=i=>!!i&&!studioActions.locked(i)&&publicKind(i)!=='audio'&&!i.source.settings?.dataLink?.id&&!i.source.settings?.audienceComment;
 // A connected session sees only job references it created or Studio
 // animations with a media placement in this project. Raw paths never cross
 // the session boundary, including imported titles that resemble paths.
 const copy=structuredClone,rig=v=>['rig3d','rig2d'].includes(v?.subject);
 const linked=new Map(),submitted=new Set(),drafts=new WeakMap();
 let linkedFiles='',inlineReview=null;
 const localName=x=>typeof x==='string'?x.replaceAll('\\','/').toLowerCase():'';
 const fileOf=i=>i?.source?.kind==='media'?localName(i.source.settings?.local_file):'';
 const locate=file=>file?linked.get(file):null;
 const linkedStatus=(id)=>native('studio_shot',{action:'status',args:{id}});
 function validShots(){
  const extra=[...linked.values()].filter(v=>v.state==='ready');
  const ids=new Set([...submitted,...extra.map(j=>j.id)]);
  const recent=(shots()?.recent||[]).filter(v=>ids.has(v.id));
  return [...recent,...extra.filter(row=>!recent.some(s=>s.id===row.id))];
 }
 async function syncLinks(t){
  if(typeof shotDesk==='undefined'||!native)return;
  const files=new Set(scenes().flatMap(s=>s.items.map(fileOf)).filter(Boolean));
  const signature=JSON.stringify([...files].sort());
  if(linkedFiles===signature)return;
  const library=files.size?await native('studio_shot',{action:'library',args:{}}):[];
  if(!owns(t))fail('timeout');
  linked.clear();
  for(const row of library){
   const file=localName(row.file);
   if(file&&files.has(file)&&row.state==='ready'&&!row.artist)linked.set(file,row);
  }
  linkedFiles=signature;
 }
 // A model grant only comes from a trusted local click on an attached draft object.
 // Raw asset IDs and native content seals never cross the stdio boundary.
 const modelGrants=new Map();
 // Read a single immutable view per request. A changed draft is always compared
 // using its complete local content, including fields the client cannot see.
 let recentDraft=null;
 function modelDraft(){
  const stage=typeof shotDesk!=='undefined'?shotDesk.stage?.():null;
  if(!stage?.active?.()){recentDraft=null;return null;}
  if(typeof stage.serialized==='function'){
    const encoded=stage.serialized();
    if(recentDraft?.stage===stage&&recentDraft.encoded===encoded)return recentDraft;
    const value=JSON.parse(encoded);
    if(!Array.isArray(value?.objects))fail('unavailable');
    recentDraft={stage,value,encoded,key:stamp()};
    return recentDraft;
  }
  const value=stage.snapshot();
  return Array.isArray(value?.objects)?{stage,value}:null;
 }
 function modelEntries(d){
  return (d?.value?.objects||[]).flatMap((o,i)=>o?.shape==='mesh'&&typeof o.asset==='string'?[{o,i}]:[]);
 }
 async function modelInfo(id){
  let v;
  try{v=await native('studio_shot',{action:'model_info',args:{id}});}catch{}
  if(!v||v.id!==id||!/^[a-f0-9]{64}$/.test(v.signature)||!Array.isArray(v.dimensions)||v.dimensions.length!==3||
     !v.dimensions.every(n=>Number.isFinite(n)&&n>=0)||![v.fullVertices,v.fullTriangles].every(n=>Number.isSafeInteger(n)&&n>=0)){
    fail('unavailable');
  }
  const info={dimensions:v.dimensions.map(n=>Number(n.toPrecision(6))),vertices:v.fullVertices,triangles:v.fullTriangles,
   textured:v.textured===true,simplified:v.simplified===true};
  return {info,seal:v.signature};
 }
 const grantFor=asset=>[...modelGrants.values()].find(g=>g.asset===asset&&grantActive(g));
 const grantActive=g=>!!g&&active()&&modelGrants.get(g.id)===g&&g.epoch===epoch&&g.project===(projectDesk.summary()?.id||null);
 function draftId(stage){
  if(!drafts.has(stage))drafts.set(stage,stamp());
  return drafts.get(stage);
 }
 function modelStamp(d){
  return [[...modelGrants.keys()],d&&[draftId(d.stage),d.key||d.value]];
 }
 function placementId(g,d,i){
  // An inserted instance may occupy a former slot. Include authored identity
  // when available, keeping that private ID inside this session.
  return token('j',JSON.stringify([g.id,draftId(d.stage),i,d.value.objects[i]?.id||null]));
 }
 const modelFields=['position','rotation','size','spin','color','metal','roughness'];
 function safeModels(draft){
  if(!modelGrants.size)return [];
  const entries=modelEntries(draft);
  return [...modelGrants.values()].filter(grantActive).map(g=>{
   const placements=entries.filter(({o})=>o.asset===g.asset).map(({o,i})=>{
    const p={id:placementId(g,draft,i),fps:safeNumber(draft.value.fps),
      frames:safeNumber(draft.value.fps*draft.value.seconds),poseCount:Array.isArray(o.poses)?o.poses.length:0};
    for(const k of modelFields){
     const v=o[k];
     if(k==='color'){
      if(typeof v==='string'&&/^#[0-9a-f]{6}$/i.test(v))p[k]=v;
     }else if(Array.isArray(v)&&v.length===3&&v.every(Number.isFinite))p[k]=v.map(safeNumber);
     else if(Number.isFinite(v))p[k]=safeNumber(v);
    }
    return p;
   });
   return {id:g.id,...g.info,placements};
  });
 }
 function useModel(t,g){
  if(!grantActive(g))fail('invalid');
  (t.grants??=new Set()).add(g);
  return g.asset;
 }
 function useExistingModels(t,v){
   for(const {o} of modelEntries({value:v}))useModel(t,grantFor(o.asset));
 }
 function checkModels(t){
   assertReady(t);
   if(!sameProject(t)||t.args.revision!==refreshRevision()||t.grants&&![...t.grants].every(grantActive))fail('stale');
   return true;
 }
 async function revalidateModel(g){
   if(!grantActive(g))fail('stale');
   let record;
   try{record=await modelInfo(g.asset);}catch{}
   if(!record||record.seal!==g.seal||!grantActive(g)){
     if(modelGrants.get(g.id)===g)modelGrants.delete(g.id);
     fail('stale');
   }
 }
 async function checkSeals(t){
  for(const g of t.grants){
    checkModels(t);
    await revalidateModel(g);
  }
  checkModels(t);
 }
 function modelTarget(a){
   const g=modelGrants.get(a.asset);
   if(!grantActive(g))fail('invalid');
   const d=modelDraft();
   if(!d)fail('invalid');
   const x=modelEntries(d).find(({o,i})=>o.asset===g.asset&&placementId(g,d,i)===a.placement);
   if(!x)fail('invalid');
   return {g,d,x};
 }
 function modelPoses(a,offset,max){
   const {d,x}=modelTarget(a),poses=x.o.poses??[];
   const count=poses.length,fps=d.value.fps,frames=fps*d.value.seconds;
   if(!Array.isArray(poses)||count>120||![12,24,25,30].includes(fps)||!Number.isInteger(frames)||frames<1||frames>450)fail('invalid');
   const xyz=(v,lo,hi)=>{
    if(!Array.isArray(v)||v.length!==3||!v.every(n=>Number.isFinite(n)&&n>=lo&&n<=hi))fail('invalid');
    return v.slice();
   };
   const keys=poses.slice(offset,offset+max).map(k=>{
     if(!Number.isInteger(k?.frame)||k.frame<1||k.frame>frames)fail('invalid');
     return {frame:k.frame,position:xyz(k.position,-10,10),rotation:xyz(k.rotation,-36000,36000),
      size:xyz(k.size,.01,8),curve:['linear','hold'].includes(k.curve)?k.curve:'smooth'};
   });
   return {...statusFor(refreshRevision(d)),asset:a.asset,placement:a.placement,fps,frames,count,offset,next:offset+max<count?offset+max:null,poses:keys};
 }
 async function prepareModelEdit(t){
   const a=t.args,{g,d,x}=modelTarget(a);
   useModel(t,g);
   if(!d.stage.amendObject)fail('unavailable');
   const before=x.o,after=copy(before);
   for(const key of [...modelFields,'poses'])if(Object.hasOwn(a,key))after[key]=copy(a[key]);
   if(JSON.stringify(before)===JSON.stringify(after))fail('invalid');
   const value={...d.value,objects:d.value.objects.map((o,i)=>i===x.i?after:o)};
   try{await native('studio_shot',{action:'validate',args:{recipe:value}});}catch{fail('invalid');}
   checkModels(t);
   t.modelEdit={owner:d.stage,g,index:x.i,before,after};
 }
 function applyModelEdit(t){
   const {owner,g,index,before,after}=t.modelEdit;
   const guard=()=>checkModels(t)&&owner===shotDesk.stage?.();
   if(!guard()||!owner.amendObject(index,before,after,guard))fail('stale');
   const current=modelDraft();
   if(current?.stage!==owner||JSON.stringify(current.value.objects[index])!==JSON.stringify(after))fail('partial');
   const restore=async(reverse,check)=>{
    const expected=reverse?after:before,restore=reverse?before:after;
    const valid=()=>{
      check();
      return grantActive(g)&&!working()&&!output()&&owner===shotDesk.stage?.()&&owner.active();
    };
    if(!valid())fail('stale');
    const rev=refreshRevision();
    await revalidateModel(g);
    const fresh=()=>valid()&&rev===refreshRevision();
    if(!fresh()||!owner.amendObject(index,expected,restore,fresh))fail('stale');
   };
   refreshRevision(current);
   undoStack=[{title:describe(t),steps:[{undo:restore,checked:true}],after:signature}];
   return {...statusFor(revision),changed:true,models:safeModels(current)};
 }
 function approvedModels(t,q){
   const inherited=q.op==='revise'&&(!q.subject||q.subject===t.take?.recipe.subject);
   const objects=q.objects??(inherited?t.take?.recipe.objects:[]);
   const ids=new Set(modelEntries({value:{objects}}).map(({o})=>o.asset));
   const granted=[...(t.grants||[])].filter(g=>ids.has(g.asset)&&grantActive(g));
   if(ids.size!==granted.length)fail('stale');
   return new Set(granted.map(g=>g.asset));
 }
 async function prepareTake(t,q){
   if(!['open','add','revise'].includes(q.op))return;
   const prev=await linkedStatus(q.id);
   checkModels(t);
   if(prev.id!==q.id||prev.type!=='render'||prev.state!=='ready'||prev.artist||prev.voice||prev.stems?.length||
     !prev.recipe||prev.recipe.exr||!['preview','high'].includes(prev.recipe.quality))fail('invalid');
   if(t.item&&(!fileOf(t.item)||fileOf(t.item)!==localName(prev.file)))fail('invalid');
   if(q.op==='open'&&(!t.item||locate(fileOf(t.item))?.id!==q.id))fail('invalid');
   const fingerprint=JSON.stringify([prev.id,prev.file,prev.recipe]);
   if(t.take&&fingerprint!==t.take.fingerprint)fail('stale');
   t.take={id:q.id,recipe:prev.recipe,fingerprint};
   if(q.op!=='add')useExistingModels(t,prev.recipe);
 }
 async function openTake(t){
   const {id,recipe}=t.take;
   checkModels(t);
   await shotDesk.open(t.target,t.item,{prior:id,draft:copy(recipe)});
   const d=modelDraft();
   if(!sameProject(t)||t.grants&&![...t.grants].every(grantActive)||!d||d.value.name!==recipe.name||d.value.subject!==recipe.subject||
     locate(fileOf(item(scene(t.args.scene),t.args.layer)))?.id!==id||
     JSON.stringify(modelEntries(d).map(x=>x.o.asset))!==JSON.stringify(modelEntries({value:recipe}).map(x=>x.o.asset)))fail('stale');
   undoStack=[];
   return {...statusFor(refreshRevision(d)),changed:true,models:safeModels(d),shots:safeShots()};
 }
 function activeDraft(){
  if(typeof motionSequence==='undefined'||typeof motionScore==='undefined')return null;
  const desk=motionSequence.connected?.();
  if(!desk||!rig(desk.value))return null;
  const s=scenes().find(s=>s.id===desk.source.scene),i=s?.items.find(i=>i.id===desk.source.layer);
  if(!s||desk.source.layer&&!i)return null;
  if(!drafts.has(desk.owner))drafts.set(desk.owner,stamp());
  return {id:token('p',drafts.get(desk.owner)),s,i,owner:desk.owner,prior:desk.source.prior,value:desk.value};
 }
 function draftStamp(){
  const d=activeDraft();
  return d?[d.id,d.s.id,d.i?.id,d.prior,d.value]:null;
 }
 function sameProject(t){
  return owns(t)&&!projectDesk.loading()&&t.project===(projectDesk.summary()?.id||null);
 }
 async function findPerformance(t){
  const a=t.args,active=activeDraft();
  if(!a.scene&&!a.layer)return active;
  const s=scene(a.scene),i=a.layer&&item(s,a.layer);
  if(!s||a.layer&&!i)fail('invalid');
  if(active&&s.id===active.s.id&&(i?.id||null)===(active.i?.id||null))return active;
  if(!i||!fileOf(i)||typeof motionScore==='undefined')fail('invalid');
  const file=fileOf(i),row=locate(file);
  if(!row||!rig(row))fail('invalid');
  const shot=await linkedStatus(row.id);
  if(!sameProject(t)||fileOf(item(scene(a.scene),a.layer))!==file)fail('stale');
  if(shot.id!==row.id||shot.type!=='render'||shot.state!=='ready'||shot.artist||shot.voice||localName(shot.file)!==file||
    !rig(shot.recipe)||!['preview','high'].includes(shot.recipe.quality)||shot.recipe.exr)fail('invalid');
  return {id:token('p',JSON.stringify([s.id,i.id,row.id])),s,i,prior:shot.id,file,value:shot.recipe};
 }
 const moveId=(d,id)=>token('m',d.id+':'+id);
 function material(d){
  try{return motionScore.validate(motionScore.material(d.value));}catch{fail('invalid');}
 }
 const moveFields='action start end from to strength cycles ease blend side gaze phaseIn phaseOut phaseFrames'.split(' ');
 const gestureFields='action offset length strength cycles ease blend side gaze phaseIn phaseOut phaseFrames'.split(' ');
 function projectFields(obj,fields){
  return Object.fromEntries(fields.filter(k=>Object.hasOwn(obj,k)).map(k=>[k,copy(obj[k])]));
 }
 function safePerformance(d){
  if(!d)return null;
  const v=material(d);
  const out={id:d.id,scene:sceneId(d.s),open:!!d.owner,subject:v.subject,seconds:v.seconds,fps:v.fps};
  if(d.i)out.layer=layerId(d.s,d.i);
  if(session.labels)out.name=label(v.name);
  if(d.owner)out.frame=Math.round(d.owner.h.getFrame());
  out.moves=v.sequence.map(c=>{
   const m={id:moveId(d,c.id),...projectFields(c,moveFields)};
   if(c.gesture)m.gesture=projectFields(c.gesture,gestureFields);
   if(d.owner?.selected()===c.id)out.selected=m.id;
   return m;
  });
  return out;
 }
 async function prepareDirection(t){
  const a=t.args,d=await findPerformance(t);
  if(!sameProject(t)||!d||a.performance!==d.id)fail('stale');
  if(d.i&&(publicKind(d.i)!=='media'||!editable(d.i)))fail('invalid');
  if(!d.owner&&rightColumn.busy())fail('busy');
   if(!d.owner)useExistingModels(t,d.value);
  const fingerprint=JSON.stringify([d.id,d.prior,d.file,d.value]);
  if(t.fingerprint&&fingerprint!==t.fingerprint)fail('stale');
  t.fingerprint=fingerprint;
  const v=material(d),clips=v.sequence;
  const prev=clips.find(c=>moveId(d,c.id)===a.move);
  if(a.op!=='insert'&&!prev)fail('invalid');
  const change=copy(a.change||{});
  if(prev&&change.gesture)change.gesture={...prev.gesture,...change.gesture};
  const amended={...(prev||{}),...change,id:prev?.id||(t.insertId??='m-'+crypto.randomUUID())};
  if(amended.gesture===null)delete amended.gesture;
  const next=clips.filter(c=>c!==prev);
  if(a.op!=='remove')next.push(amended);
  next.sort((x,y)=>x.start-y.start);
  // An empty legacy action list falls back to the recipe's single movement.
  // Do not remove the last entry and inadvertently restore a different move.
  if(!next.length&&v.motion!=='still')fail('invalid');
  if(JSON.stringify(next)===JSON.stringify(clips))fail('invalid');
  const candidate={...d.value,sequence:next};
  try{
   motionScore.validate(candidate);
   await native('studio_shot',{action:'validate',args:{recipe:candidate}});
  }catch{fail('invalid');}
  if(!sameProject(t)||a.revision!==refreshRevision())fail('stale');
  t.direction={d,before:prev,after:a.op==='remove'?null:amended,next:candidate};
 }
 async function applyDirection(t){
  const {d,next}=t.direction;
  const fresh=()=>sameProject(t)&&!output()&&!working()&&(!t.grants||[...t.grants].every(grantActive));
  const project=t.project,sessionEpoch=t.epoch;
  if(!fresh()||t.args.revision!==refreshRevision())fail('stale');
  let base=d;
  if(!d.owner){
   // Load the original first. Do not put unapproved content into a new
   // editor while the native loader is resolving the linked shot.
   await shotDesk.open(d.s,d.i,{prior:d.prior,sequence:copy(d.value.sequence||[])});
   base=activeDraft();
   if(!fresh()||!base||base.i?.id!==d.i.id||base.s.id!==d.s.id||base.prior!==d.prior||fileOf(base.i)!==d.file||
      base.value.name!==d.value.name||JSON.stringify(material(base).sequence)!==JSON.stringify(material(d).sequence))fail('stale');
  }
  const original=copy(base.value),expected=refreshRevision(),owner=base.owner;
  const checked=()=>fresh()&&expected===refreshRevision();
  await motionSequence.amend(owner,original,next,checked);
  const updated=activeDraft();
  if(!updated||owner!==updated.owner||JSON.stringify(updated.value.sequence)!==JSON.stringify(next.sequence)||
    JSON.stringify({...updated.value,sequence:[]})!==JSON.stringify({...original,sequence:[]}))fail('partial');
  const value=copy(updated.value);
  const restore=async(reverse,check)=>{
   const valid=()=>{
     check();
     return sessionEpoch===epoch&&!!session&&project===(projectDesk.summary()?.id||null)&&!working()&&!output();
   };
   if(!valid())fail('stale');
   const old=reverse?value:original,restore=reverse?original:value;
   await motionSequence.amend(owner,old,{sequence:restore.sequence||[]},valid);
  };
  undoStack=[];
  refreshRevision();
  if(Array.isArray(original.sequence))undoStack.push({title:describe(t),steps:[{undo:restore,checked:true}],after:signature});
  return {...basic(),changed:true,performance:safePerformance(updated)};
 }
 function refreshRevision(draft=modelDraft()){
  // Keep the signature local. It includes edits that the operator chose
  // not to share, preventing an old proposal overwriting those changes.
  const m=movie(),g=shots();
  const snapshot=JSON.stringify([projectDesk.summary()?.id,current()?.id,output(),roomTools.frame(),m?.revision,m?.assets?.map(a=>a.id),motion()?.stamp?.(),draftStamp(),modelStamp(draft),
    g&&validShots().map(v=>[v.id,v.state]),scenes().map(s=>[s.id,s.name,s.items.map(i=>[
       i.id,i.source.id,i.source.name,fileOf(i),studioActions.locked(i),i.transform,
       webGraphics.is(i.source)?i.source.settings:null,i.source.filters
    ])])]);
  if(snapshot!==signature){signature=snapshot;revision='r'+stamp();}
  return revision;
 }
 const canUndo=()=>!!undoStack.length&&undoStack.at(-1).after===signature&&!output();
 function safeStyle(s){
   const style={};
   for(const k of ['fontSize','weight','radius','layerOpacity','backgroundOpacity','stroke','progress','home','away','seconds'])
    if(Number.isFinite(s[k]))style[k]=safeNumber(s[k]);
   for(const k of ['ink','base','accent','strokeColor'])if(/^#[\da-f]{6}$/i.test(s[k]))style[k]=s[k];
   if(['left','center','right'].includes(s.align))style.align=s.align;
   if(graphicStyle.shapes?.includes(s.shape)&&s.template==='shape')style.shape=s.shape;
   if(session.labels&&s.template!=='chat')style.text=label(s.title);
   return style;
 }
 function layer(s,i,dimensions){
   const kind=publicKind(i),t=i.transform,alias=layerId(s,i),settings=i.source.settings||{};
   const out={id:alias,source:token('v',i.source.id),kind,visible:!!t.visible,locked:studioActions.locked(i),
     editable:editable(i)&&kind!=='source',order:safeNumber(t.order)};
   if(kind!=='audio'){
     const b=sceneDesk.box(i,t,dimensions?.[i.id]);
     out.bounds=[b.x,b.y,b.w,b.h].map(safeNumber);out.rotation=safeNumber(t.rot);
     out.crop=['left','top','right','bottom'].map(k=>safeNumber(t.crop?.[k]));
   }
   if(graphics.has(kind)&&!settings.dataLink&&!settings.audienceComment){
     out.style=safeStyle(settings);
     if(session.labels)out.label=label(i.source.name);
   }
   const attached=locate(fileOf(i));
   if(attached)out.shot=token('b',attached.id);
   if(attached&&rig(attached))out.character=true;
   return out;
 }
 function assets(v){
   return (v?.assets||[]).slice(0,120).filter(a=>a?.id&&['video','image','audio'].includes(a.kind));
 }
 function cameras(v){
   return (v?.cameras||[]).slice(0,128).filter(c=>c?.id&&Number.isInteger(c.index)&&c.index>=1&&c.index<=128);
 }
 function safeMovie(){
   const v=movie();
   if(!v)return null;
   const out={fps:safeNumber(v.fps),duration:safeNumber(v.duration),at:safeNumber(v.at),count:safeNumber(v.clipCount),clips:[]};
   out.assets=assets(v).map(a=>({id:token('a',a.id),kind:a.kind,duration:safeNumber(a.duration),
     ...(a.width>0&&a.height>0?{width:safeNumber(a.width),height:safeNumber(a.height)}:{})}));
   out.cameras=cameras(v).map(c=>({id:token('t',c.id),index:c.index,active:!!c.active,available:!!c.available,master:!!c.master}));
   for(const c of (v.clips||[]).slice(0,60)){
     const id=token('c',c.id);if(c.id===v.selected)out.selected=id;
     out.clips.push({id,kind:['audio','video','title','caption','image','text','color'].includes(c.kind)?c.kind:'clip',
       start:safeNumber(c.start),end:safeNumber(c.end),mute:!!c.mute,hidden:!!c.hidden,speed:safeNumber(c.speed),gain:safeNumber(c.gain)});
   }
   return out;
 }
 function safeShots(){
   const v=shots();if(!v)return null;
   return {recent:validShots().slice(0,12).map(s=>({
     id:token('b',s.id),subject:['rig3d','rig2d','objects','type','orbit','simulation'].includes(s.subject)?s.subject:'shot',
     state:['queued','running','rendering','ready','done','completed','failed','missing','interrupted','cancelled','canceled','finished','rendered','complete','error'].includes(s.state)?s.state:'pending',
     progress:s.state==='ready'?100:safeNumber(s.progress),running:!!s.id&&s.id===v.running
   }))};
 }
 function statusFor(revision){
   return {revision,canUndo:canUndo(),outputActive:output(),motionBusy:!!motion()?.occupied?.(),mode:session.mode,labels:session.labels};
 }
 function basic(){
   return statusFor(refreshRevision());
 }
 async function inspect(args){
   const off=args.offset||0,max=args.limit||36;
   if(args.asset)return modelPoses(args,off,max);
   let s=args.scene&&scene(args.scene),dimensions;
   if(args.scene&&!s)fail('invalid');
   if(s&&!args.layer){
     dimensions=(await api('design_geometry',{scene:s.id})).dimensions;
     s=scene(args.scene);if(!s)fail('stale');
   }
   const draft=modelDraft(),all=scenes(),count=s?s.items.length:all.length;
   const out={...statusFor(refreshRevision(draft)),program:current()?sceneId(current()):null,canvas:roomTools.frame().map(safeNumber),
     offset:off,count,next:off+max<count?off+max:null};
   if(s){
      const target=args.layer&&item(s,args.layer);
      if(args.layer&&!target)fail('invalid');
      const d=motion()?.context(s.id,{layer:target?.id,start:off,count:max});
      out.scene=args.scene;
      out.motion=d?{fps:d.fps,end:d.end,hold:d.hold,repeat:d.repeat}:null;
      if(args.layer){
        const t=d?.tracks.find(t=>t.id===target.id&&t.source===target.source.id);
        const keys=t?.keys||[];
        out.layer=args.layer;out.count=t?.count??keys.length;out.next=off+max<out.count?off+max:null;
        out.muted=!!t?.muted;
        const page=t?.count===undefined?keys.slice(off,off+max):keys;
        out.keys=page.map(k=>({frame:k.frame,x:safeNumber(k.x),y:safeNumber(k.y),width:safeNumber(k.w),
           height:safeNumber(k.h),rotation:safeNumber(k.rotation),ease:k.ease,visible:k.visible}));
      }else{
       const tracks=new Map(d?.tracks.map(t=>[t.id,t]));
       out.layers=s.items.slice(off,off+max).map(i=>{
        const t=tracks.get(i.id),v=layer(s,i,dimensions);
        if(t&&t.source===i.source.id)v.motion={count:t.count??t.keys.length,muted:!!t.muted,start:t.start??t.keys[0].frame,end:t.end??t.keys.at(-1).frame};
        return v;
       });
      }
   }else{
      const focus=state.room==='design'&&sceneDesk.scene();
      if(focus)out.focus=sceneId(focus);
      out.scenes=all.slice(off,off+max).map(g=>({id:sceneId(g),layers:g.items.length,...(session.labels?{name:label(g.name)}:{})}));
      out.movie=safeMovie();out.shots=safeShots();out.models=safeModels(draft);
   }
   return out;
 }

 const transformFields=new Set(['revision','scene','layer','x','y','dx','dy','at','scale','width','height','rotation','crop','mirror','order','visible']);
 function plan(t){
  const {name,args}=t,q={...args};
  if(q.revision!==refreshRevision())fail('stale');
  delete q.revision;
  const s=args.scene?scene(args.scene):current(),i=args.layer&&item(s,args.layer);
  if(!s||args.layer&&(!editable(i)||publicKind(i)==='source'))fail('invalid');
  t.target=s;t.item=i;
  t.review=t.review||!!i&&(!webGraphics.is(i.source)||shares(i)>1);
  if(i)q.layer=i.id;
  q.scene=s.id;
  switch(name){
   case 'studio_scene':{
    if(q.op==='open')return [{tool:'scene',op:'edit',name:s.id,scene:s.id}];
    if(q.op==='nest'){
     const child=scene(args.child);
     if(!child||child===s)fail('invalid');
     return [{tool:'scene',op:'nest',scene:s.id,name:child.id}];
    }
    if(scenes().some(g=>studioActions.norm(g.name)===studioActions.norm(q.name)))fail('invalid');
    return [{...q,tool:'scene'}];
   }
   case 'studio_compose':return args.layers.map(v=>({...v,scene:s.id,tool:'graphic'}));
   case 'studio_layer':{
    const style=Object.keys(args).some(key=>!transformFields.has(key));
    if(style&&!graphics.has(publicKind(i)))fail('invalid');
    return [{...q,tool:'layer',op:style?'style':'move'}];
   }
   case 'studio_grade':return [{...q,tool:'grade'}];
   case 'studio_motion':{
    if(!motion()?.action)fail('unavailable');
    const d=motion().context(s.id),track=d?.tracks.find(t=>t.id===i.id);
    if(q.op==='remove'&&!track||track?.keys.some(k=>k.visible!==i.transform.visible))fail('invalid');
    if(q.fps&&d&&q.fps!==d.fps&&d.tracks.some(t=>t.id!==i.id))fail('invalid');
    t.review=true;
    return [{...q,tool:'motion'}];
   }
   case 'studio_movie':{
    if(typeof editorDesk==='undefined'||!editorDesk.action)fail('unavailable');
    if(q.op==='camera'){
      const v=movie(),camera=cameras(v).find(c=>token('t',c.id)===args.track);
      if(!camera||args.at>=v.duration||t.camera&&(t.camera.id!==camera.id||t.camera.index!==camera.index))fail('invalid');
      t.review=true;t.camera=camera;
      q.track=camera.id;
    }
    if(q.op==='place'){
      const asset=assets(movie()).find(a=>token('a',a.id)===args.asset);
      if(!asset)fail('invalid');
      t.review=true;t.asset=asset;
      q.asset=asset.id;
    }
    if(q.clip){
      const clip=movie()?.clips?.find(c=>token('c',c.id)===args.clip);
      if(!clip)fail('invalid');
      q.clip=clip.id;
    }
    return [{...q,tool:'movie'}];
   }
   case 'studio_model':t.review=true;return [];
   case 'studio_shot':{
    if(typeof shotDesk==='undefined'||!shotDesk.action)fail('unavailable');
    if(q.id){
       const shot=validShots().find(v=>token('b',v.id)===args.id);
      if(!shot)fail('invalid');
      q.id=shot.id;
    }
    if(q.layer&&publicKind(i)!=='media')fail('invalid');
    if(q.objects)q.objects=q.objects.map(o=>o.shape==='mesh'?{...copy(o),asset:useModel(t,modelGrants.get(o.asset))}:copy(o));
    return [{...q,tool:'shot'}];
   }
   case 'studio_direct':t.review=true;return [];
   case 'studio_undo':if(!canUndo())fail('stale');return [];
   default:fail('unavailable');
  }
 }
 function assertReady(t){
   if(!owns(t))fail('timeout');
   if(working())fail('busy');
   if(output())fail('output');
 }
 async function revert(steps,check){
   const reverted=[];
   try{
     for(const step of [...steps].reverse()){
       check();
       if(step.checked)await step.undo(true,check);else await step.undo(true);
       reverted.push(step);
     }
   }catch(e){
     for(const step of reverted.reverse()){
       try{check();if(step.checked)await step.undo(false,check);else await step.undo(false);}catch{fail('partial');}
     }
     throw e;
   }
 }
 async function undo(check){
   if(!canUndo())fail('stale');
   const record=undoStack.at(-1);
   await revert(record.steps,check);
   undoStack=[];refreshRevision();
   return record.title;
 }
 function handleSceneUndo(run,t,actions){
    if(t.name!=='studio_scene')return;
    if(actions[0].op==='create'&&typeof sceneDesk.removeScene==='function'){
      const s=scenes().find(g=>g.id===run.ctx.canvas.scene);
      if(!s||s.items.length!==0)fail('failed');
      const expected=structuredClone(s);
      run.steps=[{undo:async back=>{
        if(!back)fail('stale');
        await sceneDesk.removeScene(s.id,expected);
        if(scenes().some(g=>g.id===s.id))fail('failed');
      }}];
    }else if(actions[0].op==='nest'&&run.ref){
      const ref=run.ref;
      run.steps=[{undo:async back=>{
        if(!back||!studioActions.itemAt(ref))fail('stale');
        await api('source_remove',{scene:ref.scene,item_id:ref.id});
        await studioActions.refresh();
        if(studioActions.itemAt(ref))fail('failed');
      }}];
    }
 }
 async function apply(t,actions){
  assertReady(t);
  if(t.name==='studio_direct')return applyDirection(t);
   if(t.name==='studio_model')return applyModelEdit(t);
   if(t.name==='studio_shot'&&t.args.op==='open')return openTake(t);
  const title=describe(t);
  if(t.name==='studio_undo'){
   await undo(()=>assertReady(t));
   return {...basic(),changed:true};
  }
  const ctx={canvas:{scene:t.target.id},program:current()?.id,focus:null,region:null};
  const run={ctx,steps:[],motionGeometry:t.geometry},created=[];
  if(t.name==='studio_shot'&&(t.grants||t.take)){
    // Pass only the models in the reviewed recipe to the shot validator.
    // This is a local Set, never part of the client's JSON proposal.
    run.approvedModels=approvedModels(t,actions[0]);
    run.check=()=>{
      checkModels(t);
      const expected=approvedModels(t,actions[0]);
      if(expected.size!==run.approvedModels.size||![...expected].every(id=>run.approvedModels.has(id)))fail('stale');
      return true;
    };
  }
  if(t.asset||t.camera)run.check=()=>{
   assertReady(t);
   if(!sameProject(t)||t.args.revision!==refreshRevision())fail('stale');
   const v=movie();
   if(t.asset&&!assets(v).some(a=>a.id===t.asset.id))fail('stale');
   if(t.camera&&!cameras(v).some(c=>c.id===t.camera.id&&c.index===t.camera.index))fail('stale');
   return true;
  };
  const before=revision,priorMovie=movie()?.revision;
  try{
    for(const a of actions){
      assertReady(t);
      await studioActions.dispatch(a,run);
      if(t.name==='studio_shot'&&['render','revise'].includes(t.args.op)){
       const id=shots()?.running;
       if(id&&owns(t))submitted.add(id);
      }
      if(t.name==='studio_compose'&&run.ref)created.push(run.ref);
    }
    assertReady(t);
    handleSceneUndo(run,t,actions);
    if(t.name==='studio_movie'&&priorMovie!==movie()?.revision&&!['seek','select'].includes(t.args.op)&&!run.steps.some(step=>step.undo)){
       run.steps=[{undo:back=>editorDesk.action({tool:'movie',op:back?'undo':'redo'},t.target,{ctx,steps:[]})}];
    }
  }catch(e){
    // Rewind only steps from this transaction. Each native inverse verifies
    // its target again so an intervening operator edit is never discarded.
    if(run.steps.length){
       if(!run.steps.every(step=>step.undo))fail('partial');
       try{await revert(run.steps,()=>{if(epoch!==t.epoch||working()||output())fail('stale');});}
       catch{fail('partial');}
    }
    throw e;
  }
  const draft=modelDraft();
  refreshRevision(draft);
  const changed=before!==revision;
  if(changed){
    undoStack=[];
    if(run.steps.length&&run.steps.every(st=>st.undo))undoStack.push({title,steps:run.steps,after:signature});
  }
  const out={...statusFor(revision),changed};
  if(t.name==='studio_scene')out.scene=sceneId(scenes().find(s=>s.id===ctx.canvas.scene)||t.target);
  if(t.name==='studio_movie')out.movie=safeMovie();
  if(t.name==='studio_shot'){out.shots=safeShots();out.models=safeModels(draft);}
  if(run.ref||created.length){
    out.layers=(created.length?created:[run.ref]).map(ref=>{
     const g=scenes().find(s=>s.id===ref.scene),i=studioActions.itemAt(ref);
     if(!g||!i)fail('failed');
     return layer(g,i);
    });
  }
  return out;
 }
 function clearPending(t){
   if(t!==pending)return;
   pending=null;busy=false;
   render();
 }
 async function reject(t,reason){
    if(!t||pending!==t)return;
    const why=reason==='declined'?'Declined':reason==='stale'?'Project changed':reason==='timeout'?'Expired':reason==='output'?'Output active':
      reason==='busy'?'Editor busy':reason==='partial'?'Check layers':reason==='invalid'?'Unavailable target':'Couldn’t verify';
    activity(t,why,'denied');
    clearPending(t);
    if(reason==='partial')toast('Check your layers. Part of the connected edit may remain.');
    if(conn()===t.session)await call('reject',{request:t.request,reason}).catch(()=>{});
 }
 async function process(t,approved=false){
   if(!owns(t)||busy)return;
   busy=true;
   if(approved)render();
   try{
    let actions;
    if(t.write){
      assertReady(t);
      await webGraphics.drain();await studioActions.refresh();
      await syncLinks(t);
      assertReady(t);actions=plan(t);
      if(t.name==='studio_direct')await prepareDirection(t);
      if(t.name==='studio_model')await prepareModelEdit(t);
      if(t.name==='studio_shot')await prepareTake(t,actions[0]);
      if(t.name==='studio_motion'){
       const dims=await api('design_geometry',{scene:t.target.id});
       t.geometry=dims.dimensions?.[t.item.id];
       assertReady(t);
      }
      if(t.review&&!approved){busy=false;promptReview();return;}
    }else{
      if(projectDesk.loading())fail('busy');
      await studioActions.refresh();
      await syncLinks(t);
    }
    if(!owns(t))fail('timeout');
    await call('claim',{request:t.request,approved});
    if(!owns(t))fail('timeout');
    if(t.write&&t.args.revision!==refreshRevision())fail('stale');
    if(t.write&&t.grants)await checkSeals(t);
    let data;
    if(t.write)data=await apply(t,actions);
    else if(t.name==='studio_performance'){
      const result=await findPerformance(t);
      if(!sameProject(t))fail('stale');
      data={...basic(),performance:safePerformance(result)};
    }else data=await inspect(t.args);
    if(!owns(t))fail('timeout');
    const result=t.write?(data.changed?'Applied':t.name==='studio_shot'?'Requested':'Checked'):'Viewed';
    activity(t,result);
    clearPending(t);
    await call('complete',{request:t.request,data});
   }catch(e){
    if(pending===t)await reject(t,e.reason||(/output is active/i.test(String(e))?'output':'failed'));
   }
 }
 function localUndo(){
  if(!active()||pending||editing)return;
  editing=undoLocalChange(epoch).finally(()=>{editing=null;render();});
  return editing;
 }
 async function undoLocalChange(old){
  const check=()=>{if(old!==epoch||working()||output())fail('busy');};
  try{
   check();await webGraphics.drain();await studioActions.refresh();check();refreshRevision();
   await undo(check);activity({name:'studio_undo'},'Undone');
  }catch{toast('This change can’t be undone here. Check your latest edits.');}
 }

 function reset(reason){
   const hadSession=!!session;
   epoch++;pending=null;session=null;busy=false;
   revision=signature='';undoStack=[];history=[];mapped.clear();next.clear();
   linked.clear();submitted.clear();linkedFiles='';
   modelGrants.clear();recentDraft=null;modelsOpen=granting=historyOpen=false;
   clearInterval(clock);clock=0;
   marker?.remove();marker=null;
   setupOpen=false;preview=null;
   if(hadSession&&reason)toast(reason);
   render();
 }
 function disconnect(reason=''){
   const id=conn();
   reset(reason);
   if(id)return call('stop',{session:id}).catch(()=>{});
 }
 function projectChanged(){
   if(session||started)void disconnect('Connected apps paused for the new project.');
 }
 function update(data){
   if(['Connected app disconnected.','The connected session expired.'].includes($('toast')?.textContent)){
     clearTimeout(toastTimer);$('toast').hidden=true;
   }
   if(session&&conn()!==data.session)reset();
   session=data;
   until=Date.now()+data.expiresIn*1000;
   if(!clock)clock=setInterval(tick,1000);
   if(!marker){
     marker=act(null,'Manage connected apps','bridge',open,'mcp-marker');
     marker.id='mcpMarker';marker.append(node('span'));
     $('helpButton').before(marker);
   }
   render();
 }
 async function listen(){
   if(watch)return;
   watch=await window.__TAURI__.event.listen('studio-mcp',event=>{
    receive(event.payload).catch(()=>{if(conn()===event.payload?.session)void disconnect('The connection ended.');});
   });
   window.addEventListener('pagehide',()=>{if(session)void disconnect();},{once:true});
 }
 async function receive(e){
   if(!e||e.session!==conn())return;
   if(e.kind==='closed'){reset('Connected app disconnected.');return;}
   if(e.kind==='cancelled'){
     if(pending?.request===e.request)await reject(pending,'timeout');
     return;
   }
   if(e.kind==='pair'){
     const status=await call('status');
     if(e.session!==conn())return;
     update(status);promptReview();return;
   }
   if(e.kind!=='request'||pending||!session)return;
   const ticket=await call('read',{request:e.request});
   if(!session||conn()!==e.session||pending)return;
   const t={...ticket,session:e.session,epoch,project:projectDesk.summary()?.id||null,until:Date.now()+ticket.remaining};
   pending=t;
   // Local undo can restore geometry before the label and the native refresh.
   // Serialize observation behind the complete edit, never the first frame.
   if(editing)await editing;
   if(owns(t))await process(t);
 }
 async function start(){
   if(started||session||projectDesk.loading())return;
   started=true;const before=epoch;
   render();
   try{
    await listen();
    const data=await call('start',{minutes,mode,labels});
    if(epoch!==before){await call('stop',{session:data.session});return;}
    setupOpen=false;preview=null;update(data);
    const status=await call('status');
    if(epoch===before&&conn()===status.session)update(status);
   }finally{started=false;render();}
 }
 async function approve(){
   if(!session||session.status!=='approval')return;
   const id=conn(),before=epoch;
   const data=await call('approve',{code:session.pairingCode});
   if(id===conn()&&before===epoch)update(data);
 }
 function inSight(){
   const r=within&&body?.isConnected&&body.getBoundingClientRect();
   return !!r&&r.height>0&&r.top<innerHeight-60&&r.bottom>60;
 }
 function promptReview(){
   render();
   if(inlineReview)return;
   const pairing=session.status==='approval';
   // Settings covers the panel. Its Accounts page may show this connection already.
   if(settingsPage.isOpen()){
     if(!inSight())toast(pairing?'An app wants to connect. Check its code under Accounts.':'A connected app has an edit for you to review.');
     return;
   }
   if(panels.current()!=='mcp'){
     const notice=pairing?'Check the pairing code in Connected apps.':'A connected app has an edit for you to review.';
     if(!rightColumn.busy()&&!working()&&!document.querySelector('dialog[open]'))show();
     else toast(notice);
   }
   if(body?.isConnected)$('panelContent').scrollTop=0;
 }
 function tick(){
   if(!session)return;
   if(Date.now()>=until){void disconnect('The connected session expired.');return;}
   if(pending&&Date.now()>=pending.until){void reject(pending,'timeout');return;}
   const panel=inlineReview||body;
   if(!panel?.isConnected)return;
   const time=panel.querySelector('.mcp-until'),prompt=panel.querySelector('.mcp-ttl');
   const seconds=(v)=>Math.max(0,Math.ceil((v-Date.now())/1000));
   const fmt=n=>Math.floor(n/60)+':'+String(n%60).padStart(2,'0');
   if(time)time.textContent=fmt(seconds(until))+' left';
   if(prompt&&pending)prompt.textContent=seconds(pending.until)+'s';
 }
 function describe(t){
   const a=t.args||{};
   const display={open:'Open scene',create:'Create scene',duplicate:'Duplicate scene',nest:'Nest scene',
    draft:'Prepare shot',render:'Render shot',cancel:'Cancel render',add:'Place shot',revise:'Revise shot',
    split:'Split clip',move:'Move clip',seek:'Move playhead',trim:'Trim clip',speed:'Change speed',gain:'Adjust gain',
    mute:a.enabled?'Mute clip':'Unmute clip',hide:a.enabled?'Hide clip':'Show clip',remove:'Remove clip',
    caption:'Add caption',title:'Add title',fade:'Fade clip',duck:'Duck audio',grade:'Grade clip',select:'Select clip'};
   if(t.name==='studio_model')return 'Adjust 3D model';
   if(t.name==='studio_shot'&&a.op==='open')return 'Open animation draft';
   if(t.name==='studio_motion')return a.op==='remove'?'Remove motion track':'Set layer motion';
   if(t.name==='studio_direct')return ({insert:'Add a movement',update:'Adjust a movement',remove:'Remove a movement'})[a.op];
   if(t.name==='studio_performance')return 'Read character movement';
   if(t.name==='studio_movie'&&a.op==='place')return 'Place library media';
   if(t.name==='studio_movie'&&a.op==='camera')return t.camera?'Cut to camera '+t.camera.index:'Camera cut';
   if(t.name==='studio_compose')return a.layers.length>1?'Add '+a.layers.length+' layers':'Add '+(kinds[a.layers[0].template]||'graphic').toLowerCase();
   if(t.name==='studio_layer'){
     if(a.text)return 'Change text';
     if(a.visible!=null)return a.visible?'Show layer':'Hide layer';
     if(a.fill||a.ink)return 'Change colors';
     if(a.at||a.dx||a.dy)return 'Move layer';
   }
   return display[a.op]||verbs[t.name]||'Connected edit';
 }
 function activity(t,status,tone='done'){
   const prev=history[0];
   if(t.name==='studio_inspect'&&prev?.name===t.name&&prev.status===status){
      prev.n++;prev.time=new Date();return;
   }
   history.unshift({name:t.name,title:describe(t),time:new Date(),status,tone,n:1});
   history.length=Math.min(history.length,20);
 }
 function ribbon(label,kind){
   const row=node('div','mcp-ribbon');
   const title=node('span','',label);
   if(kind)title.prepend(icon(kind));
   row.append(title);return row;
 }
 function line(key,value,swatch){
   const row=node('div','mcp-line'),field=node('span','',value);
   if(/^#[\da-f]{6}$/i.test(swatch)){
     const sample=node('i');sample.style.backgroundColor=swatch;field.prepend(sample);
   }
   row.append(node('span','',key),field);return row;
 }
 function details(title,open=false){
   const box=node('details','mcp-more');box.open=open;box.append(node('summary','',title));return box;
 }
 function pretty(k,v){
   if(typeof v==='boolean')return v?'On':'Off';
   if(typeof v==='object')return Object.entries(v).map(([field,n])=>field+' '+n).join(' · ');
   if(['duration','start','end','seconds'].includes(k)||k==='at'&&typeof v==='number')return v+'s';
   if(k==='rotation')return v+'°';
   if(['opacity','background','progress'].includes(k))return v+'%';
   if(['size','width','height','radius','stroke','dx','dy','x','y','padding'].includes(k))return v+' px';
   return String(v);
 }
 let modelsOpen=false,granting=false,historyOpen=false;
 const modelLimit=8;
 const localModelName=(o,i)=>trim(o?.name,48)||'Model '+(i+1);
 async function shareModel(source,row){
  if(granting||!active()||pending||busy||editing||output()||working())return;
  const epochBefore=epoch,project=projectDesk.summary()?.id||null,asset=row.o.asset;
  const stampBefore=JSON.stringify(row.o);
  if(grantFor(asset)||modelGrants.size>=modelLimit)return;
  const present=()=>{
    const d=modelDraft();
    return active()&&epochBefore===epoch&&project===(projectDesk.summary()?.id||null)&&
     !output()&&!working()&&!pending&&!editing&&!busy&&d?.stage===source.stage&&JSON.stringify(d.value.objects[row.i])===stampBefore;
  };
  if(!present()){toast('The model changed. Choose it again.');render();return;}
  granting=true;modelsOpen=true;render();
  try{
   const record=await modelInfo(asset);
   if(!present())throw Error();
   const id=token('g',stamp());
   modelGrants.set(id,{id,epoch,project,asset,...record,title:localModelName(row.o,row.i)});
   undoStack=[];
   refreshRevision();
  }catch{
   if(epoch===epochBefore)toast('Check the model in Animation, then share it again.');
  }finally{
   if(epoch===epochBefore){granting=false;render();}
  }
 }
 function unshareModel(g){
  if(!grantActive(g))return;
  modelGrants.delete(g.id);
  undoStack=[];refreshRevision();
  if(pending?.review&&!busy)void reject(pending,'declined');
  else render();
 }
 function modelButton(text,aria,fn){
   const b=node('button','quiet',text);
   b.type='button';b.setAttribute('aria-label',aria);b.title=aria;
   b.addEventListener('click',e=>{if(e.isTrusted&&b.isConnected&&!b.disabled)void fn();});
   return b;
 }
 function modelList(){
   const draft=modelDraft(),available=new Map();
   for(const row of modelEntries(draft))if(!available.has(row.o.asset))available.set(row.o.asset,row);
   if(!modelGrants.size&&!available.size)return;
   const box=details('Share 3D models',modelsOpen);
   box.classList.add('mcp-models');
   box.querySelector('summary').append(node('span','',modelGrants.size+' shared'));
   box.ontoggle=()=>{if(box.isConnected){modelsOpen=box.open;position();}};
   const note=session.mode==='inspect'?'Share dimensions, geometry counts and placement animation.':'Share dimensions, geometry counts and placement animation. Each edit or reuse needs approval.';
   box.append(node('p','mcp-note',note+' No files or images leave Studio. Sharing ends with this session.'));
   const list=node('div','mcp-model-list');
   function add(title,caption,button,shared){
    const row=node('div','mcp-model-row'+(shared?' is-shared':'')),name=node('div');
    const strong=node('strong','',title);strong.title=title;
    name.append(strong,node('small','',caption));row.append(icon('cube'),name,button);list.append(row);
   }
   for(const g of modelGrants.values()){
    if(!grantActive(g))continue;
    const stop=modelButton('Stop','Stop sharing '+g.title,()=>unshareModel(g));
    add(g.title,g.info.triangles?g.info.triangles.toLocaleString()+' triangles':g.info.vertices.toLocaleString()+' points',stop,true);
   }
   for(const [asset,row] of available){
    if(grantFor(asset))continue;
    const title=localModelName(row.o,row.i);
    const share=modelButton('Share','Share '+title,()=>shareModel(draft,row));
    share.disabled=granting||!!pending||busy||!!editing||working()||output()||modelGrants.size>=modelLimit;
    add(title,'Object '+(row.i+1)+' in this shot',share,false);
   }
   box.append(list);
   if(modelGrants.size>=modelLimit)box.append(node('p','mcp-note','Stop sharing a model to choose another.'));
   body.append(box);
 }
 function poseList(keys){
  const range=keys.length?' · '+keys[0].frame+(keys.length>1?'–'+keys.at(-1).frame:''):'';
  const el=details(keys.length+' transform '+(keys.length===1?'key':'keys')+range);
  // Long tracks use no row nodes until the operator opens their details.
  el.ontoggle=()=>{
   if(!el.open||el.childElementCount>1)return;
   const fragment=document.createDocumentFragment();
   for(const k of keys){
    const row=node('div','mcp-object');
    row.append(line('Frame '+k.frame,({linear:'Linear',smooth:'Smooth',hold:'Hold'})[k.curve]||'Smooth'));
    row.append(line('Position',k.position.join(', ')+' m'),line('Rotation',k.rotation.join(', ')+'°'));
    row.append(k.size?line('Size',k.size.join(', ')+' m'):line('Scale',k.scale+'×'));
    fragment.append(row);
   }
   el.append(fragment);
  };
  return el;
 }
 function modelSummary(t,changes){
   const {before,after,index}=t.modelEdit;
   const keys={position:'Position',rotation:'Rotation',size:'Size',spin:'Spin',metal:'Metallic',roughness:'Roughness',color:'Tint'};
   const show=(k,v)=>{
     if(v==null)return 'Default';
     if(k==='color')return String(v).toUpperCase();
     if(!Number.isFinite(v))return 'Default';
     const number=n=>String(Number(n.toPrecision(6)));
     if(k==='metal'||k==='roughness')return number(v*100)+'%';
     if(k==='rotation')return number(v)+'°';
     if(k==='spin')return number(v)+(Math.abs(v)===1?' turn':' turns');
     return number(v)+' m';
   };
   if(localModelName(before,index)!==t.modelEdit.g.title)changes.append(line('Instance',localModelName(before,index)));
   if(t.args.poses){
     changes.append(line('Transform keys',(before.poses?.length||0)+'  →  '+after.poses.length));
     if(after.poses.length)changes.append(poseList(after.poses));
   }
   for(const k of modelFields){
     if(!Object.hasOwn(t.args,k))continue;
     if(Array.isArray(after[k])){
       after[k].forEach((v,i)=>{
         const old=before[k]?.[i];
         if(v!==old)changes.append(line(keys[k]+' '+('XYZ'[i]),show(k,old)+' → '+show(k,v)));
       });
     }else if(before[k]!==after[k]){
       changes.append(line(keys[k],show(k,before[k])+' → '+show(k,after[k]),k==='color'?after[k]:null));
     }
   }
 }
 function proposal(t){
   const block=node('section','mcp-proposal');
   block.setAttribute('aria-label','Review connected edit');
   const title=ribbon(describe(t),toolIcons[t.name]);title.append(node('small','mcp-ttl'));block.append(title);
   const note=msg=>block.append(node('p','mcp-note',msg));
   if(t.name==='studio_undo')note(undoStack.at(-1)?.title||'Most recent connected edit');
   if(t.target&&!['studio_movie','studio_undo','studio_model'].includes(t.name)&&t.args.op!=='create'){
     const target=t.item?trim(studioActions.alias(t.item),80)+'  ·  '+t.target.name:t.target.name;
     note(target);
     if(t.item&&shares(t.item)>1)note('This source has '+shares(t.item)+' placements. A style change can affect all of them.');
   }
   if(t.name==='studio_shot'&&['render','revise'].includes(t.args.op))note('Starts Blender on this computer. Studio can place the finished shot when outputs are off.');
   if(t.name==='studio_shot'&&t.args.op==='open')note('Opens a draft from the linked shot. The rendered layer stays in place.');
   if(t.modelEdit)note('Updates object '+(t.modelEdit.index+1)+' in the open draft. Render when you’re ready.');
   if(t.grants?.size){
    const shared=node('div','mcp-model-list');
    for(const grant of t.grants){
      const row=node('div','mcp-model-row is-shared');
      const stop=modelButton('Stop sharing','Stop sharing '+grant.title,()=>unshareModel(grant));
      stop.disabled=busy;
      row.append(icon('cube'),node('strong','',grant.title),stop);
      shared.append(row);
    }
    block.append(shared);
   }
   if(t.name==='studio_motion')note(t.args.op==='remove'?'Deletes the animation for this placement. The layer stays in your scene.':'Replaces this layer’s motion track. Playback stays off until you press Play in Scenes.');
   if(t.direction)note(t.direction.d.owner?'Changes the open character draft. No render or playback.':'Opens this shot as a revised draft. The existing render stays in the scene.');
   const groups={objects:'objects',actors:'additional characters',keys:'pose keys',face:'expressions',reach:'arm targets',track:'camera targets',sequence:'motion clips'};
   const names={ink:'Text color',fill:'Fill',at:'Position',dx:'Move across',dy:'Move down',name:'Name',id:'Shot',value:'Value',text:'Text',subtitle:'Subtitle',color:'Color',background:'Background',size:'Type size',clip:'Clip',fps:'Frame rate',child:'Nested scene',base:'Base',exr:'OpenEXR passes',depth:'Depth pass',blur:'Motion blur',transparent:'Alpha channel'};
   const list=(target,a)=>{
     for(const [key,v] of Object.entries(a)){
       if(['op','scene','layer','template','revision'].includes(key))continue;
       if(groups[key]&&Array.isArray(v)){
         const sub=details(v.length+' '+groups[key]);
         for(const obj of v){
           const row=node('div','mcp-object');
           for(const [f,value] of Object.entries(obj)){
             if(f==='poses'&&Array.isArray(value)){
               row.append(poseList(value));
             }else if(groups[f]&&Array.isArray(value)){
               list(row,{[f]:value});
             }else if(f==='gesture'){
               for(const [k,v] of Object.entries(value))row.append(line('Gesture '+k,v,v));
             }else if(f==='asset')row.append(line('Shared model',modelGrants.get(value)?.title||'Unavailable'));
             else row.append(line(f,Array.isArray(value)?value.join(' / '):value,value));
           }
           sub.append(row);
         }
         target.append(sub);continue;
       }
       const caption=names[key]||key[0].toUpperCase()+key.slice(1).replace(/[A-Z]/g,c=>' '+c.toLowerCase());
       target.append(line(caption,key==='child'?scene(v)?.name||v:pretty(key,v),v));
     }
   };
   const changes=node('div','mcp-diff');
   if(t.modelEdit){
     modelSummary(t,changes);
   }else if(t.camera){
     changes.append(line('Timeline','Camera '+t.camera.index),line('Cut at',safeNumber(t.args.at)+' s'));
     note('Changes the picture in this edit. Program and live cameras stay unchanged.');
   }else if(t.asset){
     const a=t.asset,name=trim(editorDesk.assetLabel?.(a.id)||'',90);
     const kind={video:'Video',image:'Image',audio:'Audio'}[a.kind];
     changes.append(line('Media',name||kind),line('Type',kind),
       line('Place at',safeNumber(t.args.at)+' s'));
     if(a.duration>0)changes.append(line('Duration',safeNumber(a.duration)+' s'));
     if(a.width>0&&a.height>0)changes.append(line('Frame',a.width+' × '+a.height));
   }else if(t.direction){
     const {d,before,after}=t.direction;
     const summary=c=>motionScore.names[c.action]+' · '+c.start+'–'+c.end+'f';
     const values=c=>{
      const o={};
      for(const k of moveFields)if(!['action','start','end'].includes(k)&&Object.hasOwn(c,k))o[k]=c[k];
      if(c.gesture)for(const k of gestureFields)if(Object.hasOwn(c.gesture,k))o['Gesture '+k]=c.gesture[k];
      return o;
     };
     changes.append(line('Character',trim(d.value.name||'Character')),line('Timing',d.value.seconds+'s · '+d.value.fps+' fps'));
     if(before)changes.append(line('Now',summary(before)));
     if(after)changes.append(line(before?'New':'Insert',summary(after)));
     const old=before?values(before):{},update=after?values(after):{};
     const display=v=>Array.isArray(v)?v.join(' / '):v===undefined?'—':String(v);
     for(const k of new Set([...Object.keys(old),...Object.keys(update)])){
      const left=display(old[k]),right=display(update[k]);
      if(left===right)continue;
      const title=k[0].toUpperCase()+k.slice(1);
      changes.append(line(title,after&&before?left+' → '+right:after?right:left));
     }
   }else if(t.name==='studio_compose'){
     for(const a of t.args.layers){
       const row=node('section','mcp-design');
       const thumb=node('span','mcp-sample');
       // A swatch of the requested choices, never loaded media or HTML.
       if(a.text||a.template==='plain'){
         thumb.textContent='Aa';
         if(a.fill)thumb.style.backgroundColor=a.fill;
         if(a.ink||a.fill)thumb.style.color=a.ink||studioActions.contrast(a.fill);
         if(a.font)thumb.style.fontFamily=a.font;
         if(a.weight)thumb.style.fontWeight=String(a.weight);
       }else thumb.append(icon(a.template==='chat'?'ai':a.template==='timer'?'clock':'layers'));
       const text=node('div','mcp-excerpt');
       const name=kinds[a.template],primary=a.text||name;
       const lines=[];
       if(a.text)lines.push(name);
       if(a.width&&a.height)lines.push(a.width+' × '+a.height);
       if(a.at)lines.push(a.at);
       if(a.x!=null||a.y!=null)lines.push([a.x!=null?'X '+a.x:'',a.y!=null?'Y '+a.y:''].filter(Boolean).join('  '));
       if(a.messages)lines.push(a.messages+' messages');
       text.append(node('h4','',primary));
       if(a.subtitle)text.append(node('span','',a.subtitle));
       if(lines.length)text.append(node('p','mcp-note',lines.join(' · ')));
       row.append(thumb,text);changes.append(row);
     }
     const values=details('All layer settings');
     for(const a of t.args.layers){
       const group=node('section','mcp-group');
       group.append(node('h4','',kinds[a.template]));list(group,a);values.append(group);
     }
     changes.append(values);
   }else if(t.name==='studio_shot'&&['render','draft'].includes(t.args.op)){
     const a=t.args,row=node('section','mcp-design');
     const thumb=node('span','mcp-sample'),text=node('div','mcp-excerpt');
     thumb.append(icon('cube'));
     text.append(node('h4','',a.name||({rig3d:'3D character',rig2d:'2D character',objects:'Object scene',type:'Type',orbit:'Orbit',simulation:'Simulation'})[a.subject]||'3D character'));
     const w=a.width||960;
     text.append(node('p','mcp-note',[w+' × '+w*9/16,(a.fps||24)+' fps',(a.seconds||3)+'s',a.quality==='high'?'High quality':'Preview'].join(' · ')));
     if(a.objects?.length)text.append(node('span','',a.objects.map(v=>v.name||v.shape).join(', ')));
     if(a.actors?.length)text.append(node('span','','Cast · '+a.actors.map(v=>v.name||v.id).join(', ')));
     if(a.sequence)text.append(node('span','',a.sequence.map(v=>v.action).join(' → ')));
     row.append(thumb,text);changes.append(row);
     const values=details('Shot settings');list(values,a);changes.append(values);
   }else{
     const a=t.args,previous=t.item?.source.settings||{};
     if(a.text&&previous.title)changes.append(line('Previous text',trim(previous.title)));
     list(changes,a);
   }
   if(changes.childElementCount)block.append(changes);
   const buttons=node('div','mcp-actions');
   const no=act('Decline','Decline edit',null,()=>reject(t,'declined'));
   const yes=act(busy?'Applying…':'Allow once','Allow this edit once','ok',()=>process(t,true),'commit');
   no.disabled=yes.disabled=busy;buttons.append(no,yes);block.append(buttons);
   return block;
 }

 function configuration(){
   const box=details('Set up Codex or another app',setupOpen);
   box.ontoggle=()=>{if(box.isConnected)setupOpen=box.open;};
   box.append(node('p','mcp-note','Add Studio to your client’s MCP settings and reload the client. Start a session here, then ask the client to connect to Studio.'));
   const row=node('div','mcp-copy');
   const configText=k=>k==='codex'?'[mcp_servers.logiccut_studio]\ncommand = '+JSON.stringify(config.command)+'\nargs = ["--studio-mcp"]\ntool_timeout_sec = 75':
    JSON.stringify({mcpServers:{logiccut_studio:{command:config.command,args:config.args}}},null,2);
   async function copy(type){
     const content=configText(type);
     try{await navigator.clipboard.writeText(content);toast(type==='codex'?'Copied Codex settings.':'Copied MCP settings.');}
     catch{
       preview=type;setupOpen=true;render();
       const input=body?.querySelector('textarea');input?.focus();input?.select();
     }
   }
   row.append(act('Codex','Copy Codex settings','copy',()=>copy('codex')),act('Other clients','Copy MCP settings','copy',()=>copy('other')));
   box.append(row);
   if(preview){
     const text=node('textarea');text.value=configText(preview);text.readOnly=true;
     text.setAttribute('aria-label','Local client configuration');box.append(text);
   }
   box.append(node('p','mcp-note','The configuration contains the path to this app. It grants no access on its own.'));
   return box;
 }
 function setup(){
    const controls=node('section','mcp-form');
    const help=node('p','mcp-note',modeHelp[mode]);help.id='mcpModeHint';
    const access=roomTools.select('Access',Object.entries(modeNames),mode,key=>{mode=key;help.textContent=modeHelp[key];});
    access.setAttribute('aria-describedby',help.id);
    const time=roomTools.select('Session length',[['5','5 minutes'],['15','15 minutes'],['30','30 minutes'],['60','1 hour']],minutes,key=>{minutes=Number(key);});
    const share=roomTools.flag(labels,v=>{labels=v;});
    controls.append(roomTools.field('Access',access),help,roomTools.field('Session length',time),
      roomTools.field('Share scene names and titles',share,'Your client may send shared text to its AI provider.'));
    body.append(controls);
    if(within)return;
    const startButton=act(started?'Starting…':'Start session','Start local session','bridge',start,'commit mcp-start');
    startButton.disabled=started;
    body.append(startButton);
 }
 function identity(){
   const row=node('div','mcp-identity');
   const mark=node('span','mcp-logo');mark.append(icon('bridge'));
   const stack=node('div','mcp-name');
   stack.append(node('h3','',session?.client||'Local AI access'));
   const sub=node('div','mcp-sub');
   const stateLabel=session?{waiting:'Waiting for a client',approval:'Check the code',connected:'Connected'}[session.status]:'MCP · Off';
   sub.append(node('span','mcp-dot'),node('span','',stateLabel));
   if(session)sub.append(node('span','','·'),node('span','mcp-until'));
   stack.append(sub);row.append(mark,stack);
   if(session&&!within)row.append(act('Disconnect','Disconnect connected app',null,()=>disconnect(),'mcp-stop'));
   return row;
 }
 function sessionView(){
   const {status}=session;
   const note=text=>body.append(node('p','mcp-note',text));
   if(status==='waiting'){
      note(within?'Now ask the app to connect to Studio. You’ll see the same code here and in the app.':'Ask your AI client to run studio_connect. You’ll see a matching code here and in the client.');
   }else if(status==='approval'){
      const block=node('section','mcp-pair');
      block.append(node('p','mcp-note','The app name is self-reported. Check both codes before granting access.'));
      const code=node('div','mcp-code',session.pairingCode);
      code.setAttribute('aria-label','Pairing code '+String(session.pairingCode).split('').join(' '));
      const row=node('div','mcp-actions');
      row.append(act('Decline','Decline connection',null,()=>disconnect()),act('Codes match','Approve connection','ok',approve,'commit'));
      block.append(code,row);body.append(block);
   }else if(pending?.review)body.append(proposal(pending));
   if(status==='connected'&&pending?.review)return;
   const perms=node('div','mcp-grant');
   perms.append(line('Access',modeNames[session.mode]),line('Scene names and titles',session.labels?'Shared':'Private'));
   body.append(perms);
   if(status!=='connected'){
     note(modeHelp[session.mode]);
   }else if(!pending?.review){
     modelList();
     const feed=node('section','mcp-history');
     const title=ribbon('Recent activity');
     if(canUndo()){
       const undo=act('Undo','Undo last connected edit','undo',localUndo);
       undo.disabled=editing||!!pending;title.append(undo);
     }
     feed.append(title);
     if(!history.length)feed.append(node('p','mcp-note','Edits and layout requests will appear here for this session.'));
     const earlier=history.length>4?details('Earlier activity · '+(history.length-4),historyOpen):null;
     if(earlier)earlier.ontoggle=()=>{if(earlier.isConnected){historyOpen=earlier.open;position();}};
     for(const [index,h] of history.entries()){
       const row=node('div','mcp-entry');
       const dot=icon(toolIcons[h.name]);row.append(dot,node('span','',h.title+(h.n>1?' ×'+h.n:'')),node('small',h.tone,h.status),
         node('time','',h.time.toLocaleTimeString([],{hour:'2-digit',minute:'2-digit',hour12:false})));
       (index<4?feed:earlier).append(row);
     }
     if(earlier)feed.append(earlier);
     body.append(feed);
   }
 }
 function renderInline(){
   const editing=panels.current()==='shot'||(!panels.current()&&typeof animationDesk!=='undefined'&&animationDesk.active());
   const active=!!pending?.review&&editing&&!body?.isConnected&&
     (pending.name!=='studio_direct'||pending.direction);
   if(!active){inlineReview?.remove();inlineReview=null;return;}
   if(!inlineReview){
     const host=node('aside','mcp-app mcp-inline');host.id='mcpMotionReview';
     host.setAttribute('aria-label','Connected apps review');
     host.onkeydown=e=>{
       e.stopPropagation();
       if(e.key==='Escape'&&!busy&&pending){e.preventDefault();guarded(()=>reject(pending,'declined'))();}
     };
     document.body.append(host);inlineReview=host;
   }
   const head=node('div','mcp-inline-title');head.append(icon('bridge'),node('strong','','Connected apps'));
   const revoke=act('Disconnect','Disconnect connected app',null,()=>disconnect(),'quiet');
   revoke.disabled=busy;head.append(node('span','spacer'),revoke);
   inlineReview.replaceChildren(head,proposal(pending));tick();
 }
 function render(){
   const waiting=session?.status==='approval'||!!pending?.review;
   if(marker){
     marker.classList.toggle('needs-action',waiting);
     marker.querySelector('span').textContent=waiting?'Review request':'Connected apps';
     marker.title=waiting?'Review request from connected app':'Manage access · '+modeNames[session.mode];
   }
   renderInline();
   within?.changed();
   if(!body?.isConnected)return;
   const previous=body.contains(document.activeElement)?document.activeElement.getAttribute('aria-label'):null;
   body.replaceChildren();body.dataset.status=session?.status||'off';
   if(session||!within)body.append(identity());
   if(session)sessionView();else setup();
   if(!session||session.status==='waiting')body.append(configuration());
   const footer=node('div','mcp-foot');
   const caption=pending?.review?'One approval applies only to this change.':'Audio, video, files and stream keys stay private. Edits pause while an output is active.';
   footer.append(icon('lock'),node('span','',caption));
   body.append(footer);
   if(previous)[...body.querySelectorAll('[aria-label]')].find(el=>el.getAttribute('aria-label')===previous)?.focus({preventScroll:true});
   tick();position();
 }
 function position(){
   if(!body?.isConnected||!$('utility').contains(body))return;
   const host=$('utility'),r=host.getBoundingClientRect();
   if(!manual){
     host.style.left=Math.max(6,innerWidth-r.width-22)+'px';
     host.style.top=Math.max(6,Math.min(84,innerHeight-r.height-14))+'px';
   }
   else if(r.bottom>innerHeight-6||r.y<6)host.style.top=Math.max(6,Math.min(r.y,innerHeight-r.height-6))+'px';
 }
 function show(){
   if(body?.isConnected){render();return;}
   const panel=node('div','mcp-app');panel.id='mcpApp';manual=false;
   const drag=e=>{if(!e.target.closest('button'))manual=true;};
   const resize=()=>requestAnimationFrame(position);
   const restore=()=>{manual=false;resize();};
   const header=$('panelHeader');
   panels.utility('mcp','Connected apps',panel,{},()=>{
     window.removeEventListener('resize',resize);header.removeEventListener('pointerdown',drag);header.removeEventListener('dblclick',restore);
     body=null;
   });
   window.addEventListener('resize',resize);header.addEventListener('pointerdown',drag);header.addEventListener('dblclick',restore);
   body=panel;render();
 }
 async function open(){
   if(!native||panels.mode){toast('Use Connected apps in the desktop Studio window.');return;}
   if(inlineReview?.isConnected){inlineReview.querySelector('.mcp-actions button')?.focus();return;}
   await load();
   if(!settingsPage.isOpen())return show();
   // Settings covers the panel, so it is shown there.
   if(!within||!body?.isConnected)return settingsPage.open('accounts','apps');
   body.scrollIntoView({block:'center'});body.querySelector('button:not(:disabled)')?.focus({preventScroll:true});
 }
 async function load(){
   await listen();config=await call('info');
   if(config.session){
      const previous=conn();update(config.session);
      if(!previous&&session.request)await receive({kind:'request',session:conn(),request:session.request});
   }else if(session)reset();
 }
 // The same view inside a row of Settings, "Accounts". The switch of that row starts and ends the
 // session, so the view has no buttons for it. `changed` runs whenever the connection changes.
 async function mount(host,changed){
   const mine=within={changed};
   try{await load();}catch(e){if(within===mine)within=null;throw e;}
   if(within!==mine)return {unmount(){}};
   if(panels.current()==='mcp')panels.hide(false);
   const panel=node('div','mcp-app');panel.id='mcpApp';host.append(panel);body=panel;render();
   return {unmount(){if(within===mine)within=null;if(body===panel)body=null;panel.remove();}};
 }
 // What the switch shows: '' while nothing may connect.
 const now=()=>session?{status:session.status,client:session.client||''}:{status:'',client:''};
 const turn=on=>on?start():disconnect();
 return {open,mount,now,turn,projectChanged};
})();
