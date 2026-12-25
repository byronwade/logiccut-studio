"""Timeline, picture and audio checks for isolated Studio recordings."""
from __future__ import annotations

import argparse
import json
from pathlib import Path
import sys
import tempfile

if not (Path(__file__).resolve().parent/"verify_movie.py").exists():
    sys.path.append(str(Path.cwd()/"scripts"))
from verify_movie import Suite, amp, audio, check, ff, picture, rms
from verify_movie_tracks import assets, decide

TESTS = r"""
const id='12345678-abcd-abcd-abcd-123456789012',base='C:\\takes\\';
const asset=(name,n=100,audio=1)=>({id:'a_'+name,name,path:base+name+'.mkv',kind:'video',fps:'30',nativeRate:'30/1',
 duration:n/30,width:192,height:108,audio:Array.from({length:audio},()=>({channels:2,rate:48000}))});
const program=asset('Program',100,3),clean=asset('Base'),cam=asset('Camera'),bug=asset('Overlay'),shots=[program,clean,cam,bug];
const record={format:M.ISO,id,name:'Demo',width:192,height:108,fps:60,fpsNum:30,fpsDen:1,duration:100/30,
 program:{path:program.path,start:0,in:0,duration:100/30,audioTracks:[1,3,6]},clean:{path:clean.path,duration:100/30},
 layers:[
  {name:'Presenter',clips:[
   {path:cam.path,start:-4/30,in:0,duration:34/30,x:18,w:72,h:50,order:1,crop:{left:3},mirror:true},
   {path:cam.path,start:1,duration:20/30,visible:false,order:1},
   {path:cam.path,start:50/30,duration:20/30,fit:'cover',x:10,flip:true,order:1,rotation:7},
   {path:cam.path,start:80/30,duration:20/30,order:3,fit:'stretch'}]},
  {name:'Badge',clips:[{path:bug.path,start:0,duration:100/30,w:64,h:48,order:2}]},
  {name:'Graphic',clips:[
   {start:2/30,duration:9/30,kind:'solid',color:'#E4251D',order:4,x:2,w:60,h:32},
   {start:11/30,duration:6/30,kind:'title',text:'Hello',size:18,order:4,background:'#ffffff',backgroundOpacity:.4}]}],
 markers:[{name:'Second beat',at:30/30},{name:'Outside',at:200/30}],
 omissions:[{name:'Delay',start:70/30,duration:10/30,reason:'Camera disconnected'}]};
const before=JSON.stringify([record,shots]);
const result=M.isolatedPlan(record,shots),{movie,original}=result;
assert.equal(JSON.stringify([record,shots]),before);
assert.equal(movie.rate,'30');
assert.equal(M.duration(movie),100);assert.equal(M.duration(original),100);
assert.equal(movie.markers.length,1);assert.equal(movie.markers[0].at,30);
assert.equal(movie.capture.omissions.length,2);
assert.equal(movie.capture.omissions[1].reason,'The source ended early.');
assert.equal(movie.capture.omissions[1].at,96/30);
const visuals=movie.clips.filter(c=>c.kind==='video');
assert.ok(visuals.every(c=>c.mute&&c.detached&&c.asset!==program.id));
const host=visuals.filter(c=>c.asset===cam.id);
assert.deepEqual(host.map(c=>[c.at,c.n,Math.round(c.src*30)]),[[0,30,4],[30,20,34],[50,20,54],[80,16,84]]);
assert.deepEqual(host.map(c=>[c.hidden,c.fit]),[[false,'contain'],[true,'contain'],[false,'fill'],[false,'stretch']]);
assert.equal(host[0].crop.left,3);assert.equal(host[0].mirror,true);
assert.equal(host[2].rotation,7);assert.equal(host[2].flip,true);
const picture=(data,f)=>M.trackList(data).flatMap(t=>t.clips.filter(c=>c.asset&&c.kind==='video'&&!c.hidden&&c.at<=f&&M.end(c)>f).map(c=>c.asset));
assert.deepEqual(picture(movie,29),[clean.id,cam.id,bug.id]);
assert.deepEqual(picture(movie,30),[clean.id,bug.id]);
assert.deepEqual(picture(movie,65),[clean.id,cam.id,bug.id]);
assert.deepEqual(picture(movie,79),[clean.id,bug.id]);
assert.deepEqual(picture(movie,80),[clean.id,bug.id,cam.id]);
assert.equal(movie.clips.find(c=>c.kind==='title').text,'Hello');
assert.equal(movie.clips.find(c=>c.kind==='solid').color,'#E4251D');
const buses=movie.tracks.filter(t=>t.captureBus);
assert.deepEqual(buses.map(t=>[t.captureBus,!!t.mute]),[[1,false],[3,true],[6,true]]);
assert.deepEqual(movie.clips.filter(c=>c.kind==='audio').map(c=>[c.asset,c.audioTrack,c.n]),[[program.id,0,100],[program.id,1,100],[program.id,2,100]]);
assert.equal(M.isoMeta(original).role,'program');
assert.equal(original.tracks[0].locked,true);assert.equal(original.clips.length,1);
assert.equal(original.clips[0].asset,program.id);assert.equal(original.clips[0].audioTrack,0);
const input=M.sequence(movie),master=M.sequence(original),initial=JSON.stringify(original);
assert.throws(()=>master.mutate('unlock',d=>M.updateTrack(d,d.tracks[0].id,{locked:false})));
assert.throws(()=>master.begin('move'));
assert.throws(()=>master.mutate('remove',d=>M.remove(d,d.clips[0].id)));
assert.equal(JSON.stringify(master.data),initial);
const independent=M.sequence(M.isoCopy(original,'Scratch'));
independent.mutate('remove',d=>M.remove(d,d.clips[0].id));
assert.equal(independent.data.clips.length,0);assert.equal(JSON.stringify(master.data),initial);
input.mutate('switch mix',d=>M.isoListen(d,buses[1].id));
assert.deepEqual(input.data.tracks.filter(t=>t.captureBus).map(t=>t.mute),[true,false,true]);
input.history();assert.deepEqual(input.data,movie);
input.mutate('hold row',d=>M.updateTrack(d,buses[0].id,{locked:true}));
assert.throws(()=>input.mutate('locked mix',d=>M.isoListen(d,buses[2].id)));
input.history();assert.deepEqual(input.data,movie);
const badge=visuals.find(c=>c.asset===bug.id);
input.mutate('move badge',d=>{M.trim(d,badge.id,15,75);M.move(d,badge.id,5);});
assert.equal(M.isoCompare(input.data,9,master.data,badge.id),19);
assert.equal(M.isoCompare(master.data,19,input.data,9),9);
const edited=JSON.stringify(input.data),pages=[{seq:master},{seq:input}];
assert.equal(M.isoMatch(pages,id).seq,input);
assert.equal(M.isoMatch(pages,id,'program').seq,master);
assert.equal(M.isoMatch([{seq:M.sequence(M.isoCopy(input.data,'Another'))}],id),undefined);
assert.equal(JSON.stringify(input.data),edited);
input.mutate('split badge',d=>M.splitGroup(d,badge.id,20));
const split=JSON.stringify(input.data);
assert.equal(input.mutate('remove all',d=>M.isoRemove(d,badge.captureSource)),2);
assert.ok(!input.data.clips.some(c=>c.asset===bug.id));
assert.ok(input.data.assets.some(a=>a.id===bug.id));
assert.deepEqual(picture(input.data,10),[clean.id,cam.id]);
assert.equal(JSON.stringify(master.data),initial);
input.history();assert.equal(JSON.stringify(input.data),split);
input.history();assert.equal(JSON.stringify(input.data),edited);
input.mutate('preserve manual work',d=>{
 const manual=M.titleClip(d,host[0].track,76,'Manual');
 manual.n=4;d.clips.push(manual);
});
assert.equal(input.mutate('all held placements',d=>M.isoRemove(d,host[0].captureSource)),4);
assert.ok(input.data.clips.some(c=>c.text==='Manual'));assert.ok(!input.data.clips.some(c=>c.asset===cam.id));
assert.equal(JSON.stringify(master.data),initial);
const restored=M.sequence(JSON.parse(JSON.stringify(input.data)));
assert.deepEqual(restored.data,input.data);

const partial=M.isolatedPlan({...record,layers:[
 {name:'Camera',clips:[{path:cam.path,start:0,duration:1.25}]},
 {name:'Unavailable overlay',clips:[{start:1.25,duration:.5}]},
 {name:'Empty feed',clips:[]}
],omissions:[
 {name:'Camera',start:1.25,duration:100/30-1.25,reason:'Stopped by operator'},
 {name:'Feed switch',start:.5,duration:0,reason:'Changed device'}
]},shots);
assert.equal(partial.movie.capture.missing,4);
assert.equal(partial.movie.clips.find(c=>c.asset===cam.id).n,38);
assert.equal(partial.movie.capture.omissions[0].reason,'Stopped by operator');
assert.equal(partial.movie.capture.omissions[2].name,'Unavailable overlay');
assert.equal(partial.movie.capture.omissions[3].name,'Empty feed');
assert.equal(M.duration(partial.movie),100);
const broken=M.isolatedPlan(record,[program,{error:'missing'},bug]);
assert.ok(!broken.movie.assets.some(a=>a.id===clean.id||a.id===cam.id));
assert.ok(broken.missing>=6);assert.equal(broken.movie.capture.fallback,false);
const lost=M.isolatedPlan({...record,layers:[],clean:null},[program]);
assert.equal(lost.movie.capture.fallback,true);
assert.equal(lost.movie.clips.find(c=>c.kind==='video').mute,true);
assert.equal(lost.movie.tracks.filter(t=>t.captureBus&&!t.mute).length,1);
const few=M.isolatedPlan(record,[{...program,audio:[{}]},clean,cam,bug]);
assert.deepEqual(few.movie.tracks.filter(t=>t.captureBus).map(t=>t.captureBus),[1]);
assert.ok(few.movie.capture.omissions.some(o=>o.name==='Mix 6'));
const silent=M.isolatedPlan({...record,layers:[{name:'Short title',clips:[{kind:'title',text:'Short',duration:1}]}],clean:null},[{...program,audio:[]}]);
assert.equal(M.duration(silent.movie),100);assert.ok(!silent.movie.clips.some(c=>c.kind==='audio'));
assert.equal(silent.movie.clips[0].kind,'solid');
assert.throws(()=>M.isolatedPlan(record,[clean,cam,bug]));
assert.throws(()=>M.isolatedPlan({...record,fpsNum:73},shots));
assert.throws(()=>M.isolatedPaths({...record,id:'not a take'}));
assert.throws(()=>M.isolatedPaths({...record,layers:Array(121).fill({clips:[]})}));
assert.throws(()=>M.isolatedPaths({...record,layers:[{clips:Array(20001).fill({})}]}));
for(const path of ['../a.mkv','C:/x/../secret.mkv','//host/private','file:///C:/x','https://example.test','C:/media.mkv:other','data:text/plain,bad']){
 assert.throws(()=>M.isolatedPaths({...record,program:{path}}));
 assert.deepEqual(M.isolatedPaths({...record,clean:null,layers:[{clips:[{path}]}]}),[program.path]);
}
const badCrop={...record,layers:[{name:'Private crop',clips:[{path:bug.path,crop:{left:192}}]}]};
const omit=M.isolatedPlan(badCrop,shots);
assert.ok(!omit.movie.assets.some(a=>a.id===bug.id));assert.ok(omit.movie.capture.omissions.at(-1).reason.includes('crop'));
const corrupt={...record,omissions:Array.from({length:180},()=>({name:'C:\\secret\\source',reason:'https://example.test/x?token=secret'}))};
const safe=M.isolatedPlan(corrupt,shots);
assert.equal(safe.movie.capture.omissions.length,128);assert.equal(safe.movie.capture.missing,181);
assert.ok(!JSON.stringify(safe.movie.capture).includes('secret'));
for(const r of ['24000/1001','30000/1001','60000/1001','120']){
 const fps=M.rate(r),n=5137,[num,den]=r.split('/').map(Number);
 const take={...record,clean:null,fpsNum:num,fpsDen:den||1,duration:n/fps,program:{...record.program,duration:n/fps},
  layers:[{name:'Long run',clips:Array.from({length:n},(_,i)=>({path:cam.path,start:i/fps,duration:1/fps,in:i/fps,x:i%301}))}]};
 const media=[program,cam].map(a=>({...a,fps:r,nativeRate:r,duration:n/fps}));
 const {movie}=M.isolatedPlan(take,media);
 const held=movie.clips.filter(c=>c.asset===cam.id);
 assert.equal(movie.rate,r);assert.equal(movie.capture.missing,1);assert.equal(held.length,n);
 assert.ok(held.every((c,i)=>c.at===i&&c.n===1&&c.x===i%301&&Math.round(c.src*fps)===i));
 assert.equal(M.duration(movie),n);
}
const framesFirst=M.isolatedPlan({...record,program:{...record.program,frames:99},cuts:[{at:19/30,scene:'scene-2'}]},shots);
assert.equal(M.duration(framesFirst.movie),99);
assert.equal(M.duration(framesFirst.original),99);
assert.ok(framesFirst.movie.markers.some(m=>m.at===19&&m.name==='Scene 2'));

return {clockPlacements:20548, timing:true, master:true, visibility:true, mixes:true, missing:true, hold:true, undo:true};
"""

