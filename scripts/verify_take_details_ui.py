"""Mock-only WebView proof for working in a recorded take.

A camera unplugged 1.5 seconds in is followed through Take details, the
timeline and the locked program, by mouse and by keyboard. Generated files sit
in a scratch library. Only the file dialog is answered for the app. Opens no
capture engine or real device.
"""
from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import time

import verify_movie_ui as ui
from verify_movie import check
from verify_take_recovery_ui import IDS, THEMES, LOST, held, inputs as takes

ROOT = Path(__file__).resolve().parents[1]
SHORT = {"width": 940, "height": 500}


def inputs(out):
    session = takes(out)
    # Someone's own clip, whose name says nothing about a take.
    own = out/"recordings"/"Walk.mkv"
    own.write_bytes((out/"takes"/"wide.mkv").read_bytes())
    session["paths"]["own"] = str(own)
    return session


def verify(p, out, session, *_):
    errors, proof = [], {}
    p.set_default_timeout(30000)
    p.on("pageerror", lambda e: errors.append(str(e)))
    paths, toast = session["paths"], p.locator("#toast")

    def current():
        return p.evaluate("()=>{const d=editorDesk.serialize();return d.items.find(s=>s.id===d.current).data}")

    def role():
        return current()["capture"]["role"]

    def frame():
        return round(p.evaluate("editorDesk.context().at")*30)

    def drain():
        p.evaluate("async()=>await editorDesk.drain()")

    def until(test, arg=None, seconds=30):
        # The page's content policy blocks Playwright's own polling.
        deadline = time.monotonic()+seconds
        while not p.evaluate(test, arg):
            check(time.monotonic() < deadline, (test, arg, toast.text_content(), errors))
            p.wait_for_timeout(50)

    def act(op, **keys):
        return p.evaluate("a=>editorDesk.action(a)", {"tool": "movie", "op": op, **keys})

    def edit(name):
        p.evaluate("path=>editorDesk.editTake({path})", paths[name])
        drain()

    def reopen(saved):
        p.evaluate("id=>projectDesk.open(id)", saved)
        p.evaluate("editorDesk.open()")
        drain()
        p.locator("#movieRail").wait_for(state="visible")

    def named(label):
        return p.locator(f"[aria-label='{label}']:visible").first

    def playing():
        return named("Pause movie").count() > 0

    def focus():
        return p.evaluate("()=>document.activeElement.id||document.activeElement.getAttribute('aria-label')||document.activeElement.tagName")

    def layers():
        return {c["name"] for c in current()["clips"] if c.get("captureSource") and c["kind"] == "video"}

    def apart(selector, least):
        # Buttons that touch read as one, and invite a slip.
        return p.evaluate("""([s,least])=>{const all=[...document.querySelectorAll(s)].filter(e=>e.getClientRects().length&&!e.closest('[hidden]')).map(e=>[e.getAttribute('aria-label')||e.textContent,e.getBoundingClientRect()]);
            const bad=[];for(const [i,[a,x]] of all.entries())for(const [b,y] of all.slice(i+1)){
             const h=Math.max(x.left,y.left)-Math.min(x.right,y.right),v=Math.max(x.top,y.top)-Math.min(x.bottom,y.bottom);
             if(Math.max(h,v)<least)bad.push([a,b,h,v]);}
            return [all.length,bad]}""", [selector, least])

    def shots(tag):
        for theme in THEMES:
            p.evaluate("t=>{document.documentElement.dataset.theme=t}", theme)
            p.wait_for_timeout(200)
            p.screenshot(path=out/f"{tag}-{theme}.png")

    try:
        deadline = time.monotonic()+40
        while not p.evaluate("()=>!!window.studio?.state?.studio"):
            check(time.monotonic() < deadline, "Studio did not initialize")
            p.wait_for_timeout(125)
        check(p.evaluate("studio.state.studio.obs_mode!=='native'"), "Require mock Studio")
        for file in ("movie.js", "movie-model.js", "movie.css"):
            want = (ROOT/"studio-ui"/file).read_text(encoding="utf-8-sig")
            check(want == p.evaluate("async f=>(await fetch(f)).text()", file).replace("\r\n", "\n"), "Rebuild with "+file)
        p.set_viewport_size({"width": 1440, "height": 900})

        # Opening says what happened, and leads to it.
        edit("unplugged")
        said = toast.inner_text()
        check("Close up stopped at 1.5 s. The rest of the take is complete." in said and "missing" not in said, said)
        toast.get_by_role("button", name="Show", exact=True).click()
        check(frame() == 45, frame())
        proof["opened"] = said
        listed = p.locator(".movie-asset strong").all_inner_texts()
        check({"Wide", "Close up"} <= set(listed) and not any("feed-" in t for t in listed), listed)
        p.fill("#movieSearch", "Wide")
        check(p.locator(".movie-asset strong").all_inner_texts() == ["Wide"], "Cameras can be found by name")
        p.fill("#movieSearch", "")

        # The missing stretch is marked where it is, and opens its own detail.
        gap = p.locator(".movie-gap:visible")
        check(gap.count() == 1, gap.count())
        shots("gap")
        gap.click()
        check(p.evaluate("()=>document.activeElement.classList.contains('movie-issue')") and LOST in p.evaluate("()=>document.activeElement.textContent"), focus())
        issue = p.locator(".movie-issue:visible")
        check(issue.locator("time").inner_text() == "1.5 s to 4 s", issue.inner_text())
        tall = issue.locator("time").evaluate("e=>e.getClientRects().length")
        check(tall == 1, "The time stays on one line")
        order = p.evaluate("()=>[...document.querySelectorAll('.movie-sheet h3')].filter(e=>e.getClientRects().length).map(e=>e.textContent)")
        check(order.index("Review 1 issue") < order.index("Recorded layers"), order)

        # The name has a line of its own, with the reason and time below it.
        rows = issue.locator("strong,span,time").evaluate_all("els=>els.map(e=>{const b=e.getBoundingClientRect();return [b.top,b.bottom]})")
        check(rows[0][1] <= rows[1][0] and rows[1][1] <= rows[2][0], rows)

        # Nothing touches, and removing a camera can be undone from right here.
        for size in (SHORT, {"width": 1440, "height": 900}):
            p.set_viewport_size(size)
            count, bad = apart(".movie-sheet .movie-captured button:last-child, .movie-sheet .movie-stack>button", 4)
            check(count >= 3 and not bad, bad)
        shots("details")
        before = current()["clips"]
        named("Remove Close up throughout this edit").click()
        check(layers() == {"Wide"} and "Ctrl+Z" in toast.inner_text(), (layers(), toast.inner_text()))
        check(not p.locator(".movie-issue:visible").count() and not p.locator(".movie-gap").count(), "Its issue goes with it")
        check(not p.locator(".needs-review").count(), "Nothing left to review")
        check(focus() == "Go to Wide", focus())
        p.keyboard.press("Control+z")
        check(current()["clips"] == before and p.locator(".movie-issue:visible").count() == 1, "Undo works in the panel")
        p.keyboard.press("Control+y")
        check(layers() == {"Wide"}, "Redo works in the panel")
        p.keyboard.press("Control+z")
        check(layers() == {"Wide", "Close up"}, layers())

        # Reviewed is remembered, and undo does not bring the warning back.
        check(p.locator(".needs-review").count() == 1, "One thing to review")
        named("Mark these issues as reviewed").click()
        check(not p.locator(".needs-review").count() and p.locator(".movie-issue:visible").count() == 1, "A quiet note stays")
        p.evaluate("panels.hide(false)")
        saved = p.evaluate("async()=>(await projectDesk.save(true,true,'Reviewed')).id")
        reopen(saved)
        check(not p.locator(".needs-review").count() and current()["capture"]["omissions"][0]["reviewed"], "Still reviewed after reopening")

        # After a click on Original, Space plays. C carries on from the same frame.
        act("seek", at=1)
        p.locator(".movie-view button", has_text="Original").click()
        check(role() == "program" and focus() == "movieRail", (role(), focus()))
        drain()
        p.keyboard.press("Space")
        until("()=>!!document.querySelector(\"[aria-label='Pause movie']\")")
        check(role() == "program", "Space plays and does not switch back")
        for want in ("layers", "program"):
            start = frame()
            p.keyboard.press("c")
            check(role() == want, want)
            until("()=>!!document.querySelector(\"[aria-label='Pause movie']\")", seconds=5)
            check(start <= frame() <= start+45, (start, frame()))
            if want == "layers":
                act("seek", at=.5)
                p.keyboard.press("Space")
        p.keyboard.press("Space")
        until("()=>!document.querySelector(\"[aria-label='Pause movie']\")")

        # The program explains why it cannot be cut, in the person's own keys.
        p.set_viewport_size(SHORT)
        act("seek", at=.5)
        for key in ("s", "Delete", "Control+v"):
            toast.evaluate("e=>{e.textContent=''}")
            whole = current()
            p.keyboard.press(key)
            check("The original recording is locked. Press C to return to the layers." in p.locator("body").inner_text(), (key, toast.inner_text()))
            check(current()["clips"] == whole["clips"], "Nothing moved")
        check(not named("Add track").count(), "No dead button")
        view = p.locator(".movie-view button:visible")
        check(view.all_inner_texts() == ["Layers", "Original"] and [b.get_attribute("aria-pressed") for b in view.all()] == ["false", "true"], view.all_inner_texts())
        check(p.locator("[aria-label='Return to layers']:visible").count() == 1, "One way back")
        title = p.evaluate("()=>[...document.querySelectorAll('button,input,strong,span,h1')].filter(e=>e.getClientRects().length&&!e.children.length).map(e=>e.value||e.textContent).filter(t=>t.startsWith('Original · '))")
        check(title, "The title leads with Original")
        shots("program")
        p.keyboard.press("c")
        # At the smallest size a row still shows the whole time, and no half facts.
        fit = p.evaluate("""()=>{const m=document.querySelector('.movie-asset .movie-asset-info'),t=m.querySelector('strong').firstChild,r=document.createRange();
            r.setStart(t,0);r.setEnd(t,8);const b=m.getBoundingClientRect(),small=m.querySelector('small').getBoundingClientRect();
            return [r.toString(),r.getBoundingClientRect().right<=b.right,[...m.querySelectorAll('small span')].every(s=>{const q=s.getBoundingClientRect();return q.right<=b.right+1||q.top>=small.bottom-1;})]}""")
        check(fit == ["05:00:00", True, True] or fit[1:] == [True, True] and fit[0].count(":") == 2, fit)

        # A clicked clip hands the keyboard to the timeline, not to an old button.
        p.get_by_role("button", name="Take details", exact=True).first.click()
        p.keyboard.press("Escape")
        check(focus() != "movieRail", "The button that opened it has focus again")
        p.locator("#movieRail .movie-block").first.click()
        check(focus() == "movieRail", focus())
        p.keyboard.press("Space")
        until("()=>!!document.querySelector(\"[aria-label='Pause movie']\")")
        check(not p.locator(".movie-issue:visible").count(), "Take details stayed closed")
        p.keyboard.press("Space")

        # Cut the opening second out of every layer. The gap moves with the picture.
        for clip in current()["clips"]:
            if clip["at"] == 0 and clip["n"] > 30:
                act("trim", clip=clip["id"], start=1, end=(clip["at"]+clip["n"])/30)
        for clip in current()["clips"]:
            act("move", clip=clip["id"], at=0)
        check(max(c["at"]+c["n"] for c in current()["clips"]) == 90, current()["clips"])
        p.get_by_role("button", name="Take details", exact=True).first.click()
        check(p.locator(".movie-issue time:visible").inner_text() == "0.5 s to 3 s", p.locator(".movie-issue:visible").inner_text())
        p.locator(".movie-issue:visible").click()
        check(frame() == 15, frame())
        proof["moved"] = "0.5 s to 3 s"
        p.evaluate("panels.hide(false)")

        # Two cameras called Camera: one lost a frame, the other was unplugged.
        edit("twins")
        check("2 things to check in this take" in toast.inner_text(), toast.inner_text())
        p.get_by_role("button", name="Take details", exact=True).first.click()
        check(not toast.is_visible(), "The message leaves once its panel is open")
        rows = {r.split("\n")[0].strip(): "Has a gap" in r for r in p.locator(".movie-captured:visible").all_inner_texts()}
        check(rows == {"Camera 1": False, "Camera 2": True}, rows)
        notes = p.locator(".movie-issue:visible").all_inner_texts()
        lost = next(n for n in notes if "frames were missing" in n)
        check("Camera 1" in lost and " to " not in lost.replace("to review", ""), notes)
        check(any("Camera 2" in n and "1.5 s to 4 s" in n for n in notes), notes)
        shots("twins")
        proof["twins"] = notes
        p.evaluate("panels.hide(false)")

        # A camera replaced while the take is open is noticed at the next switch.
        feed = out/"recordings"/"isolated"/IDS["twins"]/"feed-02.mkv"
        whole, times = feed.read_bytes(), feed.stat()

        def put(data, later=0):
            feed.write_bytes(data)
            os.utime(feed, ns=(times.st_atime_ns, times.st_mtime_ns+later))

        def switch():
            for want in ("program", "layers"):
                p.locator("#movieRail").focus()
                p.keyboard.press("c")
                drain()
                check(role() == want, want)

        def changed():
            return [a["path"].replace("\\", "/").split("/")[-1] for a in current()["assets"] if a.get("changed")]
        switch()
        switch()
        check(changed() == [], changed())
        put((out/"takes"/"wide.mkv").read_bytes()+b"x", 7_000_000_000)
        switch()
        check(changed() == ["feed-02.mkv"], ("Replaced while open", changed()))
        put(whole)
        switch()
        check(changed() == [], ("The original is back", changed()))

        # A check that fails once is asked again, not remembered as good.
        failed = []

        def refuse(route):
            if (route.request.post_data_json or {}).get("action") != "check":
                return route.continue_()
            failed.append(1)
            # An aborted request would be sent again another way, and succeed.
            route.fulfill(status=200, json="Not now", headers={"Tauri-Response": "error",
                          "Access-Control-Allow-Origin": "*", "Access-Control-Expose-Headers": "Tauri-Response"})
        saved = p.evaluate("async()=>(await projectDesk.save(true,true,'Twins')).id")
        p.route("**/studio_isolated", refuse)
        reopen(saved)
        switch()
        check(failed and changed() == [], (failed, changed()))
        # Studio could not compare the files, and says so instead of nothing.
        unsure = [a for a in current()["assets"] if a.get("unchecked")]
        check(unsure and not any(a["offline"] for a in unsure), current()["assets"])
        p.unroute("**/studio_isolated", refuse)
        switch()
        check(not any(a.get("unchecked") for a in current()["assets"]), "Compared once it is possible")

        # A backup rounded the time, and another program holds the same file.
        put(whole, 1_000_000_000)
        with held(feed):
            reopen(saved)
            row = next(a for a in current()["assets"] if a["path"].replace("\\", "/").endswith("feed-02.mkv"))
            check(row.get("held") and row["offline"] and not row.get("changed"), row)
            retry = p.locator('.movie-source[aria-label^="Try again"]').first
            check(retry.count() == 1 and "In use" in retry.inner_text(), "The file is called busy, not changed")
            retry.click()
            until("()=>/still using this file/.test(document.querySelector('#toast').textContent)")
        p.locator('.movie-source[aria-label^="Try again"]').first.click()
        until("()=>{const d=editorDesk.serialize();return !d.items.find(s=>s.id===d.current).data.assets.some(a=>a.held||a.offline||a.changed)}")
        put(whole[:-200]+bytes(b ^ 1 for b in whole[-200:-100])+whole[-100:])
        switch()
        check(changed() == ["feed-02.mkv"], ("Swapped after a failed check", changed()))
        put(whole)
        switch()
        check(changed() == [], changed())

        # Movie library keeps its buttons apart too.
        p.evaluate("editorDesk.library()")
        count, bad = apart(".movie-sheet .movie-stack button", 4)
        check(count >= 2 and not bad, bad)
        p.evaluate("panels.hide(false)")

        # Someone's own clip that changed is relinked quietly. It was never a recording.
        def walk():
            return next(a for a in current()["assets"] if a["path"].endswith("Walk.mkv"))
        edit("own")
        saved = p.evaluate("async()=>(await projectDesk.save(true,true,'Own clip')).id")
        own = Path(paths["own"])
        info = own.stat()
        os.utime(own, ns=(info.st_atime_ns, info.st_mtime_ns+5_000_000_000))
        reopen(saved)
        check(walk()["changed"], "The change is noticed")

        def choose(route):
            if (route.request.post_data_json or {}).get("action") != "choose":
                return route.continue_()
            route.fulfill(status=200, json={"paths": [paths["own"]]}, headers={"Tauri-Response": "ok",
                          "Access-Control-Allow-Origin": "*", "Access-Control-Expose-Headers": "Tauri-Response"})
        p.route("**/studio_movie", choose)
        p.locator(f".movie-asset[data-asset='{walk()['id']}'] .movie-extra").focus()
        p.keyboard.press("Enter")
        named("Find this file or replace it everywhere").focus()
        p.keyboard.press("Enter")
        until("()=>{const d=editorDesk.serialize();return !d.items.find(s=>s.id===d.current).data.assets.some(a=>a.changed)}")
        drain()
        check("replaced" not in walk() and "Replaced after recording" not in p.locator("body").inner_text(), walk())
        os.utime(own, ns=(info.st_atime_ns, info.st_mtime_ns))
        check(not errors, errors)
        (out/"take-details.json").write_text(json.dumps(proof, indent=2, ensure_ascii=False), encoding="utf-8")
        print(json.dumps(proof, ensure_ascii=False), flush=True)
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
