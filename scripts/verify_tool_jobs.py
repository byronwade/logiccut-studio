"""Run the bundled tools through the real Windows app on generated clips.

Finds cuts, checks an export, makes versions, cancels a job, switches project
during one, and ends Studio in the middle of one, politely and by force.
Everything lives in a new folder under --out. Keep that path short: a tool
refuses a folder that Windows could not hold its longest file name in. No camera, account or network.
"""
import argparse
import http.client
import json
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import time
import urllib.request
from pathlib import Path

import psutil
from playwright.sync_api import sync_playwright

from verify_movie import check, ff, file_hash

ROOT = Path(__file__).resolve().parents[1]
TOOLS = ("media-tools.exe", "media-deliver.exe", "media-transcript.exe", "media-captions.exe", "media-textedit.exe")
CUTS = [2.0, 3.5, 5.0]


def clips(out):
    """Four scenes with hard cuts, then a slow mix, and a long clip that takes a while."""
    takes = out / "takes"
    takes.mkdir()
    shots, sound, long, light = (takes / n for n in ("Four scenes.mp4", "Voice.wav", "Long take.mp4", "Colored light.mp4"))
    scenes = ["testsrc2=s=640x360:r=30:d=2", "mandelbrot=s=640x360:r=30:maxiter=60,trim=duration=1.5",
              "smptebars=s=640x360:r=30:d=1.5", "gradients=s=640x360:r=30:d=4:c0=0x0A1734:c1=0x985334:speed=.02:seed=3",
              "life=s=640x360:r=30:mold=10:ratio=.1:seed=7:life_color=0x3a9ad9:death_color=0x102030,trim=duration=4"]
    args = [a for s in scenes for a in ("-f", "lavfi", "-i", s)]
    ff(*args, "-filter_complex",
       "[0]format=yuv420p,setsar=1[a];[1]format=yuv420p,setsar=1,setpts=PTS-STARTPTS[b];[2]format=yuv420p,setsar=1[c];"
       "[3]format=yuv420p,setsar=1,settb=1/30[d];[4]format=yuv420p,setsar=1,setpts=PTS-STARTPTS,settb=1/30[e];"
       "[d][e]xfade=transition=fade:duration=1:offset=2[f];[a][b][c][f]concat=n=4:v=1,fps=30[v]",
       "-map", "[v]", "-c:v", "libx264", "-crf", "14", "-preset", "veryfast", "-threads", "2", shots)
    ff("-f", "lavfi", "-i", "aevalsrc=if(between(t\\,1\\,3)\\,0\\,0.24*sin(2*PI*400*t)):d=12:s=48000", "-c:a", "pcm_s16le", sound)
    ff("-f", "lavfi", "-i", "testsrc2=s=1920x1080:r=60:d=60", "-c:v", "libx264", "-crf", "20", "-preset", "ultrafast",
       "-pix_fmt", "yuv420p", "-threads", "4", long)
    # Swinging color can look like a dissolve. The tool has to say it is not sure.
    ff("-f", "lavfi", "-i", "color=c=0x3060a0:s=640x360:r=30:d=4,hue=H='1.2*sin(2*PI*t/3)'", "-f", "lavfi", "-i", "testsrc2=s=640x360:r=30:d=2",
       "-filter_complex", "[0]format=yuv420p,setsar=1[a];[1]format=yuv420p,setsar=1[b];[a][b]concat=n=2:v=1[v]",
       "-map", "[v]", "-c:v", "libx264", "-crf", "14", light)
    return shots, sound, long, light


def session(name, picture, seconds, sound=None):
    clip = {"path": str(picture), "group": "take_group"} if sound else {"path": str(picture)}
    layers = [{"name": "Picture", "role": "picture", "clips": [clip]}]
    if sound:
        layers.insert(0, {"name": "Dialogue", "role": "dialogue", "clips": [{"path": str(sound), "group": "take_group"}]})
    return {"name": name, "width": 640, "height": 360, "fps": 30, "duration": seconds, "layers": layers, "markers": []}


