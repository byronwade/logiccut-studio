"""A generated movie should open immediately as a verified, independent copy."""
import argparse
import json
import sys
import time
from pathlib import Path

if not (Path(__file__).resolve().parent/"verify_movie_ui.py").exists():
    sys.path.append(str(Path.cwd()/"scripts"))
import verify_movie_ui as ui
from verify_movie import check, file_hash


def verify(p, out, source, graphics=False, *_):
    errors = []
    p.set_default_timeout(24000)
    p.on("pageerror", lambda e: errors.append(str(e)))

    def wait(expr, seconds=35):
        deadline = time.monotonic()+seconds
        while not p.evaluate(expr):
            if time.monotonic()>deadline:
                raise RuntimeError(expr)
            p.wait_for_timeout(125)

    def active():
        return p.evaluate("()=>{const d=editorDesk.serialize();return d.items.find(s=>s.id===d.current)}")

    try:
        wait("()=>!!window.studio?.state?.studio")
        check(not graphics and p.evaluate("studio.state.studio.obs_mode!=='native'"), "Require mock Studio")
        for file in ("movie.js","movie-model.js"):
            source_js=(Path.cwd()/"studio-ui"/file).read_text(encoding="utf-8-sig")
            loaded=p.evaluate("async f=>(await fetch(f)).text()", file)
            check(source_js == loaded.replace("\r\n", "\n"), "Rebuild with "+file)
        p.evaluate("s=>editorDesk.importSession(s)",source)
        p.evaluate("editorDesk.drain()")
        before=active()
        check(len(before["data"]["assets"])==3,"Synthetic sources required")
        req=p.evaluate("""async()=>{
          const d=editorDesk.serialize(),movie=d.items.find(i=>i.id===d.current).data;
          const entries=movie.assets.map(({id,path,grant})=>({id,path,grant}));
          const args={movie,entries,profile:'archiveMovie',options:{}};
          return await native('studio_movie',{action:'archive',args});
        }""")
        for _ in range(320):
            result=p.evaluate("id=>native('studio_movie',{action:'watch',args:{id}})",req["id"])
            if result["status"] in ("done","error","cancelled"):
                break
            p.wait_for_timeout(200)
        check(result["status"]=="done",result.get("error", "Archive did not finish"))
        path=Path(result["result"]["path"])
        check(path.suffix==".lcmovie" and path.is_file(), "Movie file")
        p.evaluate("file=>editorDesk.drop([file])",str(path))
        p.click("[aria-label='Check the files and open a copy']")
        p.evaluate("editorDesk.drain()")
        after=active()
        check(before["id"]!=after["id"],"Independent copy")
        check(before["data"]["clips"]==after["data"]["clips"],"All decisions restored")
        clips=after["data"]["assets"]
        for c in clips:
            original=next(a for a in before["data"]["assets"] if a["id"]==c["id"])
            check(original["path"]!=c["path"],"Separate verified file")
            check(not c.get("offline"),"Restored link")
            check(file_hash(Path(c["path"]))==file_hash(Path(original["path"]))==c["sha256"],"Verified media hash")
        wait("()=>Array.from(document.querySelectorAll('#moviePlane video')).some(v=>v.videoWidth===640&&!v.error)")
        check(not errors,errors)
        p.screenshot(path=out/"verified-copy.png")
        saved=awaitable_save(p)
        p.evaluate("id=>projectDesk.open(id)",saved)
        p.evaluate("editorDesk.open()")
        p.evaluate("editorDesk.drain()")
        wait("()=>Array.from(document.querySelectorAll('#moviePlane video')).some(v=>v.videoWidth===640&&!v.error)")
        check(active()["data"]["clips"]==after["data"]["clips"],"Reopened copy")
        check(not errors,errors)
        p.screenshot(path=out/"reopened-copy.png")
        details={"files":len(clips),"clips":len(after["data"]["clips"]),"verified":True,"previewWidth":640,"reopened":True}
        (out/"archive-ui.json").write_text(json.dumps(details,indent=2),encoding="utf-8")
        print("Archive checked",details,flush=True)
    except Exception:
        print(errors,flush=True)
        p.screenshot(path=out/"archive-issue.png")
        raise


def awaitable_save(page):
    return page.evaluate("async()=>(await projectDesk.save(true,true,'Verified copy')).id")


if __name__=="__main__":
    ap=argparse.ArgumentParser()
    ap.add_argument("--out",type=Path,required=True)
    ap.add_argument("--exe",type=Path,required=True)
    settings=ap.parse_args()
    ui.verify=verify
    ui.run(settings.out.resolve(),settings.exe.resolve(),False,False,False)
