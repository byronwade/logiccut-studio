"""Synthetic end-to-end checks for the local editor. No camera, microphone or network.

    python -B scripts/verify_movie.py --out PATH [--profiles] [--exchange]
"""
from __future__ import annotations

import argparse
from array import array
import hashlib
import json
import math
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import time
from fractions import Fraction

sys.path.insert(0, str(Path(__file__).resolve().parent))
import studio_movie as service


def check(value, label):
    if not value:
        raise AssertionError(label)


def run(command, data=None):
    return subprocess.run(command, input=data, stdin=None if data else subprocess.DEVNULL,
                          stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=True, timeout=120,
                          creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0)).stdout


def ff(*args, data=None):
    return run([service.FFMPEG, "-hide_banner", "-v", "error", "-nostdin", "-filter_threads", "1",
                "-filter_complex_threads", "1", "-threads", "1", "-n", *map(str,args)], data)


def picture(path, pixel="yuv444p", frame=None):
    cmd = ["-i", path, "-map", "0:V:0"]
    if frame is not None:
        cmd += ["-vf", f"select=eq(n\\,{frame})", "-frames:v", "1"]
    return ff(*cmd, "-fps_mode", "passthrough", "-pix_fmt", pixel, "-threads", "1", "-f", "rawvideo", "pipe:1")


def audio(path):
    blob=ff("-i", path, "-map", "0:a:0", "-ac", "2", "-ar", "48000", "-f", "f32le", "pipe:1")
    result=array('f')
    result.frombytes(blob)
    if sys.byteorder=="big":
        result.byteswap()
    return result


def rms(signal):
    return math.sqrt(sum(v*v for v in signal) / max(1,len(signal)))


def amp(signal, hz):
    count=len(signal)
    w=2*math.pi*hz/48000
    return 2*math.hypot(sum(v * math.sin(i*w) for i,v in enumerate(signal)),
                        sum(v * math.cos(i*w) for i,v in enumerate(signal))) / max(1,count)


def file_hash(path):
    with path.open('rb') as source:
        return hashlib.file_digest(source,"sha256").hexdigest()


def new_movie(rate="30", w=320, h=180):
    return {"format":"logiccut.movie/1","title":"Morning light","rate":rate,"width":w,"height":h,
            "tracks":[{"id":"v","role":"picture"},{"id":"x","role":"title"},
                      {"id":"a","role":"dialogue"},{"id":"m","role":"music"}],
            "assets":[],"clips":[]}


def clip(tag, asset, at, n, track="v", kind="video", **attrs):
    return {"id":tag, "kind":kind, "asset":asset, "at":at, "n":n, "track":track, **attrs}


