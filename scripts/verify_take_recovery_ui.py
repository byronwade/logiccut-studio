"""Mock-only WebView proof for recorded takes that went wrong.

Real files sit in a scratch library: one camera was unplugged, one history is
damaged, one program and one camera were swapped, and one take never saved its
layout. Others were busy, restored with rounded times or lost their folder. Rust reads
them, then Edit is used by keyboard at 940x500. Also checks
the wording of the separate-feed review with a stubbed list of inputs, since
the simulated engine has none. Opens no capture engine or real device.
"""
from __future__ import annotations

import argparse
import ctypes
import hashlib
import json
import os
import re
import subprocess
from pathlib import Path
import time

import verify_movie_ui as ui
from verify_movie import check, ff, file_hash

ROOT = Path(__file__).resolve().parents[1]
FIRST, SECOND = 5_000_000_000, 1_000_000_000
LOST = "Input disconnected or was disabled."
IDS = {name: f"{n:x}2345678-abcd-4bcd-8bcd-123456789012" for n, name in
       enumerate(("unplugged", "damaged", "swapped", "unsaved", "plain", "lost", "fresh", "rounded", "flat", "twins"), 1)}
THEMES = ("dark", "light", "obsidian")
DATE = re.compile(r"Take · .+ · \d\d:\d\d:\d\d")


