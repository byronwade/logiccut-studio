'use strict';
// A visual hull from a calibrated turntable. Files and source pixels stay in
// this worker. Only the operator-reviewed colored PLY crosses the native bridge.
const scanVolume=(()=>{
 const finite=(x,a,b)=>Number.isFinite(x)&&x>=a&&x<=b;
 const clamp=(x,a,b)=>Math.max(a,Math.min(b,x));
 const reject=msg=>{throw new Error(msg);};
 const quantile=(a,t)=>a.slice().sort((x,y)=>x-y)[Math.floor((a.length-1)*t)];
 const median=a=>quantile(a,.5);
 function settings(input={}){
  const o={quality:96,height:1,threshold:38,angle:0,reverse:false,anchor:'axis',perspective:0,...input};
  if(![64,96,144,176].includes(o.quality)||!finite(o.threshold,1,200)||!finite(o.height,.001,200)||
    !finite(o.angle,-35,45)||!finite(o.perspective,0,95)||!['axis','center','frame'].includes(o.anchor)||
    typeof o.reverse!=='boolean')reject('Check the scan settings.');
  return o;
 }
 function mask(frame,opts,index=0){
  const {rgba,w,h}=frame,q='Photo '+(index+1)+' ';
  if(!Number.isInteger(w)||!Number.isInteger(h)||w<32||h<32||w>768||h>768||rgba.length!==w*h*4)reject(q+'has an unsupported size.');
  const sides=[[],[],[],[]],add=i=>{for(let c=0;c<4;c++)sides[c].push(rgba[4*i+c]);};
  for(let y=0;y<h;y++){add(y*w);add(y*w+w-1);}
  for(let x=1;x<w-1;x++){add(x);add(w*(h-1)+x);}
  const bg=sides.map(median),alpha=bg[3]<48;
  if(!alpha){
   const errors=sides[0].map((_,i)=>Math.hypot(...bg.slice(0,3).map((n,j)=>sides[j][i]-n)));
   if(quantile(errors,.86)>opts.threshold*.92)reject(q+'needs a plainer backdrop. Try a higher separation or a transparent PNG.');
  }
  const n=w*h,solid=new Uint8Array(n);
  for(let i=0,k=0;i<n;i++,k+=4){
   const delta=(rgba[k]-bg[0])**2+(rgba[k+1]-bg[1])**2+(rgba[k+2]-bg[2])**2;
   solid[i]=+(rgba[k+3]>=112&&(alpha||delta>opts.threshold*opts.threshold));
  }
  // Keep significant disconnected parts, remove isolated JPEG noise.
  const todo=new Int32Array(n),part=new Int32Array(n),counts=[0];
  let id=0;
  for(let start=0;start<n;start++){
   if(!solid[start]||part[start])continue;
   part[start]=++id;let tail=1;todo[0]=start;
   for(let head=0;head<tail;head++){
    const a=todo[head],x=a%w;
    for(let d=0;d<4;d++){
     const b=d===0?(x?a-1:-1):d===1?(x+1<w?a+1:-1):d===2?a-w:a+w;
     if(b>=0&&b<n&&solid[b]&&!part[b]){part[b]=id;todo[tail++]=b;}
    }
   }
   counts[id]=tail;
  }
  let x0=w,x1=-1,y0=h,y1=-1,pixels=0;
  const smallest=Math.max(5,Math.floor(n*.0006));
  for(let a=0;a<n;a++){
   if(counts[part[a]]<smallest){solid[a]=0;continue;}
   const x=a%w,y=(a/w)|0;
   x0=Math.min(x0,x);x1=Math.max(x1,x);y0=Math.min(y0,y);y1=Math.max(y1,y);pixels++;
  }
  if(pixels<n*.012||x1-x0<7||y1-y0<7)reject(q+'has too little visible foreground. Use a contrasting background or lower separation.');
  if(!x0||!y0||x1>=w-1||y1>=h-1)reject(q+'touches the edge. Leave space around every side.');
  // Two passes of a chamfer transform retain sub-grid detail at silhouettes.
  const field=new Float32Array(n);
  for(let i=0;i<n;i++){
   const v=solid[i];
   field[i]=((i%w&&solid[i-1]!==v)||(i%w<w-1&&solid[i+1]!==v)||(i>=w&&solid[i-w]!==v)||(i<n-w&&solid[i+w]!==v))?.5:16;
  }
  for(const sign of [1,-1]){
   const s=sign*w;
   for(let i=sign>0?w:n-w-1;i>=0&&i<n;i+=sign){
    const x=i%w;
    if(x&&x<w-1)field[i]=Math.min(field[i],field[i-sign]+1,field[i-s]+1,field[i-s-1]+1.415,field[i-s+1]+1.415);
   }
  }
  for(let i=0;i<n;i++)if(!solid[i])field[i]=-field[i];
  return {w,h,rgba,field,alpha,area:pixels/n,cx:(x0+x1)/2,cy:(y0+y1)/2,dx:x1-x0+1,dy:y1-y0+1,x0,x1,y0,y1};
 }
 function calibrate(shots,o){
  if(shots.length<6||shots.length>64)reject('Choose 6 to 64 evenly spaced photos from a full turn.');
  const {w,h}=shots[0];
  if(shots.some(q=>q.w!==w||q.h!==h))reject('Use the same framing and image dimensions in each photo.');
  const middle=median(shots.map(q=>q.dy));
  const spread=(Math.max(...shots.map(q=>q.dy))-Math.min(...shots.map(q=>q.dy)))/middle;
  if(spread>.42)reject('The object changes height between photos. Keep the camera fixed and check the photo order.');
  const midX=median(shots.map(q=>q.cx)),midY=median(shots.map(q=>q.cy));
  const tilt=o.angle*Math.PI/180,horizontal=Math.cos(tilt),vertical=Math.sin(tilt);
  const focal=o.perspective?Math.max(w,h)/(2*Math.tan(o.perspective*Math.PI/360)):0;
  let extent=0;
  for(const [i,q] of shots.entries()){
   q.x=o.anchor==='frame'?(w-1)/2:o.anchor==='center'?q.cx:midX;
   q.y=o.anchor==='frame'?(h-1)/2:o.anchor==='center'?q.cy:midY;
   const az=2*Math.PI*i/shots.length*(o.reverse?-1:1),a=q.a=Math.cos(az),b=q.b=Math.sin(az);
   q.vertical=vertical;q.horizontal=horizontal;
   q.right=[a,b,0];q.up=[-b*vertical,a*vertical,horizontal];
   q.view=[b*horizontal,-a*horizontal,vertical];
   q.inv=focal?1/focal:0;
   extent=Math.max(extent,q.x-q.x0,q.x1-q.x,q.y-q.y0,q.y1-q.y);
  }
  // Leave an outer empty layer for a closed mesh even with wide lenses.
  extent=(extent+1)*Math.max(1.095,1.05/horizontal)*(focal?1+Math.min(.34,extent/focal*.42):1);
  return {extent,spread};
 }
 function distance(q,u,v){
  if(u<0||v<0||u>=q.w-1||v>=q.h-1)return -16;
  const x=u|0,y=v|0,s=u-x,t=v-y,p=y*q.w+x,f=q.field,b=p+q.w;
  return (1-t)*((1-s)*f[p]+s*f[p+1])+t*((1-s)*f[b]+s*f[b+1]);
 }
 function project(q,x,y,z){
  const side=q.a*x+q.b*y,front=q.a*y-q.b*x;
  const scale=1/(1+q.inv*(front*q.horizontal-z*q.vertical));
  return [q.x+side*scale,q.y-(z*q.horizontal+front*q.vertical)*scale];
 }
 function carve(shots,n,extent,progress){
  const d=extent*2/(n-1),grid=new Float32Array(n*n*n);
  // Alternating angles reject empty space before the remaining photographs.
  const todo=[];
  for(const order of [0,2,1,3])for(let i=order;i<shots.length;i+=4)todo.push(shots[i]);
  const cap=-Math.max(2,d*1.8);
  for(let k=0;k<n;k++){
   if(k%3===0)progress('Matching silhouettes',.27+.43*k/n);
   const z=k*d-extent;
   for(let j=0;j<n;j++){
    const y=j*d-extent;
    for(let i=0,p=(k*n+j)*n;i<n;i++,p++){
     if(!(i*j*k)||i===n-1||j===n-1||k===n-1){grid[p]=-1;continue;}
     const x=i*d-extent;
     let val=16;
     for(let t=0;t<todo.length;t++){
      const q=todo[t],side=q.a*x+q.b*y,front=q.a*y-q.b*x;
      const inv=1+q.inv*(front*q.horizontal-z*q.vertical);
      if(inv<=0){val=cap;break;}
      val=Math.min(val,distance(q,q.x+side/inv,q.y-(z*q.horizontal+front*q.vertical)/inv));
      if(val<cap)break;
     }
     grid[p]=val;
    }
   }
  }
  return {grid,d};
 }
 function refine(grid,n,d){
  const plane=n*n;
  const change=[];
  // Trim diagonal-only contacts between two surface cells. Without this
  // step the mesh can have four faces sharing the same edge.
  const cut=(x,y)=>{const i=grid[x]<grid[y]?x:y;grid[i]=-Math.min(.08*d,.5);};
  const saddle=(a,b,c,g)=>{
   const u=grid[a]>0,v=grid[b]>0;
   if(u!==v&&(grid[c]>0)===v&&(grid[g]>0)===u){
    if(u)cut(a,g);else cut(b,c);
    return 1;
   }
   return 0;
  };
  const limit=Math.max(2,d*1.42);
  for(let k=1;k<n-1;k++)for(let j=1;j<n-1;j++)for(let i=1,p=k*plane+j*n+1;i<n-1;i++,p++){
   const x=grid[p];
   if(Math.abs(x)>limit)continue;
   const mean=(grid[p-1]+grid[p+1]+grid[p-n]+grid[p+n]+grid[p-plane]+grid[p+plane])/6;
   change.push(p,x*.76+mean*.24);
  }
  for(let i=0;i<change.length;i+=2)grid[change[i]]=change[i+1];
  let total=0;
  for(let pass=0;pass<10;pass++){
   let count=0;
   for(let j=0;j<change.length;j+=2){
    const p=change[j];
    count+=saddle(p,p+1,p+n,p+n+1);
    count+=saddle(p,p+n,p+plane,p+plane+n);
    count+=saddle(p,p+1,p+plane,p+plane+1);
   }
   total+=count;
   if(!count)return total;
  }
  reject('The silhouette has too many thin gaps. Try the lighter detail setting.');
 }
 function surface(volume,n,extent,shots,o,progress){
  const {grid,d}=volume,plane=n*n,lookup=new Uint32Array(grid.length);
  const order=[0,1,n,n+1,plane,plane+1,plane+n,plane+n+1];
  const crossings=[[0,1],[2,3],[4,5],[6,7],[0,2],[1,3],[4,6],[5,7],[0,4],[1,5],[2,6],[3,7]];
  const vertices=[],faces=[];
  const point=new Float32Array(8);
  let low=Infinity,high=-Infinity;
  function quad(p,u,v,outer){
   const r=lookup[p]-1,s=lookup[p-u]-1,t=lookup[p-u-v]-1,z=lookup[p-v]-1;
   if(Math.min(r,s,t,z)<0)reject('The reconstructed shell has gaps. Check photo alignment.');
   if(outer)faces.push(r,s,t,r,t,z);
   else faces.push(r,t,s,r,z,t);
  }
  for(let k=0;k<n-1;k++){
   if(k%6===0)progress('Tracing the surface',.7+.12*k/n);
   for(let j=0;j<n-1;j++)for(let i=0,p=k*plane+j*n;i<n-1;i++,p++){
    let mask=0;
    for(let c=0;c<8;c++){point[c]=grid[p+order[c]];if(point[c]>0)mask|=1<<c;}
    if(mask===0||mask===255)continue;
    if(vertices.length>=3*290000)reject('The surface is too complex. Try the lighter detail setting.');
    let x=0,y=0,z=0,hits=0;
    for(let e=0;e<12;e++){
     const [a,b]=crossings[e],av=point[a],bv=point[b];
     if((av>0)===(bv>0))continue;
     const t=clamp(av/(av-bv),.025,.975);
     x+=(a&1)+(e<4?t:0);
     y+=((a>>1)&1)+(e>=4&&e<8?t:0);
     z+=(a>>2)+(e>=8?t:0);
     hits++;
    }
    z=(k+z/hits)*d-extent;
    low=Math.min(low,z);high=Math.max(high,z);
    vertices.push((i+x/hits)*d-extent,(j+y/hits)*d-extent,z);
    lookup[p]=vertices.length/3;
    const inside=!!(mask&1);
    if(inside!==!!(mask&2))quad(p,n,plane,inside);
    if(inside!==!!(mask&4))quad(p,plane,1,inside);
    if(inside!==!!(mask&16))quad(p,1,n,inside);
   }
  }
  if(vertices.length<3*70||high-low<6*d)reject('Too little shape survived. Check the turn direction, image order and camera angle.');
  const norms=new Float32Array(vertices.length);
  let volumeSum=0;
  for(let f=0;f<faces.length;f+=3){
   const i=faces[f]*3,j=faces[f+1]*3,k=faces[f+2]*3;
   const ax=vertices[j]-vertices[i],ay=vertices[j+1]-vertices[i+1],az=vertices[j+2]-vertices[i+2];
   const bx=vertices[k]-vertices[i],by=vertices[k+1]-vertices[i+1],bz=vertices[k+2]-vertices[i+2];
   const x=ay*bz-az*by,y=az*bx-ax*bz,z=ax*by-ay*bx;
   volumeSum+=vertices[i]*x+vertices[i+1]*y+vertices[i+2]*z;
   for(const index of [i,j,k]){norms[index]+=x;norms[index+1]+=y;norms[index+2]+=z;}
  }
  const factor=o.height/(high-low);
  if(volumeSum<6*(high-low)**3*.001)reject('The shape is too thin for these settings. Try a different turn or a clearer background.');
  const colors=new Uint8Array(vertices.length);
  let missing=0;
  for(let i=0;i<vertices.length;i+=3){
   if(i%6000===0)progress('Matching colors',.82+.14*i/vertices.length);
   const x=vertices[i],y=vertices[i+1],z=vertices[i+2],scale=1/(Math.hypot(norms[i],norms[i+1],norms[i+2])||1);
   const nx=norms[i]*scale,ny=norms[i+1]*scale,nz=norms[i+2]*scale;
   let red=0,green=0,blue=0,weight=0;
   for(const q of shots){
    const dot=nx*q.view[0]+ny*q.view[1]+nz*q.view[2];
    if(dot<-.2)continue;
    const [u,v]=project(q,x-nx*1.1,y-ny*1.1,z-nz*1.1);
    const gap=distance(q,u,v);
    if(gap<.03)continue;
    const pixel=Math.round(u)+q.w*Math.round(v);
    if(q.field[pixel]<0)continue;
    const k=pixel*4,s=q.rgba;
    const part=(.0003+Math.max(0,dot)**5)*clamp(gap/2,.1,1);
    red+=part*s[k];green+=part*s[k+1];blue+=part*s[k+2];weight+=part;
   }
   if(!weight){red=green=blue=160;weight=1;missing++;}
   colors[i]=Math.round(red/weight);colors[i+1]=Math.round(green/weight);colors[i+2]=Math.round(blue/weight);
   vertices[i]=x*factor;vertices[i+1]=y*factor;vertices[i+2]=(z-low)*factor;
  }
  return {positions:Float32Array.from(vertices),indices:Uint32Array.from(faces),colors,
    size:o.height,coverage:1-3*missing/vertices.length,volume:volumeSum*factor**3/6};
 }
 function build(views,options,progress=()=>{}){
  const opts=settings(options),{extent,spread}=calibrate(views,opts);
  const volume=carve(views,opts.quality,extent,progress);
  const repaired=refine(volume.grid,opts.quality,volume.d);
  const result=surface(volume,opts.quality,extent,views,opts,progress);
  result.spread=spread;result.repaired=repaired;
  return result;
 }
 function ply(result){
  const {positions:p,colors:c,indices:f}=result;
  const header=new TextEncoder().encode(['ply','format binary_little_endian 1.0','element vertex '+p.length/3,
    'property float x','property float y','property float z','property uchar red','property uchar green','property uchar blue',
    'element face '+f.length/3,'property list uchar uint vertex_indices','end_header',''].join('\n'));
  const bytes=new Uint8Array(header.length+(p.length/3)*15+(f.length/3)*13),v=new DataView(bytes.buffer);
  bytes.set(header);let k=header.length;
  for(let i=0;i<p.length;i+=3){
   for(let j=0;j<3;j++){v.setFloat32(k,p[i+j],true);k+=4;}
   for(let j=0;j<3;j++)bytes[k++]=c[i+j];
  }
  for(let i=0;i<f.length;i+=3){
   bytes[k++]=3;
   for(let j=0;j<3;j++){v.setUint32(k,f[i+j],true);k+=4;}
  }
  return bytes;
 }
 return {settings,mask,calibrate,project,build,ply};
})();
if(typeof module==='object'&&module.exports)module.exports=scanVolume;

