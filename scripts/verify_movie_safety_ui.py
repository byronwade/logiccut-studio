"""Verify project saves and close protection in an isolated, synthetic Studio.

Build the app with the matching movie, timeline, project and shutdown hooks
before running. The code never opens real media, devices or output channels.
"""
from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import shutil
import sys
import time

if not (Path(__file__).resolve().parent/"verify_movie_ui.py").exists():
    sys.path.append(str(Path.cwd()/"scripts"))
import verify_movie_ui as ui
from verify_movie import check, file_hash


def verify(p, out, incoming, graphics=False, *_):
    errors = []
    p.on("pageerror", lambda e: errors.append(str(e)))
    p.set_default_timeout(18000)

    def wait(expr, seconds=30):
        deadline = time.monotonic()+seconds
        while not p.evaluate(expr):
            if time.monotonic() > deadline:
                raise RuntimeError(expr)
            p.wait_for_timeout(125)

    def shot(name):
        p.wait_for_timeout(150)
        p.screenshot(path=out/(name+".png"))
        print(name, flush=True)

    def movie():
        return p.evaluate("()=>{const d=editorDesk.serialize();return d.items.find(s=>s.id===d.current).data}")

    def source(path):
        p.evaluate("""path=>{
            if(editorDesk.active())editorDesk.source();
            else showRoom('edit');
            setMediaField('logiccutFile',path);
        }""", str(path))
        wait("()=>timeline.description()?.duration>3")

    def test_render():
        return p.evaluate("""async()=>{
            const d=editorDesk.serialize(),movie=d.items.find(i=>i.id===d.current).data;
            const entries=movie.assets.map(({id,path,grant})=>({id,path,grant}));
            const args={movie,entries,profile:'web',options:{width:640,height:360,start:0,end:120}};
            try{
                const {id}=await native('studio_movie',{action:'render',args});
                return {id};
            }catch(e){return {error:String(e)};}
        }""")

    try:
        wait("()=>!!window.studio?.state?.studio")
        check(not graphics and p.evaluate("studio.state.studio.obs_mode!=='native'"), "Require mock Studio")
        for filename in ("movie.js", "timeline.js"):
            source_js=(options.assets/filename).read_text(encoding="utf-8-sig")
            loaded=p.evaluate("async f=>(await fetch(f)).text()", filename)
            check(source_js == loaded.replace("\r\n", "\n"), "Rebuild with "+filename)
        # Only the independent copy gets a simulated out-of-band timestamp change.
        scene = json.loads(json.dumps(incoming))
        generated = Path(scene["layers"][2]["clips"][0]["path"])
        record = out/"recordings"/"Safety proof.mp4"
        record.parent.mkdir(exist_ok=True)
        check(not record.exists(), "Fresh fixture required")
        shutil.copyfile(generated, record)
        initial = file_hash(record)
        scene["layers"][2]["clips"][0]["path"] = str(record)
        p.evaluate("s=>editorDesk.importSession(s)", scene)
        p.evaluate("editorDesk.drain()")
        title = next(c for c in movie()["clips"] if c["kind"] == "title")
        p.locator('#moviePlane [data-layer="'+title["id"]+'"]').dblclick()
        focus = '#moviePlane [contenteditable="plaintext-only"]'
        p.wait_for_selector(focus)
        p.keyboard.press("Control+a")
        p.keyboard.insert_text("Closing titles")
        check(p.locator(focus).count()==1, "Title still has focus")
        p.evaluate("projectDesk.checkpoint()")
        check(next(c for c in movie()["clips"] if c["id"] == title["id"])["text"]=="Closing titles",
              "Explicit save finishes an inline draft")
        shot("inline-title")
        source(record)
        p.evaluate("timeline.action({op:'range',start:.25,end:3.375})")
        p.evaluate("timeline.action({op:'marker',time:1.25,name:'Show opening'})")
        p.evaluate("""path=>editorDesk.rememberGrade(path,{exposure:.35,contrast:.1,
                 saturation:0,temperature:0,tint:0,look:'warm'})""", str(record))
        saved = p.evaluate("async()=>{await projectDesk.checkpoint();return projectDesk.summary().id}")
        p.evaluate("projectDesk.open(null,null,'Second project')")
        source(record)
        check(p.evaluate("!timeline.description().marked&&!timeline.description().markers.length"),
              "No Clip data leaked into another project")
        p.evaluate("id=>projectDesk.open(id)", saved)
        check(p.evaluate("!document.querySelector('#logiccutFile').value&&!studio.state.clipPath"),
              "Saved decisions do not grant preview or reopen a path")
        source(record)
        recovered = p.evaluate("timeline.description()")
        check(recovered["marked"] and recovered["start"]==.25 and recovered["end"]==3.375, recovered)
        check(recovered["markers"] == [{"time":1.25,"name":"Show opening"}], "Recovered marker")
        check(p.evaluate("path=>grading.fileGrade(path)?.look",str(record)) == "warm", "Recovered grade")
        shot("clip-recovered")
        p.evaluate("editorDesk.open()")
        p.evaluate("editorDesk.drain()")
        check(any(c.get("text")=="Closing titles" for c in movie()["clips"]), "Title restored")
        previous = record.stat()
        try:
            os.utime(record,ns=(previous.st_atime_ns,previous.st_mtime_ns+2_000_000_000))
            result = test_render()
            check("linked source changed" in result.get("error","").lower(), result)
        finally:
            os.utime(record, ns=(previous.st_atime_ns,previous.st_mtime_ns))
        print("Changed source blocked", flush=True)
        active = False
        if options.queue:
            job = test_render()
            check("id" in job,job)
            try:
                active = p.evaluate("""async()=>{
                    try{await editorDesk.beforeClose();return false;}
                    catch(e){return String(e).toLowerCase().includes('export');}
                }""")
                check(active,"Queued export prevents close")
                if options.native_close:
                    denied = p.evaluate("""async()=>{
                        try{await native('studio_window_close');return false;}
                        catch(e){return String(e).toLowerCase().includes('movie');}
                    }""")
                    check(denied, "Closing lease refused exit")
            finally:
                p.evaluate("id=>native('studio_movie',{action:'cancel',args:{id}})",job["id"])
                wait("async()=>!(await native('studio_movie',{action:'watch'})).jobs.some(j=>['queued','running'].includes(j.status))")
            p.evaluate("editorDesk.beforeClose()")
        check(file_hash(record) == initial, "Source bytes unchanged")
        check(not errors, errors)
        (out/"safety-ui.json").write_text(json.dumps({"inline":True,"clipRange":[.25,3.375],"marker":True,
            "grade":True,"boundary":True,"staleBlocked":True,"exportChecked":active,
            "nativeCloseChecked":bool(active and options.native_close),"sourceHash":initial},indent=2),encoding="utf-8")
        shot("safe-reopen")
    except Exception:
        print(errors, flush=True)
        shot("issue")
        raise


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("--out",type=Path,required=True)
    ap.add_argument("--exe",type=Path,required=True)
    ap.add_argument("--assets",type=Path,default=Path.cwd()/"studio-ui")
    ap.add_argument("--queue",action="store_true")
    ap.add_argument("--native-close",action="store_true")
    options = ap.parse_args()
    if options.native_close and not options.queue:
        ap.error("--native-close requires --queue")
    ui.verify=verify
    ui.run(options.out.resolve(),options.exe.resolve(),False,False,False)
