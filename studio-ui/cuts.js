'use strict';
// From times in a recording to cuts on the timeline. Cutting by words and tightening pauses both go through here.
// Everything is rounded inward: a cut never takes more of the recording than was asked for.
const timeCuts=(()=>{
 const M=movieModel,NEAR=1e-6;
 const plays=c=>!!c.asset&&['video','audio'].includes(c.kind)&&!c.reverse&&c.speed!==0;
 // Where a time in the recording plays, in frames and not rounded.
 const place=(c,seconds,fps)=>c.at+(seconds-(c.src||0))*fps/(c.speed??1);
 // The part of a clip in which [from, to] of its recording plays, not rounded. Null when none of it does.
 function shade(c,from,to,fps){
  if(!plays(c))return null;
  const lo=Math.max(c.at,place(c,from,fps)),hi=Math.min(M.end(c),place(c,to,fps));
  return hi>lo?{lo,hi}:null;
 }
 // Whether the recording of a goes on in b without a break, as after a split.
 const follows=(a,b,fps)=>a.track===b.track&&a.asset===b.asset&&plays(a)&&plays(b)&&(a.speed??1)===(b.speed??1)&&M.end(a)===b.at&&Math.abs(place(a,b.src||0,fps)-b.at)<.5;
 // Then one frame left over is no flash.
 const goesOn=(data,c,edge,fps)=>data.clips.some(o=>o!==c&&(edge==='start'?follows(o,c,fps):follows(c,o,fps)));
 // wanted: [{clip, from, to}] with times in seconds of the recording. Answers whole frames, sorted and apart.
 // `within` keeps every cut between two frames of the timeline.
 function plan(data,wanted,within=null){
  const fps=M.rate(data.rate),found=[];
  for(const w of wanted){
   const c=M.get(data.clips,w.clip);
   M.require(c,'This clip is no longer in the movie.');
   M.require(!c.reverse,'Words cannot cut a clip that plays backward.');
   const s=shade(c,w.from,w.to,fps);if(!s)continue;
   let lo=Math.ceil(s.lo-NEAR),hi=Math.floor(s.hi+NEAR);
   if(hi<=lo)continue;
   if(lo-c.at===1&&!goesOn(data,c,'start',fps))lo=c.at;
   if(M.end(c)-hi===1&&!goesOn(data,c,'end',fps))hi=M.end(c);
   if(within){lo=Math.max(lo,within[0]);hi=Math.min(hi,within[1]);}
   if(hi>lo)found.push({lo,hi});
  }
  found.sort((a,b)=>a.lo-b.lo);
  const out=[];
  // One frame between two cuts would only flash up.
  for(const f of found){const last=out.at(-1);if(last&&f.lo-last.hi<=1)last.hi=Math.max(last.hi,f.hi);else out.push(f);}
  return out;
 }
 const frames=cuts=>cuts.reduce((n,c)=>n+c.hi-c.lo,0);
 // Last to first, so that no cut moves the next one.
 function apply(data,cuts){
  const prior=new Set(data.clips.map(c=>c.id));
  for(const c of [...cuts].reverse())M.splice(data,c.lo,c.hi,c.lo-c.hi);
  // Shared edits append newly split clips, while splice places them beside the
  // originals. Keep both editors in the same order without changing any timing.
  const kept=[],made=[];
  for(const c of data.clips)(prior.has(c.id)?kept:made).push(c);
  if(made.length)data.clips=kept.concat(made);
 }
 // Where a frame of before is after the cuts. One that is gone comes to its join.
 function after(cuts,frame){let gone=0;for(const c of cuts){if(frame>=c.hi)gone+=c.hi-c.lo;else{if(frame>c.lo)gone+=frame-c.lo;break;}}return frame-gone;}
 // Other sound under a cut: which clips a person can hear there, without the ones being cut.
 function under(data,cuts,own){
  const solo=data.tracks.some(t=>t.solo),tracks=new Map(data.tracks.map(t=>[t.id,t])),assets=new Map(data.assets.map(a=>[a.id,a]));
  return data.clips.filter(c=>{
   const t=tracks.get(c.track);
   return !own.has(c.id)&&t&&!c.mute&&!t.mute&&!c.detached&&(!solo||t.solo)&&c.speed!==0&&assets.get(c.asset)?.audio?.length&&cuts.some(k=>c.at<k.hi&&M.end(c)>k.lo);
  }).map(c=>({id:c.id,music:tracks.get(c.track).role==='music'}));
 }
 return {plays,place,shade,follows,plan,frames,apply,after,under};
})();
if(typeof module!=='undefined'&&module.exports)module.exports=timeCuts;
