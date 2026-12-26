'use strict';
// One live source queue per identity. During a long gesture only the newest
// value waits behind the in-flight update. Never send the last drag to a new target.
const grading=(()=>{
 const saved=new Map(),defaults={exposure:0,contrast:0,saturation:0,temperature:0,tint:0,look:'neutral'};
 let unsaved,targetKey='',currentGrade,lastChoices='',mediaMode=false,beforeKey='',pop=null,gradeTimer;
 const inputs=()=>[...document.querySelectorAll('[data-grade]')];
 const path=()=>$('logiccutFile').value.trim();
 const onFile=()=>mediaMode&&!!path();
 const active=()=>state.room==='color'||panels.mode==='color';
 function fileGrade(file){return saved.get('clip:'+file)?.values;}
 function getInitial(source){
  const existing=source?.filters?.find(f=>f.name==='Studio primaries')?.settings;
  const look=source?.filters?.find(f=>f.name==='Studio look')?.settings.image_path;
  if(!existing)return {...defaults};
  return {exposure:Math.round((existing.brightness||0)*100/.15)/100,
   contrast:existing.contrast||0,saturation:existing.saturation||0,
   temperature:existing.logiccut_temperature||0,tint:existing.logiccut_tint||0,
   look:/warm-17/.test(look)?'warm':/cool-17/.test(look)?'cool':'neutral'};
 }
 function matrix(v){
  const sat=1+v.saturation,c=1+v.contrast,ex=.15*v.exposure+.5*(1-c);
  const warm=v.temperature,tint=v.tint;
  const mult=[1+Math.min(0,warm)*.3-Math.max(0,tint)*.1,1-Math.abs(tint)*.25,1-Math.max(0,warm)*.3+Math.min(0,tint)*.1];
  const look=({neutral:[1,1,1],warm:[1,.97,.88],cool:[.9,.98,1]})[v.look];
  const m=[];
  for(let j=0;j<3;j++){
   const gain=mult[j]*look[j];
   [.2126,.7152,.0722].forEach((y,i)=>m.push(gain*c*(y*(1-sat)+(i===j?sat:0))));
   m.push(0,ex*gain);
  }
  return m.concat([0,0,0,1,0]);
 }
 function filter(el,v){
  if(!el)return;
  if(!v||Object.keys(defaults).every(k=>defaults[k]===v[k])){el.style.filter='';return;}
  const key=el.id+'Grade';
  if(!$(key)){
   const ns='http://www.w3.org/2000/svg',svg=document.createElementNS(ns,'svg');
   svg.setAttribute('width',0);svg.setAttribute('height',0);svg.style.position='absolute';
   const f=document.createElementNS(ns,'filter'),m=document.createElementNS(ns,'feColorMatrix');
   f.id=key;f.setAttribute('color-interpolation-filters','sRGB');m.setAttribute('type','matrix');f.append(m);svg.append(f);document.body.append(svg);
  }
  $(key).firstChild.setAttribute('values',matrix(v).join(' '));
  el.style.filter='url(#'+key+')';
 }
 function output(file){
  const values=fileGrade(file);
  filter($('outputVideo'),values);
  return values&&JSON.stringify(values)!==JSON.stringify(defaults)?values:undefined;
 }
 function filterSync(){
  filter($('clipPlayer'),fileGrade(state.clipPath));
  if(!state.preview?.obs_live){
   const picture=$('monitorStatus');
   filter(picture,active()&&!onFile()?currentGrade?.values:null);
  }
 }
 function buttonState(){
  $('gradeUndo').disabled=!currentGrade?.undo.length;
  $('gradeRedo').disabled=!currentGrade?.redo.length;
  $('resetGrade').disabled=!currentGrade||Object.keys(defaults).every(k=>currentGrade.values[k]===defaults[k]);
 }
 function paint(){
  const v=currentGrade?.values||defaults;
  for(const input of inputs()){
   const n=v[input.dataset.grade];input.value=n;input.disabled=!currentGrade;
   setText(input.id+'Value',(n>0?'+':'')+n.toFixed(2));
   input.style.setProperty('--value',100*(n-Number(input.min))/(input.max-input.min)+'%');
  }
  $('gradeLook').disabled=!currentGrade;$('gradeLook').value=v.look;buttonState();filterSync();
 }
 function compareEnd(){
  beforeKey='';$('beforeLayer').hidden=true;$('beforeImg').removeAttribute('src');
  $('captureBefore').setAttribute('aria-pressed','false');$('wipeSlider').parentNode.hidden=true;
 }
 async function compare(){
  if(beforeKey){compareEnd();return;}
  if(!currentGrade)return;
  const key=targetKey,image=$('beforeImg');
  if(onFile()){
   const video=$('clipPlayer'),canvas=node('canvas');
   if(!video.videoWidth)throw Error('Open a video first.');
   canvas.width=Math.min(1280,video.videoWidth);canvas.height=canvas.width*video.videoHeight/video.videoWidth;
   canvas.getContext('2d').drawImage(video,0,0,canvas.width,canvas.height);
   image.src=canvas.toDataURL('image/jpeg',.94);
  }else if(state.preview?.obs_live&&state.preview?.has_non_black_frame){
   image.src=state.preview.preview_url.replace('preview.mjpg','frame.jpg')+'&before='+Date.now();
  }else throw Error('Compare needs a video or live picture.');
  await image.decode();
  if(key!==targetKey||!active())return;
  beforeKey=key;$('beforeLayer').hidden=false;
  $('captureBefore').setAttribute('aria-pressed','true');$('wipeSlider').parentNode.hidden=false;
  $('wipeSlider').oninput();
 }
 function info(text,g=currentGrade){
  if(g!==currentGrade)return;
  setText('gradeStatus',g?.failed?'Not saved. '+g.failed:text);
  $('gradeStatus').classList.toggle('source-error',!!g?.failed);unsaved?.update();
 }
 const resting=()=>onFile()?'Included in video exports':state.preview?.obs_live?'Live changes affect Program':'Test session · sample preview';
 function track(g){
  if(!g.pending&&!g.failed&&!g.busy)return unsavedEdits.drop('grade:'+g.id);
  unsavedEdits.put({key:'grade:'+g.id,kind:'grade',scene:g.sceneId,source:g.id,name:g.source,owner:g.owner,
   base:{...g.base},sent:g.sent,values:{...g.values},error:g.failed,draft:!g.failed});
 }
 function sync(g,how,e){
  if(how==='failed'){g.failed=e.error;info('',g);return;}
  if(g.busy||g.pending||how==='refreshed'&&g.failed)return;
  g.failed='';g.sent=undefined;
  if(how==='discarded')g.undo.length=g.redo.length=0;
  rebase(unsavedEdits.source(g.id)||{id:g.id},how==='saved');info(resting(),g);
 }
 // A grade that failed before its window was reopened is still here to retry.
 function resume(g){
  if(!g?.id||g.file||g.busy||g.pending||g.failed)return;
  const e=unsavedEdits.claim('grade:'+g.id);
  if(e)Object.assign(g,{values:{...defaults,...e.values},base:{...e.base},sent:e.sent,failed:e.error,owner:e.owner,ok:false});
 }
 function load(key,source){
  if(key===targetKey&&currentGrade){resume(currentGrade);paint();return;}
  compareEnd();targetKey=key;
  if(!key){currentGrade=null;paint();info('Add a video source or open media in Timeline.');return;}
  if(!saved.has(key)){
   const values=getInitial(source);
   saved.set(key,{key,values,base:{...values},undo:[],redo:[],at:0,source:source?.name,id:source?.id,
    scene:current()?.name,file:key.startsWith('clip:')?key.slice(5):'',ok:true,failed:''});
   const g=saved.get(key);
   if(!g.file)unsavedEdits.watch('grade:'+g.id,{visible:()=>active()&&currentGrade===g,sync:(how,e)=>sync(g,how,e)});
  }
  currentGrade=saved.get(key);resume(currentGrade);
  if(!source){saved.delete(key);saved.set(key,currentGrade);}
  else{currentGrade.scene=current()?.name;currentGrade.sceneId=current()?.id;}
  paint();info(resting());unsavedEdits.paint();
 }
 function refreshTargets(){
  if(!active())return;
  const video=state.scale?[]:liveSources().filter(s=>sourceType(s)!=='audio');
  const options=$('colorTarget'),clip=path(),showClip=!!(native&&isVideo(clip)&&!panels.mode);
  if(!showClip)mediaMode=false;
  const choices=JSON.stringify([clip,video.map(i=>[i.id,i.name]),showClip]);
  if(lastChoices!==choices){
   lastChoices=choices;options.replaceChildren();
   const add=(text,id)=>{const o=node('option','',text);o.value=id;options.append(o);};
   if(showClip)add('File · '+baseName(clip),'clip');
   video.forEach(s=>add(s.name,s.id));
   if(!options.length)add('No video source','');
  }
  const s=video.find(s=>s.id===state.selected?.id)||(!state.scale&&gradeTarget());
  const key=onFile()?'clip:'+clip:s?.id||'';
  options.value=onFile()?'clip':key;
  if(targetKey!==key||!currentGrade)load(key,onFile()?null:s);
  const b=$('colorPop').querySelector('button');
  if(b)b.hidden=onFile()||!native||!!panels.mode;
 }
 function target(s){
  if(sourceType(s)==='audio')return;
  mediaMode=false;state.selected=s;refreshTargets();syncClip();
 }
 function room(){
  unsavedEdits.paint();
  if(!active()){compareEnd();filterSync();return;}
  refreshTargets();paint();
 }
 function prepare(previous){
  if(!active())return;
  if(previous==='edit')mediaMode=!!state.clipPath&&isVideo(state.clipPath);
  else if(previous!=='color')mediaMode=false;
 }
 function tick(){
  if(active())refreshTargets();
 }
 async function flush(g){
  if(g.busy||!g.pending)return;
  g.busy=true;
  const values=g.pending;g.pending=null;
  try{
   // After a failure, only replace the value this change was made from.
   if(g.failed)await api('retry_edit',{kind:'grade',scene:g.sceneId,source:g.id,base:g.base,sent:g.sent,values},g.owner);
   else await api('grade',{scene:g.scene,source:g.source,...values},g.owner);
   g.base={...values};g.ok=true;g.failed='';g.sent=undefined;
   if(!g.pending)info(state.preview?.obs_live?'Live · '+g.source:'Test session · sample preview',g);
  }catch(e){
   g.ok=false;g.failed=String(e.message||e);g.sent=values;
  }finally{
   g.busy=false;track(g);if(g.failed)info('',g);
   if(g.pending)flush(g);
   else if(g.ok){
    clearTimeout(gradeTimer);gradeTimer=setTimeout(()=>{panels.refresh();guarded(refreshStudio)();},240);
   }
  }
 }
 function write(g){
  paint();
  if(g.file){
   info('Included in video exports',g);if(typeof editorDesk!=='undefined')editorDesk.rememberGrade(g.file,{...g.values});return;
  }
  // A grade can load before its project has finished opening.
  if(!g.busy&&!g.pending&&!g.failed)g.owner=projectDesk.windowTicket();
  g.pending={...g.values};track(g);
  // Run immediately at the head of a gesture, coalesce at 30 Hz.
  if(g.timer)return;
  const dt=performance.now()-(g.last||0);
  const commit=()=>{g.timer=0;g.last=performance.now();flush(g);};
  if(dt>=33)commit();else g.timer=setTimeout(commit,33-dt);
 }
 function change(patch,key,coalesce=true){
  const g=currentGrade;if(!g||Object.keys(patch).every(k=>g.values[k]===patch[k]))return;
  if(!coalesce||key!==g.control||Date.now()-g.at>520){
   g.undo.push({...g.values});if(g.undo.length>60)g.undo.shift();
  }
  g.control=key;g.at=Date.now();g.redo.length=0;
  Object.assign(g.values,patch);write(g);
 }
 function undo(redo){
  const g=currentGrade;if(!g)return;
  const next=(redo?g.redo:g.undo).pop();if(!next)return;
  (redo?g.undo:g.redo).push({...g.values});g.values=next;g.control='';write(g);
 }
 function detached(open){
  document.querySelector('.grade-controls').hidden=open;
  $('returnColor').hidden=!open;
 }
 function separate(info){
  const controls=document.querySelector('.grade-controls');
  document.body.append(controls);
  const el=node('div','control-row');
  for(const id of ['gradeUndo','gradeRedo'])el.append($(id));
  controls.querySelector('footer').append(el);
  const s=liveSources().find(s=>s.id===info.id);if(s)state.selected=s;
  refreshTargets();
 }
 function restore(path,values){
  if(!path||!values||saved.has('clip:'+path))return;
  saved.set('clip:'+path,{file:path,key:'clip:'+path,values:{...defaults,...values},undo:[],redo:[],at:0});
 }
 function install(){
  const {icon}=roomTools;
  for(const el of inputs()){
   el.oninput=()=>change({[el.dataset.grade]:el.valueAsNumber},el.id);
   el.onpointerdown=()=>{if(currentGrade)currentGrade.control='';};
   const value=$(el.id+'Value');
   const reset=button('','Reset '+el.dataset.grade,()=>change({[el.dataset.grade]:0},el.id,false));
   reset.className='grade-value';reset.title='Click to center';value.replaceWith(reset);reset.append(value);
   el.ondblclick=()=>reset.click();
  }
  unsaved=unsavedEdits.actions(()=>'grade:'+currentGrade?.id);$('gradeStatus').after(unsaved);
  $('gradeUndo').append(icon('undo'));$('gradeRedo').append(icon('redo'));
  $('gradeUndo').onclick=()=>undo(false);$('gradeRedo').onclick=()=>undo(true);
  $('resetGrade').onclick=()=>change({...defaults},'reset',false);
  $('gradeLook').onchange=e=>change({look:e.target.value},'look',false);
  $('captureBefore').onclick=guarded(compare);
  $('captureBefore').title='Compare a still frame with the current picture';
  $('colorTarget').onchange=e=>{
   const key=e.target.value;
   if(key==='clip'){mediaMode=true;refreshTargets();syncClip();}
   else {const s=liveSources().find(i=>i.id===key);if(s)selectSource(s);}
  };
  $('wipeSlider').oninput=()=>{$('beforeLayer').style.clipPath='inset(0 '+(100-Number($('wipeSlider').value))+'% 0 0)';};
  const back=button('Bring color controls back','Bring color controls back',()=>native('studio_panel',{panel:'color',action:'close'}));
  back.id='returnColor';back.hidden=true;$('captureBefore').before(back);
  $('colorPop').append(panels.popButton('color','Open color controls in a separate window',()=>({id:targetKey})));
  $('clipPlayer').addEventListener('loadedmetadata',filterSync);
 }
 async function drain(){
  const list=[...saved.values()];
  for(const g of list)if(g.timer){clearTimeout(g.timer);g.timer=0;await flush(g);}
  for(let n=0;n<600;n++){
   if(!list.some(g=>g.busy||g.pending))return;
   await new Promise(resolve=>setTimeout(resolve,10));
  }
  throw Error('The grade is still saving. Try again in a moment.');
 }
 function resetProject(){
  clearTimeout(gradeTimer);for(const g of saved.values())clearTimeout(g.timer);
  saved.clear();currentGrade=null;targetKey=lastChoices=beforeKey='';mediaMode=false;
 }
 function rebase(source,keep=false){
  const g=saved.get(source.id);
  if(!g||g.failed)return;
  const fresh=getInitial(source);g.values=fresh;g.base={...fresh};if(!keep){g.undo.length=0;g.redo.length=0;}
  if(g===currentGrade)paint();
 }
 // Another window may have changed these grades while it was open.
 function recheck(){
  for(const g of saved.values()){
   const s=g.id&&!g.busy&&!g.pending&&unsavedEdits.source(g.id);
   if(s&&JSON.stringify(getInitial(s))!==JSON.stringify(g.base))rebase(s);
  }
 }
 return {getInitial,rebase,recheck,install,drain,resetProject,tick,room,prepare,target,onFile,window:separate,detached,output,fileGrade,restore,matrix,change,undo};
})();
