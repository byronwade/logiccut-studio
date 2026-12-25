"""Mock-only WebView verification of the recording-to-edit handoff.

Uses generated fixture files and an isolated user-data directory.
Requires a build embedding the staged movie assets.
"""
from __future__ import annotations

import argparse
import json
from pathlib import Path
import sys
import time

if not (Path(__file__).resolve().parent/"verify_movie_ui.py").exists():
    sys.path.append(str(Path.cwd()/"scripts"))
import verify_movie_ui as ui
from verify_movie import check, ff

base_inputs = ui.inputs


def inputs(out):
    originals = base_inputs(out)
    takes = out/"takes"
    music, speech, camera = [item["clips"][0]["path"] for item in originals["layers"][:3]]
    file = takes/"Program.mp4"
    ff("-i", camera, "-i", speech, "-i", music, "-map", "0:v", "-map", "1:a", "-map", "2:a",
       "-c:v", "copy", "-c:a", "aac", "-threads:a", "1", "-t", "4", file)
    overlay = takes/"Badge.mp4"
    ff("-f", "lavfi", "-i", "color=c=0x2858AE:size=192x108:rate=30:duration=4", "-i", music,
       "-c:v", "libx264", "-crf", "12", "-preset", "ultrafast", "-threads:v", "1", "-c:a", "aac",
       "-threads:a", "1", "-t", "4", overlay)

    def held(at, seconds, x, visible=True):
        return {"start": at, "in": at, "duration": seconds, "path": str(overlay),
                "visible": visible, "x": x, "y": 245, "w": 168, "h": 94, "order": 1}

    return {
        "id": "12345678-abcd-abcd-abcd-123456789012", "format": "logiccut.isolated/1",
        "name": "Studio session", "fpsNum": 30, "fpsDen": 1, "width": 640, "height": 360, "duration": 4,
        "program": {"path": str(file), "start": 0, "duration": 4, "frames": 120, "audioTracks": [1, 6]},
        "clean": {"path": camera, "start": 0, "duration": 4, "audioTracks": []},
        "layers": [
            {"name": "Badge", "clips": [held(0, 1, 18), held(1, 1, 18, False), held(2, 2, 452)]},
            {"name": "Name", "clips": [{"kind": "title", "text": "Golden hour", "x": 38, "y": 133,
                                       "w": 530, "h": 84, "size": 44, "align": "left", "order": 2,
                                       "start": 0, "duration": 4}]},
        ],
        "cuts": [{"at": 2, "scene": "scene-2"}],
        "omissions": [{"name": "Chat", "start": .5, "reason": "The source was unavailable."}],
    }


def verify(p, out, value, graphics=False, *_):
    errors = []
    p.set_default_timeout(16000)
    p.on("pageerror", lambda e: errors.append(str(e)))

    def current():
        return p.evaluate("()=>{const d=editorDesk.serialize();return d.items.find(s=>s.id===d.current).data}")

    def click(name):
        p.locator("[aria-label='"+name+"']:visible").first.click()

    def capture(tag):
        p.wait_for_timeout(220)
        p.screenshot(path=out/(tag+".png"))
        print(tag, flush=True)

    def act(op, **keys):
        return p.evaluate("a=>editorDesk.action(a)", {"tool": "movie", "op": op, **keys})

    def drain():
        p.evaluate("async()=>await editorDesk.drain()")

    try:
        deadline = time.monotonic()+28
        while not p.evaluate("()=>!!window.studio?.state?.studio"):
            if time.monotonic() > deadline:
                raise RuntimeError("Studio did not initialize")
            p.wait_for_timeout(125)
        check(p.evaluate("studio.state.studio.obs_mode!=='native'") and not graphics, "Require mock Studio")
        for file in ("movie.js", "movie-model.js", "movie.css"):
            want = (options.assets/file).read_text(encoding="utf-8-sig")
            got = p.evaluate("async f=>(await fetch(f)).text()", file)
            check(want == got.replace("\r\n", "\n"), "Rebuild with "+file)
        take = p.evaluate("s=>editorDesk.importIsolated(s)", value)
        drain()
        check(take["missing"] == 1 and not take["reused"], take)
        check(current()["capture"]["role"] == "layers", "Editable layers first")
        check(current()["markers"][0]["at"] == 60, "Cut timing")
        act("seek", at=.5)
        capture("live-layers")
        click("Take details")
        capture("take-details")
        click("Use only recorded mix 6")
        check([t["captureBus"] for t in current()["tracks"] if t.get("captureBus") and not t["mute"]] == [6],
              "Switch audio tracks")
        click("Remove Badge throughout this edit")
        check(not any(c.get("name") == "Badge" for c in current()["clips"]), "Removed all held placements")
        p.evaluate("panels.hide(false)")
        capture("without-badge")
        act("undo")
        check(sum(c.get("name") == "Badge" for c in current()["clips"]) == 3, "Undo badge removal")
        badge = next(c for c in current()["clips"] if c.get("name") == "Badge" and c["at"] == 0)
        act("move", clip=badge["id"], at=.25)
        act("select", clip=badge["id"])
        act("seek", at=.5)
        before = current()
        check(not any(x in json.dumps(p.evaluate("editorDesk.context()")) for x in ("sourceId", "audioTracks", "Program.mp4", "Chat", "Badge.mp4", value["id"])),
              "No identity or path leakage")
        click("Compare with the original")
        drain()
        check(current()["capture"]["role"] == "program", "Reference")
        check(current()["tracks"][0]["locked"], "Protected master")
        check(abs(p.evaluate("editorDesk.context().at")-7/30)<.00001, "Original frame follows the move")
        rejected = p.evaluate("""async()=>{try{
            const id=editorDesk.context().clips[0].id;await editorDesk.action({tool:'movie',op:'remove',clip:id});return false;
            }catch{return true;}}""")
        check(rejected and len(current()["clips"]) == 1, "Cannot remove the original")
        capture("locked-program")
        click("Return to layers")
        drain()
        check(current()["clips"] == before["clips"], "Return keeps manual edits")
        check(abs(p.evaluate("editorDesk.context().at")-.5)<.00001, "Return follows edit frame")
        again = p.evaluate("v=>editorDesk.importSession(v)", value)
        check(again["reused"] and again["id"] == take["id"], "Reopen did not create duplicates")
        check(current()["clips"] == before["clips"], "Edits survived reopen")
        doc_id = p.evaluate("async()=>(await projectDesk.save(true,true,'Isolated proof')).id")
        p.evaluate("id=>projectDesk.open(id)", doc_id)
        drain()
        check(current()["clips"] == before["clips"], "Saved edit round trip")
        times = p.evaluate("editorDesk.serialize().items.map(p=>p.data.capture?.role)")
        check(times.count("layers")==1 and times.count("program")==1, "Exactly one protected reference")
        check(not errors, errors)
        capture("restored")
        (out/"isolated-ui.json").write_text(json.dumps({"opened": take, "reopened": again, "protected": rejected,
            "layers": times, "errors": errors}, indent=2), encoding="utf-8")
    except Exception:
        print(errors, flush=True)
        capture("issue")
        raise


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", type=Path, required=True)
    ap.add_argument("--exe", type=Path, required=True)
    ap.add_argument("--assets", type=Path, default=Path.cwd()/"studio-ui")
    options = ap.parse_args()
    ui.inputs, ui.verify = inputs, verify
    ui.run(options.out.resolve(), options.exe.resolve(), False, False, False)
