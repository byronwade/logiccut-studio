'use strict';
// The on-air source tree lives on the OBS owner thread. A canvas edit holds
// one copy while a gesture is active. Wait for every accepted move before
// rebasing against another client, scene or history entry.
const sceneDesk=(()=>{
 const copy=o=>structuredClone(o),el=id=>document.getElementById(id),rect=()=>el('designSurface').getBoundingClientRect();
 const visible=()=>!panels.mode&&state.room==='design';
 const tools=()=>roomTools;
 const byId=id=>state.studio?.scenes.find(g=>g.id===id);
 let sid,view,epoch=0,refreshing=false,lastSync=0,dirty=0,outline=null,sel=new Set(),history=new Map();
 let zoom=1,shift=[0,0],hand=false,gesture=null,snaps=true,pinch=false;
 let signature='',sampleKey='',newest=null,pump=null,recentIssue=null,applied=new Map();
 const action=(...p)=>tools().action(...p),frame=()=>tools().frame();
 const scene=()=>view?.scene&&view.scene.id===sid?view.scene:byId(sid)||current();
 const items=()=>scene()?.items||[],find=id=>items().find(i=>i.id===id);
 const locks=i=>!!i.children?.length||!!state.studio.studio.status.scene_items?.[i.id]?.locked;
 const visual=i=>sourceType(i.source)!=='audio';
 const onProgram=()=>sid===current()?.id,watched=()=>sourceLibrary.shows(current(),sid),active=()=>!!(state.streaming||state.studio.recording?.active);
 const sorted=()=>[...items()].sort((a,b)=>b.transform.order-a.transform.order);
 const limited=(x,a,b)=>Math.min(b,Math.max(a,x));
 const picked=(free=false)=>sorted().filter(i=>sel.has(i.id)&&(!free||(!locks(i)&&visual(i))));
 const itemSource=i=>({...i.source,item:i,visible:i.transform.visible,locked:locks(i)});
 const aliases=new Map(),folders=new Map();
 const label=i=>{
  const settings=i.source.settings;
  const title=webGraphics.is(i.source)&&['plain','shape'].includes(settings.template)&&String(settings.title||'').split(/\r?\n/)[0].trim().slice(0,90);
  return aliases.get(i.id)||title||i.source.name;
 };
 const point=(x,y)=>{const r=rect(),[w,h]=frame();return {x:(x-r.left)*w/r.width,y:(y-r.top)*h/r.height};};
 const toRad=x=>x*Math.PI/180;
 const rotate=(x,y,r)=>[x*Math.cos(toRad(r))-y*Math.sin(toRad(r)),y*Math.cos(toRad(r))+x*Math.sin(toRad(r))];
 function box(i,t=i.transform,geometry){
  const dims=geometry||view?.dimensions?.[i.id]||{},s=i.source.settings||{},[w,h]=frame(),crop=t.crop;
  const natural=[Math.max(1,(dims.width||Number(s.width)||w)-crop.left-crop.right),
                 Math.max(1,(dims.height||Number(s.height)||h)-crop.top-crop.bottom)];
  const bounds=t.bounds_type!=='none'&&t.bounds.every(x=>x>0);
  const size=bounds?t.bounds:natural.map((n,j)=>n*Math.abs(t.scale[j]));
  const a=dims.alignment??state.studio.studio.status.scene_items?.[i.id]?.alignment??5;
  const origin=[a&1?0:a&2?1:.5,a&4?0:a&8?1:.5];
  if(!bounds&&t.scale[0]<0)origin[0]=1-origin[0];
  if(!bounds&&t.scale[1]<0)origin[1]=1-origin[1];
  const [x,y]=origin.map((o,n)=>t.pos[n]-size[n]*o);
  const center=rotate((.5-origin[0])*size[0],(.5-origin[1])*size[1],t.rot);
  return {x,y,w:size[0],h:size[1],size,origin,a,cx:t.pos[0]+center[0],cy:t.pos[1]+center[1],natural};
 }
 function contains(i,p){
  const b=box(i),[x,y]=rotate(p.x-b.cx,p.y-b.cy,-i.transform.rot);
  return Math.abs(x)<=b.w/2&&Math.abs(y)<=b.h/2;
 }
 function coords(target,i){
  const b=box(i),[w,h]=frame();
  target.style.left=(100*b.x/w)+'%';target.style.top=(100*b.y/h)+'%';
  target.style.width=(100*b.w/w)+'%';target.style.height=(100*b.h/h)+'%';
  target.style.transformOrigin=b.origin.map(n=>n*100+'%').join(' ');
  target.style.transform='rotate('+i.transform.rot+'deg)';
 }
 function setRect(t,i,x,y,w,h,stretch=false){
  const a=box(i,t).origin;
  t.bounds=[Math.max(1,w),Math.max(1,h)];
  t.bounds_type=stretch?'stretch':'scale_inner';t.rot=0;
  t.scale=t.scale.map(n=>Math.sign(n)||1);
  t.pos=[x+w*a[0],y+h*a[1]];
 }
 function historyFor(key=sid){
  if(!history.has(key))history.set(key,{past:[],future:[]});
  return history.get(key);
 }
 const snapshot=(list=picked(true))=>list.map(i=>({id:i.id,transform:copy(i.transform)}));
 const normalize=t=>({...t,bounds:t.bounds.map(Math.fround),pos:t.pos.map(Math.fround),scale:t.scale.map(Math.fround),rot:Math.fround(t.rot)});
 const match=(a,b)=>JSON.stringify(a)===JSON.stringify(b);
 function note(before,after,key=''){
  if(!before.length||match(before,after))return;
  const h=historyFor(),last=h.past.at(-1),now=performance.now();
  if(key&&last?.key===key&&now-last.time<600&&match(last.after,before)){last.after=after;last.time=now;}
  else h.past.push({before,after,key,time:now});
  if(h.past.length>100)h.past.shift();h.future.length=0;controls();
 }
 function broadcast(changes){
  for(const c of changes){
   const item=byId(sid)?.items.find(i=>i.id===c.id);
   if(item)item.transform=copy(c.transform);
  }
  if(typeof crewDesk!=='undefined')crewDesk.changed(sid);
 }
 async function send(){
  try{
   while(newest){
    const next=newest;newest=null;
    for(const c of next.changes)c.expected=applied.get(c.id);
    await api('design_move',next);
    for(const c of next.changes)applied.set(c.id,copy(c.transform));
    if(next.scene===sid)broadcast(next.changes);
   }
  }catch(e){
   recentIssue=e;newest=null;
  }finally{pump=null;}
 }
 function commit(list){
  if(!list.length||recentIssue)return;
  dirty++;newest={scene:sid,changes:snapshot(list).map(c=>({...c,transform:normalize(c.transform)}))};
  if(!pump)pump=send();
 }
 async function drain(){
  if(inline?.flush)await inline.flush();
  while(pump)await pump;
  if(recentIssue){
   const e=recentIssue;recentIssue=null;lastSync=0;gesture=null;
   await pull(true);throw e;
  }
 }
 async function change(fn,key='',list=picked(true),remember=true){
  if(!list.length)throw Error('Select an unlocked visual layer.');
  await drain();
  const before=snapshot(list);
  list.forEach((i,n)=>{i.transform=copy(i.transform);fn(i.transform,i,n);i.transform=normalize(i.transform);});
  drawLayers(true);commit(list);
  await drain();
  if(remember)note(before,snapshot(list),key);
 }
 let stepping=false;
 function recordEdit(owner,entry){
  if(stepping)return;
  const h=historyFor(owner);
  h.past.push(entry);if(h.past.length>100)h.past.shift();h.future.length=0;controls();
 }
 function rebase(owner,oldId,id){
  const h=historyFor(owner);
  for(const edit of h.past.concat(h.future)){
   if(edit.itemId===oldId)edit.itemId=id;
   for(const seq of [edit.before,edit.after])if(Array.isArray(seq))for(const value of seq)if(value.id===oldId)value.id=id;
  }
  for(const map of [aliases,folders])if(map.has(oldId)){map.set(id,map.get(oldId));map.delete(oldId);}
 }
 function stateOf(i,p){
  const s={};
  if('visible'in p)s.visible=i.transform.visible;
  if('locked'in p)s.locked=locks(i);
  if('order_position'in p)s.order_position=i.transform.order;
  return s;
 }
 function removable(i){
  return !locks(i)&&!i.children?.length&&(webGraphics.is(i.source)||['media','image','color','scene','text','window_capture','browser'].includes(sourceType(i.source))||
   state.studio.scenes.some(s=>s.items.some(v=>v.source.id===i.source.id&&v.id!==i.id)));
 }
 function added(g,i,removed=false){
  if(!i||(!removable(i)&&!removed))return;
  const owner=g.id;
  const shared=state.studio.scenes.some(s=>s.items.some(v=>v.id!==i.id&&v.source.id===i.source.id));
  if(removed&&!removable(i))return;
  const entry={itemId:i.id,saved:copy(i),
   async run(redo){
    const s=byId(owner),prior=this.saved;
    if(!s||s.id!==sid)throw Error('Reopen the original scene before undoing.');
    const old=find(this.itemId);
    if(redo===removed){
     if(!old||old.source.id!==prior.source.id||!removable(old))throw Error('This placement changed. Check the current layer before undoing.');
     if(!match(normalize(old.transform),normalize(prior.transform)))throw Error('This placement changed. Undo the more recent move first.');
     // Keep any typing and source edits made after insertion for Redo.
     this.saved=copy(old);
     await api('source_remove',{scene:owner,item_id:this.itemId});
     sel.clear();rightColumn.settle();
    }else{
     if(old)throw Error('This layer already exists.');
     const source=prior.source,src=state.studio.scenes.flatMap(g=>g.items).find(v=>v.source.id===source.id);
     if(sourceType(source)==='scene')await api('scene_link',{scene:owner,nested:source.id});
     else if(src)await api('source_link',{scene:owner,source_id:source.id});
     else{
      if(shared||!webGraphics.is(source)&&!['media','image','color','text','window_capture','browser'].includes(sourceType(source)))throw Error('The shared source is unavailable.');
      if(workspaceUI.distinct(source.name)!==source.name)throw Error('That source name is already in use.');
      if(webGraphics.is(source))await api('graphic_add',{scene:owner,name:source.name,settings:source.settings});
      else await api('tool',{tool:'obs_add_source',arguments:{scene_id:owner,name:source.name,kind:source.kind,settings:source.settings}});
     }
     await fullRefresh();
     const replacement=byId(owner)?.items.find(v=>v.source.name===source.name);
     if(!replacement)throw Error('Could not confirm the restored layer.');
     try{
      const transform=copy(prior.transform);
      transform.order=Math.min(byId(owner).items.length-1,transform.order);
      await api('design_move',{scene:owner,changes:[{id:replacement.id,transform}]});
      if(webGraphics.is(source))await webGraphics.paint(replacement.source,true);
     }catch(error){
      await api('source_remove',{scene:owner,item_id:replacement.id});await fullRefresh();throw error;
     }
     rebase(owner,this.itemId,replacement.id);
     this.itemId=replacement.id;this.saved.source.id=replacement.source.id;
    }
    await fullRefresh();await pull(true);panels.refresh();
    choose(find(this.itemId));
    if(find(this.itemId))this.saved=copy(find(this.itemId));
   }
  };
  recordEdit(owner,entry);
 }
 // A camera, screen or microphone comes back by asking Windows for it again, not from a copy of its settings.
 // Undo leaves it alone once somebody has changed it.
 function routed(g,id,again){
  const own=i=>JSON.stringify([i.source.filters,i.source.audio,i.source.settings?.resolution,i.source.settings?.res_type]),first=byId(g.id)?.items.find(i=>i.id===id);
  if(!first||g.id!==sid)return;
  const owner=g.id;
  recordEdit(owner,{itemId:id,saved:copy(find(id)||first),async run(redo){
   if(sid!==owner)throw Error('Open the scene it belongs to before undoing.');
   const old=find(this.itemId),prior=this.saved;
   if(!redo){
    if(!old||old.source.id!==prior.source.id||old.children?.length||locks(old))throw Error('This layer is locked or gone. Check it before undoing.');
    if(!match(normalize(old.transform),normalize(prior.transform)))throw Error('This layer was moved. Undo the more recent move first.');
    if(own(old)!==own(prior))throw Error(old.source.name+' has changed since it was added. Remove it in the list if you no longer want it.');
    await api('source_remove',{scene:owner,item_id:this.itemId});
    sel.clear();rightColumn.settle();
   }else{
    if(old)throw Error('This layer already exists.');
    const result=await again();await fullRefresh();
    const back=byId(owner)?.items.find(i=>i.source.id===result.id);
    if(!back)throw Error('Could not confirm the restored layer.');
    if(visual(back)){
     const transform=copy(prior.transform);transform.order=Math.min(byId(owner).items.length-1,transform.order);
     await again();await api('design_move',{scene:owner,changes:[{id:back.id,transform}]});
    }
    rebase(owner,this.itemId,back.id);this.itemId=back.id;
   }
   await fullRefresh();await pull(true);panels.refresh();await mixer.draw(true);
   choose(find(this.itemId));
   if(find(this.itemId))this.saved=copy(find(this.itemId));
  }});
 }
 function textEdit(owner,id,before,after){
  if(before===after)return;
  recordEdit(owner,{itemId:id,async run(redo){
   const target=find(this.itemId);
   if(!target||locks(target)||target.source.settings.title!==(redo?before:after))throw Error('The text changed. Check the current value first.');
   await webGraphics.save(target.source,scene(),{...target.source.settings,title:redo?after:before});await pull(true);choose(find(this.itemId));rightColumn.refill();
  }});
 }
 async function undo(redo=false){
  if(stepping||listBusy)return;
  await drain();
  const h=historyFor(),from=redo?h.future:h.past,to=redo?h.past:h.future;
  const entry=from.at(-1);if(!entry)return;
  if(entry.run){
   stepping=true;
   try{
    await entry.run(redo);
    to.push(from.pop());if('removed'in entry)pruneRemoved();drawTree(true);drawLayers(true);
   }finally{stepping=false;controls();}
   return;
  }
  const prev=redo?entry.before:entry.after,next=redo?entry.after:entry.before;
  if(prev.some(c=>!find(c.id)||locks(find(c.id))||!match(normalize(find(c.id).transform),normalize(c.transform)))){
   throw Error('This layer changed or is locked. Check its current placement.');
  }
  const list=next.map(c=>find(c.id));sel=new Set(list.map(i=>i.id));
  await change((t,i,n)=>Object.assign(t,copy(next[n].transform)),'',list,false);
  to.push(from.pop());controls();drawTree(true);drawLayers(true);
 }
 async function patch(i,p,owner=sid){
  await drain();
  const src=byId(owner)?.items.find(v=>v.id===i.id);
  if(!src||src.source.id!==i.source.id)throw Error('The selected layer is no longer available.');
  const before=stateOf(src,p);
  await api('tool',{tool:'obs_set_scene_item_state',arguments:{scene:owner,source:i.id,state:p}});
  if(owner===sid)await refreshStudio();else await fullRefresh();
  await pull(true);controls();
  const next=byId(owner)?.items.find(v=>v.id===i.id);
  const after=next&&stateOf(next,p);
  if(next&&!match(before,after))recordEdit(owner,{itemId:i.id,async run(redo){
   const target=byId(owner)?.items.find(v=>v.id===this.itemId);
   if(!target||!match(stateOf(target,p),redo?before:after))throw Error('The layer changed. Check its current settings.');
   await patch(target,redo?after:before,owner);
  }});
  if(typeof crewDesk!=='undefined')crewDesk.changed(owner);
 }
 function choose(i,extend=false){
  if(!extend)sel.clear();
  if(i){
   const id=folders.get(i.id);
   for(const v of id?items().filter(v=>folders.get(v.id)===id):[i]){
    if(extend&&sel.has(v.id))sel.delete(v.id);else sel.add(v.id);
   }
  }
  const single=picked()[0];
  if(single)selectContext(sourceType(single.source),single.source.name,single.source.id);
  else if(scene())selectContext('scene',scene().name,sid);
  drawLayers(true);highlight();controls();layerMotion.selection();rightColumn.follow();
 }
 function group(release=false){
  const layers=picked(true);
  if(!release&&layers.length<2)return toast('Shift-click to select more than one layer.');
  const id=crypto.randomUUID();
  layers.forEach(i=>release?folders.delete(i.id):folders.set(i.id,id));projectDesk.touch();
  drawTree(true);
 }
 function arrange(type,list=picked(true)){
  const [w,h]=frame(),margin=Math.round(w*.025);
  const n=Array.isArray(list)?list.length:0;
  return change((t,i,j)=>{
   const b=box(i,t),gap=12;
   if(type==='fit'||type==='pip'||type==='fill'||type==='leftHalf'||type==='rightHalf'||type==='grid'||type==='duo'){
    if(type!=='grid')t.crop={left:0,right:0,top:0,bottom:0};
    if(type==='fit')setRect(t,i,0,0,w,h);
    if(type==='fill'){
     const [cw,ch]=box(i,t).natural,ratio=Math.max(w/cw,h/ch);
     setRect(t,i,(w-cw*ratio)/2,(h-ch*ratio)/2,cw*ratio,ch*ratio);
    }
    if(type==='pip'){
     const width=Math.round(w*.28),height=Math.round(width*b.natural[1]/b.natural[0]);
     const size=Math.min(1,h*.45/height);
     setRect(t,i,w-width*size-margin,h-height*size-margin,width*size,height*size);
    }
    if(['leftHalf','rightHalf'].includes(type))setRect(t,i,type==='leftHalf'?0:w/2,0,w/2,h);
    if(type==='grid'||type==='duo'){
     const cols=type==='duo'?2:Math.ceil(Math.sqrt(n)),rows=Math.ceil(n/cols);
     const cw=(w-gap*(cols+1))/cols,ch=(h-gap*(rows+1))/rows;
     setRect(t,i,gap+(j%cols)*(cw+gap),gap+Math.floor(j/cols)*(ch+gap),cw,ch);
    }
   }else if(type==='mirror')t.scale[0]*=-1;
   else if(type==='center'){t.pos[0]+=w/2-b.cx;t.pos[1]+=h/2-b.cy;}
   else if(type==='left'||type==='right')t.pos[0]+=(type==='left'?0:w-b.w)-b.x;
   else if(type==='up'||type==='down')t.pos[1]+=(type==='up'?0:h-b.h)-b.y;
  },'',list);
 }
 function controls(){
  if(!el('canvasUndo'))return;
  el('canvasUndo').disabled=!historyFor().past.length;el('canvasRedo').disabled=!historyFor().future.length;
  el('canvasPointer').setAttribute('aria-pressed',String(!hand));
  el('canvasHand').setAttribute('aria-pressed',String(hand));
  el('canvasSnap').setAttribute('aria-pressed',String(snaps));
  el('designViewport').classList.toggle('hand',hand||pinch);
  el('canvasArrange').disabled=!picked(true).length;
  el('canvasProperties').disabled=!picked().length;
  const [w,h]=frame();
  setText('designSize',w+' × '+h);
  setText('canvasZoom',zoom===1?'Fit':Math.round(zoom*100)+'%');
  el('canvasZoom').title='Fit to workspace · '+Math.round(rect().width/w*100)+'% of source';
  const tag=el('designSignal'),take=el('designTake');
  tag.textContent=state.studio?.obs_mode!=='native'?'Test session':watched()&&active()?'Viewers see every change':'';
  if(watched()&&state.studio.recording?.active&&!state.streaming)tag.textContent='Every change is recorded';
  take.hidden=!scene()||onProgram()&&!active();
  take.textContent=onProgram()?'Edit a copy':state.studio?.studio.transitions.studio_mode?'Set as next':'Show this scene';
  studioHeader.title();sceneBoard.controls();
 }
 function fit(reset=false){
  if(reset){if(sceneBoard.on())sceneBoard.end();zoom=1;shift=[0,0];}
  if(sceneBoard.on()){
   if(document.documentElement.classList.contains('cinema'))sceneBoard.end();
   else return sceneBoard.layout();
  }
  if(!visible())return;
  const v=el('designViewport'),surface=el('designSurface'),[w,h]=frame();
  const cinema=document.documentElement.classList.contains('cinema');
  const pad=cinema?0:Math.min(58,Math.max(20,v.clientWidth*.04));
  const areaH=Math.max(64,v.clientHeight-(cinema?0:116)),areaW=Math.max(64,v.clientWidth-pad*2);
  const ratio=Math.min(areaW/w,areaH/h)*(cinema?1:zoom);
  const width=Math.round(w*ratio),height=Math.round(h*ratio);
  const x=(v.clientWidth-width)/2,y=(areaH-height)/2+(cinema?0:44);
  shift=shift.map((n,i)=>limited(n,-([width,height][i]+[v.clientWidth,v.clientHeight][i])*.44,([width,height][i]+[v.clientWidth,v.clientHeight][i])*.44));
  Object.assign(surface.style,{width:width+'px',height:height+'px',left:Math.round(x+(cinema?0:shift[0]))+'px',top:Math.round(y+(cinema?0:shift[1]))+'px'});
  controls();
 }
 function magnify(factor,focus){
  if(sceneBoard.on())return sceneBoard.magnify(factor,focus);
  const prev=zoom;zoom=limited(zoom*factor,.2,6);
  if(focus){
   const r=rect();shift[0]+=(focus.x-r.left-r.width/2)*(1-zoom/prev);shift[1]+=(focus.y-r.top-r.height/2)*(1-zoom/prev);
  }
  fit();
 }
 function drawLayers(force=false){
  if(!visible()||!view)return;
  const overlay=el('designHandles'),sample=el('designSample');
  const selected=picked(),activeItems=selected.filter(i=>visual(i)&&i.transform.visible),single=activeItems.length===1;
  const key=activeItems.map(i=>i.id+locks(i)).join(',')+'@'+sid;
  if(key!==signature||force){
   signature=key;overlay.replaceChildren();
   for(const i of activeItems){
    const r=node('div','selection-box');r.dataset.item=i.id;
    if(locks(i))r.classList.add('locked');
    else if(single){
     for(const c of ['nw','n','ne','e','se','s','sw','w','rot']){
      const handle=node('i','resize-dot');handle.dataset.handle=c;
      handle.title=c==='rot'?'Rotate · Shift for 15°':'Resize · Shift to stretch';r.append(handle);
     }
    }
    const chip=node('span','selection-caption',label(i));r.append(chip);
    overlay.append(r);
   }
  }
  for(const b of overlay.querySelectorAll('.selection-box')){
   const i=find(b.dataset.item);if(!i)continue;coords(b,i);
   const r=box(i);
   b.classList.toggle('caption-below',r.y<48);
   b.querySelector('span').textContent=gesture?Math.round(r.w)+' × '+Math.round(r.h)+(i.transform.rot?'  '+Math.round(i.transform.rot)+'°':''):label(i);
  }
  const mock=state.studio.obs_mode!=='native';
  sample.hidden=!mock;
  const empty=!items().some(i=>visual(i)&&i.transform.visible);
  el('emptyDesign').hidden=!empty||!!gesture||!!drawMode;
  if(!el('emptyDesign').hidden)firstThings();
  if(!mock)return;
  const sampleList=sorted().reverse().filter(i=>i.transform.visible&&visual(i));
  const sampleSig=state.settings.appearance.scenery+'/'+sid+'/'+sampleList.map(i=>i.id+'@'+(i.source.settings?.color||'')).join(',');
  if(sampleSig!==sampleKey){
   sampleKey=sampleSig;sample.replaceChildren();
   let painted=false;
   for(const i of sampleList){
    const s=i.source,v=node('div','mock-layer');v.dataset.item=i.id;
    if(webGraphics.is(s))v.append(webGraphics.imageFor(s));
    else if(!painted&&(s.name==='Blueprint backdrop'||sourceType(s)==='camera'||sourceType(s)==='scene')){
     const canvas=node('canvas');canvas.width=1440;canvas.height=810;canvas.getContext('2d').drawImage(el('landscape'),0,0);
     v.append(canvas);painted=true;
    }else if(s.kind==='color')v.style.background=layerHex(s.settings?.color??0xff202020);
    else if(s.kind==='text')v.append(node('span','',s.settings?.text||s.name));
    sample.append(v);
   }
  }
  for(const row of sample.children){const i=find(row.dataset.item);if(i)coords(row,i);}
 }
 // An empty scene asks what it should show. One that is named for a full screen offers that screen first.
 let askedFor='';
 function firstThings(){
  const s=scene(),key=s.id+' '+s.name;
  if(askedFor===key)return;
  askedFor=key;
  const start=(id,name,icon,label=name)=>action(label,'Add '+name.toLowerCase(),icon,()=>sourceLibrary.begin(id,scene()));
  const named=[[/\b(start(s|ing)?|soon|countdown|opening)\b/i,'countdown','Starting soon'],[/\b(brb|break|pause|right back)\b/i,'break','Be right back'],[/\b(end(s|ing)?|outro|bye|thanks|credits)\b/i,'end','Ending screen']].find(([like])=>like.test(s.name));
  const row=node('div','empty-choices');
  if(named)row.append(start('graphic:'+named[1],named[2]+' screen','M3 5h18v14H3zM8 12h8','Add the “'+named[2]+'” screen'));
  row.append(start('new:display_capture','Screen','M2 4h20v13H2zM12 17v3m-5 0h10'),start('new:camera','Camera','camera'),
   start('new:window_capture','Window','M3 4h18v16H3zM3 9h18'),action('Something else…','Add something else','add',()=>sourcePicker(scene())));
  el('emptyDesign').replaceChildren(node('p','','What should this scene show?'),row);
 }
 function highlight(){
  const tree=el('designTree');
  for(const row of tree.querySelectorAll('[data-layer]')){
   const yes=sel.has(row.dataset.layer);
   row.setAttribute('aria-selected',String(yes));row.querySelector('[data-pick]')?.setAttribute('aria-pressed',String(yes));
  }
 }
 function makeRow(name,title,shape,fn){
  const row=button('',title,fn);row.className='resource';row.title=title;
  row.append(typeof shape==='string'?tools().icon(shape):sourceGlyph(shape),node('span','row-name',name));return row;
 }
 function nestable(to,s,seen=new Set()){
  if(!s||s.id===to.id||seen.has(s.id))return false;
  seen.add(s.id);
  return s.items.filter(i=>sourceType(i.source)==='scene').every(i=>nestable(to,byId(i.source.id),new Set(seen)));
 }
 function nested(to){
  return state.studio.scenes.filter(g=>nestable(to,g)&&!to.items.some(i=>i.source.id===g.id));
 }
 function nest(to=scene()){
  const wrap=node('div','scene-picker');
  for(const s of nested(to)){
   const b=makeRow(s.name,'Put in '+s.name,'layers',()=>insert({type:'scene',id:s.id},null,to));
   b.append(node('small','muted',s.items.length+' layers'));wrap.append(b);
  }
  if(!wrap.childElementCount)wrap.append(node('p','muted','There is no other scene that can go in here.'));
  wrap.append(action('New scene','Create another scene','add',tools().createScene));
  modal('Put another scene in '+to.name,wrap,{width:320,home:`.outline-scene[data-scene="${to.id}"]`});
 }
 async function insert(entry,at,to=scene()){
  if(!to)return tools().createScene();
  const same=projectDesk.stay(),asked=el('modalBackdrop').hidden?null:el('modalBody').firstElementChild;
  if(entry.type==='plugin')return feedDesk.apply(entry.plugin,to,at);
  if(entry.type==='device'){await deviceDesk.route(entry.device,entry.kind,'add',to,false,at);same();return;}
  if(entry.type==='graphic')return visible()?sourceLibrary.graphic(entry,to,at):webGraphics.add(entry.id,to,{},at);
  if(['new','window','web'].includes(entry.type))return sourceLibrary.newItem(entry,to,at);
  if(entry.type==='layer'){
   const i=find(entry.id);if(!i||!at)return;
   choose(i);const b=box(i);
   return change(t=>{t.pos[0]+=at.x-b.cx;t.pos[1]+=at.y-b.cy;});
  }
  if(entry.type==='scene')await api('scene_link',{scene:to.id,nested:entry.id});
  if(entry.type==='source')await api('source_link',{scene:to.id,source_id:entry.id});
  if(!el('modalBackdrop').hidden&&el('modalBody').firstElementChild===asked)closeModal();
  await fullRefresh();panels.refresh();same();
  const layer=byId(to.id)?.items.find(i=>i.source.id===entry.id);
  if(!visible()){
   if(layer&&entry.placement&&visual(layer)){
    await api('design_move',{scene:to.id,changes:[{id:layer.id,transform:{...entry.placement,order:layer.transform.order}}]});await fullRefresh();
   }
   if(layer)tools().reveal(itemSource(layer),to);
   return;
  }
  await open(to.id,layer?.id);same();
  if(entry.placement&&layer&&visual(layer)){
   await change((t,i)=>{
    Object.assign(t,entry.placement,{order:t.order});
    if(at){const b=box(i,t);t.pos=[t.pos[0]+at.x-b.cx,t.pos[1]+at.y-b.cy];}
   },'',[find(layer.id)],false);
  }else if(at&&layer&&visual(layer)){
   const [w,h]=frame();
   await change((t,i)=>setRect(t,i,at.x-w*.2,at.y-h*.2,w*.4,h*.4),'',[find(layer.id)],false);
  }
  if(layer)added(to,find(layer.id));
 }
 // WebView2 reserves OS drag events for media files. Keep internal drags
 // on Pointer Events, including pen and touch, and always offer click to add.
 async function dropEntry(entry,to,at){
  if(!to)throw Error('That destination is no longer available.');
  if(entry.type==='layer'){
   const origin=byId(entry.owner),layer=origin?.items.find(i=>i.id===entry.id);
   if(!layer||layer.source.id!==entry.source)throw Error('The layer changed during the drag.');
   if(entry.owner===to.id){
    if(to.id!==sid)await open(to.id,entry.id);
    if(locks(layer))throw Error('Unlock the layer before moving it.');
    return insert(entry,at,to);
   }
   entry={type:entry.nested?'scene':'source',id:entry.source,name:entry.name,placement:copy(layer.transform)};
  }
  if(entry.type==='source'||entry.type==='scene'){
   const existing=to.items.find(i=>i.source.id===entry.id);
   if(existing){
    await open(to.id,existing.id);
    toast('Already in '+to.name+' · selected existing layer');return;
   }
   if(entry.type==='scene'&&!nestable(to,byId(entry.id)))throw Error('A scene cannot contain itself, even through another scene.');
  }
  if(active()&&to.id!==sid){
   const showing=to.id===current()?.id;
   return sourceLibrary.sure({text:'Add “'+(entry.label||entry.name)+'” to “'+to.name+'”?',scene:to},async()=>{
    if(showing&&current()?.id!==to.id)throw Error('Another scene is showing now. Drop it again.');
    await insert(entry,at,byId(to.id));
   });
  }
  await insert(entry,at,to);
 }
 let dragging=null;
 // Between two scenes, or inside one. Behind a scene whose layers are open there is no place: there the next one begins.
 function between(drop,id,y){
  if(!drop){const last=[...el('designTree').querySelectorAll('[data-outline]')].at(-1);return last&&{row:last,end:true,after:true};}
  const r=drop.getBoundingClientRect(),part=(y-r.top)/r.height,open=drop.querySelector('.scene-toggle')?.getAttribute('aria-expanded')==='true';
  if(drop.dataset.scene===id)return {row:drop,own:true};
  return part<.3?{row:drop}:part>.7&&!open?{row:drop,after:true}:null;
 }
 function sort(id,to){
  if(to.own)return;
  const all=director.ordered().map(g=>g.id).filter(n=>n!==id),at=to.end?all.length:all.indexOf(to.row.dataset.scene)+(to.after?1:0);
  director.reorder(byId(id)?.name,at);drawTree(true);
 }
 function dragRow(row,entry){
  row.ondragstart=e=>e.preventDefault();
  row.addEventListener('pointerdown',e=>{
   if(e.button!==0||dragging||e.target.closest('.layer-tools,.disclose'))return;
   const origin={x:e.clientX,y:e.clientY};
   const pointer=e.pointerId;
   function clear(){
    for(const x of [dragging?.target,dragging?.order?.row])x?.classList.remove('drop-before','drop-after','drop-scene');
    el('designSurface').classList.remove('can-drop');
   }
   const move=e=>{
    if(pointer!==e.pointerId)return;
    if(!(e.buttons&1))return up({type:'lost',pointerId:pointer});
    if(!dragging&&Math.hypot(e.clientX-origin.x,e.clientY-origin.y)<6)return;
    if(!dragging){
     const ghost=node('span','layer-drag',entry.name);document.body.append(ghost);
     dragging={entry,ghost};row.classList.add('dragging');document.body.classList.add('dragging-layer');el('designTree').setPointerCapture(pointer);
    }
    clear();
    Object.assign(dragging.ghost.style,{left:e.clientX+10+'px',top:e.clientY+9+'px'});
    const over=document.elementFromPoint(e.clientX,e.clientY);
    const drop=over?.closest('[data-owner][data-layer],[data-owner][data-scene],[data-board-scene]')||null;
    dragging.target=drop;dragging.after=false;
    dragging.order=entry.type==='scene'&&over?.closest('#designTree')&&(!drop||drop.dataset.scene)?between(drop,entry.id,e.clientY):null;
    if(dragging.order){if(!dragging.order.own)dragging.order.row.classList.add(dragging.order.after?'drop-after':'drop-before');}
    else if(entry.type==='layer'&&drop?.dataset.layer&&drop.dataset.owner===entry.owner&&drop.dataset.layer!==entry.id){
     dragging.after=e.clientY>=drop.getBoundingClientRect().top+drop.offsetHeight/2;
     drop.classList.add(dragging.after?'drop-after':'drop-before');
    }else if(drop)drop.classList.add('drop-scene');
    dragging.inside=!!over?.closest('#designSurface');
    el('designSurface').classList.toggle('can-drop',dragging.inside);
   };
   const up=guarded(async e=>{
    if(e.pointerId!==undefined&&e.pointerId!==pointer)return;
    window.removeEventListener('pointermove',move);window.removeEventListener('pointerup',up);
    window.removeEventListener('pointercancel',up);window.removeEventListener('blur',up);window.removeEventListener('keydown',stop,true);
    if(!dragging||dragging.entry!==entry)return;
    const {ghost,target,after,inside,order}=dragging;
    clear();ghost.remove();row.classList.remove('dragging');document.body.classList.remove('dragging-layer');dragging=null;
    const cancel=e=>{e.preventDefault();e.stopImmediatePropagation();};
    const parent=el('designTree');
    parent.addEventListener('click',cancel,true);setTimeout(()=>parent.removeEventListener('click',cancel,true),0);
    if(e.type!=='pointerup')return;
    if(inside||target)sourceLibrary.close();
    if(order)return sort(entry.id,order);
    if(inside)return dropEntry(entry,scene(),point(e.clientX,e.clientY));
    if(!target)return;
    const {owner,boardScene,layer}=target.dataset;
    if(entry.type==='layer'&&layer&&owner===entry.owner){
     const all=byId(owner)?.items;
     const i=all?.find(x=>x.id===entry.id),destination=all?.find(x=>x.id===layer);
     if(!i||!destination||i===destination||locks(i))return;
     const order=destination.transform.order-(after?1:0)+(i.transform.order>destination.transform.order?1:0);
     return patch(i,{order_position:limited(order,0,all.length-1)},owner);
    }
    let at=null;
    if(boardScene){
     const r=target.getBoundingClientRect(),[w,h]=frame();
     at={x:(e.clientX-r.left)*w/r.width,y:(e.clientY-r.top)*h/r.height};
    }
    await dropEntry(entry,byId(owner||boardScene),at);
   });
   window.addEventListener('pointermove',move);window.addEventListener('pointerup',up);
   const stop=e=>{if(e.key!=='Escape'||!dragging)return;e.preventDefault();e.stopImmediatePropagation();up({type:'stopped',pointerId:pointer});};
   window.addEventListener('pointercancel',up);window.addEventListener('blur',up);window.addEventListener('keydown',stop,true);
  });
 }
 const more='M4 12h.4M12 12h.4M20 12h.4';
 const collapse='M8 5l7 7-7 7',disclosed='M5 9l7 7 7-7';
 function drawTree(force=false){outline?.draw(force);}
 function properties(i=picked()[0]){
  if(!i)return;
  if(sourceType(i.source)==='scene')return open(i.source.id);
  tools().properties(itemSource(i),scene());
 }
 function pop(e,title,rows){
  const held=document.activeElement,from=e?.target?.closest?.('button,[tabindex]')||(held===document.body?null:held);
  e?.preventDefault?.();e?.stopPropagation?.();closeContext();closePalette();tools().opener(from);
  // With the keyboard on the picture, the menu belongs to the chosen layer.
  const chosen=e?.type==='keydown'&&e.target.closest?.('#designViewport')&&el('designHandles').querySelector('.selection-box');
  tools().menu(title,rows,{at:chosen||undefined,home:e?.target||'#designViewport'});
 }
 // The menu of a layer. What it does to itself comes first, then where it is, then everything that is needed less often.
 function menu(e,i){
  if(!i)return canvasMenu(e);
  if(!sel.has(i.id))choose(i);
  const {shapes}=tools(),list=picked(true),several=list.length>1,s=scene(),seen=visual(i),locked=locks(i),canMove=seen&&!locked;
  const graphic=webGraphics.is(i.source),link=sourceType(i.source)==='scene',on=i.transform.visible,app=appAudio.app(i.source),discord=app&&appAudio.discord(i.source);
  const lock=!i.children?.length&&[locked?'Unlock':'Lock','lock',()=>patch(i,{locked:!locked})];
  const twin=graphic&&['Duplicate','copy',()=>duplicateGraphic(i),'Ctrl D'];
  pop(e,label(i),[
   [link?'Open this scene':'Settings','props',()=>properties(i),'Enter'],
   ['Rename…','M5 19l4-1L20 7l-3-3L6 15zM4 21h16',()=>rename(i),'F2'],
   several?[folders.has(i.id)?'Ungroup':'Group '+list.length+' layers','M4 8V4h4m8 0h4v4m0 8v4h-4m-8 0H4v-4M8 8h8v8H8z',()=>group(folders.has(i.id)),'Ctrl G']:twin,
   '-',
   app&&[discord?'Mute Discord in Studio':'Mute app',appAudio.muteIcon,()=>discord?appAudio.mute():appAudio.mix(i.source,'off')],
   [seen?on?'Hide':'Show':on?'Turn off in this scene':'Turn on in this scene','eye',()=>patch(i,{visible:!on})],
   locked&&lock,
   canMove&&[several?'Position of '+list.length+' layers':'Position',shapes.place,placing(list,i)],
   ['More','more',[
    several&&twin,!locked&&lock,
    canMove&&['Animate…','M12 2 3 12l9 10 9-10zM7 12h10',()=>layerMotion.open(s,i)],
    native&&i.source.kind==='media'&&['Animate in Edit…','M4 5h16v14H4zM8 5v14m8-14v14M4 12h4m8 0h4',()=>motionSequence.open(s,i)],
    native&&motionSequence.recentFor(s,i)&&['Resume animation draft','scene',()=>motionSequence.resume(s,i)],
    i.source.kind==='droid_cam'&&['DroidCam setup…','phone',()=>deviceDesk.phone(i.source)],
    onProgram()&&!link&&seen&&!graphic&&['Adjust color','color',()=>{selectSource(itemSource(i));showRoom('color');}],
    typeof captureDesk!=='undefined'&&!link&&!graphic&&['Effects','layers',()=>captureDesk.effects(itemSource(i),s)],
    sourceLibrary.pinLayer(i),
    !link&&['Add to another scene…',shapes.toOther,()=>tools().useIn(itemSource(i))]]],
   ['Ask in chat…','ai',()=>tools().ask(tools().sourceContext(i.source))],
   '-',!locked&&['Remove from scene…','remove',()=>tools().remove(itemSource(i),s),'danger']
  ]);
 }
 // Beside every layer, or on the free space of the list: the scene itself.
 function canvasMenu(e){
  const s=scene(),at=e?.target?.closest('#designViewport')?point(e.clientX,e.clientY):null,ctx={kind:'scene',name:s.name,id:s.id};
  pop(e,s.name,[
   ['Add…','add',()=>sourcePicker(s,'',at)],['New scene…',tools().shapes.newScene,tools().createScene],['Duplicate scene…','copy',()=>duplicate(s)],
   '-',['Cinema mode','fit',()=>toggleCinema(true),'F'],
   ['More','more',[
    ['Titles and overlays…','M3 5h18v14H3zM6 15h7m-7-3h4',()=>webGraphics.library(s,at)],
    native&&['Animate a character…','M3 7l9-5 9 5v10l-9 5-9-5zM3 7l9 5 9-5m-9 5v10',()=>motionSequence.open(s,null,null,{at})],
    native&&motionSequence.recentFor(s,null)&&['Resume animation draft','scene',()=>motionSequence.resume(s)],
    ['Put another scene in…','corner',()=>nest(s)],['Connect camera…','camera',()=>deviceDesk.choose(s)],
    ['Suggest a layout','M4 5h16v14H4zM4 10h16M10 10v9',()=>tools().ask(ctx,'Suggest a layout for '+s.name+' with clear framing and room for titles.')],
    recentAction()]],
   ['Ask in chat…','ai',()=>tools().ask(ctx)],
   '-',removeAction(s)
  ]);
 }
 // Where the chosen layers are. The button under the picture opens the same page. What only one of them can do says which one.
 function placing(list,i=list[0]){
  const several=list.length>1,name=label(i),which=several?'“'+(name.length>14?name.slice(0,12).trimEnd()+'…':name)+'”':'',top=items().length-1,go=(name,shape,type)=>[name,shape,()=>arrange(type)];
  const mirror=go('Mirror','M12 3v18M3 17h5V7zM21 17h-5V7z','mirror');
  return [
   go('Fit to frame','fit','fit'),go('Fill the frame','M3 3h18v18H3zM9 9H6V6m9 9h3v3','fill'),go('Picture in picture','corner','pip'),
   i.transform.order<top&&[several?'Bring '+which+' to front':'Bring to front','front',()=>patch(i,{order_position:top})],
   i.transform.order>0&&[several?'Send '+which+' to back':'Send to back','back',()=>patch(i,{order_position:0})],
   several?['Spread out','M3 6h5v12H3zM9.5 6h5v12h-5zM16 6h5v12h-5z',[
    ['Side by side','M3 5h8v14H3zM13 5h8v14h-8z',()=>alignFlex('row')],['One above the other','M4 3h16v8H4zM4 13h16v8H4z',()=>alignFlex('column')],go('Tile','grid','grid')]]:mirror,
   ['Align','M4 3v18M8 6h12v4H8zM8 14h7v4H8z',[
    go('Center','M3 12h18M12 3v18M6 6h12v12H6z','center'),
    go('Left edge','M4 4v16M8 7h8v4H8zM8 14h12v4H8z','left'),go('Right edge','M20 4v16M8 7h8v4H8zM4 14h12v4H4z','right'),
    go('Top edge','M4 4h16M7 8v8h4V8zM14 8v12h4V8z','up'),go('Bottom edge','M4 20h16M7 16V8h4v8zM14 16V4h4v12z','down'),
    go('Left half','M3 5h18v14H3zM12 5v14M6 9h3m-3 3h3m-3 3h3','leftHalf'),go('Right half','M3 5h18v14H3zM12 5v14M15 9h3m-3 3h3m-3 3h3','rightHalf'),several&&mirror]],
   [several?'Exact position of '+which+'…':'Exact position and size…','props',()=>geometry(i)]
  ];
 }
 function arrangeMenu(e){
  const list=picked(true);
  if(list.length)pop(e,list.length>1?list.length+' layers':label(list[0]),placing(list));
 }
 function geometry(i){
  if(!i||locks(i))return;
  const wrap=node('div','source-settings'),fields=node('div','field-pairs');
  const {field,number}=tools(),id=i.id,target=sid;
  function adjust(fn){
   if(sid!==target||!find(id))throw Error('Open the original scene to move this layer.');
   return change(fn,'coordinates',[find(id)]);
  }
  const b=box(i);
  for(const [n,key] of ['X','Y','Width','Height','Angle'].entries()){
   const bounds=n>=2&&n<=3;
   const start=[...i.transform.pos,b.w,b.h,i.transform.rot][n];
   fields.append(field(key,number(Math.round(start*100)/100,bounds?1:n===4?-360:-32768,n===4?360:32768,v=>adjust((t,j)=>{
    if(bounds){const dim=box(j).size.slice();dim[n-2]=v;t.bounds=dim;t.bounds_type='scale_inner';}
    else if(n<2)t.pos[n]=v;else t.rot=v;
   }),.1)));
  }
  const crop=tools().section('Crop');
  for(const side of ['left','top','right','bottom']){
   const axis=side==='left'||side==='right'?0:1;
   crop.append(field(side[0].toUpperCase()+side.slice(1),number(i.transform.crop[side],0,16384,v=>adjust((t,j)=>{
    t.crop[side]=limited(Math.round(v),0,t.crop[side]+box(j,t).natural[axis]-1);
   }))));
  }
  wrap.append(fields,crop,action('Fit to frame','Fit to frame','fit',()=>arrange('fit',[find(id)])));
  panels.utility('placement',label(i),wrap,{id:i.source.id,scene:sid});
 }
 function rename(i){
  const f=node('form','simple-form'),name=node('input'),apply=node('button','commit','Rename');
  name.required=true;name.value=label(i);name.maxLength=96;name.setAttribute('aria-label','Layer name');
  f.append(name,node('p','muted','The original source keeps its name.'),apply);
  f.onsubmit=e=>{e.preventDefault();if(!name.value.trim())return;aliases.set(i.id,name.value.trim());projectDesk.touch();closeModal();drawTree(true);drawLayers(true);rightColumn.paint();};
  modal('Rename layer',f,{width:300,home:`.layer-row[data-layer="${i.id}"]`});name.focus();name.select();
 }
 async function duplicateGraphic(i){
  const same=projectDesk.stay(),t=copy(i.transform),d=await webGraphics.add(i.source.settings.template,scene(),copy(i.source.settings),null,false);
  same();await open(sid,d.id);same();await change(v=>{
   const order=v.order;Object.assign(v,t,{order,pos:t.pos.map(n=>n+24)});
  });
 }
 // Recovery data belongs to the capture owner, never the DOM. An edit
 // keeps one receipt, including for redo after a different layer has changed.
 let listBusy=false,recent=[];
 const trashIcon='M4 6h16M9 6V3h6v3M6 6l1 15h10l1-15M10 10v7m4-7v7';
 const restoreIcon='M4 3v6h6M4 9a9 9 0 1 1 0 6M12 7v5l3 2';
 const recentAction=()=>recent.length?['Recently removed…',restoreIcon,showRemoved]:null;
 const removeAction=(s,name='Remove scene…')=>native&&s.id!==current()?.id&&[name,trashIcon,()=>reviewRemoval(s),'danger'];
 function layers(n){return String(n)+(n===1?' layer':' layers');}
 async function review(s){
  if(!s||listBusy||gesture||pump||dragging||ink||projectDesk.loading())throw Error('Finish the current edit before changing scenes.');
  return projectDesk.sceneChange('review_scene',{scene:s.id,expected:s});
 }
 async function reconcileHistory(result,removing,focus){
  const target=result.scene;
  epoch++;refreshing=false;signature='';lastSync=0;
  if(removing){
   recent=[result,...recent].slice(0,24);
   if(sid===target){
    sid=current()?.id;view=null;sel.clear();
    el('designStream').removeAttribute('src');
   }
   if(state.context?.id===target)selectContext('studio','Studio');
  }else recent=recent.filter(r=>r.key!==result.key);
  projectDesk.touch();
  // The graph is already committed. A monitor or layout refresh can be
  // retried and must never turn this operation into a second removal.
  try{
   await fullRefresh();
   const targetId=focus&&byId(focus)?focus:byId(sid)?sid:current()?.id;
   if(visible()&&targetId)await open(targetId,null,{outline:true});
   webGraphics.synchronize(!removing);
   if(sceneBoard.on())sceneBoard.layout();
   drawTree(true);controls();director.update();
   recent=await projectDesk.sceneChange('removed_scenes');
   if(!stepping)pruneRemoved();
   drawTree(true);
  }catch{
   toast('The scene list changed. Reopen Scenes to refresh the picture.');
  }
 }
 function pruneRemoved(){
  const keys=new Set(recent.map(x=>x.key));
  for(const h of history.values()){
   for(const stack of [h.past,h.future])for(let i=stack.length-1;i>=0;--i){
    const k=stack[i].removed;
    if(k&&!keys.has(k))stack.splice(i,1);
   }
  }
 }
 async function applyHistory(action,payload,focus){
  if(listBusy||gesture||pump||dragging||ink)throw Error('Finish the current edit first.');
  listBusy=true;
  try{
   const result=await projectDesk.sceneChange(action,payload);
   if(action==='restore_scene')result.key=payload.key;
   await reconcileHistory(result,action==='remove_scene',focus);
   return result;
  }finally{listBusy=false;}
 }
 async function performRemoval(approved,liveDialog){
  // Save a recoverable version before releasing any native input.
  await projectDesk.checkpoint(true);
  if(liveDialog&&(!liveDialog.isConnected||el('modalBackdrop').hidden))return;
  const {scene:id,digest}=approved;
  const owner=sid===id?current()?.id:sid||current()?.id;
  const removed=await applyHistory('remove_scene',{scene:id,key:approved.key},owner);
  if(liveDialog?.isConnected)closeModal();
  recordEdit(owner,{removed:removed.key,async run(redo){
   if(redo){
    const check=await review(byId(id));
    if(check.digest!==digest)throw Error('The restored scene has changed. Review it before removing it again.');
    const result=await applyHistory('remove_scene',{scene:id,key:check.key},owner);
    this.removed=result.key;
    toast('Removed '+result.name);
   }else{
    const restored=await applyHistory('restore_scene',{key:this.removed},owner);
    this.removed=null;
    toast('Restored '+restored.name);
   }
  }});
  toast('Removed '+removed.name+' · Ctrl Z to undo');
  return removed;
 }
 async function removeScene(id,expected){
  // A connected undo may release only its own unchanged empty draft.
  if(!expected||expected.id!==id||expected.items?.length!==0)throw Error('Review this scene in Studio before removing it.');
  await drain();
  return performRemoval(await review(expected));
 }
 async function reviewRemoval(s){
  await drain();
  const approved=await review(s);
  if(!byId(s.id)||projectDesk.loading())return;
  const wrap=node('div','simple-form scene-removal'),summary=node('div','scene-history-item');
  const label=node('div','scene-history-info');
  label.append(node('strong','',approved.name),node('small','muted',layers(approved.layers)));
  summary.append(tools().icon('scene'),label);
  const note=node('p','muted','Studio saves a version first. You can bring the scene back with Undo, or later from Recently removed.');
  const warning=node('p','source-error');warning.setAttribute('role','alert');warning.hidden=true;
  const buttons=node('div','dialog-actions');
  const cancel=action('Cancel','Cancel',null,closeModal);
  const confirm=action('Remove scene','Remove scene',null,async()=>{
   if(confirm.disabled)return;
   cancel.disabled=confirm.disabled=true;
   try{await performRemoval(approved,wrap);}
   catch(e){
    warning.textContent=String(e.message||e);warning.hidden=false;
    confirm.hidden=true;cancel.disabled=false;cancel.textContent='Close';cancel.setAttribute('aria-label','Close');cancel.focus();
   }
  },'danger-commit');
  buttons.append(cancel,confirm);wrap.append(summary,note,warning,buttons);
  modal('Remove this scene?',wrap);cancel.focus();
 }
 async function showRemoved(){
  const from=openAt.last()||undefined,rows=await projectDesk.sceneChange('removed_scenes');
  recent=rows;pruneRemoved();drawTree(true);
  if(!rows.length)return toast('No removed scenes in this session.');
  const wrap=node('div','simple-form scene-removal'),list=node('div','scene-history-list'),issue=node('p','source-error');
  issue.hidden=true;issue.setAttribute('role','alert');
  wrap.append(node('p','muted','A scene comes back as it was. What viewers see does not change. For older ones, open a saved version in Projects.'),list,issue);
  for(const entry of rows){
   const row=node('div','scene-history-item'),info=node('div','scene-history-info');
   info.append(node('strong','',entry.name),node('small','muted',layers(entry.layers)));
   const restore=action('Restore','Restore '+entry.name,null,async()=>{
    if(listBusy||restore.disabled)return;
    restore.disabled=true;
    try{
     await drain();
     const result=await applyHistory('restore_scene',{key:entry.key},entry.scene);
     pruneRemoved();
     controls();closeModal();toast('Restored '+result.name);
    }catch(e){issue.textContent=String(e.message||e);issue.hidden=false;restore.disabled=false;}
   });
   row.append(tools().icon('scene'),info,restore);list.append(row);
  }
  modal('Recently removed',wrap,{width:360,at:from});list.querySelector('button')?.focus();
 }
 function sceneMenu(e,s){
  const ctx={kind:'scene',name:s.name,id:s.id};
  pop(e,s.name,[
   s.id!==sid&&['Edit scene','layers',()=>open(s.id)],
   s.id!==current()?.id&&[state.studio.studio.transitions.studio_mode?'Set as next':'Show this scene','scene',()=>take(s)],
   nested(scene()).some(n=>n.id===s.id)&&['Put into “'+scene().name+'”','corner',()=>insert({type:'scene',id:s.id})],
   '-',['Add…','add',()=>sourcePicker(s)],['Duplicate…','copy',()=>duplicate(s)],
   ['More','more',[
    ['Animate layers…','M12 2 3 12l9 10 9-10zM7 12h10',()=>layerMotion.open(s)],
    native&&motionSequence.recentFor(s,null)&&['Resume animation draft','scene',()=>motionSequence.resume(s)],
    native&&['Scene lighting…','M9 17h6m-5 4h4M8 14C1 5 12-1 17 6q3 5-1 8',()=>lightsDesk.open(s)],
    recentAction()]],
   ['Ask in chat…','ai',()=>tools().ask(ctx)],
   '-',removeAction(s,'Remove…')
  ]);
 }
 function duplicate(s=scene()){
  const f=node('form','simple-form'),name=node('input'),apply=node('button','commit','Create copy'),note=node('p','muted','The copy gets its own layout. Its cameras and graphics stay linked to the original.');
  name.value=workspaceUI.distinct(s.name+' copy');name.maxLength=120;name.required=true;
  f.append(tools().field('Scene name',name),note,apply);
  f.onsubmit=guarded(async e=>{
   e.preventDefault();if(!name.value.trim()||apply.disabled)return;
   apply.disabled=true;
   try{
    const created=await api('design_duplicate',{scene:s.id,name:name.value.trim()});await fullRefresh();
    if(!f.isConnected||el('modalBackdrop').hidden)return toast('Added “'+name.value.trim()+'”.');
    closeModal();await open(created.id);
   }catch(error){note.className='source-error';note.textContent=error.message||error;}
   finally{apply.disabled=false;}
  });
  modal('Duplicate scene',f,{width:320,home:`.outline-scene[data-scene="${s.id}"]`});name.focus();name.select();
 }
 function jump(program=false){
  const list=node('div','scene-picker'),input=node('input'),body=node('div','scene-choices');
  input.type='search';input.placeholder='Find a scene';input.setAttribute('aria-label',input.placeholder);
  function refresh(){
   body.replaceChildren();
   for(const s of state.studio.scenes.filter(g=>g.name.toLowerCase().includes(input.value.trim().toLowerCase()))){
    const b=makeRow(s.name,(program?'Switch to ':'Edit scene ')+s.name,'scene',()=>{
     closeModal();if(program)return switchScene(s.name);return open(s.id);
    });
    if(s.id===current()?.id)b.append(node('small','program-tag',sceneOutline.doing(s)));
    if(!program&&s.id===sid)b.append(tools().icon('ok'));
    body.append(b);
   }
  }
  input.oninput=refresh;input.onkeydown=e=>{if(e.key==='Enter')body.querySelector('button')?.click();};
  list.append(input,body,action('New scene','Create a new scene','add',tools().createScene));
  modal(program?(state.studio.studio.transitions.studio_mode?'Set the next scene':'Show a scene'):'Edit a scene',list,{width:320,tall:360,home:'#documentButton'});refresh();input.focus();
 }
 async function take(s){
  if(!s)return;
  if(s.id===current()?.id)return duplicate(s);
  const studio=state.studio.studio.transitions.studio_mode;
  if(active()&&!studio){
   const f=node('div','simple-form'),actions=node('div','dialog-actions');
   actions.append(button('Cancel','Cancel',closeModal),action('Show now','Show now',null,async()=>{closeModal();await switchScene(s.name);await pull(true);},'commit'));
   f.append(node('p','','Show “'+s.name+'” now? '+(state.streaming?'Viewers see it right away.':'It is recorded right away.')),actions);modal(state.streaming?'You are live':'You are recording',f);return;
  }
  await switchScene(s.name);await pull(true);
  toast(s.name+(studio?' is next':' is showing'));
 }
 // The operator can draw directly in the composition while it is being
 // output. Guides, cursor feedback and text selection stay outside Program.
 let drawMode='',ink=null,inline=null;
 function drawing(mode=''){
  if(mode&&sceneBoard.sourceMode())sceneBoard.focus();
  if(inline)inline.blur();
  drawMode=drawMode===mode?'':mode;
  const vp=el('designViewport');
  vp.dataset.draw=drawMode;
  for(const [k,id]of [['plain','headerText'],['shape','headerShape'],['pen','headerPen']])el(id)?.setAttribute('aria-pressed',String(k===drawMode));
  if(drawMode){hand=false;choose();vp.focus({preventScroll:true});}
  controls();
 }
 function startStroke(e){
  if(!drawMode||e.button!==0||ink)return;
  const p=point(e.clientX,e.clientY),[w,h]=frame();
  if(p.x<0||p.x>w||p.y<0||p.y>h)return;
  const canvas=node('canvas','design-sketch');canvas.width=w;canvas.height=h;
  el('designSurface').append(canvas);
  const ctx=canvas.getContext('2d');
  ink={start:p,last:p,points:[p],canvas,ctx,mode:drawMode,id:e.pointerId};
  ctx.strokeStyle='#ffba75';ctx.lineCap='round';ctx.lineJoin='round';
  el('designViewport').setPointerCapture(e.pointerId);e.preventDefault();
 }
 function extendStroke(e){
  if(!ink||ink.id!==e.pointerId)return;
  const {ctx,start,last,mode,canvas}=ink;
  const p=point(e.clientX,e.clientY);
  p.x=limited(p.x,0,canvas.width);p.y=limited(p.y,0,canvas.height);
  if(mode==='pen'){
   if(ink.points.length>=896)return;
   ctx.lineWidth=10;ctx.beginPath();ctx.moveTo(last.x,last.y);ctx.lineTo(p.x,p.y);ctx.stroke();ink.points.push(p);
  }else{
   const dx=p.x-start.x,dy=p.y-start.y;
   if(e.shiftKey&&mode==='shape')p.y=start.y+Math.sign(dy)*Math.abs(dx);
   ctx.clearRect(0,0,canvas.width,canvas.height);ctx.lineWidth=2;
   ctx.fillStyle=mode==='shape'?'#ffba75af':'#fff1';ctx.fillRect(start.x,start.y,dx,p.y-start.y);ctx.strokeRect(start.x,start.y,dx,p.y-start.y);
  }
  ink.last=p;
 }
 async function endStroke(cancel=false){
  const stroke=ink;if(!stroke)return;
  ink=null;drawing();
  const {canvas,points,start,last,mode,id}=stroke;
  canvas.remove();const vp=el('designViewport');if(vp.hasPointerCapture(id))vp.releasePointerCapture(id);
  if(cancel||!visible()||!scene())return;
  const sketched=mode==='pen',text=mode==='plain',type=text?'plain':'shape';
  const xs=points.map(p=>p.x),ys=points.map(p=>p.y);
  let x=sketched?Math.min(...xs)-9:Math.min(start.x,last.x),y=sketched?Math.min(...ys)-9:Math.min(start.y,last.y);
  let w=sketched?Math.max(...xs)-x+9:Math.abs(start.x-last.x),h=sketched?Math.max(...ys)-y+9:Math.abs(start.y-last.y);
  if(!sketched&&w<12&&h<12){w=text?760:360;h=text?155:240;x=Math.max(0,Math.min(x,canvas.width-w));y=Math.max(0,Math.min(y,canvas.height-h));}
  if(sketched&&points.length<2)return;
  w=limited(w,32,3840);h=limited(h,24,2160);
  const props={width:Math.round(w),height:Math.round(h)};
  if(text)Object.assign(props,{fontSize:Math.round(limited(h*.64,14,260)),padding:Math.round(limited(h*.08,3,35)),align:'left'});
  if(sketched)Object.assign(props,{shape:'Freehand',stroke:10,strokePoints:points.map(p=>[Math.round((p.x-x)*10000/w)/10000,Math.round((p.y-y)*10000/h)/10000])});
  const target=sid;
  const added=await webGraphics.add(type,scene(),props,null,false);
  const t=copy(added.transform);t.pos=[Math.round(x),Math.round(y)];t.bounds=[w,h];
  await api('design_move',{scene:target,changes:[{id:added.id,transform:t}]});
  await open(target,added.id);const i=find(added.id);
  if(i)added(scene(),i);
  if(i&&text)inlineEdit(i);else if(i)properties(i);
 }
 function inlineEdit(i){
  const source=i.source,original=copy(source.settings),target=scene(),owner=projectDesk.windowTicket();
  const label=original.template==='shape'&&!['Freehand','Line'].includes(original.shape);
  if(!label&&original.template!=='plain'||locks(i)||original.dataLink?.id&&!original.dataLink.paused)return properties(i);
  if(inline)inline.blur();rightColumn.settle('typing');
  const input=node('textarea','inline-graphic'),b=box(i);
  inline=input;input.value=original.title||'';input.maxLength=label?200:1024;input.spellcheck=false;
  const size=label?graphicStyle.labelSize(original):original.fontSize;
  input.setAttribute('aria-label','Edit on-screen text');
  const scale=rect().width/frame()[0]*b.w/original.width;
  Object.assign(input.style,{fontFamily:original.font,fontSize:Math.max(10,size*scale)+'px',
    textAlign:original.align,fontWeight:original.weight,lineHeight:original.leading/100,letterSpacing:original.tracking*scale+'px',
    color:original.ink,padding:original.padding*scale+'px',paddingTop:Math.max(0,(b.h*rect().height/frame()[1]-size*scale*original.leading/100)/2)+'px'});
  if(label){input.style.background=original.accent;input.style.borderRadius=(original.radius||0)*scale+'px';}
  coords(input,i);el('designSurface').append(input);input.focus();input.select();
  let writing=false,timer,next=null,closed=false,committed=original.title;
  const send=async()=>{
   if(writing||next==null)return;
   const title=next;next=null;
   if(committed===title)return;
   writing=true;
   try{await webGraphics.saveTitle(source,target,title,owner);committed=title;}
   catch(e){toast(e.message||e);}
   finally{writing=false;if(next!=null)send();}
  };
  input.flush=send;input.oninput=()=>{clearTimeout(timer);next=input.value;timer=setTimeout(send,95);};
  input.onkeydown=e=>{
   e.stopPropagation();
   if(e.key==='Escape'){e.preventDefault();input.value=original.title;input.blur();}
   if(e.key==='Enter'&&!e.shiftKey&&!e.isComposing){e.preventDefault();input.blur();}
  };
  input.onblur=()=>{
   if(closed)return;closed=true;clearTimeout(timer);next=input.value;textEdit(target.id,i.id,original.title,next);send();
   inline=null;input.remove();
   // Its settings come back when the words are saved, so they never show the old ones.
   guarded(async()=>{while(writing||next!=null)await new Promise(r=>setTimeout(r,30));await pull(true);if(!inline)rightColumn.follow();})();
  };
  input.onpointerdown=input.ondblclick=e=>e.stopPropagation();
 }
 function alignFlex(type){
  const list=picked(true).slice().reverse();if(list.length<2)return;
  const [w,h]=frame(),horizontal=type==='row';
  const dim=list.map(i=>box(i)),axis=horizontal?0:1,extent=horizontal?w:h;
  const gap=24,space=extent-(list.length+1)*gap;
  const ratio=Math.max(.01,Math.min(1,space/dim.reduce((sum,b)=>sum+b.size[axis],0)));
  const total=dim.reduce((sum,b)=>sum+b.size[axis]*ratio,0)+(list.length-1)*gap;
  let left=(extent-total)/2;
  return change((t,i,j)=>{
   const width=dim[j].w*ratio,height=dim[j].h*ratio;
   setRect(t,i,horizontal?left:(w-width)/2,horizontal?(h-height)/2:left,width,height);
   left+=dim[j].size[axis]*ratio+gap;
  },'',list);
 }

 const atPoint=p=>sorted().filter(i=>visual(i)&&!locks(i)&&i.transform.visible&&contains(i,p));
 function pointer(e){
  if(sceneBoard.on()&&!e.target.closest('#designSurface'))return;
  if(drawMode&&view&&!e.target.closest('button,#canvasCaption,#designControls,#emptyDesign'))return startStroke(e);
  if(gesture||e.buttons!==1&&e.buttons!==4||e.target.closest('button,#canvasCaption,#designControls,#emptyDesign')||!view)return;
  if(e.button!==0&&e.button!==1||document.documentElement.classList.contains('cinema'))return;
  const p=point(e.clientX,e.clientY),vp=el('designViewport');
  const pan=hand||pinch||e.button===1;
  if(!pan&&pump)return;
  const handle=e.target.closest('[data-handle]')?.dataset.handle;
  let i=null;
  if(!pan){
   const hit=atPoint(p),held=hit.find(v=>sel.has(v.id));
   i=handle?picked(true)[0]:e.altKey?hit[(hit.indexOf(held)+1)%hit.length]:held||hit[0];
   if(!i){choose();vp.focus({preventScroll:true});return;}
   if(e.shiftKey&&!handle){choose(i,true);return;}
   if(!sel.has(i.id))choose(i);
  }
  const selected=pan?[]:picked(true);
  const base=selected.map(layer=>({i:layer,b:box(layer),t:copy(layer.transform)}));
  gesture={id:e.pointerId,pan,p,x:e.clientX,y:e.clientY,shift:[...shift],handle,base,selected,before:snapshot(selected),moved:false,last:0};
  vp.setPointerCapture(e.pointerId);vp.focus({preventScroll:true});e.preventDefault();vp.classList.add('dragging');
 }
 function offset(p,d,axis,e){
  if(!snaps||e.altKey||!gesture.base.length||gesture.handle)return d;
  const [w,h]=frame(),scale=[w,h][axis],threshold=w*6/rect().width;
  const marks=[0,scale/2,scale];
  for(const i of items()){
   if(!visual(i)||sel.has(i.id)||!i.transform.visible||i.transform.rot)continue;
   const b=box(i),start=axis?b.y:b.x;marks.push(start,start+b.size[axis]/2,start+b.size[axis]);
  }
  let best=threshold,gap=0,line;
  for(const {b,t} of gesture.base){
   if(t.rot)continue;
   const start=(axis?b.y:b.x)+d;
   for(const x of [start,start+b.size[axis]/2,start+b.size[axis]])for(const mark of marks){
    if(Math.abs(x-mark)<best){best=Math.abs(x-mark);gap=mark-x;line=mark;}
   }
  }
  if(line!==undefined){
   const guide=node('i',axis?'snap-horizontal':'snap-vertical');
   guide.style[axis?'top':'left']=line*100/scale+'%';el('designHandles').append(guide);
  }
  return d+gap;
 }
 function clearSnaps(){for(const n of el('designHandles').querySelectorAll('.snap-vertical,.snap-horizontal'))n.remove();}
 function move(e){
  if(ink)return extendStroke(e);
  const drag=gesture;
  if(!drag||drag.id!==e.pointerId)return;
  if(!drag.moved&&Math.hypot(e.clientX-drag.x,e.clientY-drag.y)<2)return;
  drag.moved=true;
  if(drag.pan){
   shift=[drag.shift[0]+e.clientX-drag.x,drag.shift[1]+e.clientY-drag.y];fit();return;
  }
  const p=point(e.clientX,e.clientY),k=drag.handle;
  clearSnaps();
  let dx=p.x-drag.p.x,dy=p.y-drag.p.y;
  if(e.shiftKey&&!k){if(Math.abs(dx)>Math.abs(dy))dy=0;else dx=0;}
  dx=offset(p,dx,0,e);dy=offset(p,dy,1,e);
  for(const {i,b,t} of drag.base){
   const next=copy(t);
   if(k==='rot'){
    const initial=Math.atan2(drag.p.y-b.cy,drag.p.x-b.cx),theta=Math.atan2(p.y-b.cy,p.x-b.cx);
    const angle=t.rot+(theta-initial)*180/Math.PI;
    next.rot=e.shiftKey?Math.round(angle/15)*15:Math.round(angle*10)/10;
    const v=rotate((b.origin[0]-.5)*b.w,(b.origin[1]-.5)*b.h,next.rot);
    next.pos=[b.cx+v[0],b.cy+v[1]];
   }else if(k){
    const [u,v]=rotate(dx,dy,-t.rot),sx=k.includes('w')?-1:k.includes('e')?1:0,sy=k.includes('n')?-1:k.includes('s')?1:0;
    let w=limited(b.w+sx*u,8,16000),h=limited(b.h+sy*v,8,16000);
    if(!e.shiftKey){
     const r=sx&&sy?(Math.abs(w-b.w)/b.w>Math.abs(h-b.h)/b.h?w/b.w:h/b.h):(sx?w/b.w:h/b.h);
     w=b.w*r;h=b.h*r;
    }
    const delta=rotate((b.origin[0]-(1-sx)/2)*(w-b.w),(b.origin[1]-(1-sy)/2)*(h-b.h),t.rot);
    next.pos=[t.pos[0]+delta[0],t.pos[1]+delta[1]];next.bounds=[w,h];
    next.bounds_type=e.shiftKey||t.bounds_type==='stretch'?'stretch':'scale_inner';next.scale=t.scale.map(Math.sign);
   }else next.pos=[Math.round(t.pos[0]+dx),Math.round(t.pos[1]+dy)];
   i.transform=normalize(next);
  }
  drawLayers();
  const now=performance.now();
  if(now-drag.last>=1000/45){drag.last=now;commit(drag.selected);}
 }
 async function finish(e,rollback=false){
  if(ink)return endStroke(rollback);
  if(!gesture||e&&e.pointerId!==gesture.id)return;
  const g=gesture;gesture=null;clearSnaps();
  const vp=el('designViewport');
  vp.classList.remove('dragging');if(vp.hasPointerCapture(g.id))vp.releasePointerCapture(g.id);
  if(!g.moved||g.pan)return;
  if(rollback)g.base.forEach(({i,t})=>i.transform=t);
  commit(g.selected);await drain();
  drawLayers(true);if(!rollback)note(g.before,snapshot(g.selected));
 }
 // In the Scenes list, the row with the keyboard is the one that changes.
 // The canvas selection can be a different layer, even one on Program.
 function rowKeys(e,row,k){
  const {owner,layer}=row?.dataset||{},g=owner&&byId(owner);
  const wantsMenu=k==='contextmenu'||k==='f10'&&e.shiftKey;
  if(!g||!wantsMenu&&k!=='f2'&&k!=='delete')return null;
  const place=()=>({target:document.activeElement,preventDefault(){},stopPropagation(){}});
  if(!layer)return ()=>{
   if(wantsMenu)return sceneMenu(place(),g);
   if(k!=='delete')return;
   if(g.id===current()?.id)return toast('This scene is showing now. Show another one first, then remove it.');
   if(native)return reviewRemoval(g);
  };
  return async()=>{
   const i=await outline.held(owner,layer);
   if(scene()?.id!==owner)return;
   outline.reveal(owner,layer,true);
   if(wantsMenu)return menu(place(),i);
   if(k==='f2')return rename(i);
   if(!locks(i))return tools().remove(itemSource(i),scene());
  };
 }
 function hotkeys(e){
  if(!visible()||studioSidebar.isFull()||!state.settings||e.defaultPrevented||!el('countdown').hidden||!el('modalBackdrop').hidden||!el('contextPop').hidden||
    e.target.closest('input,textarea,select,[contenteditable],#utility,#aiPanel,#side,#appMenu,#ask,#insertMenu,#newScene')||state.settings.appearance.cinema)return;
  const mod=e.ctrlKey||e.metaKey,k=e.key.toLowerCase(),i=picked()[0];
  const execute=fn=>{e.preventDefault();e.stopPropagation();guarded(fn)();};
  if(k==='escape'&&drawMode)return execute(()=>ink?endStroke(true):drawing());
  if(k==='escape'&&gesture)return execute(()=>finish(null,true));
  if(k==='escape'&&sceneBoard.on()&&(!panels.front()||rightColumn.following()))return execute(()=>sceneBoard.focus());
  if(sceneBoard.sourceMode()&&!mod&&!e.altKey&&!e.shiftKey&&!['+','-','='].includes(k))return;
  if(k==='escape'&&i&&(!panels.front()||rightColumn.following()))return execute(()=>choose());
  if(mod&&k==='z')return execute(()=>undo(e.shiftKey));
  if(mod&&k==='y')return execute(()=>undo(true));
  if(mod&&k==='g')return execute(()=>group(e.shiftKey||folders.has(i?.id)));
  if(mod&&k==='f')return execute(()=>outline.find());
  const line=e.target.closest('#designTree [data-owner]')?.dataset;
  if(mod&&k==='d'&&line)return execute(async()=>{
   if(!line.layer)return duplicate(byId(line.owner));
   const on=await outline.held(line.owner,line.layer);
   return webGraphics.is(on.source)?duplicateGraphic(on):duplicate();
  });
  if(mod&&k==='d')return execute(()=>i&&webGraphics.is(i.source)?duplicateGraphic(i):duplicate());
  if(mod&&k==='a')return execute(()=>{sel=new Set(items().filter(i=>!locks(i)&&visual(i)).map(i=>i.id));drawLayers(true);controls();highlight();rightColumn.follow();});
  if(mod&&k==='0')return execute(()=>fit(true));
  if(mod||e.altKey)return;
  if(k===' '&&e.target.closest('#designViewport')&&!pressesControl(e))return execute(()=>{pinch=true;controls();});
  if(k==='v'||k==='h')return execute(()=>{drawing();hand=k==='h';controls();});
  if(sourceLibrary.isOpen())return;
  if(k==='insert')return execute(()=>sourcePicker(scene()));
  if(e.target.closest('#designTree')&&['f2','delete','contextmenu','f10'].includes(k)){
   const run=rowKeys(e,e.target.closest('[data-outline]'),k);
   return run?execute(run):undefined;
  }
  if(k==='='||k==='+'||k==='-')return execute(()=>magnify(k==='-'?.8:1.25));
  if(!i)return;
  if(k==='f2')return execute(()=>rename(i));
  if(k==='delete'&&!locks(i))return execute(()=>tools().remove(itemSource(i),scene()));
  if(k==='enter'&&!pressesControl(e))return execute(()=>properties(i));
  if((k==='contextmenu'||k==='f10'&&e.shiftKey)&&e.target.closest('#designViewport,#designTree'))return execute(()=>menu(e,i));
  if(k.startsWith('arrow')&&!e.target.closest('#designTree,button')){
   const step=e.shiftKey?10:1;
   execute(()=>change(t=>{t.pos[0]+=step*Number((k==='arrowright')-(k==='arrowleft'));t.pos[1]+=step*Number((k==='arrowdown')-(k==='arrowup'));},'nudge'));
  }
 }
 function renderView(v){
  view=v;
  const g=byId(sid);
  if(g)g.items=copy(v.scene.items);
  applied=new Map(items().map(i=>[i.id,copy(i.transform)]));
  const had=sel.size;for(const id of sel)if(!find(id))sel.delete(id);
  stream();
  drawTree();drawLayers();controls();sceneBoard.schedule();if(sel.size!==had)rightColumn.follow();else rightColumn.paint();
 }
 function stream(){
  const v=view,img=el('designStream');
  if(sceneBoard.wantsStream()&&v?.preview_url&&/^http:\/\/127\.0\.0\.1:\d+\/preview\.mjpg(?:\?token=[0-9a-f-]{36})?$/.test(v.preview_url)&&!document.hidden){
   if(img.getAttribute('src')!==v.preview_url)img.src=v.preview_url;
   img.hidden=false;
  }else{img.hidden=true;img.removeAttribute('src');}
 }
 async function pull(force=false){
  if(!visible()||!sid||gesture||pump||ink||dragging||!force&&(listBusy||refreshing||performance.now()-lastSync<1600))return;
  const currentEpoch=++epoch,token=dirty;refreshing=true;
  try{
   const v=await api('design_view',{scene:sid});
   if(!visible()||epoch!==currentEpoch||token!==dirty||gesture||pump)return;
   lastSync=performance.now();renderView(v);
  }finally{if(epoch===currentEpoch)refreshing=false;}
 }
 async function reconcile(){
  if(!visible()||!sid||gesture||pump)return;
  await pull(true);
 }
 async function open(id,itemId,opts={}){
  if(!state.studio)return;
  if(gesture)await finish(null);
  await drain();
  const g=byId(id)||current();if(!g)return tools().createScene();
  if(g.id!==sid&&inline)inline.blur();
  const changed=g.id!==sid||!view;
  if(g.id!==sid){view=null;sid=g.id;sel.clear();signature='';el('designStream').removeAttribute('src');}
  if(!visible()){
   showRoom('design');
   if(!itemId)return;
  }
  if(changed||itemId){
   if(!opts.outline)el('findLayer').value='';outline?.openScenes.add(sid);rightColumn.settle();
  }
  await pull(true);
  if(!view||sid!==g.id)return;
  if(sceneBoard.on()){
   if(sceneBoard.sourceMode())sceneBoard.focus();
   else sceneBoard.layout();
  }else if(changed)fit(true);
  if(itemId||changed)choose(find(itemId));
  if(itemId||changed&&!opts.outline)outline?.reveal(sid,itemId);
 }
 function room(name,previous){
  if(panels.mode)return;
  if(name==='design'){
   // The chat names the scene at once, not when its layers have come.
   if(!view&&scene())selectContext('scene',scene().name,scene().id);
   guarded(async()=>{await open(sid||current()?.id);fit();})();
  }else if(previous==='design'){
   rightColumn.leave();
   if(sceneBoard.on())sceneBoard.end();sourceLibrary.close();if(ink)endStroke(true);if(inline)inline.blur();drawing();
   epoch++;refreshing=false;lastSync=0;el('designStream').removeAttribute('src');
   guarded(async()=>{if(gesture)await finish(null);await drain();if(!visible())await api('design_close');})();
  }
 }
 function install(){
  if(panels.mode)return;
  const vp=el('designViewport'),toolbar=el('designControls');
  sourceLibrary.install();
  outline=sceneOutline.create({action,byId,scene,locks,label,makeRow,layerMenu:menu,sceneMenu,drag:dragRow,insert,
   choose,open,patch,properties,highlight,has:id=>sel.has(id),count:()=>sel.size,grouped:id=>folders.has(id),
   ready:()=>visible()&&!!view,dragging:()=>!!dragging});
  el('designTake').onclick=guarded(()=>take(scene()));
  const add=(id,name,key,fn)=>{const b=action('',name,key,fn);b.id='canvas'+id;toolbar.append(b);};
  add('Pointer','Select · V','M5 3l14 10-7 1-3 7z',()=>{drawing();hand=false;controls();});
  add('Hand','Pan · H or hold Space','M7 12V6a1.5 1.5 0 0 1 3 0v5-7a1.5 1.5 0 0 1 3 0v7-6a1.5 1.5 0 0 1 3 0v7-4a1.5 1.5 0 0 1 3 0v7q-1 6-6 6-5 0-7-4l-3-5q0-3 3-1l1 1',()=>{drawing();hand=true;controls();});
  add('Snap','Snap to edges and centers · Alt to bypass','M5 4h4v11a3 3 0 0 0 6 0V4h4v11a7 7 0 0 1-14 0V4M5 9h4m6 0h4',()=>{snaps=!snaps;controls();});
  add('Guides','Toggle safe areas and thirds','guides',()=>{el('designGuide').hidden=!el('designGuide').hidden;el('canvasGuides').setAttribute('aria-pressed',String(!el('designGuide').hidden));});
  toolbar.append(node('hr'));
  add('ZoomOut','Zoom out','M5 12h14',()=>magnify(.8));
  add('Zoom','Fit canvas · Ctrl 0',null,()=>fit(true));
  add('ZoomIn','Zoom in','add',()=>magnify(1.25));
  toolbar.append(node('hr'));
  add('Undo','Undo last edit · Ctrl Z','undo',()=>undo());add('Redo','Redo last edit · Ctrl Y','redo',()=>undo(true));
  add('Arrange','Arrange selected layers','M4 3v18M8 5h12v5H8zM8 14h7v5H8z',e=>arrangeMenu(e));
  add('Properties','Layer settings · Enter','props',()=>properties());
  vp.onpointerdown=pointer;vp.onpointermove=move;
  vp.onpointerup=guarded(e=>finish(e));vp.onpointercancel=guarded(e=>finish(e,true));
  vp.onlostpointercapture=guarded(e=>finish(e,true));
  vp.onwheel=e=>{if(e.target.closest('#designControls')||!view)return;e.preventDefault();magnify(Math.exp(limited(-e.deltaY*.0015,-.3,.3)),{x:e.clientX,y:e.clientY});};
  vp.ondblclick=guarded(e=>{
   if(e.target.closest('button,#designControls,textarea'))return;
   if(sceneBoard.on()&&!e.target.closest('#designSurface'))return;
   const hit=atPoint(point(e.clientX,e.clientY));const i=hit.find(i=>sel.has(i.id))||hit[0];if(i&&['plain','shape'].includes(i.source.settings?.template))inlineEdit(i);else if(i)properties(i);else fit(true);
  });
  vp.oncontextmenu=e=>{
   e.preventDefault();if(sceneBoard.on()&&!e.target.closest('#designSurface'))return;
   const p=point(e.clientX,e.clientY);
   menu(e,picked().find(i=>visual(i)&&contains(i,p))||sorted().find(i=>i.transform.visible&&visual(i)&&contains(i,p)));
  };
  el('designTree').oncontextmenu=e=>menu(e,null);
  document.addEventListener('keydown',hotkeys,true);
  window.addEventListener('keyup',e=>{if(e.key===' '&&pinch){pinch=false;controls();}});
  window.addEventListener('blur',()=>{pinch=false;if(gesture)guarded(()=>finish(null,true))();});
  sceneBoard.install({sceneMenu,layerMenu:menu,stream});
  new ResizeObserver(()=>fit()).observe(vp);
  setInterval(()=>{if(!visible()||!view||document.hidden)return;guarded(()=>pull())();},600);
 }
 return {install,pop,scene,removeScene,showRemoved,removedCount:()=>recent.length,drawing,inlineEdit,open,room,nest,insert,menu,jump,box,choose,arrange,change,undo,changeState:patch,selected:()=>picked(),labelOf:label,properties,reconcile,fit,
  drag:dragRow,nested,added,routed,refreshOutline:()=>drawTree(true),reveal:(id,focus)=>outline?.reveal(id,null,focus),follow:()=>{if(outline?.follow())controls();},
  busy:()=>!!gesture||!!pump||!!dragging||stepping||listBusy,drain,meta:()=>({aliases:Object.fromEntries(aliases),groups:Object.fromEntries(folders),expanded:outline?.serialize()}),
  clear(){recent=[];if(sceneBoard.on())sceneBoard.end();sourceLibrary.reset();outline?.reset();epoch++;refreshing=false;applied.clear();signature='';history.clear();view=null;sid=null;sel.clear();folders.clear();aliases.clear();},
  restore(data={}){outline?.restore(data.expanded);if(data.scene)sid=data.scene;for(const [id,v] of Object.entries(data.aliases||{}))aliases.set(id,String(v).slice(0,96));
   for(const [id,v] of Object.entries(data.groups||{}))folders.set(id,String(v).slice(0,64));}};
})();
