'use strict';
// A cast shares the shot clock and camera. Editing one performance changes only
// its own curves. Bounds are checked a second time on the native thread.
const setEditor=(()=>{
 const copy=structuredClone;
 const performerKeys=['sequence','motion','face','reach','keys'];
 const lead=v=>['rig3d','rig2d'].includes(v.subject);
 const pauseEnd=v=>Math.max(1,...(v.poses||[]).map(k=>k.frame),...(v.sequence||[]).map(k=>k.end),...['keys','reach','face','track'].flatMap(k=>(v[k]||[]).map(k=>k.frame)));
 const safeName=(s,n=32)=>(s||'').trim().slice(0,n);
 const names=['Tess','Bo','Pip','Ada','Ink','Gold','Cove','Luc'];
 const tones=['#e57948','#3ba7b1','#6083cb','#dc7f94','#8d72b3','#dec36d','#7caa7d','#568da2'];
 function performer(v,i,actor={}){
  return {id:crypto.randomUUID(),name:names[i]||'Character '+(i+1),subject:'rig3d',position:[0,0,0],rotation:[0,0,0],scale:1,
   color:v.color,accent:v.accent,motion:'idle',sequence:[],keys:[],reach:[],face:[],...actor};
 }
 function extract(v,index){
  const a=v.actors[index];
  const r={name:a.name,subject:a.subject||'rig3d',width:v.width,fps:v.fps,seconds:v.seconds,color:a.color||v.color,
   accent:a.accent||v.accent,backdrop:v.backdrop,objects:[],transparent:v.transparent,quality:v.quality,
   camera:v.camera,lens:v.lens,light:v.light,track:copy(v.track||[])};
  for(const k of performerKeys)r[k]=copy(a[k]??(k==='motion'?'idle':[]));
  return r;
 }
 function replace(v,index,next){
  const out=copy(v),a=out.actors[index];
  if(next.fps!==out.fps)throw Error('Set the frame rate for the entire scene first.');
  for(const k of performerKeys)a[k]=copy(next[k]);
  const remaining=Math.max(pauseEnd({...v,track:next.track||[]}),...out.actors.map(pauseEnd),...out.objects.map(pauseEnd));
  out.seconds=Math.max(next.seconds,Math.ceil(remaining/out.fps));
  for(const k of ['track','camera','lens'])if(next[k]!=null)out[k]=copy(next[k]);
  return out;
 }
 function retime(v,seconds,fps){
  const r=motionScore.resample(v,seconds,fps);
  r.draft.actors?.forEach((a,i)=>{
   const child=motionScore.resample(extract(v,i),seconds,fps);
   for(const k of performerKeys)a[k]=child.draft[k];
  });
  placementScore.retime(r.draft,seconds*fps,r.frame);
  return r;
 }
 const icon={cube:'M12 2 3 7v10l9 5 9-5V7l-9-5ZM3 7l9 5 9-5M12 12v10',
  actor:'M8 7a4 4 0 1 0 8 0 4 4 0 1 0-8 0M4 21v-2c0-7 16-7 16 0v2',
  move:'M12 2v20M2 12h20M9 5l3-3 3 3m-6 14 3 3 3-3M5 9l-3 3 3 3m14-6 3 3-3 3',
  spin:'M4 10a8 8 0 1 1 2 8M4 4v6h6',scale:'M4 4h5v5H4zM15 15h5v5h-5zM9 9l6 6M15 4h5v5M4 15v5h5',
  fly:'M2 12a10 4 0 1 0 20 0 10 4 0 1 0-20 0M12 2a4 10 0 1 0 0 20 4 10 0 1 0 0-20M12 12h.01',
  take:'M4 5h16v14H4zM9 12a3 3 0 1 0 6 0 3 3 0 1 0-6 0',
  plus:'M4 12h16M12 4v16',open:'M4 18v2h16v-2M12 15V4m-6 6 6-6 6 6',grid:'M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 14h6v6h-6z'};
 function tools(h){
  const {action,select,field}=roomTools;
  const strip=node('div','set-controls');
  strip.setAttribute('role','toolbar');strip.setAttribute('aria-label','3D tools');
  const parent=node('div','set-stack'),ref=node('output','set-status');
  let tool='translate',disposed=false,stamp='',working=false,scanStop=null;
  const cmd=(label,shape,fn,text='')=>action(text,label,icon[shape],fn,'set-command');
  const position=cmd('Move in 3D · W','move',()=>set('translate'));
  const rotate=cmd('Rotate in 3D · E','spin',()=>set('rotate'));
  const scale=cmd('Scale in 3D · R','scale',()=>set('scale'));
  const inspect=cmd('Inspect in 3D','fly',()=>fly(!h.three()?.orbit()),'Inspect');
  const reset=cmd('Return to output camera','take',()=>fly(false),'Camera');
  const menu=cmd('Select a performer or object','grid',e=>layers(e));
  const divider=()=>node('span','set-divide');
  strip.append(menu,divider(),position,rotate,scale,divider(),inspect,reset);
  parent.append(strip,ref);parent.hidden=true;h.stage.append(parent);
  function set(next){
   h.pause();tool=next;h.three()?.setMode(next);stamp='';paint();
  }
  function fly(enable){
   h.pause();const r=h.three();if(!r)return;
   h.closeInspect();r.fly(enable);stamp='';paint();
  }
  function layers(e){
   const v=h.read();
   const list=[];
   if(lead(v))list.push([v.name,'layers',()=>h.choose(-1)]);
   for(const [i,a] of (v.actors||[]).entries())list.push([a.name,icon.actor,()=>h.choose(i)]);
   for(const [i,o] of v.objects.entries())list.push([o.name||o.text||o.shape+' '+(i+1),icon.cube,()=>h.object(i)]);
   sceneDesk.pop(e,'On this set',list.map(([n,id,fn])=>[n,id,()=>{fn();h.open();}]));
  }
  function paint(){
   if(disposed)return;
   const r=h.three(),b=h.current(),show=!!(h.active()&&r);
   const v=h.read(),item=b.editingObject?v.objects[b.formIndex]:v.actors?.[b.actorNo];
   const flying=r?.orbit()??false;
   const gizmo=!!item&&!b.playing&&!flying&&b.tab==='design';
   const name=item?.name||item?.shape||'';
   const next=[show,tool,gizmo,flying,name,b.playing].join('|');
   if(stamp===next)return;
   stamp=next;parent.hidden=!show;
   if(!show)return;
   reset.hidden=!flying;inspect.hidden=flying;
   for(const [button,k] of [[position,'translate'],[rotate,'rotate'],[scale,'scale']]){
    button.hidden=!gizmo;button.setAttribute('aria-pressed',String(tool===k));
   }
   strip.querySelectorAll('.set-divide')[1].hidden=!gizmo;
   ref.textContent=flying?'Inspecting · drag to orbit':gizmo?name:'';
   ref.hidden=!ref.textContent;ref.classList.toggle('inspect',flying);
  }
  function key(e){
   if(!h.active()||!h.three()||e.target.closest('.photo-scan')||e.defaultPrevented||e.repeat||e.altKey||e.metaKey||e.ctrlKey||
    e.target.closest('input,select,textarea,video,[contenteditable=true],#aiPanel,#side,#appMenu')||!$('modalBackdrop').hidden||!$('contextPop').hidden||!$('askMenu').hidden)return;
   const k=e.key.toLowerCase();
   if(k==='escape'&&h.three().orbit()){fly(false);e.stopPropagation();e.preventDefault();return;}
   if(h.three().orbit()||h.current().tab!=='design'||h.current().playing||position.hidden)return;
   const code={w:'translate',e:'rotate',r:'scale'}[k];
   if(code){set(code);e.stopPropagation();e.preventDefault();}
  }
  h.pane.addEventListener('keydown',key,true);
  function actors(target){
   const v=h.read(),{actorNo}=h.current();
   if(!v.actors?.length)return;
   const choices=v.actors.map((a,i)=>[i,a.name]);
   if(lead(v))choices.unshift([-1,v.name]);
   target.append(field('Animate',select('Active character',choices,actorNo,i=>h.choose(+i))));
  }
  function newActor(){
   const v=h.read(),i=v.actors?.length||0;
   if(i>=8)return h.info('This shot has eight additional performers. Start another shot to add more.',true);
   const offset=i+(lead(v)?1:0),x=offset===0?0:Math.ceil(offset/2)*(offset%2?1:-1)*1.42;
   const performerX=performer(v,i,{position:[Math.max(-2.2,Math.min(2.2,x)),Math.floor(offset/3)*.66,0],scale:.78,color:tones[i]});
   h.pause();h.mutate(d=>{(d.actors??=[]).push(performerX);},'',true);h.choose(i);h.open();
   h.pane.querySelector('.motion-direction')?.focus();
  }
  function cast(target,{btn,field,pick,infoGroup,row,editor,range,vector,swatch}){
   const v=h.read(),{actorNo,editingObject}=h.current();
   if(!v.actors?.length)return;
   const header=node('div','set-heading');
   const add=cmd('Add another character','plus',newActor);
   header.append(node('h3','','Cast'),add);
   const box=infoGroup('',header);box.classList.add('set-members');
   if(editingObject){
    const opts=v.actors.map((a,i)=>[i,a.name]);
    if(lead(v))opts.unshift([-1,v.name]);
    box.append(field('Character',select('Choose a performer',[['','Select…'],...opts],'',i=>{if(i!=='')h.choose(+i);})));
   }else actors(box);
   const a=v.actors?.[actorNo];
   if(!a||editingObject){target.append(box);return;}
   const now=placementScore.sample(a,h.frame());
   function change(k,x,refresh=false){h.editPlacement('actors',actorNo,k,x,refresh);}
   const remove=btn('','Remove this character','remove',()=>{
    if(!lead(v)&&v.actors.length===1&&!v.objects.length)return h.info('Add another character or object first.',true);
    h.pause();h.mutate(d=>d.actors.splice(actorNo,1),'',true);
    if(lead(h.read()))h.choose(-1);
    else if(h.read().actors.length)h.choose(0);
    else h.object(0);
   });
   box.append(row(editor('Name',a.name,32,t=>{if(t.trim())change('name',safeName(t));}),remove));
   box.append(field('Style',pick('Character style',{rig3d:'3D character',rig2d:'2D character'},a.subject,s=>change('subject',s,true))));
   box.append(swatch('Suit',a.color,n=>change('color',n)),swatch('Trim',a.accent,n=>change('accent',n)));
   box.append(vector('Position',now.position,-10,10,.01,p=>change('position',p)),vector('Angle',now.rotation,a.poses?.length?-36000:-360,a.poses?.length?36000:360,1,p=>change('rotation',p)),range('Scale',now.scale,.05,4,.01,t=>change('scale',t)));
   target.append(box);
  }
  async function placeModel(mesh,actualSize=false){
   if(disposed||!h.active())return;
   if(h.read().objects.length>=48)throw Error('Remove an object before adding this model.');
   const data=stage3D.remember(mesh),v=h.read();
   const i=v.objects.length,span=actualSize?Math.min(8,Math.max(.01,mesh.maxSize||1)):Math.min(2.15,Math.max(.25,mesh.maxSize||1.5));
   const pivot=(mesh.dimensions?.[2]||0)/Math.max(mesh.maxSize||1,1e-6)*span*.5;
   const o={...h.create('mesh',i),name:(actualSize?'Scan ':'Model ')+(i+1),id:crypto.randomUUID(),asset:mesh.id,color:'#ffffff',metal:.05,roughness:.5,
    position:[lead(v)||v.actors?.length?-1.25:0,0,Math.max(.005,pivot)],size:[span,span,span]};
   h.pause();h.mutate(d=>d.objects.push(o),'',true);h.object(i);h.open();
   h.info((data.triangles?data.triangles.toLocaleString()+' faces':data.vertices.toLocaleString()+' points')+
    (mesh.simplified?' · Optimized preview. Blender retains the full model.':' · Added to this shot'));
  }
  async function importModel(ticket=null,up){
   if(working||!h.active())return;
   working=true;const original=JSON.stringify(h.read());
   try{
    const picked=ticket||await native('studio_shot',{action:'pick_model',args:{}});
    if(!picked||!h.active())return;
    h.info('Preparing the model…');
    const mesh=await native('studio_shot',{action:'import_model',args:{ticket:picked.ticket,...(up?{up}:{})}});
    if(disposed||!h.active())return;
    if(original!==JSON.stringify(h.read()))throw Error('Your shot changed. Import the model again to place it.');
    await placeModel(mesh);
   }catch(e){if(!disposed)h.info(e.message||String(e),true);}finally{working=false;}
  }
  async function packages(op,missing){
   if(working||!h.active())return;
   working=true;h.pause();
   const recipe=copy(h.read()),initial=JSON.stringify(recipe);
   const call=(action,args={})=>native('studio_shot',{action,args});
   function same(){
    if(disposed||!h.active())return false;
    if(JSON.stringify(h.read())!==initial)throw Error('The shot changed. Try again with the current version.');
    return true;
   }
   try{
    if(op==='save'){
     const result=await call('save_set',{recipe});
     if(result?.saved&&same())h.info('Saved '+result.name+' · '+(result.bytes/1048576).toFixed(1)+' MB');
    }else if(op==='open'){
     const pick=await call('pick_set');
     if(!pick||!same())return;
     const data=await call('import_set',{ticket:pick.ticket});
     if(!same())return;
     h.install(data.recipe);
     h.info('Opened '+pick.name+(data.remapped?' · Kept separate copies of conflicting assets.':''));
    }else if(missing&&recipe.objects.some(o=>o.asset===missing&&o.shape==='mesh')){
     const pick=await call('pick_model');
     if(!pick||!same())return;
     const result=await call('relink_model',{id:missing,ticket:pick.ticket});
     if(!same())return;
     stage3D.remember(result);
     h.mutate(d=>{for(const o of d.objects)if(o.shape==='mesh'&&o.asset===missing)o.asset=result.id;},'',true);
     h.info('Restored the model in this shot.');
    }
   }catch(e){if(!disposed)h.info(e.message||String(e),true);}
   finally{working=false;}
  }
  function openMenu(e){
   sceneDesk.pop(e,'Build this shot',[
    ['Describe a scene…','ai',()=>compose()],
    ['Add character',icon.actor,newActor],
    ['Import a 3D model…',icon.open,()=>importModel()],
    ['Scan photos…','camera',()=>scan()],
    ['Add shape',icon.cube,()=>{const v=h.read();if(v.objects.length>=48)throw Error('Use up to 48 objects.');const i=v.objects.length;
     h.mutate(r=>r.objects.push({...h.create('box',i),id:crypto.randomUUID(),position:[1.25,0,.5]}),'',true);h.object(i);h.open();}],
    ['Open portable set…','folder',()=>packages('open')],
    ['Save portable set…',icon.open,()=>packages('save')]
   ]);
  }
  function closeScan(){scanStop?.();scanStop=null;}
  function scan(){
   if(!h.active()||disposed)return;
   closeScan();scanStop=turntable.open(h,placeModel);
  }
  function compose(){closeScan();return setBuilder.open(h);}
  function amendObject(index,expected,updated,check=()=>true){
   if(disposed||!h.active()||!Number.isInteger(index)||index<0||expected?.shape!=='mesh'||updated?.shape!=='mesh'||
      expected.asset!==updated.asset||expected.id!==updated.id||JSON.stringify(h.read().objects[index])!==JSON.stringify(expected)||!check())return false;
   h.pause();
   h.mutate(d=>{d.objects[index]=copy(updated);},'',true);
   h.object(index);
   return true;
  }
  function dispose(){disposed=true;closeScan();h.pane.removeEventListener('keydown',key,true);parent.remove();}
  return {actors,cast,newActor,scan,closeScan,amendObject,relink:id=>packages('relink',id),install:h.install,placeModel,importModel,openMenu,compose,dispose,paint,stats:()=>h.three()?.stats(),
   serialized:()=>JSON.stringify(h.read()),snapshot:()=>copy(h.read()),selectActor:h.choose,selectObject:h.object,set,fly,active:h.active};
 }
 return {performer,extract,replace,retime,tools};
})();
