"""Supplement the unchanged movie UI checks with a decoded frame identity probe."""
import argparse
import json
import math
from fractions import Fraction
from pathlib import Path
import struct
import sys
import zlib
sys.path.append(str(Path.cwd()/"scripts"))
import verify_movie_ui as ui
ui.ROOT=Path.cwd()

original_inputs,original_verify=ui.inputs,ui.verify
charts=[]

def inputs(out):
    data=original_inputs(out)
    for rate in ("30","30000/1001"):
        path=out/"takes"/("Count-"+rate.replace("/","-")+".mp4")
        pixels=[]
        for frame in range(60):
            row=b"".join(bytes([235 if frame & (1<<k) else 16])*32 for k in range(6))
            pixels.append(row*108+b"\x80"*(192*54))
        ui.ff("-f","rawvideo","-pixel_format","yuv420p","-video_size","192x108",
              "-framerate",rate,"-i","pipe:0","-c:v","libx264","-pix_fmt","yuv420p",
              "-threads","1","-crf","12","-preset","ultrafast",path,data=b"".join(pixels))
        charts.append((rate,path))
    return data

def read_id(png):
    pos=8
    compressed=b""
    while pos+12<=len(png):
        size,tag=struct.unpack(">I4s",png[pos:pos+8])
        data=png[pos+8:pos+8+size];pos+=12+size
        if tag==b'IHDR':
            w,h,bits,kind=struct.unpack(">IIBB",data[:10])
            if bits!=8 or kind not in (2,6):
                raise RuntimeError("Unexpected screenshot type")
            step=3 if kind==2 else 4
        elif tag==b'IDAT':
            compressed+=data
    line=zlib.decompress(compressed)
    flag=line[0];row=bytearray(line[1:w*step+1])
    if flag in (1,3,4):
        for k in range(step,len(row)):
            left=row[k-step]
            row[k]=(row[k]+(left//2 if flag==3 else left)) % 256
    sample=[row[int((k+.5)*w/6)*step] for k in range(6)]
    if not all(x<65 or x>195 for x in sample):
        raise RuntimeError("Not a bar "+str(sample))
    return sum(1<<k for k,v in enumerate(sample) if v>125)

def probe(p,out):
    details=[]
    for rate,path in charts:
        source={"name":"Timing "+rate,"width":192,"height":108,"fps":float(Fraction(rate)),
                "layers":[{"name":"Chart","role":"picture","clips":[{"path":str(path)}]}]}
        p.evaluate("s=>editorDesk.importSession(s)",source)
        p.evaluate("async()=>{editorDesk.open();await editorDesk.drain()}")
        selector='#moviePlane .movie-layer:not([hidden]) video'
        v=p.locator(selector).first
        v.wait_for(state="visible",timeout=20000)
        fps=float(Fraction(rate))
        def read():
            for _ in range(100):
                ready=v.evaluate("n=>n.readyState>=2&&!n.seeking")
                if ready: break
                p.wait_for_timeout(25)
            if not ready: raise RuntimeError("No decoded frame")
            p.wait_for_timeout(80)
            r=v.bounding_box()
            pixels=p.screenshot(clip={"x":math.ceil(r["x"])+1,"width":int(r["width"])-2,
                                      "y":int(r["y"]+r["height"]*.56),"height":4})
            return read_id(pixels)
        for i in [1,3,14,29,30,37,38,39,45,55,7,23]:
            at=i/fps
            p.evaluate("at=>editorDesk.action({tool:'movie',op:'seek',at})",at)
            got=read()
            result=dict(rate=rate,expected=i,found=got,media=v.evaluate("n=>n.currentTime"))
            if got!=i:
                v.evaluate("(n,t)=>{n.currentTime=t}",(i+.25)/fps)
                result["interior"]=read()
            details.append(result)
        print("Frame probe",rate,[x for x in details if x["rate"]==rate and x["expected"]!=x["found"]],flush=True)
    (out/"frame-times.json").write_text(json.dumps(details,indent=2),encoding="utf-8")
    print("Settled frame count",sum(x["found"]==x["expected"] for x in details),"/",len(details),flush=True)
    if len(details)!=24 or any(x["found"]!=x["expected"] for x in details):
        raise AssertionError("Some settled source pictures differ from the timeline frame.")

def verify(p,out,*args,**kwargs):
    if not options.seek_only:
        original_verify(p,out,*args,**kwargs)
    else:
        for _ in range(240):
            if p.evaluate("()=>!!window.studio?.state?.studio"):break
            p.wait_for_timeout(100)
    probe(p,out)

if __name__=="__main__":
    ap=argparse.ArgumentParser()
    ap.add_argument("--exe",type=Path,required=True)
    ap.add_argument("--out",type=Path,required=True)
    ap.add_argument("--seek-only",action="store_true")
    options=ap.parse_args()
    ui.inputs=inputs
    ui.verify=verify
    ui.run(options.out.resolve(),options.exe.resolve(),False,False,False,False,"controls")
