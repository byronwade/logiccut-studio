"""Compare with the original: the right source moment across several edited cuts.

Runs the desktop's own decision model. Expected frames are worked out by hand,
so a mistake shared by both directions still fails.
"""
import argparse
from pathlib import Path
import subprocess

TEST = r"""
'use strict';
const assert=require('node:assert/strict');
const M=require(process.argv[1]);
const id='12345678-abcd-4bcd-8bcd-123456789012',base='C:\\takes\\';
const asset=(name,n)=>({id:'a_'+name,name,path:base+name+'.mkv',kind:'video',fps:'30',nativeRate:'30/1',
 duration:n/30,width:192,height:108,audio:[{channels:2,rate:48000}]});
const files=['Program','Wide','Close'].map(n=>asset(n,300));
const layer=(name,file)=>({name,clips:[{path:file.path,start:0,in:0,duration:10,order:name==='Wide'?1:2}]});
const plan=()=>M.isolatedPlan({format:M.ISO,id,name:'Demo',width:192,height:108,fpsNum:30,fpsDen:1,duration:10,
 program:{path:files[0].path,start:0,in:0,duration:10,audioTracks:[1]},layers:[layer('Wide',files[1]),layer('Close',files[2])]},files);
const same=(a,b)=>assert.equal(JSON.stringify(a),JSON.stringify(b));

// A real camera starts between frames. An untouched layer still matches frame for frame.
for(const [num,den] of [[30,1],[24000,1001],[30000,1001],[60000,1001]])for(const start of [0,.0113,-.021,.4999])for(const at of [0,.0113,.021]){
 const fps=num/den,rate=den===1?String(num):num+'/'+den,own=files.map(f=>({...f,fps:rate,nativeRate:num+'/'+den,duration:300/fps+1}));
 const {movie,original}=M.isolatedPlan({format:M.ISO,id,name:'Demo',width:192,height:108,fpsNum:num,fpsDen:den,duration:300/fps,
  program:{path:own[0].path,start:0,in:0,duration:300/fps,audioTracks:[1]},
  layers:[{name:'Close',clips:[{path:own[2].path,start,in:at,duration:300/fps-1,order:1}]}]},own);
 for(let f=0;f<M.duration(original);f++)assert.equal(M.isoCompare(movie,f,original,null),f,[rate,start,at,f].join(' '));
}
{ // One recorded camera cut in three. Each piece is trimmed, moved or retimed.
 const {movie,original}=plan(),d=movie;
 const close=d.clips.find(c=>c.asset===files[2].id),wide=d.clips.find(c=>c.asset===files[1].id);
 M.remove(d,wide.id);
 const second=M.splitGroup(d,close.id,100),third=M.splitGroup(d,second,200);
 M.trim(d,close.id,20,80);M.move(d,close.id,0);          // shows 20-79 at 0-59
 M.trim(d,second,120,180);M.move(d,second,100);
 M.retime(d,second,2);                                   // shows 120,122.. at 100-129
 M.trim(d,third,210,270);M.move(d,third,150);
 M.patchClip(d,third,{reverse:true});                    // shows 269 down to 210 at 150-209
 M.validate(d,true);
 const before=[JSON.stringify(d),JSON.stringify(original)];
 // Edit frame, then the frame of the program that was on screen at that moment.
 const table=[[0,20],[37,57],[59,79],[100,120],[111,142],[129,178],[150,269],[180,239],[209,210]];
 for(const [at,program] of table){
  assert.equal(M.isoCompare(d,at,original,null),program,'Program at '+at);
  assert.equal(M.isoCompare(original,program,d,at),at,'Back to '+at);
 }
 // The program was moved while comparing: land on the cut that shows that moment.
 assert.equal(M.isoCompare(original,30,d,0),10);
 assert.equal(M.isoCompare(original,140,d,0),110);
 assert.equal(M.isoCompare(original,250,d,0),169);
 same(before,[JSON.stringify(d),JSON.stringify(original)]);
}
{ // Slow motion holds each frame. Going back lands where the person was.
 const {movie:d,original}=plan(),close=d.clips.find(c=>c.asset===files[2].id);
 M.trim(d,close.id,0,60);M.retime(d,close.id,.25);
 for(const [at,program] of [[0,0],[3,0],[4,1],[101,25],[102,25],[103,25],[239,59]]){
  assert.equal(M.isoCompare(d,at,original,null),program,'Slow '+at);
  assert.equal(M.isoCompare(original,program,d,at),at,'Slow back '+at);
 }
}
{ // A freeze frame shows one moment, however long it is held.
 const {movie:d,original}=plan(),close=d.clips.find(c=>c.asset===files[2].id);
 M.trim(d,close.id,90,150);M.retime(d,close.id,0);
 for(const at of [90,120,149]){
  assert.equal(M.isoCompare(d,at,original,null),90,'Freeze '+at);
  assert.equal(M.isoCompare(original,90,d,at),at,'Freeze back '+at);
 }
}
{ // Camera cuts: follow the camera on screen, not the topmost track.
 const {movie:d,original}=plan(),[wide,close]=[files[1],files[2]].map(f=>d.clips.find(c=>c.asset===f.id));
 M.trim(d,wide.id,10,260);M.move(d,wide.id,0);           // wide is 10 ahead
 M.trim(d,close.id,40,290);M.move(d,close.id,0);         // close is 40 ahead
 M.cameras(d,[wide.track,close.track],null,[{at:50,track:close.track},{at:100,track:wide.track}]);
 const before=JSON.stringify(d);
 for(const [at,program] of [[20,30],[60,100],[120,130]]){
  assert.equal(M.isoCompare(d,at,original,null),program,'Camera at '+at);
  assert.equal(M.isoCompare(original,program,d,at),at,'Camera back '+at);
 }
 // A selected clip counts only while it is on screen.
 assert.equal(M.isoCompare(d,20,original,close.id),30);
 assert.equal(JSON.stringify(d),before);
}
{ // A gap is shown where it is now, not where it was in the take.
 const rows=['Close','Wide'].map((name,i)=>({id:'s'+i,name:'Camera',clips:[{path:files[i?1:2].path,start:0,in:0,duration:i?10:5,order:i}]}));
 const {movie,original}=M.isolatedPlan({format:M.ISO,id,name:'Demo',width:192,height:108,fpsNum:30,fpsDen:1,duration:10,
  program:{path:files[0].path,start:0,in:0,duration:10,audioTracks:[1]},layers:rows,omissions:[
   {name:'Camera',source:'s0',reason:'Input disconnected',start:5,duration:5},
   {name:'Camera',source:'s1',reason:'Some frames were missing.',start:0,duration:0}]},files);
 const at=(d,layers)=>M.isoIssues(d,layers).map(o=>[o.gap,o.places.map(p=>[p.at,p.until])]);
 const close=movie.clips.find(c=>c.asset===files[2].id),wide=movie.clips.find(c=>c.asset===files[1].id);
 // Both are called Camera, and only the first one has a gap.
 same(M.isoIssues(movie).map(o=>o.source),[close.captureSource,wide.captureSource]);
 same(at(movie),[[true,[[150,300]]],[false,[[0,1]]]]);
 same(at(original,movie),at(movie));
 // Take the first 100 frames out of everything, then everything from 200 on.
 const early=M.copy(movie);
 for(const c of early.clips){if(c.at+c.n<=100)continue;M.trim(early,c.id,100,c.at+c.n);}
 for(const c of early.clips)c.at=0;
 same(at(early)[0],[true,[[50,200]]]);
 const before=M.copy(movie);
 for(const c of before.clips)c.n=Math.min(c.n,120);
 same(at(before)[0],[true,[]]);
 // Removing a camera takes its note along, beside the program too.
 const less=M.copy(movie);M.isoRemove(less,close.captureSource);
 same(M.isoIssues(less).map(o=>o.source),[wide.captureSource]);
 same(M.isoIssues(original,less).map(o=>o.source),[wide.captureSource]);
}
{ // The key: free by default, and never taken from someone who already uses it.
 const own=M.keyMap({},{}).byAction.get('compare');
 assert.deepEqual([own.binding,!!own.conflict,own.group],['C',false,undefined]);
 for(const other of ['split','marker','export']){
  const map=M.keyMap({[other]:'C'},{});
  assert.equal(map.bindings.get('C'),other);
  assert.ok(map.byAction.get('compare').conflict);assert.ok(!map.byAction.get(other).conflict);
 }
 assert.ok(M.keyMap({},{record:'C'}).byAction.get('compare').conflict);
 const {next}=M.keyOverride({},{},'compare','Alt+C');
 assert.equal(M.keyMap(next,{}).bindings.get('Alt+C'),'compare');
}
console.log(JSON.stringify({cuts:3,slow:true,freeze:true,cameras:true,keys:true}));
"""

if __name__ == "__main__":
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--model", type=Path, default=Path(__file__).resolve().parents[1]/"studio-ui"/"movie-model.js")
    args = ap.parse_args()
    subprocess.run(["node", "-e", TEST, str(args.model.resolve())], check=True)
