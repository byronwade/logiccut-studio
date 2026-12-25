'use strict';
// One frame clock drives object, parent, character root, audio and camera.
// Keys are local to their parent. A full turn keeps its unwrapped angle.
const placementScore=(()=>{
 const copy=structuredClone;
 const finite=(v,a,b)=>Number.isFinite(v)&&v>=a&&v<=b;
 const vector=(v,a,b)=>Array.isArray(v)&&v.length===3&&v.every(x=>finite(x,a,b));
 const round=x=>Math.round(x*100000)/100000;
 const curves=['smooth','linear','hold'];
 const shape=v=>Array.isArray(v.size);
 const valid=(v,actor)=>vector(v?.position,-10,10)&&vector(v.rotation,-36000,36000)
  &&(actor?finite(v.scale,.05,4):vector(v.size,.01,8));
 function validate(item,total,poses=item.poses||[]){
  if(!Array.isArray(poses)||poses.length>120)throw Error('Use up to 120 transform keys per layer.');
  let at=0;
  const actor=!shape(item);
  const names=['frame','position','rotation','curve',actor?'scale':'size'];
  for(const key of poses){
   if(!valid(key,actor)||Object.keys(key).some(n=>!names.includes(n))||!Number.isInteger(key.frame)||key.frame<=at||key.frame>total||!curves.includes(key.curve??'smooth'))
    throw Error('Keep each transform inside this shot. Use one key at a time on each frame.');
   at=key.frame;
  }
  return true;
 }
 function index(keys,f){
  let lo=0,hi=keys.length;
  while(lo<hi){const m=(lo+hi)>>>1;if(keys[m].frame<f)lo=m+1;else hi=m;}
  return lo;
 }
 function sample(item,f){
  const list=item.poses;if(!list?.length)return item;
  const i=index(list,f);
  if(!i||list[i]?.frame===f)return list[i];
  const a=list[i-1],b=list[i];if(!b||a.curve==='hold')return a;
  const t=(f-a.frame)/(b.frame-a.frame),s=a.curve==='linear'?t:t*t*(3-2*t);
  const lerp=(a,b)=>a+(b-a)*s;
  const triple=(a,b)=>[lerp(a[0],b[0]),lerp(a[1],b[1]),lerp(a[2],b[2])];
  const value={position:triple(a.position,b.position),rotation:triple(a.rotation,b.rotation),curve:a.curve||'smooth'};
  if(shape(item))value.size=triple(a.size,b.size);else value.scale=lerp(a.scale,b.scale);
  return value;
 }
 function key(item,f,patch={}){
  const v={...sample(item,f),...patch};
  return {frame:f,curve:v.curve??'smooth',position:[...v.position],rotation:[...v.rotation],
   ...(shape(item)?{size:[...v.size]}:{scale:v.scale})};
 }
 function change(item,total,operation){
  const f=operation.frame,poses=(item.poses||[]).slice(),i=index(poses,f);
  if(!Number.isInteger(f)||f<1||f>total)throw Error('Choose a frame inside the shot.');
  const found=poses[i]?.frame===f;
  if(!found&&operation.op!=='set')throw Error('This key has moved. Select it again.');
  if(operation.op==='set'){
   poses.splice(i,found?1:0,key(item,f,operation.value));
  }else if(operation.op==='move'||operation.op==='copy'){
   const to=operation.to;
   if(to===f)return poses;
   const k={...copy(poses[i]),frame:to};
   if(operation.op==='move')poses.splice(i,1);
   const slot=index(poses,to);
   if(poses[slot]?.frame===to)throw Error('Another key already uses that frame.');
   poses.splice(slot,0,k);
  }else if(operation.op==='remove')poses.splice(i,1);
  else throw Error('Choose a transform key operation.');
  validate(item,total,poses);
  return poses;
 }
 function patch(item,total,f,value){
  if(item.poses?.length)item.poses=change(item,total,{op:'set',frame:f,value});
  else Object.assign(item,value);
 }
 function retime(draft,count,frame){
  for(const group of [draft.objects,draft.actors])for(const object of group||[]){
   const n=object.poses?.length;
   if(!n)continue;
   if(n>count)throw Error('The new duration has fewer frames than transform keys. Increase it, or remove keys first.');
   let first=1;
   object.poses=object.poses.map((k,i)=>{
    const at=Math.max(first,Math.min(count-(n-1-i),frame(k.frame)));
    first=at+1;
    return {...k,frame:at};
   });
   validate(object,count);
  }
 }
 const verbs=/\b(?:spin|turn|rotate|rise|lift|float|bob|bounce|fall|land|drop|grow|pulse|shrink|slide|move|drift|go|come|enter|tilt|jump|push|roll|scale|zoom|back to start)\b/;
 function direct(item,phrase,fps,seconds,frame=1){
  const source=phrase.trim().toLowerCase().replace(/[.!?]+$/,'').replace(/\b(one|two|three|four|five|six|half)\b/g,w=>({one:1,two:2,three:3,four:4,five:5,six:6,half:.5})[w]).replace(/0\.5\s+(?:a|an)\s+(?=met|turn|revolution)/g,'0.5 ');
  if(/\b(?:not|don['’]?t|never|avoid|without|stop|cancel|instead of)\b/.test(source))throw Error('No movement changed. Describe only the movement to apply.');
  const total=seconds*fps;
  const revisions=item.poses||[];
  if(/^(?:play |run )?(?:it |that )?(?:backward|backwards|in reverse|reverse|reverse it)$/.test(source)&&revisions.length>1){
   const reversed=[];
   for(let i=revisions.length-1;i>=0;i--){
    const current=revisions[i],prior=revisions[i-1],at=total-current.frame+1;
    const curve=(prior||revisions.at(-1)).curve||'smooth';
    reversed.push({...copy(current),frame:at,curve});
    // A held jump originally lands on the last frame of the span. In reverse
    // it must jump on the next frame.
    if(curve==='hold'&&prior&&current.frame-prior.frame>1){
     reversed.push({...copy(prior),frame:at+1,curve:'hold'});
    }
   }
   validate(item,total,reversed);
   return reversed;
  }
  const parts=source.split(/\s*(?:,\s*(?:and\s+)?then|\bthen\b|;)\s*/).filter(Boolean);
  if(!parts.length||parts.length>10||parts.some(p=>!verbs.test(p)))throw Error('Try “rise 0.5 m, then spin once” or Plan with AI for another direction.');
  const fromHere=/\b(?:from here|from this frame|at the playhead|starting here)\b/.test(source);
  const start=fromHere?frame:1;
  const explicit=parts.map(s=>Number(s.match(/(\d*\.?\d+)\s*(?:seconds?|secs?|s)\b/)?.[1])||0);
  const known=explicit.reduce((a,v)=>a+(v?Math.round(v*fps):0),0),unknown=explicit.filter(v=>!v).length;
  const budget=total-start+1;
  if(known+unknown*2>budget||budget<2)throw Error('This direction needs more frames. Increase the take length or shorten the movement.');
  let next=key(item,start),used=0;
  const output=fromHere?revisions.filter(k=>k.frame<frame):[];
  output.push(next);
  for(let i=0;i<parts.length;i++){
   const segment=parts[i];
   const span=explicit[i]?Math.round(explicit[i]*fps):Math.floor((budget-known)/unknown)+(used++<(budget-known)%unknown?1:0);
   if(span<2)throw Error('Each move needs at least two frames.');
   const end=next.frame+span-(i?0:1),first=next;
   const amount=segment.match(/(\d*\.?\d+)\s*(cm|m|met(?:er|re)s?|centimet(?:er|re)s?)\b/);
   const distance=amount?Number(amount[1])*(amount[2].startsWith('c')?.01:1):.57;
   let target={...copy(first),frame:end};
   let actions=0;
   if(/\b(?:spin|turn|rotate|roll|tilt)\b/.test(segment)){
    const axis=/\b(?:x|pitch|tilt)\b/.test(segment)?0:/\b(?:y|roll)\b/.test(segment)?1:2;
    const turns=segment.match(/(\d*\.?\d+)\s*(?:turns?|times|revolutions?)\b/)?.[1];
    const fallback=turns!==undefined?360*Number(turns):/\btwice\b/.test(segment)?720:/\bonce\b/.test(segment)?360:/\bturn around\b/.test(segment)?180:/\b(?:tilt|turn|rotate)\b/.test(segment)?45:360;
    const degrees=Number(segment.match(/(-?\d*\.?\d+)\s*(?:°|degrees?|deg)/)?.[1]??fallback);
    target.rotation[axis]=round(first.rotation[axis]+degrees*(/\b(?:clockwise|cw|right)\b/.test(segment)?-1:1));
    first.curve=/\b(?:ease|smooth|slowly)\b/.test(segment)?'smooth':'linear';actions++;
   }
   if(/\b(?:move|slide|drift|go|enter|come|push|lift|rise|drop|land|fall)\b/.test(segment)){
    const dir=segment.match(/\b(left|right|up|down|forward|back|toward|away|lift|rise|drop|land|fall)\b/)?.[1];
    if(!dir)throw Error('Choose a direction, like “slide right 1 m”.');
    const axis=['left','right'].includes(dir)?0:['forward','toward','back','away'].includes(dir)?1:2;
    const sign=['left','down','drop','fall','land','forward','toward'].includes(dir)?-1:1;
    if(/\bfrom (?:the )?(?:left|right)\b/.test(segment)&&!i)first.position[axis]=round(first.position[axis]+sign*(amount?distance:2.8));
    else target.position[axis]=round(target.position[axis]+sign*distance);
    actions++;
   }
   const scale=Number(segment.match(/(\d*\.?\d+)\s*%/)?.[1]);
   function scaled(v,s){
    if(shape(item))v.size=first.size.map(n=>round(n*s));else v.scale=round(first.scale*s);
   }
   if(/\b(?:grow|shrink|zoom|scale)\b/.test(segment)){
    const shrink=/\bshrink\b/.test(segment),relative=/\bby\b/.test(segment)||!/\bto\b/.test(segment)&&/\b(?:grow|shrink)\b/.test(segment);
    let factor=shrink?1/1.3:1.3;
    if(Number.isFinite(scale))factor=relative?1+(shrink?-scale:scale)/100:scale/100;
    scaled(target,factor);actions++;
   }
   if(/\b(?:float|bounce|bob|jump|pulse)\b/.test(segment)){
    const count=/\btwice\b/.test(segment)?2:Math.min(8,Number(segment.match(/(\d+)\s*(?:times|bounces)/)?.[1])||1);
    const bounce=/\b(bounce|jump)\b/.test(segment);
    if(end-first.frame<2*count)throw Error('Give the bounce a little more time.');
    const pair={...item,poses:[first,target]};
    for(let j=1;j<count*2;j++){
     const f=Math.round(first.frame+(end-first.frame)*j/(count*2)),k=key(pair,f,{curve:'smooth'});
     if(j%2){
      if(/\bpulse\b/.test(segment))scaled(k,scale?1+scale/100:1.18);
      else k.position[2]=round(k.position[2]+distance*(bounce?.66**Math.floor(j/2):1));
     }
     output.push(k);
    }
    actions++;
   }
   if(/\bback to start\b/.test(segment))target={...copy(output[0]),frame:end};
   else if(!actions)throw Error('Choose a movement or plan it with AI.');
   if(/\b(?:ease|smooth)\b/.test(segment))first.curve='smooth';
   if(/\blinear\b/.test(segment))first.curve='linear';
   output.push(target);next=target;
  }
  validate(item,total,output);
  return output;
 }
 return {sample,change,key,patch,validate,retime,direct,curves,verbs};
})();
if(typeof module==='object'&&module.exports)module.exports=placementScore;
