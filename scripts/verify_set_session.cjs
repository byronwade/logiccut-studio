// Project and save order for the 3D set editor. No WebGL, files or network.
const assert=require('node:assert/strict'),path=require('node:path');
const kit=require(path.join(__dirname,'../studio-ui/editable-session.js'));
const uid=n=>'00000000-0000-4000-8000-'+String(n).padStart(12,'0');
function server(){
 let stamp=100;const calls=[];
 const doc={document:uid(1),active:uid(2),generation:uid(99),history:[{revision:uid(2),parent:null}],layers:[[-1,0,0,0,0]],clips:[[0,2]]};
 let room=9;
 const reply=x=>structuredClone({...doc,room,...x});
 let gate=null;
 const invoke=(op,args)=>{
  calls.push(op);
  if(op==='pick_model')return Promise.resolve({format:'glb',ticket:uid(5)});
  if(op==='open_glb_set'||op==='inspect_glb_set')return Promise.resolve(reply());
  if(args.generation!==doc.generation)return Promise.reject(Error('This set changed.'));
  if(op==='read_glb_view')return Promise.resolve(reply({view:{clip:args.clip,geometry:args.geometry,scene:0}}));
  if(op==='edit_glb_set'){
   const revision=uid(++stamp);doc.history.push({revision,parent:doc.active});doc.active=revision;doc.generation=uid(++stamp);
   room--;
  }else if(op==='fork_glb_set'){
   const revision=uid(++stamp);Object.assign(doc,{document:uid(++stamp),active:revision,history:[{revision,parent:null}],generation:uid(++stamp)});room=9;
  }else if(op==='restore_glb_set'){doc.active=args.revision;doc.generation=uid(++stamp);}
  const value=reply();
  return gate?gate.then(()=>value):Promise.resolve(value);
 };
 return {doc,calls,invoke,fill(){room=0;},hold(){let go;gate=new Promise(r=>go=r);return()=>{gate=null;go();};}};
}
(async()=>{
 const host=server(),s=kit.create(host.invoke);
 await s.open();
 // A project switch in the same moment must find the edit already on its way.
 const release=host.hold(),edit=s.edit([{node:0}],0);
 assert.equal(host.calls.at(-1),'edit_glb_set');
 assert.equal(s.busy(),true);
 await assert.rejects(()=>s.edit([{node:0}],0),/Finish saving/);
 let drained=false;const wait=s.flush().then(()=>drained=true);
 await Promise.resolve();assert.equal(drained,false);
 release();await edit;await wait;
 assert.equal(s.head().history.length,2);
 const first=s.parent();await s.restore(first,0);
 assert.equal(s.head().active,first);assert.equal(s.child(),host.doc.history[1].revision);
 // Another window changed the set. The old one is refused and keeps its place.
 host.doc.generation=uid(900);
 await assert.rejects(()=>s.edit([{node:0}],0),/changed/);
 assert.equal(host.doc.history.length,2);
 // A full history continues in a new set instead of refusing the change.
 const full=server(),long=kit.create(full.invoke);
 await long.open();full.fill();await long.restore(uid(2),0);
 assert.equal(long.room(),0);
 await long.edit([{node:0}],0);
 assert.deepEqual(full.calls.slice(-3),['fork_glb_set','edit_glb_set','read_glb_view']);
 assert.notEqual(long.head().document,uid(1));assert.equal(long.head().history.length,2);assert.equal(long.room(),8);
 assert.ok(long.parent());assert.equal(long.stamp({}).document,long.head().document);
 // Saved references carry IDs and numbers only.
 const kept=kit.reference({document:uid(1),revision:uid(2),clip:0,seconds:1,path:'C:/x.glb',name:'x'});
 assert.ok(!('path' in kept)&&!('name' in kept));
 assert.equal(kit.reference({document:'../x'}),null);
 s.dispose();await assert.rejects(()=>s.edit([{node:0}],0));
 console.log('3D set session: ok');
})().catch(e=>{console.error(e);process.exitCode=1;});
