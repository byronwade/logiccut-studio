"""Revise an older copy of an animated set in the app, then return to the first project.

Uses the simulated Studio engine, a generated GLB and a fresh library. Only the
file dialog is replaced. The worker, revisions and saved projects are real.
"""
from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import time
from types import SimpleNamespace

sys.dont_write_bytecode = True
import verify_movie_ui as ui
from verify_movie import check, file_hash
from verify_set_fixture import build
from verify_set_ui import Studio

ROOT = Path(__file__).resolve().parents[1]
THEMES = ("dark", "light", "obsidian")
INFO = {}


def inputs(out):
    (out/"takes").mkdir()
    (out/"set-fixture").mkdir()
    data, info = build()
    INFO.update(info)
    (out/"set-fixture"/"Source.glb").write_bytes(data)
    (out/".verify-set").write_bytes(b"logiccut/set-check/1")
    os.environ["LOGICCUT_VERIFY_SET"] = "1"
    return {}


def verify(p, out, *_):
    errors = []
    p.set_default_timeout(16000)
    p.on("pageerror", lambda e: errors.append(str(e)))
    s = Studio(p, out)
    s.wait("!!window.studio?.state?.studio", 40)
    check(p.evaluate("studio.state.studio.obs_mode!=='native'"), "Require mock Studio")
    source = (ROOT/"studio-ui"/"editable-set.js").read_text(encoding="utf-8-sig")
    check(source == p.evaluate("async()=>(await fetch('editable-set.js')).text()").replace("\r\n", "\n"), "Rebuild Studio")
    p.set_viewport_size({"width": 940, "height": 500})
    sets = out/"models"/"studio-sets"

    def recall():
        return p.evaluate("projectDesk.editableSetAccess().recall()")

    def show(project=None):
        if project:
            p.evaluate("id=>projectDesk.open(id)", project)
        s.animation()
        launch = p.locator(".es-launch").first
        launch.focus()
        p.keyboard.press("Enter")
        s.ready()
        s.pick(INFO["prop"])
        s.field("Move controls").click()

    def save(name=None):
        return p.evaluate("async n=>{await projectDesk.save(true,!!n,n||undefined);return projectDesk.summary().id;}", name)

    def leave():
        p.evaluate("showRoom('design')")
        p.evaluate("async()=>await projectDesk.flush()")

    def place():
        now = recall()
        return {k: now[k] for k in ("document", "revision", "clip", "seconds", "camera", "eye", "target") if k in now} | {
            "x": s.value("X Position in meters"), "time": s.value("Time in seconds"), "versions": s.versions()}

    def same(a, b, *skip):
        # A camera position may differ in its last binary digit after a reload.
        flat = lambda v: v if isinstance(v, list) else [v]
        return a.keys() == b.keys() and all(
            abs(x-y) < 1e-6 if isinstance(x, (int, float)) else x == y
            for k in a if k not in skip for x, y in zip(flat(a[k]), flat(b[k]), strict=True))

    def files(document):
        return {f.name: file_hash(f) for f in (sets/document).iterdir() if f.suffix in (".json", ".glb")}

    show()
    s.type("Time in seconds", 0.5)
    s.type("X Position in meters", 0.4)
    first = save("First project")
    copy = save("Older copy")
    check(copy != first, "A separate project")
    leave()

    # The first project moves on to a newer version, with its own view and time.
    show(first)
    s.type("Time in seconds", 1.25)
    s.type("X Position in meters", 0.9)
    s.field("View camera").select_option(value=str(INFO["camera"]))
    s.ready()
    save()
    kept = place()
    check(kept["camera"] == INFO["camera"] and abs(kept["x"]-0.9) < 1e-3, kept)
    before = files(kept["document"])
    leave()

    # The copy still points at the older version. Revise it.
    show(copy)
    note = s.note()
    check("independent copy" in note, note)
    opened = place()
    check(opened["document"] != kept["document"] and abs(opened["x"]-0.4) < 1e-3 and abs(opened["time"]-0.5) < 1e-3, opened)
    for theme in THEMES:
        p.evaluate("t=>{document.documentElement.dataset.theme=t}", theme)
        s.fits()
        s.shot("copy-"+theme)
    s.type("Time in seconds", 0.75)
    s.type("X Position in meters", 1.7)
    revised = place()
    check(revised["versions"] == 2, revised)
    save()
    leave()
    check(files(kept["document"]) == before, "The first project's set changed")

    show(first)
    back = place()
    check(same(back, kept), (back, kept))
    s.shot("first-again")
    leave()
    show(copy)
    check(same(place(), revised), (place(), revised))
    check(len([d for d in sets.iterdir() if d.is_dir()]) == 2, "One set for each project")

    # Copied again with no newer version: both share one set until one changes it.
    twin = save("Same version")
    s.type("X Position in meters", 2.2)
    save()
    leave()
    show(copy)
    after = place()
    check(same(after, revised, "document", "revision", "versions"), (after, revised))
    check(twin != copy and not errors, errors)
    leave()
    (out/"set-copy.json").write_text(json.dumps({"first": kept, "copy": revised, "shared": after}, indent=2), encoding="utf-8")


if __name__ == "__main__":
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--out", type=Path, required=True)
    ap.add_argument("--exe", type=Path, default=Path(os.environ.get("LOGICCUT_VERIFY_EXE", ROOT/"target/debug/logiccut-studio.exe")))
    options = ap.parse_args()
    ui.inputs, ui.verify = inputs, verify
    # The set fixture needs this flag. ui.run still selects the simulated engine.
    ui.subprocess = SimpleNamespace(**{**vars(subprocess), "Popen": lambda command, **keys:
                                      subprocess.Popen([*command, "--verify-compositor"], **keys)})
    ui.run(options.out.resolve(), options.exe.resolve(), False, False, False)
