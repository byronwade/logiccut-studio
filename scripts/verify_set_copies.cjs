// A copied project revises an older animated set. The first project must keep
// its version, camera and time. No WebGL, files or network.
const assert=require('node:assert/strict'),path=require('node:path');
const kit=require(path.join(__dirname,'../studio-ui/editable-session.js'));
const uid=n=>'00000000-0000-4000-8000-'+String(n).padStart(12,'0');
function library(){
 let stamp=0;const next=()=>uid(++stamp),sets=new Map(),calls=[];
 const add=()=>{const revision=next(),doc={document:next(),active:revision,generation:next(),history:[{revision,parent:null}],layers:[[-1,0,0,0,0]],clips:[[0,8],[0,8]]};
  sets.set(doc.document,doc);return doc;};
 const reply=(doc,x)=>structuredClone({...doc,room:9,...x});
 async function invoke(op,args){
  calls.push(op);
  if(op==='pick_model')return {format:'glb',ticket:next()};
  if(op==='open_glb_set')return reply(add());
  const doc=sets.get(args.document);assert.ok(doc,'Unknown set');
  if(op==='inspect_glb_set')return reply(doc);
  if(args.generation!==doc.generation)throw Error('This set changed.');
  if(op==='read_glb_view')return reply(doc,{view:{clip:args.clip,geometry:args.geometry,scene:0}});
  if(op==='fork_glb_set'){assert.ok(doc.history.some(v=>v.revision===args.revision));return reply(add());}
  if(op==='edit_glb_set'){const revision=next();doc.history.push({revision,parent:doc.active});doc.active=revision;}
  else if(op==='restore_glb_set')doc.active=args.revision;
  else throw Error(op);
  doc.generation=next();return reply(doc);
 }
 return {sets,calls,invoke};
}
const change=[{node:0}],eye=[1,2,3],target=[0,0,0];
(async()=>{
 const host=library(),view={clip:1,seconds:3.5,camera:4,eye,target};
 // The first project makes a version, is copied, then carries on to a newer one.
 const first=kit.create(host.invoke);await first.open();
 await first.edit(change,1);const copied=first.stamp({...view,seconds:1});
 await first.edit(change,1);const kept=first.stamp(view);
 const source=host.sets.get(kept.document),before=JSON.stringify(source);

 const other=kit.create(host.invoke),opened=await other.open(copied);
 assert.notEqual(opened.document,kept.document);
 assert.deepEqual([opened.clip,opened.seconds,opened.camera,opened.eye],[1,1,4,eye]);
 assert.equal(JSON.stringify(source),before);
 await other.edit(change,1);await other.restore(other.parent(),1);await other.edit(change,0);
 assert.equal(JSON.stringify(source),before);
 // The copy remembers its own set, so opening it again makes no more of them.
 const count=host.sets.size,own=other.stamp({...view,seconds:6,camera:7,clip:0});
 assert.equal((await kit.create(host.invoke).open(own)).document,opened.document);
 assert.equal(host.sets.size,count);

 // Reopen the first project: same set, version, clip, camera and time, with undo.
 host.calls.length=0;
 const again=kit.create(host.invoke);
 assert.deepEqual(await again.open(kept),kept);
 assert.ok(!host.calls.includes('fork_glb_set')&&again.parent());
 // It was open the whole time, and its next change is still accepted.
 await first.edit(change,1);assert.equal(first.head().history.length,4);

 // Copied without a newer version, both projects share the set until one changes
 // it. The first keeps its take, camera and time, and starts a new undo list.
 const pair=library(),a=kit.create(pair.invoke);await a.open();await a.edit(change,1);
 const shared=a.stamp(view),b=kit.create(pair.invoke);
 assert.equal((await b.open(shared)).document,shared.document);
 await b.edit(change,1);
 const back=kit.create(pair.invoke),place=await back.open(shared);
 assert.deepEqual({...place,document:0,revision:0},{...shared,document:0,revision:0});
 assert.notEqual(place.document,shared.document);assert.equal(back.parent(),null);
 console.log('3D set copies: ok');
})().catch(e=>{console.error(e);process.exitCode=1;});