class App:
    """One launch of Studio on the same private library."""

    def __init__(self, exe, out, engine, path=None):
        self.out = out
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        env = dict(os.environ, LOGICCUT_ARTIFACT_DIR=str(out), LOGICCUT_MOCK_OBS="1",
                   WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f"--remote-debugging-port={port} --disable-background-networking --mute-audio --no-first-run",
                   WEBVIEW2_USER_DATA_FOLDER=str(out / "webview"))
        if path is not None:
            env["PATH"] = path
        self.child = subprocess.Popen([str(exe), "--verify-ui"], env=env, cwd=exe.parent, creationflags=subprocess.CREATE_NO_WINDOW)
        try:
            web, deadline = urllib.request.build_opener(urllib.request.ProxyHandler({})), time.monotonic() + 120
            while True:
                check(self.child.poll() is None and time.monotonic() < deadline, "Studio did not start")
                try:
                    data = json.load(web.open(f"http://127.0.0.1:{port}/json/version", timeout=1))
                    break
                # Before Studio listens, Windows can connect this port to itself and echo the request.
                except (OSError, http.client.HTTPException):
                    time.sleep(.25)
            browser = engine.chromium.connect_over_cdp(data["webSocketDebuggerUrl"])
            self.page = None
            while self.page is None:
                check(time.monotonic() < deadline, "No Studio window")
                pages = [p for b in browser.contexts for p in b.pages]
                self.page = next((p for p in pages if "tauri.localhost" in p.url), None)
                if self.page is None:
                    pages[0].wait_for_timeout(250) if pages else browser.contexts[0].wait_for_event("page", timeout=20000)
            self.errors = []
            self.page.on("pageerror", lambda e: self.errors.append(getattr(e, "stack", None) or str(e)))
            self.page.set_default_timeout(20000)
            self.wait("()=>typeof toolDesk!=='undefined'&&typeof projectDesk!=='undefined'&&!projectDesk.loading()&&!!state.studio", 60)
        except BaseException:
            self.stop()
            raise

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.stop()

    def ev(self, code, arg=None):
        return self.page.evaluate(code, arg)

    def wait(self, code, seconds=30, arg=None):
        until = time.monotonic() + seconds
        while not (value := self.ev(code, arg)):
            check(time.monotonic() < until, "Waited too long for " + code)
            self.page.wait_for_timeout(80)
        return value

    def shot(self, name):
        self.page.wait_for_timeout(250)
        self.page.screenshot(path=self.out / (name + ".png"))

    def tools(self):
        """The running tool and everything below it. Studio's own thumbnail work is not part of a job."""
        found = []
        for p in psutil.Process(self.child.pid).children(recursive=True):
            try:
                if p.name().lower() in TOOLS:
                    found += [p, *p.children(recursive=True)]
            except psutil.Error:
                pass
        return found

    def close(self):
        """The person's own way out."""
        try:
            self.ev("()=>{setTimeout(()=>document.querySelector('#windowClose').click(),50)}")
        except Exception:
            pass
        self.child.wait(timeout=40)
        check(self.child.returncode == 0, ("Closing", self.child.returncode))

    def stop(self):
        if self.child.poll() is None:
            self.child.kill()
            self.child.wait(timeout=15)

    def data(self):
        return self.ev("()=>{const d=editorDesk.serialize();return d.items.find(s=>s.id===d.current).data}")

    def jobs(self):
        return self.ev("async()=>(await native('studio_tool',{action:'watch',args:{},project:{id:projectDesk.summary()?.id??null,open:projectDesk.windowTicket()}})).jobs")

    def open_movie(self, value):
        self.ev("async s=>{await editorDesk.importSession(s);editorDesk.open();await projectDesk.flush();}", value)
        self.wait("()=>editorDesk.context()?.clips.some(c=>c.kind==='video')")
        return self.ev("()=>projectDesk.summary().id")

    def reopen(self, project):
        self.ev("async id=>{await projectDesk.open(id);editorDesk.open();}", project)
        self.wait("()=>editorDesk.context()?.clips.length")

    def video(self):
        return next(c["id"] for c in self.data()["clips"] if c["kind"] == "video")

    def menu(self, name):
        """Right-click the clip and choose from its menu."""
        self.ev("editorDesk.open()")
        block = self.page.locator("[data-item='" + self.video() + "']").first
        block.click(button="right", position={"x": 14, "y": 8})
        self.page.locator("[role=menu] [role=menuitem]", has_text=name).first.click()


def record(out, job):
    # Windows refuses to open a file in the moment that Studio replaces it.
    for left in range(40, -1, -1):
        try:
            return json.loads((out / "logiccut-jobs" / job / "record.json").read_text(encoding="utf-8"))
        except PermissionError:
            if not left:
                raise
            time.sleep(.05)


def gone(processes, job, seconds=10):
    """The known processes ended, and nothing started later still works in the job's folder."""
    check(len(processes) >= 2, "The tool and its FFmpeg were seen running")
    _, alive = psutil.wait_procs(processes, timeout=seconds)
    alive += [p for p in psutil.process_iter(["cmdline"]) if any(job in part for part in p.info["cmdline"] or [])]
    check(not alive, ("Programs were left running", alive))


def running(app, tool):
    """Wait until the tool has really started, FFmpeg included."""
    job = app.wait("t=>toolDesk.jobs().filter(j=>j.tool===t&&j.status==='running').at(-1)", 60, tool)
    until = time.monotonic() + 30

    def reads(p):
        try:
            return p.name().lower() == "ffmpeg.exe"
        except psutil.NoSuchProcess:
            return False  # A short step that has just ended.
    while not any(map(reads, app.tools())):
        check(time.monotonic() < until and record(app.out, job["id"])["status"] == "running", "The job ended before it could be interrupted")
        time.sleep(.05)
    return job, app.tools()


def empty(out, job):
    """Nothing is left but versions that were finished before the job stopped."""
    folder = out / "logiccut-jobs" / job
    made = [f["name"] for f in (record(out, job)["result"] or {}).get("files", [])]
    left = [f.name for f in (folder / "files").iterdir()] if (folder / "files").exists() else []
    check(not (folder / "work").exists() and sorted(left) == sorted(made), ("An unfinished job left files", left, made))
    return made


def bar(app, seconds=90):
    """The marks are ready and Find cuts covers neither the picture nor the timeline."""
    app.wait("()=>document.querySelector('.tool-now')?.offsetParent||/No cuts|Nothing left/.test(document.querySelector('.tool-bar')?.innerText||'')", seconds)
    bad = app.ev("""()=>{const r=s=>document.querySelector(s).getBoundingClientRect(),b=r('.tool-bar'),c=r('#movieCanvas'),t=r('#movieRail');
      return b.top<c.bottom-1||b.bottom>t.top+1||b.right>innerWidth+1||c.height<110?[b.toJSON(),c.toJSON(),t.toJSON()]:null;}""")
    check(not bad, ("Find cuts covers the picture or the timeline", bad))


def watch(app):
    """Remember how far the playhead gets. Half a second of playing is easy to miss from here."""
    app.ev("()=>{window.farthest=0;clearInterval(window.farTimer);window.farTimer=setInterval(()=>{farthest=Math.max(farthest,editorDesk.context()?.at||0)},15);}")


def at(app):
    return round(app.ev("()=>editorDesk.context().at") * 30)


def mapping(app):
    """Compare the timeline mapping with a plain search, for many kinds of clip."""
    bad = app.ev("""()=>{
      const M=movieModel,F=toolDesk.model.frameOf,bad=[];
      for(const fps of [24,30,30000/1001,60])for(const speed of [.5,1,1.25,2,4])for(const reverse of [false,true])
       for(const src of [0,.7,2])for(const time of [.4,1,2,2.5,3.333,5,9]){
        const c={at:37,n:120,src,speed,reverse};
        let want=null;
        for(let f=c.at;f<M.end(c);f++){
         const past=reverse?M.sourceAt(c,f,fps)<time-.0021:M.sourceAt(c,f,fps)>=time-.0021;
         if(past){want=f>c.at?f:null;break;}
        }
        const got=F(c,time,fps);
        // A thousandth of a second can fall either side of one exact frame.
        if((got==null)!==(want==null)?Math.abs((got??want)-(got==null&&want<c.at+3?c.at:want==null&&got<c.at+3?c.at:M.end(c)))>1:Math.abs(got-want)>(reverse?1:0))
         bad.push({fps,speed,reverse,src,time,got,want});
       }
      return bad.slice(0,8);}""")
    check(not bad, ("Cut mapping", bad))
    check(app.ev("()=>toolDesk.model.frameOf({at:0,n:90,src:0,speed:0},1,30)") is None, "A held frame has no cuts")


