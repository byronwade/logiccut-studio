'use strict';

// Movie decisions live on integer record frames. Source time is kept in seconds
// so a cut never changes the underlying file when the project rate changes.
const movieModel=(()=>{
 const FORM='logiccut.movie/1',LIMIT=86400;
 const rates=['24000/1001','24','25','30000/1001','30','48','50','60000/1001','60','100','120'];
 const roles={picture:'Picture',title:'Graphics',dialogue:'Dialogue',music:'Music',sound:'Sound'};
 const kinds=['image','video','audio','title','caption','solid'];
 const visKinds=['image','video','title','caption','solid'];
 const safe=s=>typeof s==='string'&&/^[\w-]{1,96}$/.test(s);
 const clean=(v,max=120)=>String(v??'').replace(/[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f]/g,'').slice(0,max);
 const clamp=(n,min,max)=>Math.max(min,Math.min(max,n));
 const uid=()=>globalThis.crypto.randomUUID().replaceAll('-','').slice(0,16);
 const copy=obj=>structuredClone(obj);
 const end=c=>c.at+c.n;
 const sourceLength=(c,fps)=>c.n*(c.speed??1)/fps;
 // A cut ends between presentation frames. At 8× speed even half a frame
 // can cover more than 150 ms of source. The last frame must still begin
 // inside the original. Retain the existing 50 ms container tolerance.
 function fitsMedia(c,a,fps){
  const first=c.src??0,step=(c.speed??1)/fps;
  return finite(first,0,LIMIT)&&first<a.duration&&
    (first+c.n*step<=a.duration+.05||first+(c.n-1)*step<a.duration-1e-9);
 }
 const sourceAt=(c,frame,fps)=>Math.max(0,(c.src||0)+(c.reverse?end(c)-1-frame:frame-c.at)*(c.speed??1)/fps);
 const rate=v=>{const [a,b]=String(v).split('/');return Number(a)/Number(b||1);};
 // Chromium can round an exact video-frame boundary down by one
 // microsecond. During scrubbing use a point inside the same sample
 // as the offline CFR renderer. Playback and audio keep source time.
 function previewTime(a,when){
  if(!a?.fps||!a.nativeRate)return when;
  const fps=rate(a.fps);
  if(!finite(fps,1,240)||fps!==rate(a.nativeRate))return when;
  return (Math.floor(when*fps+.00001)+.25)/fps;
 }
 const nearest=r=>rates.reduce((a,b)=>Math.abs(rate(a)-rate(r))<=Math.abs(rate(b)-rate(r))?a:b,'30');
 const toSeconds=(frame,fps)=>Math.round(frame/fps*1e6)/1e6;
 const frames=(seconds,fps)=>Math.round(seconds*fps);
 const finite=(v,min,max)=>Number.isFinite(v)&&min<=v&&v<=max;
 const integer=(v,min,max)=>Number.isInteger(v)&&finite(v,min,max);
 const require=(ok,msg)=>{if(!ok)throw Error(msg);};
 const get=(list,id)=>list.find(item=>item.id===id);
 const pair=(v,number=2)=>String(v).padStart(number,'0');
 // Keep machine-generated media IDs in the file details, outside the editing surface.
 const takeFile=/^(?:take-)?[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}\.(?:mkv|mp4|mov|m4v|ts|webm|ogg|wav|flac|m4a)$/i;
 function takeName(name,modified,index=1){
  const file=clean(name,260).split(/[\\/]/).pop();
  if(!takeFile.test(file))return file;
  let t=Number(modified);
  if(t>=1e17)t/=1e6;
  else if(t>0&&t<1e11)t*=1000;
  if(!finite(t,1,8640000000000000))return 'Take '+pair(index);
  const date=new Date(t);
  const day=date.toLocaleDateString(undefined,{month:'short',day:'numeric'});
  const time=[date.getHours(),date.getMinutes(),date.getSeconds()].map(v=>pair(v)).join(':');
  return 'Take · '+day+' · '+time;
 }
 // In a narrow list of takes from one day, the time is what tells them apart.
 const takeLabel=name=>String(name).replace(/^Take · (.{1,24}) · (\d\d:\d\d:\d\d)$/,'$2 · $1');
 // A label Studio made can follow a relinked file. A name someone typed stays.
 function ownName(a){
  const file=clean(a.path||'',4096).split(/[\\/]/).pop();
  if(!a.name||a.name===file)return false;
  return !takeFile.test(file)||!(/^Take · .{1,24} · \d\d:\d\d:\d\d$/.test(a.name)||!a.modified&&/^Take \d{2,}$/.test(a.name));
 }
 // Timeline-only shortcuts can share keys with other rooms. Commands
 // that can affect a live output always take priority, even when remapped.
 const shortcuts=[
  ['play','Space','Play or pause','Playback'],['reverse','J','Play backward'],['pause','K','Pause'],['forward','L','Play forward'],
  ['previous','ArrowLeft','Previous frame'],['next','ArrowRight','Next frame'],
  ['back','Shift+ArrowLeft','Back one second'],['ahead','Shift+ArrowRight','Forward one second'],
  ['start','Home','Go to start'],['end','End','Go to end'],
  ['in','I','Mark start','Selection'],['out','O','Mark end'],['clear','Alt+X','Clear range'],['marker','M','Add marker'],
  ['pointer','V','Pointer','Editing'],['blade','B','Blade'],['split','S','Split at playhead'],['title','T','Add title'],
  ['duplicate','Ctrl+D','Duplicate clip'],['link','Ctrl+G','Link clips'],['unlink','Ctrl+Shift+G','Unlink clips'],
  ['fit','Shift+F','Fit timeline'],['snap','N','Toggle snapping'],['guide','G','Toggle thirds'],
  ['media','Ctrl+I','Add media or project','Tools'],['angles','Ctrl+B','Camera angles'],['mix','Ctrl+Shift+M','Movie mixer'],
  ['proof','Shift+P','Check output frame'],['preview','Ctrl+P','Render preview'],['export','Ctrl+Shift+E','Review export'],
  // Last, so a key someone already chose for another action keeps working.
  ['compare','C','Compare with program']
 ];
 const fixedKeys={
  'Ctrl+Z':'undo','Ctrl+Shift+Z':'redo','Ctrl+Y':'redo','Ctrl+C':'copy','Ctrl+V':'paste',
  Enter:'properties',Delete:'remove',Backspace:'remove','Shift+Delete':'ripple','Shift+Backspace':'ripple',
  '=':'larger','+':'larger','-':'smaller'
 };
 function chord(value){
  if(typeof value!=='string'||value.length>45)return '';
  const source=value.replace('Meta+','Ctrl+');
  if(source==='+'||source==='Shift++')return '+';
  const parts=source.split('+'),key=parts.pop();
  if(!key||parts.some(v=>!['Ctrl','Shift','Alt'].includes(v)))return '';
  return [...['Ctrl','Alt','Shift'].filter(v=>parts.includes(v)),key.length===1?key.toUpperCase():key].join('+');
 }
 const assignable=k=>/^(?:Ctrl\+)?(?:Alt\+)?(?:Shift\+)?(?:[A-Z0-9]|F(?:[1-9]|1[0-9]|2[0-4])|Arrow(?:Up|Down|Left|Right)|PageUp|PageDown|Home|End|Insert|Space|[\[\],.\/\\;\-=])$/.test(k)&&!/^[1-9]$/.test(k);
 function keyMap(custom={},global={}){
  const occupied=new Map(),byAction=new Map(),bindings=new Map();
  for(const [action,raw] of Object.entries(global||{})){
   if(action==='transition'||action.startsWith('scene_'))continue;
   const key=chord(raw);
   if(key)occupied.set(key,{global:action});
  }
  for(const [key,id] of Object.entries(fixedKeys))if(!occupied.has(key)){
   occupied.set(key,{id,name:'a standard editing command'});bindings.set(key,id);
  }
  for(const [id,base,name,group] of shortcuts){
   const key=chord(custom?.[id]),binding=assignable(key)?key:base;
   const conflict=occupied.get(binding);
   const row={id,name,group,base,binding,conflict};
   byAction.set(id,row);
   if(!conflict){occupied.set(binding,{id,name});bindings.set(binding,id);}
  }
  return {occupied,byAction,bindings};
 }
 function keyOverride(custom,global,id,value){
  const map=keyMap(custom,global),item=map.byAction.get(id),binding=chord(value);
  require(item,'Select a timeline command.');
  require(assignable(binding),'Choose a letter, arrow, function key or shortcut. Number keys 1–9 switch cameras.');
  const taken=map.occupied.get(binding);
  if(taken&&taken.id!==id)return {taken};
  const next={...custom};
  if(binding===item.base)delete next[id];else next[id]=binding;
  return {next};
 }
 function timecode(frame,fps){
  const tc=Math.round(fps),whole=Math.floor(Math.max(0,frame)),sec=Math.floor(whole/tc);
  return [pair(Math.floor(sec/3600)),pair(Math.floor(sec/60)%60),pair(sec%60),pair(whole%tc,tc>100?3:2)].join(':');
 }
 function parse(code,fps){
  const s=String(code).trim();
  if(/^\d+(?:\.\d+)?$/.test(s))return frames(Number(s),fps);
  if(/^\d+f$/.test(s))return Number(s.slice(0,-1));
  const parts=s.split(':');
  if(![2,3,4].includes(parts.length)||!parts.every(v=>/^\d{1,3}$/.test(v)))return NaN;
  const frame=parts.length===4?Number(parts.pop()):0;
  if(frame>=Math.round(fps)||parts.slice(1).some(x=>Number(x)>=60))return NaN;
  const sec=parts.reduce((v,n)=>v*60+Number(n),0);
  return s.split(':').length===4?Math.round(fps)*sec+frame:frames(sec,fps);
 }
 function track(role='picture',name){
  require(Object.hasOwn(roles,role),'Choose a track type.');
  return {id:uid(),name:clean(name||roles[role]),role,mute:false,hidden:false,locked:false,solo:false,gain:0,pan:0};
 }
 function fresh(name='Untitled movie',width=1920,height=1080,frameRate='30'){
  return {format:FORM,title:clean(name),width,height,rate:String(frameRate),background:'#000000',assets:[],
    tracks:[track('picture'),track('title'),track('dialogue'),track('music')],clips:[],markers:[],duck:false,limiter:true,master:0};
 }
 function duration(data){return data.clips.reduce((n,c)=>Math.max(n,end(c)),0);}
 function titleClip(data,track,at,text='Title',kind='title',seconds=4){
  const w=data.width,h=data.height,caption=kind==='caption',solid=kind==='solid',height=Math.round(h*(solid?1:caption?.135:.26));
  return {id:uid(),kind,track,at,n:Math.max(1,frames(seconds,rate(data.rate))),text:clean(text,4096),color:solid?'#23262A':'#FFFFFF',
   size:Math.max(4,Math.round(h*(caption?.043:.086))),font:caption?'Sans':'Bold',align:'center',
   background:'#000000',backgroundOpacity:caption?.72:0,x:solid?0:Math.round(w*.06),y:solid?0:Math.round(h*(caption?.80:.37)),w:solid?w:Math.round(w*.88),h:height};
 }
 function assetClip(data,asset,track,at=0,src=0,seconds){
  const fps=rate(data.rate),d=asset.kind==='image'?5:asset.duration-src;
  return {id:uid(),track,asset:asset.id,kind:asset.kind,at,n:Math.max(1,Math.round((seconds??d)*fps)),src,
   x:0,y:0,w:data.width,h:data.height,fit:'contain',speed:1,audioTrack:0};
 }
 function checkObject(obj,depth=0){
  if(obj&&typeof obj==='object'){
   require(depth<=12,'This movie is nested too deeply.');
   for(const [name,v] of Object.entries(obj)){
    require(!['__proto__','prototype','constructor'].includes(name),'Unsupported movie field.');
    checkObject(v,depth+1);
   }
  }
 }
 function validate(data,strict=false){
  if(strict)checkObject(data);
  require(data.format===FORM,'Open a supported Studio edit.');
  require(rates.includes(data.rate),'Choose a listed frame rate.');
  require(integer(data.width,16,8192)&&integer(data.height,16,8192)&&!(data.width%2||data.height%2)&&data.width*data.height<=8192*4320,'Use even dimensions up to 8K.');
  require(Array.isArray(data.tracks)&&data.tracks.length&&data.tracks.length<=128,'A movie has 1 to 128 tracks.');
  require(Array.isArray(data.clips)&&data.clips.length<=20000,'Split this movie into sequences under 20,000 clips.');
  require(Array.isArray(data.assets)&&data.assets.length<=4096,'Keep up to 4,096 media files in a movie.');
  const fps=rate(data.rate),max=Math.floor(fps*LIMIT),ids=new Set(),tracks=new Set(),assets=new Map();
  const unique=x=>{require(safe(x.id)&&!ids.has(x.id),'Each track, source and clip needs a unique reference.');ids.add(x.id);};
  for(const t of data.tracks){
   unique(t);tracks.add(t.id);
   require(Object.hasOwn(roles,t.role),'Choose a track type.');
  }
  for(const asset of data.assets){
   unique(asset);assets.set(asset.id,asset);
   require(['image','video','audio'].includes(asset.kind)&&finite(asset.duration,.0001,LIMIT),'Some media information is missing.');
  }
  for(const c of data.clips){
   unique(c);
   require(kinds.includes(c.kind)&&tracks.has(c.track),'Reconnect this clip to a track.');
   require(integer(c.at,0,max)&&integer(c.n,1,max-c.at),'A clip must stay inside the timeline and contain a frame.');
   require(c.speed==null||c.speed===0||finite(c.speed,.1,8),'Choose a speed between 0.1 and 8.');
   if(['audio','video','image'].includes(c.kind)){
    const a=assets.get(c.asset);
    require(a,'Reconnect this clip to its source.');
    require(c.kind===a.kind||c.kind==='audio'&&a.audio?.length,'Choose matching media.');
    if(measured(a)&&c.kind!=='image'){
     require(fitsMedia(c,a,fps),
       'That trim goes beyond the source. Shorten the clip or move its source point.');
    }
   }
   if(c.keys)for(const [name,list] of Object.entries(c.keys)){
    require(['x','y','gain'].includes(name)&&Array.isArray(list)&&list.length<=128,'Choose up to 128 motion or sound keys per control.');
    let prior=-1;
    for(const key of list){
     require(integer(key.frame,prior+1,max)&&finite(key.value,name==='gain'?-60:-32768,name==='gain'?18:32768)&&
      finite(key.in??0,0,4)&&finite(key.out??0,0,4),'Check each keyframe position, value and curve.');prior=key.frame;
    }
   }
   for(const k of ['fadeIn','fadeOut','audioIn','audioOut','slideIn'])require(c[k]==null||integer(c[k],0,c.n),'Shorten that fade.');
   if(c.fx)for(const [name,handle] of Object.entries(c.fx))require(
    ['fadeIn','audioIn','slideIn','fadeOut','audioOut'].includes(name)&&integer(handle.length,1,max)&&integer(handle.offset,0,handle.length-1),
    'Check this transition.');
   if(c.kind==='title'||c.kind==='caption')require(clean(c.text,4096).trim(),'Type a title or remove its clip.');
   require(finite(c.gain??0,-60,18)&&finite(c.pan??0,-1,1),'Keep gain between −60 and +18 dB and pan within the track.');
  }
  validateAngles(data);validateNests(data,ids,max);
  return data;
 }
 function sample(c,k,local){
  const points=c.keys?.[k],base=c[k]??0;
  if(!points?.length)return base;
  if(local<=points[0].frame)return points[0].value;
  const i=points.findIndex(p=>p.frame>local);
  if(i<1)return points.at(-1).value;
  const a=points[i-1],b=points[i],t=(local-a.frame)/(b.frame-a.frame);
  if(a.ease==='hold')return a.value;
  const m=a.out||0,n=b.in||0;
  const v=['smooth','custom'].includes(a.ease)?t*(m+t*(3-2*m-n+t*(m+n-2))):t;
  return a.value+v*(b.value-a.value);
 }
 function fit(c,a){
  const x=c.x||0,y=c.y||0,w=c.w,h=c.h;
  if(!a||c.fit==='stretch'||!a.width||!a.height)return {x,y,w,h};
  const crop=c.crop||{},width=a.width-(crop.left||0)-(crop.right||0),height=a.height-(crop.top||0)-(crop.bottom||0);
  const s=(c.fit==='fill'?Math.max:Math.min)(w/width,h/height);
  return {x:x+(w-width*s)/2,y:y+(h-height*s)/2,w:width*s,h:height*s};
 }
 // Handle trims retain the original ramp and its progress. Splitting a fade
 // does not start a second fade at the edit point.
 function ramp(c,key){
  const actual=c[key]==null?{audioIn:'fadeIn',audioOut:'fadeOut'}[key]||key:key;
  return c.fx?.[actual]||{length:c[actual]||0,offset:0};
 }
 function amount(c,key,local){
  const {length,offset}=ramp(c,key);
  if(!length)return 1;
  return clamp(((key.endsWith('Out')?c.n-local:local)+offset)/length,0,1);
 }
 function previewGain(c,track,local){
  return Math.pow(10,(sample(c,'gain',local)+(track.gain||0))/20)*amount(c,'audioIn',local)*amount(c,'audioOut',local);
 }
 function voicePeak(sample,channels){
  // A mono source contributes to both channels with constant-power pan.
  return Math.pow(10,(sample/255-1)*72/20)*(channels===1?Math.SQRT1_2:1);
 }
 function duckGain(previous,level,step){
  // Offline output uses the full sample stream as its sidechain. During
  // playback a compact peak envelope gives an inexpensive listening estimate.
  const target=level>.04?Math.pow(.04/level,.875):1;
  return target+(previous-target)*Math.exp(-step/(target<previous?.018:.42));
 }
 function pauseRegions(c,scan,fps,threshold=-42,minimum=.8,hold=.2,boost=0){
  const speed=c.speed??1,bin=scan.bin,peaks=scan.peaks,quiet=[];
  require(speed>0&&!c.reverse&&Number.isFinite(bin)&&bin>0&&Array.isArray(peaks),'Analyze a forward-playing sound clip.');
  require(finite(threshold,-65,-12)&&finite(minimum,.2,30)&&finite(hold,0,3),'Check the threshold, length and margin.');
  const start=scan.start,stop=start+scan.duration,toFrame=sec=>c.at+frames((sec-(c.src||0))/speed,fps);
  let first=null;
  for(let i=0;i<=peaks.length;i++){
   const at=Math.min(stop,start+bin*i),local=clamp((at-(c.src||0))*fps/speed,0,c.n-1);
   const gain=Math.max(0,sample(c,'gain',local)+boost);
   if(i<peaks.length&&at<stop&&peaks[i]/255*72-72+gain<=threshold){
    if(first==null)first=at;
   }else if(first!=null){
    // Leave the head and tail untouched. A quiet lead-in or reverb tail
    // without a second audible edge is never classified as a pause.
    if(first>start&&i<peaks.length&&at<stop&&(at-first)/speed>=minimum){
     const lo=toFrame(first+hold*speed),hi=toFrame(at-hold*speed);
     if(hi>lo&&lo>c.at&&hi<end(c))quiet.push({lo,hi});
    }
    first=null;
   }
   if(quiet.length>=300)break;
  }
  return quiet;
 }
 function cropCurve(c,name,diff,length){
  const keys=c.keys[name],last=diff+length-1;
  if(!keys.length)return [];
  const list=keys.filter(p=>p.frame>=diff&&p.frame<=last).map(p=>({...p}));
  if(diff>0&&list[0]?.frame!==diff)list.unshift({frame:diff,value:sample(c,name,diff)});
  if(last<c.n-1&&list.at(-1)?.frame!==last)list.push({frame:last,value:sample(c,name,last)});
  for(let i=0;i+1<list.length;i++){
   const a=list[i],b=list[i+1],hi=keys.findIndex(k=>k.frame>a.frame);
   if(hi<1)continue;
   const p=keys[hi-1],q=keys[hi];
   if(a.frame===p.frame&&b.frame===q.frame)continue;
   a.ease=p.ease||'linear';
   if(!['smooth','custom'].includes(a.ease)||b.value===a.value)continue;
   // Trim a cubic Hermite segment analytically, without baking it to samples.
   const m=p.out||0,n=q.in||0,span=q.frame-p.frame;
   const scaled=(b.frame-a.frame)/span*((q.value-p.value)/(b.value-a.value));
   const derivative=x=>{
    const u=(x-p.frame)/span;
    return clamp((m+u*(2*(3-2*m-n)+u*3*(m+n-2)))*scaled,0,4);
   };
   a.out=derivative(a.frame);b.in=derivative(b.frame);a.ease='custom';
  }
  return list.map(k=>({...k,frame:k.frame-diff}));
 }
 function geometry(data,c,frame){
  const local=frame-c.at,slide=data.width*(1-amount(c,'slideIn',local))**2;
  return {x:sample(c,'x',local)+slide,y:sample(c,'y',local),w:c.w||data.width,h:c.h||data.height,
   opacity:(c.opacity??1)*amount(c,'fadeIn',local)*amount(c,'fadeOut',local),
   rotation:c.rotation||0};
 }
 function trimClip(c,start,finish,fps){
  require(finish>start,'Leave at least one frame.');
  const diff=start-c.at,last=finish-end(c),n=finish-start;
  const out={...c,at:start,n};
  if(['video','audio'].includes(c.kind)){
   const offset=(c.reverse?-last:diff)*(c.speed??1)/fps;
   const amount=(c.src||0)+offset;
   require(amount>=-.00001,'This trim starts before the source.');
   out.src=Math.max(0,amount);
  }
  if(c.keys)out.keys=Object.fromEntries(Object.keys(c.keys).map(k=>[k,cropCurve(c,k,diff,n)]));
  out.fx={};
  for(const k of ['fadeIn','audioIn','slideIn','fadeOut','audioOut']){
   if(c[k]==null)continue;
   const old=ramp(c,k),offset=clamp(old.offset+(k.endsWith('Out')?-last:diff),0,old.length);
   out[k]=clamp(old.length-offset,0,n);
   if(out[k]&&(old.length>n||offset))out.fx[k]={length:old.length,offset};
  }
  return out;
 }
 function splitAt(c,at,fps,groupId){
  require(c.at<at&&end(c)>at,'Move the playhead inside the clip to split it.');
  const left=trimClip(c,c.at,at,fps),right=trimClip(c,at,end(c),fps);
  return [left,{...right,id:uid(),group:groupId}];
 }
 function patchClip(data,key,patch){
  const index=data.clips.findIndex(c=>c.id===key);
  require(index>=0,'Select a clip first.');
  const before=data.clips[index];
  require(!get(data.tracks,before.track)?.locked,'Unlock the track to change this clip.');
  const next={...before,...patch};
  if(before.fx&&!patch.fx){next.fx={...before.fx};for(const k in next.fx)if(k in patch)delete next.fx[k];}
  require(!get(data.tracks,next.track)?.locked,'Unlock that destination track.');
  data.clips[index]=next;
  return next;
 }
 function updateTrack(data,id,patch){
  const index=data.tracks.findIndex(t=>t.id===id);
  require(index>=0,'Choose an existing track.');
  require(!data.tracks[index].nest,'Open the nested movie to edit its tracks.');
  return data.tracks[index]={...data.tracks[index],...patch};
 }
 function group(data,key){
  const item=get(data.clips,key);
  require(item,'Select a clip first.');
  return item.group?data.clips.filter(x=>x.group===item.group):[item];
 }
 function splitGroup(data,key,at){
  const next=uid();
  const items=group(data,key).filter(x=>x.at<at&&end(x)>at);
  require(items.length,'Move the playhead inside the clip to split it.');
  let right;
  const fresh=new Map();
  for(const c of items){
   const [a,b]=splitAt(c,at,rate(data.rate),c.group?next:null);
   patchClip(data,c.id,a); data.clips.push(b);fresh.set(c.id,b);
   if(c.id===key||!right)right=b.id;
  }
  for(const copy of fresh.values())if(copy.detached)copy.detached=fresh.get(copy.detached)?.id;
  return right;
 }
 function move(data,key,at,trackId){
  const c=get(data.clips,key),delta=at-c.at;
  for(const item of group(data,key)){
   patchClip(data,item.id,{at:item.at+delta,track:item.id===key&&trackId?trackId:item.track});
  }
 }
 function requireOpen(data,c){
  require(!get(data.tracks,c.track)?.locked,'A locked track crosses this edit. Unlock it first.');
 }
 // Closing or opening a gap is one decision, however many clips it moves. While a movie is shared it
 // travels as that decision (live-edit.js).
 const whole=new WeakMap();
 const remark=(data,step)=>whole.get(data)?.push(step);
 function shiftMarkers(data,cut,delta){
  data.markers=(data.markers||[]).map(m=>m.at>=cut?{...m,at:Math.max(0,m.at+delta)}:m);
 }
 function trim(data,key,first,last,mode='trim'){
  const fps=rate(data.rate),c=get(data.clips,key);
  require(c,'Select a clip first.');
  const startDelta=first-c.at,endDelta=last-end(c);
  const items=group(data,key);
  const linked=new Set(items.map(i=>i.id));
  if(mode==='slip'){
   for(const item of items)if(['video','audio'].includes(item.kind)){
    patchClip(data,item.id,{src:(item.src||0)+startDelta*(item.speed??1)/fps});
   }
   return;
  }
  for(const item of items){
   const begin=item.at+startDelta,finish=end(item)+endDelta;
   let next=mode==='slide'?{...item,at:begin}:trimClip(item,begin,finish,fps);
   if(mode==='roll'||mode==='slide'){
    if(startDelta){
     const left=data.clips.find(v=>v.track===item.track&&end(v)===item.at&&!linked.has(v.id));
     require(left,'Roll needs a neighboring clip on the left.');
     patchClip(data,left.id,trimClip(left,left.at,begin,fps));
    }
    if(endDelta){
     const right=data.clips.find(v=>v.track===item.track&&v.at===end(item)&&!linked.has(v.id));
     require(right,'Roll needs a neighboring clip on the right.');
     patchClip(data,right.id,trimClip(right,finish,end(right),fps));
    }
   }
   if(mode==='slide')require(startDelta===endDelta,'Slide moves both edges together.');
   if(mode==='ripple')next.at=item.at;
   patchClip(data,item.id,next);
  }
  if(mode==='ripple'){
   const offset=endDelta-startDelta;
   if(offset){
    const nested=new Set(data.tracks.filter(t=>t.nest).map(t=>t.id));
    for(const n of data.nests||[]){
     require(n.at>=end(c)||end(n)<=end(c),'The trim crosses a nested movie. Trim that movie or detach its layers first.');
     if(n.at>=end(c))moveNest(data,n.id,n.at+offset);
    }
    for(const item of data.clips)if(!linked.has(item.id)&&!nested.has(item.track)&&item.at>=end(c)){
     patchClip(data,item.id,{at:item.at+offset});
    }
   }
   if(offset)remark(data,{o:'shift',f:end(c),d:offset});
   shiftMarkers(data,end(c),offset);shiftAngles(data,end(c),offset);
  }
 }
 function splice(data,start,finish,delta,tracks=null){
  require(start>=0&&finish>=start,'Choose a valid range.');
  const fps=rate(data.rate),result=[],groups=new Map();
  // Overwriting a linked picture also replaces the matching sound range.
  // Other clips on the same audio track and unrelated beds stay untouched.
  const linked=tracks?new Set(data.clips.filter(c=>tracks.has(c.track)&&c.group&&c.at<finish&&end(c)>start).map(c=>c.group)):null;
  const halves=new Map();
  let moving;
  if(delta&&!tracks&&data.nests?.length){
   for(const n of data.nests)require(n.at>=finish||end(n)<=start,
    'This edit crosses a nested movie. Trim the nested movie or detach it first.');
   moving=new Set(data.tracks.filter(t=>t.nest).map(t=>t.id));
   data.nests=data.nests.map(n=>n.at>=finish?{...n,at:n.at+delta}:n);
  }
  for(const c of data.clips){
   if((tracks&&!tracks.has(c.track)&&!linked.has(c.group))||end(c)<=start){result.push(c);continue;}
   if(c.at>=finish){
    if(delta&&!moving?.has(c.track))requireOpen(data,c);
    result.push(delta?{...c,at:c.at+delta}:c);
    continue;
   }
   requireOpen(data,c);
   // Music that began before stays in one piece: what is cut out goes from its end, and it fades out as before.
   if(!tracks&&!c.group&&!c.detached&&c.at<start&&get(data.tracks,c.track)?.role==='music'){
    if(delta>=0){result.push(c);continue;}
    const kept=trimClip(c,c.at,end(c)>finish?end(c)+delta:start,fps);
    for(const k of ['fadeOut','audioOut'])if(c[k]!=null){kept[k]=Math.min(c[k],kept.n);delete kept.fx[k];}
    result.push(kept);continue;
   }
   if(c.at<start)result.push(trimClip(c,c.at,start,fps));
   if(end(c)>finish){
    const right=trimClip(c,finish,end(c),fps);
    if(c.at<start){
     right.id=uid();halves.set(c.id,right);
     if(c.group){
      if(!groups.has(c.group))groups.set(c.group,uid());
      right.group=groups.get(c.group);
     }
    }
    right.at+=delta;result.push(right);
   }
  }
  for(const right of halves.values())if(right.detached)right.detached=halves.get(right.detached)?.id;
  data.clips=result;
  if(delta&&!tracks){
   data.markers=(data.markers||[]).filter(m=>m.at<start||m.at>=finish);
   remark(data,{o:'shift',f:finish,d:delta});
   shiftMarkers(data,finish,delta);spliceAngles(data,start,finish,delta);
  }
 }
 function insert(data,c,mode='add'){
  require(!get(data.tracks,c.track)?.locked,'Unlock the destination track first.');
  if(mode==='insert')splice(data,c.at,c.at,c.n);
  if(mode==='overwrite')splice(data,c.at,end(c),0,new Set([c.track]));
  data.clips.push(c);
  return c.id;
 }
 // Internal clipboard snapshots never leave this production. Reconnect to
 // authorized originals at paste time. Snapshots contain no file grants.
 function captureClips(data,selection){
  const selected=new Set(selection),groups=new Set();
  for(const c of data.clips)if(c.group&&selected.has(c.id))groups.add(c.group);
  const clips=data.clips.filter(c=>selected.has(c.id)||c.group&&groups.has(c.group));
  require(clips.length,'Choose the clips to copy.');
  const tracks=new Set(clips.map(c=>c.track)),files=new Set(clips.map(c=>c.asset));
  const lanes=data.tracks.filter(t=>tracks.has(t.id));
  require(lanes.every(t=>!t.nest),'Open the nested movie or detach its layers before copying.');
  const inputs=data.assets.filter(a=>files.has(a.id));
  require(inputs.every(a=>permitted(a)||a.away),inputs.some(a=>a.held)?'Studio cannot read a file here right now. Look at it in Media, then copy again.':'Relink these originals before copying.');
  const first=Math.min(...clips.map(c=>c.at)),last=Math.max(...clips.map(end));
  return {rate:data.rate,width:data.width,height:data.height,first,last,clips:copy(clips.map(c=>({...c,at:c.at-first}))),
   tracks:lanes.map(t=>({id:t.id,role:t.role,name:t.name})),
   refs:inputs.map(a=>({id:a.id,path:a.path,size:a.size,modified:a.modified,...(a.away?{away:true}:{})}))};
 }
 function pasteClips(data,snapshot,at,origin=data){
  require(snapshot?.clips?.length,'Copy one or more clips first.');
  require(origin,'Return to the movie containing the originals.');
  const sources=new Map(origin.assets.map(a=>[a.id,a]));
  const identity=a=>a.away?'away '+a.id:JSON.stringify([a.path,a.modified,a.size]);
  const existing=new Map(data.assets.filter(a=>permitted(a)||a.away).map(a=>[identity(a),a]));
  const files=new Map();
  for(const ref of snapshot.refs){
   const a=sources.get(ref.id),key=identity(ref);
   require(!a?.held,'Studio cannot read a file here right now. Look at it in Media, then paste again.');
   require(a&&(permitted(a)||a.away)&&identity(a)===key,'The source changed. Copy your selection again.');
   if(!existing.has(key)){
    const next={...copy(a),id:uid()};
    data.assets.push(next);existing.set(key,next);
   }
   files.set(ref.id,origin===data?a.id:existing.get(key).id);
  }
  const source={...snapshot,clips:snapshot.clips.slice(),assets:origin.assets};
  if(source.width!==data.width||source.height!==data.height||source.rate!==data.rate)
   sceneSize(source,data.width,data.height,data.rate);
  const ids=new Map(source.clips.map(c=>[c.id,uid()])),groups=new Map();
  const mapping=new Map(),used=new Set(),spans=new Map(),busy=new Map();
  for(const c of source.clips){
   const interval=spans.get(c.track)||[Infinity,0];
   spans.set(c.track,[Math.min(interval[0],at+c.at),Math.max(interval[1],at+end(c))]);
   if(c.group&&!groups.has(c.group))groups.set(c.group,uid());
  }
  for(const c of data.clips){
   if(!busy.has(c.track))busy.set(c.track,[]);
   busy.get(c.track).push(c);
  }
  const cameras=new Set(data.angles?.tracks);
  for(const t of source.tracks){
   const [first,last]=spans.get(t.id);
   const free=row=>row&&!row.locked&&!row.nest&&!used.has(row.id)&&row.role===t.role&&
     !(busy.get(row.id)||[]).some(c=>c.at<last&&end(c)>first);
   const original=origin===data?get(data.tracks,t.id):null;
   let target=free(original)?original:null;
   require(target||!original||!cameras.has(original.id),'Find an empty position on this camera track.');
   if(!target)target=data.tracks.find(row=>free(row)&&!row.hidden&&!row.mute&&!cameras.has(row.id));
   if(!target){
    const base=clean(t.name||roles[t.role],80);
    let name=base,count=2;
    while(data.tracks.some(r=>r.name===name))name=base+' '+count++;
    target=track(t.role,name);
    const top=t.role==='picture'?data.tracks.findIndex(row=>row.role==='title'):-1;
    if(top<0)data.tracks.push(target);else data.tracks.splice(top,0,target);
   }
   mapping.set(t.id,target.id);used.add(target.id);
  }
  for(const c of source.clips){
   const item={...c,id:ids.get(c.id),track:mapping.get(c.track),at:at+c.at};
   if(c.asset)item.asset=files.get(c.asset);
   if(c.group)item.group=groups.get(c.group);
   if(c.detached)item.detached=ids.get(c.detached)||null;
   data.clips.push(item);
  }
  return [...ids.values()];
 }
 function remove(data,key,ripple=false){
  const list=group(data,key);
  list.forEach(c=>requireOpen(data,c));
  if(ripple){
   const start=Math.min(...list.map(x=>x.at)),last=Math.max(...list.map(end));
   splice(data,start,last,start-last);
  }else{
   const ids=new Set(list.map(c=>c.id));data.clips=data.clips.filter(c=>!ids.has(c.id));
  }
 }
 function detach(data,key,dest){
  const item=get(data.clips,key),asset=get(data.assets,item?.asset);
  require(item?.kind==='video'&&asset?.audio?.length&&!item.detached,'Choose a video with linked sound.');
  const id=uid(),link=item.group||uid();
  patchClip(data,key,{mute:true,detached:id,group:link});
  return insert(data,{...item,id,kind:'audio',track:dest,group:link,hidden:false});
 }
 function retime(data,key,speed,keepDuration=false){
  require(speed===0||finite(speed,.1,8),'Choose 10% to 800% speed.');
  const fps=rate(data.rate),assets=new Map(data.assets.map(a=>[a.id,a]));
  for(const c of group(data,key)){
   if(!['video','audio'].includes(c.kind))continue;
   const a=assets.get(c.asset);
   const original=c.n*(c.speed||1);
   const available=a&&measured(a)?Math.max(0,a.duration-(c.src||0))*fps:original;
   const span=original>available+.05*fps?available:original;
   const n=keepDuration||speed===0?c.n:Math.max(1,Math.round(span/speed));
   const next={...c,n,speed};
   if(c.keys&&n!==c.n){
    next.keys={};
    for(const [name,keys] of Object.entries(c.keys)){
     const mapped=new Map(keys.map(k=>{
      const frame=Math.min(n-1,Math.round(k.frame*n/c.n));return [frame,{...k,frame}];
     }));next.keys[name]=[...mapped.values()];
    }
   }
   for(const k of ['fadeIn','fadeOut','audioIn','audioOut','slideIn'])if(next[k]!=null)next[k]=Math.min(n,next[k]);
   patchClip(data,c.id,next);
  }
 }
 function addKey(data,key,name,frame,value,ease='linear',tangent=0){
  const c=get(data.clips,key);
  const keys={...c.keys},prior=keys[name]||[];
  const f=clamp(frame-c.at,0,c.n-1);
  keys[name]=[...prior.filter(k=>k.frame!==f),{frame:f,value,ease,in:tangent,out:tangent}].sort((a,b)=>a.frame-b.frame);
  patchClip(data,key,{keys});
 }
 function clearKey(data,key,name,frame){
  const c=get(data.clips,key),keys={...c.keys};
  keys[name]=(keys[name]||[]).filter(k=>k.frame!==frame-c.at);
  if(!keys[name].length)delete keys[name];
  patchClip(data,key,{keys});
 }
 function transition(data,key,kind,n){
  const c=get(data.clips,key);
  require(c,'Select an incoming clip.');
  const d=clamp(n,1,c.n);
  if(kind==='clear')return patchClip(data,key,{fadeIn:0,fadeOut:0,audioIn:0,audioOut:0,slideIn:0});
  if(kind==='fade')return patchClip(data,key,{fadeIn:d,fadeOut:d,audioIn:d,audioOut:d,slideIn:0});
  const prior=data.clips.filter(x=>x.track===c.track&&x.at<c.at).sort((a,b)=>b.at-a.at)[0];
  require(prior&&end(prior)>=c.at,'Place this clip against the previous one first.');
  const length=Math.min(d,prior.n-1,c.n-1);
  require(length>0,'Leave room for a transition.');
  if(kind==='dip'){
   patchClip(data,prior.id,{fadeOut:length,audioOut:length});
   return patchClip(data,key,{fadeIn:length,audioIn:length,slideIn:0});
  }
  require(kind==='dissolve'||kind==='slide','Choose a transition.');
  const overlap=end(prior)-c.at;
  require(overlap<=length,'Reduce the overlap first.');
  move(data,key,end(prior)-length);
  patchClip(data,prior.id,{fadeOut:0,audioOut:length});
  return patchClip(data,key,{fadeIn:kind==='dissolve'?length:0,audioIn:length,slideIn:kind==='slide'?length:0});
 }
 function sceneSize(data,width,height,nextRate){
  require(integer(width,16,8192)&&integer(height,16,8192)&&rates.includes(nextRate),'Choose a supported frame and playback rate.');
  const sx=width/data.width,sy=height/data.height;
  // Multiply the rational rates before division. Converting through a
  // floating ratio can land one frame early on exact NTSC half-frames.
  const [inNum,inDen=1]=String(data.rate).split('/').map(Number);
  const [outNum,outDen=1]=nextRate.split('/').map(Number);
  const convert=n=>Math.round(n*outNum*inDen/(inNum*outDen));
  const locked=new Set(data.tracks.filter(t=>t.locked).map(t=>t.id));
  require(!data.clips.some(c=>locked.has(c.track)),'Unlock protected tracks before changing the movie size.');
  const fps=rate(nextRate),inputs=new Map((data.assets||[]).map(a=>[a.id,a]));
  data.clips=data.clips.map(c=>{
   const p={at:convert(c.at),n:Math.max(1,convert(end(c))-convert(c.at))};
   const a=inputs.get(c.asset);
   if(a&&measured(a)&&c.kind!=='image'&&c.speed!==0&&!fitsMedia({...c,n:p.n},a,fps)){
    p.n=Math.max(1,Math.round((a.duration-(c.src||0))*fps/(c.speed??1)));
   }
   for(const k of ['x','w'])if(c[k]!=null)p[k]=Math.round(c[k]*sx);
   for(const k of ['y','h','size','outline'])if(c[k]!=null)p[k]=Math.round(c[k]*sy);
   if(p.w!=null)p.w=Math.max(1,p.w);
   if(p.h!=null)p.h=Math.max(1,p.h);
   if(p.size!=null)p.size=clamp(p.size,4,1600);
   if(p.outline!=null)p.outline=clamp(p.outline,0,64);
   for(const k of ['fadeIn','fadeOut','audioIn','audioOut','slideIn'])if(c[k]!=null)p[k]=Math.min(p.n,convert(c[k]));
   if(c.fx){
    p.fx={};
    for(const [name,e] of Object.entries(c.fx))if(p[name]){
     const length=Math.max(1,convert(e.length));
     p.fx[name]={length,offset:Math.min(length-1,convert(e.offset))};
    }
   }
   if(c.keys){
    p.keys={};
    for(const [name,keys] of Object.entries(c.keys)){
     const mapped=new Map(keys.map(k=>{
      const frame=Math.min(p.n-1,convert(k.frame)),value=k.value*({x:sx,y:sy}[name]||1);
      return [frame,{...k,frame,value}];
     }));p.keys[name]=[...mapped.values()];
    }
   }
   return {...c,...p};
  });
  data.markers=(data.markers||[]).map(m=>({...m,at:convert(m.at)}));
  if(data.angles)data.angles={...data.angles,cuts:sortedCuts(data.angles.cuts.map(c=>({...c,at:convert(c.at)})))};
  Object.assign(data,{width,height,rate:nextRate});
  remark(data,{o:'size',w:width,h:height,r:nextRate});
 }
 function addTrack(data,role,name){
  const t=track(role,name);data.tracks.push(t);return t.id;
 }
 function target(data,role){
  return data.tracks.find(t=>t.role===role&&!t.locked)?.id||addTrack(data,role);
 }
 const soundRole=a=>a.captured||/[\\/]recordings[\\/](?:isolated[\\/])?(?:take-)?[0-9a-f]{8}-/i.test(a.path||'')?'dialogue':'music';
 function placement(data,asset,first,role,mode,trackId){
  const actualRole=role||(asset.kind==='audio'?soundRole(asset):asset.kind==='image'?'title':'picture');
  const track=trackId||target(data,actualRole),others=data.clips.filter(c=>c.track===track);
  const at=first??others.reduce((n,c)=>Math.max(n,end(c)),0);
  return insert(data,assetClip(data,asset,track,at),mode);
 }
 // An animation is a versioned local render linked to its editable source.
 // Replacing a shot preserves the exact parent span and all timeline effects.
 function placeAnimation(data,asset,{id,previous=null,at=0,clip=null,name='Animation'}){
  require(safe(id)&&permitted(asset)&&['video','image'].includes(asset.kind),'Choose a rendered animation.');
  const original=clip?get(data.clips,clip):null;
  if(clip){
   // The new renderer job has its own ID. Only the version from which
   // the operator started this revision may still occupy the target clip.
   require((previous==null||safe(previous))&&original&&original.animation===(previous||id),
    'This placement changed. Insert a new copy instead.');
   require(original.kind===asset.kind,'Render the same media type before updating this placement.');
   if(asset.kind==='video'){
    require(fitsMedia(original,asset,rate(data.rate)),
     'The new shot is shorter than this placement. Trim the original in the timeline, then update it.');
    require(!(original.audioTrack>0)||asset.audio?.[original.audioTrack],'This shot needs the original audio channel.');
   }
   requireOpen(data,original);
  }
  const file=data.assets.find(a=>a.path===asset.path&&a.modified===asset.modified&&a.size===asset.size&&permitted(a));
  if(!file)data.assets.push(asset);
  const source=file||asset;
  const ref={asset:source.id,animation:id,name:clean(name||'Animation')};
  if(original){patchClip(data,original.id,ref);return original.id;}
  const layer=assetClip(data,source,null,at);
  layer.track=placementTrack(data,'title',at,layer.n);
  return insert(data,{...layer,...ref});
 }
 function placementTrack(data,role,start,length){
  const tracks=data.tracks.filter(t=>t.role===role);
  const open=tracks.find(t=>!t.locked&&!t.hidden&&!t.mute&&
   !data.clips.some(c=>c.track===t.id&&end(c)>start&&c.at<start+length));
  if(open)return open.id;
  const next=track(role,roles[role]+(tracks.length?' '+(tracks.length+1):''));
  const top=role==='picture'?data.tracks.findIndex(t=>t.role==='title'):-1;
  if(top<0)data.tracks.push(next);else data.tracks.splice(top,0,next);
  return next.id;
 }
 // A file of somebody else in this project is not on this PC, but its length is known.
 const measured=source=>!source.offline||!!source.away;
 const permitted=source=>source&&!source.offline&&typeof source.path==='string'&&!!source.path;
 // Cache decoded information by original identity. A placement ID can survive
 // a relink, and user-assigned media names can change without touching the file.
 function mediaCache(limit=24*1024*1024,count=768){
  const rows=new Map(),keys=new WeakMap(),empty=Object.freeze({ticket:0});
  let total=0,serial=0;
  function key(a){
   if(!permitted(a))return '';
   const old=keys.get(a);
   if(old&&old.path===a.path&&old.modified===a.modified&&old.size===a.size)return old.id;
   const id=JSON.stringify([a.path,a.modified,a.size]);
   keys.set(a,{id,path:a.path,modified:a.modified,size:a.size});return id;
  }
  function prune(){
   while(rows.size&&(total>limit||rows.size>count)){
    const id=rows.keys().next().value;
    total-=rows.get(id).bytes;rows.delete(id);
   }
  }
  function read(a,create=false){
   const id=key(a);if(!id)return empty;
   let row=rows.get(id);
   if(!row&&!create)return empty;
   if(row)rows.delete(id);
   else row={ticket:++serial,bytes:0};
   rows.set(id,row);
   if(rows.size>count)prune();
   return row;
  }
  const size=v=>typeof v==='string'?2*v.length:v?.byteLength||0;
  function put(a,kind,value){
   const row=read(a,true);
   if(row===empty)return;
   require(kind==='thumb'||/^peaks\d{1,2}$/.test(kind),'Choose a preview stream.');
   const data=kind==='thumb'?String(value||''):Uint8Array.from(value);
   const change=size(data)-size(row[kind]);
   row[kind]=data;row.bytes+=change;total+=change;prune();
  }
  return {get:a=>read(a),put,ticket:a=>read(a,true).ticket,clear:()=>{rows.clear();total=0;},
   stats:()=>({bytes:total,entries:rows.size})};
 }
 function linkedSource(data,key){
  const source=get(data.assets,key);
  require(permitted(source),'Select a linked file from this movie’s media library.');
  return source;
 }
 function place(data,key,start,trackId){
  const source=linkedSource(data,key);
  const previous=data.clips.find(c=>c.asset===key&&c.kind===source.kind);
  const role=previous?get(data.tracks,previous.track).role:
   source.kind==='audio'?soundRole(source):source.kind==='image'?'title':'picture';
  const item=assetClip(data,source,null,start);
  if(trackId){
   const t=get(data.tracks,trackId);
   require(t&&!t.locked,'Choose an unlocked destination track.');
   require(['picture','title'].includes(t.role)===(source.kind!=='audio'),'Choose a track for this type of media.');
   require(!data.clips.some(c=>c.track===trackId&&end(c)>start&&c.at<end(item)),'That part of the track is occupied. Choose a free time or let Studio find a track.');
   item.track=trackId;
  }else item.track=placementTrack(data,role,start,item.n);
  return insert(data,item);
 }
 function groupSelection(data,ids,unlink=false){
  const groupId=unlink?null:uid();
  const items=new Set(ids.flatMap(id=>group(data,id).map(c=>c.id)));
  require(items.size>1,'Select two or more clips to link.');
  for(const key of items)patchClip(data,key,{group:groupId});
 }
 // Camera cuts are independent frame decisions over the original lanes.
 // They never split the original sources or splice the selected master sound.
 // Nested edits project into ordinary locked rows. Their last verified version
 // travels with the movie even if its originating edit is unavailable.
 function validateNests(data,ids,maximum){
  const list=data.nests||[];
  require(Array.isArray(list)&&list.length<=128,'Use at most 128 nested sequences.');
  const byId=new Map(),rows=new Map();
  for(const n of list){
   require(safe(n.id)&&!ids.has(n.id)&&safe(n.source)&&safe(n.version),'Check the linked movie reference.');
   ids.add(n.id);byId.set(n.id,n);
   require(integer(n.at,0,maximum)&&integer(n.n,1,maximum-n.at)&&integer(n.src,0,maximum-n.n),'Keep the nested edit inside its source and parent.');
  }
  for(const t of data.tracks)if(t.nest){
   require(t.locked&&byId.has(t.nest),'Detach the nested edit before changing its tracks.');
   rows.set(t.id,byId.get(t.nest));
  }
  if(!list.length)return;
  const found=new Set();
  for(const c of data.clips){
   const n=rows.get(c.track);
   if(!n)continue;
   require(c.at>=n.at&&end(c)<=end(n),'Move the complete nested edit together.');
   found.add(n.id);
  }
  require(found.size===list.length,'Reconnect each nested edit to its picture or sound.');
 }
 function assertNest(pages,parentId,sourceId){
  const visited=new Set(),visiting=new Set([parentId]);
  const refs=new Map(pages.map(p=>[p.id,p.data]));
  require(refs.has(sourceId),'Open the original movie to update this sequence.');
  function visit(id){
   require(!visiting.has(id),'A movie cannot contain itself, even through another movie.');
   if(visited.has(id))return;
   visiting.add(id);
   for(const n of refs.get(id)?.nests||[])visit(n.source);
   visiting.delete(id);visited.add(id);
  }
  visit(sourceId);
 }
 function unlinkNest(data,id,detach=false){
  require(get(data.nests||[],id),'Select a nested edit.');
  const rows=new Set(data.tracks.filter(t=>t.nest===id).map(t=>t.id));
  data.nests=data.nests.filter(n=>n.id!==id);
  if(detach){
   data.tracks=data.tracks.map(t=>{
    if(!rows.has(t.id))return t;
    const copy={...t,locked:false};delete copy.nest;return copy;
   });
  }else{
   data.tracks=data.tracks.filter(t=>!rows.has(t.id));
   data.clips=data.clips.filter(c=>!rows.has(c.track));
  }
 }
 function attach(data,pages,parentId,sourceId,options={}){
  assertNest(pages,parentId,sourceId);
  const source=get(pages,sourceId),child=projected(source.data);
  if(!data.clips.length&&!data.assets.length&&data.title==='Untitled movie'&&!data.nests?.length)
   Object.assign(data,{width:child.width,height:child.height,rate:child.rate});
  require(data.rate===child.rate&&data.width===child.width&&data.height===child.height,
   'Use the same canvas and frame rate. This movie needs '+child.width+' × '+child.height+' at '+child.rate+' fps.');
  const fps=rate(data.rate),total=duration(child),at=options.at??0,src=options.src??0,n=options.n??(total-src);
  require(integer(src,0,total-1)&&integer(n,1,total-src),'Shorten the range to fit the original movie.');
  require(integer(at,0,Math.floor(fps*LIMIT)-n),'Move this sequence earlier in the parent timeline.');
  const previous=options.id&&get(data.nests||[],options.id);
  require(!options.id||previous,'Select an existing nested edit to refresh.');
  const nest={id:previous?.id||uid(),name:clean(child.title),source:sourceId,version:source.version,at,src,n};
  const slot=previous?data.tracks.findIndex(t=>t.nest===nest.id):data.tracks.findIndex(t=>t.role==='title'&&!t.nest);
  if(previous)unlinkNest(data,nest.id);
  const clips=child.clips.filter(c=>c.at<src+n&&end(c)>src),used=new Set(clips.map(c=>c.track));
  const media=new Set(clips.map(c=>c.asset)),links=new Map(),tracks=new Map(),groups=new Map();
  const solo=child.tracks.some(t=>t.solo);
  const existing=new Map(data.assets.filter(permitted).map(a=>[a.path,a]));
  for(const a of child.assets)if(media.has(a.id)){
   let asset=a.path&&existing.get(a.path);
   if(!asset||asset.kind!==a.kind||asset.size!==a.size||asset.modified!==a.modified){
    asset={...a,id:data.assets.some(v=>v.id===a.id)?uid():a.id};
    data.assets.push(asset);
   }
   links.set(a.id,asset.id);
  }
  for(const t of child.tracks)if(used.has(t.id)){
   const gain=(t.gain||0)+(child.master||0);
   require(finite(gain,-60,18),'Reduce the child track and master gain before nesting.');
   const row={...t,id:uid(),name:clean(nest.name+' · '+(t.name||roles[t.role])),gain,locked:true,nest:nest.id,solo:false,
              mute:!!(t.mute||solo&&!t.solo)};
   tracks.set(t.id,row);
  }
  if(!tracks.size)tracks.set('gap',{...track('picture',nest.name),nest:nest.id,locked:true});
  data.tracks.splice(slot<0?data.tracks.length:slot,0,...tracks.values());
  let tail=0;
  for(const c of clips){
   const clip=trimClip(c,Math.max(c.at,src),Math.min(end(c),src+n),fps);
   clip.id=uid();clip.track=tracks.get(c.track).id;
   clip.at+=at-src;tail=Math.max(tail,end(clip));
   if(clip.asset)clip.asset=links.get(clip.asset);
   if(c.group){
    if(!groups.has(c.group))groups.set(c.group,uid());
    clip.group=groups.get(c.group);
   }
   delete clip.detached;
   data.clips.push(clip);
  }
  if(tail<at+n){
   const final=titleClip(data,tracks.values().next().value.id,at+n-1,'','solid',1/fps);
   data.clips.push({...final,hidden:true});
  }
  data.nests=[...(data.nests||[]),nest];
  validate(data);
  return nest.id;
 }
 function moveNest(data,id,at){
  const nest=get(data.nests||[],id);
  require(nest,'Select a nested edit.');
  const tracks=new Set(data.tracks.filter(t=>t.nest===id).map(t=>t.id));
  data.clips=data.clips.map(c=>tracks.has(c.track)?{...c,at:c.at+at-nest.at}:c);
  data.nests=data.nests.map(n=>n.id===id?{...n,at}:n);
 }
 function angleTracks(data){
  const visible=new Set(data.clips.filter(c=>c.kind==='video'&&!c.hidden).map(c=>c.track));
  return data.tracks.filter(t=>t.role==='picture'&&!t.nest&&!t.hidden&&visible.has(t.id));
 }
 function validateAngles(data){
  const a=data.angles;if(!a)return;
  require(Array.isArray(a.tracks)&&a.tracks.length>=2&&a.tracks.length<=128&&new Set(a.tracks).size===a.tracks.length,'Choose at least two different cameras.');
  const ids=new Set(data.tracks.filter(t=>t.role==='picture'&&!t.nest).map(t=>t.id));
  require(a.tracks.every(id=>ids.has(id))&&(!a.master||a.tracks.includes(a.master)),'Use only camera tracks in the angle viewer.');
  require(Array.isArray(a.cuts)&&a.cuts.length>0&&a.cuts.length<=10000&&a.cuts[0].at===0,'Start camera decisions at the first frame.');
  let prior=-1;
  for(const cut of a.cuts){
   require(integer(cut.at,prior+1,Math.floor(rate(data.rate)*LIMIT))&&a.tracks.includes(cut.track),'Check the time and camera for each angle change.');
   prior=cut.at;
  }
 }
 function sortedCuts(cuts){
  const unique=new Map(cuts.map(c=>[c.at,{at:c.at,track:c.track}]));
  return [...unique.values()].sort((a,b)=>a.at-b.at);
 }
 function cameras(data,tracks,master=null,cuts=[]){
  if(!tracks){delete data.angles;return;}
  const eligible=new Set(angleTracks(data).map(t=>t.id));
  require(tracks.every(id=>eligible.has(id)),'Choose available video tracks as cameras.');
  const first=data.angles?.cuts?.[0]?.track;
  const active=tracks.includes(first)?first:tracks[0];
  data.angles={tracks:[...tracks],master,cuts:sortedCuts([{at:0,track:active},...cuts])};
  validateAngles(data);
 }
 function addCameras(data,sources){
  require(sources.length&&sources.every(a=>a.kind==='video'&&permitted(a)),'Choose camera recordings with video.');
  let first=null,master=data.angles?.master||null;
  const tracks=[...(data.angles?.tracks||[])];
  require(tracks.length+sources.length>1,'Choose two or more camera recordings together.');
  for(const a of sources){
   const c=assetClip(data,a,null,0);
   c.track=placementTrack(data,'picture',0,c.n);
   updateTrack(data,c.track,{name:clean((a.name||'Camera '+(tracks.length+1)).replace(/\.[^.]+$/,''),90)});
   data.clips.push(c);tracks.push(c.track);
   if(!first)first=c.id;
   if(!data.angles&&!master&&a.audio?.length)master=c.track;
  }
  cameras(data,tracks,master,data.angles?.cuts||[]);
  return first;
 }
 // Only the native capture-session reader supplies media paths. Linking still
 // goes through the editor's regular grant and artifact checks.
 const ISO='logiccut.isolated/1';
 const isoID=id=>typeof id==='string'&&/^[\da-f]{8}(?:-[\da-f]{4}){3}-[\da-f]{12}$/i.test(id);
 const isoKey=value=>{
  if(typeof value!=='string'||value.length>32767||/[\u0000-\u001f<>*?"|]/.test(value))return '';
  const path=value.replaceAll('\\','/'),drive=/^[a-z]:\//i.test(path);
  if(!drive&&!path.startsWith('/'))return '';
  if(path.includes('//')||path.slice(drive?2:0).includes(':')||path.split('/').some(part=>part==='.'||part==='..'))return '';
  return drive?path.toLowerCase():path;
 };
 function isolatedPaths(value){
  require(value?.format===ISO&&isoID(value.id),'Choose a Studio recording with separate layers.');
  require(isoKey(value.program?.path),'The original program is missing.');
  const paths=new Map(),add=path=>{const key=isoKey(path);if(key&&!paths.has(key))paths.set(key,path);};
  add(value.program.path);add(value.clean?.path);
  require(Array.isArray(value.layers)&&value.layers.length<=120,'Choose a recording with up to 120 sources.');
  let count=0;
  for(const layer of value.layers){
   require(Array.isArray(layer?.clips)&&(count+=layer.clips.length)<=20000,'Split a recording with over 20,000 changes into shorter sequences.');
   for(const item of layer.clips)add(item?.path);
  }
  require(paths.size<=4096,'A recording can contain up to 4,096 separate files.');
  return [...paths.values()];
 }
 function isoLabel(input,fallback='Layer'){
  if(typeof input!=='string'||/(?:[a-z]:[\\/]|:\/\/|\\\\|\b(?:token|auth|key)=)/i.test(input))return fallback;
  return clean(input,120).replace(/\s+/g,' ').trim()||fallback;
 }
 function isoMeta(data){
  const c=data?.capture;
  return c?.format===ISO&&isoID(c.id)&&['program','layers'].includes(c.role)?c:null;
 }
 function isoMatch(docs,id,role='layers'){
  if(!isoID(id))return;
  return docs.find(doc=>{
   const c=isoMeta(doc.seq.data);
   return !c?.variant&&c?.id.toLowerCase()===id.toLowerCase()&&c.role===role;
  });
 }
 function isoCopy(data,title){
  const result=copy(data);
  if(isoMeta(data)?.role==='program')for(const t of result.tracks)t.locked=false;
  if(isoMeta(data)?.role==='layers')result.capture.variant=true;
  else delete result.capture;
  result.title=clean(title||data.title);
  return result;
 }
 function isoGeometry(c,raw,a){
  const set=(key,lo,hi)=>{
   if(raw[key]==null)return;
   require(finite(raw[key],lo,hi),'Invalid layer placement');
   c[key]=raw[key];
  };
  for(const key of ['x','y'])set(key,-32768,32768);
  for(const key of ['w','h'])set(key,1,16384);
  require(c.w*c.h<=8192*8192,'Layer too large');
  set('rotation',-3600,3600);set('opacity',0,1);
  c.hidden=raw.visible===false||raw.hidden===true;
  if(a){
   c.fit=raw.fit==='stretch'?'stretch':['cover','fill'].includes(raw.fit)?'fill':'contain';
   c.mirror=raw.mirror===true;
   c.flip=raw.flip===true;
   if(raw.crop){
    const crop={};
    for(const name of ['left','top','right','bottom']){
     const n=raw.crop[name]??0;
     require(integer(n,0,16384),'Invalid crop');
     crop[name]=n;
    }
    require(crop.left+crop.right<=a.width-2&&crop.top+crop.bottom<=a.height-2,'Invalid crop');
    c.crop=crop;
   }
  }else{
   for(const key of ['color','background'])if(/^#[0-9a-f]{6}$/i.test(raw[key]))c[key]=raw[key];
   if(['Sans','Bold','Mono','Serif'].includes(raw.font))c.font=raw.font;
   if(['left','center','right'].includes(raw.align))c.align=raw.align;
   set('size',4,1600);set('backgroundOpacity',0,1);set('outline',0,64);
  }
 }
 function isoListen(data,trackId){
  require(isoMeta(data)?.role==='layers','Choose the editable recording.');
  const rows=data.tracks.filter(t=>integer(t.captureBus,1,6));
  require(get(rows,trackId)&&data.clips.some(c=>c.track===trackId),'Choose a recorded mix that still has audio.');
  require(!rows.some(t=>t.locked&&t.mute!==(t.id!==trackId)),'Unlock the recorded mixes first.');
  const ids=new Set(rows.map(t=>t.id));
  data.tracks=data.tracks.map(t=>ids.has(t.id)?{...t,mute:t.id!==trackId}:t);
 }
 function isoRemove(data,key){
  require(isoMeta(data)?.role==='layers'&&safe(key),'Choose a recorded layer.');
  const locked=new Set(data.tracks.filter(t=>t.locked).map(t=>t.id));
  const clips=data.clips.filter(c=>c.captureSource===key);
  require(clips.length,'This source is already out of the edit.');
  require(!clips.some(c=>locked.has(c.track)||c.locked),'Unlock the source before removing it.');
  const affected=new Set(clips.map(c=>c.track));
  data.clips=data.clips.filter(c=>c.captureSource!==key);
  const occupied=new Set(data.clips.map(c=>c.track));
  data.tracks=data.tracks.filter(t=>!affected.has(t.id)||occupied.has(t.id)||!t.captureSource);
  if(!data.tracks.length)data.tracks.push(track());
  return clips.length;
 }
 // OBS order numbers are local to a scene. Keep a source on one row
 // while its rank is steady. A rank change starts a fresh held placement.
 // If a long show has many scenes, reuse free rows at the same rank.
 function isoRows(movie,placements){
  const separate=new Set(placements.map(p=>p.order+'|'+p.key)).size<=120;
  const rows=new Map();
  for(const {order,key,name,item} of placements.sort((a,b)=>a.order-b.order||a.item.at-b.item.at||a.index-b.index)){
   const slot=order+(separate?'|'+key:'');
   if(!rows.has(slot))rows.set(slot,[]);
   const list=rows.get(slot);
   let lane=list.find(l=>l.end<=item.at&&l.row.captureSource===key)||list.find(l=>l.end<=item.at);
   if(!lane){
    const graphic=!item.asset;
    const row={...track(graphic?'title':'picture',name),captureSource:key};
    movie.tracks.push(row);
    list.push(lane={row,end:0});
   }else if(lane.row.captureSource!==key){
    delete lane.row.captureSource;
    lane.row.name='Layer '+(movie.tracks.indexOf(lane.row)+1);
    if(item.asset)lane.row.role='picture';
   }
   lane.end=end(item);
   item.track=lane.row.id;
   item.captureSource=key;
   item.name=name;
   movie.clips.push(item);
  }
 }
 function isolatedPlan(value,scanned){
  isolatedPaths(value);
  const available=new Map(scanned.filter(a=>a&&!a.offline&&!a.error&&a.kind==='video'&&isoKey(a.path)&&finite(a.duration,.0001,LIMIT)).map(a=>[isoKey(a.path),a]));
  const program=value.program,master=available.get(isoKey(program.path));
  require(master,'The original program could not be opened. Reconnect the file before editing this take.');
  const clock=integer(value.fpsNum,1,1000000)&&integer(value.fpsDen,1,100000)?value.fpsNum/value.fpsDen:rate(value.fps||master.fps);
  const r=nearest(clock),fps=rate(r);
  require(finite(clock,1,240)&&Math.abs(clock-fps)<.001,'Open the program separately. This recording uses a different frame clock.');
  require(finite(program.in??0,0,master.duration)&&(program.start??0)===0,'Check the start of the recorded program.');
  const sourceStart=program.in??0;
  const nativeFrames=integer(program.frames,1,Math.floor(fps*LIMIT))?program.frames:0;
  const recorded=nativeFrames?nativeFrames/fps:program.duration??value.duration??(master.duration-sourceStart);
  require(finite(recorded,1/fps-.00001,LIMIT),'The original recording has no complete frames.');
  const length=Math.min(frames(recorded,fps),frames(master.duration-sourceStart,fps),Math.floor(LIMIT*fps));
  require(length>0,'The original recording ends before its first sample.');
  const width=value.width??master.width,height=value.height??master.height,name=isoLabel(value.name,'Recorded show');
  const original=fresh(name+' · Program',width,height,r),movie=fresh(name,width,height,r);
  validate(movie);
  const id=value.id.toLowerCase(),omissions=[];
  let missing=0;
  const layers=value.clean?[{id:value.clean.id,name:'Clean feed',clips:[value.clean]},...value.layers]:value.layers;
  // Two layers can share a name, so each issue remembers the layer it is about.
  const keys=new Map(layers.map(layer=>[layer,uid()]));
  const byId=new Map(layers.filter(layer=>layer.id).map(layer=>[layer.id,keys.get(layer)]));
  const note=(label,why,start=0,duration=null,source=null)=>{
   missing++;
   if(omissions.length>=128)return;
   omissions.push({name:isoLabel(label),reason:isoLabel(why,'Recording unavailable'),
    at:finite(start,0,LIMIT)?Math.min(start,(length-1)/fps):0,duration:finite(duration,0,LIMIT)?duration:null,
    ...(source?{source}:{})});
  };
  if(Array.isArray(value.omissions))for(const o of value.omissions.slice(0,20000))note(o?.name,o?.reason,o?.start??o?.at,o?.duration,byId.get(o?.source));
  if(length<frames(recorded,fps))note('Program','The master file ends before the recorded stop.',length/fps,recorded-length/fps);
  const markers=[];
  const cuts=Array.isArray(value.cuts)?value.cuts:[];
  const logged=Array.isArray(value.markers)?value.markers:[];
  for(const entry of [...logged.slice(0,20000),...cuts.slice(0,Math.max(0,20000-logged.length))]){
   const offset=entry?.at??entry?.start;
   if(!finite(offset,0,LIMIT))continue;
   const at=frames(offset,fps);
   const fallback=typeof entry.scene==='string'&&/^scene-\d+$/.test(entry.scene)?'Scene '+entry.scene.slice(6):'Marker';
   if(at<length)markers.push({id:uid(),name:isoLabel(entry.name,fallback),at});
  }
  const stem=Array.isArray(program.audioTracks)?program.audioTracks.slice(0,6):null;
  const channels=Math.min(6,master.audio?.length||0),mixes=[],seen=new Set();
  if(stem?.length){
   for(let i=0;i<stem.length;i++){
    const bus=stem[i];
    if(!integer(bus,1,6)||seen.has(bus)){note('Audio','Invalid or duplicated mix number.');continue;}
    seen.add(bus);
    if(i>=channels){note('Mix '+bus,'No audio stream was recorded.');continue;}
    mixes.push({bus,index:i});
   }
  }else for(let i=0;i<channels;i++)mixes.push({bus:i+1,index:i});
  const primary=mixes.find(v=>v.bus===1)||mixes[0];
  const ref={...track('picture','Program'),locked:true};
  const whole={...assetClip(original,master,ref.id,0,sourceStart),n:length,mute:!primary,audioTrack:primary?.index||0};
  Object.assign(original,{assets:[copy(master)],tracks:[ref],clips:[whole],markers:copy(markers),limiter:false});
  Object.assign(movie,{assets:[master],tracks:[],markers,limiter:false});
  const linked=new Set([master.id]);
  // Media shows what was recorded. The file name stays in its details.
  const addMedia=(asset,name)=>{
   if(linked.has(asset.id))return;
   linked.add(asset.id);
   movie.assets.push(/^feed-\d\d\.\w+$/i.test(asset.name)?{...asset,name}:asset);
  };
  const placements=[];
  for(const [index,layer] of layers.entries()){
   const cleanFeed=!!value.clean&&index===0;
   const label=isoLabel(layer.name,'Source '+(index+1));
   const key=keys.get(layer),anchors=new Map();
   const flag=(why,start,duration)=>note(label,why,start,duration,key);
   const records=layer.clips.filter(c=>c&&typeof c==='object').slice().sort((a,b)=>(a.start??0)-(b.start??0));
   if(!records.length)flag('No visible samples were saved.');
   for(const [i,raw] of records.entries()){
    const start=raw.start??0,span=raw.duration??length/fps-start;
    if(!finite(start,-LIMIT,LIMIT)||!finite(span,0,LIMIT)){flag('Timing was unavailable.');continue;}
    const anchor=frames(start,fps),at=Math.max(0,anchor),next=records[i+1]?.start;
    const stop=Math.min(length,frames(start+span,fps),finite(next,-LIMIT,LIMIT)?frames(next,fps):length);
    if(stop<=at)continue; // Drop zero-frame changes, not an artificial one-frame flash.
    let item;
    const asset=available.get(isoKey(raw.path));
    if(raw.path||cleanFeed){
     if(!asset||asset.id===master.id){
      flag(asset?'A reference to the flattened program was skipped.':'Source media is missing or could not be opened.',at/fps,(stop-at)/fps);continue;
     }
     const prior=anchors.get(asset.id);
     let first=raw.in??(prior?(anchor-prior.anchor)/fps+prior.first:0);
     if(!finite(first,0,LIMIT)){flag('Missing source start.',at/fps,(stop-at)/fps);continue;}
     anchors.set(asset.id,{anchor,first});
     first+=(at-anchor)/fps;
     if(asset.fps&&rate(asset.fps)===fps&&fps===rate(asset.nativeRate))first=frames(first,fps)/fps;
     const last=Math.min(stop,at+Math.max(0,frames(asset.duration-first,fps)));
     if(last<stop)flag('The source ended early.',last/fps,(stop-last)/fps);
     if(last<=at)continue;
     item={...assetClip(movie,asset,null,at,first),n:last-at,mute:true,detached:true,recordOffset:at/fps-first};
    }else if(['title','caption','solid'].includes(raw.kind)){
     if(raw.kind!=='solid'&&(typeof raw.text!=='string'||!clean(raw.text,4096).trim())){
      flag('This text layer was empty.',at/fps,(stop-at)/fps);continue;
     }
     item={...titleClip(movie,null,at,raw.text||'',raw.kind),n:stop-at};
    }else{
     flag('This source has no separately editable picture.',at/fps,(stop-at)/fps);continue;
    }
    try{isoGeometry(item,raw,asset);}
    catch{flag('Invalid placement or crop. Check the program for the original picture.',at/fps,item.n/fps);continue;}
    if(asset)addMedia(asset,label);
    const rank=raw.order??layer.order;
    placements.push({item,key,index,name:label,order:cleanFeed?-1000001:finite(rank,-1000000,1000000)?rank:index});
   }
  }
  isoRows(movie,placements);
  // A layer that never opened has nothing to remove, so its issue always stays.
  const shown=new Set(movie.clips.map(c=>c.captureSource));
  for(const item of omissions)if(!shown.has(item.source))delete item.source;
  const fallback=!movie.clips.length;
  if(fallback){
   note('Program','Only the combined picture is available.');
   const t=track('picture','Program · combined picture');
   movie.tracks.push(t);movie.clips.push({...whole,id:uid(),track:t.id,mute:true,detached:true,recordOffset:0-sourceStart});
  }
  for(const {bus,index} of mixes){
   const t={...track('sound','Mix '+bus),captureBus:bus,mute:bus!==primary.bus};
   movie.tracks.push(t);
   movie.clips.push({...whole,id:uid(),kind:'audio',name:'Mix '+bus,track:t.id,audioTrack:index,mute:false,recordOffset:0-sourceStart});
  }
  // A silent tail after the last isolated source must keep its duration.
  if(duration(movie)<length){
   const t=track('picture','Background');
   movie.tracks.unshift(t);
   movie.clips.unshift({...titleClip(movie,t.id,0,'','solid'),n:length,color:'#000000'});
  }
  const meta={format:ISO,id,frames:length,rate:r,fallback,missing,omissions};
  movie.capture={...meta,role:'layers'};
  original.capture={...copy(meta),role:'program'};
  return {movie:validate(movie,true),original:validate(original,true),missing};
 }
 // The reference follows the source clock through moves, cuts, speed
 // changes and trims. Newly added media has no claim on the old time.
 function isoCompare(from,frame,target,wanted,chosen){
  const a=isoMeta(from),b=isoMeta(target);
  require(a&&b&&a.id===b.id&&a.role!==b.role,'Choose the matching program and layers.');
  const fp=rate(from.rate),tp=rate(target.rate),max=Math.max(0,duration(target)-1);
  const frameAt=seconds=>clamp(frames(seconds,tp),0,max);
  const eligible=c=>finite(c.recordOffset,-LIMIT,LIMIT)&&c.asset;
  if(a.role==='layers'){
   const f=clamp(frame,0,Math.max(0,duration(from)-1));
   const rows=new Map(from.tracks.map((t,i)=>[t.id,{...t,index:i}]));
   let best=null,rank=-Infinity;
   for(const c of from.clips){
    if(!eligible(c)||c.at>f||end(c)<=f)continue;
    const t=rows.get(c.track);
    if(c.kind==='audio'?t.mute||c.mute:t.hidden||c.hidden||!cameraPicture(from.angles,c.track,f))continue;
    const score=c.id===wanted?1000:c.kind==='audio'?-1:t.index;
    if(score>rank){best=c;rank=score;}
   }
   // Show the frame on screen now. Slow motion holds each one, so round down.
   return best?clamp(Math.floor((sourceAt(best,f,fp)+best.recordOffset)*tp+.001),0,max):frameAt(f/fp);
  }
  // Nothing moved since comparing, so go back to the very same frame.
  if(integer(wanted,0,max)&&isoCompare(target,wanted,from,chosen)===frame)return wanted;
  const when=frame/fp;
  let destination=frameAt(when),distance=Infinity;
  for(const c of target.clips){
   if(!eligible(c)||c.speed===0)continue;
   const p=frames((when-c.recordOffset-(c.src||0))/(c.speed??1),tp);
   if(p<0||p>=c.n)continue;
   const at=c.reverse?end(c)-1-p:c.at+p,delta=Math.abs(at-(wanted??destination));
   if(delta<distance){destination=at;distance=delta;}
  }
  return clamp(destination,0,max);
 }
 // Where a stretch of the take is in this edit now. A mix is followed first,
 // since a camera can't show where its own gap went.
 function isoPlaces(data,item){
  const fps=rate(data.rate),total=duration(data);
  const span=Math.max(item.duration||0,1/fps),until=item.at+span;
  if(isoMeta(data)?.role==='program'){
   const at=clamp(frames(item.at,fps),0,Math.max(0,total-1));
   return total?[{at,until:clamp(frames(until,fps),at+1,total)}]:[];
  }
  const tracks=new Map(data.tracks.map(t=>[t.id,t])),rows=new Map(),own=[];
  for(const c of data.clips){
   if(!c.asset||c.speed===0||!finite(c.recordOffset,-LIMIT,LIMIT))continue;
   const local=when=>frames((when-c.recordOffset-(c.src||0))/(c.speed??1),fps);
   const first=local(item.at),last=local(until);
   if(item.source&&c.captureSource===item.source){own.push([c,first,last]);continue;}
   if(!rows.has(c.track))rows.set(c.track,[]);
   const a=clamp(first,0,c.n),b=clamp(last,0,c.n);
   if(a<b)rows.get(c.track).push(c.reverse?{at:end(c)-b,until:end(c)-a}:{at:c.at+a,until:c.at+b});
  }
  const rank=id=>{const t=tracks.get(id);return t?.captureBus?(t.mute?1:0):2;};
  let found=[...rows].sort((a,b)=>rank(a[0])-rank(b[0])).find(([,list])=>list.length)?.[1]||[];
  // Nothing else was recorded, so measure from this layer's own edges.
  if(!rows.size)found=own.flatMap(([c,first,last])=>{
   if(Math.abs(first-c.n)<2)return [{at:end(c),until:Math.min(total,end(c)+frames(span,fps))}];
   if(Math.abs(last)<2)return [{at:Math.max(0,c.at-frames(span,fps)),until:c.at}];
   return first>=0&&first<c.n?[{at:c.at+first,until:Math.min(end(c),c.at+Math.max(first+1,last))}]:[];
  }).filter(p=>p.at<p.until);
  const places=[];
  for(const p of found.sort((a,b)=>a.at-b.at)){
   const prior=places.at(-1);
   if(prior&&p.at<=prior.until)prior.until=Math.max(prior.until,p.until);else places.push({...p});
  }
  return places;
 }
 // What still needs a look. Removing a layer takes its issues along and undo
 // brings both back. The program has no layers, so it asks the edit beside it.
 function isoIssues(data,layers=data){
  const c=isoMeta(data),used=new Map();
  if(!Array.isArray(c?.omissions))return [];
  for(const clip of layers?.clips||[])if(clip.captureSource)used.set(clip.captureSource,clip.name);
  // Edits from older versions kept a name only.
  const named=name=>{const keys=[...used].filter(row=>row[1]===name);return keys.length===1?keys[0][0]:null;};
  return c.omissions.flatMap((o,index)=>{
   if(!o||!finite(o.at,0,LIMIT)||layers&&o.source&&!used.has(o.source))return [];
   const item={...o,index,source:o.source||named(o.name),gap:o.duration>1.5/rate(data.rate)};
   return [{...item,places:isoPlaces(data,item)}];
  });
 }
 function sessionAngles(data,layers,config){
  const tracks=data.tracks.filter((t,i)=>layers[i]?.angle===true).map(t=>t.id);
  if(!config&&tracks.length<2)return;
  const byLayer=i=>{
   require(integer(i,0,layers.length-1)&&layers[i]?.angle===true,'Choose the layer number of a recorded camera.');
   return data.tracks[i].id;
  };
  const master=config?.master==null?null:byLayer(config.master);
  const cuts=(config?.cuts||[]).map(c=>({at:frames(c.start,rate(data.rate)),track:byLayer(c.layer)}));
  cameras(data,tracks,master,cuts);
 }
 function cameraIndex(a,at){
  let lo=0,hi=a.cuts.length;
  while(lo<hi){const mid=(lo+hi)>>1;if(a.cuts[mid].at<=at)lo=mid+1;else hi=mid;}
  return Math.max(0,lo-1);
 }
 function activeCamera(a,at){return a?a.cuts[cameraIndex(a,at)].track:null;}
 function cameraPicture(a,track,at){return !a||!a.tracks.includes(track)||activeCamera(a,at)===track;}
 function cameraSound(a,track){return !a?.master||!a.tracks.includes(track)||a.master===track;}
 function cameraChoices(data,frame){
  const a=data.angles;if(!a)return [];
  const active=activeCamera(a,frame),visible=new Set(data.tracks.filter(t=>!t.hidden).map(t=>t.id));
  const linked=new Set(data.assets.filter(permitted).map(v=>v.id)),ready=new Set();
  for(const c of data.clips)if(c.kind==='video'&&!c.hidden&&visible.has(c.track)&&linked.has(c.asset)&&
    c.at<=frame&&end(c)>frame)ready.add(c.track);
  return a.tracks.map((id,i)=>({id,index:i+1,master:id===a.master,active:id===active,available:ready.has(id)}));
 }
 function cameraRegions(a,first,last){
  const out=[];if(!a)return out;
  for(let i=cameraIndex(a,first);i<a.cuts.length&&a.cuts[i].at<last;i++){
   const start=Math.max(first,a.cuts[i].at),end=Math.min(last,a.cuts[i+1]?.at??last);
   const track=a.cuts[i].track;
   if(out.at(-1)?.track===track)out.at(-1).end=end;
   else if(end>start)out.push({start,end,track});
  }
  return out;
 }
 function switchCamera(data,track,frame){
  const a=data.angles;
  require(a?.tracks.includes(track),'Choose a camera in this movie.');
  require(integer(frame,0,duration(data)-1),'Move the playhead inside the movie.');
  require(!get(data.tracks,track).hidden&&data.clips.some(c=>c.track===track&&c.kind==='video'&&!c.hidden&&c.at<=frame&&end(c)>frame),
    'There is no camera picture on that frame.');
  data.angles={...a,cuts:sortedCuts([...a.cuts,{at:frame,track}])};
 }
 function removeSwitch(data,frame){
  require(data.angles&&frame>0,'Pick a replacement for the first camera.');
  data.angles={...data.angles,cuts:data.angles.cuts.filter(p=>p.at!==frame)};
 }
 function spliceAngles(data,start,finish,delta){
  const a=data.angles;
  if(!a||!delta)return;
  const after=activeCamera(a,finish);
  const cuts=a.cuts.filter(c=>c.at<start||c.at>=finish).map(c=>c.at>=finish?{at:c.at+delta,track:c.track}:c);
  if(finish>start&&after)cuts.push({at:start,track:after});
  data.angles={...a,cuts:sortedCuts([{at:0,track:a.cuts[0].track},...cuts])};
 }
 function shiftAngles(data,cut,offset){
  const a=data.angles;
  if(!a||!offset)return;
  data.angles={...a,cuts:sortedCuts(a.cuts.map(c=>c.at>=cut&&c.at>0?{at:Math.max(0,c.at+offset),track:c.track}:c))};
 }
 function projected(data){
  const a=data.angles;
  if(!a)return data;
  validateAngles(data);
  const fps=rate(data.rate),assets=new Map(data.assets.map(s=>[s.id,s])),clips=[];
  const append=c=>{require(clips.length<20000,'Split the angle edit into shorter sequences.');clips.push(c);};
  for(const c of data.clips){
   if(!a.tracks.includes(c.track)){append(c);continue;}
   const sound=cameraSound(a,c.track)&&!c.mute&&assets.get(c.asset)?.audio?.length&&c.speed!==0;
   if(c.kind==='audio'){if(sound)append(c);continue;}
   const spans=c.hidden?[]:cameraRegions(a,c.at,end(c)).filter(s=>s.track===c.track);
   if(spans.length===1&&spans[0].start===c.at&&spans[0].end===end(c)){
    append(sound?c:{...c,mute:true});continue;
   }
   if(sound)append({...c,id:uid(),kind:'audio',hidden:true});
   for(const span of spans)append({...trimClip(c,span.start,span.end,fps),id:uid(),mute:true});
  }
  const result={...data,clips};delete result.angles;
  // Preserve trailing gaps even if all selected camera lanes end sooner.
  const total=duration(data);
  if(duration(result)<total){
   const pad=titleClip(data,a.tracks[0],total-1,'','solid',1/fps);append({...pad,hidden:true});
  }
  return validate(result);
 }
 // Analyze the same projected edit the encoder will read. A voice stem can
 // still be delivered when an unrelated camera recording is offline.
 function delivery(data,choice,range,bus='mix'){
  const assets=new Map(data.assets.map(a=>[a.id,a]));
  const tracks=new Map(data.tracks.map(t=>[t.id,t]));
  const solo=data.tracks.some(t=>t.solo);
  const sources=new Set(),voices=new Set(),rolesUsed=new Set();
  const archive=choice.action==='archive',exchange=choice.action==='write';
  const captions=exchange&&['srt','vtt'].includes(choice.id);
  let sound=false,cues=false;
  for(const c of data.clips){
   const t=tracks.get(c.track),a=assets.get(c.asset);
   if(captions){
    if(c.kind==='caption'&&!t.hidden&&!c.hidden)cues=true;
    continue;
   }
   if(!a)continue;
   if(exchange||archive){sources.add(a.id);continue;}
   const hasSound=c.kind==='audio'||c.kind==='video'&&a.audio?.length;
   if(hasSound){voices.add(t.id);rolesUsed.add(t.role);}
   if(c.at>=range[1]||end(c)<=range[0])continue;
   const visible=choice.video&&c.kind!=='audio'&&!c.hidden&&!t.hidden;
   const audible=choice.audio&&hasSound&&!c.mute&&!t.mute&&c.speed!==0&&(!solo||t.solo)&&
    (bus==='mix'||bus==='role:'+t.role||bus==='track:'+t.id);
   if(audible)sound=true;
   if(visible||audible)sources.add(a.id);
  }
  if(archive)for(const id of assets.keys())sources.add(id);
  const routes=[['mix','Main mix']];
  for(const [key,title] of Object.entries(roles))if(rolesUsed.has(key))routes.push(['role:'+key,'Role · '+title]);
  for(const t of data.tracks)if(voices.has(t.id))routes.push(['track:'+t.id,'Track · '+t.name]);
  const missing=data.assets.filter(a=>sources.has(a.id)&&!permitted(a));
  const issue=missing.length?'':choice.audio&&!choice.video&&!sound?'No audible clips in this range. Check the sound source, mute and solo settings.':
   captions&&!cues?'Add a visible caption before exporting subtitles.':'';
  return {sources,routes,missing,issue,sound};
 }
 function trackList(data){
  const map=new Map(data.tracks.map(t=>[t.id,{...t,clips:[]}]));
  for(const c of data.clips)map.get(c.track)?.clips.push(c);
  for(const t of map.values())t.clips.sort((a,b)=>a.at-b.at);
  return [...map.values()];
 }
 function grade(data,id,values){return patchClip(data,id,{grade:{...values}});}
 function sequence(snapshot){
  let data=validate(snapshot?copy(snapshot):fresh(),true);
  let undo=[],redo=[],current=uid(),selected=null,at=0,gesture=null,dirty=null;
  let measured=null,total=0;
  // While the movie is shared, `link` keeps the steps instead: undo takes back only what this person did.
  // `own` changes only with this person's own changes, so a file picker that waits does not mind what others do.
  let link=null,again=null,own=current;
  const moved=()=>{own=current=uid();};
  // Edits copy only changed rows. Unchanged clips, frame metadata and file grants
  // are shared across snapshots. Waveforms and media objects are outside history.
  function capture(){return {data,selected,at,revision:current};}
  function apply(s){
   data=s.data;selected=s.selected;at=s.at;own=current=s.revision;
  }
  function draft(){
   const next={...data,tracks:data.tracks.slice(),clips:data.clips.slice(),assets:data.assets.slice(),markers:(data.markers||[]).slice()};
   whole.set(next,[]);
   return next;
  }
  const send=(name,before,after,coalesce='')=>{
   data=link.commit(name,before.data,after,{coalesce,hints:whole.get(after)||[],at:{selected:before.selected,at:before.at}});
  };
  function mutate(name,fn,coalesce=''){
   require(isoMeta(data)?.role!=='program','This is the original program. Switch to the layers or duplicate the edit.');
   require(!gesture,'Finish the current drag first.');
   const before=capture(),after=draft(),next=fn(after);
   validate(after);
   data=after;
   if(typeof next==='string'&&get(data.clips,next))selected=next;
   if(!get(data.clips,selected))selected=null;
   if(link)send(name,before,after,coalesce);
   else if(!coalesce||undo.at(-1)?.coalesce!==coalesce||performance.now()-undo.at(-1).stamp>600){
    undo.push({...before,name,coalesce,stamp:performance.now()});
    if(undo.length>80)undo.shift();
   }else undo.at(-1).stamp=performance.now();
   moved();redo=[];dirty=name;
   return next;
  }
  function begin(name){
   require(isoMeta(data)?.role!=='program','This is the original program. Switch to the layers or duplicate the edit.');
   require(!gesture,'Finish the current drag first.');
   gesture={...capture(),name};again=null;
  }
  function drag(fn){
   require(gesture,'Start a drag first.');
   again=fn;apply(gesture);const after=draft();fn(after);
   data=after;
  }
  function finish(commit=true){
   if(!gesture)return false;
   const orig=gesture;gesture=null;again=null;
   if(!commit||orig.data===data){apply(orig);return false;}
   try{validate(data);}catch(e){apply(orig);throw e;}
   if(link)send(orig.name,orig,data);
   else{undo.push({...orig,stamp:performance.now()});if(undo.length>80)undo.shift();}
   moved();redo=[];dirty=orig.name;
   return true;
  }
  function history(forward=false){
   if(gesture)finish(false);
   if(link)return linked(forward);
   const src=forward?redo:undo,dest=forward?undo:redo;
   if(!src.length)return '';
   const item=src.pop();
   dest.push({...capture(),name:item.name,stamp:0});
   apply(item);dirty=item.name;
   return item.name;
  }
  function linked(forward){
   const done=link.history(forward,{selected,at});
   if(!done)return '';
   if(done.why)throw Error(done.why);
   data=done.data;at=done.at.at??at;selected=get(data.clips,done.at.selected)?.id||null;
   moved();dirty=done.name;
   return done.name;
  }
  // Somebody else changed the movie. A drag that is under way goes on, on the new state.
  function receive(next,move=null){
   if(move)at=move(at);
   const before=own;
   if(gesture){
    const fn=again;
    gesture={...gesture,data:next,at:move?move(gesture.at):gesture.at,revision:uid()};apply(gesture);
    try{if(fn)drag(fn);}catch{finish(false);}
   }else data=next;
   if(!get(data.clips,selected))selected=null;
   current=uid();own=before;
  }
  return {
   get shared(){return !!link;},receive,
   share(next){
    require(!gesture,'Finish the current drag first.');
    const steps=undo;
    link=next;undo=[];redo=[];data=link.start(data,steps);moved();
   },
   unshare(){
    if(!link)return;
    if(gesture)finish(false);
    undo=link.stop().map(s=>({...s,revision:uid(),coalesce:'',stamp:0}));redo=[];link=null;
   },
   get data(){return data;},get fps(){return rate(data.rate);},get duration(){if(measured!==data){measured=data;total=duration(data);}return total;},
   get at(){return at;},set at(value){at=clamp(Math.round(value),0,Math.floor(rate(data.rate)*LIMIT));},
   get selected(){return selected;},set selected(key){selected=get(data.clips,key)?.id||null;},
   get clip(){return get(data.clips,selected);},get revision(){return current;},get mine(){return link?own:current;},get busy(){return !!gesture;},
   get pending(){return dirty;},get undoLabel(){return link?link.label(false):undo.at(-1)?.name||'';},get redoLabel(){return link?link.label(true):redo.at(-1)?.name||'';},
   mutate,begin,drag,finish,history,markSaved(){dirty=null;},
   serialize(){return gesture?.data||data;},
   unrecorded(fn){
    require(!gesture,'Finish the current drag first.');
    const update=old=>{const next={...old,assets:old.assets.slice()};fn(next);return next;};
    data=update(data);if(link)data=link.local(data);for(const s of [...undo,...redo])s.data=update(s.data);
    // A fresh permission check invalidates any outstanding remote proposals.
    moved();
   },
   load(next){
    require(!link,'Stop working together before opening another edit here.');
    data=validate(copy(next),true);selected=null;at=0;undo=[];redo=[];gesture=null;dirty=null;moved();
   },
  };
 }
 function context(seq){
  const data=seq.data,fps=seq.fps,toSec=n=>toSeconds(n,fps);
  const byId=new Map(data.tracks.map(t=>[t.id,t]));
  const nearby=[...data.clips].sort((a,b)=>Math.abs(a.at-seq.at)-Math.abs(b.at-seq.at));
  const ordered=seq.clip?[seq.clip,...nearby.filter(c=>c.id!==seq.selected)]:nearby;
  return {fps,duration:toSec(seq.duration),at:toSec(seq.at),selected:seq.selected,revision:seq.revision,clipCount:data.clips.length,
   cameras:cameraChoices(data,Math.min(seq.at,Math.max(0,seq.duration-1))),
   assets:data.assets.filter(permitted).slice(0,120).map(a=>({
    id:a.id,kind:a.kind,duration:a.duration,
    ...(integer(a.width,1,16384)&&integer(a.height,1,16384)?{width:a.width,height:a.height}:{})
   })),
   clips:ordered.slice(0,60).map(c=>{
    const t=byId.get(c.track);
    return {id:c.id,kind:c.kind,role:t.role,start:toSec(c.at),end:toSec(end(c)),mute:!!(t.mute||c.mute||!cameraSound(data.angles,t.id)),
     hidden:!!(t.hidden||c.hidden),speed:c.speed??1,gain:c.gain||0,locked:!!t.locked};
   })};
 }
 function execute(seq,a){
  const clip=a.clip?get(seq.data.clips,a.clip):seq.clip,point=v=>frames(v,seq.fps);
  const verify=(value,low,high,name)=>{require(finite(value,low,high),'Choose a valid '+name+'.');return value;};
  const at=a.at==null?seq.at:point(verify(a.at,0,LIMIT,'time'));
  const value=(low,high,name)=>verify(a.value,low,high,name);
  const seconds=(n=4)=>a.duration==null?n:verify(a.duration,.01,LIMIT,'duration');
  const set=(name,patch)=>seq.mutate(name,data=>patchClip(data,clip.id,patch));
  if(a.clip)require(clip,'Select an existing timeline clip.');
  if(a.op==='summary')return 'The edit has '+seq.data.clips.length+' clips across '+seq.data.tracks.length+' tracks. It runs '+toSeconds(seq.duration,seq.fps)+' seconds.';
  if(a.op==='seek'){seq.at=at;return 'Moved to '+timecode(seq.at,seq.fps)+'.';}
  if(a.op==='undo'||a.op==='redo'){
   const name=seq.history(a.op==='redo');
   require(name,'There are no more movie edits to '+a.op+'.');
   return (a.op==='undo'?'Undid ':'Restored ')+name.toLowerCase()+'.';
  }
  if(a.op==='camera'){
   const frame=a.at==null?Math.min(at,seq.duration-1):at;
   require(integer(frame,0,seq.duration-1),'Choose a frame inside the recorded movie.');
   const angle=cameraChoices(seq.data,frame).find(c=>c.id===a.track);
   require(angle?.available,'Choose a camera with a linked picture at this time.');
   seq.mutate('Change camera',d=>switchCamera(d,angle.id,frame));seq.at=frame;
   return 'Cut to camera '+angle.index+' at '+timecode(frame,seq.fps)+'. The sound mix is unchanged.';
  }
  if(a.op==='place'){
   require(safe(a.asset),'Choose a file from this movie’s media library.');
   seq.mutate('Place media',data=>place(data,a.asset,at,a.track));seq.at=at;
   return 'Placed the '+seq.clip.kind+' at '+timecode(at,seq.fps)+'.';
  }
  if(a.op==='title'||a.op==='caption'){
   const text=clean(a.text,1000).trim();
   require(text,'What should the text say?');
   const color=a.color||'#FFFFFF';
   require(/^#[0-9a-f]{6}$/i.test(color),'Choose a text color.');
   seq.mutate('Add '+a.op,data=>{
    const layer=titleClip(data,null,at,text,a.op,seconds());
    layer.track=placementTrack(data,'title',at,layer.n);
    return insert(data,{...layer,color});
   });
   seq.at=at;
   return 'Added the '+a.op+' at '+timecode(at,seq.fps)+'.';
  }
  if(a.op==='duck'){
   require(a.enabled==null||typeof a.enabled==='boolean','Choose whether to lower music.');
   const enabled=a.enabled!==false;
   seq.mutate('Music ducking',d=>{d.duck=enabled;});
   return enabled?'Music will lower under dialogue on the mix.':'Music ducking is off.';
  }
  require(clip,'Select a clip on the movie timeline.');
  if(a.op==='select'){seq.selected=clip.id;seq.at=clip.at;return 'Selected the clip at '+timecode(clip.at,seq.fps)+'.';}
  if(a.op==='content'){
   require(['title','caption'].includes(clip.kind),'Select a title or caption.');
   const color=a.color??clip.color,text=clean(a.text??clip.text,1000).trim();
   require(text&&/^#[0-9a-f]{6}$/i.test(color),'Choose a visible text color and label.');
   set('Edit '+clip.kind,{text,color});return 'Updated the '+clip.kind+'.';
  }
  if(a.op==='swap'){
   const source=linkedSource(seq.data,a.asset);
   require(source.kind===clip.kind&&(!clip.audioTrack||source.audio?.length>clip.audioTrack),'Choose matching picture and sound.');
   set('Replace clip media',{asset:source.id});return 'Replaced the source for this placement. The original is still in Media.';
  }
  if(a.op==='slip'){
   const delta=point(value(-LIMIT,LIMIT,'source offset'));
   require(['audio','video'].includes(clip.kind)&&delta,'Select a clip and a source offset of at least one frame.');
   seq.mutate('Slip source',data=>trim(data,clip.id,clip.at+delta,end(clip)+delta,'slip'));
   return 'Shifted the source by '+toSeconds(delta,seq.fps)+' seconds without moving the edit.';
  }
  if(a.op==='ripple'){
   seq.mutate('Ripple delete',data=>remove(data,clip.id,true));
   seq.at=Math.min(clip.at,seq.duration);return 'Closed the selected time across all tracks.';
  }
  if(a.op==='split'){
   seq.mutate('Split clip',data=>splitGroup(data,clip.id,at));seq.at=at;
   return 'Split at '+timecode(at,seq.fps)+'.';
  }
  if(a.op==='trim'){
   const start=a.start==null?clip.at:point(verify(a.start,0,LIMIT,'start')),last=a.end==null?end(clip):point(verify(a.end,0,LIMIT,'end'));
   seq.mutate('Trim clip',data=>trim(data,clip.id,start,last));seq.at=start;
   return 'Trimmed the clip to '+toSeconds(last-start,seq.fps)+' seconds.';
  }
  if(a.op==='move'){seq.mutate('Move clip',data=>move(data,clip.id,at));seq.at=at;return 'Moved the clip to '+timecode(at,seq.fps)+'.';}
  if(a.op==='speed'){
   const speed=value(0,8,'speed');
   require(['audio','video'].includes(clip.kind),'Select a video or sound clip.');
   seq.mutate('Change speed',data=>retime(data,clip.id,speed));
   return speed===0?'Held the first frame.':'Playback speed is '+speed+'×.';
  }
  if(a.op==='gain'||a.op==='mute')require(get(seq.data.assets,clip.asset)?.audio?.length,'Select a clip with sound.');
  if(a.op==='hide')require(visKinds.includes(clip.kind),'Select a picture, title or graphic.');
  if(a.op==='gain'){const gain=value(-60,18,'sound level');set('Adjust clip volume',{gain});return 'Clip gain is '+gain+' dB.';}
  if(a.op==='mute'||a.op==='hide'){
   require(a.enabled==null||typeof a.enabled==='boolean','Choose whether to enable this setting.');
   const enabled=a.enabled!==false,mute=a.op==='mute';
   set(mute?'Mute clip':'Hide clip',{[mute?'mute':'hidden']:enabled});
   return mute?enabled?'Muted the clip.':'Restored the sound.':enabled?'Hid the picture.':'Restored the picture.';
  }
  if(a.op==='fade'){
   const n=Math.min(clip.n,point(seconds(.5)));
   set('Fade clip',{fadeIn:n,fadeOut:n,audioIn:n,audioOut:n});
   return 'Set both fades to '+toSeconds(n,seq.fps)+' seconds.';
  }
  if(a.op==='grade'){
   require(['video','image'].includes(clip.kind),'Select video or a still for color adjustment.');
   const exposure=value(-2,2,'exposure');
   set('Adjust exposure',{grade:{...clip.grade,exposure}});
   return 'Exposure is '+exposure+'.';
  }
  if(a.op==='remove'){seq.mutate('Remove clip',data=>remove(data,clip.id));return 'Removed the timeline placement. The source is still in the library.';}
  throw Error('Choose an available movie edit.');
 }
 return {FORM,LIMIT,rates,roles,kinds,visKinds,safe,clean,clamp,uid,copy,end,sourceLength,sourceAt,fitsMedia,previewTime,rate,nearest,toSeconds,frames,
  finite,integer,require,get,takeName,takeLabel,ownName,keyMap,keyOverride,chord,timecode,parse,track,fresh,duration,titleClip,assetClip,validate,sample,fit,amount,previewGain,voicePeak,duckGain,pauseRegions,geometry,trimClip,
  splitAt,patchClip,updateTrack,group,splitGroup,move,trim,splice,insert,captureClips,pasteClips,remove,detach,retime,addKey,clearKey,transition,sceneSize,
  placeAnimation,attach,unlinkNest,moveNest,assertNest,addCameras,ISO,isolatedPaths,isolatedPlan,isoMeta,isoMatch,isoListen,isoRemove,isoCopy,isoCompare,isoIssues,sessionAngles,angleTracks,cameras,cameraIndex,activeCamera,cameraPicture,cameraSound,cameraRegions,switchCamera,removeSwitch,projected,delivery,mediaCache,
  addTrack,target,place,placement,placementTrack,groupSelection,trackList,grade,sequence,context,execute};
})();
if(typeof module!=='undefined'&&module.exports)module.exports=movieModel;
