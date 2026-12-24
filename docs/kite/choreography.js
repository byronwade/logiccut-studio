'use strict';
// Animation time is an integer one-based frame in the source take. Edits
// return a new value so a rejected edit never changes a character's pose.
const motionScore=(()=>{
 const tracks=['keys','face','reach','track'];
 const names={walk:'Walk',wave:'Wave',look:'Look',nod:'Nod',jump:'Jump',bow:'Bow',spin:'Turn',clap:'Clap',point:'Point',run:'Run',dance:'Dance',lean:'Lean',idle:'Breathe',still:'Hold'};
 const times={walk:2,wave:1.5,look:1,nod:1,jump:1,bow:1.5,spin:1.5,clap:1.25,point:1.5,run:1.5,dance:2,lean:1,idle:2,still:1};
 const ease={smooth:'Ease in & out',linear:'Linear',in:'Ease in',out:'Ease out',hold:'Hold'};
 const tracksMax={keys:128,reach:64,face:128,track:128};
 const cp=v=>structuredClone(v);
 const clamp=(x,a,b)=>Math.min(b,Math.max(a,x));
 const size=c=>c.end-c.start+1,count=v=>v.seconds*v.fps,zero=()=>[0,0,0];
 const finite=(n,a,b)=>Number.isFinite(n)&&n>=a&&n<=b;
 const vec=p=>Array.isArray(p)&&p.length===3&&p.every(x=>finite(x,-10,10));
 const cueId=()=>'m-'+crypto.randomUUID();
 const duration=(name,fps)=>Math.max(2,Math.round((times[name]||1)*fps));
 const cap=v=>Math.min(15,Math.floor(1300000000/(v.width*v.width*9/16*v.fps)));
 const allowed=new Set('id action start end from to strength cycles ease blend side gaze phaseIn phaseOut phaseFrames gesture'.split(' '));
 const pick=(v,choices)=>v===undefined||choices.includes(v);
 const rank=(a,b)=>a.frame-b.frame;
 const identity=(track,k)=>track==='keys'?k.bone+'-'+(k.axis||'z'):track==='reach'?k.side:track;
 const gestureNames=['wave','point','clap','nod','look'];
 const gestureFields=new Set('offset length action strength cycles ease blend side gaze phaseIn phaseOut phaseFrames'.split(' '));
 function checkGesture(g,frames){
  if(!g||typeof g!=='object'||Array.isArray(g)||!gestureNames.includes(g.action)||Object.keys(g).some(k=>!gestureFields.has(k))||
   !Number.isInteger(g.offset)||g.offset<0||!Number.isInteger(g.length)||g.length<=0||g.offset+g.length>frames||
   !finite(g.strength??1,0,2)||!finite(g.cycles??1,.25,12)||!Number.isInteger(g.blend??0)||!finite(g.blend??0,0,60)||
   !pick(g.ease,Object.keys(ease))||!pick(g.side,['L','R','both'])||!pick(g.gaze,['left','right','camera','up','down'])||
   !Number.isInteger(g.phaseFrames??1)||!finite(g.phaseFrames??1,1,450)||!finite(g.phaseIn??0,0,1)||!finite(g.phaseOut??1,g.phaseIn??0,1))throw Error('Keep the gesture inside its main action.');
 }
 function gestureSpan(c){
  const g=c.gesture;if(!g)return null;
  const start=c.start+g.offset;
  return {...g,start,end:start+g.length-1};
 }
 function envelope(c){return c.phaseFrames??clamp(Math.round((size(c)-1)/((c.phaseOut??1)-(c.phaseIn??0)||1))+1,1,450);}
 function sliced(before,c){
  if(size(c)===1)c.phaseFrames=envelope(before);
  const clip=gestureSpan(before);
  if(!clip)return c;
  const start=Math.max(c.start,clip.start),end=Math.min(c.end,clip.end);
  if(start>end){delete c.gesture;return c;}
  const pose=f=>clip.length===1?((clip.phaseIn??0)+(clip.phaseOut??1))/2:phase(clip,f);
  c.gesture={...before.gesture,offset:start-c.start,length:end-start+1,phaseIn:pose(start),phaseOut:pose(end)};
  if(start===end)c.gesture.phaseFrames=envelope(clip);
  return c;
 }
 function stretch(before,c){
  if(size(c)>1)delete c.phaseFrames;
  if(!before.gesture)return c;
  const old=before.gesture,scale=size(c)/size(before);
  const offset=clamp(Math.round(old.offset*scale),0,size(c)-1);
  c.gesture={...old,offset,length:clamp(Math.round((old.offset+old.length)*scale)-offset,1,size(c)-offset)};
  return c;
 }
 function resample(source,seconds,fps){
  const raw=cp(source),previous=count(raw),next=seconds*fps;
  const frame=n=>Math.max(1,Math.round((n-1)*(next-1)/Math.max(1,previous-1))+1);
  raw.seconds=seconds;raw.fps=fps;
  for(const k of tracks)for(const item of raw[k]||[])item.frame=frame(item.frame);
  let cursor=1;
  raw.sequence=(raw.sequence||[]).map(clip=>{
   const start=Math.max(cursor,frame(clip.start)),end=Math.max(start,frame(clip.end));
   cursor=end+1;
   return stretch(clip,{...clip,start,end});
  });
  if(['rig3d','rig2d'].includes(raw.subject)){
   const width=raw.width;raw.width=640;validate(raw);raw.width=width;
  }
  return {draft:raw,frame};
 }
 function validate(v){
  if(!['rig2d','rig3d'].includes(v.subject))throw Error('Choose a character to direct a performance.');
  if(![12,24,25,30].includes(v.fps)||!Number.isInteger(v.seconds)||!finite(v.seconds,1,15))throw Error('Use a take between one and fifteen seconds.');
  if(!Number.isSafeInteger(v.width)||v.seconds>cap(v))throw Error('Use a smaller preview size or split this performance into shorter takes.');
  if(!Array.isArray(v.sequence)||v.sequence.length>48)throw Error('Use up to 48 actions in a take.');
  const ids=new Set();let last=0;
  for(const c of v.sequence){
   if(!c||Object.keys(c).some(k=>!allowed.has(k))||typeof c.id!=='string'||!/^[A-Za-z0-9-]{1,40}$/.test(c.id)||ids.has(c.id)||!Object.hasOwn(names,c.action))throw Error('Choose a supported action with its own clip ID.');
   if(!Number.isInteger(c.start)||!Number.isInteger(c.end)||c.start<=last||c.start>c.end||c.end>count(v))throw Error('Keep actions in time order, inside the take and separated on the body track.');
   if(!vec(c.from??zero())||!vec(c.to??zero())||!finite(c.strength??1,0,2)||!finite(c.cycles??1,.25,12)||
    !Number.isInteger(c.blend??0)||!finite(c.blend??0,0,60)||!pick(c.ease,Object.keys(ease))||
    !pick(c.side,['L','R','both'])||!pick(c.gaze,['left','right','camera','up','down'])||
    !Number.isInteger(c.phaseFrames??1)||!finite(c.phaseFrames??1,1,450)||!finite(c.phaseIn??0,0,1)||!finite(c.phaseOut??1,c.phaseIn??0,1))throw Error('Check the action range, position and timing.');
   if(c.gesture!==undefined)checkGesture(c.gesture,size(c));
   ids.add(c.id);last=c.end;
  }
  for(const k of tracks){
   const a=v[k]||[];if(!Array.isArray(a)||a.length>tracksMax[k])throw Error('This take has too many keys on one track. Shorten the take.');
   const seen=new Set();
   for(const r of a){
    if(!Number.isInteger(r?.frame)||!finite(r.frame,1,count(v)))throw Error('A keyframe would leave the shot.');
    const hash=r.frame+'|'+identity(k,r);
    if(seen.has(hash))throw Error('Two keys would land on the same frame. Move one first.');
    seen.add(hash);
   }
  }
  return v;
 }
 function material(draft){
  const v=cp(draft);
  for(const k of tracks)v[k]??=[];
  v.sequence??=[];
  if(!v.sequence.length&&v.motion!=='still'&&Object.hasOwn(names,v.motion)){
   v.sequence=[{id:'original-'+v.motion,action:v.motion,start:1,end:count(v),from:zero(),to:zero(),strength:1,cycles:1,ease:'linear',blend:0}];
  }
  return v;
 }
 function lastFrame(v){
  return Math.max(1,v.sequence.at(-1)?.end||0,...tracks.flatMap(k=>v[k].map(key=>key.frame)));
 }
 function finish(v,trim=false){
  v.sequence.sort((a,b)=>a.start-b.start);
  v.motion='still';
  for(const k of tracks)v[k].sort(rank);
  v.seconds=Math.max(trim?1:v.seconds,Math.ceil(lastFrame(v)/v.fps));
  return validate(v);
 }
 function keyAt(v,k,data){
  const a=v[k],prior=a.findIndex(n=>n.frame===data.frame&&identity(k,n)===identity(k,data));
  if(prior>=0)a[prior]={...a[prior],...data};
  else a.push(data);
 }
 function remap(v,fn){
  for(const k of tracks)v[k]=v[k].flatMap(row=>{
   const t=fn(row.frame);
   return t===null?[]:[{...row,frame:t}];
  });
 }
 function mapFrame(n,a,b){
  return b.start+Math.round((n-a.start)*(size(b)-1)/Math.max(1,size(a)-1));
 }
 function extend(v,start,amount){
  if(!amount)return;
  for(const c of v.sequence)if(c.start>=start){c.start+=amount;c.end+=amount;}
  remap(v,n=>n>=start?n+amount:n);
 }
 function retime(v,c,length){
  if(!Number.isInteger(length)||length<1)throw Error('An action needs at least one frame.');
  const before={...c},delta=length-size(c);
  if(!delta)return;
  for(const x of v.sequence)if(x.start>before.end){x.start+=delta;x.end+=delta;}
  c.end=c.start+length-1;stretch(before,c);
  remap(v,n=>n>before.end?n+delta:n>=c.start?mapFrame(n,before,c):n);
 }
 function move(v,c,start){
  const delta=start-c.start;
  remap(v,n=>n>=c.start&&n<=c.end?n+delta:n);
  c.start+=delta;c.end+=delta;
 }
 function reorder(v,from,to){
  if(from===to)return;
  if(to<0||to>=v.sequence.length)throw Error('That action is already at the end of the track.');
  const before=cp(v.sequence);
  const gaps=before.map((c,i)=>i?c.start-before[i-1].end-1:c.start-1);
  v.sequence.splice(to,0,v.sequence.splice(from,1)[0]);
  let end=0;
  v.sequence.forEach((c,i)=>{
   const length=size(c);c.start=end+gaps[i]+1;c.end=c.start+length-1;end=c.end;
  });
  remap(v,n=>{
   const old=before.find(r=>r.start<=n&&n<=r.end);
   if(old)return mapFrame(n,old,v.sequence.find(r=>r.id===old.id));
   const gap=before.findIndex(c=>n<c.start);
   return gap===-1?n:v.sequence[gap].start-(before[gap].start-n);
  });
 }
 const phase=(c,n)=>(c.phaseIn??0)+((c.phaseOut??1)-(c.phaseIn??0))*(n-c.start)/Math.max(1,size(c)-1);
 function edit(source,action){
  const v=material(source),a=v.sequence,i=a.findIndex(r=>r.id===action.id),c=a[i];
  const n=action.frame;
  if(!c&&!['add','key','deleteKey','moveKey','replace','clear'].includes(action.op))throw Error('Select an action first.');
  let pickId=action.id;
  switch(action.op){
   case 'replace':v.sequence=cp(action.sequence);break;
   case 'gesture':{
    if(action.value==null)delete c.gesture;else c.gesture=cp(action.value);break;
   }
   case 'clear':v.sequence=[];break;
   case 'patch':{
    if(action.length!==undefined)retime(v,c,action.length);
    Object.assign(c,cp(action.change||{}));break;
   }
   case 'move':move(v,c,n);break;
   case 'resize':retime(v,c,action.length);break;
   case 'reorder':reorder(v,i,action.index);break;
   case 'roll':{
    const next=a[i+1];if(!next||next.start!==c.end+1||n<c.start||n>=next.end)throw Error('Roll the cut between adjacent actions.');
    const oldC={...c},oldNext={...next};
    c.end=n;next.start=n+1;stretch(oldC,c);stretch(oldNext,next);
    remap(v,t=>t>=oldC.start&&t<=oldC.end?mapFrame(t,oldC,c):t>=oldNext.start&&t<=oldNext.end?mapFrame(t,oldNext,next):t);
    break;
   }
   case 'trim':{
    const left=action.start??c.start,right=action.end??c.end;
    if(left<c.start||right>c.end||left>right)throw Error('Trim within the selected action.');
    const phaseIn=phase(c,left),phaseOut=phase(c,right);
    const prior={...c};c.start=left;c.end=right;c.phaseIn=phaseIn;c.phaseOut=phaseOut;sliced(prior,c);break;
   }
   case 'split':{
    if(!Number.isInteger(n)||n<=c.start||n>c.end)throw Error('Place the playhead inside the action you want to cut.');
    const right={...cp(c),id:cueId(),start:n,phaseIn:phase(c,n)};
    const prior={...c};c.phaseOut=phase(c,n-1);c.end=n-1;sliced(prior,c);sliced(prior,right);
    a.splice(i+1,0,right);pickId=right.id;break;
   }
   case 'delete':{
    a.splice(i,1);
    if(action.ripple){
     remap(v,t=>t>=c.start&&t<=c.end?null:t);
     extend(v,c.end+1,-size(c));
    }
    pickId=a[i]?.id||a[i-1]?.id;break;
   }
   case 'add':case 'duplicate':{
    const copy=action.op==='duplicate',ref=c||a.at(-1),name=copy?c.action:action.action;
    const length=copy?size(c):action.length||duration(name,v.fps),start=ref?ref.end+1:1;
    const keys=copy?tracks.map(k=>v[k].filter(r=>r.frame>=c.start&&r.frame<=c.end).map(r=>({...cp(r),frame:r.frame+length}))):[];
    extend(v,start,length);
    if(copy)tracks.forEach((k,index)=>v[k].push(...keys[index]));
    const from=ref?.to||ref?.from||zero();
    let next=copy?cp(c):{action:name,from:cp(from),to:cp(from),cycles:1,strength:1,blend:Math.min(4,Math.floor(length/4)),ease:'smooth'};
    pickId=cueId();Object.assign(next,{id:pickId,start,end:start+length-1});
    a.push(next);break;
   }
   case 'key':if(!tracks.includes(action.track))throw Error('Choose a known track.');keyAt(v,action.track,cp(action.key));break;
   case 'moveKey':case 'deleteKey':{
    const rows=v[action.track];
    if(!tracks.includes(action.track)||!rows[action.index])throw Error('Choose a key on this track.');
    if(action.op==='moveKey')rows[action.index].frame=n;else rows.splice(action.index,1);
    break;
   }
   default:throw Error('Unknown performance edit.');
  }
  return {draft:finish(v,action.ripple||action.fit),selected:pickId};
 }
 // Direct, predictable edits remain available offline. Anything outside this
 // grammar can go to the connected model as a proposal for the current take.
 const words={
  walk:/\b(?:walk(?:s|ing)?|stride(?:s)?|stroll(?:s|ing)?|enters?|steps? in|come(?:s)? in)\b/,
  run:/\b(?:run(?:s|ning)?|sprint(?:s|ing)?|jog(?:s|ging)?)\b/,
  bow:/\b(?:bow(?:s|ing)?|curtseys?)\b/,wave:/\b(?:wav(?:e|es|ing)|says? (?:hello|hi|goodbye))\b/,
  jump:/\b(?:jump(?:s|ing)?|hop(?:s|ping)?|leap(?:s|ing)?)\b/,spin:/\b(?:spin(?:s|ning)?|twirl(?:s|ing)?|turn(?:s|ing)? around)\b/,
  clap:/\b(?:clap(?:s|ping)?|applaud(?:s|ing)?)\b/,nod:/\bnod(?:s|ding)?\b/,
  look:/\b(?:look(?:s|ing)?|glanc(?:e|es|ing)|fac(?:e|es|ing) (?:the )?camera|watch(?:es)? (?:the )?(?:camera|audience))\b/,
  point:/\bpoint(?:s|ing)?\b/,dance:/\bdanc(?:e|es|ing)\b/,lean:/\blean(?:s|ing)?\b/,
  idle:/\b(?:idle|breath(?:e|es|ing)?)\b/,still:/\b(?:hold(?:s)?|wait(?:s)?|pause(?:s)?|stand(?:s)? still|freeze)\b/
 };
 const clean=raw=>raw.trim().toLowerCase().replace(/[’]/g,"'").replace(/\b(?:an?|one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve)\b(?=\s+(?:seconds?|secs?|times?|frames?)\b)/g,w=>({a:1,an:1,one:1,two:2,three:3,four:4,five:5,six:6,seven:7,eight:8,nine:9,ten:10,eleven:11,twelve:12})[w])
  .replace(/\bhalf (?:1|a) second\b/g,'.5 seconds').replace(/\b(?:waive|wavve)\b/g,'wave').replace(/\b(?:form|frm) the (left|right)\b/g,'from the $1').replace(/(\d+)-second\b/g,'$1 seconds').replace(/\s+/g,' ');
 const findWord=q=>Object.keys(words).find(k=>words[k].test(q));
 const cycles=q=>/\btwice\b(?!\s+(?:as|slower|faster|longer|shorter|the (?:speed|duration)))|twice$/i.test(q)?2:/\b(?:thrice|three times)\b/.test(q)?3:Number(q.match(/\b(\d+(?:\.\d+)?)\s*(?:times|cycles)\b/)?.[1]);
 const expression=q=>/\b(?:blink(?:s|ing)?|smil(?:e|es|ing)|grin(?:s|ning)?|wink|jaw|open (?:the |his |her |its )?mouth)\b/.test(q);
 const lens=q=>/\b(?:(?:camera|dolly|push|zoom|move) (?:slowly )?(?:in|closer|push(?:es)?|arc|tilt)|close[- ]?up|tilt (?:the )?camera|orbit (?:the )?(?:camera|actor|model)|pull back|wide shot)\b/.test(q);
 const frameAmount=(q,fps)=>{
  const m=q.match(/(?:^|\s)(\d*\.?\d+)\s*(s|secs?|seconds?|frames?|f)\b/);
  return m?Math.round(Number(m[1])*(m[2][0]==='f'?1:fps)):undefined;
 };
 const promptPattern=q=>!!(findWord(clean(q))||expression(clean(q))||lens(clean(q)));
 function faceKeys(v,q,start,end){
  const at=f=>clamp(start+Math.round((end-start)*f),start,end);
  if(/\bblink/.test(q)){
   const span=Math.max(3,Math.min(end-start,Math.round(v.fps*.16))),mid=at(.5);
   for(const [n,blink]of [[Math.max(start,mid-Math.ceil(span/2)),0],[mid,1],[Math.min(end,mid+Math.ceil(span/2)),0]])keyAt(v,'face',{frame:n,blink});
  }
  if(/\b(?:smil|grin)/.test(q)){
   for(const [n,smile]of [[start,0],[at(.26),.92],[at(.83),.92],[end,.17]])keyAt(v,'face',{frame:n,smile});
  }
  if(/\b(?:jaw|mouth)\b/.test(q)){
   for(const [n,open]of [[start,0],[at(.44),.7],[end,0]])keyAt(v,'face',{frame:n,open});
  }
 }
 function follow(v,q,c){
  const earlier=v.sequence.find(a=>a.end<c.start&&a.to),from=c.from||earlier?.to||zero(),to=c.to||from;
  if(lens(q)){
   if(/orbit|arc/.test(q))v.camera='arc';
   else if(/tilt/.test(q))v.camera='tilt';
   else if(/pull back|wide shot/.test(q)){v.camera='locked';v.lens=34;}
   else {v.camera='push';if(/close[- ]?up/.test(q))v.lens=72;}
  }
  if(/\b(?:follow|track|camera follows|pan with)\b/.test(q)){
   for(const [frame,p] of [[c.start,from],[c.end,to]])keyAt(v,'track',{frame,target:[p[0],p[1],clamp(1.36+p[2],-10,10)]});
  }
  if(expression(q))faceKeys(v,q,c.start,c.end);
 }
 function decorate(c,q){
  const reps=cycles(q);
  if(reps)c.cycles=reps;
  if(/\b(?:gently|gentle|subtle|subtly|softer|smaller)\b/.test(q))c.strength=.56;
  if(/\b(?:excited|energetic|dramatic|bigger|harder|high|broad|wildly)\b/.test(q))c.strength=1.42;
  if(/\b(?:left (?:hand|arm)|with (?:the |his |her |its )?left|left handed)\b/.test(q))c.side='L';
  if(/\b(?:right (?:hand|arm)|with (?:the |his |her |its )?right|right handed)\b/.test(q))c.side='R';
  if(/\bboth\b/.test(q))c.side='both';
  if(['look','lean','point'].includes(c.action)){
   c.gaze=q.match(/\b(?:left|right|up|down|camera)\b/)?.[0]||'camera';
   if(c.action==='point'&&!c.side&&['left','right'].includes(c.gaze))c.side=c.gaze==='left'?'R':'L';
  }
  if(/(?:constant speed|linear)/.test(q))c.ease='linear';
  else if(/ease in and out|smooth/.test(q))c.ease='smooth';
  else if(/ease in/.test(q))c.ease='in';else if(/ease out/.test(q))c.ease='out';
  if(/no blend|hard cut/.test(q))c.blend=0;
  const transition=q.match(/blend(?: for| over)? (\d+)\s*f(?:rames?)?/);
  if(transition)c.blend=Number(transition[1]);
 }
 function actionClip(q,action,start,origin,v){
  const f=v.fps,n=frameAmount(q.replace(/blend(?: for| over)? \d+\s*f(?:rames?)?/g,''),f);
  const loop=cycles(q);
  const pace=/slow(?:ly)?\b/.test(q)?1.5:/quick(?:ly)?|fast\b/.test(q)?.65:1;
  const frames=n??Math.max(3,Math.round(duration(action,f)*pace*Math.max(1,(loop||1)*.68)));
  if(frames<1)throw Error('Set each action to at least one frame.');
  const from=cp(origin),to=cp(origin),travel=action==='run'||action==='walk';
  if(travel){
   if(/from (?:off ?screen |the |stage )*left\b|(?:enter|in on) (?:the )?left\b/.test(q)){from[0]=-3.6;to[0]=0;}
   if(/from (?:off ?screen |the |stage )*right\b|(?:enter|in on) (?:the )?right\b/.test(q)){from[0]=3.6;to[0]=0;}
   const exits=/\b(?:exit|off|leave|out of)\b/.test(q);
   if(/\b(?:to |toward[s]? |off |exit |out |walk |run )(?:the |stage |screen )?right\b/.test(q))to[0]=exits?3.6:1.75;
   if(/\b(?:to |toward[s]? |off |exit |out |walk |run )(?:the |stage |screen )?left\b/.test(q))to[0]=exits?-3.6:-1.75;
   if(/\bacross\b/.test(q)){if(!/from /.test(q))from[0]=-3.55;to[0]=from[0]>0?-3.55:3.55;}
   if(/\b(?:centre|center|middle)\b/.test(q))to[0]=0;
   if(/\b(?:forward|towards? (?:the )?camera|closer)\b/.test(q))to[1]-=1.4;
   if(/\b(?:away|backwards?)\b/.test(q))to[1]+=1.4;
   const distance=q.match(/(\d*\.?\d+)\s*(?:m(?:eters?)?|metres?)\s*(left|right|forward|backwards?)\b/);
   if(distance){
    const a=['left','right'].includes(distance[2])?0:1;
    to[a]=from[a]+(/^(?:left|forward)$/.test(distance[2])?-1:1)*Number(distance[1]);
   }
  }
  const meters=Math.hypot(...to.map((n,i)=>n-from[i]));
  const c={id:cueId(),start,end:start+frames-1,from,to,action,cycles:travel?clamp(Math.round(meters/(action==='walk'?1.1:1.55))||2,1,12):1,
   strength:1,ease:travel?'linear':'smooth',blend:start===1?0:Math.min(5,Math.floor(frames/5))};
  decorate(c,q);return c;
 }
 function overlap(q){
  if(!/\b(?:while|whilst|as (?:it|he|she|they|the)|at (?:the )?same time|simultaneous(?:ly)?|during|together|and also|with a)\b/.test(q))return null;
  const kinds=Object.keys(words).filter(k=>words[k].test(q));
  if(kinds.length!==2)return null;
  const gesture=gestureNames.find(k=>kinds.includes(k));
  const base=kinds.find(k=>k!==gesture);
  if(!gesture||!base)return null;
  return {gesture,base};
 }
 function withGesture(c,name,q,fps){
  const delay=q.match(/(?:after|starting (?:at|on)|start (?:at|on)) (\d*\.?\d+) (seconds?|frames?)/);
  const offset=delay?Math.round(+delay[1]*(delay[2].startsWith('f')?1:fps)):0;
  let length=size(c)-offset;
  const active=q.split(/\b(?:while|during|at the same time|as (?:it|he|she|they|the)|whilst|and|with a)\b/).find(s=>words[name].test(s))||q;
  const specific=active.match(/\bfor (\d*\.?\d+) (seconds?|frames?)/);
  if(specific)length=Math.round(+specific[1]*(specific[2].startsWith('f')?1:fps));
  const g={action:name,offset,length,cycles:1,strength:1,ease:'smooth',blend:Math.min(4,Math.floor(length/5))};
  decorate(g,active);
  c.gesture=g;
 }
 function changeGesture(c,q,fps){
  const g=c.gesture;
  if(/^(?:remove|delete|clear|take away)/.test(q)){delete c.gesture;return 'Removed the gesture.';}
  const prev=g.length;
  const amount=frameAmount(q,fps);
  if(/\b(?:later|earlier|start at|move to|offset)\b/.test(q)&&amount!==undefined){
   g.offset=/later/.test(q)?g.offset+amount:/earlier/.test(q)?g.offset-amount:amount;
  }else if(amount!==undefined)g.length=amount;
  else if(/(?:slow(?:er| down)|half speed|longer|twice as slow)/.test(q))g.length=Math.round(prev*(/twice|double|half/.test(q)?2:1.35));
  else if(/(?:faster|double speed|shorter|twice as fast)/.test(q))g.length=Math.max(1,Math.round(prev*(/twice|double|half/.test(q)?.5:.75)));
  decorate(g,q);
  if(g.length+g.offset>size(c))throw Error('Lengthen '+names[c.action]+' to make room for this gesture.');
  return 'Updated '+names[g.action]+' during '+names[c.action]+'.';
 }
 function direct(source,text,selected){
  const q=clean(text).replace(/[.!?]+$/,'');
  if(!q||q.length>1300||/\b(?:don't|dont|do not|no longer|except|without|never|maybe|if|cancel)\b/.test(q))return null;
  const v=material(source),a=v.sequence,fps=v.fps;
  const clipNo=q.match(/\b(?:clip|action)\s+(\d+)\b/);
  const target=findWord(q),all=a.filter(c=>c.action===target);
  let c=(/\b(?:last|final)\b/.test(q)?(all.at(-1)||a.at(-1)):/\bfirst\b/.test(q)?(all[0]||a[0]):null)
   ||(clipNo?a[Number(clipNo[1])-1]:null)
   ||(target?(all.find(c=>c.id===selected)||all[0]):a.find(c=>c.id===selected))||(!target?a.at(-1):null);
  if(clipNo&&!a[Number(clipNo[1])-1])throw Error('There is no action '+clipNo[1]+' in this take.');
  const result=(key,description)=>({draft:finish(v),selected:key?.id,message:description});
  const paired=overlap(q);
  const ga=a.find(t=>t.gesture&&(t.gesture.action===target||/\bgesture\b/.test(q))&&t.id===selected)||a.find(t=>target&&t.gesture?.action===target);
  if(ga&&(!all.length||ga.id===selected&&ga.action!==target||/\bgesture\b/.test(q))&&!paired&&!/\b(?:then|append|also)\b/.test(q)){
   return result(ga,changeGesture(ga,q,fps));
  }
  if(paired&&a.length&&!/\bthen\b|,/.test(q)&&/\b(?:during|also|add|keep|existing)\b/.test(q)){
   const ref=a.find(t=>t.id===selected&&t.action===paired.base)||a.find(t=>t.action===paired.base);
   if(ref){
    withGesture(ref,paired.gesture,q,fps);return result(ref,'Added '+names[paired.gesture]+' during '+names[ref.action]+'.');
   }
  }
  const instruction=/\b(?:slower|faster|shorter|longer|softer|stronger|gentler|quicker|slower|bigger|smaller|twice as (?:fast|slow)|speed up|slow down|half speed|double speed|stretch|extend|retime|shorten|lengthen|duration|last for|lasts? \d|ease in|ease out|linear|smoother|blend (?:for|over)?\s*\d)\b/.test(q);
  if(/^(?:remove|delete|cut out|drop|duplicate|repeat)(?: the)?\b/.test(q)&&c){
   if(!target&&!/\b(?:it|this|that|action|clip|first|last|selected)\b/.test(q))return null;
   const copy=/^(?:duplicate|repeat)\b/.test(q);
   return {...edit(v,{id:c.id,op:copy?'duplicate':'delete',ripple:!copy}),message:(copy?'Repeated ':'Removed ')+names[c.action]+'.'};
  }
  if(c&&/\b(?:move|put|swap)\b/.test(q)&&/\b(?:before|after)\b/.test(q)){
   const [part,mode,rest]=q.split(/\b(before|after)\b/);
   const first=a.find(n=>n.action===findWord(part))||a.find(n=>n.id===selected),second=a.find(n=>n.action===findWord(rest));
   if(!first||!second||first===second)return null;
   const slot=a.indexOf(second)-(a.indexOf(first)<a.indexOf(second)?1:0)+(mode==='after'?1:0);
   return {...edit(v,{id:first.id,op:'reorder',index:slot}),message:'Moved '+names[first.action]+' '+mode+' '+names[second.action]+'.'};
  }
  if(c&&/\b(?:replace|change|switch|turn)\b.+\b(?:with|to|into)\b/.test(q)){
   const other=findWord(q.split(/\b(?:with|to|into)\b/).at(-1));
   if(other){c.action=other;decorate(c,q);return result(c,'Changed the action to '+names[other]+'.');}
  }
  const setsTime=frameAmount(q,fps)!==undefined&&(/\b(?:change|set|make|the|lasts?)\b/.test(q)&&!/\b(?:then|from|and|for)\b/.test(q));
  if(c&&!/\bthen\b/.test(q)&&(instruction||setsTime||/\b(?:use|switch to) (?:the |his |her )?(?:left|right|both) (?:hand|arm)/.test(q))){
   const prev=size(c),amount=frameAmount(q.replace(/blend(?: for| over)? \d+\s*f(?:rames?)?/g,''),fps);
   const relative=Number(q.match(/\b(\d+(?:\.\d+)?)\s*%/)?.[1])||0;
   const speed=/faster|quicker|speed up|double speed|twice as fast/.test(q),slow=/slower|slow down|half speed|twice as slow/.test(q);
   const factor=/twice|double|half/.test(q)?2:1+(relative||35)/100;
   let frames=prev;
   if(amount!==undefined)frames=/\b(?:by|longer|shorter|extend)\b/.test(q)?prev+(/short/.test(q)?-amount:amount):amount;
   else if(slow||speed)frames=Math.round(prev*(speed?1/factor:factor));
   else if(/\b(?:shorter|longer)\b/.test(q))frames=Math.round(prev*(/shorter/.test(q)?.75:1.35));
   retime(v,c,frames);
   if(/smoother/.test(q)){c.ease='smooth';c.blend=Math.min(12,Math.floor(frames/4));}
   if(/stronger/.test(q))c.strength=clamp((c.strength??1)*1.25,0,2);
   if(/gentler/.test(q))c.strength=clamp((c.strength??1)*.65,0,2);
   decorate(c,q);follow(v,q,c);
   return result(c,frames!==prev?names[c.action]+' now lasts '+(frames/fps).toFixed(2)+' seconds.':'Adjusted '+names[c.action]+'.');
  }
  const add=/^(?:next |also |then |add |follow (?:that|it) with |append |after that )/.test(q)||/\b(?:at the end|at the very end|as well)$/.test(q);
  if(c&&(expression(q)||lens(q)||/\b(?:follow|track|pan with)\b/.test(q))&&(!target||(/\b(?:during|on|while|when|as|to|with)\b/.test(q)&&!/\bthen\b/.test(q)&&!q.includes(',')&&all.length))){
   if(/\b(?:follow|track|pan with)\b/.test(q)&&!expression(q)&&!lens(q)){
    follow(v,q,c);return result(c,'Camera follows '+names[c.action]+'.');
   }
   follow(v,q,c);return result(c,'Added '+(expression(q)?'expression keys':'camera direction')+' to '+names[c.action]+'.');
  }
  const pieces=q.replace(/\b(.+?) and (.+?) at (?:the )?same time\b/g,'$1 while $2');
  const parts=pieces.split(/(?:\s*[,;]\s*(?:(?:and )?then |and |finally )?|\s+(?:(?:and )?then|followed by|after that|and finally)\s+|\s+and\s+(?=(?:walk|wave|look|nod|clap|turn around|spin|jump|bow|lean|point|run|dance|hold|wait|breathe)\b))/)
    .map(x=>x.trim().replace(/^(?:then |and )/,'' )).filter(Boolean);
  if(!parts.length||parts.length>48)return null;
  const clips=add?a:[];
  if(!add){
   // Keep existing keys unless their channel is directed explicitly.
   if(expression(q)){
    const changed={blink:/blink/.test(q),smile:/smil|grin/.test(q),open:/jaw|mouth/.test(q)};
    v.face=v.face.map(k=>Object.fromEntries(Object.entries(k).filter(([name])=>!changed[name]))).filter(k=>Object.keys(k).length>1);
   }
   if(/\b(?:follow|track|pan with)\b/.test(q))v.track=[];
  }
  let last=clips.at(-1),chosen=null;
  const first=last?.end||0;
  for(const part of parts){
   const match=overlap(part);
   let kind=match?.base||findWord(part);
   if(!kind&&last&&(expression(part)||lens(part)||/\bcamera (?:follows|tracks)\b/.test(part))){
    follow(v,part,last);continue;
   }
   if(!kind&&expression(part))kind='idle';
   if(!kind)return null;
   const index=(last?.end||0)+1;
   const baseText=match?part.split(/\b(?:while|during|at the same time|as (?:it|he|she|they|the)|whilst|and|with a)\b/).find(s=>words[kind].test(s))||part:part;
   const next=actionClip(baseText,kind,index,last?.to||last?.from||zero(),v);
   if(match)withGesture(next,match.gesture,part,fps);
   follow(v,part,next);clips.push(next);last=next;chosen??=next;
  }
  if(!chosen)return null;
  v.sequence=clips;
  const lines=clips.filter(x=>x.start>first).map(r=>names[r.action]+(r.gesture?' + '+names[r.gesture.action]:''));
  return {draft:finish(v,!add),selected:chosen.id,message:lines.join(' → ')+' · '+((last.end-first)/fps).toFixed(2)+' s'};
 }
 function performance(v){
  const data=material(v);return cp(Object.fromEntries(['sequence','motion','fps','seconds',...tracks].map(k=>[k,data[k]])));
 }
 function apply(source,preset){
  if(!preset||!['rig3d','rig2d'].includes(source.subject))throw Error('Open a Studio character first.');
  const next=material(source);
  const ratio=next.fps/preset.fps;
  if(!Number.isFinite(ratio)||ratio<=0)throw Error('The saved timing is unavailable.');
  next.seconds=preset.seconds;
  for(const k of tracks)next[k]=cp(preset[k]).map(v=>({...v,frame:Math.min(count(next),1+Math.round((v.frame-1)*ratio))}));
  next.sequence=cp(preset.sequence).map(c=>stretch(c,{...c,start:1+Math.round((c.start-1)*ratio),end:Math.round(c.end*ratio),blend:Math.min(60,Math.round((c.blend||0)*ratio))}));
  return finish(next);
 }
 return {names,times,ease,tracks,clean,gestureNames,gestureSpan,resample,promptPattern,keyAt,material,validate,edit,direct,performance,apply,size,count,duration,cap,clamp};
})();
export default motionScore;
