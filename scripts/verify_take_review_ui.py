"""Mock-only WebView proof for reviewing recorded takes in Edit.

Names by date (FILM-22), Compare with the original across several cuts by keyboard
(FILM-31), and copy and paste between edits (FILM-25). Generated files sit in a
scratch library. Only the file dialog is answered for the app. Opens no capture
engine or real device.
"""
from __future__ import annotations

import argparse
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import time

import verify_movie_ui as ui
from verify_movie import check, ff, file_hash
from verify_take_recovery_ui import IDS, take

ROOT = Path(__file__).resolve().parents[1]
THEMES = ("dark", "light", "obsidian")
STARTS = {"one": datetime(2026, 12, 22, 4, 12, 36, tzinfo=timezone.utc), "two": datetime(2026, 12, 23, 6, 30, 5, tzinfo=timezone.utc)}
NAMES = {"one": "take-9d48b83f-96dc-4bd0-b3ce-7ed3f8dff670", "two": "take-1c48b83f-96dc-4bd0-b3ce-7ed3f8dff671"}
CAPTURE = IDS["damaged"]  # Only the ID is reused. Nothing is damaged here.


def named(start):
    return start.astimezone().strftime("Take · %b ") + str(start.astimezone().day) + start.astimezone().strftime(" · %H:%M:%S")


def inputs(out):
    source, root = out/"takes", out/"recordings"
    source.mkdir()
    root.mkdir()
    tone = ("-f", "lavfi", "-i", "sine=frequency=330:sample_rate=48000")
    made = {}
    for name, color, seconds, size, buses in (("program", "0x334455", 4, "640x360", 2), ("wide", "0x2858AE", 4, "320x180", 1),
                                              ("close", "0xAE5828", 1.5, "320x180", 1), ("two", "0x208050", 4, "640x360", 2)):
        made[name] = source/(name+".mkv")
        ff("-f", "lavfi", "-i", f"color=c={color}:size={size}:rate=30:duration={seconds}", *tone, "-map", "0:v",
           *["-map", "1:a"]*buses, "-c:v", "libx264", "-preset", "ultrafast", "-threads:v", "1", "-pix_fmt", "yuv420p",
           "-c:a", "aac", "-threads:a", "1", "-t", str(seconds), made[name])
    paths = {"capture": take(root, "damaged", made)}
    for name, file in (("one", "program"), ("two", "two")):
        paths[name] = root/(NAMES[name]+".mkv")
        paths[name].write_bytes(made[file].read_bytes())
        # The file was last written an hour after the recording began.
        late = STARTS[name].timestamp()+3600
        os.utime(paths[name], (late, late))
        paths[name].with_suffix(".studio.json").write_text(json.dumps({
            "format_version": "1.0", "backend": "libobs", "duration_ms": 4000,
            "recording": {"output_path": str(paths[name]), "container": "mkv", "encoder": "x264", "audio_tracks": [1, 2],
                          "fps": 30, "resolution": [640, 360]},
            "started_utc": STARTS[name].strftime("%Y-%m-%dT%H:%M:%SZ"),
            "stopped_utc": STARTS[name].strftime("%Y-%m-%dT%H:%M:%SZ"), "markers": []}), encoding="utf-8")
    return {"paths": {k: str(v) for k, v in paths.items()}}