def packaged_sources(suite, previous=None):
    if previous:
        for tag, ext in (("voice", "wav"), ("music", "wav"), ("wide", "mkv"), ("tight", "mkv")):
            suite.add(tag, previous / f"{tag}.{ext}")
    else:
        assets(suite)
    p = suite.paths
    # Program uses packed AAC buses 1 and 6. The second camera's scratch
    # track has a distinctive tone that must not leak into either cut.
    master = suite.src / "program.mp4"
    ff("-i", p["tight"], "-i", p["voice"], "-i", p["music"], "-map", "0:v", "-map", "1:a", "-map", "2:a",
       "-c:v", "libx264", "-preset", "ultrafast", "-crf", "0", "-threads:v", "1",
       "-c:a", "aac", "-ar", "48000", "-t", "3.333333", master)
    scratch = suite.src / "overlay.mkv"
    ff("-i", p["tight"], "-i", p["music"], "-map", "0:v", "-map", "1:a",
       "-c", "copy", "-t", "3.333333", scratch)
    suite.add("program", master)
    suite.add("overlay", scratch)


RENDER = r"""
const sources=params.assets,find=name=>sources.find(a=>a.id===name).path;
const shot=(at,n,x,visible=true,w=96)=>({
    path:find('overlay'),start:at/30,duration:n/30,in:(at-10)/30,
    visible,fit:'stretch',x,y:0,w,h:108
});
const session={format:M.ISO,id:'12345678-abcd-abcd-abcd-123456789012',name:'Live take',width:192,height:108,
    fpsNum:30,fpsDen:1,duration:100/30,
    program:{path:find('program'),duration:100/30,frames:100,audioTracks:[1,6]},
    clean:{path:find('wide'),start:0,duration:100/30},
    layers:[{name:'Camera',clips:[shot(10,20,0),shot(30,20,0,false),shot(50,20,96),shot(80,20,0,true,192)]}],
    cuts:[{at:50/30,scene:'scene-2'}]};
const {movie,original,missing}=M.isolatedPlan(session,sources);
assert.equal(missing,0);
const layers=M.sequence(movie),saved=JSON.stringify(original);
const captured=movie.clips.find(c=>c.asset==='overlay').captureSource;
assert.equal(layers.mutate('remove camera',d=>M.isoRemove(d,captured)),4);
layers.mutate('alternate mix',d=>M.isoListen(d,d.tracks.find(t=>t.captureBus===6).id));
const revised=layers.data;
layers.history();layers.history();
assert.deepEqual(layers.data,movie);
assert.equal(saved,JSON.stringify(original));
return {layers:movie,revised,original};
"""


