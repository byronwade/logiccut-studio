'use strict';
const assert=require('node:assert/strict');
const P=require('../studio-ui/placement.js');
const prop={name:'Figure',position:[0,0,1],rotation:[0,0,0],size:[1,1,1],spin:[0,0,0]};
const actor={name:'Pip',position:[-1.15,0,0],rotation:[0,0,0],scale:.75};
const rows=P.direct(prop,'Rise half a meter, then spin once',24,4);
const check={...prop,poses:rows};
assert.deepEqual(rows.map(r=>[r.frame,r.position[2],r.rotation[2]]),[[1,1,0],[48,1.5,0],[96,1.5,360]]);
assert.deepEqual(P.sample(check,72).rotation,[0,0,180]);
assert.strictEqual(P.sample(check,0),rows[0]);
assert.strictEqual(P.sample(check,106),rows[2]);
let poses=P.change(check,96,{op:'set',frame:72,value:{position:[1,0,0],curve:'hold'}});
assert.deepEqual(P.sample({...prop,poses},88).position,[1,0,0]);
assert.deepEqual(P.sample({...prop,poses},96).position,[0,0,1.5]);
assert.throws(()=>P.change({...prop,poses},96,{op:'move',frame:72,to:48}));
assert.deepEqual(P.change({...prop,poses},96,{op:'remove',frame:72}),rows);
poses=P.change(check,96,{op:'copy',frame:48,to:12});
assert.deepEqual(poses.map(p=>p.frame),[1,12,48,96]);
const cloned=structuredClone(poses);
for(const k of cloned)k.position[0]+=.34;
assert.equal(cloned[1].position[0],.34);
assert.equal(cloned[2].position[0],.34);
for(const field of ['position','rotation','size'])assert.notStrictEqual(cloned[1][field],cloned[2][field]);
const person={...actor,poses:P.direct(actor,'Slide right 1 m then pulse twice',24,4)};
assert.equal(person.poses.length,6);
assert.ok(Math.abs(P.sample(person,48).position[0]+.15)<.0001);
assert.equal(P.sample(person,60).scale,.885);
assert.throws(()=>P.direct(prop,'Shrink 200%',24,4));
assert.throws(()=>P.change(check,96,{op:'set',frame:42,value:{position:[90,1,1]}}));
assert.throws(()=>P.validate(prop,96,[{...rows[1],asset:'unrelated'}]));
assert.throws(()=>P.validate(prop,96,[...rows,rows[1]]));
const d={objects:[structuredClone(check)],actors:[person]};
P.retime(d,12,f=>Math.round(1+(f-1)*11/95));
assert.deepEqual(d.objects[0].poses.map(r=>r.frame),[1,6,12]);
assert.deepEqual(d.actors[0].poses.map(r=>r.frame),[1,6,8,9,11,12]);
assert.throws(()=>P.retime(d,4,()=>1));
// A held pose jumps on the frame it reaches its next key. Exercise both
// actors and props, including keyless time before and after the authored span.
let mirrored=0;
for(const item of [prop,actor])for(let pattern=0;pattern<64;pattern++){
 const track={...item,poses:[3,8,15,22,40].map((frame,i)=>P.key(item,frame,{
  position:[i*.5,-i*.3,i*.14],rotation:[i*30,i*-12,i*352],
  curve:['smooth','linear','hold'][Math.floor(pattern/3**i)%3],
  ...(item.size?{size:[1+i*.2,1+i*.12,1+i*.15]}:{scale:.7+i*.24})
 }))};
 const before=structuredClone(track);
 const reversed={...item,poses:P.direct(track,'Reverse it',12,4)};
 P.validate(reversed,48);
 assert.deepEqual(track,before);
 const components=p=>[...p.position,...p.rotation,...(p.size||[p.scale])];
 for(let frame=1;frame<=48;frame++){
  const forward=components(P.sample(track,frame));
  const backward=components(P.sample(reversed,49-frame));
  assert.ok(forward.every((x,i)=>Math.abs(x-backward[i])<1e-8),'Mirrored frame '+frame+' in track '+pattern);
  mirrored++;
 }
}
assert.equal(mirrored,6144);
const end=(text,item=prop)=>P.direct(item,text,12,4).at(-1);
assert.equal(end('Spin half a turn').rotation[2],180);
assert.equal(end('Rotate on x half a turn').rotation[0],180);
assert.equal(end('Turn left').rotation[2],45);
assert.equal(end('Turn right').rotation[2],-45);
assert.equal(end('Turn around').rotation[2],180);
assert.equal(end('Turn right 90 degrees').rotation[2],-90);
assert.equal(end('Spin twice').rotation[2],720);
assert.deepEqual(end('Grow 20%').size,[1.2,1.2,1.2]);
assert.deepEqual(end('Grow by 20%').size,[1.2,1.2,1.2]);
assert.deepEqual(end('Shrink to 20%').size,[.2,.2,.2]);
assert.deepEqual(end('Shrink by 20%').size,[.8,.8,.8]);
assert.equal(end('Scale to 20%',actor).scale,.15);
assert.throws(()=>end('Scale to 0%'));
assert.throws(()=>end('Do not move left'));
assert.throws(()=>end("Don't spin"));
assert.throws(()=>end('Spin without moving'));
const denseHolds={...prop,poses:Array.from({length:120},(_,i)=>P.key(prop,1+3*i,{curve:'hold',rotation:[i,0,0]}))};
assert.throws(()=>P.direct(denseHolds,'Reverse it',24,15),/120/);
assert.equal(denseHolds.poses.length,120);
console.log('Mirrored placement samples checked:',mirrored);
const dense=Array.from({length:56},(_,i)=>({...structuredClone(i<48?prop:actor),poses:Array.from({length:120},(_,j)=>P.key(i<48?prop:actor,1+j*3,{rotation:[0,j*10,i*j]}))}));
const batches=[];
let sum=0;
for(let pass=0;pass<20;pass++){
 const start=performance.now();
 for(let frame=1;frame<=360;frame++)for(const item of dense)sum+=P.sample(item,frame).rotation[1];
 batches.push((performance.now()-start)/360);
}
assert.ok(sum>0);
batches.sort((a,b)=>a-b);
console.log('Transform sampling: 48 objects, 8 characters, 120 keys each. Median ms per frame on CPU:',batches[10].toFixed(4));
console.log('Directions, interpolation, pose shape, duplicates, retime, transform validation passed.');
