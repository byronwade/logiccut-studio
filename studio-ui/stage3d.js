'use strict';
// Blend files and binary scans are opened by the native importer. The
// viewport receives only size-checked numeric data and internal IDs.
const stage3D=(()=>{
 const rad=x=>x*Math.PI/180,deg=x=>x*180/Math.PI;
 const clamp=(x,m,M)=>Math.max(m,Math.min(M,x));
 function kit(){if(typeof sceneKit==='undefined')throw Error('The 3D renderer is unavailable.');return sceneKit;}
 const cache=new Map(),requests=new Map();
 let held=0;
 function decode(value,kind,expected){
  if(typeof value!=='string'||value.length>expected*6+8)throw Error('The selected model could not be read.');
  const a=typeof Uint8Array.fromBase64==='function'?Uint8Array.fromBase64(value):Uint8Array.from(atob(value),c=>c.charCodeAt(0));
  if(a.byteLength!==expected*4)throw Error('The selected model has incomplete geometry.');
  return new kind(a.buffer,a.byteOffset,expected);
 }
 function remember(mesh){
  const {id,vertices,triangles}=mesh;
  if(!id||!(vertices>0&&vertices<=2500000&&triangles>=0&&triangles<=3000000))throw Error('Choose a smaller model or simplify the scan.');
  if(cache.has(id))return cache.get(id);
  const pos=decode(mesh.positions,Float32Array,vertices*3);
  const color=mesh.colors?decode(mesh.colors,Float32Array,vertices*3):null;
  const normal=mesh.normals?decode(mesh.normals,Float32Array,vertices*3):null;
  const indices=triangles?decode(mesh.indices,Uint32Array,triangles*3):null;
  if(indices?.some(i=>i>=vertices)||pos.some(v=>!Number.isFinite(v)))throw Error('The model contains invalid vertices.');
  const appearance=mesh.appearance;
  let uv=null,textureBytes=0;
  if(appearance){
   if(!indices||!Array.isArray(appearance.images)||appearance.images.length>16||!appearance.groups?.length||appearance.groups.length>96)
    throw Error('This material has too many surface maps.');
   uv=decode(appearance.uv,Float32Array,vertices*2);
   if(uv.some(n=>!Number.isFinite(n)))throw Error('This model has invalid texture coordinates.');
   let end=0;
   for(const g of appearance.groups){
    if(g.start!==end||!Number.isInteger(g.count)||g.count<=0||g.count%3||g.image!==null&&!appearance.images[g.image])throw Error('The surface map does not match the mesh.');
    end+=g.count;
   }
   if(end!==indices.length)throw Error('The surface map is incomplete.');
   for(const img of appearance.images){
    if(!['image/png','image/jpeg'].includes(img.mime)||!(img.width>0&&img.width<=4096&&img.height>0&&img.height<=4096)||!img.data||img.data.length>11200000)throw Error('Use an embedded PNG or JPEG image up to 4096 pixels.');
    textureBytes+=img.width*img.height*4;
   }
   if(textureBytes>24*1024*1024*4)throw Error('Use fewer or smaller images for this model.');
  }
  const size=[pos,color,normal,indices,uv].reduce((s,k)=>s+(k?.byteLength||0),textureBytes);
  const data={id,pos,color,normal,indices,size,vertices,triangles,uv,simplified:!!mesh.simplified,maps:appearance?.images,surfaces:appearance?.groups};
  // GPU owners keep independent references until actual disposal.
  while(cache.size&&(held+size>128000000||cache.size>=20)){
   const [k,v]=cache.entries().next().value;held-=v.size;cache.delete(k);
  }
  cache.set(id,data);held+=size;return data;
 }
 async function decodeMaps(data){
  if(!data.maps)return data;
  const images=[];
  for(const img of data.maps){
   const binary=typeof Uint8Array.fromBase64==='function'?Uint8Array.fromBase64(img.data):Uint8Array.from(atob(img.data),c=>c.charCodeAt(0));
   if(binary.length!==img.bytes)throw Error('A texture is incomplete.');
   const blob=new Blob([binary],{type:img.mime});
   const item=await createImageBitmap(blob,{imageOrientation:'none',premultiplyAlpha:'none',colorSpaceConversion:'none'});
   if(item.width!==img.width||item.height!==img.height){
    item.close();throw Error('The texture dimensions have changed.');
   }
   images.push(item);
  }
  data.maps=null;data.images=images;
  return data;
 }
 let generation=0;
 function model(id){
  if(requests.has(id))return requests.get(id);
  const current=generation;
  const source=cache.has(id)?Promise.resolve(cache.get(id)):
    native('studio_shot',{action:'model',args:{id}}).then(value=>{
     if(current!==generation)throw Error('The project changed while opening the asset.');
     return remember(value);
    });
  const request=source.then(decodeMaps).finally(()=>{if(requests.get(id)===request)requests.delete(id);});
  requests.set(id,request);
  return request;
 }
 function release(){generation++;cache.clear();requests.clear();held=0;}
 function attach(canvas,overlay,gl,interactive){
  const T=kit(),scene=new T.Scene(),ray=new T.Raycaster();
  const eye=new T.PerspectiveCamera(40,16/9,.02,1500),flat=new T.OrthographicCamera(-2.9,2.9,2.9*9/16,-2.9*9/16,.01,1500);
  const inspect=new T.PerspectiveCamera(42,16/9,.02,1500);
  eye.up.set(0,0,1);flat.up.copy(eye.up);inspect.up.copy(eye.up);
  const renderer=new T.WebGLRenderer({canvas,context:gl,alpha:true,antialias:true,powerPreference:'low-power'});
  renderer.outputColorSpace=T.SRGBColorSpace;
  renderer.setClearColor(0,0);
  renderer.toneMapping=T.ACESFilmicToneMapping;
  const sky=new T.HemisphereLight(0xfff7f4,0x737d8d,.9);
  sky.position.set(0,0,3);
  const main=new T.DirectionalLight(0xffebe0,3.1),fill=new T.DirectionalLight(0xcadfff,1.15),rim=new T.DirectionalLight(0xfaf6ff,2.8);
  main.position.set(-4,-3,6);fill.position.set(4,-2,2);rim.position.set(0,4,3);
  scene.add(sky,main,fill,rim);
  const canShadow=gl.getParameter(gl.MAX_TEXTURE_SIZE)>=2048;
  if(canShadow){
   renderer.shadowMap.enabled=true;renderer.shadowMap.type=T.PCFShadowMap;
   main.castShadow=true;main.shadow.mapSize.set(1024,1024);
   Object.assign(main.shadow.camera,{left:-4,right:4,bottom:-3.5,top:4,near:.5,far:18});
   main.shadow.camera.updateProjectionMatrix();main.shadow.normalBias=.014;main.shadow.bias=-.00024;
   main.shadow.intensity=.63;main.shadow.radius=1.65;
  }
  const store=new Map(),paint=new Map(),loaded=new Map(),seen=new Set();
  const meshList=[],extra=[],props=[],labels=[],pickable=[];
  let camera=eye,mode='translate',inspectMode=false,grid=null,orbit=null,tool=null,guide=null,closed=false;
  let current=null,actor=null,owner=scene,used=0,selected=null,changed=null;
  let dirty=false,live=true,rev=0,drawId=0,ready=true;
  const tmp=new T.Vector3();
  const rendered=()=>{if(live&&!closed&&!gl.isContextLost()){renderer.render(scene,camera);}};
  function redraw(){
   if(drawId||closed)return;
   drawId=requestAnimationFrame(()=>{drawId=0;rendered();});
  }
  function getShape(shape,radius){
   const name=shape+':'+(shape==='box'?radius.toFixed(3):'');
   if(store.has(name))return store.get(name);
   const g=({
    box:()=>radius>0?new T.RoundedBoxGeometry(1,1,1,2,radius):new T.BoxGeometry(),
    soft:()=>new T.RoundedBoxGeometry(1,1,1,3,.27),
    tube:()=>new T.CylinderGeometry(.5,.5,1,56).rotateX(Math.PI/2),
    cylinder:()=>new T.CylinderGeometry(.5,.5,1,56).rotateX(Math.PI/2),
    cone:()=>new T.CylinderGeometry(.014,.5,1,56).rotateX(Math.PI/2),
    plane:()=>new T.PlaneGeometry(),
    ring:()=>new T.TorusGeometry(.459,.041,16,80),
    sphere:()=>new T.SphereGeometry(.5,32,20),
    gem:()=>new T.IcosahedronGeometry(.5)
   }[shape]||(()=>new T.BoxGeometry()))();
   // A finite range of bevels prevents slider scrubbing accumulating geometry.
   if(store.size>=65){const [id,v]=store.entries().next().value;store.delete(id);v.dispose();}
   store.set(name,g);return g;
  }
  function freeModel(slot){
   slot.g?.dispose();slot.textures?.forEach(t=>t.dispose());
  }
  const wrap=k=>k===10497?T.RepeatWrapping:k===33648?T.MirroredRepeatWrapping:T.ClampToEdgeWrapping;
  function surfaces(slot,m,g){
   slot.surfaces=m.surfaces;slot.textures=new Map();
   g.setAttribute('uv',new T.BufferAttribute(m.uv,2));
   m.surfaces.forEach((group,i)=>{
    g.addGroup(group.start,group.count,i);
    if(group.image===null)return;
    const key=[group.image,group.wrapS,group.wrapT].join(':');
    if(slot.textures.has(key))return;
    const tex=new T.Texture(m.images[group.image]);tex.colorSpace=T.SRGBColorSpace;
    tex.flipY=false;tex.wrapS=wrap(group.wrapS);tex.wrapT=wrap(group.wrapT);
    tex.needsUpdate=true;slot.textures.set(key,tex);
   });
  }
  function surfacePaint(slot,o){
   if(slot.paintFrame===rev&&slot.tint===o.color)return slot.paint;
   slot.tint=o.color;slot.paintFrame=rev;
   slot.paint=slot.surfaces.map(g=>material(o.color||'#ffffff',g.metal,g.roughness,!!slot.g.attributes.color,false,
    slot.textures.get([g.image,g.wrapS,g.wrapT].join(':'))||null,g.doubleSided));
   return slot.paint;
  }
  function geometry(item){
   if(item.shape!=='mesh')return getShape(item.shape,Math.round((item.bevel??.065)*100)/100);
   seen.add(item.asset);
   const rec=loaded.get(item.asset);
   if(rec?.g)return rec.g;
   if(rec?.error){
    if(cache.has(item.asset)&&!rec.failedDecode){loaded.delete(item.asset);return geometry(item);}
    ready=false;return null;
   }
   if(!rec){
    const slot={id:item.asset};loaded.set(slot.id,slot);
    const install=m=>{
     if(closed||loaded.get(slot.id)!==slot)return;
     const g=new T.BufferGeometry();slot.g=g;slot.points=!m.indices;
     g.setAttribute('position',new T.BufferAttribute(m.pos,3));
     if(m.color)g.setAttribute('color',new T.BufferAttribute(m.color,3));
     if(m.indices){
      g.setIndex(new T.BufferAttribute(m.indices,1));
      if(m.normal)g.setAttribute('normal',new T.BufferAttribute(m.normal,3));
      else g.computeVertexNormals();
     }
     if(m.uv)surfaces(slot,m,g);
     g.computeBoundingBox();g.computeBoundingSphere();
    };
    if(cache.has(slot.id)&&!cache.get(slot.id).maps){install(cache.get(slot.id));return slot.g;}
    model(slot.id).then(m=>{install(m);if(!closed)interactive?.refresh();},e=>{
     if(closed||loaded.get(slot.id)!==slot)return;
     slot.error=true;slot.failedDecode=!!cache.get(slot.id)?.maps;interactive?.error(e);
    });
   }
   ready=false;return null;
  }
  function material(tint,metal,rough,vertex=false,points=false,map=null,both=true){
   const tag=[tint,metal,rough,vertex?1:0,points?1:0,map?.uuid||'',both].join(':');
   if(!paint.has(tag)){
    const p=points?new T.PointsMaterial({color:tint,size:.018,vertexColors:vertex,sizeAttenuation:true}):
     new T.MeshStandardMaterial({color:tint,roughness:Math.max(.08,rough),map,metalness:Math.min(.91,metal),vertexColors:vertex,side:both?T.DoubleSide:T.FrontSide});
    paint.set(tag,p);
   }
   const p=paint.get(tag);p.userData.used=rev;return p;
  }
  function group(list,i,parent,name){
   let el=list[i];
   if(!el){el=new T.Group();list[i]=el;}
   if(el.parent!==parent)parent.add(el);
   el.visible=true;el.name=name||'';el.scale.setScalar(1);
   return el;
  }
  function add(g,p,par,which,points=false){
   if(!g)return;
   let el=meshList[used];
   if(!el||!!el.isPoints!==points){
    el?.removeFromParent();el=meshList[used]=points?new T.Points(g,p):new T.Mesh(g,p);
   }
   used++;if(el.parent!==par)par.add(el);
   el.visible=true;el.geometry=g;el.material=p;el.userData.owner=which;
   el.castShadow=el.receiveShadow=canShadow&&!points&&!p.isMeshBasicMaterial;
   if(which)pickable.push(el);
   el.position.set(0,0,0);el.quaternion.identity();el.scale.setScalar(1);return el;
  }
  function begin(v,f,sel,view){
   rev++;ready=true;live=true;current={v,f,sel};seen.clear();used=0;pickable.length=0;owner=scene;actor=null;selected=null;
   const {w,h,front,flat:ortho,eye:from,focal}=view;
   if(canvas.width!==w||canvas.height!==h||renderer.domElement.width!==w)renderer.setSize(w,h,false);
   renderer.setViewport(0,0,w,h);
   const output=ortho?flat:eye;
   if(!ortho){
    const fov=deg(2*Math.atan(9/16/focal));
    if(eye.fov!==fov){eye.fov=fov;eye.updateProjectionMatrix();}
   }
   output.position.fromArray(from);output.lookAt(tmp.fromArray(front).add(output.position));output.updateMatrixWorld();
   camera=inspectMode?inspect:output;
   const [a,b,c,power]=({studio:[0xfff3e9,0xcbdffb,0xffffff,1],moon:[0x80abff,0x8971dc,0xa7d2ff,.74],daybreak:[0xffb783,0xffdbc4,0xffae5d,.93],noir:[0xdbe5ff,0x4c64a9,0x93aaff,.57]})[v.light]||[0xffebcd,0xcbe0ff,0xffffff,1];
   main.color.setHex(a);fill.color.setHex(b);rim.color.setHex(c);
   renderer.toneMappingExposure=1.05*power*Math.max(.05,v.intensity??1)*2**(v.exposure??0);
   sky.intensity=v.light==='noir'?.25:1.25;
   for(const p of [props,extra])for(const g of p)g.visible=false;
   if(orbit)orbit.enabled=inspectMode&&!tool?.dragging;
  }
  function beginActor(i,r){
   const el=group(extra,i,scene,r.name);
   r=placementScore.sample(r,current.f);
   el.position.fromArray(r.position||[0,0,0]);el.rotation.set(...(r.rotation||[0,0,0]).map(rad),'ZYX');
   el.scale.setScalar(r.scale??1);
   actor={kind:'actor',index:i};owner=el;
   if(current.sel.actor===i)selected=el;
  }
  function endActor(){owner=scene;actor=null;}
  function part(shape,pos,size,tint,rot,metal,rough,twist){
   const el=add(getShape(shape,.085),material(tint,metal,rough),owner,actor);
   el.position.fromArray(pos);el.scale.fromArray(size);el.rotation.set(rot[0],rot[1],rot[2],'ZYX');
   if(twist)el.quaternion.premultiply(new T.Quaternion().setFromAxisAngle(tmp.set(0,1,0),twist));
  }

  function typeShape(i,item){
   const text=(item.text||'Title').slice(0,48),style=text+' '+item.color;
   let l=labels[i];
   if(l?.style===style)return l;
   const img=document.createElement('canvas');
   img.width=1536;img.height=256;
   const ctx=img.getContext('2d');
   ctx.textAlign='center';ctx.textBaseline='middle';ctx.font='600 192px Inter,Segoe UI,sans-serif';ctx.fillStyle=item.color;
   ctx.fillText(text,img.width/2,img.height/2,1490);
   const tex=new T.CanvasTexture(img);tex.colorSpace=T.SRGBColorSpace;
   const mat=new T.MeshBasicMaterial({map:tex,transparent:true,alphaTest:.15,side:T.DoubleSide});
   if(l){l.tex.dispose();l.mat.dispose();}
   return labels[i]={tex,mat,style};
  }
  function finish(v,t){
   const parents=new Map();
   for(let i=0;i<v.objects.length;i++){
    const o=v.objects[i],r=group(props,i,parents.get(o.parent)||scene,o.name||o.shape);
    const owner={kind:'object',index:i};
    if(o.id)parents.set(o.id,r);
    const at=placementScore.sample(o,current.f);
    r.position.fromArray(at.position);
    if(o.poses?.length)r.scale.set(...at.size.map((s,j)=>s/o.size[j]));
    r.rotation.set(...at.rotation.map((x,j)=>rad(x)+2*Math.PI*t*o.spin[j]),'ZYX');
    if(o.shape==='text'){
     const p=typeShape(i,o),el=add(getShape('plane',0),p.mat,r,owner);
     el.rotation.x=Math.PI*.5;el.scale.set(o.size[0],o.size[2]*1.3,1);
    }else{
     const g=geometry(o);if(!g)continue;
     const points=!!(o.shape==='mesh'&&loaded.get(o.asset)?.points);
     const slot=loaded.get(o.asset);
     const mat=slot?.surfaces?surfacePaint(slot,o):material(o.color||'#ffffff',o.metal??.2,o.roughness??.33,!!g.attributes.color,points);
     const el=add(g,mat,r,owner,points);el.scale.fromArray(o.size);
    }
    if(i===current.sel.form)selected=r;
   }
   for(let i=used;i<meshList.length;i++)meshList[i].visible=false;
   for(let i=v.objects.length;i<labels.length;i++)if(labels[i]){
    labels[i].mat.dispose();labels[i].tex.dispose();delete labels[i];
   }
   labels.length=v.objects.length;
   for(const [id,m] of loaded)if(!seen.has(id)){freeModel(m);loaded.delete(id);}
   for(const [k,m] of paint)if(m.userData.used!==rev&&(paint.size>110||m.map)){m.dispose();paint.delete(k);}
   if(tool){
    if(tool.camera!==camera){tool.detach();tool.camera=camera;}
    if(inspectMode||!selected||!current.sel.editable||!ready){
     tool.detach();tool.enabled=false;
    }else{
     tool.enabled=true;
     if(tool.object!==selected)tool.attach(selected);
    }
    if(guide)guide.visible=inspectMode&&current.sel.editable;
   }
   rendered();
  }
  function hit(x,y){
   const w=overlay.clientWidth,h=overlay.clientHeight;
   const lock=inspectMode||(tool?.enabled&&(tool.dragging||tool.axis));
   if(!w||!h||!live)return null;
   if(lock)return {navigation:true};
   const pt=new T.Vector2(2*x/w-1,1-2*y/h);
   ray.setFromCamera(pt,camera);ray.params.Points.threshold=.04;
   const result=ray.intersectObjects(pickable,false)[0];
   return result?.object?.userData?.owner||null;
  }
  function setMode(next){
   if(!tool||!['translate','scale','rotate'].includes(next))return;
   mode=next;tool.setMode(mode);tool.setSpace(mode==='scale'?'local':'world');redraw();
  }
  function fly(enable,reset=false){
   if(!interactive||tool?.dragging)return;
   if(enable&&(!inspectMode||reset)){
    const target=current?.v?.target||[0,0,1.36];
    if(!orbit){
     orbit=new T.OrbitControls(inspect,overlay);orbit.enableDamping=false;
     orbit.minDistance=.24;orbit.maxDistance=90;
     orbit.addEventListener('change',redraw);
    }
    inspect.position.fromArray(target).add(tmp.set(3.8,-5.2,2));
    orbit.target.fromArray(target);orbit.update();
   }
   inspectMode=!!enable;
   if(orbit)orbit.enabled=inspectMode;
   if(inspectMode&&!guide){
    guide=new T.GridHelper(16,32,0xb0a599,0x6e8085);guide.rotation.x=Math.PI/2;
    guide.material.opacity=.28;guide.material.transparent=true;guide.material.depthWrite=false;
    scene.add(guide);
   }
   interactive.refresh();
  }
  function configure(){
   if(!interactive)return;
   tool=new T.TransformControls(camera,overlay);tool.setSize(.81);
   scene.add(tool.getHelper());
   tool.addEventListener('change',()=>{if(tool.dragging)redraw();});
   tool.addEventListener('mouseDown',()=>{
    if(!live||!tool.object||inspectMode)return;
    if(orbit)orbit.enabled=false;
    const i=props.indexOf(tool.object),j=extra.indexOf(tool.object);
    if(i<0&&j<0)return;
    changed={frame:current.f,target:tool.object,index:i>=0?i:j,kind:i>=0?'object':'actor',rev,
     v:structuredClone(i>=0?current.v.objects[i]:current.v.actors[j]),time:(current.f-1)/Math.max(1,current.v.seconds*current.v.fps-1)};
    interactive.pause();
   });
   tool.addEventListener('objectChange',()=>{
    if(!changed)return;
    dirty=true;redraw();
   });
   tool.addEventListener('mouseUp',()=>{
    if(orbit)orbit.enabled=inspectMode;
    if(!changed||inspectMode)return;
    if(current.f!==changed.frame){changed=null;dirty=false;interactive.refresh();return;}
    const {target,index,kind,v,time}=changed;changed=null;
    const evaluated=placementScore.sample(v,current.f);
    if(!dirty)return;dirty=false;
    const round=n=>Math.round(n*1000)/1000;
    const axis=target.rotation.toArray().slice(0,3).map((a,i)=>{
     const n=deg(a)-360*time*(v.spin?.[i]||0);
     const prior=evaluated.rotation[i];
     return v.poses?.length?round(clamp(n+Math.round((prior-n)/360)*360,-36000,36000)):round(((n+180)%360+360)%360-180);
    });
    let patch={};
    if(mode==='translate')patch.position=target.position.toArray().map(x=>round(clamp(x,-10,10)));
    else if(mode==='rotate')patch.rotation=axis;
    else if(kind==='object')patch.size=target.scale.toArray().map((q,i)=>round(clamp(v.size[i]*q,.01,8)));
    else{
     const s=target.scale.toArray().sort((a,b)=>Math.abs(b-evaluated.scale)-Math.abs(a-evaluated.scale))[0];
     patch.scale=round(clamp(s,.05,4));
    }
    interactive.transform(kind,index,patch,v);
   });
   overlay.addEventListener('pointermove',snap,true);
  }
  function snap(e){
   tool.setTranslationSnap(e.shiftKey?.1:null);
   tool.setRotationSnap(e.shiftKey?Math.PI/12:null);
   tool.setScaleSnap(e.shiftKey?.1:null);
  }
  function suspend(){
   live=false;changed=null;dirty=false;inspectMode=false;
   cancelAnimationFrame(drawId);drawId=0;
   if(tool){tool.detach();tool.enabled=false;}
   if(orbit)orbit.enabled=false;
   renderer.resetState();
  }
  function dispose(){
   closed=true;cancelAnimationFrame(drawId);
   overlay.removeEventListener('pointermove',snap,true);
   tool?.dispose();orbit?.dispose();guide?.dispose();
   main.shadow?.dispose();
   for(const m of loaded.values())freeModel(m);
   for(const g of store.values())g.dispose();
   for(const v of paint.values())v.dispose();
   for(const m of labels)if(m){m.tex.dispose();m.mat.dispose();}
   scene.clear();renderer.dispose();
  }
  configure();
  return {begin,beginActor,endActor,part,finish,hit,setMode,fly,dispose,suspend,active:()=>live,ready:()=>ready,
   orbit:()=>inspectMode,dragging:()=>!!tool?.dragging,
   stats:()=>({draws:renderer.info.render.calls,faces:renderer.info.render.triangles,geometries:renderer.info.memory.geometries,textures:renderer.info.memory.textures,materials:paint.size,shadows:canShadow,points:renderer.info.render.points})};
 }
 return {attach,model,remember,release};
})();