// Reject oversized or unsupported images before creating a decoder. A single
// sequential worker bounds full-resolution decoding to one picture at a time.
if(typeof WorkerGlobalScope!=='undefined'&&self instanceof WorkerGlobalScope){
 const readSize=async file=>{
  const data=await file.slice(0,262144).arrayBuffer(),v=new DataView(data);
  if(data.byteLength<32)return null;
  if(v.getUint32(0)===0x89504e47&&v.getUint32(4)===0x0d0a1a0a&&v.getUint32(12)===0x49484452)return [v.getUint32(16),v.getUint32(20)];
  if(v.getUint16(0)===0xffd8){
   for(let i=2;i+9<data.byteLength;){
    if(v.getUint8(i++)!==255)return null;
    while(i+8<data.byteLength&&v.getUint8(i)===255)i++;
    if(i+8>=data.byteLength)return null;
    const tag=v.getUint8(i++),len=v.getUint16(i);
    if(len<2||tag===0xda||tag===0xd9)return null;
    if(tag>=0xc0&&tag<=0xc3)return [v.getUint16(i+5),v.getUint16(i+3)];
    i+=len;
   }
  }
  return null;
 };
 async function load(f,size,i){
  const dims=await readSize(f).catch(()=>null),label='Photo '+(i+1);
  if(!dims||dims.some(d=>!d||d>12000)||dims[0]*dims[1]>50000000)throw Error(label+' needs a PNG or JPEG up to 50 megapixels.');
  let bitmap;
  try{
   bitmap=await createImageBitmap(f,{imageOrientation:'from-image'});
   const d=Math.min(1,size/Math.max(bitmap.width,bitmap.height));
   const w=Math.round(bitmap.width*d),h=Math.round(bitmap.height*d);
   const canvas=new OffscreenCanvas(w,h),ctx=canvas.getContext('2d',{willReadFrequently:true});
   ctx.imageSmoothingQuality='high';ctx.drawImage(bitmap,0,0,w,h);
   return {rgba:ctx.getImageData(0,0,w,h).data,w,h};
  }catch{throw Error(label+' could not be read. Save it as a PNG or JPEG.');}
  finally{bitmap?.close();}
 }
 let ready=null;
 self.onmessage=async e=>{
  try{
   if(e.data==='pack'){
    if(!ready)throw Error('Build the scan again to place it.');
    const ply=scanVolume.ply(ready);
    self.postMessage({type:'mesh',ply},[ply.buffer]);return;
   }
   const {files,options}=e.data;
   const o=scanVolume.settings(options);
   if(!Array.isArray(files)||files.length<6||files.length>64||
    files.some(f=>!(f instanceof File)||f.size>36*1024*1024)||files.reduce((a,b)=>a+b.size,0)>600*1024*1024)
     throw Error('Choose 6–64 photos, up to 36 MB each and 600 MB total.');
   let last=0;
   const progress=(message,value)=>{
    if(performance.now()-last<60&&value<.99)return;
    last=performance.now();self.postMessage({type:'progress',message,value});
   };
   const shots=[];
   const size=Math.min(o.quality>=144?640:448,Math.floor(Math.sqrt(11800000/files.length)));
   for(const [i,f] of files.entries()){
    progress('Reading photo '+(i+1)+' of '+files.length,.27*i/files.length);
    const frame=await load(f,size,i);
    shots.push(scanVolume.mask(frame,o,i));
   }
   ready=scanVolume.build(shots,o,progress);
   const {positions,indices,colors,coverage,volume,spread,repaired}=ready;
   let max=0,min=0;
   for(const x of positions){max=Math.max(x,max);min=Math.min(x,min);}
   if(!Number.isFinite(min+max)||max-min>10)throw Error('Set a smaller height or check that every photo shows the same object.');
   self.postMessage({type:'preview',positions,indices,colors,coverage,volume,spread,repaired,
    cutouts:shots.filter(q=>q.alpha).length});
  }catch(ex){self.postMessage({type:'error',message:ex.message||'Try another rotation.'});}
 };
}