def cuts(app, shots, sound):
    p = app.page
    app.open_movie(session("Scenes", shots, 9, sound))
    before = app.data()
    # The answer to a press is there at once, before the tool has started.
    first = app.ev("id=>{void toolDesk.findCuts(id);return document.querySelector('.tool-bar').innerText}", app.video())
    check("Starting" in first and "Cancel" in first, first)
    bar(app)
    app.shot("cuts")
    job = app.jobs()[0]
    found = job["result"]["cuts"]
    print("Cuts", json.dumps(found), flush=True)
    sure = [c for c in found if c["sure"]]
    check([round(c["time"], 1) for c in found if c["kind"] == "Cut"][:3] == CUTS, "The real cuts are found")
    check(all(c["kind"] == "Cut" for c in sure), "Only a hard cut is sure")
    check(app.data() == before, "Looking changes nothing")
    check([p.locator(".tool-mark").count(), p.locator(".tool-mark.maybe").count()] == [len(found), len(found) - len(sure)], "Every cut is marked on the clip")

    # Keyboard only. One stop holds every mark.
    now = p.locator(".tool-now")
    now.focus()
    p.keyboard.press("End")
    check(at(app) == round(found[-1]["time"] * 30) and now.get_attribute("aria-valuenow") == str(len(found)), "End goes to the last cut")
    p.keyboard.press("Home")
    p.keyboard.press("ArrowRight")
    check(at(app) == 105, ("An arrow moves to the next cut", at(app)))
    app.wait("()=>[...document.querySelectorAll('.tool-frame img')].every(i=>!i.hidden&&i.naturalWidth)", 150)
    app.shot("cuts-pick")
    app.ev("()=>editorDesk.action({tool:'movie',op:'seek',at:3.5})")
    watch(app)
    p.keyboard.press("Space")
    app.wait("()=>farthest>3.6", 15)
    app.wait("()=>Math.round(editorDesk.context().at*30)===105", 15)
    p.keyboard.press("Enter")
    app.wait("n=>editorDesk.context().clipCount===n", 10, len(before["clips"]) + 2)
    halves = sorted(c["at"] for c in app.data()["clips"] if c["kind"] == "video")
    check(halves == [0, 105], halves)
    check(app.ev("document.activeElement.className") == "tool-now" and at(app) == 150, "The next cut is ready after a split")
    app.shot("cuts-one")
    p.keyboard.press("Control+z")
    check(app.data() == before, "One Ctrl+Z restores the edit exactly")
    check(p.locator(".tool-mark").count() == len(found) and now.is_visible(), "Undo keeps Find cuts open with every mark")

    every = p.locator(".tool-bar .commit")
    check(every.get_attribute("aria-label") == every.inner_text().strip() == f"Split at all {len(sure)} sure cuts", every.inner_text())
    every.click()
    app.wait("n=>editorDesk.context().clipCount===n", 10, len(before["clips"]) + 2 * len(sure))
    pieces = [c for c in app.data()["clips"] if c["kind"] == "video"]
    check(app.ev("document.activeElement.innerText.trim()") == "Undo", "Undo is next")
    starts = sorted(c["at"] for c in pieces)
    check(starts[:4] == [0, 60, 105, 150], starts)
    check(sum(c["n"] for c in pieces) == 270, "Splitting never removes a frame")
    app.shot("cuts-all")
    p.locator("#movieUndo").click()
    check(app.data() == before and now.is_visible(), "The toolbar Undo restores every split and keeps Find cuts open")
    p.locator(".tool-mark").nth(1).click()
    check(at(app) == 105, "Pressing a mark goes to it")
    mapping(app)
    p.keyboard.press("Escape")
    check(app.ev("document.activeElement.dataset.item") == app.video() and not p.locator(".tool-bar").count(), "Escape closes it and returns to the clip")

    # The menu key, the toolbar and the command menu all lead here.
    p.keyboard.press("Shift+F10")
    p.wait_for_timeout(900)
    p.locator("[role=menu] [role=menuitem]", has_text="Find cuts").wait_for()
    p.keyboard.press("Escape")
    p.locator("#movieCuts").click()
    bar(app)
    check(app.jobs()[0]["id"] == job["id"], "A finished search is reused")
    p.locator(".tool-shut").click()
    for words, name in (("find cuts", "Find cuts in this clip"), ("check this file", "Check this file"), ("versions", "Make versions")):
        p.keyboard.press("Control+k")
        p.keyboard.type(words)
        p.wait_for_timeout(200)
        check(name in p.locator("#askMenu").inner_text(), ("Command menu", words))
        p.keyboard.press("Escape")
        p.keyboard.press("Escape")
        app.ev("()=>{document.activeElement.blur();editorDesk.open()}")
    return [c["time"] for c in found]


