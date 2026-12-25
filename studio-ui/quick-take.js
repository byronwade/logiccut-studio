'use strict';
// Render to an independent canvas. Source frames come from deterministic
// frame numbers, never from wall-clock playback or captureStream.
const quickTake=(()=>{
 const call=(action,args)=>native('studio_shot',{action,args});
 const possible=()=>!!(window.VideoEncoder&&window.VideoFrame&&window.isSecureContext&&native);
 const available=(enabled,v)=>enabled&&possible()&&v.subject!=='simulation';
 const number=(frame,fps)=>Math.round(frame*1000000/fps);
 const b64=bytes=>{
  if(typeof bytes.toBase64==='function')return bytes.toBase64();
  let block='';for(let i=0;i<bytes.length;i+=16384)block+=String.fromCharCode(...bytes.subarray(i,i+16384));
  return btoa(block);
 };
 function color(value,mix,f){
  const c=parseInt(value.slice(1),16);
  return 'rgb('+[16,8,0].map((b,i)=>Math.round((c>>b&255)*(1-f)+mix[i]*f)).join(',')+')';
 }
 function background(ctx,v,w,h){
  ctx.save();ctx.translate(w*.53,h*.5);ctx.scale(w*.70,h*.94);
  const g=ctx.createRadialGradient(0,0,0,0,0,1);
  g.addColorStop(0,color(v.backdrop,[129,137,148],.30));g.addColorStop(.49,v.backdrop);
  g.addColorStop(1,color(v.backdrop,[0,0,0],.34));ctx.fillStyle=g;ctx.fillRect(-2,-2,4,4);
  ctx.restore();
  ctx.save();ctx.translate(.49*w,.91*h);ctx.scale(w*.25,h*.06);
  const shadow=ctx.createRadialGradient(0,0,0,0,0,1);shadow.addColorStop(0,'#0006');shadow.addColorStop(1,'#0000');
  ctx.fillStyle=shadow;ctx.fillRect(-1,-1,2,2);ctx.restore();
 }
 async function config(width,height,fps){
  const level=height<=1080?'29':'34';
  const bitrate=Math.round(Math.max(3000000,Math.min(50000000,width*height*fps*.24)));
  for(const codec of ['avc1.6400'+level,'avc1.4200'+level]){
   const c={codec,width,height,framerate:fps,bitrate,latencyMode:'realtime',hardwareAcceleration:'no-preference',avc:{format:'annexb'}};
   const info=await VideoEncoder.isConfigSupported(c).catch(()=>null);
   if(info?.supported)return c;
  }
  throw Error('This computer cannot encode that frame size. Try 1080p or use Render.');
 }
 function canvas(w,h){
  const c=document.createElement('canvas');c.width=w;c.height=h;return c;
 }
 async function bounded(task){
  let timer;
  try{return await Promise.race([task,new Promise((_,reject)=>{
   timer=setTimeout(()=>reject(Error('The video encoder stopped responding.')),20000);
  })]);}finally{clearTimeout(timer);}
 }
 async function run({recipe,viewport,controller,ready,progress}){
  const v=structuredClone(recipe);
  const fps=v.fps,w=v.width,h=w*9/16,count=fps*v.seconds;
  const cfg=await config(w,h,fps);
  let id,encoder,drawing,next=0,error,finished=false,bytes=0;
  const queue=[];
  const check=()=>{
   if(controller.aborted)throw Error('Quick take cancelled.');
   if(error)throw error;
  };
  const rows=async()=>{
   if(!v.sequence.length)return null;
   const body={subject:v.subject,fps,seconds:v.seconds,sequence:v.sequence};
   const data=await call('poses',{recipe:body});
   if(data.length!==count)throw Error('The motion has changed. Try again.');
   return data.map(r=>r.map(n=>n*.0001));
  };
  const layer=canvas(w,h),labels=canvas(w,h),image=canvas(w,h),bg=canvas(w,h);
  try{
   check();
   const ids=new Set(v.objects.filter(o=>o.shape==='mesh').map(o=>o.asset));
   for(const id of ids){check();await stage3D.model(id);}
   const pose=await rows();
   const others=v.actors?.length?(await call('actor_poses',{recipe:v})).map(table=>table.map(r=>r.map(n=>n*.0001))):[];
   const ctx=image.getContext('2d',{alpha:false});
   background(bg.getContext('2d',{alpha:false}),v,w,h);
   drawing=viewport(layer,labels);
   check();
   const job=await call('preview_start',{recipe:v});
   id=job.id;
   if(job.width!==w||job.height!==h||job.fps!==fps||job.frames!==count)throw Error('The take has changed. Try again.');
   const output=(packet)=>{
    if(error||controller.aborted)return;
    try{
     const n=next+queue.length;
     if(packet.timestamp!==number(n,fps)||!n&&packet.type!=='key'||packet.byteLength>job.maxChunkBytes||n>=count)throw Error('The video encoder changed frame order or size. Use Render instead.');
     const buf=new Uint8Array(packet.byteLength);packet.copyTo(buf);bytes+=buf.length;
     if(bytes>job.maxBytes)throw Error('Try a shorter take or use Render.');
     queue.push(buf);
    }catch(e){error=e;}
   };
   encoder=new VideoEncoder({output,error:e=>{error=e;}});
   encoder.configure(cfg);
   async function drain(){
    await bounded(encoder.flush());
    check();
    while(queue.length){
     check();let size=0;const batch=[],limit=job.maxBatchBytes||job.maxChunkBytes;
     while(queue.length&&batch.length<(job.maxBatchFrames||1)&&size+queue[0].length<=limit){
      size+=queue[0].length;batch.push(b64(queue.shift()));
     }
     if(!batch.length)throw Error('A preview frame exceeded the size limit.');
     const result=batch.length>1?await call('preview_frames',{id,index:next,data:batch}):await call('preview_frame',{id,index:next,data:batch[0]});
     next+=batch.length;
     if(result.frames!==next)throw Error('Frame count changed while encoding.');
    }
    progress(next,count);
    // Allow UI and native events to run even when IPC is exceptionally fast.
    await new Promise(done=>setTimeout(done,0));
   }
   const depth=w>1920?3:6;
   for(let i=0;i<count;i++){
    check();
    drawing.draw(v,i+1,{width:w,height:h,pose:pose?.[i],others:others.map(table=>table[i]),form:-1,bone:null});
    if(!drawing.ready())throw Error('3D acceleration is unavailable. Use Render instead.');
    ctx.drawImage(bg,0,0);ctx.drawImage(layer,0,0);ctx.drawImage(labels,0,0);
    const stamp=number(i,fps);
    const frame=new VideoFrame(image,{timestamp:stamp,duration:number(i+1,fps)-stamp,alpha:'discard'});
    try{encoder.encode(frame,{keyFrame:i%(fps*2)===0});}finally{frame.close();}
    if((i+1)%depth===0||i===count-1)await drain();
   }
   check();
   if(next!==count)throw Error('A frame was missing. Your previous version is safe.');
   encoder.close();check();
   const ack=await ready(id);
   finished=true;
   return ack;
  }finally{
   drawing?.dispose();
   if(encoder&&encoder.state!=='closed')encoder.close();
   for(const c of [layer,labels,image,bg])c.width=c.height=1;
   if(id&&!finished)await call('preview_abort',{id}).catch(()=>{});
  }
 }
 return {available,run};
})();
