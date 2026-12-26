"""Real audio and picture boundaries for Studio's in-app editor decision model."""
from __future__ import annotations

import argparse
import json
import math
from pathlib import Path
import subprocess
import tempfile

from verify_movie import Suite, audio, check, clip, ff, new_movie, picture, rms, service

ROOT = Path(__file__).resolve().parents[1]


def decide(module, body, arg):
    source = (
        "const M=require(process.argv[1]),assert=require('node:assert/strict');"
        "const params=JSON.parse(require('node:fs').readFileSync(0,'utf8'));"
        "const result=(()=>{" + body + "})();process.stdout.write(JSON.stringify(result));"
    )
    job = subprocess.run(["node", "-e", source, str(module.resolve())], input=json.dumps(arg).encode(),
                         check=True, stdout=subprocess.PIPE, timeout=35, creationflags=service.CREATE)
    return json.loads(job.stdout)


def assets(s):
    for key, tone in (
        ("voice", r"if(between(t\,0.8\,2.2)\,0\,0.125*sin(2*PI*440*t))"),
        ("music", "0.125*sin(2*PI*920*t)"),
    ):
        path = s.src / (key + ".wav")
        ff("-f", "lavfi", "-i", f"aevalsrc={tone}:d=4:s=48000", "-c:a", "pcm_s24le", path)
        s.add(key, path)
    w, h = 192, 108
    for key, luma in (("wide", 20), ("tight", 133)):
        path = s.src / (key + ".mkv")
        pixels = b"".join(bytes([luma + n])*(w*h) + b"\x80"*(w*h//2) for n in range(100))
        ff("-f", "rawvideo", "-pixel_format", "yuv420p", "-video_size", f"{w}x{h}", "-framerate", 30, "-i", "pipe:0",
           "-c:v", "ffv1", "-threads", "1", path, data=pixels)
        s.add(key, path)


def load(s, movie):
    movie["assets"] = [{"id": k, **meta, "path": s.paths[k]} for k, meta in s.snapshots.items()]
    return movie


def sequence(s):
    movie = load(s, new_movie(w=192, h=108))
    movie["limiter"] = False
    movie["clips"] = [
        clip("picture", "wide", 0, 100, src=0),
        clip("line", "voice", 0, 100, "a", "audio", pan=-1),
        clip("bed", "music", 0, 100, "m", "audio", pan=1),
    ]
    return movie


def pause_review(s, module):
    movie = sequence(s)
    scan = service.wave({"path": s.paths["voice"], "duration": 4, "window": {"start": .5, "duration": 2.4}})
    post = decide(module, """
        const seq=M.sequence(params.movie),raw=JSON.stringify(seq.serialize()),c=M.get(seq.data.clips,'line');
        const spans=M.pauseRegions(c,params.scan,seq.fps);
        assert.deepEqual(spans,[{lo:30,hi:60}]);
        assert.deepEqual(M.pauseRegions(c,{...params.scan,peaks:Array(240).fill(0)},seq.fps),[]);
        assert.deepEqual(M.pauseRegions({...c,speed:2},params.scan,30,-42,.6,.1),[{lo:15,hi:30}]);
        const {lo,hi}=spans[0];
        seq.mutate('Remove pause',d=>M.splice(d,lo,hi,lo-hi));
        const edited=seq.serialize();
        assert.equal(seq.duration,70);
        seq.history();
        assert.equal(JSON.stringify(seq.serialize()),raw);
        return edited;
    """, {"movie":movie,"scan":scan})
    before = s.render("pause-before", movie)
    after = s.render("pause-after", post)
    def cut(value, stride):
        return value[:30*stride] + value[60*stride:]
    check(cut(picture(before), 192*108*3) == picture(after), "picture frame continuity")
    prior, changed = audio(before), audio(after)
    expected = cut(prior, 2*1600)
    check(len(changed)==len(expected)==70*2*1600, "shortened sample count")
    delta = max(abs(a-b) for a,b in zip(expected, changed))
    check(delta < 1e-5, f"music and speech seam {delta}")
    left, right = changed[::2], changed[1::2]
    check(rms(left[23*1600:24*1600])>.03 and rms(left[36*1600:37*1600])>.03, "speech before and after")
    check(rms(left[24*1600:36*1600])<.0001, "both safety margins remain")
    check(rms(right[24*1600:36*1600])>.03, "music bed passes through the edit")
    s.metrics["pauses"] = {"sourceFrames":100, "editedFrames":70, "samples":len(left), "binMs":round(scan["bin"]*1000),
                           "delta":delta, "handlesFrames":6, "musicContinues":True, "undo":True}


def monitor(s, module):
    movie = sequence(s)
    movie["clips"][1].pop("pan")
    music = movie["clips"][2]
    music["keys"]={"gain":[{"frame":0, "value":-6, "ease":"smooth"}, {"frame":90,"value":-15}]}
    scan = service.wave({"path":s.paths["voice"], "duration":4})
    levels = decide(module, """
        const d=params.movie,bed=M.get(d.clips,'bed'),bus=M.get(d.tracks,'m');
        const values=[];
        let duck=1;
        for(let f=0; f<100; f++){
            const idx=Math.floor(f/30/4*params.peaks.length);
            const level=M.voicePeak(params.peaks[idx],1);
            duck=M.duckGain(duck,level,1/30);
            const vol=M.previewGain(bed,bus,f);
            values.push([vol,vol*duck]);
        }
        return values;
    """, {"movie":movie,"peaks":scan["peaks"]})
    music_path = s.render("bed", movie, "wav", bus="music")
    bed = audio(music_path)[1::2]
    movie["duck"] = True
    # Measure music separately at 920 Hz while the centered 440 Hz driver is present.
    ducked = audio(s.render("mix", movie, "wav"))[1::2]
    from verify_movie import amp
    def tone(signal, frame):
        return amp(signal[(frame-1)*1600:(frame+2)*1600],920)
    def db(a,b):
        return 20*math.log10(a/b)
    samples = {}
    for f in (12,18,50,58,86,93):
        rendered = tone(bed,f)
        damped = tone(ducked,f)
        expected, estimate = levels[f]
        samples[f] = {"gainErrorDb":round(db(rendered,.125*expected/math.sqrt(2)),2),
                      "duckErrorDb":round(db(damped/rendered,estimate/expected),2)}
    print("Monitor", samples, flush=True)
    check(all(abs(v["gainErrorDb"])<.35 for v in samples.values()), "gain automation calibration")
    check(max(abs(v["duckErrorDb"]) for v in samples.values())<1, "sidechain preview calibration")
    s.metrics["monitor"]=samples


def cameras(s, module):
    for key,picture_id,sound_id in (("primary","wide","voice"),("insert","tight","music")):
        path=s.src/(key+".mkv")
        ff("-i",s.paths[picture_id],"-i",s.paths[sound_id],"-map","0:v","-map","1:a","-c","copy","-shortest",path)
        s.add(key,path)
    m=load(s,new_movie(w=192,h=108))
    m["limiter"]=False
    m["tracks"].extend([{"id":"b","role":"picture"},{"id":"c","role":"picture"}])
    m["clips"]=[clip("main","primary",0,100),clip("detail","insert",0,90,"b",src=7/30),
                clip("secondary","wide",7,88,"c",src=1/30)]
    switched,master=decide(module,"""
        const d=params;
        const fresh=M.fresh();
        fresh.assets=d.assets;
        M.addCameras(fresh,['primary','insert','wide'].map(id=>M.get(d.assets,id)));
        assert.equal(fresh.angles.tracks.length,3);
        assert.equal(fresh.angles.master,fresh.angles.tracks[0]);
        const layers=d.tracks.map(t=>({angle:t.role==='picture'}));
        M.sessionAngles(d,layers,{master:0,cuts:[{start:0,layer:0},{start:31/30,layer:4}]});
        const seq=M.sequence(d);
        seq.mutate('Switch before the end',d=>M.switchCamera(d,'v',78));
        seq.mutate('Cut to a third angle',d=>M.switchCamera(d,'c',62));
        const before=seq.serialize();
        seq.mutate('Replace one cut',d=>M.switchCamera(d,'v',31));
        assert.equal(M.activeCamera(seq.data.angles,43),'v');
        assert.equal(M.activeCamera(seq.data.angles,62),'c');
        seq.history();
        assert.deepEqual(seq.serialize(),before);
        assert.throws(()=>seq.mutate('Missing frame',d=>M.switchCamera(d,'b',93)));
        seq.mutate('Ripple through cut',d=>M.splice(d,25,35,-10));
        assert.deepEqual(seq.data.angles.cuts.map(c=>c.at),[0,25,52,68]);
        assert.equal(M.activeCamera(seq.data.angles,26),'b');
        seq.history();
        const output=M.projected(seq.serialize());
        assert.equal(output.clips.filter(c=>c.kind==='audio').length,1);
        assert.deepEqual(seq.serialize(),before);
        return [output,{...params,angles:null,clips:[params.clips[0]]}];
    """, m)
    rendered=s.render("angles",switched)
    expected=[20+n if n<31 or n>=78 else (133+n+7 if n<62 else 20+n-6) for n in range(100)]
    observed=list(picture(rendered)[10::192*108*3])
    check(observed==expected, f"matched camera frames {[(i,a,b) for i,(a,b) in enumerate(zip(observed,expected)) if a!=b][:12]}")
    before=audio(s.render("master",master))
    after=audio(rendered)
    check(len(after)==100*1600*2 and before==after, "master camera PCM did not change")
    s.metrics["angles"]={"cameras":3,"cuts":[31,62,78],"allFrames":len(observed),"audioSamples":len(after)//2,
                         "masterEqual":True,"undo":True,"replace":True,"ripple":True}


def nests(s, module):
    movie=sequence(s)
    result=decide(module,"""
        const parent=M.sequence(M.fresh('Parent',192,108,'30')),child=M.sequence(params);
        const pages=()=>[{id:'parent',data:parent.data,version:parent.revision},{id:'child',data:child.data,version:child.revision}];
        const opts={at:8,src:10,n:58};
        let id;
        parent.mutate('Attach',d=>{id=M.attach(d,pages(),'parent','child',opts)});
        assert.equal(parent.duration,66);
        assert.throws(()=>M.assertNest(pages(),'parent','parent'),/contain itself/);
        assert.throws(()=>M.assertNest(pages(),'child','parent'),/contain itself/);
        assert.throws(()=>M.assertNest(pages(),'child','missing'),/original/);
        assert.throws(()=>parent.mutate('Cross',d=>M.splice(d,42,44,-2)),/linked movie/);
        assert.throws(()=>parent.mutate('Source too short',d=>M.attach(d,pages(),'parent','child',{id,...opts,n:200})),/Shorten/);
        parent.mutate('Pre-roll',d=>M.splice(d,0,0,9));
        assert.equal(parent.duration,75);
        parent.history();
        parent.mutate('Move',d=>M.moveNest(d,id,22));
        assert.equal(parent.duration,80);
        parent.history();
        const first=parent.serialize();
        child.mutate('Replace source',d=>M.patchClip(d,'picture',{asset:'tight'}));
        assert.deepEqual(parent.serialize(),first);
        parent.mutate('Refresh and trim',d=>M.attach(d,pages(),'parent','child',{...opts,id,src:11,n:57}));
        const next=parent.serialize();
        assert.equal(parent.duration,65);
        parent.history();
        assert.deepEqual(parent.serialize(),first);
        parent.history(true);
        parent.mutate('Detach',d=>M.unlinkNest(d,id,true));
        assert.equal(parent.data.nests.length,0);
        assert.ok(parent.data.tracks.every(t=>!t.nest&&!t.locked));
        parent.history();
        parent.mutate('Remove',d=>M.unlinkNest(d,id));
        assert.equal(parent.duration,0);
        assert.equal(parent.data.assets.length,next.assets.length);
        assert.equal(child.duration,100);
        return {first,next};
    """, movie)
    first=s.render("nested-first",result["first"])
    updated=s.render("nested-trimmed",result["next"])
    baseline=s.render("nested-source",movie)
    for path,luma,n,src in ((first,20,58,10),(updated,133,57,11)):
        f=list(picture(path)[10::192*108*3])
        check(len(f)==8+n and f[:8]==[16]*8 and f[8:]==[luma+src+i for i in range(n)],f"parent picture {f[:15]}")
        parent=audio(path)
        expected=audio(baseline)[src*3200:(src+n)*3200]
        observed=parent[8*3200:]
        check(len(parent)==(8+n)*3200 and max(map(abs,parent[:8*3200]))<1e-6, "parent silent lead")
        check(len(expected)==len(observed) and max(abs(a-b) for a,b in zip(expected,observed))<1e-5,"parent sound")
    s.metrics["nested"]={"sourceFrames":100,"parentFrames":[66,65],"sourceIn":[10,11],"parentStart":8,
                         "replaced":True,"audioEqual":True,"detach":True,"ripple":True,"cycleRejected":True,"undo":True}


def linked_trims(s, module):
    """Every picture frame names its source and carries an identifiable set of 1,600 mono samples."""
    import struct
    import wave
    reference=s.src/"sync.wav"
    with wave.open(str(reference),"wb") as src:
        src.setparams((1,2,48000,0,"NONE","not compressed"))
        period=[math.sin(i*math.tau/80) for i in range(80)]
        src.writeframes(b"".join(struct.pack("<80h",*(round((1500+n*44)*v) for v in period))*20 for n in range(100)))
    path=s.src/"sync.mkv"
    ff("-i",s.paths["wide"],"-i",reference,"-map","0:v","-map","1:a","-c","copy",path)
    s.add("sync",path)
    movie=load(s,new_movie(w=192,h=108))
    movie["limiter"]=False
    movie["clips"]=[clip("left","sync",0,22,src=0,pan=-1),
                    clip("middle","sync",22,24,src=25/30,pan=-1),
                    clip("right","sync",46,18,src=54/30,pan=-1),
                    clip("underscoring","music",0,64,"m","audio",pan=1)]
    edits=decide(module,"""
        const seq=M.sequence(params);
        seq.mutate('Separate audio',d=>{for(const id of ['left','middle','right'])M.detach(d,id,'a')});
        const original=seq.serialize();
        const linked=d=>{
         for(const c of d.clips.filter(c=>c.detached)){
          const audio=M.get(d.clips,c.detached);assert.ok(audio);
          assert.deepEqual([audio.at,audio.n,audio.src,audio.group],[c.at,c.n,c.src,c.group]);
         }
        };
        const cases={};
        for(const [method,lo,hi] of [['slip',26,50],['slide',25,49],['roll',25,46],['ripple',26,46],
         ['insert',16,21],['overwrite',16,21]]){
         seq.mutate(method,d=>{
          if(['insert','overwrite'].includes(method)){
           const a=M.get(d.assets,'sync');
           const item={...M.assetClip(d,a,'v',lo,72/30,5/30),pan:-1};
           M.insert(d,item,method);
          }else M.trim(d,'middle',lo,hi,method);
         });
         linked(seq.data);
         cases[method]=seq.serialize();
         seq.history();assert.deepEqual(seq.serialize(),original);
        }
        seq.mutate('Split group',d=>M.splitGroup(d,'left',10));
        linked(seq.data);
        seq.history();
        seq.mutate('Lock dialogue',d=>M.updateTrack(d,'a',{locked:true}));
        assert.throws(()=>seq.mutate('Locked audio blocks overwrite',d=>M.insert(d,M.titleClip(d,'v',5,'Title'),'overwrite')));
        assert.throws(()=>seq.mutate('Locked linked slide',d=>M.trim(d,'middle',25,49,'slide')));
        return cases;
    """,movie)
    a,b,c,d=list(range(22)),list(range(25,49)),list(range(54,72)),list(range(72,77))
    expected={
        "slip":a+list(range(29,53))+c,
        "slide":list(range(25))+b+c[3:],
        "roll":list(range(25))+b[3:]+c,
        "ripple":a+b[4:]+c+[None]*4,
        "insert":a[:16]+d+a[16:]+b+c,
        "overwrite":a[:16]+d+a[21:]+b+c,
    }
    combined=load(s,new_movie(w=192,h=108))
    combined["limiter"]=False
    order,bed=[],[]
    for name, frames in expected.items():
        for pos,item in enumerate(edits[name]["clips"]):
            combined["clips"].append({**item,"id":name+str(pos),"at":item["at"]+len(order)})
        order+=frames
        bed+=list(range(64)) if name!="insert" else list(range(16))+[None]*5+list(range(16,64))
    clean=load(s,new_movie(w=192,h=108))
    clean["limiter"]=False
    clean["clips"]=[clip("syncClip","sync",0,100,pan=-1),clip("bed","music",0,100,"m","audio",pan=1)]
    baseline=audio(s.render("trim-ref",clean,"wav"))
    rendered=s.render("linked-edits",combined)
    observed=list(picture(rendered)[10::192*108*3])
    labels=[16 if f is None else 20+f for f in order]
    check(observed==labels,f"wrong source frames {[(i,x,y) for i,(x,y) in enumerate(zip(observed,labels)) if x!=y][:8]}")
    mix=audio(rendered)
    check(len(mix)==len(order)*3200,"exact sample count")
    def compare(channel, decisions):
        error=0
        for i,f in enumerate(decisions):
            vals=mix[i*3200+channel:(i+1)*3200:2]
            samples=baseline[f*3200+channel:(f+1)*3200:2] if f is not None else [0]*1600
            delta=max(abs(x-y) for x,y in zip(vals,samples))
            check(delta<.00001,f"sync error on channel {channel}, picture {i}, source {f}, error {delta}")
            error=max(delta,error)
        return error
    err_left=compare(0,order)
    err_right=compare(1,bed)
    first=edits["slip"]
    for route,channel in (("dialogue",0),("m",1)):
        stem=audio(s.render("trim-"+route,first,"wav",bus=route))
        check(len(stem)==64*3200,"stem duration")
        check(max(map(abs,stem[1-channel::2]))<.00001, "other stem isolated")
        check(max(abs(a-b) for a,b in zip(stem[channel::2],mix[channel:64*3200:2]))<.00001,"stem contents")
    s.metrics["linked"]={"edits":list(edits),"decodedFrames":len(observed),"stereoSamples":len(mix)//2,
                         "maxError":[err_left,err_right],"roleAndTrackStems":True,"lock":True,"undo":True}


def high_speed(s, module):
    movie=load(s, new_movie("30", 192, 108))
    movie["clips"]=[clip("camera","wide",0,100)]
    result=decide(module, """
        const seq=M.sequence(params);
        seq.mutate('Fast playback',d=>M.retime(d,'camera',8));
        assert.equal(seq.duration,13);
        const fit=seq.serialize();
        assert.throws(()=>seq.mutate('Overrun',d=>M.patchClip(d,'camera',{n:14})));
        seq.mutate('Original speed',d=>M.retime(d,'camera',1));
        assert.equal(seq.duration,100);
        seq.history();
        assert.deepEqual(seq.serialize(),fit);
        return {...fit,clips:[fit.clips[0],{...fit.clips[0],id:'reverse',at:13,reverse:true}]};
    """,movie)
    finished=s.render("fast-final-frame",result)
    actual=list(picture(finished)[10::192*108*3])
    forward=[20+i*8 for i in range(13)]
    expected=forward+forward[::-1]
    check(expected==actual,f"Last source picture at 800% speed {actual}")
    s.metrics["high_speed"]={"pictures":len(actual),"forward":forward,"reverse":actual[13:]}


def interleaved(s, module):
    """A 30000/1001 frame clock moves by 1601 or 1602 stereo samples per edit."""
    from fractions import Fraction
    rate = Fraction(30000, 1001)
    w, h = 192, 108
    path = s.src/"interleaved.mkv"
    pixels = b"".join(bytes([20+n])*(w*h) + b"\x80"*(w*h//2) for n in range(101))
    ff("-f", "rawvideo", "-pixel_format", "yuv420p", "-video_size", f"{w}x{h}", "-framerate", str(rate),
       "-i", "pipe:0", "-i", s.paths["music"], "-map", "0:v", "-map", "1:a",
       "-c:v", "ffv1", "-threads", "1", "-c:a", "copy", path, data=pixels)
    s.add("clock", path)
    movie = load(s, new_movie(str(rate), w=w, h=h))
    movie["limiter"] = False
    movie["clips"] = [clip("all", "clock", 0, 101)]
    baseline = audio(s.render("fractional-reference", movie, "wav"))
    sample = lambda n: round(48000*n/rate)
    pairs = [(9, 8), (71, 17), (42, 5), (23, 12), (65, 21), (2, 1), (91, 9)]
    movie["clips"] = []
    labels, expected = [], []
    for i,(start,n) in enumerate(pairs):
        at = len(labels)
        movie["clips"].append(clip("fragment"+str(i), "clock", at, n, src=float(start/rate)))
        labels.extend(range(20+start,20+start+n))
        first = sample(start)
        total = sample(at+n)-sample(at)
        expected.extend(baseline[first*2:(first+total)*2])
    rendered = s.render("interleaved", movie)
    observed = list(picture(rendered)[10::w*h*3])
    check(observed==labels, f"actual {observed} expected {labels}")
    mix = audio(rendered)
    check(len(mix)==len(expected)==2*sample(len(labels)), f"samples {len(mix)//2}, expected {len(expected)//2}")
    error = max(abs(x-y) for x,y in zip(mix,expected))
    check(error < .00001, f"Interleaved sound error {error} at sample {next((i//2 for i,(x,y) in enumerate(zip(mix,expected)) if abs(x-y)>.00001), None)}")
    s.metrics["interleaved"] = {"rate":str(rate), "pieces":len(pairs), "decodedFrames":len(labels),
                                "stereoSamples":len(mix)//2, "maxError":error}


def plate_row(n):
    return b"".join(bytes([20+6*n,60+4*n,180,alpha])*64 for alpha in (0,128,255))


def make_plate(path):
    w, h = 192, 108
    pixels = b"".join(plate_row(n)*h for n in range(30))
    ff("-f", "rawvideo", "-pixel_format", "rgba", "-video_size", f"{w}x{h}", "-framerate", 30,
       "-i", "pipe:0", "-c:v", "prores_ks", "-pix_fmt", "yuva444p10le", "-profile:v", "4",
       "-alpha_bits", "16", "-threads", "1", path, data=pixels)
    return w, h


def transparent(s, module):
    """Transparent ProRes animation plates keep their alpha and exact playhead frame."""
    import base64
    path = s.src/"matte.mov"
    w, h = make_plate(path)
    s.add("plate",path)
    check(s.snapshots["plate"]["alpha"],"Probe identifies alpha")
    stats={}
    for n in (17, 3, 29):
        folder, result=s.request("playhead-"+str(n),"strip",{"entry":{"path":str(path),"frame":True,"positions":[n/30]}})
        url=result["samples"][0]
        check(url.startswith("data:image/png;base64,"),"PNG thumbnail")
        target=folder/"frame.png"
        target.write_bytes(base64.b64decode(url.split(",",1)[1],validate=True))
        output=picture(target,"rgba")
        check(len(output)==w*h*4,"No upscaling")
        samples=[list(output[x*4:x*4+4]) for x in (32,96,160)]
        expected=plate_row(n)
        errors=[abs(a-b) for j,pixel in enumerate(samples) for a,b in zip(pixel,expected[(32+j*64)*4:])]
        check(max(errors)<=4,samples)
        stats[n]=samples
    try:
        service.filmstrip({"path":str(path),"frame":True,"positions":[0,.1]})
    except service.MovieError:
        pass
    else:
        raise AssertionError("Single-frame cap")
    s.metrics["transparent"]={"codec":s.snapshots["plate"]["codec"],"rgba":stats,"singleFrameCap":True}


def stems(s, module):
    """A user's track ID and another track's role can be identical."""
    movie = load(s, new_movie(w=192,h=108))
    movie["limiter"] = False
    movie["tracks"][2]["id"] = "music"
    movie["tracks"][3]["id"] = "dialogue"
    movie["clips"] = [
        clip("speaker", "voice", 0, 15, "music", "audio", pan=-1),
        clip("song", "music", 0, 15, "dialogue", "audio", pan=1),
    ]
    details = {}
    for key, channel in (("role:music",1), ("track:music",0)):
        result = audio(s.render("mix-"+key.split(":")[0], movie, "wav", bus=key))
        check(len(result)==48000, "Stereo half-second mix")
        check(max(map(abs,result[1-channel::2]))<.00001, "Other channel excluded")
        level = rms(result[channel::2])
        check(level>.04, "Target channel audible")
        details[key] = {"channel":channel, "rms":level}
    s.metrics["stems"] = details


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--module", type=Path, default=ROOT/"studio-ui/movie-model.js")
    parser.add_argument("--only", choices=("pause_review","monitor","cameras","nests","linked_trims","high_speed","interleaved","transparent","stems"))
    args=parser.parse_args()
    args.out.mkdir(exist_ok=True, parents=True)
    folder=Path(tempfile.mkdtemp(prefix="movie-tracks-", dir=args.out)).resolve()
    print(folder, flush=True)
    suite=Suite(folder)
    assets(suite)
    for check_case in (pause_review, monitor, cameras, nests, linked_trims, high_speed, interleaved, transparent, stems):
        if args.only is None or check_case.__name__==args.only:
            check_case(suite,args.module)
    suite.finish()