def render_test(suite, module, fixtures=None):
    packaged_sources(suite, fixtures)
    data = {"assets": [dict(suite.snapshots[tag], id=tag, path=path) for tag, path in suite.paths.items()]}
    plans = decide(module, RENDER, data)
    for kind in ("layers", "revised"):
        name = f"isolated-{kind}"
        path = suite.render(name, plans[kind])
        result = picture(path)
        step = 192 * 108 * 3
        check(len(result) == step*100, (name, len(result)))
        left, right = result[192*50+40::step], result[192*50+144::step]
        for n, (a, b) in enumerate(zip(left, right)):
            base, iso = 20+n, 133+n-10
            expect_l = iso if kind == "layers" and (10 <= n < 30 or n >= 80) else base
            expect_r = iso if kind == "layers" and (50 <= n < 70 or n >= 80) else base
            check(abs(a-expect_l) <= 1 and abs(b-expect_r) <= 1, (name, n, a, b, expect_l, expect_r))
        signal = audio(path)[0::2]
        check(len(signal) == 160000, (name, "Audio sample count", len(signal)))
        head, middle = signal[4800:26400], signal[65000:83000]
        voice, music = amp(head, 440), amp(head, 920)
        if kind == "layers":
            check(voice > .045 and music < .0015 and rms(middle) < .0015, (name, voice, music, rms(middle)))
        else:
            check(voice < .0015 and music > .045 and rms(middle) > .04, (name, voice, music, rms(middle)))
        suite.metrics[kind] = {"pictures": len(left), "samplesPerChannel": len(signal),
                               "voice440": voice, "music920": music, "middleRms": rms(middle)}
    suite.finish()
    print(json.dumps(suite.metrics, indent=2))


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("--model", type=Path, default=Path.cwd()/"studio-ui"/"movie-model.js")
    ap.add_argument("--model-only", action="store_true")
    ap.add_argument("--out", type=Path)
    ap.add_argument("--fixtures", type=Path, help="Existing generated fixtures from verify_movie_tracks.py")
    options = ap.parse_args()
    report = decide(options.model, TESTS, {})
    print("Model", json.dumps(report), flush=True)
    if not options.model_only:
        if options.out is None:
            ap.error("--out is required for rendered tests")
        options.out.mkdir(parents=True, exist_ok=True)
        destination = Path(tempfile.mkdtemp(prefix="isolated-", dir=options.out.resolve()))
        print(destination, flush=True)
        render_test(Suite(destination), options.model, options.fixtures)