def stamp(path):
    # Written independently of the app, so a change to the format shows here.
    info, data = path.stat(), path.read_bytes()
    size, block = len(data), 65536
    parts = [data] if size <= block*16 else [data[(size-block)*i//15:][:block] for i in range(16)]
    digest = hashlib.sha256(size.to_bytes(8, "little")+b"".join(parts)).digest()
    return {"bytes": size, "modified_ns": info.st_mtime_ns, "content": list(digest)}


def swap(path):
    # A different file with the same size and modification time.
    info, data = path.stat(), bytearray(path.read_bytes())
    at = len(data)//2
    data[at] ^= 255
    path.write_bytes(data)
    os.utime(path, ns=(info.st_atime_ns, info.st_mtime_ns))
    now = path.stat()
    check((now.st_size, now.st_mtime_ns) == (info.st_size, info.st_mtime_ns), "Swap keeps size and time")


class held:
    """Keep a file open the way a backup or virus scanner can: nobody else may read it."""
    def __init__(self, path):
        self.path = path

    def __enter__(self):
        create = ctypes.windll.kernel32.CreateFileW
        create.restype = ctypes.c_void_p
        self.handle = create(str(self.path), 0x80000000, 0, None, 3, 0, None)
        check(self.handle not in (None, ctypes.c_void_p(-1).value), "Could not hold the file")

    def __exit__(self, *_):
        ctypes.windll.kernel32.CloseHandle(ctypes.c_void_p(self.handle))


def take(root, name, sources):
    key = IDS[name]
    program, folder = root/f"{key}.mkv", root/"isolated"/key
    program.write_bytes(sources["program"].read_bytes())
    config = {"output_path": str(program), "container": "mkv", "encoder": "x264", "audio_tracks": [1, 2],
              "fps": 30, "resolution": [640, 360]}
    program.with_suffix(".studio.json").write_text(json.dumps({
        "format_version": "1.0", "backend": "libobs", "recording": config, "duration_ms": 4000,
        "started_utc": "2026-12-22T10:00:00Z", "stopped_utc": "2026-12-22T10:00:04Z",
        "markers": [{"offset_ms": 1000, "label": "Reveal"}],
        **({} if name in ("plain", "fresh") else {"separate_feeds": True})}), encoding="utf-8")
    if name in ("plain", "fresh", "flat"):
        return program
    folder.mkdir(parents=True)
    feeds, events = [], []
    for n, (label, file, seconds) in enumerate((("Wide", "wide", 4), ("Close up", "close", 1.5)), 1):
        angle = folder/f"feed-{n:02}.mkv"
        angle.write_bytes(sources[file].read_bytes())
        frames = round(seconds*30)
        pts = (frames-1)*SECOND//30
        cut = name in ("unplugged", "twins") and n == 2
        if name == "twins":
            label, frames = "Camera", frames-(n == 1)
        feeds.append({"number": n, "role": "Angle", "name": label, "source": f"source-{n}",
                      "encoded": [320, 180], "original": [320, 180], "file": stamp(angle),
                      "samples": {"first": FIRST, "last": FIRST+pts, "pts": pts, "count": frames, "invalid": 0},
                      "cutoff": FIRST+SECOND*3//2 if cut else None, "issue": LOST if cut else None})
        events.append({"ns": FIRST, "feed": n, "art": None, "place": {
            "x": 320.0*(n-1), "y": 90.0, "w": 320.0, "h": 180.0, "rotation": 0.0, "flip": False,
            "crop": {"left": 0, "top": 0, "right": 0, "bottom": 0}, "order": n, "visible": True,
            "canvas": [320, 180]}})
    if name == "unsaved":
        return program
    pts = 119*SECOND//30
    (folder/"capture.json").write_text(json.dumps({
        "version": 1, "id": key, "extension": "mkv", "program_file": stamp(program),
        "rate": {"base": [640, 360], "width": 640, "height": 360, "num": 30, "den": 1},
        "program": {"first": FIRST, "last": FIRST+pts, "pts": pts, "count": 120, "invalid": 0},
        "started_utc": "2026-12-22T10:00:00Z", "tracks": [1, 2], "feeds": feeds,
        "history": {"events": events, "cuts": [{"ns": FIRST, "scene": "scene-1"}, {"ns": FIRST+2*SECOND, "scene": "scene-2"}],
                    "art": [], "truncated": False}}), encoding="utf-8")
    return program


def inputs(out):
    source, root = out/"takes", out/"recordings"
    source.mkdir()
    root.mkdir()
    made = {}
    tone = ("-f", "lavfi", "-i", "sine=frequency=330:sample_rate=48000")
    for name, color, seconds, size, buses in (("program", "0x334455", 4, "640x360", 2),
                                              ("wide", "0x2858AE", 4, "320x180", 1), ("close", "0xAE5828", 1.5, "320x180", 1)):
        made[name] = source/(name+".mkv")
        ff("-f", "lavfi", "-i", f"color=c={color}:size={size}:rate=30:duration={seconds}", *tone, "-map", "0:v",
           *["-map", "1:a"]*buses, "-c:v", "libx264", "-preset", "ultrafast", "-threads:v", "1", "-pix_fmt", "yuv420p",
           "-c:a", "aac", "-threads:a", "1", "-t", str(seconds), made[name])
    paths = {name: take(root, name, made) for name in IDS}
    folder = root/"isolated"
    history = folder/IDS["damaged"]/"capture.json"
    history.write_bytes(history.read_bytes()[:-200])
    swap(paths["swapped"])
    swap(folder/IDS["swapped"]/"feed-02.mkv")
    paths["lost"].with_suffix(".studio.json").unlink()
    for file in (paths["rounded"], *(folder/IDS["rounded"]).glob("*.mkv")):
        os.utime(file, ns=(0, (file.stat().st_mtime_ns//(2*SECOND)-3)*2*SECOND))
    return {"paths": {k: str(v) for k, v in paths.items()},
            "before": {str(f): file_hash(f) for f in root.rglob("*") if f.is_file()}}


CHOICES = {"token": IDS["plain"], "scratchBus": 3, "maxSources": 6, "maxGraphics": 12, "fps": 30,
           "pixelRate": 500_000_000, "nativeBudget": 50_000_000, "rows": [
               {"id": "a", "name": "Desk", "kind": "Screen", "visible": True, "full": False, "approval": "desktop"},
               {"id": "b", "name": "Side camera", "kind": "Camera", "visible": False, "full": False, "approval": "off_program"},
               {"id": "c", "name": "Host", "kind": "Camera", "visible": True, "full": True, "approval": None},
               {"id": "d", "name": "Notes", "kind": "Window", "visible": False, "full": False, "approval": "off_program"}]}
for row in CHOICES["rows"]:
    row.update(graphic=False, enabled=True, width=1920, height=1080, filtered=False)


def swapped_later(p, current, edit, drain, paths, out, session):
    """A saved edit whose program and one camera are swapped before it is opened again."""
    edit("rounded")
    saved = p.evaluate("async()=>(await projectDesk.save(true,true,'Swapped later')).id")
    files = [Path(paths["rounded"]), out/"recordings"/"isolated"/IDS["rounded"]/"feed-02.mkv"]
    kept = {f: (f.read_bytes(), f.stat()) for f in files}
    state = lambda: {Path(a["path"].replace("\\", "/")).name.replace(IDS["rounded"], "program"): bool(a.get("changed")) for a in current()["assets"]}
    for f in files:
        swap(f)
    p.evaluate("id=>projectDesk.open(id)", saved)
    drain()
    first = state()
    check(first == {"program.mkv": True, "feed-01.mkv": False, "feed-02.mkv": True}, first)
    check(all(a["offline"] == a["changed"] for a in current()["assets"]), current()["assets"])
    # The originals come back from another backup, with their times rounded.
    for f, (data, info) in kept.items():
        f.write_bytes(data)
        os.utime(f, ns=(0, info.st_mtime_ns-4*SECOND))
    p.evaluate("id=>projectDesk.open(id)", saved)
    drain()
    check(not any(state().values()) and not any(a.get("offline") for a in current()["assets"]), state())
    # The saved time follows, so copying clips and exporting accept the file too.
    check(all(int(a["modified"]) for a in current()["assets"]), current()["assets"])
    for f, (_, info) in kept.items():
        os.utime(f, ns=(info.st_atime_ns, info.st_mtime_ns))
    return first


def verify(p, out, session, *_):
    errors, asked, proof = [], [], {}
    p.set_default_timeout(60000)
    p.on("pageerror", lambda e: errors.append(str(e)))
    panel = p.locator("#utility[data-panel=isolated]")
    paths = session["paths"]

    def current():
        return p.evaluate("()=>{const d=editorDesk.serialize();return d.items.find(s=>s.id===d.current).data}")

    def until(test, arg=None):
        # The page's content policy blocks Playwright's own polling.
        deadline = time.monotonic()+60
        while not p.evaluate(test, arg):
            check(time.monotonic() < deadline, test)
            p.wait_for_timeout(100)

    def drain():
        p.evaluate("async()=>await editorDesk.drain()")

    def fits(target, tag):
        for theme in THEMES:
            p.evaluate("t=>{document.documentElement.dataset.theme=t}", theme)
            p.wait_for_timeout(200)
            room = target.evaluate("""el=>{const r=el.getBoundingClientRect();
                const wide=[el,...el.querySelectorAll('*')].filter(e=>e.scrollWidth>e.clientWidth+1&&e.clientWidth&&
                  getComputedStyle(e).overflowX!=='visible'&&!['INPUT','SELECT'].includes(e.tagName)&&getComputedStyle(e).textOverflow!=='ellipsis');
                return {in:r.left>=-1&&r.top>=-1&&r.right<=innerWidth+1&&r.bottom<=innerHeight+1,wide:wide.map(e=>e.className||e.tagName)}}""")
            p.screenshot(path=out/f"{tag}-{theme}.png")
            check(room["in"] and not room["wide"], (tag, theme, room))

    def press(name, limit=60):
        # Reach a control the way a person without a mouse does.
        for _ in range(limit):
            if p.evaluate("n=>(document.activeElement?.getAttribute('aria-label')||document.activeElement?.textContent||'').trim()===n", name):
                p.keyboard.press("Enter")
                return
            p.keyboard.press("Tab")
        raise RuntimeError("Not reachable by keyboard: "+name)

    def edit(name):
        p.evaluate("path=>editorDesk.editTake({path})", paths[name])
        drain()

    def media():
        return sorted(Path(a["path"].replace("\\", "/")).name for a in current()["assets"])

    try:
        deadline = time.monotonic()+40
        while not p.evaluate("()=>!!window.studio?.state?.studio"):
            check(time.monotonic() < deadline, "Studio did not initialize")
            p.wait_for_timeout(125)
        check(p.evaluate("studio.state.studio.obs_mode!=='native'"), "Require mock Studio")
        for file in ("movie.js", "isolated.js", "isolated.css"):
            want = (ROOT/"studio-ui"/file).read_text(encoding="utf-8-sig")
            check(want == p.evaluate("async f=>(await fetch(f)).text()", file).replace("\r\n", "\n"), "Rebuild with "+file)
        p.set_viewport_size({"width": 940, "height": 500})

        # One camera was unplugged 1.5 seconds in.
        edit("unplugged")
        first = current()
        lost = first["capture"]["omissions"]
        check(len(lost) == 1 and lost[0]["name"] == "Close up" and lost[0]["reason"] == LOST, lost)
        check(abs(lost[0]["at"]-1.5) < .001 and abs(lost[0]["duration"]-2.5) < .001, lost)
        check(sorted(f.replace(IDS["unplugged"], "program") for f in media()) == ["feed-01.mkv", "feed-02.mkv", "program.mkv"], media())
        spans = {c["name"]: (c["at"], c["at"]+c["n"]) for c in first["clips"] if c["name"] in ("Wide", "Close up")}
        check(spans == {"Wide": (0, 120), "Close up": (0, 45)}, spans)
        p.get_by_role("button", name="Take details", exact=True).first.focus()
        p.keyboard.press("Enter")
        details = p.locator(".movie-issue:visible")
        text = details.inner_text()
        check("Close up" in text and LOST in text and "1.5 s to 4 s" in text, text)
        rows = p.locator(".movie-captured:visible").all_inner_texts()
        check([("Has a gap" in r) for r in rows if "Close up" in r or "Wide" in r].count(True) == 1, rows)
        check(any("Close up" in r and "Has a gap" in r for r in rows), rows)
        details.scroll_into_view_if_needed()
        fits(p.locator(".movie-sheet:visible, #utility:visible").first, "gap")
        details.focus()
        p.keyboard.press("Enter")
        check(abs(p.evaluate("editorDesk.context().at")-1.5) < .001, "The gap opens at its start")
        p.evaluate("panels.hide(false)")
        saved = p.evaluate("async()=>(await projectDesk.save(true,true,'Unplugged camera')).id")
        p.evaluate("id=>projectDesk.open(id)", saved)
        drain()
        again = current()
        for part in ("clips", "tracks", "markers", "capture"):
            check(again[part] == first[part], part+" changed after reopening")
        check([t.get("captureBus") for t in again["tracks"] if t.get("captureBus")] == [1, 2], "Both recorded mixes")
        proof["gap"] = lost

        # A damaged history: say so, keep the program and both cameras usable.
        def recover(name, says, offer, tag):
            other = current()["title"]
            edit(name)
            panel.wait_for(state="visible")
            text = panel.inner_text()
            check(DATE.search(text), "The panel names the take: "+text)
            check(all(s in text for s in says) and "{" not in text and "studio state" not in text and "column" not in text, text)
            check(panel.locator(".commit").inner_text() == offer, "The main button")
            fits(panel, tag)
            press(offer)
            panel.wait_for(state="hidden")
            drain()
            until("n=>editorDesk.serialize().items.some(d=>d.data.assets.some(a=>a.path.includes(n)))", IDS[name])
            drain()
            check(current()["title"] != other and DATE.search(current()["title"]), "Opens as its own edit")
            kept = [d["data"] for d in p.evaluate("editorDesk.serialize().items") if d["data"]["title"] == other]
            check(len(kept) == 1 and not any(IDS[name] in a["path"] for a in kept[0]["assets"]), "The other edit is left alone")
            return media()

        got = recover("damaged", ["could not be read", "can't check them", "did not change", "2 separate files"], "Open with 2 separate files", "damaged")
        proof["damaged"] = got
        check(IDS["damaged"]+".mkv" in got, got)
        folder = IDS["damaged"]
        linked = [a["path"].replace("\\", "/") for a in current()["assets"]]
        check(sum(folder+"/feed-" in f for f in linked) == 2, linked)
        used = {c.get("asset") for c in current()["clips"]}
        check(all(a["id"] not in used for a in current()["assets"] if "/feed-" in a["path"].replace("\\", "/") and folder in a["path"]),
              "Separate files wait in Media")
        check({a["name"].split(" · ")[0] for a in current()["assets"]} == {"Take", "File 1", "File 2"}, current()["assets"])
        p.keyboard.press("Control+z")
        until("()=>{const d=editorDesk.serialize();const m=d.items.find(s=>s.id===d.current).data;return !m.assets.length&&!m.clips.length}")
        p.keyboard.press("Control+y")
        # The program and one camera were swapped for files that look the same.
        got = recover("swapped", ["The recording and 1 separate file were replaced", "1 original file is still good", "did not change any files"],
                      "Add 1 original file", "swapped")
        check(got == ["feed-01.mkv"] and not current()["clips"], got)
        asset = current()["assets"][0]
        check(asset["name"] == "Wide", asset)
        check(p.evaluate("()=>document.activeElement.closest('.movie-asset')?.dataset.asset") == asset["id"], "The new file has focus")
        toast = p.locator("#toast")
        check("Added 1 separate file to Media" in toast.inner_text(), toast.inner_text())
        row = p.locator(".movie-asset").first.bounding_box()
        list_box = p.locator("#movieBin").bounding_box()
        check(row["y"]+row["height"] <= list_box["y"]+list_box["height"]+1, (row, list_box))
        p.screenshot(path=out/"added.png")
        # The other choice is honest about what it opens, there and later.
        edit("swapped")
        press("Open replaced recording")
        panel.wait_for(state="hidden")
        drain()
        def replaced():
            asset = current()["assets"][0]
            check(asset["name"].startswith("Replaced recording · ") and asset["replaced"] and not asset.get("offline"), asset)
            check("Replaced after recording" in p.locator(".movie-asset").first.inner_text(), "Marked in Media")
        replaced()
        saved = p.evaluate("async()=>(await projectDesk.save(true,true,'Replaced')).id")
        p.evaluate("id=>projectDesk.open(id)", saved)
        drain()
        replaced()
        # Another take's locked program is showing. It must not get in the way.
        edit("unplugged")
        p.evaluate("editorDesk.action({tool:'movie',op:'seek',at:.5})")
        p.locator(".movie-view button", has_text="Original").click()
        drain()
        check(current()["capture"]["role"] == "program", "The locked program is open")
        recover("unsaved", ["layout for this take is missing", "can't check them", "2 separate files"], "Open with 2 separate files", "unsaved")
        # The program itself can't be checked. Both cameras can still be used.
        recover("lost", ["can't tell if the recording finished saving", "2 separate files"], "Add 2 separate files", "lost")
        check(not panel.get_by_role("button", name="Open recording only", exact=True).count(), "No dead end")
        check(media() == ["feed-01.mkv", "feed-02.mkv"], media())
        # Choosing the program by hand works from the same panel.
        choice = {"paths": [paths["lost"]]}
        def choose(route):
            if (route.request.post_data_json or {}).get("action") != "choose":
                return route.continue_()
            route.fulfill(status=200, json=choice, headers={"Tauri-Response": "ok", "Access-Control-Allow-Origin": "*",
                          "Access-Control-Expose-Headers": "Tauri-Response"})
        p.route("**/studio_movie", choose)
        edit("lost")
        choice["paths"] = []
        press("Choose recording file")
        settled = "()=>{const b=document.querySelector('.iso-recover .iso-commands button');return !b||!b.disabled}"
        until(settled)
        check(panel.is_visible(), "Cancelling keeps the choice")
        # The dialog is what grants a file, so a stubbed answer is refused. The panel must stay.
        choice["paths"] = [paths["lost"]]
        p.evaluate("()=>document.querySelector('#utility').focus()")
        press("Choose recording file")
        until(settled)
        names = {a["name"] for a in current()["assets"]}
        check(panel.is_visible() or any(n.startswith("Take · Dec 22 ·") or n.startswith("Take · 22 Dec ·") for n in names), names)
        proof["chosen"] = {"open": panel.is_visible(), "media": media(), "said": toast.inner_text()}
        p.unroute("**/studio_movie", choose)
        p.evaluate("panels.hide(false)")
        # The separate files are gone, and the take says so.
        recover("flat", ["separate files for this take are missing"], "Open recording", "flat")
        check(media() == [IDS["flat"]+".mkv"], media())
        # A backup rounded every time to two seconds. Nothing else changed.
        edit("rounded")
        # The second camera's file is shorter, which is the only thing to report.
        check(not panel.is_visible() and len(media()) == 3 and [o["reason"] for o in current()["capture"]["omissions"]] ==
              ["The isolated feed ended before the program."], ("Rounded times", media(), current().get("capture")))
        # Another program holds one file. Nothing is reported as replaced.
        for file in (Path(paths["twins"]), out/"recordings"/"isolated"/IDS["twins"]/"feed-02.mkv"):
            before = current()
            with held(file):
                edit("twins")
                panel.wait_for(state="visible")
                text = panel.inner_text()
                check("in use or can't be read right now" in text and "replaced" not in text and "missing" not in text and "still there" not in text, text)
                fits(panel, "busy")
            check(current() == before, "No edit is made without the camera")
        press("Try again")
        until("()=>!!editorDesk.serialize().items.find(d=>d.id===editorDesk.serialize().current).data.capture")
        drain()
        names = {c["name"] for c in current()["clips"] if c.get("captureSource")}
        check(names == {"Camera 1", "Camera 2"}, names)
        proof["swap"] = swapped_later(p, current, edit, drain, paths, out, session)
        # An ordinary take opens directly, with no extra question.
        edit("plain")
        check(not panel.is_visible() and any(IDS["plain"] in a["path"] for a in current()["assets"]), "Ordinary take")

        # Preview plays a recording, and never a file behind a linked folder.
        outside, link = out.with_name(out.name+"-private"), out/"recordings"/"linked"
        outside.mkdir()
        (outside/"home.mkv").write_bytes((out/"takes"/"wide.mkv").read_bytes())
        secret = file_hash(outside/"home.mkv")
        subprocess.run(["cmd", "/c", "mklink", "/J", str(link), str(outside)], check=True, capture_output=True)
        play = """async path=>{
            let said='';try{await native('studio_preview_media',{path});}catch(e){said=String(e?.message||e);}
            const v=document.createElement('video');v.src=__TAURI__.core.convertFileSrc(path);
            const plays=await new Promise(done=>{v.onloadedmetadata=()=>done(true);v.onerror=()=>done(false);setTimeout(()=>done(false),6000);v.load();});
            return {said,plays};}"""
        # Edit has not opened this one, so only the preview request can allow it.
        early = p.evaluate(play.replace("await native('studio_preview_media',{path});", ""), paths["fresh"])
        check(not early["plays"], "Nothing plays before it is allowed")
        proof["preview"] = p.evaluate(play, paths["fresh"])
        proof["linked"] = p.evaluate(play, str(link/"home.mkv"))
        check(proof["preview"] == {"said": "", "plays": True}, proof["preview"])
        check(not proof["linked"]["plays"] and "points somewhere else" in proof["linked"]["said"], proof["linked"])
        # The same two files, through the real import in Edit.
        before = current()["assets"]
        send = "async path=>(await native('studio_movie',{action:'link',args:{entries:[{id:'x',path}]}})).entries[0]"
        proof["import"] = [p.evaluate(send, str(f)) for f in (link/"home.mkv", outside/"home.mkv")]
        check("points somewhere else" in proof["import"][0].get("error", ""), proof["import"])
        check("choose it in the media library" in proof["import"][1].get("error", ""), proof["import"])
        check(p.evaluate(send, paths["fresh"]).get("path") and not p.evaluate(send, paths["fresh"]).get("error"), "Own recordings link")
        for f in (link/"home.mkv", outside/"home.mkv"):
            p.evaluate("async path=>{try{await editorDesk.drop([path]);}catch{}}", str(f))
            drain()
        check(current()["assets"] == before, "Nothing was added")
        check(file_hash(outside/"home.mkv") == secret, "The linked file is untouched")
        link.rmdir()

        # The review for a cropped, partly off-canvas display and hidden inputs.
        def answer(route):
            body = route.request.post_data_json or {}
            asked.append(body.get("action"))
            if body.get("action") != "choices":
                return route.continue_()
            route.fulfill(status=200, json=CHOICES, headers={"Tauri-Response": "ok", "Access-Control-Allow-Origin": "*",
                          "Access-Control-Expose-Headers": "Tauri-Response"})
        p.route("**/studio_isolated", answer)
        start = panel.locator(".iso-setup .commit")
        said = {}
        for turn in range(2):
            p.evaluate("()=>isolatedDesk.open()")
            panel.wait_for(state="visible")
            check(panel.locator("input:checked").count() == 0 and start.is_disabled(), "Every take starts with no permission")
            for row in CHOICES["rows"]:
                box = p.get_by_label("Save "+row["name"]+" separately", exact=True)
                box.focus()
                p.keyboard.press("Space")
                check(box.is_checked(), row["name"])
            said = dict(zip(("Desk", "Side camera", "Notes"), panel.locator(".iso-privacy").all_inner_texts()))
            check("whole screen" in said["Desk"] and "covered" in said["Desk"] and "outside the frame" in said["Desk"], said)
            check("whole picture" in said["Side camera"] and "off program" in said["Side camera"], said)
            check("whole window" in said["Notes"] and "off program" in said["Notes"], said)
            check("audio bus" not in panel.inner_text() and panel.locator(".iso-sound").is_visible() and "not silent" in panel.locator(".iso-sound").inner_text(), "Sound is stated in view")
            under = panel.locator(".iso-privacy").evaluate_all("els=>els.map(e=>e.previousElementSibling.querySelector('strong').textContent)")
            check(under == ["Desk", "Side camera", "Notes"], "Each permission is under its input")
            for height in (500, 648):
                p.set_viewport_size({"width": 940, "height": height})
                for control in (start, panel.get_by_role("button", name="Cancel separate recording")):
                    box = control.bounding_box()
                    check(box["y"] > 0 and box["y"]+box["height"] <= height and control.evaluate(
                        "e=>{const r=e.getBoundingClientRect();return document.elementFromPoint(r.x+r.width/2,r.y+r.height/2)===e||e.disabled}"), (height, box))
            p.set_viewport_size({"width": 940, "height": 500})
            left = panel.locator(".iso-remaining")
            check(left.inner_text() == "Allow 3 inputs to continue", left.inner_text())
            if not turn:
                fits(panel, "review-start")
            left.focus()
            p.keyboard.press("Enter")
            near = p.evaluate("()=>{const a=document.activeElement,r=a.getBoundingClientRect(),b=document.querySelector('.iso-bottom').getBoundingClientRect();return [a.getAttribute('aria-label'),r.bottom<=b.top]}")
            check(near == ["Allow full-source recording of Desk", True], near)
            grants = panel.locator(".iso-privacy input")
            check(grants.count() == 3, "The visible camera needs nothing extra")
            for n in range(3):
                check(start.is_disabled(), "Every permission is needed")
                grants.nth(n).evaluate("el=>el.click()")
                check(not grants.nth(n).is_checked(), "Only a person can allow it")
                grants.nth(n).focus()
                p.keyboard.press("Space")
            check(start.is_enabled() and not panel.locator(".iso-remaining").is_visible(), "Ready after the review")
            if not turn:
                fits(panel, "review")
            p.keyboard.press("Escape")
            p.evaluate("panels.hide(false)")
        proof["review"] = said
        # Ordinary Record never opens that review.
        asked.clear()
        p.evaluate("showRoom('live',false)")
        p.locator("#recordQuick").click()
        until("()=>state.studio.recording?.active")
        check(not panel.is_visible() and "choices" not in asked and "start" not in asked, "Record asked for more")
        until("()=>!togglingRecord")
        # A second press within half a second is ignored on purpose.
        p.wait_for_timeout(800)
        p.locator("#recordQuick").click()
        until("()=>!state.studio.recording?.active&&!togglingRecord")
        check(not errors, errors)
        after = {f: file_hash(Path(f)) for f in session["before"]}
        check(after == session["before"], "A recording or its details changed")
        proof["unchanged"] = len(after)
        (out/"take-recovery.json").write_text(json.dumps(proof, indent=2), encoding="utf-8")
        print(json.dumps(proof, indent=2))
    except Exception:
        print(errors, flush=True)
        p.screenshot(path=out/"issue.png")
        raise


if __name__ == "__main__":
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--out", type=Path, required=True)
    ap.add_argument("--exe", type=Path, default=Path(os.environ.get("LOGICCUT_VERIFY_EXE", ROOT/"target/debug/logiccut-studio.exe")))
    options = ap.parse_args()
    ui.inputs, ui.verify = inputs, verify
    ui.run(options.out.resolve(), options.exe.resolve(), False, False, False)
