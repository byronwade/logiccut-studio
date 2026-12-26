"""Edit an animated GLB in the real Windows app, then switch projects and restart.

Only the two file dialogs are replaced, by fixed files in a fresh library. The
picker ticket, Python worker, revisions, copy rules and saved project are the
shipped code. Uses a development build. No device, network or user project.
"""

import argparse
import io
import json
import os
from pathlib import Path
import sys
import time
import uuid

from PIL import Image

sys.dont_write_bytecode = True
from studio_editable_set import Set
from verify_set_fixture import build
from verify_studio_mcp_ui import ROOT, desktop

SIZES = [("wide", 1680, 960), ("compact", 940, 648)]
DRAFT = {
    "name": "Host shot", "subject": "rig3d", "width": 640, "seconds": 1, "fps": 12,
}


class Studio:
    def __init__(self, page, out):
        self.p, self.out = page, out

    def wait(self, expr, seconds=30):
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            if self.p.evaluate(expr):
                return
            self.p.wait_for_timeout(80)
        raise TimeoutError(expr, self.p.locator("#toast").text_content(), self.note())

    def note(self):
        return self.p.evaluate("document.querySelector('.es-note:not([hidden])')?.textContent||''")

    def ready(self):
        self.wait("!!document.querySelector('.es-desk:not([hidden])[aria-busy=false] .es-canvas')")
        self.p.wait_for_timeout(150)

    def animation(self):
        self.p.evaluate("async ()=>await sceneDesk.open(current().id)")
        self.p.evaluate("async draft=>shotDesk.open(current(),null,{draft})", DRAFT)
        self.wait("animationDesk.active()&&!!document.querySelector('.es-launch')")

    def launch(self):
        self.p.locator(".es-launch").first.click()

    def field(self, name):
        return self.p.get_by_label(name, exact=True)

    def type(self, name, value):
        self.field(name).fill(str(value))
        self.field(name).press("Enter")
        self.ready()

    def value(self, name):
        return float(self.field(name).input_value())

    def pick(self, node):
        self.p.locator(".es-layer").select_option(value=str(node))
        self.ready()

    def versions(self):
        return self.p.locator(".es-history option").count()

    def current(self):
        return self.p.locator(".es-history").input_value()

    def shot(self, name):
        self.p.mouse.move(4, 4)
        self.p.wait_for_timeout(200)
        self.p.screenshot(path=self.out / (name + ".png"))

    def performers(self):
        """Screen bounds of the blue and red performers, as a share of the picture."""
        box = self.p.locator(".es-stage").bounding_box()
        picture = Image.open(io.BytesIO(self.p.locator(".es-stage").screenshot())).convert("RGB")
        w, h = picture.size
        found = {}
        for name, test in (
            ("blue", lambda r, g, b: b > r + 40 and b > g + 25),
            ("red", lambda r, g, b: r > b + 40 and r > g + 45),
        ):
            hits = [(i % w, i // w) for i, c in enumerate(picture.get_flattened_data()) if test(*c)]
            assert len(hits) > 300, (name, len(hits))
            xs, ys = [x for x, _ in hits], [y for _, y in hits]
            assert min(xs) > 1 and max(xs) < w - 2 and min(ys) > 1 and max(ys) < h - 2, name
            found[name] = round((max(ys) - min(ys)) / h, 3)
        return {"picture": [round(box["width"]), round(box["height"])], **found}

    def fits(self):
        problems = self.p.evaluate("""()=>{
          const out=[],root=document.querySelector('.es-desk');
          for(const n of root.querySelectorAll('.es-bar,.es-view-tools')){
            if(n.hidden)continue;
            if(n.scrollWidth>n.clientWidth+1)out.push('overflow '+n.className);
          }
          for(const n of root.querySelectorAll('button,select,input')){
            const r=n.getBoundingClientRect();if(!r.width)continue;
            if(r.left<-1||r.right>innerWidth+1||r.bottom>innerHeight+1)out.push('off screen '+n.className);
            if(!n.getAttribute('aria-label'))out.push('unnamed '+n.className);
          }
          for(const n of root.querySelectorAll('*')){
            if(![...n.childNodes].some(c=>c.nodeType===3&&c.data.trim())||!n.getClientRects().length)continue;
            const size=parseFloat(getComputedStyle(n).fontSize);
            if(size&&size<12)out.push('small text '+size+' '+n.className);
          }
          return out;}""")
        assert not problems, problems


KEEP_HANDLE = "()=>{window.__old=projectDesk.editableSetAccess();window.__set=__old.recall();}"
OLD_HANDLE = """async ({document,revision})=>{
  const kept=__old.recall(),before=JSON.stringify(projectDesk.editableSetAccess().recall());
  __old.remember(document,{document,revision});
  const after=JSON.stringify(projectDesk.editableSetAccess().recall());
  let error='';try{await __old.invoke('inspect_glb_set',{document});}catch(e){error=e.message;}
  return {kept,same:before===after,error};}"""


def refused(result):
    assert result["kept"] is None and result["same"] and "project changed" in result["error"], result


def first_session(exe, out, info):
    exports = out.with_name(out.name + "-exports") / "Scene.glb"
    source = (out / "set-fixture/Source.glb").read_bytes()
    with desktop(exe, out) as (p, _):
        s = Studio(p, out)
        for name in ["editable-session.js", "editable-view.js", "editable-surface.js", "editable-set.js",
                     "editable-set.css", "three.min.js"]:
            actual = p.evaluate("async path=>(await fetch(path)).text()", name).replace("\r\n", "\n")
            assert actual == (ROOT / "studio-ui" / name).read_text(encoding="utf-8-sig"), name
        p.set_viewport_size({"width": 1680, "height": 960})
        s.animation()

        # A canceled picker leaves the shot, and the next project switch, alone.
        (out / "set-fixture/cancel").write_bytes(b"")
        s.launch()
        s.wait("!document.querySelector('.es-launch').disabled")
        assert not p.locator(".es-desk:not([hidden])").count()
        # That was the first untitled project, which has no ticket of its own.
        assert p.evaluate("projectDesk.windowTicket()") is None
        p.evaluate(KEEP_HANDLE)
        p.evaluate("projectDesk.open(null,null,'After cancel')")
        fake = {"document": str(uuid.uuid4()), "revision": str(uuid.uuid4())}
        refused(p.evaluate(OLD_HANDLE, fake))
        (out / "set-fixture/cancel").unlink()
        s.animation()

        s.launch()
        s.ready()
        framing = {}
        for name, width, height in SIZES:
            p.set_viewport_size({"width": width, "height": height})
            p.wait_for_timeout(250)
            s.fits()
            s.shot("open-" + name)
            framing[name] = s.performers()
        p.set_viewport_size({"width": 1680, "height": 960})
        print("Framing", framing, flush=True)
        labels = p.evaluate("[...document.querySelectorAll('.es-desk option')].map(o=>o.textContent).join(' ')")
        assert "Private" not in labels

        # One layer: move, light, surface, lens. Each is one version.
        s.pick(info["lamp"])
        s.type("Light intensity", 45)
        s.field("Move controls").click()
        s.type("X Position in meters", 2.25)
        assert s.versions() == 3
        p.keyboard.press("Control+z")
        s.wait("document.querySelector('.es-desk').getAttribute('aria-busy')==='false'")
        s.ready()
        assert abs(s.value("X Position in meters") - 1.8) < 1e-3
        s.field("Redo the set change").click()
        s.ready()
        assert abs(s.value("X Position in meters") - 2.25) < 1e-3 and s.versions() == 3
        # Tab still walks the row after a value is saved.
        s.field("X Position in meters").fill("2.5")
        s.field("X Position in meters").press("Tab")
        s.ready()
        assert p.evaluate("document.activeElement.getAttribute('aria-label')") == "Y Position in meters"

        s.pick(info["prop"])
        s.field("Surface controls").click()
        p.locator(".es-color").evaluate(
            "e=>{e.value='#30d060';for(const k of ['input','change'])e.dispatchEvent(new Event(k))}")
        s.ready()
        assert p.locator(".es-color").input_value() == "#30d060"
        s.type("Time in seconds", 1.25)
        s.field("Move controls").click()
        s.type("Z Position in meters", 1.4)
        s.shot("edited")
        body = info["actors"][0]["bones"][3]
        s.pick(body)
        s.shot("joint")
        s.pick(info["actors"][0]["face"])
        s.field("Face controls").click()
        s.shot("face")
        for name, width, height in SIZES:
            p.set_viewport_size({"width": width, "height": height})
            for node in (info["prop"], info["lamp"], info["camera"], info["actors"][0]["face"]):
                s.pick(node)
                for mode in p.locator(".es-mode").all():
                    mode.click()
                    p.wait_for_timeout(60)
                    s.fits()
            s.pick(info["prop"])
            s.field("Surface controls").click()
            s.shot("surface-" + name)
        p.set_viewport_size({"width": 1680, "height": 960})
        s.field("Move controls").click()

        # Space plays; Space again stops.
        p.locator(".es-desk").focus()
        p.keyboard.press(" ")
        p.wait_for_timeout(500)
        assert p.locator(".es-play").get_attribute("aria-label") == "Pause animation"
        p.keyboard.press(" ")
        assert p.locator(".es-play").get_attribute("aria-label") == "Play animation"

        # A copy keeps the camera and private names. It never replaces a file.
        s.field("Save an editable GLB copy").click()
        s.ready()
        assert "Saved" in s.note(), s.note()
        copy = Set(exports.read_bytes())
        original = Set(source)
        camera = info["camera"]
        assert copy.nodes[camera] == original.nodes[camera] and copy.m["cameras"] == original.m["cameras"]
        assert [n.get("name") for n in copy.nodes] == [n.get("name") for n in original.nodes]
        assert copy.m["skins"] == original.m["skins"]
        assert copy.lights[0]["intensity"] == 45
        saved_bytes = exports.read_bytes()
        s.field("Save an editable GLB copy").click()
        s.ready()
        assert "new GLB filename" in s.note(), s.note()
        assert exports.read_bytes() == saved_bytes

        # An old window cannot write over a newer version.
        # A paged read carries numbers only, and a page from before an edit is refused.
        ask = "async ({action,args})=>{try{return {ok:await native('studio_shot',{action,args})}}catch(e){return {error:String(e.message||e)}}}"
        document = p.evaluate("projectDesk.editableSetAccess().recall().document")
        status = p.evaluate(ask, {"action": "inspect_glb_set", "args": {"document": document}})["ok"]
        page = {"document": document, "generation": status["generation"], "selection": {
            "node": info["prop"], "primitive": 0, "clip": 0, "path": "translation", "offset": 0}}
        layer = p.evaluate(ask, {"action": "read_glb_layer", "args": page})
        text = json.dumps([status, layer])
        assert "ok" in layer and "Private" not in text and ".glb" not in text and str(out) not in text, layer
        s.type("Time in seconds", 0)
        s.type("Y Position in meters", 0.35)
        for action, args in (
            ("read_glb_layer", page),
            ("edit_glb_set", {"document": document, "generation": status["generation"], "changes": [
                {"node": info["lamp"], "kind": "light", "rgb": [1, 1, 1], "intensity": 5}]}),
        ):
            answer = p.evaluate(ask, {"action": action, "args": args})
            assert "changed" in answer.get("error", ""), (action, answer)

        # Switch project while an edit is still saving.
        s.type("Time in seconds", 0.5)
        count = s.versions()
        first = p.evaluate("projectDesk.summary()?.id")
        p.evaluate(KEEP_HANDLE)
        p.evaluate("""async ()=>{
          const f=document.querySelector('.es-desk [aria-label="X Position in meters"]');
          f.value='0.66';f.dispatchEvent(new Event('change'));
          if(document.querySelector('.es-desk').getAttribute('aria-busy')!=='true')throw Error('The edit was not in flight.');
          await projectDesk.open(null,null,'Second');}""")
        s.animation()
        assert "Edit GLB" in p.locator(".es-launch").first.text_content()
        assert p.evaluate("projectDesk.summary()?.id") != first
        # The first project's handle can neither edit its set nor leave it here.
        refused(p.evaluate(OLD_HANDLE, p.evaluate("({document:__set.document,revision:__set.revision})")))
        assert p.evaluate("projectDesk.editableSetAccess().recall()") is None
        p.evaluate("id=>projectDesk.open(id)", first)
        s.animation()
        assert "Resume" in p.locator(".es-launch").first.text_content()
        s.launch()
        s.ready()
        assert s.versions() == count + 1, (s.versions(), count)
        s.pick(info["prop"])
        s.field("Move controls").click()
        assert abs(s.value("X Position in meters") - 0.66) < 1e-3, s.value("X Position in meters")
        assert abs(s.value("Time in seconds") - 0.5) < 1e-3

        # Leaving the room releases the picture and returning restores it.
        p.evaluate("showRoom('design')")
        assert not p.locator(".es-canvas").count()
        p.evaluate("animationDesk.open()")
        s.ready()
        keep = {"revision": s.current(), "versions": s.versions(), "time": s.value("Time in seconds"),
                "x": s.value("X Position in meters")}
        # The next launch waits for the scene preview, so finish in that room.
        p.evaluate("showRoom('design')")
        p.evaluate("projectDesk.flush()")
        return first, p.evaluate("current().name"), keep, framing


def second_session(exe, out, project, scene, keep, info):
    with desktop(exe, out, scene) as (p, _):
        s = Studio(p, out)
        s.wait("!projectDesk.loading()&&!!projectDesk.summary()")
        assert p.evaluate("projectDesk.summary().id") == project
        s.animation()
        s.launch()
        s.ready()
        s.pick(info["prop"])
        s.field("Move controls").click()
        again = {"revision": s.current(), "versions": s.versions(), "time": s.value("Time in seconds"),
                 "x": s.value("X Position in meters")}
        assert again == keep, (again, keep)
        s.shot("restarted")
        p.keyboard.press("Escape")
        # Escape steps back one level at a time, then returns to the shot.
        p.locator(".es-desk").focus()
        for _ in range(3):
            if not p.locator(".es-desk:not([hidden])").count():
                break
            p.keyboard.press("Escape")
            p.wait_for_timeout(100)
        assert not p.locator(".es-desk:not([hidden])").count() and p.evaluate("animationDesk.active()")


def check(exe, out):
    out.mkdir(parents=True)
    out.with_name(out.name + "-exports").mkdir()
    data, info = build()
    (out / "set-fixture").mkdir()
    (out / "set-fixture/Source.glb").write_bytes(data)
    (out / ".verify-set").write_bytes(b"logiccut/set-check/1")
    os.environ["LOGICCUT_VERIFY_SET"] = "1"
    print("Set test", out, flush=True)
    project, scene, keep, framing = first_session(exe, out, info)
    second_session(exe, out, project, scene, keep, info)
    assert (out / "set-fixture/Source.glb").read_bytes() == data
    folder = out / "models/studio-sets"
    left = [f.name for f in folder.iterdir() if f.name.startswith("set-work-")]
    assert not left, left
    print(json.dumps({"ok": True, "framing": framing, "kept": keep}), flush=True)


if __name__ == "__main__":
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--exe", type=Path, default=Path(
        os.environ.get("LOGICCUT_VERIFY_EXE", ROOT / "target/debug/logiccut-studio.exe")))
    ap.add_argument("--out", type=Path, default=ROOT / "target/ui-verification")
    args = ap.parse_args()
    if os.name != "nt" or not args.exe.is_file() or not __debug__:
        raise RuntimeError("Use normal Python on Windows with a development build of Studio.")
    check(args.exe.resolve(), args.out.resolve() / ("set-" + uuid.uuid4().hex))