def unsure(app, light):
    """Marks the tool doubts are shown apart and are never part of the one-press split."""
    p = app.page
    app.open_movie(session("Light", light, 6))
    before = app.data()
    app.menu("Find cuts")
    bar(app)
    found = app.jobs()[0]["result"]["cuts"]
    print("Unsure", json.dumps(found), flush=True)
    sure = [c for c in found if c["sure"]]
    check([c["time"] for c in sure] == [4] and len(found) > len(sure), found)
    p.locator(".tool-now").focus()
    p.keyboard.press("Home")
    p.wait_for_timeout(300)
    app.shot("cuts-unsure")
    text = p.locator(".tool-now").inner_text()
    check("?" in text and "Not sure." in text and "zoom" in text, ("Doubt is written, with a reason", text))
    p.locator(".tool-bar button", has_text="Not a cut").click()
    check(p.locator(".tool-mark.maybe").count() == len(found) - 2, "A rejected mark leaves the count")
    p.keyboard.press("Escape")
    app.menu("Find cuts")
    bar(app)
    p.locator(".tool-bar .commit").click()
    app.wait("()=>editorDesk.context().clipCount===2")
    check(sorted(c["at"] for c in app.data()["clips"]) == [0, 120], "Only the sure cut is split")
    # A doubtful mark takes its own decision.
    p.locator(".tool-now").focus()
    p.keyboard.press("Home")
    p.locator(".tool-bar button", has_text="Split here").click()
    app.wait("()=>editorDesk.context().clipCount===3")
    app.shot("cuts-unsure-split")
    for _ in range(2):
        p.keyboard.press("Control+z")
    check(app.data() == before, "Each decision is one undo")
    p.keyboard.press("Escape")
    p.keyboard.press("Escape")
    # A panel opened while the tool is starting stays where the person put it.
    app.ev("async id=>{const late=toolDesk.findCuts(id);await editorDesk.queue();await late;}", app.video())
    check(app.ev("document.querySelector('#utility').dataset.panel") == "movie-queue", "A late panel covered the open one")
    p.keyboard.press("Escape")
    p.locator(".tool-shut").click()


def looks(app):
    """Every theme, a small window and reduced motion, with nothing cut off."""
    p = app.page
    issues = []
    size = p.viewport_size

    def row(key):
        app.ev("editorDesk.queue()")
        p.locator("#movieQueueList button[data-task^='" + key + "-']").first.click()

    def chooser():
        row("versions")
        p.locator("[data-task=other]").click()
        p.locator(".tool-framing").first.wait_for()

    def marks():
        app.ev("panels.hide(false)")
        app.menu("Find cuts")
        bar(app)
        p.locator(".tool-now").focus()
        p.keyboard.press("ArrowRight")
    screens = {"cuts": marks, "queue": lambda: app.ev("editorDesk.queue()"), "versions": lambda: row("versions"), "choose": chooser, "check": lambda: row("check")}
    for theme in ("dark", "light", "obsidian"):
        for reduced in (False, True):
            p.emulate_media(reduced_motion="reduce" if reduced else "no-preference")
            app.ev("t=>{state.settings.appearance.theme=t;applyLayout();}", theme)
            for key, open_it in screens.items():
                open_it()
                p.wait_for_timeout(250)
                issues += app.ev("""k=>{
                  const out=[],host=document.querySelector(k==='cuts'?'.tool-bar':'#utility'),r=host.getBoundingClientRect(),name=k+' '+innerWidth;
                  if(r.left<-1||r.top<-1||r.right>innerWidth+1||r.bottom>innerHeight+1)out.push([name,'outside the window',r.toJSON()]);
                  if(k!=='cuts')for(const s of ['#recordButton','#streamButton','#windowClose','#windowMinimize','#windowMaximize']){
                   const b=document.querySelector(s)?.getBoundingClientRect();if(b?.width&&b.bottom>r.top&&b.top<r.bottom&&b.right>r.left&&b.left<r.right)out.push([name,'covers '+s]);}
                  const box=k==='cuts'?host:document.querySelector('#panelContent');if(box.scrollWidth>box.clientWidth+1)out.push([name,'too wide',box.scrollWidth,box.clientWidth]);
                  const go=k==='choose'&&host.querySelector('.commit').getBoundingClientRect();if(go&&(go.bottom>r.bottom||!document.elementFromPoint(go.left+5,r.bottom-4)?.closest('.tool-foot,#utility')||document.elementFromPoint(go.left+20,r.bottom-5)?.closest('.tool-place')))out.push([name,'Make is out of sight']);
                  for(const d of document.querySelectorAll('svg path'))if(!/^[Mm]/.test(d.getAttribute('d')||''))out.push([name,'blank icon',d.getAttribute('d')]);
                  for(const e of host.querySelectorAll('p,small,li,button,span,h3,summary')){if(!e.offsetParent)continue;
                   if(parseFloat(getComputedStyle(e).fontSize)<11.9)out.push([name,'small text',e.textContent.slice(0,30),getComputedStyle(e).fontSize]);
                   if(e.matches('button')&&!e.getAttribute('aria-label')&&!e.textContent.trim())out.push([name,'no name']);
                   if(e.matches('button')&&e.scrollWidth>e.clientWidth+1)out.push([name,'clipped',e.textContent]);
                   const seen=e.matches('button')&&e.querySelector('.action-label')?.textContent.trim();
                   if(seen&&!e.getAttribute('aria-label').toLowerCase().includes(seen.toLowerCase()))out.push([name,'spoken name differs',seen,e.getAttribute('aria-label')]);}
                  return out;}""", key)
                if not reduced:
                    app.shot(f"look-{key}-{theme}-{app.ev('innerWidth')}")
                if key == "cuts":
                    p.locator(".tool-shut").click()
    p.emulate_media(reduced_motion="no-preference")
    app.ev("()=>{state.settings.appearance.theme='dark';applyLayout();}")
    check(not issues, issues[:12])
    return size


def export(app, seconds=180):
    app.ev("editorDesk.exportMovie()")
    app.wait("()=>document.querySelector('[aria-label=\"Start export\"]')&&!document.querySelector('[aria-label=\"Start export\"]').disabled", 60)
    done = app.ev("async()=>(await native('studio_movie',{action:'watch'})).jobs.length")
    app.page.click("[aria-label='Start export']")
    app.wait("async n=>{const j=(await native('studio_movie',{action:'watch'})).jobs;return j.length>n&&j[0].status==='done'}", seconds, done)
    job = app.ev("async()=>(await native('studio_movie',{action:'watch'})).jobs[0]")
    app.page.locator("button[data-task='check-" + job["id"] + "']").wait_for()
    return job


def row(app, key, job):
    app.ev("editorDesk.queue()")
    return app.page.locator("button[data-task='" + key + "-" + job["id"] + "']")


