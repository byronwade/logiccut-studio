"""Encode and independently decode local movie presets on synthetic footage.

    python -B scripts/verify_movie_production.py --out WORK --all
    python -B scripts/verify_movie_production.py --out WORK --keys alpha wav_16

A single FFmpeg process runs at a time. Does not use cameras, the network or project files.
"""
from array import array
import argparse
import copy
from fractions import Fraction
import hashlib
import json
import math
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time
import wave

sys.path.insert(0, str(Path(__file__).resolve().parent))
import studio_movie as service


def check(result, label):
    if not result:
        raise AssertionError(label)


def signature(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


WIDTH, HEIGHT = 320, 128
RATE = "30000/1001"
FRAMES = 15


def create_sample(target):
    hz = 48000
    sound = array("h")
    for i in range(hz):
        t = i / hz
        # Two distinct channels. Brief tone bursts cross-check sample timing,
        # including codecs with priming/delay.
        for f in (400, 800):
            pulse = 0.36*math.sin(math.tau*2500*t) if .073 <= t < .105 or .341 <= t < .373 else 0
            sound.append(round(32767*(.22*math.sin(math.tau*f*t) + pulse)))
    if sys.byteorder == "big":
        sound.byteswap()
    with wave.open(str(target), "wb") as w:
        w.setparams((2, 2, hz, 0, "NONE", ""))
        w.writeframes(sound.tobytes())
    return {"format":"logiccut.movie/1", "title":"Delivery", "rate":RATE,
            "width":WIDTH, "height":HEIGHT, "background":"#000000", "limiter":False,
            "tracks":[{"id":"v","role":"picture"}, {"id":"a","role":"dialogue"}],
            "assets":[{"id":"signal",**service.probe(target)}],
            "clips":[
                {"id":"bar","at":0,"n":FRAMES,"kind":"solid","track":"v","color":"#ffffff",
                 "x":8,"y":10,"w":52,"h":72,
                 "keys":{"x":[{"frame":0,"value":8},{"frame":FRAMES-1,"value":224}]}},
                {"id":"translucent","at":0,"n":FRAMES,"kind":"solid","track":"v","color":"#ff7777",
                 "opacity":.5,"x":12,"y":92,"w":92,"h":28},
                {"id":"tone","at":0,"n":FRAMES,"kind":"audio","track":"a","asset":"signal"}]}


def decode(work, movie, path, profile, result, options):
    video = profile["video"]
    sound = profile["audio"] and not options.get("silent")
    width, height = result["width"], result["height"]
    rate = Fraction(str(options.get("frameRate", movie["rate"])))
    hz, channels = options.get("sampleRate",48000), options.get("channels",2)
    start, end = options.get("start",0), options.get("end",FRAMES)
    seconds = (end-start)/Fraction(movie["rate"])
    count = 1 if profile["still"] else max(1,math.floor(rate*seconds + Fraction(1,2)))
    look = "showinfo"
    if video:
        # Read colors the way a high-definition player would. It trusts the label, and an unlabeled file means BT.709.
        found = json.loads(subprocess.run([service.FFPROBE, "-v","error","-select_streams","V:0","-show_entries",
            "stream=pix_fmt,color_space","-of","json",str(path)], capture_output=True, timeout=120,
            creationflags=service.CREATE).stdout)["streams"][0]
        if found["pix_fmt"].startswith("yuv") and found.get("color_space","unknown") == "unknown":
            look = "scale=in_color_matrix=bt709,showinfo"
    raw = work/"checked.rgba"
    samples = work/"checked.s16"
    command = [service.FFMPEG, "-hide_banner", "-nostdin", "-n", "-loglevel", "info", "-xerror",
               "-threads","1", "-filter_threads","1", "-filter_complex_threads","1","-i",str(path)]
    if video:
        command += ["-map","0:V:0","-vf",look,"-fps_mode","passthrough","-pix_fmt","rgba",
                    "-threads:v","1","-f","rawvideo",str(raw)]
    if sound:
        command += ["-map","0:a:0","-c:a","pcm_s16le","-threads:a","1","-f","s16le",str(samples)]
    p=subprocess.run(command, stdin=subprocess.DEVNULL, capture_output=True, timeout=120, creationflags=service.CREATE)
    log=p.stderr.decode("utf-8","replace")
    (work/"decode.log").write_text(log, encoding="utf-8")
    check(p.returncode == 0, log[-900:])
    record = {"bytes":path.stat().st_size, "profile":profile["name"], "file":path.name}
    try:
        if video:
            data=raw.read_bytes()
            frame_size = width*height*4
            check(len(data) == frame_size*count, f"Decoded {len(data)//frame_size} expected {count} frames")
            def pixel(frame, x, y):
                i=frame*frame_size+4*(width*y+x)
                return data[i:i+4]
            opening=pixel(0,28,36)
            check(min(opening[:3])>=174, f"First frame changed {list(opening)}")
            if count >= 4 and start==0 and end==FRAMES:
                ending=pixel(count-1,237,36)
                check(min(ending[:3])>=174, f"Last frame changed {list(ending)}")
                check(max(pixel(count-1,28,36)[:3])<72, "Opening bar remains on last frame")
            # Half-opaque #ff7777. Clear canvas keeps the full color, a black one halves it.
            # OpenEXR stores linear light multiplied by alpha.
            tint = [255,119,119] if options["alpha"] else [128,60,60]
            if profile["id"]=="exr":
                tint = [round(255*(v/255)**2.4*(.5 if options["alpha"] else 1)) for v in tint]
            shown = list(pixel(0,64,104)[:3])
            check(max(abs(a-b) for a,b in zip(shown,tint))<=9, f"Color changed {shown} expected {tint}")
            record["color"]=shown
            if options["alpha"]:
                alpha=[pixel(0,300,110)[3],pixel(0,42,104)[3],opening[3]]
                check(alpha[0]<6 and abs(alpha[1]-128)<8 and alpha[2]>247, f"Alpha failed {alpha}")
                record["alpha"]=alpha
            # FFmpeg can run two log lines together, so another word may touch the frame number.
            pts=[float(t) for t in re.findall(r"n:\s*\d+\s+pts:\s*[-\d]+\s+pts_time:([-+\d.eE]+)",log)]
            check(len(pts)==count, f"Found {len(pts)} decoded timestamps of {count}")
            if count>1:
                gaps=[b-a for a,b in zip(pts,pts[1:])]
                check(min(gaps)>0,"Repeated timestamp")
                error=max(abs(a-pts[0]-float(i/rate)) for i,a in enumerate(pts))
                # WebP and Matroska clocks have millisecond ticks. GIF uses centiseconds.
                tolerance = .011 if profile["id"]=="gif" else .0021
                check(error<tolerance, f"Peak timestamp error {error:.6f} s")
                record["peakClockErrorMs"]=round(error*1000,4)
            check(result["frames"]==count, "Result count")
            record["frames"]=count
            record["firstRGB"]=list(opening[:3])
            record["rate"]=str(rate)
        if sound:
            signal=array("h")
            signal.frombytes(samples.read_bytes())
            if sys.byteorder=="big":
                signal.byteswap()
            n=len(signal)//channels
            exact=round(hz*end/Fraction(movie["rate"]))-round(hz*start/Fraction(movie["rate"]))
            codec=profile["acodec"]
            lossless=codec.startswith("pcm_") or codec in {"flac","alac"}
            check(abs(n-exact) <= (1 if lossless else 4096), f"{n} of {exact} samples")
            levels=[]
            offsets=[]
            for c in range(channels):
                wave_in=signal[c::channels]
                def strength(start_at, length, frequency):
                    segment=wave_in[start_at:start_at+length]
                    if not segment:
                        return 0
                    a=math.tau*frequency/hz
                    return 2*math.hypot(sum(s*math.cos(i*a) for i,s in enumerate(segment)),
                                        sum(s*math.sin(i*a) for i,s in enumerate(segment)))/len(segment)/32768
                level=strength(n//3,round(hz*.075),400 if c==0 else 800)
                check(level>(.055 if channels==1 else .12), f"Missing channel {c}, level {level}")
                levels.append(round(level,4))
                marker=round((.073-float(start/Fraction(movie["rate"])))*hz)
                if 0 <= marker < n-round(.045*hz):
                    stride=max(4,round(hz*.002))
                    burst=next((i for i in range(0,min(n,marker+4096),stride) if strength(i,stride,2500)>.16),None)
                    check(burst is not None, "Missing audio marker")
                    offset=burst-marker
                    check(abs(offset)<=(2*stride if lossless else 2048), f"Audio marker skew {offset} samples")
                    offsets.append(offset)
            record.update(samples=n, sampleRate=hz, channels=channels, levels=levels, onsetErrors=offsets)
    finally:
        raw.unlink(missing_ok=True)
        samples.unlink(missing_ok=True)
    return record


def checks(stage, profile, key, movie, source, **changes):
    target=stage/key
    target.mkdir()
    settings={"alpha":profile["alpha"],**changes}
    args={"profile":profile["id"], "options":settings, "movie":movie}
    details=service.render(args, {"signal":source}, target)
    (target/"export.json").write_text(json.dumps(details,indent=2),encoding="utf-8")
    path=target/details["name"]
    check(path.stat().st_size == details["bytes"] > 0,"Empty file")
    return decode(target,movie,path,profile,details,settings)


def vertical(stage, key):
    """Phone video is 1080 wide, which not every encoder accepts. The answer must be plain, not a crash."""
    movie={"format":"logiccut.movie/1","title":"Phone","rate":"30","width":1080,"height":1920,
           "tracks":[{"id":"v","role":"picture"}],"assets":[],
           "clips":[{"id":"bar","at":0,"n":1,"kind":"solid","track":"v","color":"#ffffff"}]}
    target=stage/("vertical-"+key)
    target.mkdir()
    try:
        service.render({"profile":key,"options":{},"movie":movie},{},target)
    except service.MovieError as exc:
        return str(exc)
    return ""


def photo(stage):
    """A photo slideshow has no footage to take its color from. It must still match on an HD player."""
    still=stage/"photo.jpg"
    made=subprocess.run([service.FFMPEG,"-v","error","-f","lavfi","-i","color=c=#3a7fd0:s=640x360,format=gbrp","-vf",
        "scale=out_color_matrix=bt601:out_range=pc,format=yuvj444p","-frames:v","1","-q:v","1","-update","1",str(still)],
        capture_output=True,timeout=120,creationflags=service.CREATE)
    check(made.returncode==0,"Make a photo")
    movie={"format":"logiccut.movie/1","title":"Photo","rate":"30","width":640,"height":360,
           "tracks":[{"id":"v","role":"picture"}],"assets":[{"id":"p",**service.probe(still)}],
           "clips":[{"id":"a","at":0,"n":3,"kind":"image","asset":"p","track":"v"}]}
    target=stage/"photo"
    target.mkdir()
    result=service.render({"profile":"web","options":{},"movie":movie},{"p":still},target)
    raw=subprocess.run([service.FFMPEG,"-v","error","-i",str(target/result["name"]),"-frames:v","1","-vf",
        "scale=in_color_matrix=bt709,format=rgb24","-f","rawvideo","-"],capture_output=True,timeout=120,creationflags=service.CREATE).stdout
    shown=list(raw[(180*640+320)*3:][:3])
    check(len(shown)==3 and max(abs(a-b) for a,b in zip(shown,(58,127,208)))<=3,f"Photo color changed {shown}")
    return shown


def ffmpeg(*args):
    done=subprocess.run([service.FFMPEG,"-v","error","-y",*map(str,args)],capture_output=True,timeout=180,creationflags=service.CREATE)
    check(done.returncode==0,done.stderr.decode("utf-8","replace")[-400:])
    return done.stdout


def pixels(path, width, height, frame=0):
    """RGB at the middle of one frame."""
    raw=ffmpeg("-i",path,"-vf",f"select=eq(n\\,{frame}),format=rgb24","-frames:v","1","-f","rawvideo","-")
    at=3*(height//2*width+width//2)
    return list(raw[at:at+3])


def delays(path):
    """Read GIF frame delays from the file itself, in hundredths of a second."""
    raw=path.read_bytes()
    return [int.from_bytes(raw[m.start()+4:m.start()+6],"little") for m in re.finditer(rb"\x21\xf9\x04...\x00\x00?[\x2c\x21]|\x21\xf9\x04....\x00\x2c",raw,re.S)]


def webp_delays(path):
    raw=path.read_bytes()
    found=[]
    at=12
    while at+8<=len(raw):
        size=int.from_bytes(raw[at+4:at+8],"little")
        if raw[at:at+4]==b"ANMF":
            found.append(int.from_bytes(raw[at+20:at+23],"little"))
        at+=8+size+size%2
    return found


def plain(width, height, rate, length, fill="#4080C0"):
    return {"format":"logiccut.movie/1","title":"Plain","rate":rate,"width":width,"height":height,
            "tracks":[{"id":"v","role":"picture"},{"id":"w","role":"picture"}],"assets":[],
            "clips":[{"id":"fill","at":0,"n":length,"kind":"solid","track":"v","color":fill}]}


def make(stage, name, profile, movie, paths=None, **options):
    target=stage/name
    target.mkdir()
    result=service.render({"profile":profile,"options":options,"movie":movie},paths or {},target)
    return result,target/result["name"]


def refusal(stage, name, profile, movie):
    try:
        make(stage,name,profile,movie)
    except service.MovieError as exc:
        return str(exc)
    return ""


def loops(stage):
    """GIF and animated WebP keep their colors when joined, and play at the right speed from fast edits."""
    dots=[{"id":f"d{i}","at":1+i%9,"n":1,"kind":"solid","track":"w","color":"#101010","x":2,"y":2,"w":8,"h":8} for i in range(110)]
    joined=plain(320,180,"30",10)
    joined["clips"]+=dots
    shown={}
    for name,movie in (("one",plain(320,180,"30",10)),("joined",joined)):
        result,path=make(stage,"gif-"+name,"gif",movie)
        check((result["chunks"]>1)==(name=="joined"),"GIF parts")
        shown[name]=[pixels(path,320,180,n) for n in (0,5,9)]
        for value in shown[name]:
            check(max(abs(a-b) for a,b in zip(value,(64,128,192)))<=3,f"GIF color {name} {shown[name]}")
    timing={}
    for rate in ("50","60000/1001","60","100","120"):
        length=60
        seconds=float(length/Fraction(rate))
        moving=plain(320,180,rate,length)
        moving["clips"].append({"id":"bar","at":0,"n":length,"kind":"solid","track":"w","color":"#ffffff","x":0,"y":0,"w":20,"h":180,
                                "keys":{"x":[{"frame":0,"value":0},{"frame":length-1,"value":300}]}})
        for profile,read,unit in (("gif",delays,100),("webp",webp_delays,1000)):
            result,path=make(stage,profile+"-"+rate.replace("/","_"),profile,moving)
            steps=read(path)
            check(result["rate"]=="50" and result["frames"]==len(steps),f"{profile} {rate} frames {result['frames']} {len(steps)}")
            check(min(steps)*1000/unit>=20,f"{profile} {rate} frames are too short for players {sorted(set(steps))}")
            check(abs(sum(steps)/unit-seconds)<=.041,f"{profile} {rate} lasts {sum(steps)/unit}, not {seconds}")
            timing[profile+" "+rate]=[len(steps),sum(steps)/unit]
    return {"colors":shown,"timing":timing}


def high_range(stage):
    """HDR footage must look like standard video, carry a standard label and tell the person."""
    done={}
    for name,transfer,code in (("pq","smpte2084",16),("hlg","arib-std-b67",18)):
        clip=stage/(name+".mp4")
        # Mid gray, 100 nits, then white at 203 nits, then a saturated patch, side by side.
        level=(.508,.581) if name=="pq" else (.5,.75)
        chart=(f"color=c=black:s=320x180:r=30:d=0.4,format=gbrp10le,geq=r='1023*if(lt(X,160),{level[0]},{level[1]})'"
               f":g='1023*if(lt(X,160),{level[0]},{level[1]})':b='1023*if(lt(X,160),{level[0]},{level[1]})',"
               "scale=out_color_matrix=bt2020nc:out_range=tv,format=yuv420p10le")
        ffmpeg("-f","lavfi","-i",chart,"-c:v","libx265","-x265-params",
               f"log-level=error:colorprim=9:transfer={code}:colormatrix=9","-color_primaries","bt2020","-color_trc",transfer,
               "-colorspace","bt2020nc","-tag:v","hvc1",clip)
        info=service.probe(clip)
        check(info["transfer"]==transfer,"HDR sample")
        movie={"format":"logiccut.movie/1","title":"High","rate":"30","width":320,"height":180,
               "tracks":[{"id":"v","role":"picture"},{"id":"w","role":"picture"}],
               "assets":[{"id":"h",**{k:v for k,v in info.items() if k!="transfer"}}],
               "clips":[{"id":"c","at":0,"n":10,"kind":"video","asset":"h","track":"v"}]}
        dense=copy.deepcopy(movie)
        dense["clips"]+=[{"id":f"d{i}","at":1+i%9,"n":1,"kind":"solid","track":"w","color":"#101010","x":2,"y":2,"w":8,"h":8} for i in range(110)]
        for label,edit,profile in (("one",movie,"web"),("joined",dense,"prores"),("still",movie,"png")):
            result,path=make(stage,f"{name}-{label}",profile,edit,{"h":clip})
            raw=ffmpeg("-i",path,"-vf","format=rgb24","-frames:v","1","-f","rawvideo","-")
            gray,white=(raw[3*(90*320+x)+1] for x in (80,240))
            tags=subprocess.run([service.FFPROBE,"-v","error","-show_entries","stream=color_space,color_transfer,color_primaries",
                                 "-of","json",str(path)],capture_output=True,text=True,creationflags=service.CREATE).stdout
            stream=json.loads(tags)["streams"][0]
            if profile!="png":
                check(stream.get("color_space")=="bt709","HDR matrix "+tags)
            check("2020" not in tags and "2084" not in tags and "b67" not in tags,"HDR label "+tags)
            check(gray+15<white<=235 and white>=165,f"HDR brightness {name} {label} {gray} {white}")
            check(any("HDR" in w for w in result["warnings"]),"Say that HDR was converted")
            done[f"{name} {label}"]=[gray,white,stream.get("color_space")]
    result,_=make(stage,"standard-note","png",plain(320,180,"30",2))
    check(result["warnings"]==[],"No HDR note without HDR")
    return done


def sizes(stage):
    """Odd sizes work for stills. Video names a size that works. Finished files must open."""
    odd=plain(641,361,"30",3)
    result,path=make(stage,"odd-still","png",odd)
    check((result["width"],result["height"])==(641,361) and max(abs(a-b) for a,b in zip(pixels(path,641,361),(64,128,192)))<=2,"Odd still")
    check("642 by 362" in refusal(stage,"odd-video","web",odd),"Name the nearest even size")
    make(stage,"even-video","web",odd,width=642,height=362)
    for side in (32,48):
        for profile in ("cineform","cineform_alpha"):
            words=refusal(stage,f"{profile}-{side}",profile,plain(side,side,"30",3))
            check(("48 by 48" in words) if (profile,side)==("cineform",32) else words=="",f"{profile} {side}: {words}")
    return True


def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("--out",type=Path,required=True)
    parser.add_argument("--keys",nargs="+",choices=sorted(service.PROFILES))
    parser.add_argument("--all",action="store_true")
    parser.add_argument("--rates",action="store_true")
    opts=parser.parse_args()
    opts.out.mkdir(parents=True,exist_ok=True)
    stage=Path(tempfile.mkdtemp(prefix="movie-profiles-",dir=opts.out)).resolve()
    print(stage, flush=True)
    inventory=service.formats()
    available={p["id"]:p for p in inventory["profiles"]}
    (stage/"capabilities.json").write_text(json.dumps(inventory,indent=2),encoding="utf-8")
    totals={"version":inventory["version"], "profiles":{}, "missing":{}, "errors":{}}
    source=stage/"fixture.wav"
    movie=create_sample(source)
    original=signature(source)
    (stage/"movie.json").write_text(json.dumps(movie,indent=2),encoding="utf-8")

    # The export list shows these words, so every format needs them.
    for p in inventory["profiles"]:
        check(p["about"].endswith(".") and len(p["about"])<=120, "Describe "+p["id"])
        check(p["group"] in {"watch","finish","sound","still"}, "Group "+p["id"])
    check([p["id"] for p in inventory["profiles"] if p["common"]]==list(service.COMMON), "Common formats come first")
    # Enough layers to be rendered in parts and joined again.
    dense=copy.deepcopy(movie)
    dense["clips"] += [{"id":f"dot{i}","at":1+i%(FRAMES-1),"n":1,"kind":"solid","track":"v","color":"#101010",
                        "x":304,"y":2,"w":8,"h":8} for i in range(100)]

    def verify(name, key, edit=movie, **args):
        item=available[key]
        if not item["available"]:
            totals["missing"][name]=item["missing"]
            print("Unavailable",name,item["missing"],flush=True)
            return
        stamp=time.monotonic()
        try:
            result=checks(stage,item,name,edit,source,**args)
            totals["profiles"][name]=result
            print("Verified",name,round(time.monotonic()-stamp,2),flush=True)
        except Exception as exc:
            totals["errors"][name]=str(exc)
            print("Issue",name,str(exc)[-350:],flush=True)
        check(signature(source)==original,"Source file changed")
        totals["unchanged"]=True
        (stage/"checks.json").write_text(json.dumps(totals,indent=2),encoding="utf-8")

    priority=["cineform_alpha","utvideo","exr","dpx","tga","avif","alac","ac3","mp2",
              "rgb","qtrle","prores_xq","dnx_444","v210","png_movie","caf","av1_web",
              "vp8","webp_still","cineform","wav_float","webp","gif"]
    keys=opts.keys or ([] if opts.rates and not opts.all else ["alpha","web","wav_16","exr","dnx_hq"])
    if opts.all:
        keys=list(dict.fromkeys([*priority,*available]))
    for key in keys:
        verify(key,key)
    if opts.rates:
        verify("video-23976-mono","prores_422",frameRate="24000/1001",sampleRate=44100,channels=1)
        verify("video-5994-stereo","lossless",frameRate="60000/1001",sampleRate=96000)
        verify("video-hd-silent","web",frameRate="25",silent=True)
        verify("sound-cd","wav_16",sampleRate=44100)
        verify("sound-studio","wav_float",sampleRate=96000,channels=1)
        verify("one-frame","web",frameRate="24",end=1)
        verify("selected-range","wav",sampleRate=44100,start=1,end=11)
        for key in ("prores_422","cineform_alpha","vp8","png_movie"):
            verify("joined-"+key,key,dense)
            check(json.loads((stage/("joined-"+key)/"export.json").read_text())["chunks"]>1,"Expected parts")
        verify("joined-5994","prores_422",dense,frameRate="60000/1001")
        for key in ("cineform","cineform_alpha"):
            check("divides by 16" in vertical(stage,key), "Explain the CineForm width")
        for key in ("prores_422","dnx_hq","v210"):
            check(vertical(stage,key)=="", "Vertical "+key)
        totals["vertical"]=True
        totals["photo"]=photo(stage)
        for key,test in (("loops",loops),("hdr",high_range),("sizes",sizes)):
            try:
                totals[key]=test(stage)
                print("Verified",key,flush=True)
            except (AssertionError,KeyError,service.MovieError) as exc:
                totals["errors"][key]=str(exc)
                print("Issue",key,str(exc)[-350:],flush=True)
        (stage/"checks.json").write_text(json.dumps(totals,indent=2),encoding="utf-8")
    print("Verified",len(totals["profiles"]),"Unavailable",len(totals["missing"]),"Issues",len(totals["errors"]),flush=True)
    check(bool(totals["profiles"]),"No verified encoders")
    check(not totals["errors"],list(totals["errors"]))


if __name__=="__main__":
    main()
