'use strict';

// One session per local file. The UI never changes the file or starts a job by seeking.
const timeline=(()=>{
 const sessions=new Map();
 const clamp=(number,min,max)=>Math.max(min,Math.min(max,number));
 const round=value=>Math.round(value*1000)/1000;
 const compact=s=>s.replace(/\.000$/,'').replace(/(\.\d)00$/,'$1').replace(/(\.\d\d)0$/,'$1');
 const number=value=>Number.isFinite(value)&&value>0;
 const stamp=value=>{
  const ms=Math.round(Math.max(0,value||0)*1000);
  return clipTime(Math.floor(ms/1000))+'.'+String(ms%1000).padStart(3,'0');
 };
 const label=value=>compact(stamp(value));
 const parse=value=>{
  const parts=value.trim().split(':');
  if(!/^\d+(?::\d{1,2}){0,2}(?:\.\d{1,3})?$/.test(value.trim())||parts.slice(1).some(v=>Number(v)>=60))return NaN;
  return round(parts.reduce((n,v)=>60*n+Number(v),0));
 };
 const symbols={
  markIn:'M14 4H7v16h7M11 12h10m-4-4 4 4-4 4',
  markOut:'M10 4h7v16h-7M3 12h10m-4-4 4 4-4 4',
  cutMarker:'M6 4h12v16l-6-4-6 4zM9 10h6m-3-3v6',
  cutRevert:'M9 4L4 9l5 5M4 9h10a5.5 5.5 0 1 1 0 11h-3',
  cutForward:'M15 4l5 5-5 5m5-5H10a5.5 5.5 0 1 0 0 11h3',
  playRange:'M4 5v14M20 5v14M9 6l7 6-7 6z',
  loopRange:'M3 11V9a3 3 0 0 1 3-3h13l-3-3m3 3-3 3m5 4v2a3 3 0 0 1-3 3H5l3 3m-3-3 3-3',
  clearRange:'M5 5l14 14M19 5L5 19',
  editSetup:'M3 7h6m6 0h6M3 17h10m6 0h2M9 7a3 3 0 1 0 6 0 3 3 0 1 0-6 0m4 10a3 3 0 1 0 6 0 3 3 0 1 0-6 0',
  refreshDelivery:'M20 10a8 8 0 1 0-.8 6M20 4v6h-6',
  deliverEdit:'M4 20l4.5-1 12-12-3.5-3.5-12 12L4 20zM15 6l3.5 3.5',
  editToDeliver:'M12 16V3M7 8l5-5 5 5M5 13v7h14v-7'
 };
 let current=null,seeking=null,animation=0,sampler=null,peakToken=0;
 let audition=false,loop=false;
 const player=()=>$('clipPlayer');
 const rangeLabel=c=>label(c.start)+' – '+label(c.end);
 const ready=()=>!!(current&&state.clipPath===current.path&&state.room==='edit'&&number(player().duration));
 const validPath=()=>Boolean($('logiccutFile').value.trim());
 const minimum=c=>Math.min(.1,c.length);
 function context(){
  if(!ready())return null;
  const tag=current.marked?rangeLabel(current):'at '+label(player().currentTime);
  return {kind:'clip',name:baseName(current.path)+' · '+tag,id:null};
 }
 function snapshot(c){
  return {start:c.start,end:c.end,marked:c.marked,markers:c.markers.map(m=>({...m}))};
 }
 // The decoded-frame cache is disposable. Editorial decisions are kept
 // separately in the encrypted production, keyed by the source requested
 // by the operator. Restoring decisions never opens or authorizes a path.
 const recordBook=new Map(),fileGrades=new Map();
 let retained=null,markerDraft=null;
 function localClip(path){
  if(typeof path!=='string'||!path||path.length>4096||/[\u0000-\u001f<>?"*|]/.test(path))return false;
  const p=path.replaceAll('\\','/');
  return /^(?:[a-z]:)?\/[^/]/i.test(p)&&!p.slice(2).includes(':')&&!p.split('/').some(v=>v==='.'||v==='..');
 }
 function clipKey(c){
  return JSON.stringify([c.path,c.width,c.height,Math.round(c.length*1000)]);
 }
 function gradeState(v){
  if(!v||!['neutral','warm','cool'].includes(v.look))return;
  const grade={look:v.look};
  for(const k of ['exposure','contrast','saturation','temperature','tint']){
   if(!Number.isFinite(v[k])||Math.abs(v[k])>8)return;
   grade[k]=v[k];
  }
  return grade;
 }
 function rememberGrade(path,values){
  if(!localClip(path))return;
  const grade=gradeState(values);
  if(!grade)return;
  fileGrades.set(path,{path,grade});
  projectDesk.touch();
 }
 function asDecision(c){
  if(!localClip(c?.path)||!number(c.length)||!Number.isFinite(c.length)||!Number.isInteger(c.width)||c.width<0||
     !Number.isInteger(c.height)||c.height<0||!Array.isArray(c.markers)||c.markers.length>100)return;
  if(!Number.isFinite(c.start)||c.start<0||!Number.isFinite(c.end)||c.end<=c.start||c.end>c.length+.001)return;
  if(!c.marked&&!c.markers.length)return;
  const markers=[];
  for(const m of c.markers){
   if(!Number.isFinite(m?.time)||m.time<0||m.time>c.length+.001||typeof m.name!=='string')return;
   markers.push({time:m.time,name:m.name.slice(0,96)});
  }
  return {path:c.path,width:c.width,height:c.height,length:c.length,start:c.start,end:c.end,
   marked:!!c.marked,time:Number.isFinite(c.time)?clamp(c.time,0,c.length):0,markers};
 }
 function saveDecision(c){
  const item=asDecision(c),key=clipKey(c);
  if(item)recordBook.set(key,item);else recordBook.delete(key);
  projectDesk.touch();
 }
 function recoverDecision(c){
  const saved=recordBook.get(clipKey(c));
  if(!saved)return;
  const decision=snapshot(saved);
  Object.assign(c,decision,{time:clamp(saved.time||0,0,c.length),end:Math.min(decision.end,c.length)});
 }
 function rememberPosition(){
  if(!current||state.clipPath!==current.path)return;
  const saved=recordBook.get(clipKey(current)),time=player().currentTime;
  if(!saved||!Number.isFinite(time)||Math.abs((saved.time||0)-time)<.001)return;
  saved.time=clamp(time,0,current.length);
  projectDesk.touch();
 }
 function serialize(){
  if(!recordBook.size&&!fileGrades.size&&!retained)return null;
  return {format:'logiccut.clip-decisions/1',items:[...recordBook.values()],grades:[...fileGrades.values()],
   ...(retained?{preserved:retained}:{})};
 }
 function restore(data){
  detach();sessions.clear();recordBook.clear();fileGrades.clear();markerDraft=null;
  stopReview();output={file:'',choice:'default',selection:null,duration:0,framing:'fit',focus:50};
  retained=null;
  if(data?.format==='logiccut.clip-decisions/1'&&Array.isArray(data.items)&&Array.isArray(data.grades)){
   const unsupported=[],grades=[];
   for(const raw of data.items){
    const item=asDecision(raw);
    if(item)recordBook.set(clipKey(item),item);else unsupported.push(raw);
   }
   for(const raw of data.grades){
    const grade=gradeState(raw?.grade);
    if(!localClip(raw?.path)||!grade){grades.push(raw);continue;}
    fileGrades.set(raw.path,{path:raw.path,grade});
    grading.restore(raw.path,grade);
   }
   retained=unsupported.length||grades.length?{items:unsupported,grades,previous:data.preserved??null}:data.preserved||null;
  }else if(data)retained=data;
  updateFileStatus();
  if(state.room==='deliver')updateOutput();
 }
 function drain(){
  if(seeking)throw Error('Finish setting the clip range before continuing.');
  if(markerDraft?.changed())throw Error('Save or dismiss the marker changes first.');
  if(exportBusy)throw Error('Wait for the export to enter the queue.');
 }
 function record(previous){
  current.undo.push(previous);
  if(current.undo.length>60)current.undo.shift();
  current.redo=[];saveDecision(current);stopAudition();updateRange();
 }
 function change(fn){
  const before=snapshot(current);
  fn();
  if(JSON.stringify(before)!==JSON.stringify(snapshot(current)))record(before);
 }
 function undo(forward=false){
  if(!ready())return;
  const from=forward?current.redo:current.undo;
  if(!from.length)return;
  (forward?current.undo:current.redo).push(snapshot(current));
  Object.assign(current,from.pop());saveDecision(current);stopAudition();updateRange();
  setText('rangeNotice',forward?'Change restored':'Change undone');
 }
 function seek(time){
  if(!ready())return;
  const p=player();p.currentTime=clamp(time,0,current.length);
  clipPosition();position();
 }
 function position(){
  if(!ready())return;
  const time=player().currentTime;
  current.time=time;
  const percent=clamp(time/current.length*100,0,100);
  $('timeHead').style.left=percent+'%';
  setText('cutTime',stamp(time));
  slider('timeCursor',0,current.length,time);
 }
 function slider(id,lo,high,value){
  const control=$(id);
  for(const [key,val] of [['min',lo],['max',high],['now',value],['text',stamp(value)]]){
   const name='aria-value'+key,after=String(key==='text'?val:round(val));
   if(control.getAttribute(name)!==after)control.setAttribute(name,after);
  }
 }
 function mark(which,time=player().currentTime){
  if(!ready())return;
  change(()=>{
   const c=current,gap=minimum(c);
   if(which==='in'){
    c.start=clamp(round(time),0,c.length-gap);
    if(c.end-c.start<gap-.00001)c.end=c.length;
   }else{
    c.end=clamp(round(time),gap,c.length);
    if(c.end-c.start<gap-.00001)c.start=0;
   }
   c.marked=true;
  });
 }
 function clear(){
  if(!ready())return;
  change(()=>Object.assign(current,{start:0,end:current.length,marked:false}));
 }
 function updateRange(){
  if(!ready())return;
  const c=current,left=c.start/c.length*100,right=c.end/c.length*100;
  $('timeSelection').hidden=!c.marked;
  $('timeSelection').style.left=left+'%';$('timeSelection').style.width=(right-left)+'%';
  $('timeStart').style.left=left+'%';$('timeEnd').style.left=right+'%';
  $('timeRail').classList.toggle('marked',c.marked);
  $('timeRail').style.setProperty('--range-start',left+'%');$('timeRail').style.setProperty('--range-end',right+'%');
  slider('timeStart',0,c.end-minimum(c),c.start);
  slider('timeEnd',c.start+minimum(c),c.length,c.end);
  $('cutRevert').disabled=!c.undo.length;$('cutForward').disabled=!c.redo.length;
  $('clearRange').disabled=!c.marked;
  const duration=label(c.end-c.start);
  setText('cutLimits',c.marked?duration+' selected':'Set range');
  $('cutLimits').title=rangeLabel(c)+' · Edit start and end times';
  $('cutLimits').setAttribute('aria-pressed',String(c.marked));
  setText('rangeNotice',c.marked?rangeLabel(c)+' · '+duration+' selected':'Entire file');
  $('markerList').hidden=!c.markers.length;
  setText('markerList',String(c.markers.length));
  $('markerList').title=c.markers.length+' markers · Rename or remove';
  $('timeMarks').replaceChildren(...c.markers.map((m,i)=>{
   const title=(m.name||'Marker '+(i+1))+' · '+label(m.time);
   const jump=button('',title,()=>{stopAudition();seek(m.time);$('stage').focus({preventScroll:true});});
   jump.title=title;jump.style.left=m.time/c.length*100+'%';return jump;
  }));
  updateFileStatus();
 }
 function addMarker(){
  if(!ready())return;
  const time=round(player().currentTime);
  if(current.markers.some(m=>Math.abs(m.time-time)<.04)){manageMarkers();return;}
  if(current.markers.length>=100){toast('This clip already has 100 markers.');return;}
  change(()=>{
   current.markers.push({time,name:''});current.markers.sort((a,b)=>a.time-b.time);
  });
  setText('rangeNotice','Marker added at '+stamp(time));
 }
 function manageMarkers(){
  if(!ready())return;
  const body=node('div','marker-editor');
  const items=current.markers.map((m,i)=>{
   const row=node('div','marker-edit');
   const jump=button(label(m.time),'Go to '+stamp(m.time),()=>{closeModal();stopAudition();seek(m.time);});
   const name=node('input');name.placeholder='Marker '+(i+1);name.value=m.name;name.maxLength=80;
   name.setAttribute('aria-label','Marker '+(i+1)+' name');
   const remove=button('Remove','Remove marker '+(i+1),()=>{
    row.hidden=!row.hidden;
   });
   row.append(jump,name,remove);body.append(row);return {row,name,time:m.time};
  });
  const origin=current,prior=JSON.stringify(current.markers);
  const draft=()=>items.filter(m=>!m.row.hidden).map(m=>({time:m.time,name:m.name.value.trim()}));
  markerDraft={changed:()=>body.isConnected&&!$('modalBackdrop').hidden&&JSON.stringify(draft())!==prior};
  const save=button('Save markers','Save markers',()=>{
   if(origin!==current){closeModal();toast('Return to the same clip before changing markers.');return;}
   markerDraft=null;
   change(()=>{current.markers=draft();});
   closeModal();$('stage').focus();
  });
  save.className='commit';body.append(save);modal('Clip markers',body);
  items[0]?.name.focus();
 }
 function timeEditor(mode){
  if(!ready())return;
  const selected=mode==='limits';
  const form=node('form','time-editor'),hint=node('p','muted','Enter seconds or a time such as 1:02.500. Length · '+stamp(current.length));
  function field(id,title,time){
   const label=node('label','',title),input=node('input','mono');
   input.id=id;input.value=stamp(time);input.autocomplete='off';input.maxLength=20;
   label.append(input);form.append(label);return input;
  }
  const start=field('editStart',selected?'In':'Position',selected?current.start:player().currentTime);
  const end=selected?field('editEnd','Out',current.end):null;
  const error=node('p','time-error');error.setAttribute('role','alert');error.hidden=true;
  const submit=node('button','commit',selected?'Set range':'Go to time');submit.type='submit';
  form.append(hint,error,submit);
  form.onsubmit=e=>{
   e.preventDefault();
   const a=parse(start.value),b=end?parse(end.value):0;
   const invalid=!Number.isFinite(a)||a>round(current.length);
   if(invalid||end&&(!Number.isFinite(b)||b-a<minimum(current)-.00001||b>round(current.length))){
    error.hidden=false;
    error.textContent=invalid?'Enter a time within the clip.':'End must follow start by at least 0.1 seconds and stay within the file.';
    (invalid?start:end).focus();return;
   }
   if(end)change(()=>Object.assign(current,{start:a,end:Math.min(b,current.length),marked:true}));
   stopAudition();seek(a);closeModal();$('stage').focus();
  };
  modal(selected?'Set clip range':'Go to time',form);start.select();
 }
 function stopAudition(){
  audition=false;loop=false;
  $('playRange').setAttribute('aria-pressed','false');$('loopRange').setAttribute('aria-pressed','false');
 }
 async function playRange(repeat=false){
  if(!ready())return;
  if(audition&&loop===repeat){player().pause();stopAudition();return;}
  audition=true;loop=repeat;
  $('playRange').setAttribute('aria-pressed','true');$('loopRange').setAttribute('aria-pressed',String(repeat));
  seek(current.start);
  try{await player().play();}catch(error){stopAudition();if(error.name!=='AbortError')throw error;}
 }
 function tick(){
  cancelAnimationFrame(animation);animation=0;
  if(!ready())return;
  const p=player();
  if(audition&&!p.seeking&&p.currentTime>=current.end-.007){
   if(loop){p.currentTime=current.start;if(p.paused)p.play().catch(stopAudition);}
   else{p.pause();p.currentTime=current.end;stopAudition();}
  }
  position();
  if(!p.paused)animation=requestAnimationFrame(tick);
 }
 function bindRail(){
  const rail=$('timeRail');
  const fromX=x=>{
   const rect=rail.getBoundingClientRect();
   return clamp((x-rect.left)/rect.width,0,1)*current.length;
  };
  function nudge(id,time){
   const c=current,gap=minimum(c),first=id==='timeStart';
   if(first)c.start=clamp(round(time),0,c.end-gap);
   else c.end=clamp(round(time),c.start+gap,c.length);
   c.marked=true;seek(first?c.start:c.end);updateRange();
  }
  for(const id of ['timeStart','timeEnd','timeCursor']){
   const el=$(id);
   el.onpointerdown=e=>{
    if(!ready()||e.button!==0||seeking)return;
    e.preventDefault();el.setPointerCapture(e.pointerId);
    el.focus({preventScroll:true});
    const p=player();
    seeking={id,initial:snapshot(current),wasPlaying:!p.paused,pointer:e.pointerId};
    stopAudition();p.pause();
    if(id==='timeCursor')seek(fromX(e.clientX));
   };
   el.onkeydown=e=>{
    if(!ready()||e.altKey||e.metaKey||e.ctrlKey)return;
    const sign={ArrowRight:1,ArrowUp:1,ArrowLeft:-1,ArrowDown:-1}[e.key];
    if(!sign&&!['Home','End'].includes(e.key))return;
    e.preventDefault();stopAudition();
    const t=id==='timeStart'?current.start:id==='timeEnd'?current.end:player().currentTime;
    const next=sign?t+sign*(e.shiftKey?1:.1):e.key==='Home'?0:current.length;
    if(id==='timeCursor')seek(next);else change(()=>nudge(id,next));
   };
  }
  rail.onpointermove=e=>{
   if(!ready())return;
   const t=fromX(e.clientX);
   if(seeking?.pointer===e.pointerId){
    if(seeking.id==='timeCursor')seek(t);else nudge(seeking.id,t);
   }
   setText('hoverTime',stamp(t));
   $('hoverTime').style.left='clamp(41px, '+(t/current.length*100)+'%, calc(100% - 41px))';
   $('hoverTime').hidden=false;
  };
  function finish(e){
   if(!seeking||e.pointerId!==seeking.pointer)return;
   const gesture=seeking;seeking=null;$('hoverTime').hidden=true;
   if(!ready())return;
   if(gesture.id!=='timeCursor'){
    if(e.type==='pointercancel'){Object.assign(current,gesture.initial);updateRange();}
    else if(JSON.stringify(gesture.initial)!==JSON.stringify(snapshot(current)))record(gesture.initial);
   }else if(gesture.wasPlaying)player().play().catch(()=>{});
  }
  rail.onpointerup=rail.onpointercancel=rail.onlostpointercapture=finish;
  rail.onpointerleave=()=>{$('hoverTime').hidden=true;};
 }

 function drawPeaks(c){
  const canvas=$('timePeaks');
  if(!c.peaks?.length){canvas.hidden=true;return;}
  canvas.hidden=false;
  const dpr=Math.min(2,devicePixelRatio||1);
  canvas.width=Math.round(canvas.clientWidth*dpr);canvas.height=Math.round(canvas.clientHeight*dpr);
  if(!canvas.width||!canvas.height)return;
  const ctx=canvas.getContext('2d'),peaks=c.peaks;
  ctx.fillStyle=getComputedStyle(canvas).color;
  const stride=Math.max(2,Math.round(2*dpr)),count=Math.ceil(canvas.width/stride);
  const scale=canvas.height*.91/Math.max(...peaks,120);
  for(let x=0;x<count;x++){
   const offset=Math.floor(x*peaks.length/count),to=Math.ceil((x+1)*peaks.length/count);
   let amplitude=0;
   for(let j=offset;j<to;j++)amplitude=Math.max(amplitude,peaks[j]);
   const h=Math.max(1,Math.round(amplitude*scale));
   ctx.fillRect(x*stride,Math.floor((canvas.height-h)/2),Math.max(1,stride-dpr/2),h);
  }
 }
 function redraw(){
  if(!ready())return;
  const rail=$('timeRail'),ticks=$('timeTicks');
  const n=clamp(Math.floor(rail.clientWidth/(current.length>=3600?126:90)),2,20);
  const d=current.length,desired=d/n;
  const step=[.1,.2,.5,1,2,3,5,10,15,20,30,45,60,90,120,180,300,600,900,1800,3600].find(t=>t>=desired)||Math.ceil(desired/3600)*3600;
  const tickNodes=[];
  for(let t=0;t<d-step*.72;t+=step){
   const el=node('span','mono',label(t));el.style.left=t/d*100+'%';tickNodes.push(el);
  }
  tickNodes.push(node('span','mono time-last',label(d)));ticks.replaceChildren(...tickNodes);
  drawPeaks(current);
 }
 function stopSampling(){
  if(!sampler)return;
  const work=sampler;sampler=null;clearTimeout(work.deadline);
  work.video.onseeked=work.video.onloadedmetadata=work.video.onerror=null;
  work.video.pause();work.video.removeAttribute('src');work.video.load();
 }
 function filmstrip(c){
  if(!c.video||sampler||c.frames.length>=16)return;
  const v=document.createElement('video');
  v.muted=true;v.preload='auto';v.playsInline=true;
  sampler={video:v,deadline:setTimeout(stopSampling,22000)};
  function next(){
   if(c!==current||c.frames.length>=16||!number(v.duration)){stopSampling();return;}
   v.currentTime=Math.min(v.duration*.99,(c.frames.length+.5)*v.duration/16);
  }
  v.onloadedmetadata=next;
  v.onseeked=()=>{
   if(c!==current||sampler?.video!==v)return;
   if(!v.videoWidth||!v.videoHeight){stopSampling();return;}
   const canvas=node('canvas');
   canvas.width=160;canvas.height=100;
   const ctx=canvas.getContext('2d',{alpha:false}),s=Math.max(160/v.videoWidth,100/v.videoHeight);
   const w=v.videoWidth*s,h=v.videoHeight*s;
   try{ctx.drawImage(v,(160-w)/2,(100-h)/2,w,h);}
   catch{stopSampling();return;}
   c.frames.push(canvas);$('timeImages').append(canvas);next();
  };
  v.onerror=stopSampling;
  v.src=player().src;
 }
 async function loadPeaks(c,token){
  if(c.peaks||!native)return;
  try{
   const values=await native('studio_clip_peaks',{path:c.path,duration:c.length});
   if(values?.length)c.peaks=values;
   if(current===c&&token===peakToken)drawPeaks(c);
  }catch{/* Playback and timing remain available without a waveform. */}
 }
 function updateFileStatus(){
  const path=$('logiccutFile').value.trim();
  const clip=sessions.get(path);
  $('editToDeliver').hidden=!path;
  $('editInfo').hidden=!clip;
  $('proposeEdit').hidden=!path&&$('logiccutPreset').value!=='speaker-switch';
  $('editMediaToggle').classList.toggle('commit',!path);
  setText('editTitle',path&&state.clipPath?baseName(path):'Edit');
  $('editTitle').title=path;
  const btn=$('editToDeliver');
  btn.title=clip?.marked?'Review and export '+rangeLabel(clip):'Review export settings';
  if(clip)setText('editInfo',(clip.video?clip.width+' × '+clip.height:'Audio')+' · '+label(clip.length));
  const options=[...sessions.values()].reverse().filter(c=>c.path!==path).slice(0,6);
  $('recentClips').hidden=!options.length;
  const key=JSON.stringify(options.map(c=>c.path));
  if($('recentList').dataset.key!==key){
   $('recentList').dataset.key=key;
   $('recentList').replaceChildren(...options.map(c=>{
    const b=button('','Open '+baseName(c.path),()=>{
     setMediaField('logiccutFile',c.path);
     if(state.room!=='edit')showRoom('edit');
    });
    b.title=c.path;
    b.append(deskGlyph(c.video?videoIcon:clipWave),node('span','',baseName(c.path)),node('small','mono',label(c.length)));
    return b;
   }));
  }
 }
 function detach(){
  if(seeking&&current&&seeking.id!=='timeCursor')Object.assign(current,seeking.initial);
  if(current&&number(player().duration)){current.time=player().currentTime;rememberPosition();}
  stopSampling();stopAudition();cancelAnimationFrame(animation);
  current=null;seeking=null;peakToken++;
  $('clipTimeline').hidden=true;$('timeImages').replaceChildren();$('timePeaks').hidden=true;
 }
 function load(){
  const p=player(),path=state.clipPath;
  if(!path||!number(p.duration))return;
  let c=sessions.get(path);
  if(!c||Math.abs(p.duration-c.length)>.01||p.videoWidth!==c.width||p.videoHeight!==c.height){
   c={path,width:p.videoWidth,height:p.videoHeight,video:!!p.videoHeight,length:p.duration,
     start:0,end:p.duration,time:0,marked:false,markers:[],undo:[],redo:[],frames:[],peaks:null};
   recoverDecision(c);
  }
  sessions.delete(path);sessions.set(path,c);
  while(sessions.size>12)sessions.delete(sessions.keys().next().value);
  current=c;
  if(c.time>0&&c.time<p.duration-.05)p.currentTime=c.time;
  $('clipTimeline').hidden=false;
  $('timeRail').classList.toggle('audio-only',!c.video);
  $('timeImages').replaceChildren(...c.frames);
  redraw();position();updateRange();
  filmstrip(c);loadPeaks(c,++peakToken);
 }
 function keyHandler(e){
  if(e.defaultPrevented||!ready()||e.isComposing||!$('modalBackdrop').hidden||!$('askMenu').hidden||
    !$('contextPop').hidden||e.target.closest('input,select,textarea,[contenteditable=true],#aiPanel,#side,#appMenu')||pressesControl(e))return;
  const key=shortcutText(e);
  if(Object.values(state.settings.shortcuts).some(b=>b.toLowerCase()===key.toLowerCase()))return;
  const map={I:()=>mark('in'),O:()=>mark('out'),M:addMarker,'Alt+X':clear,
    'Shift+Space':()=>playRange(false),'Ctrl+Z':()=>undo(false),'Ctrl+Y':()=>undo(true),'Ctrl+Shift+Z':()=>undo(true)};
  if(!Object.hasOwn(map,key))return;
  e.preventDefault();if(!e.repeat)guarded(map[key])();
 }
 function commands(add){
  if(!ready())return;
  add(current.marked?'Export selection':'Export current media','Edit',toDelivery,'export|export clip');
  add('Mark start','Edit',()=>mark('in'),'mark in|trim start');
  add('Mark end','Edit',()=>mark('out'),'mark out|trim end');
  add('Set range','Edit',()=>timeEditor('limits'),'trim|edit range|edit start and end');
  add('Go to time','Edit',()=>timeEditor('seek'),'timecode|seek');
  add('Play selection','Edit',()=>playRange(false),'listen|review cut');
  add('Loop selection','Edit',()=>playRange(true),'repeat');
  add('Add marker','Edit',addMarker,'bookmark');
  if(current.markers.length)add('Edit markers','Edit',manageMarkers,'rename markers');
  if(current.marked)add('Clear selection','Edit',clear,'clear range');
 }
 function preset(){
  const name=$('logiccutPreset').value;
  const info={
   'crispvoice':'Clean up speech and balance loudness.',
   'speaker-switch':'Switch cameras when the active speaker changes.',
   'silence-trim':'Tighten quiet gaps and keep a copy for review.'
  };
  setText('presetInfo',info[name]);
  $('ingestPairs').hidden=name!=='speaker-switch';
  updateFileStatus();
 }
 function editChanged(){
  const value=$('logiccutFile').value.trim();
  if(current&&current.path!==value){
   detach();player().pause();$('clipTransport').hidden=true;
  }
  updateFileStatus();
 }
 function presetRow(name){
  const b=$('exportPreset');
  if(b.value!==name){b.value=name;presetChanged();}
 }

 // A delivery is a snapshot of a source and range. Changing files never carries a trim over.
 let output={file:'',choice:'default',selection:null,duration:0,framing:'fit',focus:50};
 let loadId=0,outputTimer=0,running=0,exportBusy=false;
 const review=()=>$('outputVideo');
 const format=()=>$('exportPreset').value;
 const shortFormat=()=>['clip','shorts'].includes(format());
 function bounds(){
  if(output.choice==='marked'&&output.selection)return output.selection;
  const limit=output.choice==='first'||(output.choice==='default'&&shortFormat())?30:Infinity;
  return {start:0,end:Math.min(limit,output.duration||Infinity)};
 }
 function fileType(){
  return format()==='audio'?'WAV · 24-bit':format()==='shorts'?'1080 × 1920':format()==='master'?'1920 × 1080':'1280 × 720';
 }
 function toDelivery(){
  const path=$('logiccutFile').value.trim();if(!path)return;
  const clip=sessions.get(path);
  setMediaField('exportFile',path);
  if(clip?.marked){
   output.selection={start:clip.start,end:clip.end};output.choice='marked';
  }else{output.choice='whole';output.selection=null;}
  if(!isVideo(path)||clip&&!clip.video)presetRow('audio');
  else if(format()==='audio')presetRow('master');
  showRoom('deliver');queueView(false);$('exportPreset').focus();
 }
 function backToEdit(){
  if(!output.file)return;
  setMediaField('logiccutFile',output.file);showRoom('edit');$('stage').focus({preventScroll:true});
 }
 function area(){
  const v=review(),host=$('outputMonitor'),shape=$('outputShape');
  const aspect=format()==='shorts'?9/16:16/9;
  const w=Math.max(0,host.clientWidth-28),h=Math.max(0,host.clientHeight-26);
  shape.style.width=Math.min(w,h*aspect)+'px';
  shape.style.height=Math.min(h,w/aspect)+'px';
  v.style.objectFit=output.framing==='fill'?'cover':'contain';
  v.style.objectPosition=output.focus+'% '+output.focus+'%';
  for(const [id,value] of [['frameFill','fill'],['frameFit','fit']])$(id).setAttribute('aria-pressed',String(output.framing===value));
  $('frameFocus').value=output.focus;
  $('frameFocus').setAttribute('aria-valuetext',output.focus+' percent');
  $('moveFrame').hidden=output.framing!=='fill'||!v.videoHeight||Math.abs(v.videoWidth/v.videoHeight-aspect)<.005;
 }
 function updateOutput(){
  const v=review(),source=!!output.file,loaded=source&&number(output.duration)&&!v.error;
  const showPicture=loaded&&v.videoHeight>0&&format()!=='audio';
  const range=bounds(),selected=output.choice==='marked';
  const full=output.choice==='whole'||output.choice==='default'&&!shortFormat();
  const limitText=selected?rangeLabel(range):full?'Entire file':'First 30 seconds';
  const length=Number.isFinite(range.end)?range.end-range.start:0;
  $('outputShape').hidden=!showPicture;
  $('outputMessage').hidden=showPicture;
  $('outputPlayback').hidden=!loaded;
  $('reviewControls').hidden=!source;
  $('framingMode').hidden=!showPicture;
  $('deliverEdit').hidden=!source||liveDesk.isStream();
  $('useCurrentEdit').hidden=!validPath()||output.file===$('logiccutFile').value.trim();
  setText('queueFile',source?baseName(output.file):'New export');
  $('queueFile').title=output.file;
  setText('queueHint',source?fileType()+(length&&loaded?' · '+label(length):''):'');
  $('queueExport').classList.toggle('commit',!!source);
  setText('queueChoose',native?(source?'Change file':'Choose video'):'Enter a path');
  setText('outputHint',source?output.error||(loaded?(format()==='audio'?'Audio export':'Audio file · Choose WAV for export'):
   native?'Loading preview…':'Open the desktop app for a preview.'):'Choose media or select a recording.');
  setText('outputRange',limitText);
  $('outputRange').title=limitText+' · Change range';
  $('outputRange').setAttribute('aria-label','Change export range · '+limitText);
  $('outputRange').classList.toggle('selected',selected);
  $('queueExport').disabled=exportBusy;
  area();playbackPosition();
 }
 function playbackPosition(){
  if(!number(output.duration))return;
  const v=review(),range=bounds(),track=$('outputSeek');
  if(!Number.isFinite(range.end))return;
  track.min=range.start;track.max=range.end;
  track.value=clamp(v.currentTime,range.start,range.end);
  const position=Number(track.value)-range.start;
  setText('outputPosition',clipTime(position));
  setText('outputLength',label(range.end-range.start));
  track.setAttribute('aria-valuetext',label(position)+' of '+label(range.end-range.start));
  track.style.setProperty('--progress',(100*position/Math.max(.001,range.end-range.start))+'%');
 }
 function outputProgress(){
  cancelAnimationFrame(running);running=0;
  const v=review(),range=bounds();
  if(!v.seeking&&v.currentTime>=range.end-.008&&Number.isFinite(range.end)){v.pause();v.currentTime=range.end;}
  playbackPosition();
  if(!v.paused)running=requestAnimationFrame(outputProgress);
 }
 function outputState(){
  const v=review();
  clipButton('outputPlay',v.paused?'Play export preview':'Pause export preview',v.paused?'M7 4v16l13-8Z':'M8 5v14M16 5v14');
  clipButton('outputMute',v.muted?'Unmute export preview':'Mute export preview',
   v.muted?'M3 9h4l5-4v14l-5-4H3zM16 10l5 5m0-5-5 5':'M3 9h4l5-4v14l-5-4H3zM16 8q4 4 0 8m3-11q7 7 0 14');
 }
 async function playOutput(){
  const v=review(),range=bounds();
  if(!v.paused){v.pause();return;}
  if(v.currentTime<range.start||v.currentTime>=range.end-.025)v.currentTime=range.start;
  try{await v.play();}catch(e){if(e.name!=='AbortError')throw e;}
 }
 function stopReview(){
  loadId++;clearTimeout(outputTimer);cancelAnimationFrame(running);
  output.duration=0;output.error='';
  const v=review();
  v.onloadedmetadata=v.onerror=null;
  v.pause();v.muted=true;
  if(v.hasAttribute('src')){v.removeAttribute('src');v.load();}
 }
 function previewOutput(){
  if(state.room!=='deliver')return;
  if(!native||!output.file||review().hasAttribute('src')){updateOutput();return;}
  const path=output.file,token=++loadId;
  const valid=()=>token===loadId&&output.file===path&&state.room==='deliver';
  clearTimeout(outputTimer);
  outputTimer=setTimeout(async()=>{
   try{
    await native('studio_preview_media',{path});
    if(!valid())return;
    const v=review();
    v.onloadedmetadata=()=>{
     if(!valid()||!number(v.duration))return;
     output.duration=v.duration;v.currentTime=bounds().start;
     updateOutput();
    };
    v.onerror=()=>{
     if(!valid())return;
     output.error='No preview available for this format.';updateOutput();
    };
    v.src=window.__TAURI__.core.convertFileSrc(path);
   }catch{
    if(!valid())return;
    output.error='Use the folder button to allow a local preview.';updateOutput();
   }
  },190);
  updateOutput();
 }
 function outputChanged(){
  const path=$('exportFile').value.trim();
  grading.output(path);
  if(output.file!==path){
   stopReview();
   output={file:path,selection:null,choice:'default',duration:0,framing:format()==='shorts'?'fill':'fit',focus:50};
  }
  if(state.room==='deliver')previewOutput();
 }
 function presetChanged(){
  output.framing=format()==='shorts'?'fill':'fit';output.focus=50;
  const v=review(),range=bounds();
  if(number(output.duration)&&(v.currentTime<range.start||v.currentTime>=range.end)){
   v.pause();v.currentTime=range.start;
  }
  updateOutput();
 }
 function editOutputRange(){
  const wrap=node('div','range-options');
  const clip=sessions.get(output.file);
  const selection=clip?.marked?{start:clip.start,end:clip.end}:output.selection;
  const options=[['whole','Entire file','Use the full recording.'],['first','First 30 seconds','Use the opening, up to 30 seconds.']];
  if(selection)options.unshift(['marked','Selection from Edit',rangeLabel(selection)]);
  for(const [mode,name,info] of options){
   const selected=output.choice==='default'?(shortFormat()?'first':'whole'):output.choice;
   const b=button('',name,()=>{
    output.choice=mode;
    if(mode==='marked')output.selection=selection;
    if(number(output.duration)){review().pause();review().currentTime=bounds().start;}
    closeModal();updateOutput();
   },selected===mode);
   b.append(node('strong','',name),node('small','',info));wrap.append(b);
  }
  if(native)wrap.append(button('Adjust in Edit','Adjust in Edit',()=>{closeModal();backToEdit();}));
  modal('Export range',wrap);
 }
 function queueView(show){
  $('deliveryDesk').classList.toggle('queue-open',show);
  $('showQueue').setAttribute('aria-pressed',String(show));
  if(show&&$('exportReview').getBoundingClientRect().width===0)review().pause();
 }
 function jobs(rows){
  setText('showQueue','Queue'+(rows.length?' · '+rows.length:''));
  const running=rows.filter(job=>job.status==='queued'||job.status==='running');
  $('showQueue').classList.toggle('working',!!running.length);
  $('completedSegments').hidden=!rows.some(job=>job.status==='done'&&job.result?.segments?.length);
 }
 async function queue(){
  if(exportBusy)return;
  const file=$('exportFile').value.trim();
  if(!file){await chooseMedia('exportFile');return;}
  if(file!==output.file)outputChanged();
  if(format()!=='audio'&&!isVideo(file)){
   $('exportFile').focus();toast('Choose a video file for export.');return;
  }
  const payload={file,preset:format(),framing:output.framing,focus:output.focus/100};
  const color=grading.output(file);if(color&&format()!=='audio')payload.color=color;
  const range=bounds();
  if(output.choice==='marked')payload.selection=range;
  else if(output.choice==='first'&&!shortFormat()&&number(output.duration)&&output.duration>30)
   payload.selection={start:0,end:30};
  else if(output.choice==='whole'&&shortFormat()||output.choice==='first'&&!shortFormat())
   payload.scope=output.choice;
  exportBusy=true;updateOutput();
  try{
   await api('export',payload);await refreshJobs();queueView(true);toast('Export queued');
  }finally{exportBusy=false;updateOutput();}
 }
 function recordings(searching=false){
  const q=$('recordingSearch').value.toLocaleLowerCase().trim();
  const rows=[...$('recordingsList').querySelectorAll('.recording-row')];
  for(const row of rows)row.hidden=!row.querySelector('b').textContent.toLocaleLowerCase().includes(q);
  const waiting=$('recordingsList').querySelector('.delivery-empty');
  setText('noRecordingMatches',searching?'Searching every recording…':'No matching recordings');
  $('noRecordingMatches').hidden=!q||rows.some(r=>!r.hidden)||!rows.length&&!!waiting;
 }
 function room(){
  const where=state.room;
  if(where!=='deliver')queueView(false);
  $('deliveryLibrary').hidden=where!=='deliver';
  $('deliveryDestinations').hidden=true;

  if(where==='deliver'){
   $('inspector').hidden=true;setText('drawerRoom','Recordings');outputChanged();
  }else{
   stopReview();
   if(where==='edit'||where==='audio')setText('drawerRoom','Media');
  }
  updateFileStatus();
 }
 function install(){
  for(const [id,d] of Object.entries(symbols))$(id).prepend(deskGlyph(d));
  $('refreshRecordings').append(deskGlyph(symbols.refreshDelivery));
  $('outputSymbol').append(deskGlyph(videoIcon));
  bind('markIn',()=>mark('in'));bind('markOut',()=>mark('out'));
  bind('cutTime',()=>timeEditor('seek'));bind('cutLimits',()=>timeEditor('limits'));
  bind('cutMarker',addMarker);bind('markerList',manageMarkers);
  bind('cutRevert',()=>undo(false));bind('cutForward',()=>undo(true));
  bind('clearRange',clear);bind('playRange',()=>playRange(false));bind('loopRange',()=>playRange(true));
  bind('editToDeliver',toDelivery);bind('useCurrentEdit',toDelivery);
  bind('deliverEdit',backToEdit);
  bind('showQueue',()=>queueView(!$('deliveryDesk').classList.contains('queue-open')));

  bind('refreshRecordings',refreshDelivery);
  $('recordingSearch').oninput=searchRecordings;
  bind('queueChoose',()=>chooseMedia('exportFile'));
  bind('queueExport',queue);
  bind('frameFit',()=>{output.framing='fit';area();});
  bind('frameFill',()=>{output.framing='fill';area();});
  $('frameFocus').oninput=e=>{output.focus=Number(e.target.value);area();};
  $('frameFocus').ondblclick=()=>{output.focus=50;area();};
  bind('outputRange',editOutputRange);
  $('logiccutPreset').addEventListener('change',preset);
  $('exportPreset').addEventListener('change',presetChanged);
  preset();outputState();bindRail();
  const p=player(),v=review();
  p.addEventListener('play',tick);
  p.addEventListener('pause',()=>{if(!p.ended)stopAudition();rememberPosition();});
  p.addEventListener('seeked',()=>{if(p.paused)rememberPosition();});
  p.addEventListener('ended',()=>{
   if(loop&&ready()){p.currentTime=current.start;p.play().catch(stopAudition);}
   else stopAudition();
  });
  p.addEventListener('timeupdate',position);
  $('clipSeek').addEventListener('input',stopAudition);
  document.addEventListener('keydown',keyHandler);
  new ResizeObserver(redraw).observe($('timeRail'));
  new ResizeObserver(area).observe($('outputMonitor'));
  new MutationObserver(()=>{if(ready())drawPeaks(current);}).observe(document.documentElement,{attributes:true,attributeFilter:['data-theme','data-accent']});
  bind('outputPlay',playOutput);bind('outputVideo',playOutput);
  bind('outputMute',()=>{v.muted=!v.muted;});
  $('outputSeek').oninput=e=>{v.currentTime=Number(e.target.value);playbackPosition();};
  v.onplay=()=>{outputState();outputProgress();};
  v.onpause=v.onvolumechange=outputState;
  v.ontimeupdate=playbackPosition;
 }
 async function action(a){
  if(!ready())throw Error('Open a clip in Edit first.');
  const time=n=>{if(!Number.isFinite(n)||n<0||n>current.length)throw Error('Choose a time within this clip.');return n;};
  if(a.op==='range'){
   const start=time(a.start),end=time(a.end);
   if(end-start<minimum(current))throw Error('The end must be after the start.');
   change(()=>Object.assign(current,{start:round(start),end:round(end),marked:true}));
   seek(start);return 'Selected '+rangeLabel(current)+'.';
  }
  if(a.op==='seek'){seek(time(a.time));return 'Moved to '+stamp(a.time)+'.';}
  if(a.op==='play'||a.op==='loop'){await playRange(a.op==='loop');return a.op==='loop'?'Looping this selection.':'Playing this selection.';}
  if(a.op==='pause'){player().pause();return 'Paused.';}
  if(a.op==='marker'){
   const at=round(time(a.time??player().currentTime));
   if(current.markers.length>=100)throw Error('The marker list is full.');
   if(current.markers.some(m=>Math.abs(m.time-at)<.04))throw Error('This point already has a marker.');
   change(()=>{current.markers.push({time:at,name:String(a.name||'').slice(0,96)});current.markers.sort((a,b)=>a.time-b.time);});
   return 'Added a marker at '+stamp(at)+'.';
  }
  if(a.op==='in'||a.op==='out'){mark(a.op,time(a.time??player().currentTime));return 'Selected '+rangeLabel(current)+'.';}
  if(a.op==='clear'){clear();return 'Cleared this clip’s selection.';}
  if(a.op==='export'){toDelivery();return 'Review the selection in Outputs.';}
  if(a.op==='undo'||a.op==='redo'){
   if(!current[a.op].length)throw Error('No more timeline changes to '+a.op+'.');
   undo(a.op==='redo');return a.op==='redo'?'Restored the timeline change.':'Undid the last timeline change.';
  }
  throw Error('Choose a clip action.');
 }
 const description=()=>ready()?{...context(),time:player().currentTime,duration:current.length,...snapshot(current)}:null;
 return {serialize,restore,rememberGrade,drain,action,description,install,context,commands,load,detach,editChanged,updateFileStatus,outputChanged,queueView,jobs,recordings,room};
})();