def changed(app, job):
    """A file that was damaged or replaced after the export, then put back."""
    p, source = app.page, Path(job["result"]["path"])
    original, stamp = source.read_bytes(), source.stat()
    try:
        source.write_bytes(original + b"\0" * 64)
        row(app, "check", job).click()
        app.wait("()=>document.querySelector('.tool-sheet')?.innerText.includes('changed after the check')", 20)
        check(p.locator("[data-task=again]").inner_text().strip() == "Check again" and not p.locator(".tool-finding").count(), "An old result is not offered as a new one")
        app.shot("check-old")
        source.write_bytes(b"\0\0\0 ftypisom" + bytes(9000))
        row(app, "versions", job).click()
        first = app.ev("()=>{document.querySelector('[data-task=go]').click();return document.querySelector('.tool-busy').innerText}")
        check("Starting" in first and "Cancel" in first, first)
        p.locator("[data-task=again]").wait_for(timeout=60000)
        text = p.locator(".tool-sheet").inner_text()
        check("This export is damaged and cannot be opened. Export it again." in text and "Export again" in text, text)
        p.locator(".tool-more summary").click()
        app.shot("versions-damaged")
        shown = json.dumps(app.jobs()) + p.locator(".tool-sheet").inner_text()
        check(str(Path.home()).split("\\")[-1] not in shown and job["id"] + "\\" not in shown, "A message holds a path")
        check(app.ev("()=>{const b=document.querySelector('#panelContent');return b.scrollWidth<=b.clientWidth+1}"), "A long message is cut off")
        check("Versions failed" in row(app, "versions", job).inner_text(), "The list says it failed")
    finally:
        source.write_bytes(original)
        os.utime(source, ns=(stamp.st_atime_ns, stamp.st_mtime_ns))


