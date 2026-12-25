'use strict';
// The live editor receives a completed local clip. Blender and its private
// render directory are never opened by output, assistant or network code.
const shotDesk=(()=>{
 const cp=structuredClone;
 const pi=Math.PI, sin=Math.sin, cos=Math.cos, rad=x=>x*pi/180;
 const clamp=(n,lo,hi)=>Math.min(hi,Math.max(lo,n));
 const scene=id=>state.studio?.scenes?.find(s=>s.id===id);
 const currentTarget=()=>state.room==='design'&&sceneDesk.scene()?sceneDesk.scene():current();
 const inUse=()=>!!(state.streaming||state.studio?.recording?.active||state.replay);
 const frameCount=v=>v.fps*v.seconds;
 const friendly=e=>e?.message||String(e);
 const words={
  forms:{box:'Box',sphere:'Sphere',tube:'Cylinder',ring:'Ring',gem:'Gem',cone:'Cone',plane:'Plane',text:'Text'},
  subjects:{rig3d:'3D character',rig2d:'2D character',orbit:'Orbit',objects:'Objects',type:'3D title',simulation:'Physics'},
  motion:{wave:'Wave',idle:'Breathe',walk:'Walk',bow:'Bow',jump:'Jump',spin:'Turn',still:'Still'},
  camera:{locked:'Locked',arc:'Orbit',push:'Push in',tilt:'Tilt down'},
  quality:{preview:'Quick · Eevee',high:'Fine · Eevee',cpu:'CPU · Cycles',film:'Film · Cycles'},
  lighting:{studio:'Studio',daybreak:'Dawn',moon:'Moonlight',noir:'Low key'},
  bones:{head:'Head',chest:'Chest',root:'Body',antenna:'Antenna','upper.L':'Left upper arm','lower.L':'Left forearm','hand.L':'Left hand','upper.R':'Right upper arm','lower.R':'Right forearm','hand.R':'Right hand','thigh.L':'Left thigh','shin.L':'Left shin','foot.L':'Left foot','thigh.R':'Right thigh','shin.R':'Right shin','foot.R':'Right foot'},
  presets:{rig3d:'Kite',rig2d:'Paper Kite',orbit:'Orrery',type:'Studio title',simulation:'Gravity',objects:'Sculpture'}
 };
 const paths={
  play:'M7 4v16l13-8z',next:'m7 5 8 7-8 7M18 5v14',prev:'m17 5-8 7 8 7M6 5v14',library:'M4 6h7l2 2h8v12H4zM4 6V4h6l2 2',folder:'M3 18V5h7l2 3h8v3M3 19l3-8h16l-3 8z',diamond:'m12 3 9 9-9 9-9-9z',film:'M3 6h18v12H3zM7 6v12m10-12v12M3 12h4m10 0h4',
  box:'M3 7l9-5 9 5v10l-9 5-9-5zM3 7l9 5 9-5m-9 5v10',rig:'M9 5a3 3 0 1 1 6 0a3 3 0 1 1-6 0M3 9l9 2 9-2m-9 2v4m-6 6 6-6 6 6',refresh:'M4 9a8 8 0 1 1 1 9M4 4v5h5',save:'M12 3v12m-5-5 5 5 5-5M4 16v5h16v-5',edit:'m4 15 12-12 5 5L9 20l-6 1zM13 6l5 5',return:'M20 12H4l7-7m-7 7 7 7',close:'M5 5l14 14M5 19 19 5',stop:'M6 6h12v12H6z',audio:'M4 10v4m4-8v12m4-14v16m4-12v8m4-6v4',
 };
 function base(subject='rig3d'){
  const v={subject,name:words.presets[subject],camera:'locked',light:'studio',lens:54,
   color:'#48b8b1',accent:'#ffb566',backdrop:'#242b39',fps:24,seconds:3,width:960,
   quality:'preview',transparent:true,motion:'wave',objects:[],keys:[],face:[],reach:[],track:[],sequence:[]};
  if(subject==='objects'){v.objects=[form('gem',0)];v.objects[0].size=[1.9,1.9,1.9];v.objects[0].spin=[0,0,1];v.objects[0].metal=.86;}
  if(subject==='orbit'){v.camera='arc';v.light='moon';v.motion='spin';}
  if(subject==='type'){v.title='STUDIO';v.motion='spin';v.color='#e3ba83';v.backdrop='#161d2b';v.transparent=false;}
  if(subject==='simulation'){v.transparent=false;v.restitution=.592;v.gravity=9.81;}
  return v;
 }
 function form(shape,index=0){
  const item={shape,position:[0,0,shape==='plane'?0:1.36],rotation:[shape==='ring'?90:0,0,0],size:[1,1,1],spin:[0,0,0],color:['#47afa8','#ffb566','#faecd8','#859fdf'][index%4],metal:.22,roughness:.32,bevel:.065};
  if(shape==='text'){item.text='TYPE';item.size=[2.8,1,.6];}
  return item;
 }
 // Key interpolation for the immediate blocking view. Full spline evaluation
 // and the final solve happen in the editable Blender action.
 function sample(list,key,f,otherwise=0){
  const all=(list||[]).filter(k=>k[key]!=null).sort((a,b)=>a.frame-b.frame);
  if(!all.length)return otherwise;
  if(f<=all[0].frame)return all[0][key];
  for(let i=1;i<all.length;i++){
   const l=all[i-1],r=all[i];if(r.frame<f)continue;
   if(r.frame===f)return r[key];
   let t=(f-l.frame)/(r.frame-l.frame);
   if(l.curve==='hold')t=0;
   else if(l.curve!=='linear')t=t*t*(3-2*t);
   return l[key]+(r[key]-l[key])*t;
  }
  return all.at(-1)[key];
 }
 // The viewport uses small shared meshes, no external libraries, no textures,
 // no frame allocations on an idle panel and no GPU context after closing.
 function viewport(canvas,overlay,interactive=null){
  let kit=null,space=false;
  const gl=canvas.getContext('webgl2',{alpha:true,antialias:true,premultipliedAlpha:true,powerPreference:'low-power',preserveDrawingBuffer:false});
  const ctx=overlay.getContext('2d');
  const zero=[0,0,0],white='#fdf1dc',teal='#d1f8ee',ink='#142332';
  const add=(a,b)=>a.map((v,i)=>v+b[i]);
  const sub=(a,b)=>a.map((v,i)=>v-b[i]);
  const dot=(a,b)=>a[0]*b[0]+a[1]*b[1]+a[2]*b[2];
  const cross=([a,b,c],[x,y,z])=>[b*z-c*y,c*x-a*z,a*y-b*x];
  const norm=p=>{const d=Math.hypot(...p)||1;return p.map(q=>q/d);};
  const mul=(a,v)=>a.map(n=>n*v);
  const within=(a,t)=>[a[0]*cos(t)+a[2]*sin(t),a[1],a[2]*cos(t)-a[0]*sin(t)];
  function rotate([x,y,z],[a,b,c]){
   const Y=y*cos(a)-z*sin(a),Z=z*cos(a)+y*sin(a),X=x*cos(b)+Z*sin(b);
   return [X*cos(c)-Y*sin(c),X*sin(c)+Y*cos(c),Z*cos(b)-x*sin(b)];
  }
  function matrix(rot,twist){
   const tr=p=>within(rotate(p,rot),twist);
   return [...tr([1,0,0]),...tr([0,1,0]),...tr([0,0,1])];
  }
  const colorCache=new Map();
  function rgb(h){
   if(!colorCache.has(h)){
    if(colorCache.size>128)colorCache.clear();
    colorCache.set(h,[1,3,5].map(n=>parseInt(h.slice(n,n+2),16)/255));
   }
   return colorCache.get(h);
  }
  let shader,geom={},uniform={},gpu=false;
  function mesh(data){
   const vao=gl.createVertexArray(),buffer=gl.createBuffer();
   gl.bindVertexArray(vao);gl.bindBuffer(gl.ARRAY_BUFFER,buffer);
   gl.bufferData(gl.ARRAY_BUFFER,new Float32Array(data),gl.STATIC_DRAW);
   for(let i=0;i<2;i++){gl.enableVertexAttribArray(i);gl.vertexAttribPointer(i,3,gl.FLOAT,false,24,i*12);}
   return {vao,buffer,count:data.length/6};
  }
  function surface(u,v,f,flat=false){
   const out=[];
   function tri(a,b,c){
    const n=flat?norm(cross(sub(b,a).slice(0,3),sub(c,a).slice(0,3))):null;
    for(const t of [a,b,c])out.push(t[0],t[1],t[2],...(n||t.slice(3)));
   }
   for(let x=0;x<u;x++)for(let y=0;y<v;y++){
    const a=f(x/u,y/v),b=f((x+1)/u,y/v),c=f((x+1)/u,(y+1)/v),d=f(x/u,(y+1)/v);
    tri(a,b,c);tri(a,c,d);
   }
   return out;
  }
  function init(){
   if(!gl)return;
   const vertex='#version 300 es\n'+
   'layout(location=0) in vec3 p;layout(location=1) in vec3 normal;uniform mat3 rot;uniform vec3 pos,size,eye,right,up,front;uniform float focal,flatView;out vec3 n,view;void main(){'+
   'vec3 w=pos+rot*(size*p);n=normalize(rot*(normal/size));view=eye-w;vec3 q=w-eye;float z=dot(q,front);float scale=mix(focal,2./5.80,flatView);'+
   'gl_Position=vec4(dot(q,right)*scale,dot(q,up)*scale*16./9.,mix(z-.29,z/50.,flatView),mix(z,1.,flatView));}';
   const frag='#version 300 es\nprecision highp float;in vec3 n,view;uniform vec3 base,shade,warm;uniform float flatView,metal,rough,power;out vec4 pixel;void main(){'+
   'vec3 N=normalize(n);vec3 V=normalize(view);N=dot(N,V)<0.?-N:N;vec3 L=normalize(vec3(-.5,-.62,.7));vec3 R=reflect(-V,N);'+
   'float rim=pow(1.-max(dot(N,V),0.),3.);float key=max(0.,dot(N,L));float spec=pow(max(0.,dot(N,normalize(L+V))),mix(122.,7.,rough));'+
   'vec3 b=base*base;vec3 soft=b*(.16+.63*key*shade+.31*max(0.,dot(N,normalize(vec3(1.,-.5,.5))))*warm);'+
   'float refl=.06+smoothstep(-.25,.02,R.z)*.92-smoothstep(.21,.5,R.z)*.7;vec3 surface=mix(soft,b*(refl+.2),metal);'+
   'vec3 highlights=spec*mix(vec3(.63),vec3(1.),metal)+rim*.2*warm+smoothstep(.85,1.,dot(N,normalize(vec3(.9,.62,.93))))*.54*warm;'+
   'pixel=vec4(mix(sqrt(max((surface+highlights)*power,vec3(0.))),base,flatView),1.);}';
   shader=gl.createProgram();
   for(const [type,source] of [[gl.VERTEX_SHADER,vertex],[gl.FRAGMENT_SHADER,frag]]){
    const part=gl.createShader(type);
    gl.shaderSource(part,source);gl.compileShader(part);
    if(!gl.getShaderParameter(part,gl.COMPILE_STATUS))throw Error('Projection shader unavailable.');
    gl.attachShader(shader,part);gl.deleteShader(part);
   }
   gl.linkProgram(shader);
   if(!gl.getProgramParameter(shader,gl.LINK_STATUS))throw Error('Projection unavailable.');
   gl.useProgram(shader);
   for(const k of ['pos','rot','size','eye','right','up','front','focal','flatView','base','shade','warm','metal','rough','power'])uniform[k]=gl.getUniformLocation(shader,k);
   const orb=(u,v)=>{u=u*2*pi;v=(v-.5)*pi;const n=[cos(v)*cos(u),cos(v)*sin(u),sin(v)];return [...mul(n,.5),...n];};
   geom.sphere=mesh(surface(28,16,orb));
   geom.gem=mesh(surface(7,4,orb,true));
   geom.ring=mesh(surface(64,10,(u,v)=>{u*=2*pi;v*=2*pi;const r=.459+.041*cos(v);return [r*cos(u),r*sin(u),.041*sin(v),cos(u)*cos(v),sin(u)*cos(v),sin(v)];}));
   for(const k of ['box','soft']){
    let data=[];
    for(let face=0;face<6;face++){
     data.push(...surface(8,8,(u,v)=>{
      const p=face<2?[0,u-.5,v-.5]:face<4?[u-.5,0,v-.5]:[u-.5,v-.5,0];
      p[face>>1]=face%2?.5:-.5;
      const r=k==='soft'?.27:.085;
      const core=p.map(x=>clamp(x,-.5+r,.5-r)),normal=norm(sub(p,core));
      return [...add(core,mul(normal,r)),...normal];
     }));
    }
    geom[k]=mesh(data);
   }
   for(const k of ['tube','cone']){
    const top=k==='tube'?.5:.01;
    const p=[[0,-.5,0,-1],[.5,-.5,0,-1],[.5,-.5,1,.5-top],[top,.5,1,.5-top],[top,.5,0,1],[0,.5,0,1]];
    geom[k]=mesh(surface(32,5,(u,v)=>{u*=2*pi;const [r,z,q,n]=p[Math.round(v*5)];return [r*cos(u),r*sin(u),z,q*cos(u),q*sin(u),n];}));
   }
   gl.enable(gl.DEPTH_TEST);gl.depthFunc(gl.LEQUAL);
   gpu=true;
  }
  try{init();}catch{gpu=false;}
  canvas.onwebglcontextlost=e=>{e.preventDefault();gpu=false;};
  canvas.onwebglcontextrestored=()=>{try{init();}catch{gpu=false;}};
  function dispose(){
   kit?.dispose();kit=null;
   if(!gl)return;
   for(const item of Object.values(geom)){
    gl.deleteBuffer(item.buffer);gl.deleteVertexArray(item.vao);
   }
   if(shader)gl.deleteProgram(shader);
   gl.getExtension('WEBGL_lose_context')?.loseContext();
  }
  const hits=[],joints=[];
  let w,h,scale,eye,right,up,front,focal,flat,center;
  function project(p){
   const q=sub(p,eye),z=dot(q,front);
   const unit=(flat?w/5.8:w*focal/Math.max(.1,z)*.5);
   return {x:w*.5+dot(q,right)*unit,y:h*.5-dot(q,up)*unit,size:unit,z};
  }
  function object(shape,pos,size,tint,rot=zero,metal=.18,rough=.37,twist=0){
   if(space)return kit.part(shape,pos,size,tint,rot,metal,rough,twist);
   if(!gpu){
    const {x,y,size:unit}=project(pos);
    ctx.fillStyle=tint;
    ctx.beginPath();
    if(shape==='sphere'||shape==='ring'){
     ctx.ellipse(x,y,size[0]*unit*.5,size[2]*unit*.5,0,0,2*pi);
    }else ctx.roundRect(x-size[0]*unit*.5,y-size[2]*unit*.5,size[0]*unit,size[2]*unit,4);
    ctx.fill();return;
   }
   gl.uniform3fv(uniform.pos,pos);gl.uniform3fv(uniform.size,size);gl.uniform3fv(uniform.base,rgb(tint));
   gl.uniformMatrix3fv(uniform.rot,false,matrix(rot,twist));
   gl.uniform1f(uniform.metal,metal);gl.uniform1f(uniform.rough,rough);
   const mesh=geom[shape]||geom.box;
   gl.bindVertexArray(mesh.vao);gl.drawArrays(gl.TRIANGLES,0,mesh.count);
  }
  function caption(text,pos,width,sz,color,tilt=0){
   const {x,y,size}=project(pos);
   ctx.save();ctx.translate(x,y);ctx.rotate(tilt);
   ctx.textAlign='center';ctx.textBaseline='middle';
   ctx.font='600 '+Math.max(5,Math.round(size*sz))+'px Segoe UI, sans-serif';
   ctx.fillStyle='#0006';ctx.fillText(text,0,3*scale,size*width);
   ctx.fillStyle=color;ctx.fillText(text,0,0,size*width);ctx.restore();
  }

  function actor(v,f,t,selected,pose){
   const q=2*pi*t,breath=sin(q),C=v.color,A=v.accent,M=pose?'still':v.motion;
   const dark='#263543';
   const amp=x=>x*x*(3-2*x),lift=M==='jump'?Math.max(0,1-Math.pow((t-.5)*3.1,2)):0;
   const wave=M==='wave'?amp(clamp(Math.min(t,1-t)*5,0,1)):0;
   const angle=(bone,otherwise)=>-rad(sample((v.keys||[]).filter(k=>k.bone===bone&&(k.axis||'z')==='z'),'angle',f,otherwise));
   const torso=angle('chest',pose?pose[5]:M==='still'?0:M==='wave'?5*wave:M==='bow'&&flat?-11*(1-cos(q)):2.4*breath);
   const head=torso+angle('head',pose?pose[7]:M==='still'?0:M==='wave'?-11*wave+3*breath:4.7*sin(q+.5));
   const spin=pose?rad(flat?-pose[4]:pose[3]):M==='spin'?q:0;
   const delta=pose?pose.slice(0,3):zero,hasKey=(bone,axis='z')=>v.keys.some(k=>k.bone===bone&&(k.axis||'z')===axis);
   const other=(bone,axis,otherwise)=>rad(sample(v.keys.filter(k=>k.bone===bone&&k.axis===axis),'angle',f,otherwise));
   const tilt=other('head','x',pose?pose[8]:0),yaw=other('head','y',pose?pose[9]:0);
   const pitch=other('chest','x',pose?pose[6]:M==='bow'&&!flat?13*(1-cos(q)):0);
   const hips=[0,0,.78+.378*lift+(M==='still'?0:.016*(1-cos(q)))];
   const global=p=>add(delta,flat?add([0,0,1.39],within(sub(p,[0,0,1.39]),-spin)):rotate(p,[0,0,spin]));
   const pivot=(p,loc,a)=>add(p,rotate(within(loc,a),[pitch,0,0]));
   function bone(name,a,b){
    const start=project(global(a)),end=project(global(b));
    joints.push({name,start,end});
   }
   let isHead=false;
   function part(shape,p,size,color,rot=0,m=.14){
    object(shape,global(p),size,color,[isHead?pitch+tilt:0,rot,(flat?0:spin)+(isHead?yaw:0)],m,.3,flat?-spin:0);
   }
   function globe(p,r,c){const d=r*2;part('sphere',p,[d,d,d],c);}
   const center=p=>pivot(hips,p,torso),neck=center([0,0,.79]);
   const skull=p=>add(neck,rotate(within(p,head),[pitch+tilt,0,yaw]));
   bone('root',[0,0,.13],hips);bone('chest',hips,neck);bone('head',neck,skull([0,0,.69]));
   part('sphere',hips,[.62,.444,.288],dark);
   part('soft',center([0,0,.4]),[.718,.505,.692],C,torso);
   part('box',center([0,-.248,.407]),[.439,.07,.36],white,torso);
   part('sphere',center([0,-.285,.41]),[.19,.036,.19],ink);
   part('sphere',center([0,-.302,.41]),[.135,.025,.135],A);
   part('box',center([0,-.012,.113]),[.56,.426,.07],A,torso);
   part('sphere',neck,[.38,.37,.29],dark);
   isHead=true;
   part('soft',skull([0,0,.433]),[1.025,.708,.764],white,head);
   part('box',skull([0,-.273,.424]),[.941,.109,.61],C,head);
   part('soft',skull([0,-.302,.43]),[.895,.202,.552],ink,head,.48);
   part('box',skull([0,-.13,.075]),[.45,.314,.083],A,head);
   const ant=skull([0,0,.69]);
   const antAngle=head+angle('antenna',pose?pose[10]:M==='still'?0:-9*breath);
   bone('antenna',ant,pivot(ant,[0,0,.33],antAngle));
   part('tube',pivot(ant,[0,0,.158],antAngle),[.05,.05,.32],dark,antAngle);
   globe(pivot(ant,[0,0,.33],antAngle),.075,A);
   const blink=sample(v.face,'blink',f,Math.max(0,1-Math.min(Math.abs(t-.33),Math.abs(t-.84))*26));
   const mouth=sample(v.face,'open',f,0),round=sample(v.face,'round',f,0);
   const smile=sample(v.face,'smile',f,v.smile??.75);
   if(!smile||mouth>.28)part('sphere',skull([0,-.41,.31]),[.193-round*.081,.036,.046+.1*mouth],A,head);
   else for(let lip=-5;lip<=5;lip++){
    const ratio=lip/5;
    part('sphere',skull([ratio*.083,-.41,.302+ratio*ratio*smile*.037]),[.039,.02,.037-.018*ratio*ratio],A,head);
   }
   for(const [i,side] of ['L','R'].entries()){
    const x=i===0?1:-1;
    isHead=true;
    part('sphere',skull([.507*x,-.016,.443]),[.204,.388,.406],A,head);
    part('sphere',skull([.589*x,-.041,.444]),[.09,.25,.238],C,head);
    part('sphere',skull([.18*x,-.409,.486]),[.132,.038,.188*(1-.91*blink)],teal,head);
    part('sphere',skull([.18*x,-.427,.486]),[.056,.018,.108*(1-.93*blink)],ink,head);
    for(let j=0;j<3;j++)part('box',skull([(.284+.034*j)*x,-.406,.342]),[.017,.012,.063],'#637481',head);
    isHead=false;
    const shoulder=center([.378*x,0,.565]);
    const a=torso+angle('upper.'+side,x*(M==='jump'?98*lift:M==='wave'?(i===0?67*wave:4*breath):M==='walk'?18*sin(2*q):0));
    const b=a+angle('lower.'+side,x*(M==='jump'?30*lift:M==='wave'?(i===0?(63+24*sin(3*q))*wave:11):M==='walk'?8:0));
    const hand=b+angle('hand.'+side,i===0?16*wave*sin(q*3):0);
    let elbow=pivot(shoulder,[.192*x,0,-.335],a),wrist=pivot(elbow,[.134*x,0,-.3],b);
    if(pose){
     const j=11+i*7;
     const solvedArm=point=>center([pose[point],pose[point+1],pose[point+2]-.78]);
     const rawJoint=solvedArm(j),rawEnd=solvedArm(j+3);
     if(!hasKey('upper.'+side))elbow=rawJoint;
     if(!hasKey('lower.'+side)&&!hasKey('upper.'+side))wrist=rawEnd;
     else wrist=pivot(elbow,[.134*x,0,-.3],b);
    }
    const reach=(v.reach||[]).filter(k=>k.side===side);
    if(reach.length){
     const tx=sample(reach,'x',f),tz=sample(reach,'z',f),mix=sample(reach,'mix',f,1);
     const dx=tx-shoulder[0],dz=tz-shoulder[2],theta=Math.atan2(dz,dx);
     const d=clamp(Math.hypot(dx,dz),.061,.7135);
     const beta=Math.acos(clamp((.386*.386+d*d-.329*.329)/(2*.386*d),-1,1));
     const projected=[shoulder[0]+.386*cos(theta-x*beta),0,shoulder[2]+.386*sin(theta-x*beta)];
     const goal=[shoulder[0]+d*cos(theta),0,shoulder[2]+d*sin(theta)];
     elbow=add(mul(elbow,1-mix),mul(projected,mix));wrist=add(mul(wrist,1-mix),mul(goal,mix));
    }
    function limb(name,start,end,width,color){
     bone(name,start,end);
     const d=sub(global(end),global(start));
     object('tube',mul(add(global(start),global(end)),.5),[width,width,Math.max(.05,Math.hypot(...d)-.073)],color,[0,Math.atan2(Math.hypot(d[0],d[1]),d[2]),Math.atan2(d[1],d[0])]);
    }
    limb('upper.'+side,shoulder,elbow,.222,C);limb('lower.'+side,elbow,wrist,.222,white);
    globe(shoulder,.138,A);globe(elbow,.098,dark);globe(wrist,.104,A);
    const paw=pose&&!hasKey('hand.'+side)?add(wrist,mul(norm(sub(wrist,elbow)),.101)):pivot(wrist,[.04*x,0,-.095],hand);
    bone('hand.'+side,wrist,paw);
    part('sphere',paw,[.218,.203,.254],C);
    const thigh=angle('thigh.'+side,x*(M==='jump'?27*lift:M==='walk'?-21*sin(q*2):0));
    const tibia=thigh+angle('shin.'+side,x*(M==='jump'?-39*lift:M==='walk'?Math.max(0,26*sin(q*2)):0));
    const hip=add(hips,[.184*x,0,0]),j=25+i*6;
    const knee=pose&&!hasKey('thigh.'+side)?pose.slice(j,j+3):add(hip,within([.031*x,0,-.30],thigh));
    const ankle=pose&&!hasKey('thigh.'+side)&&!hasKey('shin.'+side)?pose.slice(j+3,j+6):add(knee,within([.021*x,0,-.295],tibia));
    limb('thigh.'+side,hip,knee,.244,white);limb('shin.'+side,knee,ankle,.232,C);globe(knee,.099,dark);
    const foot=add(ankle,[.012*x,-.057,-.055]);bone('foot.'+side,ankle,add(foot,[.04*x,-.1,-.066]));
    part('soft',foot,[.311,.433,.226],white);part('box',add(foot,[0,0,-.087]),[.322,.444,.083],A);
   }
   if(selected)for(const j of joints){
    const picking=j.name===selected;
    ctx.strokeStyle=picking?'#ffbc61':'#f8fbffbf';
    ctx.shadowBlur=1.8*scale;ctx.shadowColor='#000b';
    ctx.lineWidth=(picking?2.7:1.4)*scale;
    ctx.beginPath();ctx.moveTo(j.start.x,j.start.y);ctx.lineTo(j.end.x,j.end.y);ctx.stroke();
    ctx.fillStyle=picking?'#ffbc61':'#e6effa';
    ctx.beginPath();ctx.arc(j.end.x,j.end.y,(picking?4:2.6)*scale,0,2*pi);ctx.fill();
    ctx.shadowBlur=0;
   }
  }
  function draw(v,f,selection={}){
   const t=(f-1)/Math.max(1,frameCount(v)-1),c=selection.width?selection:canvas.getBoundingClientRect();
   scale=selection.width?1:Math.min(window.devicePixelRatio||1,2);
   w=Math.max(1,Math.round(c.width*scale));h=Math.max(1,Math.round(c.height*scale));
   if(canvas.width!==w||canvas.height!==h){
    canvas.width=overlay.width=w;canvas.height=overlay.height=h;
   }
   ctx.clearRect(0,0,w,h);hits.length=joints.length=0;
   if(c.width<=0||c.height<=0)return;
   flat=v.subject==='rig2d';
   center=v.target||[0,0,1.36];
   const az=rad(v.yaw||0)+(v.camera==='arc'?(t-.5)*.92:0);
   const e=(flat?0:.096)+(v.camera==='tilt'?.29*(1-t):0);
   focal=2*v.lens/36;
   const distance=focal*2.975*(v.camera==='push'?1.2-.215*t:1);
   eye=add(center,mul([sin(az)*cos(e),-cos(az)*cos(e),sin(e)],distance));
   let target=center;
   if(v.track?.length)target=center.map((q,i)=>sample(v.track.map(x=>({frame:x.frame,v:x.target[i]})),'v',f,q));
   front=norm(sub(target,eye));right=norm(cross(front,[0,0,1]));up=cross(right,front);
   const useKit=!!(gpu&&(v.objects?.length||v.actors?.length||v.subject==='objects'));
   if(!useKit&&space){kit.suspend();gl.useProgram(shader);gl.enable(gl.DEPTH_TEST);gl.depthFunc(gl.LEQUAL);}
   space=useKit;
   if(space){
    if(!kit)kit=stage3D.attach(canvas,overlay,gl,interactive);
    kit.begin(v,f,selection,{eye,front,focal,w,h,flat});
   }else if(gpu){
    gl.viewport(0,0,w,h);gl.clearColor(0,0,0,0);gl.clear(gl.COLOR_BUFFER_BIT|gl.DEPTH_BUFFER_BIT);
    for(const [k,p] of Object.entries({eye,front,right,up}))gl.uniform3fv(uniform[k],p);
    gl.uniform1f(uniform.focal,focal);gl.uniform1f(uniform.flatView,flat?1:0);
    const [a,b,p]={studio:['#fff5ec','#def2ff',1],moon:['#9fcaff','#c39bea',.79],daybreak:['#ffc290','#fff4db',1.1],noir:['#efeaff','#526fb0',.76]}[v.light];
    gl.uniform3fv(uniform.shade,rgb(a));gl.uniform3fv(uniform.warm,rgb(b));
    gl.uniform1f(uniform.power,p*(v.intensity??1)*Math.pow(2,v.exposure??0));
   }
   const o=[0,0,1.4],q=2*pi*t;
   if(v.subject==='orbit'){
    object('sphere',o,[1.088,1.088,1.088],v.color);
    for(let i=0;i<3;i++){
     const r=.76+.202*i,rot=[pi*.28+i*.35,i*.74,pi*i/3+(v.motion==='still'?0:q*(i%2===0?1:-1))];
     object('ring',o,[2*r,2*r,2*r],i===1?white:v.accent,rot,.8);
     object('sphere',add(o,rotate([r,0,0],rot)),Array(3).fill(.192+.036*i),i===2?v.color:v.accent);
    }
    if(v.title)caption(v.title,[0,-1.34,.408],3.52,.28,white);
   }else if(v.subject==='type'){
    caption(v.title||'STUDIO',[0,0,1.42],4.38,.79,v.color);
    object('box',[0,.015,.968],[Math.min(4,Math.max(1,v.title?.length||1)*.48)*(v.motion==='still'?1:clamp(t/.31,.03,1)),.036,.036],v.accent);
   }else if(v.subject==='simulation'){
    object('box',[0,0,-.076],[4.15,1.54,.152],ink);
    const seconds=t*v.seconds;
    for(let j=0;j<15;j++){
     const y=1.05+Math.floor(j/5)*.556,r=.18,gravity=v.gravity??9.81;
     let time=seconds,h0=y-r,elapsed=Math.sqrt(2*h0/gravity);
     let z=h0-.5*gravity*time*time;
     if(time>elapsed){
      time-=elapsed;let dur=elapsed*(v.restitution??.592);
      for(let k=0;k<18&&time>2*dur;k++){time-=2*dur;dur*=v.restitution??.592;}
      z=Math.max(0,gravity*time*(dur-time*.5));
     }
     const shift=Math.min(1,Math.max(0,(seconds-elapsed)*2));
     const p=[(j%5-2)*.65+shift*sin(j)*.12,(Math.floor(j/5)-1)*shift*.4,Math.max(.015,z)+r];
     object(j%2?'box':'sphere',p,Array(3).fill(.33),[v.color,v.accent,white][j%3],[.12*sin(j),.2*cos(j)+seconds,.1]);
    }
   }else if(v.subject!=='objects')actor(v,f,t,selection.actor>=0?null:selection.bone,selection.pose);
   if(space){
    for(const [i,performer] of (v.actors||[]).entries()){
     kit.beginActor(i,performer);
     const wasFlat=flat;flat=performer.subject==='rig2d';
     actor({...v,...performer,keys:performer.keys||[],reach:performer.reach||[],face:performer.face||[],motion:performer.motion||'still'},f,t,null,selection.others?.[i]);
     flat=wasFlat;kit.endActor();
    }
    kit.finish(v,t);return;
   }
   for(const [i,entry] of (v.objects||[]).entries()){
    const item={...form(entry.shape,i),...entry};
    const {position,size,rotation,shape,metal,roughness}=item;
    const rot=rotation.map((x,k)=>rad(x)+2*pi*t*item.spin[k]);
    if(shape==='text')caption(item.text||'TYPE',position,size[0],size[2],item.color,rot[1]);
    else object(shape,position,size,item.color,rot,metal,roughness);
    const loc=project(position);
    const rect={...loc,rx:Math.max(8*scale,loc.size*size[0]*.5),ry:Math.max(8*scale,loc.size*size[2]*.5),i};
    hits.push(rect);
    if(i===selection.form){
     ctx.strokeStyle='#62aaff';ctx.lineWidth=1.25*scale;ctx.setLineDash([5*scale,3*scale]);
     ctx.strokeRect(loc.x-rect.rx,loc.y-rect.ry,2*rect.rx,2*rect.ry);
     ctx.setLineDash([]);ctx.fillStyle='#ffffff';ctx.fillRect(loc.x-3*scale,loc.y-3*scale,6*scale,6*scale);
    }
   }
  }
  function hit(x,y){
   if(space){
    const item=kit.hit(x,y);
    if(item?.navigation)return {navigation:true};
    if(item)return {picked:item};
   }
   x*=scale;y*=scale;
   const point=[...hits].sort((a,b)=>a.z-b.z).find(r=>Math.abs(r.x-x)<=r.rx&&Math.abs(r.y-y)<=r.ry);
   const joint=[...joints].sort((a,b)=>Math.hypot(x-a.end.x,y-a.end.y)-Math.hypot(x-b.end.x,y-b.end.y))[0];
   return {object:point?{index:point.i,unit:point.size/scale}:null,
    joint:joint&&Math.hypot(joint.end.x-x,joint.end.y-y)<17*scale?{name:joint.name,start:[joint.start.x/scale,joint.start.y/scale]}:null};
  }
  return {draw,dispose,hit,ready:()=>!!gpu&&!gl.isContextLost()&&(!space||kit.ready()),three:()=>space?kit:null};
 }

 const call=(action,args={})=>native?native('studio_shot',{action,args}):Promise.reject(Error('Open Animation in the Windows app.'));
 const canon=p=>String(p||'').replaceAll('\\','/').toLowerCase();
 const match=(row,i)=>!!i?.source?.settings?.local_file&&canon(i.source.settings.local_file)===canon(row?.file);
 const sceneStamp=()=>({doc:projectDesk.summary()?.id,generation:typeof studioCopilot==='undefined'?0:studioCopilot.context().generation});
 const itemById=(sid,id)=>scene(sid)?.items?.find(i=>i.id===id);
 const protect=()=>inUse()||state.studio?.studio?.status?.virtual_cam?.active;
 const readyLabel=(job)=>job.type==='download'?'Blender is ready.':job.recipe.name+' is ready in Animation.';
 const many=(item)=>state.studio.scenes.some(s=>s.items.some(i=>i.id!==item.id&&i.source.id===item.source.id));
 let caps={},recent=[],running=null,active=null,desk=null,inserting=false,remember=null,startLock=false;
 function summary(){
  return {running:running?.id||caps.running||null,recent:[running,...recent].filter((r,i,list)=>r&&list.findIndex(e=>e?.id===r.id)===i)
   .filter(r=>r.type!=='download').slice(0,8).map(r=>({id:r.id,name:r.recipe?.name||r.name,subject:r.recipe?.subject||r.subject,state:r.state,
    progress:r.state==='ready'?100:Math.min(99,Math.floor(100*(r.frame||0)/(r.frames||1)))}))};
 }
 async function sync(){
  if(!native){caps={};recent=[];return;}
  caps=await call('capabilities');
  recent=await call('library');
  if(caps.running&&!running){
   const r=await call('status',{id:caps.running});
   if(!running&&r.state==='running')follow(r,null);
  }
 }
 function placement(s,item=null,point=null){
  if(!s||!scene(s.id))throw Error('Choose the destination scene again.');
  if(item&&(!itemById(s.id,item.id)||item.source.kind!=='media'))throw Error('Select an existing animation layer.');
  if(item&&studioActions.locked(item))throw Error('Unlock the animation layer first.');
  return {sid:s.id,name:s.name,item:item?.id,source:item?.source?.id,oldFile:item?.source?.settings?.local_file,point,
   stamp:sceneStamp(),startedLive:!!protect(),selection:sceneDesk.selected()?.[0]?.id};
 }
 function placementCheck(dst,shared=false){
  if(!dst)return 'Choose a destination scene.';
  if(dst.startedLive||protect())return 'An output is active. Review the take before adding it.';
  const stamp=sceneStamp();
  if(projectDesk.loading()||stamp.generation!==dst.stamp.generation||(dst.stamp.doc&&dst.stamp.doc!==stamp.doc))return 'The project changed during rendering.';
  if(!scene(dst.sid))return 'The original scene is no longer available.';
  if(sceneDesk.busy())return 'Finish moving the current layer first.';
  if(dst.item){
   const prior=itemById(dst.sid,dst.item);
   if(prior?.source?.id!==dst.source||canon(prior.source.settings?.local_file)!==canon(dst.oldFile))return 'The original layer has changed.';
   if(studioActions.locked(prior))return 'Unlock the animation layer first.';
   if(!shared&&many(prior))return 'This layer is shared. Review where to use the new version.';
  }
  return '';
 }
 async function addToScene(job,dst,shared=false){
  if(inserting)throw Error('A layer is being added.');
  const reason=placementCheck(dst,shared);if(reason)throw Error(reason);
  dst.check?.();
  if(job.state!=='ready'||!job.file)throw Error('Finish rendering before adding the animation.');
  const s=scene(dst.sid),item=itemById(dst.sid,dst.item);
  const settings={local_file:job.file,is_local_file:true,looping:true,restart_on_activate:true};
  const view=state.room==='design'&&sceneDesk.scene()?.id===dst.sid;
  let placed;
  inserting=true;
  try{
   if(item){
    await api('tool',{tool:'obs_update_source_settings',arguments:{scene:s.id,source:item.source.id,settings_patch:settings,refresh_browser:false}});
    await fullRefresh();
    placed=itemById(s.id,item.id);
    if(!match(job,placed))throw Error('Could not verify the updated source.');
   }else{
    const name=workspaceUI.distinct(job.recipe.name);
    await tool('obs_add_source',{scene_id:s.id,name,kind:'media',settings});
    placed=scene(s.id)?.items.find(i=>i.source.name===name&&match(job,i));
    if(!placed)throw Error('Could not verify the new layer. Check the scene before retrying.');
    const target=scene(s.id),pt=dst.point;
    try{
     await roomTools.position({...placed.source,item:placed},target,pt?t=>{
      const [w,h]=roomTools.frame(),center=state.studio.studio.status.scene_items?.[placed.id]?.alignment===0;
      t.bounds=[w*.45,h*.45];t.bounds_type='scale_inner';t.scale=[1,1];
      t.pos=t.bounds.map((n,i)=>[pt.x,pt.y][i]-(center?0:n/2));
     }:'fit');
    }catch{toast('The layer is in the scene. Check its placement.');}
    placed=itemById(s.id,placed.id)||placed;
    if(view)sceneDesk.added(target,placed);
   }
   if(view&&state.room==='design'&&sceneDesk.scene()?.id===s.id&&!sceneDesk.busy()){
    await sceneDesk.reconcile();
    if(sceneDesk.selected()?.[0]?.id===dst.selection){
     const target=sceneDesk.scene()?.items.find(i=>i.id===placed.id);
     if(target)sceneDesk.choose(target);
    }
   }
   projectDesk.touch();
   return placed;
  }finally{inserting=false;}
 }
 async function done(job,dst){
  let note,placed;
  if(job.state==='ready'){
   note=readyLabel(job);
   if(dst)try{
    placed=await addToScene(job,dst);
    note=(dst.item?'Updated ':'Added ')+job.recipe.name+' in '+dst.name+'.';
   }catch(e){note+=' '+friendly(e);}
  }else note=job.issue||'The animation stopped. Check the shot before retrying.';
  active=job;
  if(remember?.submitted===job.id&&job.state==='ready'&&job.type==='render')remember={id:job.id,sid:dst?.sid,item:placed?.id};
  try{await sync();}catch{}
  if(desk)desk.complete(job,placed,note);
  toast(note);
 }
 function follow(job,dst){
  running=job;caps.running=job.id;
  let failures=0;
  async function read(){
   if(running?.id!==job.id)return;
   try{
    const row=await call('status',{id:job.id});
    if(running?.id!==job.id)return;
    if(row.state==='running'){running=row;failures=0;desk?.progress(row);}
    else{running=null;caps.running=null;await done(row,dst);return;}
   }catch(e){
    if(++failures>5){running=null;caps.running=null;desk?.progress(null);toast('Check the animation library for this render.');return;}
   }
   setTimeout(read,desk?520:1250);
  }
  desk?.progress(job);setTimeout(read,440);
 }
 async function submit(op,args,dst){
  if(startLock||running)throw Error('Finish or cancel the current animation first.');
  startLock=true;
  try{
   const ack=await call(op,args);
   remember={submitted:ack.id};
   follow(ack,dst);
   return ack;
  }finally{startLock=false;}
 }
 const apiFields='name subject title motion color accent backdrop transparent seconds fps width lens camera light quality objects actors keys sequence face track reach yaw smile intensity exposure shutter aperture restitution gravity target blur exr depth'.split(' ');
 function normalize(value){
  let v={...base(value.subject),...cp(value)};
  v.objects=v.objects.map((entry,i)=>({...form(entry.shape,i),...(entry.shape==='mesh'?{color:'#ffffff'}:{}),...entry,shape:entry.shape==='cylinder'?'tube':entry.shape}));
  if(v.actors?.length)v.actors=v.actors.map((a,i)=>setEditor.performer(v,i,a));
  return v;
 }
 function validDraft(v,run){
  const rgb=h=>typeof h==='string'&&/^#[0-9a-f]{6}$/i.test(h);
  const finite=(x,a,b)=>Number.isFinite(x)&&x>=a&&x<=b;
  const error=()=>{throw Error('Use the supported shapes and animation controls.');};
  if(!Object.hasOwn(words.subjects,v.subject)||!Object.hasOwn(words.motion,v.motion)||!Object.hasOwn(words.camera,v.camera)||!Object.hasOwn(words.lighting,v.light))error();
  if(![v.color,v.accent,v.backdrop].every(rgb)||!Number.isInteger(v.seconds)||!finite(v.seconds,1,15)||![12,24,25,30].includes(v.fps)||![640,960,1280,1920,2560,3840].includes(v.width)||!['preview','high'].includes(v.quality)||v.width*v.width*9/16*frameCount(v)>1300000000||!finite(v.lens,24,100))error();
  if(typeof v.transparent!=='boolean'||typeof v.name!=='string'||!v.name.trim()||v.name.length>60||v.title!==undefined&&(typeof v.title!=='string'||v.title.length>48))error();
  if(!Array.isArray(v.sequence)||v.sequence.length>48)error();
  if(v.actors!==undefined&&(!Array.isArray(v.actors)||v.actors.length>8))error();
  if(!Array.isArray(v.objects)||v.objects.length>48||!Array.isArray(v.keys)||v.keys.length>128)error();
  for(const k of v.keys){
   if(!k||!Object.hasOwn(words.bones,k.bone)||!Number.isInteger(k.frame)||!finite(k.frame,1,frameCount(v))||!finite(k.angle,-180,180)||!['x','y','z'].includes(k.axis||'z')||!['smooth','hold','linear'].includes(k.curve||'smooth'))error();
  }
  for(const entry of v.objects){
   const approved=entry?.shape==='mesh'&&typeof run?.check==='function'&&run.approvedModels instanceof Set&&
     typeof entry.asset==='string'&&/^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i.test(entry.asset)&&run.approvedModels.has(entry.asset);
    if(!entry||(!approved&&!Object.hasOwn(words.forms,entry.shape))||entry.color!==undefined&&!rgb(entry.color))error();
   for(const key of ['position','size','spin','rotation']){
    const v=entry[key];
    if(v!==undefined&&(!Array.isArray(v)||v.length!==3||!v.every(t=>finite(t,key==='size'?.01:-360,360))))error();
   }
  }
 }
 async function action(a,s,run){
  const allowed=new Set(['op','tool','scene','layer','id',...apiFields]);
  if(Object.keys(a).some(k=>!allowed.has(k)))throw Error('Open Animation to review advanced render settings.');
  const {op,id,layer}=a;
  if(!['draft','render','revise','cancel','status','add'].includes(op))throw Error('Choose a supported animation action.');
  const step=(label,detail)=>run.steps.push({label,detail});
  const check=()=>{
   if(run.check?.()===false)throw Error('The connection or review changed. Choose this shot again.');
  };
  check();
  if(op==='status'){
   if(!id&&!running&&!recent.length)await sync();
   const key=id||running?.id||recent[0]?.id;
   if(!key)return 'The animation library is empty.';
   const row=await call('status',{id:key});
   if(row.type!=='render')throw Error('Check Blender setup in Animation.');
   const desc=row.state==='running'?row.stage+(row.frame?' · '+row.frame+' of '+row.frames:''):row.state;
   step('Animation status',row.recipe.name+' · '+desc);
   return row.recipe.name+' is '+desc.toLowerCase()+'.'+(row.issue?' '+row.issue:'');
  }
  if(op==='cancel'){
   if(!id||running?.type!=='render'||running?.id!==id)throw Error('Choose the running animation to stop.');
   await call('cancel',{id});step('Cancel render',running?.recipe?.name||'Animation');
   return 'I requested cancellation. The existing scene stays intact.';
  }
  const prior=['revise','add'].includes(op)?await call('status',{id}):null;
  check();
  if(prior&&(prior.type!=='render'||prior.state!=='ready'||prior.artist))throw Error('Choose a completed Studio animation. Artist files need a local review.');
  const item=layer?itemById(s.id,layer):null;
  if(layer&&(!item||!prior||!match(prior,item)))throw Error('Choose the matching animation layer in '+s.name+'.');
  if(op==='add'){
   if(Object.keys(a).some(k=>apiFields.includes(k)))throw Error('Revise this animation before adding it.');
   const placed=await addToScene(prior,placement(s,item));
   run.ref=studioActions.target(s,placed);
   step('Animation layer',prior.recipe.name+' · '+s.name);
   return 'Added '+prior.recipe.name+' to '+s.name+'.';
  }
  const edits=Object.fromEntries(apiFields.filter(k=>Object.hasOwn(a,k)).map(k=>[k,cp(a[k])]));
  const priorRecipe=prior?.recipe;
  if(priorRecipe?.exr||['film','cpu'].includes(priorRecipe?.quality)||prior?.voice||prior?.stems?.length)throw Error('Review the voice or render passes in Animation first.');
  const draft=normalize({...((!edits.subject||edits.subject===priorRecipe?.subject)?priorRecipe:{}),...edits});
  validDraft(draft,run);
  await call('validate',{recipe:draft});
  check();
  if(op==='draft'){
   await open(s,null,{draft,check});step('Open Animation',draft.name);
   return 'The motion draft is ready to adjust.';
  }
  const ack=await submit('render',{recipe:draft,prior:prior?.id},{...placement(s,item),check});
  step('Queued animation',ack.recipe.name+' · '+s.name);
  return 'Rendering '+ack.recipe.name+' in the background. '+(protect()?'Review the result in Animation before adding it to the scene.':'I’ll '+(item?'update its layer':'add it')+' in '+s.name+' when rendering finishes.');
 }
 async function prompt(raw,ctx){
  if(typeof motionSequence!=='undefined'&&motionSequence.prompt){
   const directed=await motionSequence.prompt(raw,ctx);if(directed)return directed;
  }
  const original=raw.trim();
  const q=original.toLowerCase().replace(/[.!?]+$/,'');
  if(/^(?:open |show )?(?:the )?(?:animation|motion studio|blender)(?: editor| panel)?$/.test(q))return studioCopilot.execute([{tool:'open',name:'blender'}],ctx);
  if(/^(?:how is (?:the |my )?(?:render|animation) going|(?:render|animation) status)$/.test(q))return studioCopilot.execute([{tool:'shot',op:'status'}],ctx);
  if(/^(?:stop|cancel) (?:the |my )?(?:animation|blender render)$/.test(q)&&running?.type==='render')return studioCopilot.execute([{tool:'shot',op:'cancel',id:running.id}],ctx);
  const simple=q.match(/^(add|create|make|render|preview|draft) (?:a |an )?(?:new )?(?:(waving|walking|jumping|spinning) )?(3d|2d|blender) (character|robot|sphere|box|cube|ring|gem|cone|cylinder|orbit|animation)(?: (?:to|in) (?:this |the )?scene)?$/);
  if(!simple)return null;
  const [,verb,motion,dimension,what]=simple;
  const op=['preview','draft'].includes(verb)?'draft':'render';
  const a={tool:'shot',op,subject:dimension==='2d'?'rig2d':'rig3d'};
  const shape=({cube:'box',cylinder:'tube'})[what]||what;
  if(what==='orbit')a.subject='orbit';
  else if(Object.hasOwn(words.forms,shape)){
   if(dimension==='2d'||motion&&motion!=='spinning')return null;
   const object=form(shape);object.size=[1.85,1.85,1.85];object.spin=[0,0,motion?1:0];
   a.name=words.forms[shape];a.subject='objects';a.objects=[object];
  }
  if(motion)a.motion=({waving:'wave',walking:'walk',jumping:'jump',spinning:'spin'})[motion];
  return studioCopilot.execute([a],ctx);
 }

 function open(s=currentTarget(),item=null,options={}){
  if(panels.mode)throw Error('Open Animation in the main window.');
  if(!s?.id||!scene(s.id))s=currentTarget();
  if(!s)throw Error('Choose a scene first.');
  if(item&&!item.source)item=s.items.find(i=>i.source.id===item.id)||null;
  if(item?.source?.kind!=='media')item=null;
  const {action:buttonFor,icon,field,flag,select,number}=roomTools;
  const el=(cls,tag='div',txt)=>node(tag,cls,txt);
  const label=(text,cls='')=>el(cls,'span',text);
  const btn=(text,hint,k,fn,cls='')=>buttonFor(text,hint,paths[k]||k,fn,cls);
  const pick=(text,choices,val,fn)=>select(text,Array.isArray(choices)?choices:Object.entries(choices),val,fn);
  function row(...items){const r=el('shot-row');r.append(...items);return r;}
  const note=(text)=>el('shot-note','p',text);
  const pane=el('shot');pane.id='motionDesk';
  const top=el('shot-top'),body=el('shot-body'),stage=el('shot-stage'),frame=el('shot-frame'),canvas=el('shot-canvas','canvas'),marks=el('shot-marks','canvas');
  const controls=el('shot-controls'),slider=el('shot-time','input'),keyrail=el('shot-keys'),readout=el('shot-clock','output');
  const right=el('shot-controls-side'),nav=el('shot-tabs'),optionsPane=el('shot-fields');
  const bottom=el('shot-bottom'),primary=el('shot-primary'),message=el('shot-message'),modeLabel=el('shot-mode'),format=el('shot-format');
  const bodyLeft=el('shot-left'),detail=el('shot-detail'),strip=el('shot-strip');
  const library=el('shot-library'),banner=el('shot-status');
  let draft=normalize(options.draft||base()),frameNo=1,raf=0,playing=false,synced=false,formIndex=0;
  let tab='design',bone='head',axis='z',curve='smooth',poseTrack='bones',rigSide='L',face='open',sequencer=null;
  let history=[],forward=[],skipUndo=false,lastTime=0,lastEdit='';
  let origin=item,host=s.id,point=options.at??null,prior=null,latest=null,voice='',reuseVoice=false,audible=false;
  let cut=options.cut?cp(options.cut):null,stand=null;
  let destination=cut?'timeline':item?'replace':'add',external=null,actor=null,showFile=false,poster=null,comparing=false,video=null,lastState='';
  let libMode=false,scrollDepth=0,pending=null,closed=false,gl,previewDirty=false,currentBusy=false,guide=false;
  let cursor=null,clockAt=0,epoch=0,tracker=null;
  let poseKey='',poseTimer=0,table=null;
  const stems=new Map();
  const actorTracks=()=>draft.actors?.flatMap(a=>stems.has(a.id)?[{actor:a.id,...stems.get(a.id)}]:[])||[];
  function restoreAudio(job){
   stems.clear();
   for(const a of job.stems||[])stems.set(a.actor,{reuse:true,audible:!!a.audible,offset:a.offset||0,gainDb:a.gainDb||0});
  }
  let actorNo=-1,actorKey='',actorTable=[],castTimer=0,editingObject=true,toolbox=null;
  let sets=null;
  const lead=()=>['rig2d','rig3d'].includes(draft.subject);
  const selectedCharacter=(v=draft)=>v.actors?.[actorNo]||v;
  const readPerformance=()=>actorNo>=0&&draft.actors?.[actorNo]?setEditor.extract(draft,actorNo):draft;
  const perform=(fn,k='',rebuild=false)=>{
   if(actorNo<0||!draft.actors?.[actorNo])return mutate(fn,k,rebuild);
   const value=readPerformance();fn(value);
   const next=setEditor.replace(draft,actorNo,value);
   mutate(v=>Object.assign(v,next),k?'actor:'+actorNo+':'+k:'',rebuild);
  };
  function selectActor(i){
   if(i>=0&&!draft.actors?.[i])return;
   pause();actorNo=i;editingObject=false;formIndex=0;guide=false;poseTrack='bones';
   if(showFile)sketch();tab='design';fields();draw();sequencer?.selectActor();toolbox?.paint();
  }
  function selectObject(i){
   if(!draft.objects[i])return;
   pause();editingObject=true;formIndex=i;tab='design';guide=false;
   fields();draw();toolbox?.paint();sequencer?.selectActor();
  }
  const selectionTarget=()=>editingObject&&draft.objects?.[formIndex]?{list:'objects',index:formIndex}:
   !editingObject&&actorNo>=0&&draft.actors?.[actorNo]?{list:'actors',index:actorNo}:null;
  function editPlacement(list,index,k,value,refresh=false){
   const target=draft[list][index];
   if(!target)return;
   const prop=['position','rotation','size','scale'].includes(k);
   if(prop&&playing)pause();
   if(prop&&target.poses?.length){
    const poses=placementScore.change(target,maxFrames(),{op:'set',frame:frameNo,value:{[k]:value}});
    mutate(v=>{v[list][index].poses=poses;},list+':'+index+':'+frameNo+':'+k,refresh);return;
   }
   mutate(v=>{v[list][index][k]=value;},list+':'+index+':'+k,refresh);
  }
  function castPoses(){
   const rows=draft.actors;
   const key=rows?.length?JSON.stringify([draft.fps,draft.seconds,rows.map(x=>[x.subject,x.sequence])]):'';
   if(key===actorKey)return;
   actorKey=key;clearTimeout(castTimer);actorTable=[];
   if(!key)return;
   castTimer=setTimeout(async()=>{
    try{
     const data=await call('actor_poses',{recipe:draft});
     if(!alive()||key!==actorKey||!Array.isArray(data))return;
     actorTable=data.map(table=>table.map(row=>row.map(n=>n*.0001)));draw();
    }catch(e){if(alive()&&key===actorKey)info(friendly(e),true);}
   },12);
  }
  const cache=new Map();
  function resolvePoses(){
   castPoses();
   const active=draft.sequence?.length&&lead()&&!external;
   const body={subject:draft.subject,fps:draft.fps,seconds:draft.seconds,sequence:draft.sequence};
   const key=active?JSON.stringify(body):'';
   if(key===poseKey)return;
   clearTimeout(poseTimer);poseKey=key;
   if(!key){table=null;return;}
   table=null;
   if(cache.has(key)){table=cache.get(key);return;}
   poseTimer=setTimeout(async()=>{
    try{
     const rows=await call('poses',{recipe:body});
     if(!alive()||key!==poseKey||!Array.isArray(rows))return;
     table=rows.map(row=>row.map(n=>n*.0001));
     if(cache.size>5)cache.delete(cache.keys().next().value);
     cache.set(key,table);draw();
    }catch(e){if(alive()&&key===poseKey){table=null;info(friendly(e),true);}}
   },12);
  }
  const alive=()=>!closed&&pane.isConnected;
  const canRig=()=>lead()||!!draft.actors?.[actorNo];
  if(!lead()&&draft.actors?.length){actorNo=0;editingObject=false;}
  const maxFrames=()=>frameCount(draft);
  const frameCap=()=>Math.min(15,Math.floor(1300000000/(draft.width*draft.width*9/16*draft.fps)));
  const aspectLabel=()=>draft.width+' × '+draft.width*9/16+'  ·  '+draft.fps+' fps';
  const launch=btn('Library','Animation library','library',()=>libMode?edit():viewLibrary(),'shot-lib');
  const title=el('shot-title','input');title.maxLength=60;title.setAttribute('aria-label','Animation name');title.spellcheck=false;
  const undo=btn('','Undo animation edit','undo',()=>revert(true));
  const redo=btn('','Redo animation edit','redo',()=>revert(false));
  const quick=btn('New','Start a new animation','add',()=>fresh('rig3d'));
  const play=btn('','Play motion sketch','play',()=>toggle());
  const stepBack=btn('','Previous frame','prev',()=>seek(frameNo-1)),stepOn=btn('','Next frame','next',()=>seek(frameNo+1));
  const glyphs=btn('','Show skeleton','rig',()=>{guide=!guide;draw();});
  const fit=btn('','Reset camera angle','fit',()=>mutate(v=>{delete v.yaw;v.lens=54;v.camera='locked';v.track=[];delete v.target;},'camera',true));
  const modelControl=btn('Model','Open a trusted Blender model','box',chooseArtist);
  modelControl.hidden=true;
  const buildCommand=btn('Build','Build a scene or add a model','M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 17h6m-3-3v6',e=>toolbox.openMenu(e),'shot-build');
  top.append(launch,quick,buildCommand,modelControl,title,undo,redo);
  title.value=draft.name;
  title.oninput=()=>{if(title.value.trim())mutate(v=>v.name=title.value.trim(),'name');};
  title.onblur=()=>title.value=draft.name;
  slider.setAttribute('aria-label','Animation frame');slider.type='range';slider.min='1';slider.step='1';
  slider.oninput=()=>seek(slider.valueAsNumber);
  slider.onchange=()=>{if(tab==='motion')fields();};
  marks.setAttribute('aria-label','Motion sketch. Drag to turn the camera or move a selected object.');marks.tabIndex=0;
  canvas.setAttribute('aria-hidden','true');
  frame.append(canvas,marks);stage.append(frame);
  const controlRow=row(stepBack,play,stepOn,readout,glyphs,fit);
  controls.append(controlRow,strip);strip.append(slider,keyrail);
  bodyLeft.append(stage,controls,detail);
  body.append(bodyLeft,right);right.append(nav,optionsPane);bottom.append(message,primary);
  message.setAttribute('aria-live','polite');
  banner.setAttribute('role','status');banner.hidden=true;
  library.hidden=true;top.append(bottom);pane.append(top,banner,body,library);
  const workspace=animationDesk.mount({pane,top,right,close,scene:host,cut:options.cut,item:()=>origin?.id,title:()=>draft.name,
   suspend:()=>{sets?.suspend();pause();toolbox?.closeScan();video?.pause();sequencer?.checkpoint();},
   restore:()=>{if(sets?.active()){sets.restore();return;}if(!libMode){sequencer?.refresh?.();draw();}},
   transport:()=>{if(sets?.active()){sets.toggle();return;}if(video&&showFile){if(video.paused)video.play().catch(toast);else video.pause();}else toggle();}});
  if(!pane.isConnected)return;
  gl=viewport(canvas,marks,{
   refresh:draw,pause,error:e=>info(friendly(e),true),
   transform(kind,index,patch,original){
    const list=kind==='actor'?'actors':'objects';
    if(JSON.stringify(draft[list]?.[index])!==JSON.stringify(original)){draw();return;}
    const item=draft[list][index];
    if(item.poses?.length){
     const poses=placementScore.change(item,maxFrames(),{op:'set',frame:frameNo,value:patch});
     mutate(v=>{v[list][index].poses=poses;},'',true);
    }else mutate(v=>Object.assign(v[list][index],patch),'',true);
   }
  });
  toolbox=setEditor.tools({pane,stage,frame:()=>frameNo,editPlacement,read:()=>draft,mutate,draw,create:form,choose:selectActor,object:selectObject,
   open:()=>workspace.showTools(),pause,info,
   install(v){
    pause();toolbox?.fly(false);epoch++;
    const scene=normalize(v);
    tab='design';guide=false;frameNo=1;
    mutate(d=>{
     for(const k of Object.keys(d))delete d[k];Object.assign(d,scene);
     actorNo=scene.actors?.length?0:-1;formIndex=0;editingObject=actorNo<0;
     stems.clear();voice='';reuseVoice=audible=false;
    },'',true);
    if(actorNo>=0)selectActor(actorNo);
    workspace.showTools();info('');
   },
   active:()=>workspace.active()&&!sets?.active()&&!showFile&&!libMode&&!external&&!actor,
   current:()=>({actorNo,formIndex,editingObject,tab,playing}),three:()=>gl.three(),
   refresh:()=>{fields();draw();footer();},closeInspect:()=>guide=false});
  if(native&&typeof editableSet!=='undefined'&&typeof sceneKit!=='undefined')sets=editableSet.attach({
   pane,three:sceneKit,
   active:()=>workspace.active(),info,pause:()=>{pause();video?.pause();toolbox?.closeScan();sequencer?.checkpoint();},
   draw:()=>{fields();draw();sequencer?.refresh?.();},
   ...projectDesk.editableSetAccess()
  });
  const observer=new ResizeObserver(()=>draw());observer.observe(frame);
  if(typeof motionSequence!=='undefined'&&motionSequence.attach){
   sequencer=motionSequence.attach({
    host:bodyLeft,pane,target:selectionTarget,mutateFull:mutate,openPlacement:()=>{tab='design';workspace.showTools();fields();draw();},enabled:()=>workspace.active()&&!sets?.active()&&!showFile&&!libMode&&!external,read:readPerformance,full:()=>draft,actorNo:()=>actorNo,selectActor,mutate:perform,seek,pause,toggle,getFrame:()=>frameNo,draw,fields,info,revert,play:()=>playing,
    openTrack:(name,row)=>{
     editingObject=false;
     workspace.showTools();tab='motion';poseTrack=({keys:'bones',face:'face',reach:'reach',track:'target'})[name]||'bones';
     if(row?.bone){bone=row.bone;axis=row.axis||'z';curve=row.curve||'smooth';}
     if(name==='reach'&&row?.side)rigSide=row.side;
     if(name==='face'&&row)face=Object.keys(row).find(k=>k!=='frame')||'smile';
     fields();draw();
    },
    openTab:t=>{workspace.showTools();tab=t;fields();draw();},source:()=>({scene:host,layer:origin?.id,prior:prior?.id}),artist:()=>!!actor
   });
   pane.classList.add('sequenced');
  }
  const deskHandle={complete,progress,set:toolbox,sets};
  desk=deskHandle;
  function close(){
   if(stand)stand.aborted=true;
   sets?.dispose();clearTimeout(castTimer);toolbox?.dispose();
   closed=true;clearTimeout(dismissNote);clearTimeout(poseTimer);cache.clear();pause();sequencer?.close?.();gl?.dispose();observer?.disconnect();stopMedia();tracker?.disconnect();
   if(desk===deskHandle)desk=null;
  }
  let dismissNote;
  function info(text,error=false){
   clearTimeout(dismissNote);
   if(text&&!error)dismissNote=setTimeout(()=>{banner.hidden=true;},3150);
   banner.hidden=!text;banner.textContent=text;banner.classList.toggle('bad',error);
  }
  function lockName(){
   title.value=draft.name;title.disabled=!!external||libMode;
   undo.disabled=!history.length||!!external||libMode;
   redo.disabled=!forward.length||!!external||libMode;
  }
  function snapshot(){return {draft:cp(draft),frame:frameNo,formIndex,actorNo,editingObject,voice,reuseVoice,audible,stems:cp([...stems])};}
  function record(k=''){
   const now=performance.now();
   if(!k||lastEdit!==k||now-lastTime>440){history.push(snapshot());if(history.length>50)history.shift();}
   lastTime=now;lastEdit=k;forward=[];
  }
  function revert(back){
   if(external||libMode)return;
   const source=back?history:forward;
   if(!source.length)return;
   pause();
   (back?forward:history).push(snapshot());
   const r=source.pop();
   draft=r.draft;frameNo=r.frame;formIndex=r.formIndex;actorNo=r.actorNo??-1;editingObject=r.editingObject??true;voice=r.voice||'';reuseVoice=!!r.reuseVoice;audible=!!r.audible;lastEdit='';
   stems.clear();for(const [id,data] of r.stems||[])stems.set(id,data);
   dirty();resolvePoses();lockName();fields();draw();footer();sequencer?.refresh?.();sequencer?.changed();
  }
  function dirty(){
   if(showFile)sketch();
   if(!!latest)previewDirty=true;
   info('');
   undo.disabled=!history.length;redo.disabled=!forward.length;
  }
  function mutate(fn,k='',rebuild=false){
   if(external||libMode)return;
   if(!skipUndo)record(k);
   fn(draft);
   if(!draft.actors?.[actorNo])actorNo=lead()||!draft.actors?.length?-1:0;
   frameNo=clamp(frameNo,1,maxFrames());
   dirty();resolvePoses();draw();
   sequencer?.refresh?.();sequencer?.changed();
   if(rebuild){fields();footer();lockName();}
  }
  function reset(v){
   sequencer?.reset();
   draft=normalize(v);frameNo=1;formIndex=0;actorNo=lead()||!draft.actors?.length?-1:0;editingObject=actorNo===-1;
   history=[];forward=[];lastEdit='';
   tab='design';guide=false;poseTrack='bones';bone='head';axis='z';
   pause();resolvePoses();lockName();sequencer?.refresh?.();
  }
  function fresh(type){
   toolbox?.closeScan();epoch++;edit();sketch();prior=latest=external=origin=actor=null;
   cut=null;stems.clear();voice='';reuseVoice=audible=false;destination='add';point=options.at??null;
   reset(base(type));info('');render();
  }
  function getPoseKeys(){
   if(poseTrack==='face')return selectedCharacter().face.filter(k=>k[face]!==undefined);
   if(poseTrack==='reach')return selectedCharacter().reach.filter(k=>k.side===rigSide);
   if(poseTrack==='target')return draft.track;
   return selectedCharacter().keys.filter(k=>k.bone===bone&&(k.axis||'z')===axis);
  }
  function ticks(){
   if(sequencer?.railVisible?.()){keyrail.replaceChildren();return;}
   const points=tab==='motion'?getPoseKeys():[...draft.keys,...draft.face,...draft.reach,...draft.track];
   const ordered=[...new Set(points.map(k=>k.frame))].sort((a,b)=>a-b);
   keyrail.replaceChildren();
   for(const n of ordered){
    if(n>maxFrames())continue;
    const mark=btn('','Go to keyframe '+n,'diamond',()=>{seek(n);fields();});
    mark.style.left=(n-1)*100/(maxFrames()-1)+'%';mark.dataset.frame=n;
    keyrail.append(mark);
   }
  }
  function clock(){
   sequencer?.clock?.(frameNo);
   slider.max=maxFrames();slider.value=frameNo;
   const t=(frameNo-1)/draft.fps,m=Math.floor(t);
   const fill=n=>String(n).padStart(2,'0');
   readout.textContent=fill(m)+'s '+fill((frameNo-1)%draft.fps)+'f';
   readout.title='Frame '+frameNo+' of '+maxFrames();
   for(const key of keyrail.children)key.classList.toggle('at',Number(key.dataset.frame)===frameNo);
   format.textContent=aspectLabel();
  }
  function draw(){
   if(sets?.active()||!alive()||libMode||showFile||!workspace.active())return;
   const transparent=draft.transparent;
   frame.classList.toggle('alpha',transparent);
   frame.style.setProperty('--shot-bg',draft.backdrop);
   const objects=tab==='design'&&(draft.subject==='objects'||draft.objects.length>0);
   const skeleton=lead()&&actorNo<0&&(guide||tab==='motion'&&['bones','reach'].includes(poseTrack));
   glyphs.hidden=!lead()||actorNo>=0;
   glyphs.setAttribute('aria-pressed',String(skeleton));glyphs.title=skeleton?'Hide skeleton':'Show skeleton';
   gl.draw(draft,frameNo,{pose:table?.[frameNo-1],others:actorTable.map(rows=>rows[frameNo-1]),
    form:objects&&editingObject?formIndex:-1,actor:!editingObject?actorNo:-1,editable:tab==='design'&&!playing&&!skeleton,bone:skeleton?bone:null});
   toolbox?.paint();
   clock();
  }
  function seek(f){
   pause();frameNo=clamp(Math.round(f),1,maxFrames());draw();updatePlacementFields();
  }
  function updatePlacementFields(){
   if(tab!=='design'||libMode||showFile||playing||!workspace.active())return;
   const t=selectionTarget(),v=t&&draft[t.list]?.[t.index];
   if(!v?.poses?.length)return;
   const at=placementScore.sample(v,frameNo);
   for(const container of optionsPane.querySelectorAll('.shot-vector[data-pose]')){
    const values=at[container.dataset.pose];if(!values)continue;
    container.querySelectorAll('input').forEach((input,i)=>{
     if(document.activeElement!==input)input.value=String(+values[i].toFixed(3));
    });
   }
   const scale=optionsPane.querySelector('input[aria-label="Scale"]');
   if(scale&&at.scale&&scale!==document.activeElement){
    scale.value=at.scale;const out=scale.parentElement?.querySelector('output');if(out)out.value=String(+at.scale.toFixed(3));
   }
  }
  function pause(){
   const was=playing;playing=false;cancelAnimationFrame(raf);play.replaceChildren(icon(paths.play));
   play.title='Play motion sketch';play.setAttribute('aria-label',play.title);
   if(was&&gl?.three()){draw();updatePlacementFields();}
  }
  function toggle(){
   if(showFile||libMode||external)return;
   if(playing){pause();if(tab==='motion')fields();return;}
   play.replaceChildren(icon('pause'));play.title='Pause motion sketch';play.setAttribute('aria-label',play.title);
   playing=true;clockAt=performance.now()-(frameNo-1)*1000/draft.fps;
   function step(t){
    if(!playing||!alive()||!workspace.active())return;
    const f=1+(Math.max(0,Math.floor((t-clockAt)*draft.fps/1000))%maxFrames());
    if(f!==frameNo){frameNo=f;draw();}
    raf=requestAnimationFrame(step);
   }
   raf=requestAnimationFrame(step);
  }
  function stopMedia(){
   if(video){video.pause();video.removeAttribute('src');video.load();video.remove();video=null;}
   if(poster){poster.remove();poster=null;}
   comparing=false;
  }
  function sketch(){
   stopMedia();showFile=false;buildCommand.disabled=false;canvas.hidden=marks.hidden=controls.hidden=false;
   frame.classList.remove('file-preview');
   modeLabel.textContent='Motion sketch';
   sequencer?.refresh?.();if(alive())draw();
  }
  async function showFinished(job){
   if(!job||!alive())return;
   pause();stopMedia();showFile=true;buildCommand.disabled=true;toolbox?.paint();sequencer?.refresh?.();
   canvas.hidden=marks.hidden=controls.hidden=true;frame.classList.add('file-preview');
   frame.classList.toggle('alpha',!!job.recipe.transparent);
   modeLabel.textContent='Rendered take';format.textContent=job.info?.engine==='CYCLES'?'Cycles · CPU':'Blender · Eevee';
   const pic=el('shot-poster','img');pic.alt='Rendered frame of '+job.recipe.name;
   poster=pic;frame.append(pic);
   try{pic.src=await call('poster',{id:job.id});}catch{pic.alt='Open the rendered take in its folder.';}
   if(!alive()||poster!==pic)return;
   if(!job.recipe.transparent&&job.file&&native){
    try{
     await native('studio_preview_media',{path:job.file});
     if(!alive()||poster!==pic)return;
     const player=el('shot-player','video');video=player;
     player.controls=true;player.playsInline=true;player.loop=true;player.preload='metadata';player.poster=pic.src;
     player.src=window.__TAURI__.core.convertFileSrc(job.file);
     player.onerror=()=>{player.remove();if(video===player)video=null;};
     player.onloadedmetadata=()=>{if(video===player)pic.hidden=true;};
     frame.append(player);
    }catch{}
   }
  }
  function pointer(e){
   const r=marks.getBoundingClientRect();return [e.clientX-r.x,e.clientY-r.y];
  }
  function keyAngle(v,value,f=frameNo){
   v.keys=v.keys.filter(k=>!(k.frame===f&&k.bone===bone&&(k.axis||'z')===axis));
   v.keys.push({frame:f,bone,axis,curve,angle:Math.round(clamp(value,-180,180))});
  }
  marks.onpointerdown=e=>{
   if(e.button!==0||external)return;
   pause();const [x,y]=pointer(e),hit=gl.hit(x,y);
   if(hit.navigation)return;
   if(hit.picked&&tab==='design'){
    hit.picked.kind==='actor'?selectActor(hit.picked.index):selectObject(hit.picked.index);
    workspace.showTools();return;
   }
   const onJoint=lead()&&actorNo<0&&(guide||tab==='motion')?hit.joint:null;
   const onItem=tab==='design'?hit.object:null;
   marks.setPointerCapture(e.pointerId);
   if(onJoint){bone=onJoint.name;axis='z';poseTrack='bones';tab='motion';guide=true;}
   if(onItem)formIndex=onItem.index;
   cursor={pointer:e.pointerId,x,y,joint:onJoint,object:onItem,saved:cp(draft)};
   if(onJoint||onItem){fields();draw();}
  };
  marks.onpointermove=e=>{
   if(!cursor||cursor.pointer!==e.pointerId)return;
   const [x,y]=pointer(e),dx=x-cursor.x,dy=y-cursor.y;
   if(Math.hypot(dx,dy)<3&&!cursor.moved)return;
   if(!cursor.moved){record();cursor.moved=true;dirty();}
   const {joint,object,saved}=cursor;
   if(joint){
    const [px,py]=joint.start;
    const angle=(Math.atan2(cursor.y-py,cursor.x-px)-Math.atan2(y-py,x-px))*180/pi;
    const val=sample(saved.keys.filter(k=>k.bone===bone&&(k.axis||'z')===axis),'angle',frameNo,0);
    keyAngle(draft,((val+angle+540)%360)-180);
   }else if(object){
    const p=saved.objects[object.index].position;
    draft.objects[object.index].position=[clamp(p[0]+dx/object.unit,-10,10),p[1],clamp(p[2]-dy/object.unit,-10,10)].map(v=>Math.round(v*100)/100);
   }else{
    draft.yaw=Math.round(clamp((saved.yaw||0)+dx*.4,-180,180));
   }
   draw();
  };
  function liftPointer(e){
   if(cursor?.pointer!==e.pointerId)return;
   const moved=cursor.moved;
   if(e.type==='pointercancel'&&moved){draft=cursor.saved;history.pop();}
   cursor=null;
   if(moved){fields();draw();footer();sequencer?.refresh?.();sequencer?.changed();}
  }
  marks.onpointerup=marks.onpointercancel=marks.onlostpointercapture=liftPointer;
  pane.addEventListener('keydown',e=>{
   if(sets?.active())return;
   if(e.target.matches('input,select,textarea,video,[contenteditable=true]'))return;
   const k=e.key.toLowerCase(),mod=e.metaKey||e.ctrlKey;
   if(mod&&(k==='z'||k==='y')){e.preventDefault();e.stopPropagation();revert(k==='z'&&!e.shiftKey);}
   else if(!showFile&&!libMode&&e.target===marks){
    if(k===' '){e.preventDefault();e.stopPropagation();toggle();}
    if(k==='arrowright'||k==='arrowleft'){
     e.preventDefault();e.stopPropagation();seek(frameNo+(k==='arrowright'?1:-1)*(e.shiftKey?10:1));
     if(tab==='motion')fields();
    }
   }
  });

  function infoGroup(name,...fields){
   const group=el('shot-group');
   if(name)group.append(el('','h3',name));
   group.append(...fields);return group;
  }
  function chooser(label,key,choices,rebuild=false){
   return field(label,pick(label,choices,draft[key],v=>mutate(r=>r[key]=v,'',rebuild)));
  }
  function range(labelText,value,lo,hi,step,fn,suffix=''){
   const valueNow=el('shot-value','output',String(value)+suffix);
   const control=el('shot-range','input');
   control.setAttribute('aria-label',labelText);control.type='range';control.min=lo;control.max=hi;control.step=step;control.value=value;
   control.oninput=()=>{valueNow.value=String(control.valueAsNumber)+suffix;fn(control.valueAsNumber);};
   const root=el('shot-adjust','label');root.append(label(labelText),control,valueNow);return root;
  }
  function setting(name,k,initial,lo,hi,step=1,unit=''){
   return range(name,draft[k]??initial,lo,hi,step,x=>mutate(v=>v[k]=x,k),unit);
  }
  function switches(title,key,rebuild=false){
   return field(title,flag(draft[key],b=>mutate(v=>v[key]=b,'',rebuild)));
  }
  function editor(name,value,max,fn){
   const v=el('','input');v.type='text';v.maxLength=max;v.value=value||'';v.placeholder=name;
   v.oninput=()=>fn(v.value);return field(name,v);
  }
  function swatch(name,value,fn){
   const picker=el('','input'),show=label(value.slice(1).toUpperCase(),'shot-value');
   picker.type='color';picker.value=value;picker.setAttribute('aria-label',name);
   picker.oninput=()=>{show.textContent=picker.value.slice(1).toUpperCase();fn(picker.value);};
   const group=el('shot-swatch','label');group.append(picker,label(name),show);return group;
  }
  function palette(name,key){
   return swatch(name,draft[key],val=>mutate(v=>v[key]=val,key));
  }
  function vector(name,value,lo,hi,step,change){
   const bar=el('shot-vector');bar.append(label(name));
   const key=({Position:'position',Angle:'rotation',Size:'size'})[name];if(key)bar.dataset.pose=key;
   value.forEach((x,k)=>{
    const control=number(+x.toFixed(4),lo,hi,n=>{const item=selectionTarget(),current=item&&draft[item.list]?.[item.index];
     if(key&&current?.poses?.length&&tab==='design')value=placementScore.sample(current,frameNo)[key]||value;
     const next=[...value];next[k]=n;value=next;change(next);},step);
    control.setAttribute('aria-label',name+' '+'XYZ'[k]);
    control.title=name+' '+'XYZ'[k];
    const entry=el('','label');entry.append(label('XYZ'[k]),control);bar.append(entry);
   });
   return bar;
  }
  function retime(seconds,fps){
   try{
    const next=setEditor.retime(draft,seconds,fps);
    mutate(v=>{
     Object.assign(v,next.draft);
     frameNo=next.frame(frameNo);
    },'',true);
   }catch(e){info(friendly(e),true);fields();}
  }
  function duration(){
   return field('Duration',pick('Duration',Array.from({length:15},(_,k)=>[k+1,(k+1)+' s']),draft.seconds,x=>retime(+x,draft.fps)));
  }
  function addObject(shape){
   if(draft.objects.length>=48)return info('Up to 48 shapes fit in one animation.',true);
   mutate(v=>{
    const item=form(shape,v.objects.length);editingObject=true;item.id=crypto.randomUUID();
    if(v.objects.length||v.subject!=='objects'){
     item.position=shape==='plane'?[0,0,0]:[v.objects.length%2===0?-1.45:1.45,0,1.36];item.size=shape==='plane'?[6,4,.02]:[.67,.67,.67];
    }
    formIndex=v.objects.length;v.objects.push(item);
   },'',true);
  }
  function objects(box){
   const collection=el('shot-objects');
   if(draft.objects.length>0){
    formIndex=clamp(formIndex,0,draft.objects.length-1);
    const obj=draft.objects[formIndex],now=placementScore.sample(obj,frameNo);
    const choices=draft.objects.map((v,i)=>[i,(i+1)+'  '+(v.name||v.text||words.forms[v.shape]||'Model')]);
    const target=pick('Selected object',choices,formIndex,v=>selectObject(+v));
    const remove=btn('','Remove object','remove',()=>{
     if(obj.id&&draft.objects.some(v=>v.parent===obj.id))return info('Choose a different parent for the linked objects before removing this one.',true);
     mutate(v=>v.objects.splice(formIndex,1),'',true);
    });
    const clone=btn('','Duplicate object','copy',()=>mutate(v=>{
     const item=cp(v.objects[formIndex]);item.id=crypto.randomUUID();if(item.name)item.name=(item.name.slice(0,26)+' copy');
     item.position[0]=clamp(item.position[0]+.34,-10,10);
     for(const key of item.poses||[])key.position[0]=clamp(key.position[0]+.34,-10,10);
     formIndex=v.objects.length;v.objects.push(item);
    },'',true));
    clone.disabled=draft.objects.length>=48;
    const set=(k,val,preserve=false)=>editPlacement('objects',formIndex,k,val,preserve);
    collection.append(row(target,clone,remove));
    collection.append(editor('Object name',obj.name||'',32,x=>{if(x.trim())set('name',x.trim());}));
    if(obj.shape==='mesh'){
     const restore=btn('Locate model…','Locate missing model','folder',()=>toolbox.relink(obj.asset));
     const summary=note('Checking model…');
     collection.append(summary,restore);
     restore.hidden=true;
     stage3D.model(obj.asset).then(data=>{
      if(!summary.isConnected)return;
      summary.textContent=(data.triangles?data.triangles.toLocaleString()+' faces':data.vertices.toLocaleString()+' points')+
        (data.uv?' · '+data.images.length+' maps':data.simplified?' · Optimized preview':'');
     },()=>{if(summary.isConnected){summary.textContent='Model unavailable';restore.hidden=false;}});
    }
    if(obj.shape!=='mesh')collection.append(field('Form',pick('Object shape',words.forms,obj.shape,x=>set('shape',x,true))));
    if(formIndex>0)collection.append(field('Parent',pick('Parent object',[['','World'],...draft.objects.slice(0,formIndex).map((o,i)=>[String(i),o.name||o.text||words.forms[o.shape]||'Model'])],
     obj.parent?String(draft.objects.findIndex(v=>v.id===obj.parent)):'',x=>mutate(v=>{
      if(x==='')delete v.objects[formIndex].parent;
      else v.objects[formIndex].parent=v.objects[+x].id??=crypto.randomUUID();
     },'',true))));
    if(obj.shape==='text')collection.append(editor('Text',obj.text,48,x=>{if(x.trim())set('text',x);}));
    collection.append(swatch('Finish',obj.color,x=>set('color',x)));
    collection.append(vector('Position',now.position,-10,10,.01,x=>set('position',x)),vector('Size',now.size,.01,8,.01,x=>set('size',x)),
     vector('Angle',now.rotation,obj.poses?.length?-36000:-360,obj.poses?.length?36000:360,1,x=>set('rotation',x)),vector('Turns',obj.spin,-5,5,.1,x=>set('spin',x)));
    collection.append(range('Metal',obj.metal,0,1,.01,x=>set('metal',x)),range('Roughness',obj.roughness,0,1,.01,x=>set('roughness',x)));
    if(['tube','cone','box'].includes(obj.shape))collection.append(range('Bevel',obj.bevel,0,.2,.005,x=>set('bevel',x)));
   }
   const shape=pick('New object',words.forms,'box',()=>{});
   const add=btn('Add','Add object','add',()=>addObject(shape.value));
   collection.append(row(shape,add));
   box.append(collection);
  }
  function designFields(){
   const subject=pick('Subject',words.subjects,draft.subject,s=>{
    pause();
    mutate(v=>{
     const preset=base(s);
     if(!['rig2d','rig3d'].includes(s))v.sequence=[];
     const oldName=v.name;
     if(words.presets[v.subject]===oldName)v.name=preset.name;
     Object.assign(v,{subject:s,keys:[],reach:[],face:[],objects:preset.objects,motion:preset.motion,
      camera:preset.camera,light:preset.light,transparent:preset.transparent});
     delete v.title;if(preset.title)v.title=preset.title;
     formIndex=0;guide=false;
    },'',true);
   });
   if(actor){
    optionsPane.append(infoGroup('Timing',duration()));
    return;
   }
   const model=infoGroup('',field('Subject',subject));
   if(!['objects','simulation'].includes(draft.subject)){
    if(lead()&&actorNo<0)model.append(draft.sequence.length?note(draft.sequence.length+' directed clips. Edit their timing below the picture.'):chooser('Action','motion',words.motion));
    else model.append(field('Animate',flag(draft.motion!=='still',val=>mutate(v=>v.motion=val?'spin':'still'))));
   }
   if(['type','orbit'].includes(draft.subject))model.append(editor('Title',draft.title,48,val=>mutate(v=>{
    if(val.trim())v.title=val;else delete v.title;
   },'title')));
   model.append(duration());optionsPane.append(model);
   if(sets&&!showFile&&!external&&!actor&&!stand&&!currentBusy&&!running)model.append(sets.button());
   toolbox?.cast(optionsPane,{btn,field,pick,infoGroup,row,editor,range,vector,swatch});
   if(draft.subject==='objects'){
    if(editingObject||!draft.actors?.length)objects(optionsPane);
    else if(draft.objects.length){
     optionsPane.append(infoGroup('Set',field('Objects',pick('Choose an object',[['','Select…'],...draft.objects.map((v,i)=>[i,v.name||v.text||words.forms[v.shape]||'Object'])],'',i=>{if(i!=='')selectObject(+i);}))));
    }
    const opt=infoGroup('',switches('Transparent','transparent',true));
    if(!draft.transparent)opt.append(palette('Backdrop','backdrop'));
    optionsPane.append(opt);
   }
   else{
    const paint=infoGroup('Palette',palette('Body','color'),palette('Accent','accent'));
    if(!draft.transparent)paint.append(palette('Backdrop','backdrop'));
    paint.append(switches('Transparent','transparent',true));
    optionsPane.append(paint);
    if(draft.subject==='simulation')optionsPane.append(infoGroup('Physics',setting('Gravity','gravity',9.81,.25,25,.01),setting('Bounce','restitution',.592,0,1,.001),
     note('Blender bakes each collision during the render.')));
    const more=el('shot-group','details');more.open=draft.objects.length>0;
    more.append(el('','summary',draft.objects.length?'Objects · '+draft.objects.length:'Add an object'));
    objects(more);optionsPane.append(more);
   }
  }
  function motionFields(){
   const frame=el('shot-keyhead');frame.append(label('Frame '+frameNo),label('of '+maxFrames(),'muted'));
   const options={bones:'Rotation',reach:'Hand target',face:'Face',target:'Camera focus'};
   if(!canRig())poseTrack='target';
   const editKeys=infoGroup('',frame);
   if(canRig()){
    editKeys.append(field('Track',pick('Motion track',options,poseTrack,x=>{poseTrack=x;fields();draw();})));
   }else editKeys.append(chooser('Move','camera',words.camera),note('Set a focus point at each frame to direct the camera.'));
   const writeKey=(op,k='',rebuild=false)=>mutate(v=>op(poseTrack==='target'?v:selectedCharacter(v)),k,rebuild);
   const points=getPoseKeys();
   const targetKey=points.find(k=>k.frame===frameNo);
   let setKey=()=>{};
   if(poseTrack==='bones'){
    editKeys.append(field('Bone',pick('Bone',words.bones,bone,x=>{bone=x;fields();draw();})),
     field('Axis',pick('Axis',{z:'Bend',x:'Forward',y:'Twist'},axis,x=>{axis=x;fields();draw();})));
    const val=sample(points,'angle',frameNo,0);
    const adjust=range('Angle',Math.round(val),-180,180,1,x=>{pause();writeKey(v=>keyAngle(v,x),'joint:'+bone+axis+frameNo);ticks();});
    editKeys.append(adjust);
    curve=targetKey?.curve||curve;
    editKeys.append(field('Curve',pick('Curve',{smooth:'Ease',linear:'Linear',hold:'Hold'},curve,x=>{
     curve=x;if(targetKey)writeKey(v=>keyAngle(v,targetKey.angle),'',true);
    })));
    setKey=()=>writeKey(v=>keyAngle(v,adjust.querySelector('input').valueAsNumber),'',true);
    editKeys.append(note('Drag a joint in the sketch to set a bend. The first key takes over this axis.'));
   }else if(poseTrack==='reach'){
    editKeys.append(field('Hand',pick('Hand',{L:'Left',R:'Right'},rigSide,x=>{rigSide=x;fields();draw();})));
    const data={frame:frameNo,side:rigSide,x:sample(points,'x',frameNo,rigSide==='L'?.704:-.704),z:sample(points,'z',frameNo,.71),mix:sample(points,'mix',frameNo,1)};
    function set(part,value){
     data[part]=value;pause();writeKey(v=>{
      v.reach=v.reach.filter(k=>k.side!==rigSide||k.frame!==frameNo);v.reach.push({...data});
     },'reach:'+rigSide+frameNo);ticks();
    }
    editKeys.append(range('Across',+data.x.toFixed(2),-2,2,.01,x=>set('x',x)),range('Height',+data.z.toFixed(2),-.2,3,.01,x=>set('z',x)),
     range('Influence',+data.mix.toFixed(2),0,1,.01,x=>set('mix',x)),note('The arm follows this point. Reduce influence to return to the rotation keys.'));
    setKey=()=>{set('mix',data.mix);fields();};
   }else if(poseTrack==='face'){
    const names={open:'Jaw',round:'Round lips',blink:'Blink',smile:'Smile'};
    editKeys.append(field('Expression',pick('Expression',names,face,x=>{face=x;fields();draw();})));
    const amount=+sample(points,face,frameNo,face==='smile'?.75:0).toFixed(2);
    function set(n){
     pause();writeKey(v=>{
      const o=v.face.find(k=>k.frame===frameNo);
      if(o)o[face]=n;else v.face.push({frame:frameNo,[face]:n});
     },'face:'+face+frameNo);ticks();
    }
    const input=range('Amount',amount,0,1,.01,set);
    editKeys.append(input);
    setKey=()=>{set(input.querySelector('input').valueAsNumber);fields();};
   }else{
    const loc=targetKey?.target||draft.target||[0,0,1.36];
    const set=vec=>{
     pause();mutate(v=>{v.track=v.track.filter(k=>k.frame!==frameNo);v.track.push({frame:frameNo,target:vec});},'focus:'+frameNo);ticks();
    };
    editKeys.append(vector('Target',loc,-10,10,.01,set));
    setKey=()=>{set(loc);fields();};
   }
   const remove=btn('','Remove keyframe','remove',()=>writeKey(v=>{
    if(poseTrack==='face'){
     const pt=v.face.find(t=>t.frame===frameNo);if(pt)delete pt[face];
     v.face=v.face.filter(t=>Object.keys(t).length>1);
    }else{
     const key=poseTrack==='target'?'track':poseTrack==='reach'?'reach':'keys';
     v[key]=v[key].filter(k=>k!==getPoseKeys().find(t=>t.frame===frameNo));
    }
   },'',true));
   remove.disabled=!targetKey;
   editKeys.append(row(btn(targetKey?'Update key':'Set key','Set keyframe','diamond',()=>{pause();setKey();}),remove));
   optionsPane.append(editKeys);
   if(actorNo>=0&&draft.actors?.[actorNo]){
    const cast=draft.actors[actorNo],source=cast.id,saved=stems.get(source);
    const vocal=infoGroup(cast.name+' · dialogue');
    const same=()=>alive()&&draft.actors?.some(a=>a.id===source);
    const sync=()=>{dirty();fields();footer();};
    const changeStem=(prop,n)=>{if(!same())return;record('stem:'+source+':'+prop);saved[prop]=n;dirty();footer();};
    if(saved){
     const file=el('shot-file');
     file.append(label(saved.voice?baseName(saved.voice):'Recorded guide'),btn('','Remove character dialogue','close',()=>{record();stems.delete(source);sync();}));
     vocal.append(file,range('Offset',saved.offset||0,-maxFrames()+1,maxFrames()-1,1,x=>changeStem('offset',x),' f'),
      range('Level',saved.gainDb||0,-48,12,.5,x=>changeStem('gainDb',x),' dB'),
      field('Include sound',flag(!!saved.audible,b=>changeStem('audible',b))));
     if(saved.reuse&&prior?.stems?.some(g=>g.actor===source)){
      const id=prior.id;
      vocal.append(btn('Save WAV','Save last rendered dialogue for '+cast.name,'folder',async()=>{
       const r=await call('save_stem',{id,actor:source});
       if(r?.saved&&same())info('Saved '+r.name);
      }));
     }
    }else{
     const choose=btn('Choose dialogue','Choose a voice for '+cast.name,'audio',async()=>{
      const voice=await native('studio_choose_media',{videoOnly:false,imageOnly:false});
      if(same()&&voice){record();stems.set(source,{voice,audible:false,offset:0,gainDb:0});sync();}
     });
     choose.disabled=!native;vocal.append(choose);
    }
    vocal.append(note('This guide moves only '+cast.name+' in Blender. Include sound adds it to the rendered mix.'));
    optionsPane.append(vocal);
   }else if(canRig()){
    const vocal=infoGroup('Lip sync');
    if(voice||reuseVoice){
     const file=el('shot-file');file.append(label(voice?baseName(voice):'Saved dialogue'),
      btn('','Remove dialogue','close',()=>{voice='';reuseVoice=audible=false;dirty();fields();footer();}));
     vocal.append(file,field('Include sound',flag(audible,b=>{audible=b;dirty();})));
    }else{
     const choose=btn('Choose dialogue','Choose a local voice or video','audio',async()=>{
      const file=await native('studio_choose_media',{videoOnly:false,imageOnly:false});
      if(file&&alive()){voice=file;dirty();fields();footer();}
     });choose.disabled=!native;vocal.append(choose);
    }
    vocal.append(note('A local audio guide moves the jaw and lips. Correct the timing with face keys.'));
    optionsPane.append(vocal);
   }
  }
  function cameraFields(){
   optionsPane.append(infoGroup('Camera',chooser('Move','camera',words.camera),setting('Lens','lens',54,24,100,1,' mm'),setting('Angle','yaw',0,-180,180,1,'°'),
    switches('Depth of field','depth',true)));
   if(draft.depth)optionsPane.append(setting('Aperture','aperture',2.8,.7,16,.1));
   if(draft.subject!=='rig2d')optionsPane.append(infoGroup('Lighting',chooser('Setup','light',words.lighting),setting('Power','intensity',1,.1,3,.05),setting('Exposure','exposure',0,-3,3,.1,' EV')));
   optionsPane.append(infoGroup('Background',switches('Transparent','transparent',true),...(!draft.transparent?[palette('Backdrop','backdrop')]:[])));
  }
  function renderFields(){
   const render=infoGroup('Render',
    chooser('Quality','quality',words.quality,true),
    field('Size',pick('Frame size',[[640,'360p'],[960,'540p'],[1280,'720p'],[1920,'1080p · HD'],[2560,'1440p'],[3840,'2160p · 4K']],draft.width,x=>mutate(v=>v.width=+x,'',true))),
    field('Frame rate',pick('Frame rate',[12,24,25,30].map(v=>[v,v+' fps']),draft.fps,x=>retime(draft.seconds,+x))),
    duration(),switches('Transparent','transparent',true)
   );
   if(draft.seconds>frameCap())render.append(note('This size supports up to '+frameCap()+' seconds at '+draft.fps+' fps. Shorten the take or change its size.'));
   else render.append(note((draft.transparent?'ProRes 4444 · MOV with alpha':'H.264 · MP4')+'  ·  '+maxFrames()+' frames'));
   const extra=infoGroup('Finishing',switches('Motion blur','blur',true));
   if(draft.blur)extra.append(setting('Shutter','shutter',.45,.02,1,.01));
   extra.append(switches('EXR sequence','exr',true));
   if(draft.exr)extra.append(note('Includes depth, normals and object masks. '+(draft.blur?'Turn off motion blur to include vectors.':'Motion vectors included.')));
   optionsPane.append(render,extra);
   const nativeLabel=caps.installed?caps.label+' · '+(caps.portable?'Private copy':'On this computer'):'Blender 5 is required';
   const companion=infoGroup('Companion',note(nativeLabel));
   if(caps.installed&&caps.artistImport&&!external&&!actor){
    companion.append(btn('Open .blend','Select a trusted packed Blender project','folder',chooseArtist));
   }
   if(!caps.installed&&caps.canDownload)companion.append(btn('Get Blender '+caps.version,'Download verified Blender','save',confirmDownload));
   optionsPane.append(companion);
  }

  function fields(){
   if(!alive())return;
   const scrolled=optionsPane.scrollTop;
   toolbox?.paint();buildCommand.hidden=libMode||!!actor||!!external;
   buildCommand.disabled=currentBusy||showFile||!!stand;
   modelControl.hidden=!caps.artistImport||libMode;
   modelControl.disabled=!!pending||currentBusy;
   nav.replaceChildren();optionsPane.replaceChildren();
   const controls=external?{render:'Render'}:{design:'Design',motion:'Motion',camera:'Camera',render:'Render'};
   if(external)tab='render';
   for(const [id,name] of Object.entries(controls)){
    const b=btn(name,'Animation '+name.toLowerCase(),'',()=>{
     if(tab===id&&!showFile)return;
     pause();tab=id;
     if(!external&&showFile)sketch();
     optionsPane.scrollTop=0;fields();draw();footer();updateDetail();
    });
    b.setAttribute('aria-pressed',String(tab===id));nav.append(b);
   }
   if(actor){
    const box=infoGroup('Model',label(actor.name),note('This stand-in shows the movement. Render to see your model, materials and proportions.'));
    const remap=btn('Review skeleton','Review bone mapping','rig',()=>directArtist(actor.reference,actor.name,actor.retarget,true));
    box.append(remap);optionsPane.append(box);
   }
   if(tab==='design')designFields();
   if(tab==='motion'){toolbox?.actors(optionsPane);motionFields();}
   if(tab==='camera')cameraFields();
   if(tab==='render')renderFields();
   if(!caps.installed&&synced&&tab!=='render'){
    optionsPane.append(note('Preview the motion here. Open Render to set up Blender.'));
   }
   ticks();clock();optionsPane.scrollTop=scrolled;
  }
  function choice(title,text,accept,fn){
   const area=el('shot-confirm');
   area.append(el('','h3',title),note(text));
   const cancel=btn('Cancel','Cancel review','',closeModal);
   const confirm=btn(accept,accept,'',async()=>{
    confirm.disabled=true;
    try{closeModal();await fn();}catch(e){info(friendly(e),true);}
   },'primary');
   area.append(row(cancel,confirm));modal('Animation',area);
  }
  function confirmDownload(){
   choice('Install a private Blender copy?',
    'Studio downloads Blender '+caps.version+' from blender.org and checks its published SHA-256 digest. Allow about 3 GB free. Your other apps stay unchanged.',
    'Download',async()=>submit('download',{confirmed:true},null));
  }
  async function chooseArtist(){
   if(currentBusy||pending)return;
   const id=epoch;
   const picked=await call('pick');
   if(!picked||!alive()||id!==epoch)return;
   directArtist({ticket:picked.ticket},picked.name,null,!!(!external&&!libMode&&canRig()&&draft.sequence?.length&&!prior));
  }
  function directArtist(reference,name,previous,editing=false,held=null){
   pause();
   const id=epoch;
   const valid=()=>alive()&&id===epoch&&!currentBusy&&!pending;
   rigSetup.inspect({reference,previous,name,valid,onOriginal:editing?null:()=>{
    if(!valid())return;
    fresh('rig3d');external={...reference};draft.name=name;draft.transparent=false;destination='library';render();artistPanel(name);
   },onReady:retarget=>{
    if(!valid())return;
    const existing=editing&&prior?.artist;
    const priorDraft=held?.value||(editing&&canRig()?cp(draft):null);
    if(!editing)fresh('rig3d');
    else {epoch++;edit();sketch();}
    actor={reference:cp(reference),retarget:cp(retarget),name};
    external=null;
    const value=priorDraft||base('rig3d');
    if(!priorDraft){value.name=name;value.transparent=false;}
    if(!value.sequence.length){
     if(value.motion==='still')value.motion='idle';
     value.sequence=motionScore.material(value).sequence;value.motion='still';
    }
    if(existing)actor.reference={prior:prior.id,original:true};
    if(!origin)destination='library';
    previewDirty=true;reset(value);render();
    if(held)sequencer?.resumeView(held);
    else sequencer?.changed();
    info('Directing a stand-in for '+name+'. Your original file stays intact.');
   }});
  }
  function artistPanel(name){
   pause();stopMedia();showFile=true;canvas.hidden=marks.hidden=controls.hidden=true;
   const placeholder=el('shot-author');placeholder.append(icon(paths.box),el('','strong',name),note('Studio will use the camera and effects in the saved model.'));
   poster=placeholder;frame.append(placeholder);modeLabel.textContent='Artist file';
   render();
  }
  async function openArtist(job){
   if(job.artist){
    choice('Edit this trusted copy?', 'Blender opens the packed copy. Scripts stay disabled. Continue only if you trust the person who made the file.',
     'Open Blender',async()=>launchBlender(job));
   }else await launchBlender(job);
  }
  async function launchBlender(job){
   await call('edit',{id:job.id});
   if(!alive()||latest?.id!==job.id)return;
   latest.working=true;updateDetail();
   info('Save in Blender, then choose Refresh to render a new version.');
  }
  function refreshArtist(job){
   choice('Refresh the animation?', 'Save your changes in Blender first. Studio keeps the previous take and renders a copy of the saved file with scripts disabled. Only proceed with a file you trust.',
    'Refresh',async()=>{external={};prior=job;await send();});
  }
  async function compare(job){
   if(comparing)return showFinished(job);
   const old=await call('status',{id:job.parent});
   if(!alive()||job.id!==latest?.id||old.state!=='ready')return;
   const [first,next]=await Promise.all([call('poster',{id:old.id}),call('poster',{id:job.id})]);
   if(!alive()||latest?.id!==job.id)return;
   stopMedia();pause();showFile=true;canvas.hidden=marks.hidden=controls.hidden=true;
   const group=el('shot-comparison');const a=el('','img'),b=el('','img');
   a.alt='Previous version';a.src=first;b.alt='Current version';b.src=next;
   const rule=el('shot-compare-line');
   const swap=el('','input');swap.type='range';swap.value='50';swap.min='0';swap.max='100';swap.setAttribute('aria-label','Compare previous and current frame');
   swap.oninput=()=>group.style.setProperty('--split',swap.value+'%');
   group.append(b,a,rule,label('Before'),label('After'),swap);
   frame.append(group);poster=group;comparing=true;
   updateDetail();
  }
  function updateDetail(){
   if(!alive())return;
   detail.replaceChildren();
   const stateBar=row(modeLabel,format);stateBar.classList.add('shot-state');
   detail.append(stateBar);
   if(!latest||latest.state!=='ready'){
    modeLabel.textContent=external?'Artist file':actor?'Character stand-in':'Motion sketch';format.textContent=aspectLabel();
    return;
   }
   modeLabel.textContent=comparing?'Compare':showFile?(latest.standin?'Quick take':latest.recipe.transparent?'Rendered frame':'Rendered take'):actor?'Character stand-in':'Motion sketch';
   format.textContent=showFile?latest.info?.dimensions?.join(' × ')||aspectLabel():aspectLabel();
   const actions=el('shot-links');
   const job=latest;
   if(!external)actions.append(btn(showFile?'Edit':'View render',showFile?'Edit the motion sketch':'View rendered take',showFile?'edit':'eye',()=>{
    if(showFile){sketch();tab='design';fields();}else showFinished(job);
    updateDetail();footer();
   }));
   if(job.artist&&external)actions.append(btn('Direct character','Direct a character in this copy','rig',()=>directArtist({prior:job.id,original:true},job.recipe.name,job.retarget,true)));
   if(job.parent)actions.append(btn(comparing?'Done':'Compare','Compare this frame with the previous version','cut',async()=>{
    if(comparing){await showFinished(job);updateDetail();}else await compare(job);
   }));
   if(job.info?.expressionTracks){
    const f=job.info.expressionTracks;
    const tags=Array.isArray(f.applied)?f.applied.join(', '):'';
    const missing=Array.isArray(f.unmatched)?f.unmatched.join(', '):'';
    if(tags||missing)actions.append(label([tags?'Animated '+tags:'',missing?'Unmatched '+missing:''].filter(Boolean).join(' · '),'shot-note'));
   }
   if(job.state==='ready'&&job.editable&&job.info?.exchange===true&&!job.standin&&!job.artist){
    let saving=false;
    const save=async kind=>{
     if(saving)return;saving=true;
     try{
      const r=await call(kind,{id:job.id});
      if(alive()&&r?.saved&&latest?.id===job.id)info('Saved '+r.name+' · '+(r.bytes/1048576).toFixed(1)+' MB'+(r.format==='glb'?' · Baked motion without audio':''));
     }catch(e){if(alive())info(friendly(e),true);}
     finally{saving=false;}
    };
    actions.append(btn('Save 3D','Save a copy of this scene','save',e=>sceneDesk.pop(e,'Save a copy',[
     ['Save editable Blender scene…','layers',()=>save('save_blend')],
     job.info.glb&&['Export animated GLB…','box',()=>save('export_glb')]
    ].filter(Boolean))));
   }
   if(job.editable)actions.append(btn('Blender','Edit a working copy in Blender','box',()=>openArtist(job)));
   if(job.working)actions.append(btn('Refresh','Render working copy','refresh',()=>refreshArtist(job)));
   actions.append(btn('','Open animation folder','folder',()=>call('folder',{id:job.id})),
    btn('','Save animation as','save',async()=>{const saved=await native('studio_save_output',{file:job.file});if(saved)info('Saved '+baseName(saved)+'.');}));
   detail.append(actions);
  }
  function edit(){
   tracker?.disconnect();tracker=null;
   libMode=false;buildCommand.hidden=!!external||!!actor;sequencer?.refresh?.();library.hidden=true;body.hidden=false;bottom.hidden=false;
   launch.replaceChildren(icon(paths.library),label('Library'));launch.setAttribute('aria-label','Animation library');
   launch.title='Animation library';lockName();footer();draw();
  }
  async function viewLibrary(){
   pause();info('');libMode=true;buildCommand.hidden=true;sequencer?.refresh?.();tracker?.disconnect();
   launch.replaceChildren(icon(paths.return),label('Back'));launch.title='Back to animation';launch.setAttribute('aria-label',launch.title);
   title.disabled=undo.disabled=redo.disabled=true;
   toolbox?.closeScan();library.hidden=false;body.hidden=true;bottom.hidden=true;
   library.replaceChildren(note('Reading saved animations…'));
   await sync();
   if(!alive()||!libMode)return;
   library.replaceChildren();
   const libraryRow=row(el('','h3','Your animations'));
   if(caps.artistImport)libraryRow.append(btn('Open .blend','Select a trusted packed Blender project','folder',chooseArtist));
   library.append(libraryRow);
   if(!recent.length){
    const empty=el('shot-empty');
    empty.append(icon(paths.film),el('','strong','Your first take starts here.'),note('Render a character, 3D title or object. Each version stays editable.'),btn('Create animation','Create an animation','add',()=>fresh('rig3d')));
    library.append(empty);return;
   }
   // Lazy thumbs only for visible rows. No idle render contexts in the library.
   tracker=new IntersectionObserver(entries=>{
    for(const entry of entries){
     if(!entry.isIntersecting)continue;
     const img=entry.target;tracker.unobserve(img);
     call('poster',{id:img.dataset.id}).then(src=>{if(img.isConnected)img.src=src;}).catch(()=>{img.hidden=true;});
    }
   },{root:library,rootMargin:'90px'});
   for(const job of recent){
    const b=btn('','Open animation '+job.name,'',()=>load(job.id),'shot-recent');b.dataset.shot=job.id;
    const picture=el('shot-image');
    if(job.state==='ready'){
     const img=el('','img');img.alt='';img.dataset.id=job.id;
     picture.append(img);tracker.observe(img);
    }else picture.append(icon(paths.box));
    const text=el('');text.append(el('','strong',job.name),el('muted','small',
     (job.standin?'Quick take':job.artist?'Blender':words.subjects[job.subject]||'Shot')+' · '+job.width+' px · '+job.seconds+' s'));
    const when=new Date(job.created).toLocaleString(undefined,{month:'short',day:'numeric',hour:'numeric',minute:'2-digit'});
    const status=el('shot-take-info');
    status.append(label(job.state==='ready'?(job.parent?'Revision':'Ready'):job.state),el('muted','small',when));
    b.append(picture,text,status,icon('M9 5l7 7-7 7'));library.append(b);
   }
  }
  async function load(id,keepOrigin=false){
   toolbox?.closeScan();const token=++epoch;const job=await call('status',{id});
   if(!alive()||token!==epoch)return;
   if(!keepOrigin){
    origin=scene(host)?.items.find(i=>match(job,i))||null;
    destination=origin?'replace':'add';
   }
   edit();sketch();prior=latest=job;actor=null;external=job.artist?{original:true}:null;
   restoreAudio(job);voice='';audible=!!job.audible;reuseVoice=!!job.voice;previewDirty=false;
   reset(job.standin?{...job.recipe,transparent:!!job.sourceAlpha}:job.recipe);info(job.issue||'',!!job.issue);
   if(job.state==='ready')await showFinished(job);
   else if(job.artist)artistPanel(job.recipe.name);
   render();
   if(job.info?.fallback)info('Blender switched to CPU. The finished take uses Cycles.');
  }
  function resolvedTarget(){
   const target=scene(host);if(!target)throw Error('Choose a scene again.');
   return placement(target,destination==='replace'?origin:null,point);
  }
  async function place(){
   if(currentBusy||!latest?.file)return;
   if(destination==='timeline'){
    currentBusy=true;footer();
    try{cut=await animationDesk.sendToEdit(latest,cut);}finally{currentBusy=false;footer();}
    return;
   }
   const target=resolvedTarget();
   if(origin&&destination==='replace'&&many(origin)){
    choice('Update all linked layers?', 'This source appears in several scenes. Every placement will keep its own size and position.',
     'Update all',()=>linkNow(target,true));
   }else await linkNow(target,false);
  }
  async function linkNow(target,shared){
   currentBusy=true;footer();
   try{
    const job=latest;
    const added=await addToScene(job,target,shared);
    if(alive()&&latest?.id===job.id){
     origin=added;destination='replace';
     info('Added '+job.recipe.name+' to '+target.name+'.');
    }
   }catch(e){info(friendly(e),true);}
   finally{currentBusy=false;footer();}
  }
  function progress(job){
   if(!alive())return;
   if(!job||job.id!==lastState){footer();return;}
   const meter=primary.querySelector('progress'),desc=message.querySelector('.shot-running');
   const frames=job.frames||frameCount(job.recipe||{})||1;
   if(meter){meter.max=frames;meter.value=job.frame||0;}
   if(desc)desc.textContent=(job.stage||'Preparing')+(job.frame&&job.type!=='download'?'  ·  '+job.frame+' / '+frames:job.frame?'  ·  '+job.frame+'%':'');
  }
  async function complete(job,placed,text){
   if(!alive())return;
   if(pending?.id===job.id){
    const was=pending;
    pending=null;
    if(!libMode&&was.epoch===epoch&&job.type==='render'&&(!job.standin||job.state==='ready')){
     const unchanged=JSON.stringify(draft)===was.fingerprint&&voice===was.voice&&(was.stems||'[]')===JSON.stringify(actorTracks());
     if(placed){origin=placed;destination='replace';}
     if(unchanged){
      prior=latest=job;restoreAudio(job);reuseVoice=!!job.voice;voice='';previewDirty=false;
      if(job.artist){actor=null;external={original:true};}
      if(job.state==='ready')await showFinished(job);
     }else if(job.state==='ready'){
      prior=latest=job;previewDirty=true;
     }
    }
   }
   if(libMode){viewLibrary().catch(toast);return;}
   if(job.type==='download')synced=true;
   if(job.standin&&job.state==='ready')text='Quick take saved. Review the motion, or return to Edit for the full render.';
   render();info(text,job.state==='failed');
  }
  async function send(resume=false){
   if(currentBusy||startLock||running)return;
   if(!caps.installed){workspace.showTools();tab='render';fields();return;}
   currentBusy=true;pause();info('');footer();
   const args={recipe:cp(draft),prior:prior?.id||null,reuseVoice,voice:voice||null,audible};
   if(actorTracks().length&&!actor&&!external)args.stems=actorTracks();
   if(external)Object.assign(args,{...external,artist:true,trusted:true});
   if(actor){
    if(!canRig()||!draft.sequence.length){currentBusy=false;info('Choose a character and add an action before rendering.',true);footer();return;}
    Object.assign(args,{...actor.reference,artist:true,trusted:true,retarget:cp(actor.retarget)});
   }
   try{
    const dst=['library','timeline'].includes(destination)?null:resolvedTarget();
    const ack=await submit(resume?'resume':'render',args,dst);
    pending={id:ack.id,epoch,fingerprint:JSON.stringify(draft),voice,stems:JSON.stringify(actorTracks())};
   }catch(e){info(friendly(e),true);}
   finally{currentBusy=false;footer();}
  }
  function fastOption(){
   if(!synced||libMode||currentBusy||running||startLock||stand||external||actor||showFile||voice||reuseVoice||actorTracks().length||draft.seconds>frameCap())return;
   if(!quickTake.available(caps.standin,draft)||draft.subject==='objects'&&!draft.objects.length&&!draft.actors?.length)return;
   const b=btn('Quick take','Save a fast preview in the library','play',fast,'shot-fast');
   b.title='Save the motion sketch as an MP4. Uses a solid background and simplified lighting. No change to the scene.';
   primary.append(b);
  }
  async function fast(){
   if(currentBusy||stand||running||startLock||!workspace.active())return;
   const copy=cp(draft),fingerprint=JSON.stringify(copy),token=epoch;
   pause();info('');const job=stand={aborted:false};currentBusy=true;footer();
   const meter=primary.querySelector('progress'),desc=message.querySelector('.shot-running');
   try{
    info('Creating a review copy with simplified shading and a solid background.');
    const ack=await quickTake.run({recipe:copy,viewport,controller:job,progress:(n,total)=>{
     if(meter){meter.max=total;meter.value=n;}
     if(desc)desc.textContent='Saving  ·  '+n+' / '+total;
    },ready:id=>{
     if(job.aborted||token!==epoch||!alive())throw Error('Quick take cancelled.');
     return submit('preview_finish',{id},null);
    }});
    pending={id:ack.id,epoch:token,fingerprint,voice:''};
   }catch(e){if(alive())info(friendly(e),!job.aborted);}
   finally{if(stand===job)stand=null;currentBusy=false;footer();}
  }
  function footer(){
   if(!alive())return;
   lastState='';primary.replaceChildren();message.replaceChildren();
   if(running){
    lastState=running.id;
    const meter=el('','progress');meter.setAttribute('aria-label','Rendering progress');
    const stop=btn('Cancel','Cancel current animation','stop',async()=>{
     const id=running?.id;if(!id)return;
     stop.disabled=true;await call('cancel',{id});info('Stopping this job…');
    });
    message.append(label('Preparing','shot-running'));
    primary.append(meter,stop);
    progress(running);return;
   }
   if(stand){
    const meter=el('','progress');meter.setAttribute('aria-label','Saving quick take');
    const stop=btn('Cancel','Cancel quick take','stop',()=>{if(stand){stand.aborted=true;stop.disabled=true;}});
    message.append(label('Preparing…','shot-running'));primary.append(meter,stop);return;
   }
   if(!synced){message.append(label('Checking Blender…'));return;}
   fastOption();
   if(!caps.installed||!caps.ffmpeg){
    message.append(label(!native?'Open the desktop app to render.':!caps.installed?'Blender 5 is required to render.':'FFmpeg is required to save the animation.'));
    if(caps.canDownload)primary.append(btn('Get Blender','Download verified Blender','save',confirmDownload,'primary'));
    return;
   }
   const choices=[['add','Add to '+(scene(host)?.name||'scene')],['library','Library only']];
   if(editorDesk.importAnimation)choices.splice(1,0,['timeline',cut?.clip?'Update cut':'Add to timeline']);
   if(origin&&itemById(host,origin.id))choices.unshift(['replace','Update '+origin.source.name]);
   else if(destination==='replace')destination='add';
   const target=pick('Animation destination',choices,destination,v=>{destination=v;footer();});
   message.append(target);
   const limited=draft.seconds>frameCap();
   const idle=latest?.state==='ready'&&!previewDirty&&showFile;
   const added=latest&&match(latest,origin);
   if(idle&&destination!=='library'&&(!added||destination!=='replace')){
    const add=btn(destination==='timeline'?(cut?.clip?'Update cut':'Add to timeline'):destination==='replace'?'Update layer':'Add to scene','Place finished animation','add',place,'primary');
    add.disabled=currentBusy||!!protect()&&destination!=='timeline';
    if(add.disabled)add.title='Stop active outputs before adding this animation.';
    primary.append(add);
   }else if(idle&&external){
    primary.append(btn('Render copy','Render a new artist copy','refresh',()=>choice('Render this Blender project again?','Only continue with a trusted copy. Studio keeps the current version.','Render',()=>send()),'primary'));
   }else if(idle){
    primary.append(btn('Edit motion','Edit the animation','edit',()=>{sketch();fields();updateDetail();footer();},'primary'));
   }else{
    if(!external&&prior&&!prior.standin&&['interrupted','failed','canceled'].includes(prior.state)&&!previewDirty){
     primary.append(btn('Resume','Resume saved take','refresh',()=>send(true)));
    }
    const verb=limited?'Shorten take':['library','timeline'].includes(destination)||protect()?'Render':destination==='replace'?'Render & update':'Render & add';
    const submit=btn(verb,verb,limited?'cut':'film',()=>{
     if(limited){workspace.showTools();tab='render';fields();info('Choose up to '+frameCap()+' seconds at this size.',true);return;}
     if(actor)return choice('Render on '+actor.name+'?', 'Studio uses the mapped skeleton in a fresh copy. Review the rendered movement before placing it on air.', 'Render character',()=>send());
     if(external?.original)return choice('Render the trusted copy?', 'Studio reopens the saved Blender source with scripts disabled.', 'Render',()=>send());
     return send();
    },'primary');
    submit.disabled=currentBusy||startLock||draft.subject==='objects'&&!draft.objects.length&&!draft.actors?.length;
    primary.append(submit);
    if(protect())target.title='Automatic placement waits for your review while outputs are active.';
   }
  }
  function render(){
   if(!alive())return;
   resolvePoses();lockName();fields();footer();updateDetail();draw();sequencer?.refresh?.();
  }
  render();
  return (async()=>{
   try{
    await sync();synced=true;
    if(!alive())return;
    const linked=item&&recent.find(r=>match(r,item));
    if(options.saved?.layer&&options.prior&&linked?.id!==options.prior)throw Error('This layer now points to another animation. The saved draft remains in Performances.');
    if(options.prior&&!history.length)await load(options.prior,true);
    else if(linked&&!history.length)await load(linked.id,true);
    else if(item&&!linked){origin=null;destination='add';info('Select a Studio animation in the library to edit a previous render.');}
    else if(!item&&!options.draft&&remember?.id&&remember.sid===host&&options.resume===true)await load(remember.id);
    if(!alive())return;
    if(cut)destination='timeline';
    if(options.saved?.actor&&external&&prior){
     render();directArtist({prior:prior.id,original:true},prior.recipe.name,prior.retarget,true,options.saved);return;
    }
    if((options.draft||options.sequence||options.prompt)&&!external){
     options.check?.();
     sketch();
     if(options.draft||options.sequence){
      reset({...draft,...cp(options.draft||{}),...(options.sequence?{sequence:cp(options.sequence)}:{})});
      if(latest)previewDirty=true;
     }
    }
    render();
    if(options.saved?.actor&&!actor&&!external)info('Movement restored on a stand-in. Reopen your trusted model to attach the original skeleton.');
    if(options.saved){if(draft.actors?.[options.saved.performer])selectActor(options.saved.performer);sequencer?.resumeView(options.saved);}
    else if(options.draft&&!options.prompt)sequencer?.changed();
    if(options.prompt&&sequencer?.prompt)return await sequencer.prompt(options.prompt);
   }catch(e){synced=true;info(friendly(e),true);footer();if(options.prompt||options.check)throw e;}
  })();
 }
 return {open,action,prompt,summary,flushSet:async()=>{const s=desk?.sets;if(s?.busy()){await s.flush();if(s.busy())throw Error('Finish your 3D change before switching projects.');}},stage:()=>animationDesk.active()?desk?.set:null};
})();