def verify(p, out, session, *_):
    errors, proof, choose = [], {}, []
    p.set_default_timeout(16000)
    p.on("pageerror", lambda e: errors.append(str(e)))
    paths, root = session["paths"], out/"recordings"
    before = {str(f): (file_hash(f), f.stat().st_mtime_ns) for f in root.rglob("*") if f.is_file()}

    def current():
        return p.evaluate("()=>{const d=editorDesk.serialize();return d.items.find(s=>s.id===d.current).data}")

    def whole():
        # Opening an edit checks its files again and renews their permission.
        data = current()
        data["assets"] = [{k: v for k, v in x.items() if k not in ("grant", "offline", "changed")} for x in data["assets"]]
        return json.dumps(data, sort_keys=True)

    def context():
        return p.evaluate("editorDesk.context()")

    def act(op, **keys):
        return p.evaluate("a=>editorDesk.action(a)", {"tool": "movie", "op": op, **keys})

    def drain():
        p.evaluate("async()=>await editorDesk.drain()")

    def until(test, arg=None, seconds=20):
        # The page's content policy blocks Playwright's own polling.
        deadline = time.monotonic()+seconds
        while not p.evaluate(test, arg):
            if time.monotonic() > deadline:
                p.screenshot(path=out/"issue.png")
                raise RuntimeError((test, arg, p.locator("#toast").text_content(), errors))
            p.wait_for_timeout(100)

    def fits(tag, *targets):
        for theme in THEMES:
            p.evaluate("t=>{document.documentElement.dataset.theme=t}", theme)
            p.wait_for_timeout(200)
            p.screenshot(path=out/f"{tag}-{theme}.png")
            for target in targets:
                box = p.locator(target).first.bounding_box()
                check(box and box["x"] >= 0 and box["y"] >= 0 and box["x"]+box["width"] <= p.viewport_size["width"]+1 and box["y"]+box["height"] <= p.viewport_size["height"]+1, (tag, theme, target, box))

    def key(name):
        p.focus("#movieRail")
        p.keyboard.press(name)

    deadline = time.monotonic()+40
    while not p.evaluate("()=>!!window.studio?.state?.studio"):
        check(time.monotonic() < deadline, "Studio did not initialize")
        p.wait_for_timeout(125)
    check(p.evaluate("studio.state.studio.obs_mode!=='native'"), "Require mock Studio")
    for file in ("movie.js", "movie-model.js"):
        want = (ROOT/"studio-ui"/file).read_text(encoding="utf-8-sig")
        check(want == p.evaluate("async f=>(await fetch(f)).text()", file).replace("\r\n", "\n"), "Rebuild with "+file)
    p.set_viewport_size({"width": 940, "height": 500})

    # FILM-22. An ordinary take shows when it began, in Media and on the timeline.
    one, two = named(STARTS["one"]), named(STARTS["two"])
    p.evaluate("path=>editorDesk.editTake({path})", paths["one"])
    drain()
    first = current()
    asset = first["assets"][0]
    check(asset["name"] == one and first["title"].startswith(one), (asset["name"], first["title"], one))
    seen = p.evaluate("""()=>{const all=s=>[...document.querySelectorAll(s)].filter(e=>e.getClientRects().length).map(e=>e.textContent);
        return {media:all('.movie-asset strong'),timeline:all('#movieRail'),page:document.body.innerText}}""")
    # Media leads with the time, which tells one day's takes apart.
    short = "{2} · {1}".format(*one.split(" · "))
    check(seen["media"] == [short] and one in " ".join(seen["timeline"]), seen)
    check("9d48b83f" not in seen["page"], "An identifier is still on screen")
    fits("names", "#movieRail .movie-block")
    # The smallest window leaves no room for the Media list, so look at it in a taller one.
    p.set_viewport_size({"width": 1280, "height": 800})
    fits("media", ".movie-asset strong")
    check(p.evaluate("()=>{const e=document.querySelector('.movie-asset strong'),r=e.getBoundingClientRect();return document.elementFromPoint(r.x+4,r.y+r.height/2)?.closest('.movie-asset')===e.closest('.movie-asset')}"), "Media shows the name")
    p.set_viewport_size({"width": 940, "height": 500})
    p.evaluate("editorDesk.library()")
    rows = p.locator(".movie-library-line")
    rows.first.wait_for(state="visible")
    listed = rows.all_inner_texts()
    check(any(one in t for t in listed) and any(two in t for t in listed) and not any(NAMES[n][5:13] in t for n in NAMES for t in listed), listed)
    p.evaluate("panels.hide(false)")

    # Relink. Only the file dialog is replaced.
    def answer(route):
        body = route.request.post_data_json or {}
        if body.get("action") != "choose":
            return route.continue_()
        route.fulfill(status=200, json={"paths": [choose[-1]]}, headers={"Tauri-Response": "ok", "Access-Control-Allow-Origin": "*",
                      "Access-Control-Expose-Headers": "Tauri-Response"})
    p.route("**/studio_movie", answer)

    def details():
        p.locator(".movie-asset .movie-extra").first.focus()
        p.keyboard.press("Enter")
        p.get_by_label("Media name", exact=True).wait_for(state="visible")

    def relink(name):
        choose.append(paths[name])
        details()
        button = p.get_by_role("button", name="Find this file or replace it everywhere", exact=True)
        button.focus()
        p.keyboard.press("Enter")
        until("n=>editorDesk.serialize().items.some(d=>d.data.assets.some(a=>a.path.includes(n)))", NAMES[name], 90)
        drain()
        p.evaluate("panels.hide(false)")

    relink("two")
    moved = current()
    check(moved["assets"][0]["id"] == asset["id"] and moved["assets"][0]["name"] == two, moved["assets"][0])
    check(moved["clips"] == first["clips"] and len(moved["assets"]) == 1, "Relinking changed the timeline")
    key("Control+z")
    check(current()["assets"] == first["assets"], "One undo restores the source")
    key("Control+y")
    details()
    name = p.get_by_label("Media name", exact=True)
    name.fill("Interview")
    name.press("Tab")
    until("()=>editorDesk.serialize().items.some(d=>d.data.assets.some(a=>a.name==='Interview'))")
    p.evaluate("panels.hide(false)")
    relink("one")
    kept = current()["assets"][0]
    check(kept["name"] == "Interview" and kept["id"] == asset["id"] and NAMES["one"] in kept["path"], kept)

    # An edit saved before takes had dates shows one when opened. Nothing else moves.
    # A different file at that place keeps its old label until someone relinks it.
    raw = NAMES["one"]+".mkv"
    for was, shown, size in ((raw, one, None), (raw, raw, 5), ("Interview", "Interview", None)):
        saved = p.evaluate("editorDesk.serialize()")
        page = next(d for d in saved["items"] if d["id"] == saved["current"])
        page["data"]["assets"][0]["name"] = was
        real = Path(paths["one"]).stat().st_size
        page["data"]["assets"][0].update(size=size or real, offline=False, changed=False)
        p.evaluate("d=>editorDesk.restore(d)", saved)
        p.evaluate("editorDesk.open()")
        drain()
        until("([n,gone])=>editorDesk.serialize().items.some(d=>d.data.assets.some(a=>a.name===n&&!!a.changed===gone))", [shown, bool(size)])
        opened = current()
        check(opened["assets"][0]["id"] == asset["id"] and opened["clips"] == page["data"]["clips"], opened)

    # A date in the title gives an ordinary file name, and the original stays put.
    p.evaluate("editorDesk.exportMovie()")
    p.locator("[aria-label='Start export']").click()
    until("async()=>(await native('studio_movie',{action:'watch'})).jobs.some(j=>j.status==='done'||j.status==='failed')", seconds=180)
    job = p.evaluate("async()=>(await native('studio_movie',{action:'watch'})).jobs[0]")
    check(job["status"] == "done", job)
    made = Path(job["result"]["path"])
    check(made.is_file() and made.stem == one.replace(" ·", "").replace(":", " "), made.name)
    proof["names"] = {"one": one, "two": two, "export": made.name}
    p.evaluate("panels.hide(false)")

    # FILM-31. Cut one recorded angle in three, then trim and move each piece.
    p.evaluate("path=>editorDesk.editTake({path})", paths["capture"])
    drain()
    began = named(datetime(2026, 12, 22, 10, tzinfo=timezone.utc))
    check(current()["title"].startswith(began) and "UTC" not in current()["title"], current()["title"])
    for clip in [c for c in current()["clips"] if c["name"] == "Close up"]:
        act("remove", clip=clip["id"])

    def pieces():
        return sorted((c for c in current()["clips"] if c["name"] == "Wide"), key=lambda c: c["at"])
    for at in (1, 2):
        act("select", clip=pieces()[-1]["id"])  # This also moves the playhead.
        act("seek", at=at)
        key("s")
    check([(c["at"], c["n"]) for c in pieces()] == [(0, 30), (30, 30), (60, 60)], pieces())
    a, b, c = [x["id"] for x in pieces()]
    act("trim", clip=c, start=70/30, end=100/30)   # shows 70-99
    act("move", clip=c, at=80/30)
    act("trim", clip=b, start=35/30, end=55/30)    # shows 35-54
    act("move", clip=b, at=50/30)
    act("trim", clip=a, start=10/30, end=30/30)    # shows 10-29
    act("move", clip=a, at=0)
    p.evaluate("()=>document.activeElement?.blur()")
    layers = whole()
    hint = p.evaluate("()=>{const b=[...document.querySelectorAll('button')].find(b=>b.getAttribute('aria-label')==='Compare with the original'&&b.getClientRects().length);return [b?.title,b?.getAttribute('aria-keyshortcuts')]}")
    check(hint == ["Compare with the original · C", "C"], hint)
    fits("layers", "[aria-label='Compare with the original']:visible")
    clipped = p.evaluate("""()=>[...document.querySelectorAll('.movie-bin-foot button')].filter(b=>b.getClientRects().length).map(b=>{
        const r=b.getBoundingClientRect(),q=b.closest('.movie-browser').getBoundingClientRect();return [b.textContent,Math.round(q.right-r.right)]})""")
    print(clipped, flush=True)
    check(all(gap >= 0 for _, gap in clipped), clipped)
    seen, program = [], None
    # Edit frame, and the program frame recorded at that moment, worked out by hand.
    for n, (at, moment) in enumerate(((5, 15), (55, 40), (69, 54), (95, 85))):
        act("seek", at=at/30)
        if n == 1:
            # From a clip on the timeline, the way a person gets there.
            p.locator("#movieRail .movie-block").first.focus()
            p.keyboard.press("c")
        else:
            key("c")
        drain()
        check(current()["capture"]["role"] == "program" and round(context()["at"]*30) == moment, (at, moment, context()["at"]))
        program = program or whole()
        check(whole() == program, "The program changed")
        if n == 1:
            fits("compare", "[aria-label='Return to layers']:visible")
        p.keyboard.press("c")
        drain()
        check(current()["capture"]["role"] == "layers" and round(context()["at"]*30) == at, (at, context()["at"]))
        check(whole() == layers, "A layer changed")
        seen.append([at, moment])
    proof["compare"] = seen
    # Typing a name never switches the view.
    p.focus("#movieSearch")
    p.keyboard.press("c")
    check(current()["capture"]["role"] == "layers", "Typing switched the view")
    p.fill("#movieSearch", "")
    # Another key can be chosen, and it is kept.
    p.evaluate("editorDesk.shortcuts()")
    field = p.get_by_label("Compare with the original shortcut", exact=True)
    check(field.input_value() == "C", field.input_value())
    field.press("Alt+q")
    until("async()=>(await api('bootstrap')).settings.movieShortcuts?.compare==='Alt+Q'")
    p.evaluate("panels.hide(false)")
    key("c")
    check(current()["capture"]["role"] == "layers", "The old key is released")
    key("Alt+q")
    check(current()["capture"]["role"] == "program", "The new key works")
    p.keyboard.press("Alt+q")
    p.evaluate("editorDesk.shortcuts()")
    p.get_by_label("Restore Compare with the original to C", exact=True).click()
    until("async()=>!(await api('bootstrap')).settings.movieShortcuts?.compare")
    p.evaluate("panels.hide(false)")

    # FILM-25. Picture with a color change, and its detached sound, into a 24 fps edit.
    p.evaluate("s=>editorDesk.importSession(s)", {"name": "Source", "width": 640, "height": 360, "fps": 30, "duration": 4,
               "layers": [{"name": "Picture", "role": "picture", "clips": [{"path": paths["one"], "in": 1, "start": 0, "duration": 2}]}]})
    drain()
    video = next(x for x in current()["clips"] if x["kind"] == "video")
    act("select", clip=video["id"])
    p.evaluate("v=>editorDesk.rememberGrade(v.path,v.grade)", {"path": current()["assets"][0]["path"], "grade": {"exposure": 0.5, "contrast": 0, "saturation": 0.2, "temperature": 0, "tint": 0, "look": "neutral"}})
    p.locator("#movieRail .movie-block").first.click(button="right")
    p.locator(".movie-menu [aria-label='Detach sound']").click()
    source = current()
    sound = next(x for x in source["clips"] if x["kind"] == "audio")
    picture = next(x for x in source["clips"] if x["kind"] == "video")
    check(picture["detached"] == sound["id"] and picture["group"] == sound["group"] and picture["grade"], picture)
    act("select", clip=picture["id"])
    key("Control+c")

    def fresh(title):
        p.evaluate("editorDesk.create()")
        p.fill("[aria-label='Movie name']", title)
        p.locator(".movie-sheet select").last.select_option("24")
        p.click("[aria-label='Create movie']")
        return current()
    empty = fresh("Paste target")
    key("Control+v")
    until("()=>editorDesk.context()?.clipCount===2")
    drain()
    pasted = current()
    got = {x["kind"]: x for x in pasted["clips"]}
    check(pasted["rate"] == "24" and len(pasted["assets"]) == 1, pasted["rate"])
    for kind, was in (("video", picture), ("audio", sound)):
        now = got[kind]
        check(now["n"] == 48 and now["at"] == 0 and abs(now["src"]-1) < 1e-6 and now["id"] != was["id"], now)
    check(got["video"]["grade"] == picture["grade"] and got["video"]["mute"] and got["video"]["detached"] == got["audio"]["id"], got)
    check(got["video"]["group"] == got["audio"]["group"] != picture["group"], "The pasted pair is its own")
    key("Control+z")
    check(current() == empty, "One undo removes the paste")
    key("Control+y")
    check(current() == pasted, "Redo is exact")

    # The original changed, or went missing: say so and add nothing.
    target, original = fresh("Refused paste"), Path(paths["one"])
    said = {}
    for case in ("changed", "missing"):
        info, away = original.stat(), original.with_suffix(".away")
        if case == "changed":
            os.utime(original, ns=(info.st_atime_ns, info.st_mtime_ns+5_000_000_000))
        else:
            original.rename(away)
        try:
            key("Control+v")
            until("()=>document.body.innerText.includes('An original file changed. Find it again before pasting.')")
            said[case] = True
            drain()
            check(current() == target, "A refused paste changed the edit")
        finally:
            if case == "changed":
                os.utime(original, ns=(info.st_atime_ns, info.st_mtime_ns))
            else:
                away.rename(original)
        until("()=>!document.body.innerText.includes('An original changed.')")
    key("Control+v")
    until("()=>editorDesk.context()?.clipCount===2")
    proof["paste"] = {"frames": 48, "refused": said}

    after = {str(f): (file_hash(f), f.stat().st_mtime_ns) for f in root.rglob("*") if f.is_file()}
    check(after == before, "A recording changed")
    check(not errors, errors)
    (out/"take-review.json").write_text(json.dumps(proof, indent=2, ensure_ascii=False), encoding="utf-8")
    print(json.dumps(proof, ensure_ascii=False), flush=True)


if __name__ == "__main__":
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--out", type=Path, required=True)
    ap.add_argument("--exe", type=Path, default=Path(os.environ.get("LOGICCUT_VERIFY_EXE", ROOT/"target/debug/logiccut-studio.exe")))
    options = ap.parse_args()
    ui.inputs, ui.verify = inputs, verify
    ui.run(options.out.resolve(), options.exe.resolve(), False, False, False)
