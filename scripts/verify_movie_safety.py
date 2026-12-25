"""Document-boundary checks using the actual Clip and Timeline routines.

Pure Node tests. No FFmpeg, network, input devices or native window.
"""
from __future__ import annotations

import argparse
import json
from pathlib import Path
import subprocess

TESTS = r"""
const fs=require('node:fs'),path=require('node:path'),assert=require('node:assert/strict');
const source=process.argv[1];
const timelineText=fs.readFileSync(path.join(source,'timeline.js'),'utf8');
const movieText=fs.readFileSync(path.join(source,'movie.js'),'utf8');
async function clips(){

const empty=()=>{};
const pool=new Map(),state={room:'edit',clipPath:''},native=null;
const node=()=>({dataset:{},style:{setProperty:empty},classList:{toggle:empty},clientWidth:400,
 value:'',textContent:'',setAttribute:empty,getAttribute:()=>null,hasAttribute:()=>false,
 children:[],pause:empty,focus:empty,append(...nodes){this.children.push(...nodes);},replaceChildren(...nodes){this.children=nodes;}});
const $=name=>{if(!pool.has(name))pool.set(name,node());return pool.get(name);};
const button=node,clipTime=String,setText=empty,clipPosition=empty,baseName=p=>p.split('/').at(-1),deskGlyph=empty,
 videoIcon='',clipWave='',cancelAnimationFrame=empty,clearTimeout=empty;
let touches=0;
const projectDesk={touch(){touches++;}},restored=new Map();
const grading={restore(path,data){restored.set(path,data);}};
let markerRoot=null;
const modal=(_name,body)=>{body.isConnected=true;markerRoot=body;$('modalBackdrop').hidden=false;};
const instrumented=timelineText.replace(' return {serialize,restore,rememberGrade,drain,action,',' return {manageMarkers,serialize,restore,rememberGrade,drain,action,');
const code=Function('$','node','state','native','projectDesk','button','clipTime','setText','clipPosition','baseName',
 'deskGlyph','videoIcon','clipWave','cancelAnimationFrame','clearTimeout','grading','modal',instrumented+'\nreturn timeline;');
const t=code($,node,state,native,projectDesk,button,clipTime,setText,clipPosition,baseName,
 deskGlyph,videoIcon,clipWave,cancelAnimationFrame,clearTimeout,grading,modal);
const open=(path,duration=20)=>{
 t.detach();
 state.clipPath=path;
 $('logiccutFile').value=path;
 Object.assign($('clipPlayer'),{duration,currentTime:0,videoWidth:0,videoHeight:0});
 t.load();
};
const sample='C:/media/session.wav';
const grade={exposure:.5,contrast:.15,saturation:1,tint:0,temperature:.1,look:'cool'};
open(sample);assert.equal(t.serialize(),null);
await t.action({op:'range',start:3.125,end:15.375});
await t.action({op:'marker',time:4.35,name:'Intro'});
await t.action({op:'marker',time:9.4,name:'Interview'});
assert.equal(touches,3);
t.manageMarkers();
markerRoot.children[0].children[1].value='Skip this draft';
let blocked=false;
try{t.drain();}catch{blocked=true;}
assert(blocked);
$('modalBackdrop').hidden=true;
t.drain();
assert.equal(t.description().markers[0].name,'Intro');
t.rememberGrade('C:/media/show.mp4',grade);
assert.equal(touches,4);
const first=t.serialize();
assert.equal(first.items.length,1);assert.equal(first.grades.length,1);
assert.equal(first.items[0].markers[1].name,'Interview');
assert(!JSON.stringify(first).includes('peaks'));
await t.action({op:'undo'});assert.equal(t.serialize().items[0].markers.length,1);
await t.action({op:'redo'});assert.equal(t.serialize().items[0].markers.length,2);
for(let i=0;i<34;i++){
 open('C:/media/angle'+i+'.wav');await t.action({op:'range',start:1,end:2});
}
assert.equal(t.serialize().items.length,35);
open(sample);assert.equal(t.description().markers.length,2);assert.equal(t.description().start,3.125);
const saved=JSON.parse(JSON.stringify(t.serialize()));
const before=touches;
t.restore(null);
assert.equal($('recentList').children.length,0);assert.equal(t.serialize(),null);
open(sample);
assert.equal(t.description().markers.length,0);
assert.equal(t.description().marked,false);
t.restore(saved);
assert.equal($('recentList').children.length,0);
assert.equal(restored.get('C:/media/show.mp4').exposure,.5);assert.equal(touches,before);
open(sample,2);
assert.equal(t.description().markers.length,0);assert.equal(t.description().end,2);
open(sample);
assert.equal(t.description().end,15.375);assert.equal(t.description().markers[1].name,'Interview');
t.drain();
const bad={format:'logiccut.clip-decisions/1',items:[{path:'https://example.test/private'}],grades:[{path:'//share/out.mp4',grade}]};
restored.clear();t.restore(bad);assert.equal(restored.size,0);assert.equal(t.serialize().items.length,0);
assert.equal(t.serialize().preserved.items.length,1);
const future={format:'logiccut.clip-decisions/2',extra:true};
t.restore(future);assert(t.serialize().preserved.extra);
return {persisted:saved.items.length,markers:first.items[0].markers.length,grade:first.grades[0].grade.look,projectBoundary:true,cancelledMarker:true};

}
async function save(){

const section=(begin,end)=>{
 const start=movieText.indexOf(begin),limit=movieText.indexOf(end,start+1);
 if(start<0||limit<=start)throw Error('Missing section '+begin);
 return movieText.slice(start,limit);
};
const edited=section(' async function restoreLinks(movie){',' async function importProject(path){')+section(' let choosing=',' function validPath(')+section(' function inlineText(key){',' function pictureStart(e){')+
 section(' async function importMedia(opts',' async function take(record){')+
 section(' async function submit(action,args){',' async function completed(id,')+
 section(' async function saveJob(id){',' function drawQueue(){');
const body="\nconst seq={data:{title:'Edited production'},busy:false,at:10};\nlet layerDrag=null,drag=null,pending=0,loading=null,dropQueue=Promise.resolve(),epoch=1;\nconst timeline={drain(){}};\nconst M={require(v,msg){if(!v)throw Error(msg);},clean:(s,n)=>s.slice(0,n),end:c=>c.at+c.n,patchClip(_d,k,changes){clip={...clip,...changes};}};\nM.validate=()=>{};\nconst entry=a=>({id:a.id,path:a.path}),fileTag=p=>p.toLowerCase();\nconst text={innerText:'Original',textContent:'Original',setAttribute(){},removeAttribute(){},focus(){},blur(){}};\nconst pool=new Map([['title',{content:text}]]),document={activeElement:null,createRange:()=>({selectNodeContents(){}})};\nconst window={getSelection:()=>({removeAllRanges(){},addRange(){}})};\nlet clip={id:'title',kind:'title',text:'Original',at:0,n:120,track:'upper'},edits=0;\nconst getTrack=()=>({locked:false}),getClip=k=>clip,safe=fn=>fn;\nfunction edit(_name,fn){fn(seq.data);edits++;}\nfunction pause(){}\nfunction selectClip(){}\nfunction showPicture(){}\nfunction releasePreview(){}\nconst native=true;\nlet resolve=null,running=false,linked=false;\nconst call=op=>op==='watch'?Promise.resolve({jobs:running?[{status:'running'}]:[]}):new Promise(done=>{resolve=done;});\nconst queueDrop=fn=>fn();\nconst handle=()=>{linked=true;};\nconst updateJob=()=>{};\nconst fail=async task=>{let failed=false;try{await task();}catch{failed=true;}assert(failed);};\ninlineText('title');\ntext.innerText='Edited title';\nawait drain();\nassert.equal(clip.text,'Edited title');assert.equal(edits,1);assert(!inlineDraft);\ninlineText('title');text.innerText='Discard';\ntext.onkeydown({key:'Escape',stopPropagation(){},preventDefault(){}});\nassert.equal(clip.text,'Edited title');assert.equal(edits,1);\nseq.busy=true;await fail(drain);seq.busy=false;\nconst select=importMedia();\nawait fail(drain);\nepoch++;\nresolve({paths:['C:/media/file.mp4']});\nawait fail(()=>select);assert(!linked);\nconst old=submit('render',{movie:{title:'At submission'}});\nawait fail(beforeClose);resolve({id:'job'});\nconst started=await old;assert.equal(started.title,'At submission');\nrunning=true;await fail(beforeClose);running=false;\nconst copying=saveJob('job');\nawait fail(beforeClose);resolve({saved:false});await copying;\nawait beforeClose();\ndropQueue=Promise.resolve().then(()=>{dropQueue=Promise.resolve();});\nawait fail(drain);await drain();\nconst a={id:'x',path:'C:/generated/A.mp4',size:9,modified:'1770000000000000000'};\nconst archive={assets:[a]};\nconst scope=restoreLinks(archive);\nresolve({entries:[{...a,grant:'fresh'}]});\nconst scoped=await scope;\nassert.equal(scoped.assets[0].grant,'fresh');\nassert(!archive.assets[0].grant);\nconst changed=restoreLinks(archive);\nresolve({entries:[{...a,modified:'1770000000000000001'}]});\nawait fail(()=>changed);\nconst moved=restoreLinks(archive);\nresolve({entries:[{...a,path:'C:/other/B.mp4'}]});\nawait fail(()=>moved);\nreturn {archiveGrant:true,drained:true,edits,stalePickerBlocked:!linked,activeCopy:true,exportGuard:true};\n";
const run=Function('assert','return (async()=>{'+edited+'\n'+body+'})();');
return await run(assert);

}
(async()=>{const result={...await clips(),...await save()};console.log(JSON.stringify(result));})()
 .catch(e=>{console.error(e.message);process.exitCode=1;});
"""

if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("--assets", type=Path, default=Path.cwd()/"studio-ui")
    options = ap.parse_args()
    run = subprocess.run(["node", "-e", TESTS, str(options.assets.resolve())], timeout=30,
                         stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, encoding="utf-8",
                         creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
    if run.returncode:
        raise RuntimeError(run.stderr[:1200])
    results = json.loads(run.stdout)
    if not results.get("drained") or results.get("persisted") != 35:
        raise AssertionError(results)
    print(json.dumps(results), flush=True)
