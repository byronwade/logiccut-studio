'use strict';
// Animation is project metadata. The capture thread owns playback and each
// temporary pose, including pause and restore. Never commit a pose as a move.
const layerMotion=(()=>{
 const clip=(n,lo,hi)=>Math.min(hi,Math.max(lo,n)),copy=o=>structuredClone(o);
 const sizes={x:[-65536,65536],y:[-65536,65536],w:[1,32768],h:[1,32768],rotation:[-3600,3600]};
 const curves=[['smooth','Smooth'],['linear','Linear'],['in','Ease in'],['out','Ease out'],['hold','Hold']];
 const ease={smooth:t=>t*t*(3-2*t),linear:t=>t,in:t=>t*t*t,out:t=>1-(1-t)**3,hold:t=>0};
 const presets=[['rise','Rise'],['pop','Pop in'],['left','Enter left'],['right','Enter right'],['sweep','Cross frame'],
  ['spin','Spin in'],['push','Push in'],['drop','Drop in'],['exit','Exit right'],['sink','Exit down']];
 const paths={play:'M7 5v14l12-7z',stop:'M6 6h12v12H6z',start:'M5 5v14M18 5v14L8 12z',
  key:'M12 3l9 9-9 9-9-9zM12 9v6M9 12h6',close:'M6 6l12 12M18 6L6 18',motion:'M3 12h5l4 6 5-12 2 6h2',
  next:'M8 6l7 6-7 6',prev:'M16 6l-7 6 7 6',path:'M3 16Q9 0 21 8M3 13v6h6M21 11V5h-6'};
 const icon=(key,label,fn,text='',cl='')=>roomTools.action(text,label,paths[key]||key,fn,cl);
 const scene=id=>state.studio?.scenes?.find(g=>g.id===id);
 const graph=()=>scene(owner),items=()=>graph()?.items||[],find=id=>items().find(i=>i.id===id);
 const visual=i=>i&&sourceType(i.source)!=='audio'&&!i.children?.length;
 const editable=i=>visual(i)&&!studioActions.locked(i);
 const activeOutput=()=>{const m=state.studio?.studio?.status;
  return !!(state.streaming||state.replay||state.studio?.recording?.active||m?.stream?.active||m?.virtual_cam?.active||m?.replay_buffer?.active);};
 const renderable=t=>!t.muted&&editable(find(t.id))&&find(t.id).source.id===t.source;
 const fps=()=>clip(Math.round(state.studio?.studio?.status?.video?.fps||30),1,120);
 const fresh=()=>({fps:fps(),end:fps()*3,repeat:false,hold:false,tracks:[]});
 const catalog=new Map(),histories=new Map();
 let editStamp=0;
 let owner=null,at=0,selected=[],version=0,epoch=0,installed=false,busy=false,gesture=null;
 let dock,overlay,rows,lanes,clock,pin,playButton,stopButton,summary,undoButton,redoButton,inspector;
 let toolsOpen=false,pathsOn=true,stagger=0,span=1,lastCurve='smooth',resizeHeight=0,drafting=false;
 const data=()=>catalog.get(owner),track=id=>data()?.tracks.find(t=>t.id===id);
 const targets=()=>selected.map(find).filter(editable),label=i=>i?studioActions.alias(i):'Missing layer';
 const pad=v=>String(v).padStart(2,'0');
 function time(frame,rate=data().fps){
  return pad(Math.floor(frame/(60*rate)))+':'+pad(Math.floor(frame/rate)%60)+':'+pad(frame%rate);
 }
 function validateKey(k,end){
  return k&&Number.isInteger(k.frame)&&k.frame>=0&&k.frame<=end&&typeof k.visible==='boolean'&&
   Object.hasOwn(ease,k.ease)&&Object.entries(sizes).every(([name,[min,max]])=>Number.isFinite(k[name])&&k[name]>=min&&k[name]<=max);
 }
 function validate(d){
  if(!d||!Number.isInteger(d.fps)||d.fps<1||d.fps>120||!Number.isInteger(d.end)||d.end<1||d.end>600*d.fps)
   throw Error('Choose a length up to ten minutes and a rate of 1–120 fps.');
  if(!Array.isArray(d.tracks)||d.tracks.length>128||new Set(d.tracks.map(t=>t.id)).size!==d.tracks.length||
     d.tracks.reduce((n,t)=>n+t.keys.length,0)>4096)throw Error('An animation can have up to 128 layers and 4,096 keys.');
  for(const t of d.tracks){
   if(!Array.isArray(t.keys)||!t.keys.length||t.keys.some((k,n)=>!validateKey(k,d.end)||n&&k.frame<=t.keys[n-1].frame))
    throw Error('Check the keyframe position, timing and size. Use one key per frame.');
  }
  return d;
 }
 function placements(g){
  const seen=new Map();
  return [...g.items].sort((a,b)=>a.transform.order-b.transform.order).map(i=>{
   const name=i.source.name,index=seen.get(name)||0;seen.set(name,index+1);
   return {i,name,index};
  });
 }
 function serialize(){
  const scenes=[];
  for(const [id,d] of catalog){
   const g=scene(id);if(!g||!d.tracks.length)continue;
   const all=new Map(placements(g).map(p=>[p.i.id,p]));
   // A dragged pose stays provisional until pointer-up.
   const saved=gesture?.scene===id&&gesture.before?gesture.before:d;
   const tracks=saved.tracks.flatMap(t=>{
    const p=all.get(t.id);if(!p||p.i.source.id!==t.source)return [];
    return [{name:p.name,index:p.index,muted:!!t.muted,stretch:!!t.stretch,keys:copy(t.keys)}];
   });
   if(tracks.length)scenes.push({name:g.name,fps:saved.fps,end:saved.end,hold:saved.hold,repeat:saved.repeat,tracks});
  }
  return {version:1,scenes};
 }
 function restore(saved){
  if(run||pump)guarded(stop)();
  epoch++;version++;editStamp++;teardown();catalog.clear();histories.clear();
  if(saved?.version!==1||!Array.isArray(saved.scenes))return;
  let skipped=0;
  for(const row of saved.scenes){
   const g=state.studio?.scenes?.find(s=>s.name===row?.name);
   if(!g||!Array.isArray(row.tracks)||row.tracks.length>128){skipped++;continue;}
   const all=placements(g),d={fps:row.fps,end:row.end,hold:!!row.hold,repeat:!!row.repeat,tracks:[]};
   try{
    for(const t of row.tracks){
     const match=all.find(p=>p.name===t?.name&&p.index===t.index);
     if(!match||!visual(match.i)){skipped++;continue;}
     const keys=t.keys.map(k=>({frame:k.frame,x:k.x,y:k.y,w:k.w,h:k.h,rotation:k.rotation,visible:k.visible,ease:k.ease}));
     d.tracks.push({id:match.i.id,source:match.i.source.id,keys,muted:!!t.muted,stretch:!!t.stretch});
    }
    if(d.tracks.length)catalog.set(g.id,validate(d));
   }catch{skipped++;}
  }
  if(skipped)toast('Some motion tracks could not be matched. Check the project version.');
 }
 function original(i){
  const b=sceneDesk.box(i);
  return {frame:at,x:b.x,y:b.y,w:b.w,h:b.h,rotation:i.transform.rot,visible:i.transform.visible,ease:lastCurve};
 }
 function sample(i,frame=at){
  const keys=track(i.id)?.keys;
  if(!keys?.length)return {...original(i),frame};
  let lo=0,hi=keys.length;
  while(lo<hi){const n=(lo+hi)>>1;if(keys[n].frame<=frame)lo=n+1;else hi=n;}
  const a=keys[Math.max(lo-1,0)],b=keys[lo],k={...a,frame};
  if(!lo||!b||a.frame===frame)return k;
  const u=ease[a.ease]((frame-a.frame)/(b.frame-a.frame));
  for(const name in sizes)k[name]=a[name]+(b[name]-a[name])*u;
  return k;
 }
 function put(i,k){
  let t=track(i.id);
  if(!t){
   t={id:i.id,source:i.source.id,stretch:false,muted:false,keys:[]};data().tracks.push(t);
  }
  if(t.source!==i.source.id)throw Error('Select the replacement layer and start a new track.');
  const n=t.keys.findIndex(q=>q.frame>=k.frame);
  if(n<0)t.keys.push(k);else if(t.keys[n].frame===k.frame)t.keys[n]=k;else t.keys.splice(n,0,k);
 }
 const history=()=>{
  if(!histories.has(owner))histories.set(owner,{past:[],future:[]});return histories.get(owner);
 };
 function changed(){
  version++;editStamp++;drafting=true;projectDesk.touch();at=clip(at,0,data().end);paint();
 }
 function remember(before){
  validate(data());
  if(JSON.stringify(before)===JSON.stringify(data()))return;
  const h=history();h.past.push(before);h.future.length=0;
  while(h.past.length>40||h.past.reduce((n,v)=>n+v.tracks.reduce((m,t)=>m+t.keys.length,0),0)>32768)h.past.shift();
  changed();
 }
 function ready(){
  if(!owner||!graph()||projectDesk.loading()||sceneDesk.busy()||busy||gesture)throw Error('Finish the current edit first.');
  if(playing||run?.output)throw Error('Stop playback before changing this animation.');
 }
 async function undo(redo=false){
  ready();const h=history(),src=redo?h.future:h.past;if(!src.length)return;
  (redo?h.past:h.future).push(data());catalog.set(owner,src.pop());changed();await preview();
 }
 async function edit(fn,need=true){
  ready();const list=targets();if(need&&!list.length)throw Error('Select an unlocked visual layer in the scene.');
  const before=copy(data()),start=at;
  try{fn(list);remember(before);}
  catch(e){catalog.set(owner,before);at=start;paint();throw e;}
  await preview();
 }
 function removeKey(ids=selected,frame=at,whole=false){
  return edit(()=>{
   const d=data();
   for(const t of d.tracks)if(ids.includes(t.id))t.keys=whole?[]:t.keys.filter(k=>k.frame!==frame);
   d.tracks=d.tracks.filter(t=>t.keys.length);
  },false);
 }
 function addKey(patch={}){
  return edit(list=>list.forEach(i=>put(i,{...sample(i),...patch,frame:at})));
 }
 function preset(name,seconds=span,offset=stagger,curve=null,distance=0){
  if(!presets.some(p=>p[0]===name))throw Error('Select a motion preset.');
  const d=data(),start=at,delta=Math.max(1,Math.round(seconds*d.fps)),step=Math.round(offset*d.fps);
  return edit(list=>{
   const [w,h]=roomTools.frame();
   list.forEach((i,n)=>{
    const f=start+n*step,end=f+delta;
    if(end>d.fps*600)throw Error('Move the animation earlier or shorten it.');
    const pose=sample(i,f),a={...pose,frame:f,ease:curve||(['exit','sink'].includes(name)?'in':'out')};
    const b={...pose,frame:end,ease:lastCurve};
    if(name==='rise')a.y+=distance||Math.max(48,h*.16);
    if(name==='drop')a.y=-pose.h;
    if(name==='left')a.x=distance?pose.x-distance:-pose.w;
    if(name==='right')a.x=distance?pose.x+distance:w;
    if(name==='exit')b.x=distance?pose.x+distance:w;
    if(name==='sink')b.y=distance?pose.y+distance:h;
    if(name==='sweep'){a.x=-pose.w;b.x=w;a.ease=curve||'linear';}
    if(['spin','pop','push'].includes(name)){
     const key=name==='push'?b:a,factor=name==='push'?1.2:name==='spin'?.5:.15;
     key.w=Math.max(1,key.w*factor);key.h=Math.max(1,key.h*factor);
     key.x+=(pose.w-key.w)/2;key.y+=(pose.h-key.h)/2;
     if(name==='spin')key.rotation-=360;
    }
    const t=track(i.id);if(t)t.keys=t.keys.filter(k=>k.frame<f||k.frame>end);
    // Before a staggered entrance, hold the starting pose. Never expose
    // a disabled source automatically. Visibility keys are explicit.
    put(i,a);put(i,b);d.end=Math.max(d.end,end);
   });
  });
 }
 function retime(rate,end,scale){
  return edit(()=>{
   const d=data(),ratio=scale?end/d.end:rate/d.fps;
   for(const t of d.tracks)for(const k of t.keys)k.frame=Math.round(k.frame*ratio);
   at=Math.round(at*ratio);d.fps=rate;d.end=end;
  },false);
 }

 // Transport. Only the temporary editing preview sends seek/cue commands.
 // During playback the playhead is local and gets a slow status correction.
 const session=crypto.randomUUID();
 let chain=Promise.resolve(),pending=null,pump=null,run=null,playing=false,applied=-1,animation=0;
 let anchor=0,origin=0,statusAt=0,lastResult=null,lastOutput=false;
 const serial=fn=>{const next=chain.then(fn);chain=next.catch(()=>{});return next;};
 const call=(action,args={})=>api('layer_motion',{action,session,...args});
 const blocked=()=>activeOutput()||!$('countdown').hidden;
 function sequence(){
  const d=validate(data()),tracks=[];
  for(const t of d.tracks){
   if(t.muted)continue;
   if(!renderable(t))throw Error('Unlock, mute or remove the track for '+label(find(t.id))+'.');
   const i=find(t.id);
   tracks.push({id:i.id,source:i.source.id,origin:sceneDesk.box(i).origin,expected:copy(i.transform),stretch:!!t.stretch,keys:copy(t.keys)});
  }
  return {scene:owner,fps:d.fps,end:d.end,repeat:d.repeat,hold:d.hold,tracks};
 }
 function clearRun(){
  run=null;playing=false;applied=-1;drafting=false;cancelAnimationFrame(animation);animation=0;
 }
 function sync(value){
  clearRun();if(value?.session!==session)return;
  lastResult=value;
  if(value.active)run=value;
  if(value.issue)toast(value.issue);
  if(!owner||value.scene!==owner)return;
  if(value.playing){
   playing=true;anchor=performance.now();origin=value.frame;animation=requestAnimationFrame(animate);
  }
  at=clip(value.frame,0,data().end);
  if(run)applied=version;
 }
 function animate(now){
  if(!playing||!owner)return;
  const d=data(),frame=origin+Math.floor(Math.max(0,now-anchor)*d.fps/1000);
  const next=d.repeat?frame%(d.end+1):Math.min(d.end,frame);
  if(at!==next){
   at=next;cursor();
   if(state.studio.obs_mode!=='native')mockPose();
  }
  if(!d.repeat&&frame>d.end&&now-statusAt>80)inspect();
  animation=requestAnimationFrame(animate);
 }
 let checking=false;
 function inspect(){
  if(checking||!run||busy||gesture||pump)return;
  checking=true;statusAt=performance.now();
  const token=epoch,previous=run;
  serial(async()=>{
   if(!run||token!==epoch||previous!==run)return;
   const status=await call('status');
   if(token!==epoch||previous!==run||gesture||pump)return;
   const before=playing;sync(status);
   if(playing!==before||!run)paint();
  }).catch(e=>{if(token===epoch){clearRun();paint();toast(e.message||e);}}).finally(()=>checking=false);
 }
 async function release(){
  if(!run)return;
  const status=await call('stop');clearRun();
  if(status?.session===session)lastResult=status;
 }
 function stop(){
  epoch++;pending=null;drafting=false;
  const stopping=serial(release);
  return stopping.finally(()=>{if(owner)paint();});
 }
 async function drain(){
  while(pump)await pump;
  await chain;
 }
 function preview(){
  if(!owner||playing||run?.output||blocked())return Promise.resolve();
  pending={token:epoch,frame:at,rev:version};
  if(!pump)pump=serial(async()=>{
   try{
    while(pending){
     const {token,frame,rev}=pending;pending=null;
     if(epoch!==token||!owner||playing||blocked()||run?.output)continue;
     const seek=applied===rev&&run;
     const seq=seek?null:sequence();
     if(seq&&!seq.tracks.length){await release();continue;}
     const result=await call(seek?'seek':'cue',seq?{frame,sequence:seq}:{frame});
     // The queued stop must also own any result which arrived after cancel.
     run=result.active?result:null;applied=run?rev:-1;lastResult=result;
    }
   }catch(e){pending=null;drafting=false;await release();if(owner)selectionPose();throw e;}
   finally{pump=null;if(owner){transport();mockPose();}}
  });
  return pump;
 }
 async function seek(frame){
  if(!owner||busy||playing||run?.output)return;
  drafting=true;at=clip(Math.round(frame),0,data().end);
  cursor();selectionPose();if(!gesture)paintInspector();
  return preview();
 }
 async function pause(){
  if(!playing||busy)return;
  busy=true;
  try{const status=await serial(()=>call('pause'));sync(status);}
  finally{busy=false;if(owner)paint();}
 }
 async function start(seq,frame,approved,program,token,rev){
  if(token!==epoch||rev!==version||!owner||owner!==seq.scene||busy||gesture||projectDesk.loading()||
     program!==current()?.id||JSON.stringify(sequence())!==JSON.stringify(seq)||approved!==activeOutput()||!$('countdown').hidden)
   throw Error('The scene or output changed. Review the animation again.');
  busy=true;pending=null;
  try{
   await serial(async()=>{
    if(token!==epoch)return;
    const result=await call('play',{sequence:seq,frame,approved,program});
    sync(result);
   });
  }finally{busy=false;if(owner)paint();}
 }
 async function play(){
  if(playing)return pause();
  if(!owner||busy||gesture)return;
  await drain();
  const seq=sequence(),program=current()?.id,token=epoch,rev=version,frame=at>=data().end?0:at;
  if(!seq.tracks.length)throw Error('Add a keyframe or choose a preset to animate a layer.');
  if(!activeOutput())return start(seq,frame,false,program,token,rev);
  const note=node('div','motion-approval'),list=node('ul'),actions=node('div','motion-choices');
  note.append(node('p','',graph().name+' · '+seq.tracks.length+' '+(seq.tracks.length===1?'layer':'layers')+
   ' · '+time(frame)+' – '+time(seq.end)+' at '+seq.fps+' fps'));
  for(const t of seq.tracks){
   const reveal=!t.expected.visible&&t.keys.some(k=>k.visible);
   const li=node('li',reveal?'motion-warn':'',label(find(t.id))+' · '+t.keys.length+(t.keys.length===1?' key':' keys')+(reveal?' · Reveals a hidden layer':''));
   list.append(li);
  }
  note.append(list,node('p','muted',(program===owner?'This changes the picture on your active output. ':'This scene may appear in Program through another scene. ')+
   (seq.repeat?'Loops until stopped.':seq.hold?'Holds the last pose until stopped.':'Restores the original layout at the end.')));
  const yes=button('Play on output','Play on output',e=>{
   if(!e.isTrusted)return;
   closeModal();return start(seq,frame,true,program,token,rev);
  });
  yes.className='commit';yes.id='motionApprove';
  actions.append(button('Cancel','Cancel motion playback',closeModal),yes);note.append(actions);
  modal('Play on active output?',note);
 }
 function mockPose(){
  if(!owner||state.studio.obs_mode==='native')return;
  for(const row of $('designSample').children){
   const i=find(row.dataset.item);if(!i)continue;
   const t=track(i.id),k=run&&t&&renderable(t)?sample(i):original(i);
   position(row,i,k);row.hidden=!k.visible;
  }
 }
 function position(el,i,k){
  const [w,h]=roomTools.frame(),origin=sceneDesk.box(i).origin;
  Object.assign(el.style,{left:(k.x/w*100)+'%',top:(k.y/h*100)+'%',width:(k.w/w*100)+'%',height:(k.h/h*100)+'%',
   transformOrigin:origin.map(v=>v*100+'%').join(' '),transform:'rotate('+k.rotation+'deg)'});
 }
 function rotate(x,y,angle){
  const r=angle*Math.PI/180,c=Math.cos(r),s=Math.sin(r);
  return [x*c-y*s,x*s+y*c];
 }
 // Top-left positions are relative to the item's actual OBS anchor. Keep
 // opposite corners fixed during a resize, including for rotated layers.
 function world(k,o,u=.5,v=.5){
  const [dx,dy]=rotate(k.w*(u-o[0]),k.h*(v-o[1]),k.rotation);
  return [k.x+o[0]*k.w+dx,k.y+o[1]*k.h+dy];
 }
 function transform(k,o,kind,delta,from,to,shift){
  let v={...k};
  if(kind==='move'){v.x+=delta[0];v.y+=delta[1];}
  else if(kind==='rot'){
   const [x,y]=world(k,o),angle=p=>Math.atan2(p[1]-y,p[0]-x)*180/Math.PI;
   v.rotation+=(angle(to)-angle(from)+540)%360-180;
   if(shift)v.rotation=15*Math.round(v.rotation/15);
   const [a,b]=world(v,o);v.x+=x-a;v.y+=y-b;
  }else{
   const u=Number(kind.includes('w')),r=Number(kind.includes('n')),[x,y]=world(k,o,u,r);
   const [dx,dy]=rotate(...delta,-k.rotation);
   v.w=clip(k.w+(1-2*u)*dx,1,32768);v.h=clip(k.h+(1-2*r)*dy,1,32768);
   if(!shift){
    const factor=clip(Math.abs(dx)>Math.abs(dy)?v.w/k.w:v.h/k.h,1/Math.min(k.w,k.h),32768/Math.max(k.w,k.h));
    v.w=k.w*factor;v.h=k.h*factor;
   }
   const [a,b]=world(v,o,u,r);v.x+=x-a;v.y+=y-b;
  }
  for(const key in sizes)v[key]=clip(v[key],...sizes[key]);
  return v;
 }

 function point(e){
  const r=overlay.getBoundingClientRect(),[w,h]=roomTools.frame();
  return [(e.clientX-r.left)*w/r.width,(e.clientY-r.top)*h/r.height];
 }
 function canvasPose(i){
  const t=track(i.id);
  return t&&!t.muted&&(run||drafting)?sample(i):original(i);
 }
 function itemAt(p){
  const sorted=items().filter(editable).sort((a,b)=>b.transform.order-a.transform.order);
  return [...targets(),...sorted].find(i=>{
   const o=sceneDesk.box(i).origin,k=canvasPose(i);
   if(!k.visible)return false;
   const [x,y]=world(k,o),[dx,dy]=rotate(p[0]-x,p[1]-y,-k.rotation);
   return Math.abs(dx)<=k.w/2&&Math.abs(dy)<=k.h/2;
  });
 }
 function selectionPose(){
  if(!owner)return;
  overlay.replaceChildren();overlay.classList.toggle('running',playing);mockPose();
  if(playing)return;
  const list=targets(),[w,h]=roomTools.frame();
  for(const i of list){
   const t=track(i.id),o=sceneDesk.box(i).origin,k=canvasPose(i);
   const r=node('div','selection-box motion-box');
   r.dataset.item=i.id;position(r,i,k);r.classList.toggle('ghost',!k.visible||!!t?.muted||!!t&&!run&&blocked());
   if(pathsOn&&!t?.muted&&t?.keys.length>1&&list.length<=8){
    const ns='http://www.w3.org/2000/svg',svg=document.createElementNS(ns,'svg'),line=document.createElementNS(ns,'polyline');
    svg.setAttribute('viewBox','0 0 '+w+' '+h);svg.setAttribute('aria-hidden','true');svg.setAttribute('preserveAspectRatio','none');
    line.dataset.path=i.id;
    line.setAttribute('points',t.keys.map(q=>world(q,o).join(',')).join(' '));
    line.setAttribute('vector-effect','non-scaling-stroke');svg.append(line);overlay.append(svg);
    if(list.length===1&&t.keys.length<=96){
     for(const q of t.keys){
      const dot=node('i','motion-dot'),[x,y]=world(q,o);
      dot.style.left=100*x/w+'%';dot.style.top=100*y/h+'%';
      dot.dataset.frame=q.frame;dot.dataset.item=i.id;dot.title='Edit pose at '+time(q.frame);
      dot.classList.toggle('current',q.frame===at);overlay.append(dot);
     }
    }
   }
   if(list.length===1&&!t?.muted&&!run?.output){
    for(const c of ['nw','ne','se','sw','rot']){
     const handle=node('i','resize-dot');handle.dataset.handle=c;
     handle.title=c==='rot'?'Rotate keyframe · Shift for 15°':'Resize keyframe · Shift to stretch';r.append(handle);
    }
    const caption=node('span','selection-caption',(!run&&!drafting&&t?'Layout':time(at))+(k.visible?'':' · Hidden'));
    r.classList.toggle('caption-below',k.y<45);
    r.append(caption);
   }
   overlay.append(r);
  }
 }
 function dragStart(event,g){
  event.preventDefault();event.stopPropagation();
  gesture={...g,scene:owner,pointer:event.pointerId,clientX:event.clientX,clientY:event.clientY};
  g.surface.setPointerCapture(event.pointerId);
 }
 function dragLayer(e){
  if(!owner||e.button!==0||$('designViewport').classList.contains('hand'))return;
  e.stopPropagation();
  if(gesture||playing||busy||run?.output)return;
  const p=point(e),i=find(e.target.closest('[data-item]')?.dataset.item)||itemAt(p);
  if(!i){sceneDesk.choose();return;}
  if(!selected.includes(i.id)||e.shiftKey&&!e.target.dataset.handle||e.ctrlKey||e.metaKey){
   sceneDesk.choose(i,e.shiftKey||e.ctrlKey||e.metaKey);
   if(!selected.includes(i.id))return;
  }
  if(track(i.id)?.muted){toast('Unmute the track before editing motion.');return;}
  const dot=e.target.closest('.motion-dot');if(dot)guarded(()=>seek(+dot.dataset.frame))();
  const list=targets().filter(j=>!track(j.id)?.muted);
  if(!list.length)return;
  const b=list.map(i=>({i,k:canvasPose(i),o:sceneDesk.box(i).origin}));
  dragStart(e,{kind:'pose',surface:overlay,before:copy(data()),b,p,handle:e.target.dataset.handle||'move',start:at});
 }
 function toFrame(e,r){return clip(Math.round((e.clientX-r.left)/r.width*data().end),0,data().end);}
 function dragTime(e){
  if(!owner||e.button!==0||gesture||busy||playing||run?.output)return;
  const lane=e.target.closest('[data-ruler]');if(!lane)return;
  const r=lane.getBoundingClientRect(),dot=e.target.closest('[data-frame]'),id=lane.dataset.ruler;
  if(id&&!selected.includes(id)&&find(id))sceneDesk.choose(find(id),e.shiftKey||e.ctrlKey||e.metaKey);
  const frame=dot?+dot.dataset.frame:toFrame(e,r);
  const g={kind:dot?'time':'scrub',surface:dock,r,id,start:frame};
  if(dot){
   if(!editable(find(id)))return;
   g.before=copy(data());g.picked=selected.filter(k=>editable(find(k))&&track(k)?.keys.some(q=>q.frame===frame));
   if(!g.picked.includes(id))g.picked=[id];
  }
  dragStart(e,g);guarded(()=>seek(frame))();
 }
 let pointerFrame=0,pointerEvent=null;
 function dragging(e){
  if(gesture?.pointer!==e.pointerId)return;
  e.stopPropagation();pointerEvent=e;
  if(!pointerFrame)pointerFrame=requestAnimationFrame(()=>{
   pointerFrame=0;const event=pointerEvent;pointerEvent=null;if(event)guarded(()=>applyDrag(event))();
  });
 }
 function applyDrag(e){
  const g=gesture;if(!g||g.pointer!==e.pointerId||owner!==g.scene)return;
  if(g.kind==='resize'){
   const h=clip(g.height+g.clientY-e.clientY,132,Math.max(144,dock.parentElement.clientHeight*.65));
   resizeHeight=h;dock.style.height=Math.round(h)+'px';return;
  }
  if(g.kind==='scrub')return seek(toFrame(e,g.r));
  if(!g.moved&&Math.hypot(e.clientX-g.clientX,e.clientY-g.clientY)<2)return;
  g.moved=true;drafting=true;
  if(g.kind==='time'){
   const frame=clip(g.start+Math.round((e.clientX-g.clientX)/g.r.width*data().end),0,data().end);
   if(frame===at)return;
   if(g.picked.some(id=>track(id).keys.some(q=>q.frame===frame)))return;
   for(const id of g.picked){
    const t=track(id);t.keys.find(q=>q.frame===at).frame=frame;t.keys.sort((a,b)=>a.frame-b.frame);
   }
   // Reposition the chosen diamonds only. The time ruler, other keys and
   // scroll state stay intact, even when a take has thousands of keys.
   const original=lanes.keyMap.get(at)||[],moved=[],kept=[];
   for(const dot of original){
    const lane=dot.parentElement,id=lane.dataset.ruler;
    if(!g.picked.includes(id)){kept.push(dot);continue;}
    moved.push(dot);dot.dataset.frame=frame;dot.style.left=(100*frame/data().end)+'%';
    const strip=lane.querySelector('.motion-strip'),list=track(id).keys;
    strip.style.left=(100*list[0].frame/data().end)+'%';
    strip.style.right=(100*(1-list.at(-1).frame/data().end))+'%';
   }
   lanes.keyMap.set(at,kept);lanes.keyMap.set(frame,[...(lanes.keyMap.get(frame)||[]),...moved]);
   at=frame;
  }
  if(g.kind==='pose'){
   const to=point(e),delta=to.map((v,n)=>v-g.p[n]);
   if(e.shiftKey&&g.handle==='move')delta[Math.abs(delta[0])>Math.abs(delta[1])?1:0]=0;
   for(const {i,k,o} of g.b){
    put(i,transform(k,o,g.handle,delta,g.p,to,e.shiftKey));
    if(e.shiftKey&&!['move','rot'].includes(g.handle))track(i.id).stretch=true;
   }
  }
  version++;cursor();
  if(g.kind==='pose'&&g.nodes){
   for(const view of g.nodes){
    const pose=sample(view.i),[x,y]=world(pose,view.o);
    if(view.box)position(view.box,view.i,pose);
    if(view.point){view.point.x=x;view.point.y=y;}
    if(view.dot){
     const [w,h]=roomTools.frame();
     view.dot.style.left=100*x/w+'%';view.dot.style.top=100*y/h+'%';
    }
   }
  }else{
   selectionPose();
   if(g.kind==='pose'){
    const boxes=[...overlay.querySelectorAll('.motion-box')],paths=[...overlay.querySelectorAll('polyline')];
    g.nodes=g.b.map(({i,o})=>{
     const line=paths.find(p=>p.dataset.path===i.id);
     const index=track(i.id).keys.findIndex(q=>q.frame===at);
     return {i,o,box:boxes.find(b=>b.dataset.item===i.id),
       point:line&&index>=0&&index<line.points.length?line.points.getItem(index):null,
       dot:g.b.length===1?overlay.querySelector('.motion-dot.current'):null};
    });
   }
  }
  return preview();
 }
 async function finish(e,cancel=false){
  const g=gesture;if(!g||e&&g.pointer!==e.pointerId)return;
  e?.stopPropagation();
  if(pointerFrame)cancelAnimationFrame(pointerFrame);pointerFrame=0;pointerEvent=null;
  if(!cancel&&e&&g.kind!=='resize')guarded(()=>applyDrag(e))();
  gesture=null;if(g.surface.hasPointerCapture(g.pointer))g.surface.releasePointerCapture(g.pointer);
  if(!owner||owner!==g.scene)return;
  if(g.before&&g.moved){
   let error;
   try{if(!cancel)remember(g.before);}
   catch(e){error=e;cancel=true;}
   if(cancel){catalog.set(owner,g.before);at=g.start;version++;}
   await preview();if(error)toast(error.message);
  }
  paint();
 }
 function nextKey(back){
  const all=data().tracks.filter(t=>!selected.length||selected.includes(t.id)).flatMap(t=>t.keys.map(k=>k.frame));
  return seek(back?Math.max(0,...all.filter(v=>v<at)):Math.min(data().end,...all.filter(v=>v>at)));
 }
 function menu(e){
  e.preventDefault();e.stopPropagation();
  if(!owner||gesture||playing||run?.output)return;
  const lane=e.target.closest('[data-ruler]'),dot=e.target.closest('[data-frame]');
  const i=find(lane?.dataset.ruler||dot?.dataset.item||e.target.closest('[data-item]')?.dataset.item)||
   (overlay.contains(e.target)?itemAt(point(e)):null)||targets()[0];
  const frame=dot?+dot.dataset.frame:lane?toFrame(e,lane.getBoundingClientRect()):at;
  if(!i)return;
  if(!selected.includes(i.id))sceneDesk.choose(i);
  guarded(()=>seek(frame))();
  const t=track(i.id),key=t?.keys.find(q=>q.frame===frame),id=i.id;
  const source=graph(),rev=version;
  const current=fn=>async()=>{
   if(owner!==source.id||rev!==version||at!==frame)throw Error('Select the key again.');
   await fn();
  };
  sceneDesk.pop(e,label(i)+' · '+time(frame),[
   !key&&['Add keyframe',paths.key,current(()=>addKey()),'K'],
   ['Edit pose and timing','props',current(()=>{toolsOpen=true;paintInspector();})],
   key&&frame<data().end&&['Duplicate keyframe','copy',current(()=>edit(()=>{
    let f=frame+1;while(f<=data().end&&t.keys.some(k=>k.frame===f))f++;
    if(f>data().end)throw Error('Lengthen the sequence to make space.');
    at=f;put(i,{...key,frame:f});
   }))],
   key&&[key.visible?'Hide at this key':'Show at this key','eye',current(()=>addKey({visible:!key.visible}))],
   key&&[key.ease==='hold'?'Interpolate to next key':'Hold to next key','pause',current(()=>addKey({ease:key.ease==='hold'?'smooth':'hold'}))],
   t&&[t.muted?'Enable motion track':'Mute motion track',paths.motion,current(()=>edit(()=>t.muted=!t.muted,false))],
   key&&['Delete keyframe','remove',current(()=>removeKey([id])),'danger'],
   t&&['Remove animation','remove',current(()=>removeKey([id],at,true)),'danger'],
   ['Ask about motion','ai',()=>roomTools.ask(roomTools.sourceContext(i.source),'Animate this layer '),'ai']
  ]);
 }

 let zoom=1,seekFrame,optionToggle,templates,add;
 function setZoom(value){
  const rect=lanes.querySelector('[data-ruler=""]')?.getBoundingClientRect();
  const old=rows.scrollLeft;
  const local=rect?rect.left+at/data().end*rect.width-rows.getBoundingClientRect().left:0;
  zoom=clip(value,1,64);drawLanes();
  if(rect){
   const x=lanes.querySelector('[data-ruler=""]').getBoundingClientRect();
   rows.scrollLeft=old+x.left+at/data().end*x.width-rows.getBoundingClientRect().left-clip(local,0,rows.clientWidth);
  }
 }
 function drawLanes(){
  if(!owner)return;
  const d=data(),left=rows.scrollLeft,top=rows.scrollTop;
  lanes.style.width=zoom===1?'100%':'calc('+zoom*100+'% - '+(zoom-1)+' * var(--motion-title))';
  lanes.replaceChildren();
  const header=node('div','motion-row motion-ruler'),title=node('div','motion-name'),ruler=node('div','motion-lane');
  title.append(node('span','',d.tracks.length?d.tracks.length+(d.tracks.length===1?' track':' tracks'):'Layers'),
    icon('M4 12h16','Zoom out on timeline',()=>setZoom(zoom/2)),icon('add','Zoom in on timeline',()=>setZoom(zoom*2)));
  ruler.dataset.ruler='';
  header.append(title,ruler);lanes.append(header);
  const width=Math.max(80,ruler.clientWidth),minStep=d.end*70/width;
  const step=[1,2,5,10,15,30,60,120,240,300,600,1200,2400,3600,7200,14400,36000,72000,
   ...[1,2,5,10,20,30,60,120,300,600].map(n=>n*d.fps)].sort((a,b)=>a-b).find(n=>n>=minStep)||d.end;
  ruler.style.setProperty('--grid',100*step/d.end+'%');
  for(let n=0;n<=d.end;n+=step){
   const tick=node('span','motion-tick',n%d.fps?n+'f':n/d.fps+'s');
   tick.style.left=(100*n/d.end)+'%';if(n>d.end-.25*step)tick.classList.add('last');ruler.append(tick);
  }
  const aliases=sceneDesk.meta().aliases,trackIds=new Set(d.tracks.map(t=>t.id)),keys=new Map();
  const active=d.tracks.concat(targets().filter(i=>!trackIds.has(i.id)).map(i=>({id:i.id,source:i.source.id,keys:[]})));
  dock.style.setProperty('--motion-lines',String(clip(active.length||2,1,7)));
  for(const t of active){
   const i=find(t.id),row=node('div','motion-row'),name=node('div','motion-name'),lane=node('div','motion-lane');
   const text=i&&webGraphics.is(i.source)&&['plain','shape'].includes(i.source.settings?.template)&&String(i.source.settings?.title||'').trim().split(/\r?\n/)[0];
   const title=aliases[t.id]||text||i?.source.name||'Missing layer',chosen=selected.includes(t.id);
   row.dataset.track=t.id;row.classList.toggle('chosen',chosen);
   row.classList.toggle('quiet-track',!renderable(t));lane.dataset.ruler=t.id;
   const pick=button(title,'Select '+title,e=>{if(i)sceneDesk.choose(i,e.shiftKey||e.metaKey||e.ctrlKey);});
   pick.className='motion-pick';pick.title=title;pick.disabled=!i;pick.setAttribute('aria-pressed',String(chosen));
   name.append(pick);
   if(t.keys.length){
    const muted=icon(t.muted?'M4 4l16 16M4 12h3m12 0h2M9 8l2-4 1 2':paths.motion,t.muted?'Enable animation for '+title:'Mute animation for '+title,
     ()=>edit(()=>t.muted=!t.muted,false));
    muted.disabled=!!(playing||run?.output);muted.setAttribute('aria-pressed',String(!t.muted));name.append(muted);
    const strip=node('div','motion-strip');
    strip.style.left=(100*t.keys[0].frame/d.end)+'%';strip.style.right=(100*(1-t.keys.at(-1).frame/d.end))+'%';
    lane.append(strip);
    for(const k of t.keys){
     const dot=node('i','motion-key');dot.dataset.frame=k.frame;
     dot.classList.toggle('held',k.ease==='hold');dot.classList.toggle('invisible',!k.visible);
     dot.style.left=(100*k.frame/d.end)+'%';dot.title=title+' · '+time(k.frame)+' · '+curves.find(v=>v[0]===k.ease)[1];
     if(!keys.has(k.frame))keys.set(k.frame,[]);keys.get(k.frame).push(dot);
     lane.append(dot);
    }
   }else{
    const hint=node('span','motion-hint','Move this layer or add a keyframe');lane.append(hint);
   }
   row.append(name,lane);lanes.append(row);
  }
  if(!active.length){
   const hint=node('div','motion-empty');
   hint.append(node('strong','','Choose a layer to animate'),node('span','muted','Select it on the canvas or in Scenes. Shift-click to add more.'));
   lanes.append(hint);
  }
  pin=node('div','motion-pin');pin.setAttribute('aria-hidden','true');
  const marks=node('div','motion-marks');marks.append(pin);lanes.append(marks);
  lanes.keyMap=keys;lanes.last=-1;
  rows.scrollLeft=left;rows.scrollTop=top;cursor();
 }
 function cursor(){
  if(!owner||!pin)return;
  clock.textContent=time(at);
  if(document.activeElement!==seekFrame)seekFrame.value=at;
  if(lanes.last===at)return;
  for(const k of lanes.keyMap.get(lanes.last)||[])k.classList.remove('here');
  for(const k of lanes.keyMap.get(at)||[])k.classList.add('here');
  lanes.last=at;pin.style.left=(100*at/data().end)+'%';
  if(playing&&zoom>1){
   const left=pin.getBoundingClientRect().left-rows.getBoundingClientRect().left;
   if(left<165||left>=rows.clientWidth-12)rows.scrollLeft+=left-174;
  }
 }
 const round=value=>Math.round(value*100)/100;
 function control(label,title,input){
  const el=node('label','motion-control',label);el.title=title;input.setAttribute('aria-label',title);el.append(input);return el;
 }
 function paintInspector(){
  if(!owner)return;
  inspector.hidden=!toolsOpen;optionToggle.setAttribute('aria-expanded',String(toolsOpen));
  dock.classList.toggle('with-controls',toolsOpen);
  if(!toolsOpen||gesture)return;
  const d=data(),left=inspector.scrollLeft,i=targets()[0],k=i&&sample(i),n=roomTools.number;
  inspector.replaceChildren();
  const rate=roomTools.select('Frame rate',Array.from(new Set([d.fps,12,24,25,30,48,50,60,120])).sort((a,b)=>a-b).map(v=>[v,v+' fps']),d.fps,
    v=>retime(+v,Math.max(1,Math.round(d.end*+v/d.fps)),false));
  const finish=roomTools.select('At the end',[['restore','Restore'],['hold','Hold end'],['loop','Loop']],d.repeat?'loop':d.hold?'hold':'restore',
   v=>edit(()=>{d.repeat=v==='loop';d.hold=v==='hold';},false));
  const duration=n(round(d.end/d.fps),.01,600,v=>retime(d.fps,Math.max(1,Math.round(v*d.fps)),false),.01);
  const length=n(span,.05,600,v=>span=v,.01),delay=n(stagger,0,120,v=>stagger=v,.01);
  const path=icon('path','Show motion path',()=>{pathsOn=!pathsOn;paintInspector();selectionPose();});path.setAttribute('aria-pressed',String(pathsOn));
  inspector.append(control('End','Sequence duration in seconds',duration),rate,finish,node('hr'),
   control('Span','Preset duration in seconds',length),control('Stagger','Stagger layers in seconds',delay),path);
  if(i){
   const keys=node('div','motion-pose');inspector.append(node('hr'),keys);
   const curve=roomTools.select('Interpolation to next key',curves,k.ease,v=>{lastCurve=v;return addKey({ease:v});});
   keys.append(curve);
   for(const [name,text,full] of [['x','X','Horizontal position'],['y','Y','Vertical position'],['w','W','Width'],['h','H','Height'],['rotation','°','Rotation']]){
    const field=n(round(k[name]),...sizes[name],value=>addKey({[name]:value}),.01);
    field.disabled=targets().length!==1;
    keys.append(control(text,full,field));
   }
   const visible=icon(k.visible?'eye':'M3 3l18 18M3 12q1-2 3-3m4-3q8-1 12 6l-2 3m-3 2q-9 4-14-5',k.visible?'Hide layer at this key':'Show layer at this key',()=>addKey({visible:!k.visible}));
   visible.setAttribute('aria-pressed',String(k.visible));keys.append(visible);
   if(track(i.id)){
    const t=track(i.id),fit=icon('fit','Stretch to fill bounds for this track',()=>edit(()=>t.stretch=!t.stretch));
    fit.setAttribute('aria-pressed',String(!!t.stretch));keys.append(fit);
   }
   const del=icon('remove','Delete selected keyframes',()=>removeKey());del.disabled=!selected.some(id=>track(id)?.keys.some(q=>q.frame===at));
   keys.append(del);
  }
  inspector.inert=!!(playing||run?.output);
  inspector.scrollLeft=left;
 }
 function transport(){
  if(!owner)return;
  const d=data(),h=history(),live=activeOutput(),blockedEdit=!!(busy||playing||run?.output);
  playButton.replaceChildren(roomTools.icon(playing?'pause':paths.play));
  playButton.title=playing?'Pause animation':live?'Review playback on active output':'Play animation · Space';
  playButton.setAttribute('aria-label',playButton.title);playButton.disabled=busy||!d.tracks.some(t=>!t.muted);
  playButton.classList.toggle('on-output',live);
  stopButton.disabled=!run&&!pump&&!playing;
  add.disabled=templates.disabled=blockedEdit||!targets().length;
  seekFrame.disabled=blockedEdit;seekFrame.max=d.end;
  undoButton.disabled=blockedEdit||!h.past.length;redoButton.disabled=blockedEdit||!h.future.length;
  summary.textContent=run?.output?'On output':live?'Draft only':run&&!playing?'Pose preview':time(d.end)+' · '+d.fps+' fps';
  summary.title=live?'Only approved playback reaches your active output.':run?'Stop to restore the original positions.':'Duration and frame rate';
  summary.classList.toggle('on-output',!!run?.output);dock.classList.toggle('playing',playing);
  for(const b of dock.querySelectorAll('[data-transport]'))b.disabled=blockedEdit;
 }
 function paint(){
  if(!owner||!dock)return;
  drawLanes();selectionPose();paintInspector();transport();
 }
 function mount(){
  dock=node('section','motion-panel');dock.id='motionTimeline';dock.setAttribute('aria-label','Layer motion');
  overlay=node('div','motion-overlay');overlay.id='motionStage';
  const grab=node('div','motion-grip'),bar=node('div','motion-bar'),head=node('strong','','Motion');
  grab.title='Drag to resize the timeline';grab.onpointerdown=e=>dragStart(e,{kind:'resize',surface:dock,height:dock.offsetHeight});
  const rewind=icon('start','Go to the first frame',()=>seek(0));
  const back=icon('prev','Previous key · [',()=>nextKey(true)),next=icon('next','Next key · ]',()=>nextKey(false));
  for(const b of [rewind,back,next])b.dataset.transport='';
  playButton=icon('play','Play animation',play);playButton.id='motionPlay';
  stopButton=icon('stop','Stop and restore original poses',stop);stopButton.id='motionStop';
  clock=node('span','motion-time');summary=node('span','motion-info');
  seekFrame=roomTools.number(at,0,data().end,seek);seekFrame.setAttribute('aria-label','Current frame');seekFrame.className='motion-frame';
  undoButton=icon('undo','Undo motion edit',()=>undo());redoButton=icon('redo','Redo motion edit',()=>undo(true));
  templates=roomTools.select('Motion preset',[['','Preset'],...presets],'',async(value,sel)=>{sel.value='';if(value)await preset(value);});
  add=icon('key','Add a key at this frame · K',()=>addKey(),'Key');add.id='motionKey';
  optionToggle=icon('props','Timing, easing and pose',()=>{toolsOpen=!toolsOpen;paintInspector();});optionToggle.id='motionDetails';
  bar.append(head,rewind,back,playButton,next,stopButton,clock,seekFrame,summary,node('span','spacer'),undoButton,redoButton,
    node('hr'),templates,add,optionToggle,icon('close','Close motion timeline and restore layout',close));
  inspector=node('div','motion-details');rows=node('div','motion-scroll');lanes=node('div','motion-lanes');rows.append(lanes);
  dock.append(grab,bar,inspector,rows);dock.tabIndex=-1;
  if(resizeHeight)dock.style.height=resizeHeight+'px';
  $('designViewport').after(dock);$('designSurface').append(overlay);$('designViewport').classList.add('motion-active');
  overlay.onpointerdown=dragLayer;lanes.onpointerdown=dragTime;
  lanes.oncontextmenu=overlay.oncontextmenu=menu;
  overlay.ondblclick=e=>{e.preventDefault();e.stopPropagation();};
  for(const el of [overlay,dock]){
   el.onpointermove=dragging;el.onpointerup=guarded(e=>finish(e));el.onpointercancel=guarded(e=>finish(e,true));
   el.onlostpointercapture=guarded(e=>finish(e,true));
  }
  rows.onwheel=e=>{
   if(e.ctrlKey||e.metaKey){e.preventDefault();setZoom(zoom*(e.deltaY>0?.75:1.33333333));}
  };
  inspector.onwheel=e=>{if(Math.abs(e.deltaY)>Math.abs(e.deltaX)){e.preventDefault();inspector.scrollLeft+=e.deltaY;}};
  paint();sceneDesk.fit();dock.focus({preventScroll:true});
 }

 function selectedFromScene(){
  return sceneDesk.selected().filter(visual).map(i=>i.id);
 }
 function selection(){
  if(!owner)return;
  if(owner!==sceneDesk.scene()?.id){guarded(close)();return;}
  selected=selectedFromScene();paint();
 }
 function teardown(){
  clearInterval(heartbeat);heartbeat=null;
  if(gesture?.before)catalog.set(gesture.scene,gesture.before);
  gesture=null;cancelAnimationFrame(pointerFrame);pointerEvent=null;pointerFrame=0;
  owner=null;selected=[];at=0;version++;toolsOpen=false;zoom=1;drafting=false;
  dock?.remove();overlay?.remove();$('designViewport')?.classList.remove('motion-active');
  dock=overlay=rows=lanes=pin=null;
 }
 async function close(){
  if(!owner)return stop();
  const shouldRestoreMock=state.studio?.obs_mode!=='native';
  const done=stop();teardown();
  if(state.room==='design'){
   sceneDesk.fit();
   if(shouldRestoreMock){for(const row of $('designSample').children)row.hidden=false;guarded(sceneDesk.reconcile)();}
  }
  await done;
 }
 function room(name){if(owner&&name!=='design')guarded(close)();}
 let heartbeat=null;
 async function open(s=sceneDesk.scene(),i=null){
  if(!installed)install();
  if(panels.mode||!state.studio||projectDesk.loading())throw Error('Open a project in the main Studio window first.');
  const g=scene(typeof s==='string'?s:s?.id)||(!s&&current());
  if(!g)throw Error('Choose a scene to animate.');
  const id=typeof i==='string'?i:i?.id;
  if(id&&!g.items.some(j=>j.id===id&&visual(j)))throw Error('Choose a visual layer in this scene.');
  if(owner&&owner!==g.id)await close();
  if(sceneDesk.busy())throw Error('Finish the current canvas edit first.');
  if(state.room!=='design')showRoom('design');
  if(sceneBoard.on())await sceneBoard.focus();
  if(sceneDesk.scene()?.id!==g.id||!owner||id&&!selected.includes(id)){
   const keep=id&&sceneDesk.scene()?.id===g.id&&selectedFromScene().includes(id);
   await sceneDesk.open(g.id,keep?undefined:id);
  }
  if(state.room!=='design'||sceneDesk.scene()?.id!==g.id||!scene(g.id)||projectDesk.loading())
   throw Error('The canvas changed. Open Motion again.');
  if(owner){selection();return;}
  if(!catalog.has(g.id))catalog.set(g.id,fresh());
  owner=g.id;selected=selectedFromScene();epoch++;version++;lastOutput=activeOutput();
  sceneDesk.drawing();$('canvasPointer')?.click();mount();
  heartbeat=setInterval(()=>{
   if(!owner)return;
   if(sceneDesk.scene()?.id!==owner||!graph()||state.room!=='design'||sceneBoard.on()){guarded(close)();return;}
   if(run&&performance.now()-statusAt>(playing?480:1100))inspect();
   if(activeOutput()!==lastOutput){lastOutput=activeOutput();transport();selectionPose();}
  },260);
 }
 function hotkey(e){
  if(!owner||state.room!=='design'||e.defaultPrevented||!$('modalBackdrop').hidden||!$('contextPop').hidden||!$('countdown').hidden||
    e.target.closest('input,textarea,select,[contenteditable],#ask,#utility,#aiPanel,#insertMenu,#side,#appMenu,#designTree'))return;
  const mod=e.ctrlKey||e.metaKey,key=e.key.toLowerCase();
  const take=fn=>{e.preventDefault();e.stopImmediatePropagation();guarded(fn)();};
  if(key==='escape')return take(()=>gesture?finish(null,true):run?stop():close());
  if(mod&&(key==='z'||key==='y'))return take(()=>undo(key==='y'||e.shiftKey));
  if(mod||e.altKey)return;
  if(key===' '&&!pressesControl(e))return take(play);
  if(key==='k')return take(()=>addKey());
  if(key==='['||key===']')return take(()=>nextKey(key===']'));
  if(key==='delete'||key==='backspace')return take(()=>removeKey());
  if(key==='arrowleft'||key==='arrowright')return take(()=>seek(at+(key==='arrowleft'?-1:1)*(e.shiftKey?10:1)));
  if(key==='home'||key==='end')return take(()=>seek(key==='home'?0:data().end));
 }
 function install(){
  if(installed||panels.mode)return;
  installed=true;
  window.addEventListener('keydown',hotkey,true);
  window.addEventListener('blur',()=>{if(gesture)guarded(()=>finish(null,true))();});
 }
 function context(id,page){
  const d=catalog.get(id);if(!d)return null;
  if(!page)return copy(d);
  // A connected reader needs either track summaries or one bounded key
  // range. Never clone all of the other poses while a video is playing.
  const from=Number.isInteger(page.start)?Math.max(0,page.start):0;
  const count=Number.isInteger(page.count)?Math.min(128,Math.max(0,page.count)):36;
  const tracks=[];
  for(const t of d.tracks){
   if(page.layer&&page.layer!==t.id)continue;
   const row={id:t.id,source:t.source,muted:!!t.muted,count:t.keys.length,start:t.keys[0]?.frame,end:t.keys.at(-1)?.frame};
   if(page.layer===t.id)row.keys=copy(t.keys.slice(from,from+count));
   tracks.push(row);
  }
  return {fps:d.fps,end:d.end,hold:d.hold,repeat:d.repeat,tracks};
 }
 function brief(id){
  const d=catalog.get(id);if(!d?.tracks.length)return null;
  return {fps:d.fps,end:d.end,hold:d.hold,repeat:d.repeat,at:owner===id?at:null,
   trackCount:d.tracks.length,
   tracks:d.tracks.slice().sort((a,b)=>Number(selected.includes(b.id))-Number(selected.includes(a.id))).slice(0,24).map(t=>{
    const i=scene(id)?.items.find(i=>i.id===t.id),k=owner===id&&selected.includes(t.id)&&i?sample(i):null;
    return {layer:t.id,muted:t.muted,keyCount:t.keys.length,start:t.keys[0].frame,end:t.keys.at(-1).frame,
     ...(k?{pose:{x:round(k.x),y:round(k.y),width:round(k.w),height:round(k.h),rotation:round(k.rotation),ease:k.ease}}:{})};
   })};
 }
 function occupied(){return !!(busy||gesture||pump||playing||run);}
 // Approved clients can author poses. No connected action changes a layer's
 // base transform, its visibility, the preview frame, or output playback.
 function action(a,s,run){
  const i=s?.items.find(i=>i.id===a.layer),check=()=>{
   if(occupied()||blocked()||projectDesk.loading()||sceneDesk.busy())throw Error('Stop playback and finish the current edit first.');
   if(!s||!editable(i)||!scene(s.id)?.items.some(j=>j.id===i.id&&j.source.id===i.source.id&&editable(j)))
    throw Error('Choose a matching unlocked visual layer.');
  };
  check();
  const prior=catalog.get(s.id),before=copy(prior||fresh()),d=copy(before);
  const old=d.tracks.find(t=>t.id===i.id);
  if(old&&old.source!==i.source.id)throw Error('The layer changed.');
  if(old?.keys.some(k=>k.visible!==i.transform.visible))
   throw Error('This track includes visibility changes. Review them in Motion.');
  d.tracks=d.tracks.filter(t=>t.id!==i.id);
  if(a.op==='remove'){
   if(!old)throw Error('That layer has no motion track.');
  }else if(a.op==='replace'){
   if(!Array.isArray(a.keys)||!a.keys.length||a.keys.length>128)
    throw Error('Supply one to 128 keyframes.');
   if(a.fps!==undefined&&a.fps!==d.fps){
    if(d.tracks.length)throw Error('Keep the current frame rate when other layers are animated.');
    d.end=Math.max(1,Math.round(d.end*a.fps/d.fps));d.fps=a.fps;
   }
   const b=sceneDesk.box(i,i.transform,run?.motionGeometry);
   let k={x:b.x,y:b.y,w:b.w,h:b.h,rotation:i.transform.rot,visible:i.transform.visible};
   const keys=a.keys.map(v=>{
    if(!v||Object.keys(v).some(name=>!['frame','x','y','width','height','rotation','ease'].includes(name)))
     throw Error('Use only position, size, rotation and interpolation.');
    k={frame:v.frame,x:v.x??k.x,y:v.y??k.y,w:v.width??k.w,h:v.height??k.h,rotation:v.rotation??k.rotation,
       visible:i.transform.visible,ease:v.ease??'smooth'};
    return k;
   });
   d.end=Math.max(d.end,keys.at(-1).frame);
   d.tracks.push({id:i.id,source:i.source.id,muted:old?.muted||false,stretch:old?.stretch||false,keys});
  }else throw Error('Choose replace or remove.');
  validate(d);
  const install=value=>{
   if(value)catalog.set(s.id,copy(value));else catalog.delete(s.id);
   if(owner===s.id&&!value)catalog.set(s.id,fresh());
   version++;editStamp++;projectDesk.touch();
   if(owner===s.id){at=clip(at,0,data().end);paint();}
  };
  const h=histories.get(s.id);
  if(h){h.past.push(before);if(h.past.length>40)h.past.shift();h.future.length=0;}
  const expected=JSON.stringify(d);
  install(d);
  if(run){
   run.ref=studioActions.target(s,i);
   run.steps.push({undo:async reverse=>{
    check();
    const current=catalog.get(s.id);
    if(reverse&&JSON.stringify(current)!==expected)throw Error('The animation changed.');
    if(!reverse&&JSON.stringify(current||before)!==JSON.stringify(before))throw Error('The animation changed.');
    if(h){
     if(reverse&&h.past.at(-1)===before)h.past.pop();
     else if(!reverse)h.past.push(before);
    }
    install(reverse?prior:d);
   }});
  }
  return a.op==='remove'?'Removed the motion track.':'Set '+a.keys.length+' motion keys. Play them in Scenes.';
 }
 function result(reply){return {reply,meta:{},cards:[],engine:'Studio local tools'};}
 async function prompt(raw,ctx){
  const q=String(raw).trim().toLowerCase().replace(/^(?:please |could you |can you |will you |i want you to )+/,'').replace(/[.!?]+$/,'');
  if(q.length>420||!ctx?.canvas?.scene||/[\r\n]/.test(q))return null;
  if(owner&&/^(undo|redo) (?:the |last )?(?:motion|layer animation|keyframe)(?: edit)?$/.test(q)){
   const redo=q.startsWith('redo');if(!(redo?history().future:history().past).length)return result('There are no more motion edits in that direction.');
   await undo(redo);return result(redo?'Restored the motion edit.':'Undid the motion edit.');
  }
  if(!/^(?:(?:add|create|insert|set|remove|delete|show|open) (?:a |the )?(?:key ?frame|motion (?:panel|timeline)|layer animation)|(?:animate|slide|move|spin|pop|drop|sweep|push|bring|make) (?:my |the |these |this |selected |it |that )?)/.test(q))return null;
  if(!/\b(?:key ?frame|motion (?:panel|timeline)|layer animation|animate|slide (?:in|out)|sweep|spin (?:in|into)|pop (?:in|up)|over [\d.]+ ?(?:s|seconds?)|from (?:the )?(?:left|right|bottom|top))\b/.test(q))return null;
  if(/\b(?:rig|walk|dance|character|bones?|pose|blender|expression|jump|wave|lips?|mouth|eyes?|face|arms?|legs?|smile|skelet\w*|camera orbit)\b/.test(q))return null;
  const g=studioActions.scene(null,ctx),focus=studioActions.itemAt(ctx.focus)||studioActions.itemAt(ctx.last_layer);
  const group=sceneDesk.scene()?.id===g.id&&sceneDesk.selected().some(editable);
  const item=focus&&g.items.some(i=>i.id===focus.id)?focus:null;
  const openOnly=/^(?:open|show) (?:the )?(?:motion (?:panel|timeline)|layer animation)$/.test(q);
  if(!openOnly&&!group&&!item)return null;
  if(!openOnly&&!/\b(?:this|it|selection|selected|these|that|key ?frame)\b/.test(q))return null;
  const action=q.includes('keyframe')||q.includes('key frame');
  const kind=/\b(?:cross|across|sweep|left to right)\b/.test(q)?'sweep':/\b(?:spin|rotate)\b/.test(q)?'spin':
   /\b(?:pop|bounce)\b/.test(q)?'pop':/\b(?:zoom|push)\b/.test(q)?'push':/\b(?:exit|slide out|off ?screen|out to)\b/.test(q)?(/\b(?:down|bottom)\b/.test(q)?'sink':'exit'):
   /\b(?:top|drop)\b/.test(q)?'drop':/\b(?:up|rise|bottom)\b/.test(q)?'rise':/\bright\b/.test(q)?'right':/\bleft\b/.test(q)?'left':null;
  const delta=q.match(/\b(?:move|slide|animate)\b.*?(\d+(?:\.\d+)?)\s*(?:px|pixels?) (?:to (?:the )?)?(right|left|down|up)\b/);
  if(!openOnly&&!action&&!kind&&!delta)return null;
  const seconds=Number(q.match(/\b(?:over|in|for) ([\d.]+)\s*(?:s|seconds?|secs?)\b/)?.[1]||1);
  if(!(seconds>=.05&&seconds<=600))return result('Use a duration between 0.05 seconds and 10 minutes.');
  const spread=Number(q.match(/\bstagger(?:ed)?(?: by)? ([\d.]+)\s*(?:s|seconds?|secs?)\b/)?.[1]||0);
  if(!(spread>=0&&spread<=120))return result('Stagger each layer by up to 120 seconds.');
  const curve=/linear|constant speed/.test(q)?'linear':/ease in/.test(q)?'in':/ease out/.test(q)?'out':/smooth/.test(q)?'smooth':null;
  await open(g,group?null:item);if(openOnly)return result('Opened the motion timeline for '+g.name+'.');
  const start=q.match(/\bat frame (\d+)/);
  if(start){
   if(+start[1]>data().end)return result('That frame is beyond the end. Lengthen the motion timeline first.');
   await seek(+start[1]);
  }
  const list=targets(),what=list.length===1?label(list[0]):list.length+' layers';
  if(!list.length)return result('Select an unlocked visual layer to animate.');
  if(action){
   if(/^(?:remove|delete)\b/.test(q)){
    if(!list.some(i=>track(i.id)?.keys.some(k=>k.frame===at)))return result('There isn’t a key at this frame.');
    await removeKey();return result('Removed the key at '+time(at)+' from '+what+'.');
   }
   await addKey(curve?{ease:curve}:{});return result('Set a key for '+what+' at '+time(at)+'.');
  }
  if(delta){
   await edit(layers=>{
    const end=at+Math.max(1,Math.round(data().fps*seconds));
    for(const i of layers){
     const a=sample(i),x=delta[2]==='right'?1:delta[2]==='left'?-1:0,y=delta[2]==='down'?1:delta[2]==='up'?-1:0;
     put(i,{...a,ease:curve||'smooth'});put(i,{...a,frame:end,x:a.x+x*delta[1],y:a.y+y*delta[1]});
    }
    data().end=Math.max(end,data().end);
   });
  }else await preset(kind,seconds,spread,curve);
  const verb=delta?delta[1]+' px '+delta[2]:presets.find(p=>p[0]===kind)[1];
  return result('Added **'+verb+'** to '+what+' over '+seconds+' s. '+(activeOutput()?'It’s staged. Review it before playing on output.':'Press Space to preview or drag a diamond to retime it.'));
 }
 return {install,open,close,room,selection,stop,play,seek,pause,drain,serialize,restore,prompt,context,summary:brief,action,occupied,stamp:()=>editStamp,
  status:()=>({scene:owner,at,active:!!run,playing,session,revision:version,...(lastResult?{last:copy(lastResult)}:{})})};
})();
