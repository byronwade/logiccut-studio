// Small data-only regression checks. No WebGL, devices or network.
const fs=require('node:fs'),path=require('node:path'),vm=require('node:vm'),assert=require('node:assert/strict');
const root=process.argv[2]||path.join(__dirname,'../studio-ui');
const load=(f)=>fs.readFileSync(path.join(fs.existsSync(path.join(root,f))?root:path.join(__dirname,'../studio-ui'),f),'utf8');
const env={structuredClone,crypto:require('node:crypto').webcrypto,native:null};
const {setEditor,setBuilder,motionScore}=vm.runInNewContext(['choreography.js','placement.js','set-editor.js','set-builder.js'].map(load).join('\n')+'\n;({setEditor,setBuilder,motionScore});',env);
const source={fps:24,width:1920,seconds:4};
const pairs=['Two robots at night with a spinning halo. One waves while the other bows.','A gallery with three actors and a slow camera push.','A character walking in and waving in the desert at sunrise.','A display with a revolving crystal in a gallery.'];
const save=x=>JSON.stringify(x);
const copy=x=>JSON.parse(save(x));
(async()=>{
 const samples=await Promise.all(pairs.map(q=>setBuilder.generate(q,source)));
 for(const v of samples){
  const ids=new Set();
  for(const o of v.objects){
   if(o.parent)assert.ok(ids.has(o.parent));
   assert.ok(!ids.has(o.id));ids.add(o.id);
   assert.ok(o.size.every(n=>n>=.01&&n<=8));
  }
  assert.ok(v.objects.length<=48);
 }
 const draft=samples[0],before=save(draft);
 assert.deepEqual(copy(draft.actors.map(p=>p.sequence[0].action)),['wave','bow']);
 const selected=setEditor.extract(draft,0),next=motionScore.direct(selected,'Jump twice then look at camera.',selected.sequence[0].id);
 assert.ok(next);
 const after=setEditor.replace(draft,0,next.draft);
 assert.equal(before,save(draft));
 assert.equal(save(draft.actors[1]),save(after.actors[1]));
 assert.equal(save(draft.objects),save(after.objects));
 assert.equal(after.actors[0].sequence.at(-1).action,'look');
 assert.ok(after.seconds*after.fps>=after.actors[1].sequence.at(-1).end);
 const res=setEditor.retime(draft,6,30);
 assert.equal(res.draft.actors[0].sequence[0].end,180);
 assert.equal(res.draft.actors[1].sequence[0].end,180);
 assert.equal(samples[1].actors.length,3);assert.equal(samples[1].camera,'push');
 assert.equal(samples[2].actors[0].sequence[0].gesture.action,'wave');
 assert.equal(samples[3].actors.length,0);
 if(process.argv[3])fs.writeFileSync(process.argv[3],JSON.stringify(samples));
 console.log('Verified four generated sets, hierarchy and two independent actors, scoped revision and all-track retiming.');
})().catch(e=>{console.error(e);process.exitCode=1;});