def finished(app):
    """Check one export and make two versions of it, from the Exports panel."""
    p = app.page
    job = export(app)
    source = Path(job["result"]["path"])
    original = file_hash(source)
    button = p.locator("button[data-task='check-" + job["id"] + "']")
    check(button.locator("path").first.get_attribute("d").startswith("M"), "The check icon is drawn")
    button.click()
    finding = p.locator(".tool-finding").first
    finding.wait_for(timeout=90000)
    p.locator(".tool-more summary").last.click()
    text = p.locator(".tool-sheet").inner_text()
    app.shot("check")
    print("Check\n" + text, flush=True)
    check("Silent for 2 seconds" in text and "Not checked" in text and "lip sync" in text and "\u2713" not in text, text)
    # A finding plays the timeline from just before it, then rests on it.
    app.ev("()=>editorDesk.action({tool:'movie',op:'seek',at:0})")
    watch(app)
    finding.click()
    app.wait("()=>farthest>1.5", 15)
    app.wait("()=>Math.round(editorDesk.context().at*30)===30", 25)
    # After an edit the export itself is played, and Done returns.
    app.ev("()=>editorDesk.action({tool:'movie',op:'seek',at:5})")
    app.ev("clip=>editorDesk.action({tool:'movie',op:'split',clip,at:5})", app.video())
    finding.click()
    app.wait("()=>document.querySelector('.movie-proof-content video')?.currentTime>.2", 20)
    app.shot("check-play")
    p.locator("[aria-label='Close preview']").click()
    finding.wait_for()
    app.ev("()=>editorDesk.action({tool:'movie',op:'undo'})")
    finding.focus()
    p.keyboard.press("Escape")
    p.wait_for_timeout(400)
    check(app.ev("document.activeElement.dataset.task") == "check-" + job["id"], "Escape goes back to the button in Exports")
    check("thing" in button.inner_text() and "18.5" in button.locator("path").first.get_attribute("d"), "A problem is not shown with a tick")
    changed(app, job)

    row(app, "versions", job).click()
    p.locator("[data-task=other]").click()
    check(p.locator(".tool-place input:checked").evaluate_all("b=>b.map(x=>x.value)") == ["youtube-1080p", "vertical"], "The last choices are ticked")
    check(p.locator("[data-task=framing]").input_value() == "blur" and "Nothing is cut off" in p.locator(".tool-framing").inner_text(), "Nothing is cut off unless a person asks")
    p.locator("[data-task=framing]").select_option("fill")
    check("68% of the picture is cut off" in p.locator(".tool-framing").inner_text(), p.locator(".tool-framing").inner_text())
    app.wait("()=>{const c=document.querySelector('.tool-framing canvas'),d=c.getContext('2d');try{return d.getImageData(30,50,1,1).data.some((v,i)=>i<3&&v>0)}catch{return true}}", 20)
    app.shot("versions-choose")
    p.locator(".tool-place input[value='youtube-1080p']").uncheck()
    p.locator(".tool-place input[value='podcast']").check()
    go = p.locator("[data-task=go]")
    check(go.get_attribute("aria-label") == go.inner_text().strip() == "Make 2 versions", go.inner_text())
    before = len(app.jobs())
    go.click()
    app.wait("n=>toolDesk.jobs().length>n", 60, before)
    ended = app.wait("()=>{const j=toolDesk.jobs().filter(j=>j.tool==='versions').at(-1);return j&&!['queued','running'].includes(j.status)&&j}", 600)
    check(ended["status"] == "done", ended["error"])
    p.locator(".tool-version").first.wait_for()
    p.wait_for_timeout(1500)
    app.shot("versions")
    text = p.locator(".tool-sheet").inner_text()
    print("Versions\n" + text, flush=True)
    check("68% of the picture is cut off" in text and "master" not in text.lower() and "Checked:" not in text, text)
    made = app.jobs()[0]
    check(made["status"] == "done" and not made["result"]["failed"] and len(made["result"]["files"]) == 2, made)
    folder = app.out / "logiccut-jobs" / made["id"]
    check(not (folder / "work").exists() and sorted(f.name for f in (folder / "files").iterdir()) == sorted(f["name"] for f in made["result"]["files"]), "Only the finished files stay")
    for f in made["result"]["files"]:
        info = json.loads(subprocess.run(["ffprobe", "-v", "error", "-show_entries", "stream=codec_type,width,height:format=duration", "-of", "json",
                                          str(folder / "files" / f["name"])], capture_output=True, check=True, timeout=60).stdout)
        kinds = {s["codec_type"]: s for s in info["streams"]}
        check(abs(float(info["format"]["duration"]) - 9) < .2, info)
        check(file_hash(folder / "files" / f["name"]) == f["sha256"], "The recorded hash is the file's")
        if f["label"] == "Vertical short":
            check((kinds["video"]["width"], kinds["video"]["height"]) == (1080, 1920) and "audio" in kinds, info)
        else:
            check(list(kinds) == ["audio"], info)
    # Watch one in the viewer, and come back.
    p.locator("[data-task^='play-" + made["id"] + "']").first.click()
    app.wait("()=>document.querySelector('.movie-proof-content video')?.currentTime>.3", 30)
    app.shot("versions-play")
    p.locator("[aria-label='Close preview']").click()
    p.locator(".tool-version").first.wait_for()
    check(file_hash(source) == original, "The export changed")
    text = json.dumps(app.jobs())
    check(str(app.out).replace("\\", "\\\\") not in text and "grant" not in text, "A result shows a private path")
    check(str(app.out).replace("\\", "\\\\") not in (folder / "record.json").read_text(encoding="utf-8"), "The saved record holds a path")
    # A version that was cut short on the disk is not offered.
    version = folder / "files" / made["result"]["files"][0]["name"]
    whole = version.read_bytes()
    version.write_bytes(whole[:5000])
    refused = app.ev("""async id=>{try{await native('studio_tool',{action:'look',args:{id,index:0},project:{id:projectDesk.summary().id,open:projectDesk.windowTicket()}});return ''}catch(e){return String(e)}}""", made["id"])
    version.write_bytes(whole)
    check("damaged" in refused, refused)
    used = record(app.out, made["id"])
    print("Used", used["peak_memory"] // 1048576, "MB,", used["processes"], "programs,", round(used["seconds"], 1), "s", flush=True)
    app.scenes = app.ev("()=>projectDesk.summary().id")
    return job


def late(app, long):
    """A silent export. Stop its versions after the first is finished, with a search waiting behind."""
    p = app.page
    app.ev("()=>projectDesk.open(null,null,'Quiet')")
    app.quiet = app.open_movie(session("Quiet", long, 9))
    job = export(app)
    made = app.ev("async()=>(await native('studio_movie',{action:'watch'})).jobs[0].made")
    check(made["silent"] is True, made)
    row(app, "versions", job).click()
    podcast = p.locator(".tool-place input[value=podcast]")
    podcast.wait_for()
    check(podcast.is_disabled() and "This export is silent" in p.locator(".tool-places").inner_text(), "Podcast sound is offered for a silent export")
    p.locator("[data-task=go]").click()
    started, tools = running(app, "versions")
    p.locator("#panelClose").click()
    # What is in front is named, and one press away.
    app.menu("Find cuts")
    app.wait("()=>/Waiting for versions of Quiet/.test(document.querySelector('.tool-bar')?.innerText||'')", 20)
    app.shot("cuts-waiting")
    p.locator(".tool-bar button", has_text="Show it").click()
    p.locator("[data-task=stop]").wait_for()
    app.ev("()=>document.querySelector('.tool-shut').click()")
    app.wait("()=>/^Vertical short: /.test(document.querySelector('.tool-busy .tool-line')?.textContent||'')", 400)
    p.locator("[data-task=stop]").click()
    app.wait("id=>toolDesk.jobs().find(j=>j.id===id)?.status==='cancelled'", 20, started["id"])
    gone(tools, started["id"])
    kept = empty(app.out, started["id"])
    check(len(kept) == 1, ("The finished version is kept", kept))
    file = app.out / "logiccut-jobs" / started["id"] / "files" / kept[0]
    ff("-xerror", "-i", file, "-f", "null", "-")
    info = subprocess.run(["ffprobe", "-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", str(file)], capture_output=True, text=True, check=True, timeout=60)
    check(abs(float(info.stdout) - 9) < .2, info.stdout)
    p.locator(".tool-version").wait_for()
    text = p.locator(".tool-sheet").inner_text()
    app.shot("versions-partly")
    check("What was already finished is kept" in text and "1 of 2 versions made" in text, text)
    p.locator("[data-task=back]").click()
    label = p.locator("button[data-task='versions-" + job["id"] + "']")
    check(label.inner_text().strip() == "1 of 2 versions made", label.inner_text())
    p.locator("#panelClose").click()
    # The search goes on by itself, and its message leads to it.
    p.locator("#toast .toast-show").wait_for(timeout=240000)
    check("Cuts in Long take.mp4 are ready" in p.locator("#toast").inner_text(), p.locator("#toast").inner_text())
    p.locator("#toast .toast-show").click()
    app.wait("()=>/No cuts/.test(document.querySelector('.tool-bar')?.innerText||'')", 30)
    p.locator(".tool-shut").click()
    print("Stopped late with", kept, flush=True)
    return job


def unsaved(engine, exe, out, path, project, job):
    """The drive refuses the last save. The versions are still there after a forced stop."""
    with App(exe, out, engine, path) as app:
        p = app.page
        app.reopen(project)
        row(app, "versions", job).click()
        p.locator("[data-task=other]").click()
        p.locator(".tool-place input[value=vertical]").uncheck()
        p.locator("[data-task=go]").click()
        started, _ = running(app, "versions")
        folder = out / "logiccut-jobs" / started["id"]
        # Python opens it without leave to replace it, as a scanner can.
        with open(folder / "record.json", "rb"):
            p.locator(".tool-sheet [role=alert]").wait_for(timeout=400000)
            text = p.locator(".tool-sheet").inner_text()
            app.shot("versions-unsaved")
            check("cannot save this result yet" in text and "before you close Studio" in text, text)
            app.child.kill()
            app.child.wait(timeout=15)
        check(record(out, started["id"])["status"] == "running", "The save was blocked")
    with App(exe, out, engine, path) as app:
        app.reopen(project)
        now = next(j for j in app.jobs() if j["id"] == started["id"])
        check(now["status"] == "done" and len(now["result"]["files"]) == 1, now)
        made = now["result"]["files"][0]
        check(file_hash(folder / "files" / made["name"]) == made["sha256"], "The version is whole")
        check(record(out, started["id"])["status"] == "done" and not (folder / "work").exists(), "The result is saved now")
        row(app, "versions", job).click()
        app.wait("()=>document.querySelectorAll('.tool-version').length===2", 20)
        check(not app.errors, app.errors)
        app.close()
    print("Recovered", made["name"], flush=True)


def cancel(app, job):
    """Start a 4K version, then stop it part way. What was made before stays in reach."""
    p = app.page
    row(app, "versions", job).click()
    p.locator("[data-task=other], .tool-place").first.wait_for()
    kept = p.locator(".tool-version").count()
    if not p.locator(".tool-place").count():
        p.locator("[data-task=other]").click()
    for name in ("youtube-4k", "youtube-1080p", "vertical"):
        p.locator(f".tool-place input[value='{name}']").check()
    p.locator("[data-task=go]").click()
    started, tools = running(app, "versions")
    app.wait("()=>/%/.test(document.querySelector('.tool-busy .tool-line')?.textContent||'')", 60)
    app.wait("()=>/so far/.test(document.querySelector('.tool-busy').innerText)", 20)
    check("You can close this and keep editing." in p.locator(".tool-busy").inner_text(), "Say that work can go on")
    app.shot("versions-running")
    p.locator("[data-task=stop]").click()
    app.wait("id=>toolDesk.jobs().find(j=>j.id===id)?.status==='cancelled'", 20, started["id"])
    gone(tools, started["id"])
    check(not app.tools(), "Cancel left a program running")
    made = empty(app.out, started["id"])
    app.wait("n=>document.querySelectorAll('.tool-version').length===n", 10, kept + len(made))
    app.shot("cancelled")
    if kept:
        check("See versions" in row(app, "versions", job).inner_text(), "Earlier versions are still in reach after a cancel")
    print("Cancelled", len(tools), "programs ended,", len(made), "finished versions kept", flush=True)


def switch(app, long, job):
    """The search for A finishes while B is open."""
    p = app.page
    app.ev("()=>projectDesk.open(null,null,'Not the owner')")
    app.open_movie(session("Another", long, 60))
    check(not app.ev("async()=>(await native('studio_movie',{action:'watch'})).jobs"), "An export is listed in another project")
    app.ev("editorDesk.queue()")
    p.wait_for_timeout(600)
    check(not p.locator("#movieQueueList [data-task^=check-]").count(), "Another project's export has no buttons here")
    for ask in ({"tool": "check", "export": job["id"]}, {"tool": "versions", "export": job["id"], "settings": {"places": ["square"], "framing": "fit"}}):
        refused = app.ev("""async args=>{try{await native('studio_tool',{action:'start',args,project:{id:projectDesk.summary().id,open:projectDesk.windowTicket()}});return ''}catch(e){return String(e)}}""", ask)
        check("another project" in refused, refused)
    p.keyboard.press("Escape")
    app.ev("()=>projectDesk.open(null,null,'Project A')")
    a = app.open_movie(session("Long", long, 60))
    app.menu("Find cuts")
    started, _ = running(app, "shots")
    app.shot("cuts-running")
    app.ev("()=>projectDesk.open(null,null,'Project B')")
    b = app.open_movie(session("Other", long, 60))
    check(a != b and record(app.out, started["id"])["status"] == "running", "B opened while the job for A was running")
    seen = []
    until = time.monotonic() + 240
    while record(app.out, started["id"])["status"] == "running":
        check(time.monotonic() < until, "The search did not finish")
        seen += app.jobs() + app.ev("()=>toolDesk.jobs()")
        p.wait_for_timeout(200)
    p.wait_for_timeout(1200)
    done = record(app.out, started["id"])
    check(done["status"] == "done" and done["project"] == a, done["status"])
    check(not seen and not app.jobs() and not app.ev("()=>toolDesk.jobs()"), "B never sees the job")
    check(app.data()["title"] == "Other" and len(app.data()["clips"]) == 1, "B is unchanged")
    check("Long take" not in (p.locator("#toast").inner_text() if p.locator("#toast").is_visible() else ""), "B gets no message about A")
    refused = app.ev("""async id=>{const out=[];for(const action of ['cancel','retry','save'])try{
        await native('studio_tool',{action,args:{id,index:0},project:{id:projectDesk.summary().id,open:projectDesk.windowTicket()}});out.push(action);}catch{}return out;}""", started["id"])
    check(not refused, refused)
    app.reopen(a)
    app.menu("Find cuts")
    app.wait("()=>/No cuts/.test(document.querySelector('.tool-bar')?.innerText||'')", 30)
    check([j["id"] for j in app.jobs()] == [started["id"]] and app.jobs()[0]["status"] == "done", "A has its result")
    app.shot("switched-back")
    print("Switched", round(done["seconds"], 1), "s", flush=True)
    return a


def reopened(app, project, job):
    p = app.page
    app.reopen(project)
    now = next(j for j in app.jobs() if j["id"] == job["id"])
    check(now["status"] == "interrupted" and now["error"].startswith("Studio closed"), now)
    empty(app.out, job["id"])
    return p


def run(root, exe, only, path=None):
    root.mkdir(parents=True, exist_ok=True)
    out = Path(tempfile.mkdtemp(prefix="tools-", dir=root))
    print(out, flush=True)
    shots, sound, long, light = clips(out)
    originals = {f: file_hash(f) for f in (shots, sound, long, light)}
    with sync_playwright() as engine:
        with App(exe, out, engine, path) as app:
            if only == "jobs":
                app.scenes = app.open_movie(session("Scenes", shots, 9, sound))
                job = export(app)
            else:
                unsure(app, light)
                cuts(app, shots, sound)
            if only in (None, "tools"):
                job = finished(app)
            if only is None:
                looks(app)
                small(app)
            if only not in ("cuts", "tools"):
                cancel(app, job)
                quiet = late(app, long)
                switch(app, long, job)
            check(not app.errors, app.errors)
            app.close()
        if only not in ("cuts", "tools"):
            unsaved(engine, exe, out, path, app.quiet, quiet)
            restart(engine, exe, out, long, path, app.scenes, job)
    check(all(file_hash(f) == h for f, h in originals.items()), "An original changed")
    tidy(out)
    print("Tool jobs verified", out, flush=True)


def tidy(folder):
    """A run that passed leaves its pictures and nothing else. The recordings and versions take gigabytes.

    A run that failed never comes here, so all of it stays to be looked at.
    """
    for file in folder.iterdir():
        try:
            if file.is_dir():
                shutil.rmtree(file, ignore_errors=True)
            elif file.suffix != ".png":
                file.unlink()
        except OSError:
            # Windows still holds it.
            pass


def small(app):
    """The smallest supported window."""
    cdp = app.page.context.new_cdp_session(app.page)
    cdp.send("Emulation.setDeviceMetricsOverride", {"width": 940, "height": 500, "deviceScaleFactor": 1, "mobile": False})
    try:
        app.page.wait_for_timeout(400)
        looks(app)
    finally:
        cdp.send("Emulation.clearDeviceMetricsOverride")
        app.page.wait_for_timeout(300)


def restart(engine, exe, out, long, path, scenes, job_before):
    """Close Studio during a job, then end it by force during another."""
    with App(exe, out, engine, path) as app:
        app.ev("()=>projectDesk.open(null,null,'Interrupted')")
        project = app.open_movie(session("Long", long, 60))
        app.menu("Find cuts")
        job, tools = running(app, "shots")
        app.close()
        gone(tools, job["id"])
    with App(exe, out, engine, path) as app:
        # An export and its versions are still there, together.
        app.reopen(scenes)
        button = row(app, "versions", job_before)
        app.wait("()=>[...document.querySelectorAll('#movieQueueList [data-task^=versions-]')].some(b=>b.textContent.includes('versions'))", 20)
        app.shot("restarted")
        text = app.page.locator("#movieQueueList").inner_text()
        check("appear here" not in text and app.page.locator("#movieQueueList [data-task^=save], #movieQueueList [aria-label^='Save a copy']").count() >= 1, text)
        if app.ev("()=>toolDesk.jobs().some(j=>j.result?.files?.length)"):
            button.click()
            files = app.page.locator(".tool-version")
            files.first.wait_for()
            old = next(j for j in app.jobs() if j["bytes"])
            app.page.locator("[data-task='remove-" + old["id"] + "']").click()
            check(app.ev("document.activeElement.textContent.trim()") == "Keep", "Removing asks first")
            app.page.locator("[data-task='remove-" + old["id"] + "']").click()
            app.wait("id=>!toolDesk.jobs().some(j=>j.id===id)", 20, old["id"])
            check(not (out / "logiccut-jobs" / old["id"]).exists(), "Remove takes the files away")
        p = reopened(app, project, job)
        app.menu("Find cuts")
        second, tools = running(app, "shots")
        check(second["id"] != job["id"], "Every attempt has its own folder")
        app.child.kill()
        app.child.wait(timeout=15)
        gone(tools, second["id"])
        check(record(out, second["id"])["status"] == "running", "Studio had no time to write")
    with App(exe, out, engine, path) as app:
        p = reopened(app, project, second)
        again = app.ev("""async id=>(await native('studio_tool',{action:'retry',args:{id},project:{id:projectDesk.summary().id,open:projectDesk.windowTicket()}})).id""", second["id"])
        until = time.monotonic() + 240
        while record(out, again)["status"] in ("queued", "running"):
            check(time.monotonic() < until, "The second try did not finish")
            p.wait_for_timeout(200)
        check(record(out, again)["status"] == "done", record(out, again)["error"])
        # Results of exports from an earlier run are still in the Exports panel of their own project.
        check(not app.errors, app.errors)
        app.close()
    print("Restarted twice", flush=True)


def packaged(root, exe):
    """A folder laid out like the download, away from the source. PATH has no FFmpeg and no tool.

    Studio's own movie worker needs Python. The download carries its own copy; here it is this one.
    """
    app = Path(tempfile.mkdtemp(prefix="package-", dir=root))
    (app / "bin").mkdir()
    (app / "scripts").mkdir()
    (app / "obs-runtime/bin/64bit").mkdir(parents=True)
    # Marks the folder as an installed app. Test mode never loads it.
    (app / "obs-runtime/bin/64bit/obs.dll").write_bytes(b"")
    shutil.copy2(exe, app)
    for name in TOOLS:
        shutil.copy2(exe.parent / name, app / "bin")
    for name in ("ffmpeg", "ffprobe"):
        shutil.copy2(Path(shutil.which(name)).resolve(), app / "bin" / (name + ".exe"))
    for name in ("studio_movie.py", "studio_movie_exchange.py"):
        shutil.copy2(ROOT / "scripts" / name, app / "scripts")
    check(not app.is_relative_to(ROOT), "Choose --out outside the source folder")
    python = Path(sys.executable).parent
    path = os.pathsep.join([str(Path(os.environ["SystemRoot"]) / "System32"), str(python)])
    check(not any(shutil.which(n, path=path) for n in ("ffmpeg", "ffprobe", *TOOLS)), "PATH still offers a tool")
    return app / exe.name, path


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--exe", type=Path, default=Path(os.environ.get("LOGICCUT_VERIFY_EXE", ROOT / "target/debug/logiccut-studio.exe")))
    parser.add_argument("--only", choices=["cuts", "tools", "jobs"], help="Only find and split cuts, also check and make versions, or only cancel, switch and restart")
    parser.add_argument("--packaged", action="store_true", help="Run all three tools from a folder laid out like the download, with no FFmpeg or tool on PATH")
    args = parser.parse_args()
    check(os.name == "nt" and args.exe.is_file(), "Use a Windows build of Studio.")
    base = args.out.resolve()
    base.mkdir(parents=True, exist_ok=True)
    if args.packaged:
        exe, path = packaged(base, args.exe.resolve())
        run(base, exe, "tools", path)
        shutil.rmtree(exe.parent, ignore_errors=True)
    else:
        run(base, args.exe.resolve(), args.only)