class Suite:
    def __init__(self, out):
        self.out=out
        self.src=out/"fixtures"
        self.src.mkdir()
        self.paths={}
        self.originals={}
        self.metrics={}
        self.snapshots={}

    def add(self, tag, path):
        self.paths[tag]=str(path.resolve())
        self.originals[tag]=file_hash(path)
        self.snapshots[tag]=service.probe(path)

    def entries(self, movie):
        ids={c["asset"] for c in movie["clips"] if c.get("asset")}
        movie["assets"]=[{"id":k, **self.snapshots[k]} for k in sorted(ids)]
        return [{"id":k,"path":self.paths[k]} for k in sorted(ids)]

    def media(self):
        for fmt in ("30","30000/1001"):
            path=self.src/f"Chart {fmt.replace('/', '-')}.mkv"
            # Flat luma identifies the exact source frame, regardless of playback rate.
            plane=320*180
            data=b"".join(bytes([16+i*2])*plane + b"\x80"*(plane//2) for i in range(100))
            ff("-f","rawvideo","-pixel_format","yuv420p","-video_size","320x180","-framerate",fmt,"-i","pipe:0",
               "-c:v","ffv1","-threads","1",path,data=data)
            self.add("chart" if fmt=="30" else "fractional", path)
        movie=self.src/"Studio · 01.mp4"
        ff("-f","lavfi","-i","testsrc2=size=480x270:rate=30:duration=3",
           "-f","lavfi","-i","sine=f=440:d=3:r=48000",
           "-c:v","libx264","-crf","8","-preset","veryfast","-c:a","aac","-threads","2",movie)
        self.add("camera",movie)
        for key, tone in (("voice",440),("piano",920)):
            sound=self.src/f"{key}.wav"
            ff("-f","lavfi","-i",f"sine=f={tone}:d=5:r=48000","-c:a","pcm_s24le",sound)
            self.add(key,sound)
        image=self.src/"Glass.png"
        ff("-f","lavfi","-i","color=c=red@0.5:s=120x80:r=1,format=rgba",
           "-frames:v","1","-update","1","-threads","1",image)
        self.add("glass",image)
        m=service.inspect([{"id":k,"path":self.paths[k]} for k in ("camera","piano","glass")])["entries"]
        check([s["kind"] for s in m]==["video","audio","image"], "media classification")
        check(m[0]["thumb"].startswith("data:image/jpeg;base64,") and m[2]["alpha"], "poster and transparency")
        peaks=service.wave({"path":self.paths["voice"], "duration":5})["peaks"]
        check(len(peaks)>500 and all(150<p<210 for p in peaks[:-1]), "tone envelope")
        self.metrics["media"]={"probed":len(self.paths),"waveBins":len(peaks)}

    def request(self, name, action, args):
        dest=self.out/name
        dest.mkdir()
        result=subprocess.run([sys.executable,"-I","-B","-X","utf8",str(Path(service.__file__).resolve())],
                              cwd=dest, input=json.dumps({"action":action,"args":args}).encode(),
                              stdout=subprocess.PIPE,stderr=subprocess.PIPE,check=True,timeout=180,
                              creationflags=service.CREATE)
        obj=json.loads(result.stdout)
        if "error" in obj:
            print(result.stderr[-1600:].decode("utf-8","replace"),file=sys.stderr)
            raise AssertionError(f"{name} failed. {obj['error']}")
        return dest,obj

    def render(self, name, movie, profile="lossless", **options):
        folder,result=self.request(name,"render",{"movie":movie,"entries":self.entries(movie),
                                                "profile":profile,"options":options})
        target=folder/result["name"]
        check(target.stat().st_size==result["bytes"]>0, "nonempty output")
        return target

    def timing(self):
        result={}
        for fmt, key in (("30","chart"),("30000/1001","fractional")):
            m=new_movie(fmt)
            rate=Fraction(fmt)
            def sec(n):
                return float(n/rate)
            m["clips"]=[clip("intro",key,0,11,src=sec(7)),
                        clip("next",key,11,15,src=sec(33)),
                        clip("tail",key,27,20,src=sec(68))]
            frames=[*range(7,18),*range(33,48),0,*range(68,88)]
            def numbers(path):
                raw=picture(path)
                return [round((value-16)/2) for value in raw[5::320*180*3]]
            output=self.render("timing-"+key,m)
            obs=numbers(output)
            print(fmt,"frames",obs)
            check(obs==frames, f"wrong source frames for {fmt}: {obs}")
            sample=audio(output)
            check(abs(len(sample)//2-round(47*48000/rate))<=1,"fractional sample boundary")
            selection=numbers(self.render("selection-"+key,m,start=5,end=30))
            check(selection==frames[5:30],"selected range applies the same timing")
            result[fmt]={"frames":len(obs),"range":len(selection),"samples":len(sample)//2}
        self.metrics["timing"]=result

    def segmented(self):
        m=new_movie("30000/1001")
        m["clips"]=[clip("item"+str(i),"fractional",i*3,3,src=float((i*4)/Fraction(m["rate"]))) for i in range(19)]
        output=self.render("segmented",m)
        raw=picture(output)
        obs=[round((x-16)/2) for x in raw[100::320*180*3]]
        expected=[i*4+j for i in range(19) for j in range(3)]
        check(obs==expected,f"decoder batch boundary mismatch {obs}")
        samples=len(audio(output))//2
        check(abs(samples-round(57*48000/Fraction(m["rate"])))<=1,f"batch sound mismatch {samples}")
        self.metrics["segmented"]={"clips":len(m["clips"]),"frames":len(obs),"samples":samples}

    def motion(self):
        m=new_movie()
        m["clips"]=[clip("back","chart",0,7,src=10/30,reverse=True),
                    clip("still","chart",7,5,src=52/30,speed=0),
                    clip("slow","chart",12,6,src=20/30,speed=.5),
                    clip("fast","chart",18,6,src=44/30,speed=2)]
        original=self.render("retime",m)
        raw=picture(original)
        obs=[round((x-16)/2) for x in raw[30::320*180*3]]
        print("retime",obs)
        check(obs==[16,15,14,13,12,11,10,52,52,52,52,52,20,20,21,21,22,22,44,46,48,50,52,54],"retime boundaries")
        selection=self.render("retime-region",m,start=2,end=22)
        check(picture(selection)==raw[2*320*180*3:22*320*180*3],"retime region")
        self.metrics["motion"]={"retimed":len(obs),"range":20}

    def continuity(self):
        import base64

        src = self.paths["fractional"]
        moments = [88, 13, 52, 13, 2]
        _, strip = self.request("strip", "strip", {"entry": {
            "path": src, "positions": [n*1001/30000 for n in moments]}})
        values = []
        for label in strip["samples"]:
            jpg = base64.b64decode(label.split(",")[1])
            data = ff("-f", "mjpeg", "-i", "pipe:0", "-pix_fmt", "yuv444p", "-threads", "1", "-f", "rawvideo", "pipe:1", data=jpg)
            # JPEG luma covers 0..255. The original limited-range chart spans 16..235.
            values.append(round(data[5]*219/(255*2)))
        check(all(abs(i-j)<=1 for i,j in zip(values,moments)), ("source thumbnails", values))
        check(len(values)==5 and values[1]==values[3], "repeated filmstrip frame")

        m = new_movie()
        m["limiter"] = False
        m["clips"] = [clip("back", "chart", 0, 75, src=.3, reverse=True, fadeIn=45, fadeOut=43, slideIn=45),
                      clip("voice", "voice", 0, 75, "a", "audio", audioIn=45, audioOut=43)]
        ref = self.render("continuous", m)
        base, sound = picture(ref), audio(ref)
        adjusted = []
        for c in m["clips"]:
            for i, (a,b) in enumerate([(0,25),(25,57),(57,75)]):
                begin = 75-b if c.get("reverse") else a
                part = {**c, "id":c["id"]+str(i),"at":a, "n":b-a, "src":c.get("src",0)+begin/30, "fx":{}}
                for key in ("fadeIn","fadeOut","audioIn","audioOut","slideIn"):
                    if key not in c:
                        continue
                    elapsed = 75-b if key.endswith("Out") else a
                    part[key] = max(0, min(b-a,c[key]-elapsed))
                    if part[key] and part[key] != c[key]:
                        part["fx"][key] = {"length":c[key], "offset":elapsed}
                adjusted.append(part)
        m["clips"] = adjusted
        split = self.render("split-seams", m)
        observed = picture(split)
        drift = max(abs(a-b) for a,b in zip(base,observed))
        check(len(base)==len(observed) and drift<=1, ("fades and reversed split frames",drift))
        rendered = audio(split)
        diff = max(abs(a-b) for a,b in zip(sound,rendered))
        check(len(sound)==len(rendered) and diff<.00001, ("sound fade at cut",diff))

        # Force multiple reverse windows at small resolution and confirm that
        # the generated frames and PCM are still in the same order.
        limit = service.MAX_REVERSE_STORAGE
        folder = self.out/"reverse-windows"
        folder.mkdir()
        try:
            service.MAX_REVERSE_STORAGE = 9*320*180*8
            reply = service.render({"movie":m, "profile":"lossless"}, {k: Path(p) for k,p in self.paths.items()}, folder)
        finally:
            service.MAX_REVERSE_STORAGE = limit
        check(reply["chunks"]>=8, "bounded reverse windows")
        bounded = folder / reply["name"]
        delta = max(abs(a-b) for a,b in zip(base,picture(bounded)))
        check(delta<=1 and len(picture(bounded))==len(base), ("reverse output frames", delta))
        check(len(audio(bounded))==len(sound), "reverse sound timing")
        self.metrics["continuity"] = {"fullFrames":75, "pictureMaxDelta":drift, "audioMaxDelta":diff, "windows":reply["chunks"], "strip":values}

    def layers(self):
        m=new_movie()
        m["clips"]=[clip("base",None,0,14,kind="solid",color="#112233"),
                    clip("badge","glass",3,7,"x","image",x=10,y=15,w=120,h=80,
                         keys={"x":[{"frame":0,"value":10},{"frame":6,"value":70}]})]
        full=picture(self.render("layers",m),"rgb24")
        def rgb(data,n,x,y):
            i=(n*180*320+y*320+x)*3
            return tuple(data[i:i+3])
        check(max(abs(x-y) for x,y in zip(rgb(full,1,20,20),(17,34,51)))<=4, "background")
        for n in range(14):
            start=next((x for x in range(320) if rgb(full,n,x,40)[0]>95),None)
            check(start==(10+10*(n-3) if 3<=n<10 else None),f"layer starts at {start} on frame {n}")
        m["clips"][0]["hidden"]=True
        for profile in ("alpha","lossless"):
            a=picture(self.render("transparent-"+profile,m,profile,alpha=True),"rgba")
            bytes_per_frame=320*180*4
            check(a[3]<4 and abs(a[bytes_per_frame*5+(26*320+54)*4+3]-128)<6, f"alpha output {profile}")
        self.metrics["layers"]={"alpha":["prores_ks","ffv1"],"positions":7,"checked":14}

    def mixer(self):
        m=new_movie()
        m["clips"]=[clip("line","voice",12,36,"a","audio"),clip("background","piano",0,75,"m","audio")]
        raw=audio(self.render("raw-mix",m,"wav"))
        m["duck"]=True
        ducked=audio(self.render("ducked",m,"wav"))
        def dec(sig,sec,hz):
            start=round(48000*sec)
            return amp(sig[2*start:2*(start+9600):2],hz)
        before=dec(raw,1,920)
        after=dec(ducked,1,920)
        check(.02<before<.2 and after<before*.8 and after>0, f"music duck {before}->{after}")
        check(abs(dec(raw,1,440)-dec(ducked,1,440))<.001, "speech stays unchanged")
        m["clips"][0]["pan"]=1
        stem=audio(self.render("voice",m,"wav",bus="dialogue"))
        check(rms(stem[::2])<.00001 and rms(stem[1::2])>.01, "panned dialogue stem")
        check(dec(stem,1,920)<.001, "music excluded from stem")
        first=next(i//2 for i,x in enumerate(stem) if x>.001)
        check(abs(first-19200)<=2, f"audio onset {first}")
        self.metrics["audio"]={"sample":first,"duckDb":round(20*math.log10(after/before),2)}

    def profiles(self):
        m=new_movie("30", 480,270)
        m["clips"]=[clip("a","camera",0,12,src=.3,fadeOut=4,grade={"temperature":.21}),
                    clip("b","camera",12,19,src=.1,speed=1.5,fadeIn=4,opacity=.8,rotation=4,blur=.4),
                    clip("badge","glass",3,24,"x","image",x=55,y=48,w=90,h=60,opacity=.72),
                    clip("caption",None,0,29,"x","caption",text="What's here?  25%  明日",size=22,y=174,h=52),
                    clip("bed","piano",0,31,"m","audio",gain=-10)]
        found=service.formats()
        results={}
        for profile in found["profiles"]:
            key=profile["id"]
            if not profile["available"]:
                print("Unavailable",profile["name"],profile["missing"])
                continue
            path=self.render("profile-"+key,m,key,start=4,end=26,alpha=True)
            result={"bytes":path.stat().st_size}
            if profile["video"]:
                raw=picture(path,"rgb24")
                count=len(raw)//(480*270*3)
                check(count==(1 if profile["still"] else 22), f"{key} decoded {count} frames")
                result["frames"]=count
            if profile["audio"]:
                signal=audio(path)
                check(.005<rms(signal)<.9 and abs(len(signal)//2 - 35200)<4096,f"{key} audio")
                result["samples"]=len(signal)//2
            results[key]=result
            print("Verified",key,result)
        self.metrics["profiles"]=results
        self.metrics["version"]=found["version"]

    def finish(self):
        check(all(file_hash(Path(self.paths[k]))==sha for k,sha in self.originals.items()),"originals changed")
        self.metrics["unchanged"]=len(self.paths)
        (self.out/"checks.json").write_text(json.dumps(self.metrics,indent=2),encoding="utf-8")
        print("PASS",self.out/"checks.json")


def main():
    args=argparse.ArgumentParser()
    args.add_argument("--out",type=Path,required=True)
    args.add_argument("--profiles",action="store_true")
    args.add_argument("--only",nargs="+",choices=("timing","segmented","motion","continuity","layers","mixer","profiles"))
    opts=args.parse_args()
    opts.out.mkdir(exist_ok=True,parents=True)
    folder=Path(tempfile.mkdtemp(prefix="movie-",dir=opts.out)).resolve()
    print("Work",folder)
    suite=Suite(folder)
    suite.media()
    for name in opts.only or ["timing","segmented","motion","continuity","layers","mixer"]+(["profiles"] if opts.profiles else []):
        print("Checking",name)
        getattr(suite,name)()
    suite.finish()


if __name__=="__main__":
    main()
