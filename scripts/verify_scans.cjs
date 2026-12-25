'use strict';
const assert=require('node:assert/strict');
const scanVolume=require('../studio-ui/scan-volume.js');
function frames({side=240,count=16,angle=0,reverse=false,alpha=true,shape=[.34,.22,.40],slant=0,perspective=0}={}){
 const a=angle*Math.PI/180,horizontal=Math.cos(a),vertical=Math.sin(a);
 const f=perspective?1/(2*Math.tan(perspective*Math.PI/360)):0;
 return Array.from({length:count},(_,i)=>{
  const rgba=new Uint8ClampedArray(side*side*4);
  const az=2*Math.PI*i/count*(reverse?-1:1),c=Math.cos(az),s=Math.sin(az);
  for(let r=0;r<side;r++)for(let u=0;u<side;u++){
   const offset=(r*side+u)*4;
   const x=(u+.5)/side-.5,y=.5-(r+.5)/side;
   const X=c*x-s*vertical*y,Y=s*x+c*vertical*y,Z=horizontal*y;
   const U=(f?X/f:0)-s*horizontal,V=(f?Y/f:0)+c*horizontal,W=(f?Z/f:0)-vertical;
   const ix=1/shape[0]**2,iy=1/shape[1]**2,iz=1/shape[2]**2;
   const Xs=X-slant*Z,Us=U-slant*W;
   const q=Us**2*ix+V**2*iy+W**2*iz,b=Us*Xs*ix+V*Y*iy+W*Z*iz,d=Xs**2*ix+Y**2*iy+Z**2*iz-1;
   const det=b*b-q*d;
   if(det>=0){
    const t=(-b-Math.sqrt(det))/q,vx=X+U*t,vy=Y+V*t,vz=Z+W*t;
    rgba[offset]=145+vx*190;rgba[offset+1]=138+vy*215;rgba[offset+2]=110+vz*180;rgba[offset+3]=255;
   }else if(!alpha){rgba[offset]=232;rgba[offset+1]=248;rgba[offset+2]=244;rgba[offset+3]=255;}
  }
  return {w:side,h:side,rgba};
 });
}
function evaluate(mesh,input){
 let error=0,miss=0,ne=0,worst=0,errors=0;
 const {positions:p,colors:c,indices:t}=mesh;
 let minX=Infinity,maxX=-Infinity,minY=Infinity,maxY=-Infinity,maxZ=0;
 const edges=new Map();
 for(let k=0;k<t.length;k+=3)for(let n=0;n<3;n++){
  const x=t[k+n],y=t[k+(n+1)%3],key=Math.min(x,y)+Math.max(x,y)*1000000;
  const old=edges.get(key)||{count:0,orientation:0};
  old.count++;old.orientation+=x<y?1:-1;edges.set(key,old);
 }
 for(const e of edges.values())if(e.count!==2||e.orientation!==0)ne++;
 for(let i=0;i<p.length;i+=3){
  const [x,y,z]=[p[i],p[i+1],p[i+2]-.4];
  minX=Math.min(x,minX);maxX=Math.max(x,maxX);minY=Math.min(y,minY);maxY=Math.max(y,maxY);maxZ=Math.max(maxZ,p[i+2]);
  const err=Math.abs(Math.hypot((x-(input.slant||0)*z)/.34,y/.22,z/.4)-1);
  error+=err;worst=Math.max(worst,err);if(err>.075)errors++;
  miss+=Math.abs(c[i]-145-x*190)+Math.abs(c[i+1]-138-y*215)+Math.abs(c[i+2]-110-z*180);
 }
 return {vertices:p.length/3,faces:t.length/3,x:maxX-minX,y:maxY-minY,z:maxZ,radial:error*3/p.length,worst,errors,rgb:miss/p.length,edges:ne,coverage:mesh.coverage,volume:mesh.volume};
}

function suite(){
 const cases=[{},{angle:19,reverse:true,slant:.21,alpha:false},{perspective:32,angle:16,reverse:true,slant:.14,alpha:false,anchor:'frame'},{angle:-10,quality:96}];
 for(const entry of cases){
  const o=scanVolume.settings({height:.8,quality:64,...entry});
  const views=frames(entry).map((q,i)=>scanVolume.mask(q,o,i));
  const start=performance.now(),mesh=scanVolume.build(views,o);
  const report=evaluate(mesh,entry),ply=scanVolume.ply(mesh);
  assert.ok(report.radial<.02&&report.rgb<2&&report.worst<.058,'Dimensions and vertex colors match the source');
  assert.ok(report.coverage>.999);
  assert.equal(report.edges,0,'Two opposite windings per edge');
  assert.ok(Math.abs(report.z-.8)<.0001&&Math.abs(report.volume/(4*Math.PI/3*.34*.22*.4)-1)<.05);
  const header=Buffer.from(ply).indexOf('end_header\n')+11;
  assert.equal(ply.length,header+report.vertices*15+report.faces*13);
  assert.equal(ply[header+report.vertices*15],3);
  console.log('Scan',o.quality,(performance.now()-start).toFixed(0)+' ms',JSON.stringify(report));
 }
 const [img]=frames({count:1});
 const opts=scanVolume.settings();
 assert.throws(()=>scanVolume.mask({...img,rgba:new Uint8Array(img.rgba.length)},opts),/foreground/);
 assert.throws(()=>scanVolume.build([],opts),/6 to 64/);
 assert.throws(()=>scanVolume.settings({height:NaN}));
 assert.throws(()=>scanVolume.settings({angle:60}));
 const bad=img.rgba.slice();
 for(let i=0;i<120;i++)bad[(100*img.w+i)*4+3]=255;
 assert.throws(()=>scanVolume.mask({...img,rgba:bad},opts),/edge/);
 const views=frames({count:8}).map((q,i)=>scanVolume.mask(q,opts,i));
 assert.throws(()=>scanVolume.build([...views,{...views[0],w:128}],opts),/dimensions/);
 assert.throws(()=>scanVolume.build([...views,{...views[0],dy:10}],opts),/height/);
 console.log('Turntable reconstruction checks passed.');
}
if(require.main===module)suite();
module.exports={frames,evaluate};
