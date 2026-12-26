'use strict';
// No photos or file names enter the motion recipe or an assistant request.
const turntable=(()=>{
 const camera='M2 8h5l2-3h6l2 3h5v12H2z M8 14a4 4 0 1 0 8 0 4 4 0 1 0-8 0';
 const x='M6 6l12 12M6 18 18 6';
 const check='M4 12l5 5L20 6';
 const bytes64=data=>{
  if(data.toBase64)return data.toBase64();
  let text='';for(let i=0;i<data.byteLength;i+=16384)text+=String.fromCharCode(...data.subarray(i,i+16384));
  return btoa(text);
 };
 function view(canvas,mesh){
  const k=sceneKit;
  const renderer=new k.WebGLRenderer({canvas,alpha:true,antialias:true,powerPreference:'low-power'});
  renderer.setPixelRatio(Math.min(devicePixelRatio||1,2));
  const scene=new k.Scene(),cam=new k.PerspectiveCamera(32,1,.001,320);
  const g=new k.BufferGeometry();
  g.setAttribute('position',new k.BufferAttribute(mesh.positions,3));
  const rgb=new Float32Array(mesh.colors.length),color=new k.Color();
  for(let i=0;i<rgb.length;i+=3){
   color.setRGB(mesh.colors[i]/255,mesh.colors[i+1]/255,mesh.colors[i+2]/255,k.SRGBColorSpace);
   rgb[i]=color.r;rgb[i+1]=color.g;rgb[i+2]=color.b;
  }
  g.setAttribute('color',new k.BufferAttribute(rgb,3));
  g.setIndex(new k.BufferAttribute(mesh.indices,1));
  g.computeVertexNormals();g.computeBoundingSphere();
  const radius=Math.max(.01,g.boundingSphere.radius);
  const mat=new k.MeshStandardMaterial({vertexColors:true,roughness:.8,metalness:.03,side:k.DoubleSide});
  const sample=new k.Mesh(g,mat);
  sample.position.copy(g.boundingSphere.center).multiplyScalar(-1);
  const light=new k.DirectionalLight(0xfff2e8,2.25);light.position.set(-.7,-1,1.2);
  const fill=new k.HemisphereLight(0xfcffff,0xd6dce5,2);
  fill.position.set(0,0,1);
  scene.add(sample,light,fill);
  cam.up.set(0,0,1);cam.position.set(radius*1.9,-radius*3.6,radius*.9);
  const orbit=new k.OrbitControls(cam,canvas);orbit.enablePan=false;orbit.minDistance=radius*1.3;orbit.maxDistance=radius*14;orbit.update();
  let closed=false;
  const draw=()=>{if(!closed)renderer.render(scene,cam);};
  const size=()=>{
   const w=canvas.clientWidth,h=canvas.clientHeight;
   if(!w||!h||closed)return;
   renderer.setSize(w,h,false);cam.aspect=w/h;cam.updateProjectionMatrix();draw();
  };
  const observer=new ResizeObserver(size);observer.observe(canvas);
  orbit.addEventListener('change',draw);size();
  return ()=>{
   closed=true;observer.disconnect();orbit.removeEventListener('change',draw);orbit.dispose();
   g.dispose();mat.dispose();renderer.dispose();renderer.forceContextLoss();
  };
 }
 function open(h,place){
  h.pause();
  const pane=node('section','photo-scan'),head=node('div','scan-head'),host=node('div','scan-view'),setup=node('div','scan-setup');
  pane.setAttribute('role','region');pane.setAttribute('aria-label','Object scan');
  let files=[],worker=null,busy=false,closed=false,ready=false,stopView=null,initial='',saving=false,debounce=0;
  const {action,field,select}=roomTools;
  const picker=node('input','photo-picker');picker.type='file';picker.multiple=true;picker.accept='image/png,image/jpeg,.png,.jpg,.jpeg';picker.hidden=true;
  const pick=action('Choose photos','Choose turntable photos',camera,()=>picker.click());
  const example=node('div','scan-instructions');
  const stop=action('','Close scan',x,()=>close());
  const headline=node('span','','Scan an object'),amount=node('span','scan-count');
  head.append(headline,amount,stop);
  const upload=node('div','scan-drop'),message=node('div','scan-note'),progress=node('progress','scan-progress');
  progress.max=1;progress.hidden=true;
  message.setAttribute('role','status');message.setAttribute('aria-live','polite');
  const lead=node('strong','','Drop a full turn here');
  example.append(lead,node('p','','Take 12–36 evenly spaced photos. Keep the camera fixed and turn the object once on a plain backdrop. Start each file name with the frame number.'));
  upload.append(example);
  host.append(upload);
  const summary=node('div','scan-results');summary.hidden=true;
  const options=node('details','scan-more'),more=node('summary','','Camera & background');options.append(more);
  const opts={angle:0,height:1,quality:96,threshold:38,reverse:false,anchor:'axis',perspective:0};
  const size=select('Detail',[[64,'Draft'],[96,'Balanced'],[144,'Fine'],[176,'Maximum']],96,v=>change('quality',+v));
  const dir=select('Turn',[[0,'Clockwise'],[1,'Counterclockwise']],0,v=>change('reverse',v==='1'||v===1));
  const align=select('Axis',[['axis','Automatic'],['frame','Image center'],['center','Object center']],'axis',v=>change('anchor',v));
  function number(title,key,lo,hi,step=1){
   const el=node('input','scan-number');el.type='number';el.min=lo;el.max=hi;el.step=step;el.value=opts[key];el.setAttribute('aria-label',title);
   el.onchange=()=>{if(el.value===''||!el.checkValidity())el.value=opts[key];else change(key,el.valueAsNumber);};
   return field(title,el);
  }
  const height=number('Height (m)','height',.05,5,.01);
  const slider=node('input','scan-background');slider.type='range';slider.min=6;slider.max=174;slider.value=38;slider.setAttribute('aria-label','Background separation');
  slider.oninput=()=>change('threshold',slider.valueAsNumber);
  options.append(field('Axis',align),number('Tilt (°)','angle',-35,45),number('Field of view (°)','perspective',0,95),
   node('p','','Use 0° for a long lens. Positive tilt looks down from above.'),field('Separation',slider));
  const rerun=action('Build again','Rebuild from these photos','M4 13a8 8 0 1 0 3-7L4 9m0-6v6h6',()=>build());
  const cancel=action('Cancel','Stop building the scan',x,()=>{halt();clear();feedback('Stopped. Change the settings or build again.');});
  const add=action('Add to shot','Add scanned model to this shot',check,commit,'primary');
  const footer=node('div','scan-foot');
  footer.append(rerun,cancel,add);
  setup.append(picker,pick,height,field('Detail',size),field('Turn',dir),options,summary,progress,message,footer);
  const before=document.activeElement;
  pane.append(head,host,setup);
  h.pane.append(pane);h.pane.classList.add('has-scan');
  pane.onkeydown=e=>{
   // Keep editing keys scoped to this review and its fields.
   e.stopPropagation();
   if(e.key==='Escape'){e.preventDefault();close();}
  };
  
  function choose(list){
   if(saving||closed)return;
   const input=Array.from(list);
   if(!input.length)return;
   halt();clear();files=[];amount.textContent='';
   if(input.length<6||input.length>64)return feedback('Choose 6–64 photos from a complete turn.',true);
   if(input.some(f=>!/\.(jpe?g|png)$/i.test(f.name)))return feedback('Use only PNG or JPEG photos.',true);
   files=input.sort((a,b)=>a.name.localeCompare(b.name,undefined,{numeric:true,sensitivity:'base'}));
   amount.textContent=files.length+' photos';
   pick.textContent='Choose other photos';pick.title=files.at(0).name+' – '+files.at(-1).name;
   build();
  }
  picker.onchange=()=>{taking++;choose(picker.files);picker.value='';};
  // Windows hands over the places of dropped files, not the files. The page may only look at them as pictures, so each one
  // is drawn once, larger than the scan needs.
  let taking=0;
  pane.takePaths=async paths=>{
   if(saving||closed)return;
   if(paths.length<6||paths.length>64||paths.some(p=>!/\.(jpe?g|png)$/i.test(p)))return choose(paths.map(p=>({name:baseName(p)})));
   const turn=++taking,out=[];
   for(const path of paths){
    feedback('Opening photo '+(out.length+1)+' of '+paths.length+'…');
    const name=baseName(path),type=/\.png$/i.test(path)?'image/png':'image/jpeg',photo=new Image(),plane=document.createElement('canvas');
    let blob=null;
    try{
     photo.crossOrigin='anonymous';photo.src=window.__TAURI__.core.convertFileSrc(path);await photo.decode();
     const k=Math.min(1,1600/Math.max(photo.naturalWidth,photo.naturalHeight));
     plane.width=Math.max(1,Math.round(photo.naturalWidth*k));plane.height=Math.max(1,Math.round(photo.naturalHeight*k));
     plane.getContext('2d').drawImage(photo,0,0,plane.width,plane.height);
     blob=await new Promise(r=>plane.toBlob(r,type,.95));
    }catch{}
    if(turn!==taking||closed||saving)return;
    if(!blob)return feedback('“'+name+'” could not be opened. Press “Choose photos” to add them.',true);
    out.push(new File([blob],name,{type}));
   }
   choose(out);
  };
  pane.ondragover=e=>{e.preventDefault();e.stopPropagation();pane.classList.add('drag-in');e.dataTransfer.dropEffect='copy';};
  pane.ondragleave=e=>{if(!pane.contains(e.relatedTarget))pane.classList.remove('drag-in');};
  pane.ondrop=e=>{e.preventDefault();e.stopPropagation();pane.classList.remove('drag-in');choose(e.dataTransfer.files);};
  function change(key,value){
   if(closed||saving||opts[key]===value)return;
   opts[key]=value;
   if(files.length){
    halt();clear();feedback('Rebuilding…');debounce=setTimeout(build,325);
   }
  }
  function feedback(text,bad=false){
   message.textContent=text;message.classList.toggle('bad',bad);
   pick.disabled=saving;
   for(const el of setup.querySelectorAll('input,select'))el.disabled=saving;
   rerun.hidden=!files.length||busy||ready;cancel.hidden=!busy||saving;add.hidden=!ready;
   add.disabled=!ready||busy;
   progress.hidden=!busy||saving;
  }
  function clear(){
   stopView?.();stopView=null;ready=false;summary.hidden=true;summary.replaceChildren();host.replaceChildren(upload);
  }
  function halt(){
   clearTimeout(debounce);worker?.terminate();worker=null;busy=false;
  }
  function close(){
   if(closed)return;
   closed=true;halt();clear();pane.remove();h.pane.classList.remove('has-scan');files=[];
   if(h.pane.isConnected&&h.active()){
    const trigger=before?.isConnected&&h.pane.contains(before)?before:h.pane.querySelector('.shot-build');
    (trigger||h.pane).focus({preventScroll:true});
   }
  }
  function same(){
   if(closed||!h.active()||!pane.isConnected)return false;
   if(JSON.stringify(h.read())!==initial)throw Error('The shot changed. Rebuild before placing your scan.');
   return true;
  }
  function fail(message){
   if(closed)return;
   halt();saving=false;clear();feedback(message,true);
  }
  function commit(){
   if(!ready||busy||!worker)return;
   try{
    if(!same())return;
    if(h.read().objects.length>=48)throw Error('Make room in the set before adding a model.');
    busy=saving=true;feedback('Adding your model…');worker.postMessage('pack');
   }catch(e){fail(e.message||String(e));}
  }
  function build(){
   if(saving||closed||!files.length)return;
   halt();clear();initial=JSON.stringify(h.read());
   busy=true;progress.value=0;feedback('Reading photos…');
   let task;
   try{task=worker=new Worker('scan-volume.js');}catch{fail('The offline scanner could not start. Reopen Studio.');return;}
   task.onerror=e=>{if(task===worker){e.preventDefault();fail('The scan stopped. Try fewer photos or a lighter detail setting.');}};
   task.onmessage=async({data:d})=>{
    if(task!==worker||closed)return;
    try{
     if(d.type==='error'){fail(d.message);return;}
     if(d.type==='progress'){progress.value=d.value;feedback(d.message);return;}
     if(d.type==='preview'){
      if(!same())return close();
      const canvas=node('canvas','scan-canvas');
      canvas.setAttribute('aria-label','3D scan. Drag to inspect from any side.');
      host.replaceChildren(canvas,node('span','scan-help','Drag to orbit · scroll to zoom'));
      stopView=view(canvas,d);
      busy=false;ready=true;summary.hidden=false;
      const count=n=>n.toLocaleString();
      summary.append(node('strong','',count(d.indices.length/3)+' faces'),
       node('span','',count(d.positions.length/3)+' vertices · '+(100*d.coverage).toFixed(1)+'% color coverage'));
      const hints=[];
      if(d.spread>.12)hints.push('The height varies between photos. Check the tilt.');
      if(d.coverage<.97)hints.push('Some parts are missing color.');
      if(d.cutouts!==files.length&&d.cutouts>0)hints.push('The photos mix cutouts and plain backgrounds.');
      if(files.length<12)hints.push('Try 12 or more views for smoother outlines.');
      if(!hints.length)hints.push('Check the shape. Hidden recesses can appear filled.');
      feedback(hints.join(' '));
      return;
     }
     if(d.type==='mesh'&&saving&&same()){
      const mesh=await native('studio_shot',{action:'import_hull',args:{data:bytes64(d.ply)}});
      if(task!==worker||!same())return;
      await place(mesh,true);
      close();
     }
    }catch(e){if(task===worker)fail(e.message||String(e));}
   };
   task.postMessage({files,options:opts});
  }
  feedback('PNG or JPEG · processed on this computer');
  pick.focus({preventScroll:true});
  return close;
 }
 return {open};
})();
