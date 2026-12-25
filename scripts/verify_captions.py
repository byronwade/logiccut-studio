"""Make captions in the real Windows app, on generated speech.

Real speech needs a Python with faster-whisper (LOGICCUT_PYTHON) and a model on
this PC. Cancel, restart and project switches use the crate's own stand-in
engine, which hears one word for each beep, so they take the same time each run.
Everything lives in a new folder under --out. Nothing is downloaded.
"""
import argparse
import json
import os
import re
import shutil
import subprocess
import tempfile
import time
import wave
from contextlib import contextmanager
from pathlib import Path

from playwright.sync_api import sync_playwright

import verify_tool_jobs as jobs
from verify_movie import check, ff, file_hash

ROOT = Path(__file__).resolve().parents[1]
CRATE = ROOT / "crates/media-transcript"
PANEL = "document.querySelector('.cap-panel')"
# On a busy PC everything takes longer. This stretches every wait and changes no check.
PATIENCE = float(os.environ.get("LOGICCUT_VERIFY_PATIENCE", "1"))
VIEW = "()=>document.querySelector('.cap-main')?.dataset.view||''"


def speak(out, text, voice, name):
    source, wav, words = out / (name + ".txt"), out / (name + ".wav"), out / (name + ".tsv")
    source.write_text(text, encoding="utf-8")
    subprocess.run(["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", str(CRATE / "tests/speak.ps1"),
                    "-Text", str(source), "-Voice", voice, "-Wav", str(wav), "-Words", str(words)], check=True)
    return wav


def length(wav):
    with wave.open(str(wav)) as w:
        return w.getnframes() / w.getframerate()


def film(out, name, sound, size="1280x720", rate="30", extra="anull"):
    """A moving picture with this sound."""
    made = out / "takes" / name  # Studio links only what is in this folder without asking.
    ff("-f", "lavfi", "-i", f"gradients=s={size}:r={rate}:c0=0x27424f:c1=0x9a6b3f:speed=.01:seed=4", "-i", sound, "-af", extra,
       "-shortest", "-c:v", "libx264", "-preset", "ultrafast", "-crf", "26", "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "128k", made)
    return made


def beeps(out, name, seconds, every=1.5, on=.4):
    made = out / "takes" / name  # Studio links only what is in this folder without asking.
    ff("-f", "lavfi", "-i", "color=c=0x30445a:s=640x360:r=30", "-f", "lavfi", "-i", f"aevalsrc=if(lt(mod(t\\,{every})\\,{on})\\,.3*sin(2*PI*440*t)):s=16000",
       "-t", str(seconds), "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac", made)
    return made


def movie(name, clips, width=1280, height=720, fps=30, seconds=30, extra=()):
    return {"name": name, "width": width, "height": height, "fps": fps, "duration": seconds, "markers": [],
            "layers": [*extra, {"name": "Picture", "role": "picture", "clips": [c if isinstance(c, dict) else {"path": str(c)} for c in clips]}]}


class App(jobs.App):
    def __init__(self, *args):
        super().__init__(*args)
        self.page.set_default_timeout(20000 * PATIENCE)

    def wait(self, code, seconds=30, arg=None):
        return super().wait(code, seconds * PATIENCE, arg)

    def make(self):
        """The whole edit, from the toolbar."""
        self.page.locator("#movieCaptions").click()

    def view(self, name, seconds=60):
        try:
            self.wait("n=>document.querySelector('.cap-main')?.dataset.view===n", seconds, name)
        except AssertionError:
            self.shot("stuck")
            raise AssertionError((name, self.ev("[document.querySelector('.cap-panel')?.innerText,document.querySelector('#toast')?.textContent]"), self.jobs(), self.errors)) from None

    def words(self):
        return self.ev("()=>[...document.querySelectorAll('.cap-word')].map(n=>n.textContent)")

    def button(self, name):
        return self.page.locator(".cap-panel").get_by_role("button", name=name, exact=True)

    def captions(self):
        return sorted((c for c in self.data()["clips"] if c["kind"] == "caption"), key=lambda c: c["at"])

    def at(self):
        return self.ev("()=>{const d=editorDesk.serialize();return d.items.find(s=>s.id===d.current).position}")

    def seek(self, frame):
        self.page.locator("#movieTime").click()
        box = self.page.locator("#contextPop input, #utility input, .modal input").locator("visible=true").first
        box.fill(f"{frame}f")
        box.press("Enter")
        self.wait("f=>{const d=editorDesk.serialize();return d.items.find(s=>s.id===d.current).position===f}", 5, frame)

    def place(self):
        self.page.locator(".cap-foot [data-key=go]").click()
        self.wait("()=>/on the timeline/.test(document.querySelector('.cap-note')?.textContent||'')", 60)

    def looks(self, name, themes=("dark", "light", "obsidian")):
        for theme in themes:
            for w, h in ((1440, 900), (940, 500)):
                self.page.set_viewport_size({"width": w, "height": h})
                self.ev("t=>document.documentElement.dataset.theme=t", theme)
                self.shot(f"{name}-{theme}-{w}")
                wide = self.ev("""()=>[...document.querySelectorAll('.cap-panel button,.cap-panel input,.cap-panel p')].filter(n=>n.getClientRects().length&&!n.closest('.cap-words')).filter(n=>{
                 const r=n.getBoundingClientRect(),p=document.querySelector('.cap-panel').getBoundingClientRect();return r.right>p.right+1||r.left<p.left-1}).map(n=>n.textContent||n.placeholder)""")
                check(not wide, ("Cut off", name, theme, w, wide))
        self.ev("document.documentElement.dataset.theme='dark'")
        self.page.set_viewport_size({"width": 1440, "height": 900})


def folder(root, name):
    out = Path(tempfile.mkdtemp(prefix=name + "-", dir=root))
    (out / "takes").mkdir()
    print(out, flush=True)
    return out


def plain(text):
    return re.findall(r"[a-z0-9']+", text.lower())


def wrong(said, heard):
    """Word errors: missing, added or different words."""
    row = list(range(len(heard) + 1))
    for i, a in enumerate(said, 1):
        old, row[0] = row[0], i
        for k, b in enumerate(heard, 1):
            old, row[k] = row[k], min(row[k] + 1, row[k - 1] + 1, old + (a != b))
    return row[-1]


def times(text):
    """Start, end and text of each cue of an SRT or VTT file."""
    number = lambda s: sum(float(v) * f for v, f in zip(s.replace(",", ".").split(":"), (3600, 60, 1)))
    found = re.findall(r"(\d+:\d\d:\d\d[.,]\d+) --> (\d+:\d\d:\d\d[.,]\d+)[^\n]*\n(.*?)(?:\n\n|\Z)", text.replace("\r", ""), re.S)
    return [(number(a), number(b), c.strip()) for a, b, c in found]


def deliver(app, seconds=180):
    """Press the export button of the open panel and return the finished file."""
    app.wait("()=>{const b=document.querySelector('[aria-label=\"Start local export\"]');return b&&!b.disabled}", 60)
    before = app.ev("async()=>(await native('studio_movie',{action:'watch'})).jobs.length")
    app.page.click("[aria-label='Start local export']")
    app.wait("async n=>{const j=(await native('studio_movie',{action:'watch'})).jobs;return j.length>n&&j[0].status==='done'}", seconds, before)
    path = Path(app.ev("async()=>(await native('studio_movie',{action:'watch'})).jobs[0].result.path"))
    app.page.keyboard.press("Escape")
    app.ev("panels.hide(false)")
    return path


def still(video, frame, out):
    ff("-i", video, "-vf", f"select=eq(n\\,{frame})", "-frames:v", "1", out)
    return out


def ink(picture, clean):
    """The box of everything that differs from the picture without captions."""
    from PIL import Image, ImageChops
    a, b = (Image.open(f).convert("L") for f in (picture, clean))
    b = b.resize(a.size)
    diff = ImageChops.difference(a, b).point(lambda v: 255 if v > 48 else 0)
    # A screenshot ends in part of a pixel at each side.
    w, h = a.size
    inner = (w // 100, h // 50, w - w // 100, h - h // 50)
    found = diff.crop(inner).getbbox()
    return found and (found[0] + inner[0], found[1] + inner[1], found[2] + inner[0], found[3] + inner[1]), a.size


def talk(root, exe):
    """Short real speech: words, corrections, search, one undo, files and pictures."""
    out = folder(root, "talk")
    text = (CRATE / "tests/script-main.txt").read_text(encoding="utf-8").splitlines()[0]
    video = film(out, "Workshop talk.mp4", speak(out, text, "Microsoft David Desktop", "one"))
    before = file_hash(video)
    with sync_playwright() as engine:
        with App(exe, out, engine) as app:
            p, frames = app.page, int(length(out / "one.wav") * 30) - 2
            app.open_movie(movie("Lantern", [video], seconds=frames / 30))
            check(not app.captions(), "The edit starts without captions")
            app.make()
            app.view("busy", 20)
            app.view("words", 240)
            heard = app.words()
            errors = wrong(plain(text), plain(" ".join(heard)))
            print("Short speech:", errors, "of", len(plain(text)), "words wrong,", round(app.jobs()[0]["seconds"], 1), "s for", frames / 30, "s", flush=True)
            check(errors <= 6, " ".join(heard))
            check(not app.captions() and not app.ev("editorDesk.context().canUndo||false"), "Listening changes nothing on the timeline")
            # A word leads to the frame where it is said.
            starts = [float(r.split("\t")[0]) for r in (out / "one.tsv").read_text(encoding="utf-8").splitlines()]
            for word, true in (("workshop.", starts[4]), ("camera", next(float(r.split("\t")[0]) for r in (out / "one.tsv").read_text(encoding="utf-8").splitlines() if r.endswith("\tcamera")))):
                p.locator(".cap-word", has_text=re.compile("^" + re.escape(word) + "$")).first.click()
                check(abs(app.at() / 30 - true) < .4, (word, app.at() / 30, true))
            check(p.locator(".cap-word.now").inner_text() == "camera", "The word under the playhead is marked")
            # Keys that cut or remove clips stay away from a word.
            clips = len(app.data()["clips"])
            for key in ("s", "n", "b", "m"):
                p.keyboard.press(key)
            check(len(app.data()["clips"]) == clips and p.locator(".movie-blade").count() == 0, "A letter on a word changes the edit")
            at = app.at()
            p.keyboard.press("Space")
            app.wait("f=>{const d=editorDesk.serialize();return d.items.find(s=>s.id===d.current).position>f}", 5, at + 5)
            p.keyboard.press("Space")
            check( app.ev("document.activeElement.classList.contains('cap-word')"), "Space plays from the word")
            # Correct in place, and cancel a correction.
            p.locator(".cap-word", has_text=re.compile("^lantern")).first.dblclick()
            p.keyboard.type("lamp,")
            p.keyboard.press("Escape")
            check(not any(w.startswith("lamp") for w in app.words()), "Escape keeps the word")
            p.keyboard.press("Enter")
            p.keyboard.type("lampshade sn")
            p.keyboard.press("Enter")
            app.wait("()=>[...document.querySelectorAll('.cap-word.fixed')].some(n=>n.textContent==='lampshade sn')", 5)
            p.keyboard.press("Control+z")
            check(not p.locator(".cap-word.fixed").count(), "Undo takes a correction back")
            p.keyboard.press("Enter")
            p.keyboard.type("lampshade,")
            p.keyboard.press("Enter")
            gone = p.locator(".cap-word").nth(4).inner_text()
            p.locator(".cap-word").nth(4).click()
            p.keyboard.press("Delete")
            check(len(app.words()) == len(heard) - 1 and len(app.data()["clips"]) == clips, "Delete takes out the word and not the clip")
            p.keyboard.press("Control+z")
            check(app.words()[4] == gone, "The word came back")
            p.wait_for_timeout(400)
            # Search: a phrase, and a word that is nearly right.
            find = p.locator(".cap-find input")
            find.fill("small wooden")
            check(p.locator(".cap-word.hit").count() == 2 and p.locator(".cap-word.near").count() == 0, "A phrase is found")
            seen = app.at()
            check(p.locator(".cap-word.on").first.inner_text() == "small" and p.locator(".cap-word.now").inner_text() == "small", ("Search seeks", seen))
            find.fill("mikrophone")
            check(p.locator(".cap-word.near").all_inner_texts() == ["microphone"], "A near match is found and marked")
            check("close" in p.locator(".cap-count").inner_text(), p.locator(".cap-count").inner_text())
            find.fill("zebra")
            check(p.locator(".cap-count").inner_text() == "None", "Nothing is found")
            find.press("Escape")
            app.looks("words")
            # Captions land with one edit and one undo takes them away.
            app.place()
            made = app.captions()
            text_now = " ".join(c["text"].replace("\n", " ") for c in made)
            check(plain(text_now) == plain(" ".join(app.words())), "The captions hold the corrected words")
            check("lampshade" in text_now and all(len(line) <= 42 for c in made for line in c["text"].split("\n")), "Lines are short")
            check(all(c["text"].count("\n") <= 1 and a["at"] + a["n"] <= c["at"] for a, c in zip(made, made[1:])), "Two lines, no overlaps")
            app.shot("placed")
            p.locator("#movieUndo").click()
            check(not app.captions() and len(app.data()["clips"]) == clips and not any(t["name"] == "Captions" for t in app.data()["tracks"]), "One undo removes captions and track")
            p.locator("#movieRedo").click()
            check(len(app.captions()) == len(made), "Redo brings them back")
            # A change by hand is never overwritten without asking.
            p.locator("[data-item='" + made[0]["id"] + "']").first.click()
            p.keyboard.press("Enter")
            area = p.locator("#utility textarea").first
            area.fill("Changed by hand")
            app.wait("()=>editorDesk.serialize().items.some(d=>d.data.clips.some(c=>c.text==='Changed by hand'))", 5)
            hand = app.captions()[0]
            check(abs(hand["w"] - made[0]["w"]) > 5 and abs(hand["y"] + hand["h"] - made[0]["y"] - made[0]["h"]) <= 1, "The box still hugs the words")
            app.ev("panels.hide(false)")
            p.locator(".cap-foot [data-key=go]").click()
            check("Replace" in p.locator(".cap-foot").inner_text() and app.captions()[0]["text"] == "Changed by hand", "It asks first")
            app.shot("asks")
            p.keyboard.press("Enter")
            app.wait("()=>/on the timeline/.test(document.querySelector('.cap-note')?.textContent||'')", 30)
            check([c["text"] for c in app.captions()] == [c["text"] for c in made], "Replaced")
            files(app, out, made)
            styles(app, out)
            check(len(app.captions()) == len(made), "An export without captions took them from the timeline")
            project = app.ev("projectDesk.summary().id")
            check(not app.errors, app.errors)
            app.close()
        with App(exe, out, engine) as app:
            app.reopen(project)
            app.make()
            app.view("words", 30)
            check("lampshade," in app.words() and len(app.jobs()) == 1, "Words and corrections are there after a restart, without listening again")
            check(app.captions(), "The captions are saved with the project")
            app.close()
    check(file_hash(video) == before, "The original changed")


def files(app, out, made):
    """The exported files have the times and words of the timeline."""
    p = app.page
    p.locator(".cap-foot [data-key=srt]").click()
    srt = deliver(app)
    p.locator(".cap-foot [data-key=srt]").click()
    p.locator("[aria-label='Export format']").select_option("vtt")
    vtt = deliver(app)
    check(srt.suffix == ".srt" and vtt.suffix == ".vtt" and vtt.read_text(encoding="utf-8").startswith("WEBVTT"), (srt, vtt))
    for file in (srt, vtt):
        cues = times(file.read_text(encoding="utf-8-sig"))
        check(len(cues) == len(made), (len(cues), len(made)))
        for (a, b, text), c in zip(cues, made):
            check(abs(a - c["at"] / 30) < .002 and abs(b - (c["at"] + c["n"]) / 30) < .002 and text == c["text"], (a, b, text, c["at"], c["n"]))
    print("SRT and VTT match", len(made), "captions", flush=True)


def styles(app, out):
    """Every style looks the same on the picture and in the finished video."""
    p, clean = app.page, None
    p.locator(".cap-foot [data-key=style]").click()
    app.looks("style", ("dark", "light"))
    for style in ("box", "outline", "yellow", "light"):
        if not p.locator(".cap-styles").count():
            p.locator(".cap-foot [data-key=style]").click()
        p.locator(f"[data-key=style-{style}]").click()
        if style != "box":
            app.place()
        else:
            p.locator(".cap-foot [data-key=style]").click()
        c = next(c for c in app.captions() if "\n" in c["text"])
        frame = c["at"] + 3
        if clean is None:
            p.locator(".cap-foot [data-key=go]").click()
            p.locator("[aria-label='Draw captions in the picture']").wait_for()
            p.locator("[aria-label='Draw captions in the picture']").click()
            app.shot("export-clean")
            clean = still(deliver(app), frame, out / "clean.png")
        p.locator(".cap-foot [data-key=go]").click()
        burned = still(deliver(app), frame, out / f"{style}-export.png")
        p.locator(".cap-word").first.click()
        app.seek(frame)
        app.ev("document.querySelector('#toast').hidden=true")
        app.page.locator("#moviePlane").screenshot(path=out / f"{style}-preview.png")
        (a, size), (b, room) = ink(burned, clean), ink(out / f"{style}-preview.png", clean)
        check(a and b, "No captions in the picture")
        a, b = [v / size[i % 2] for i, v in enumerate(a)], [v / room[i % 2] for i, v in enumerate(b)]
        check(all(abs(x - y) < .025 for x, y in zip(a, b)), (style, "preview and video differ", a, b))
        check(a[0] > .02 and a[2] < .98 and a[3] < .97, ("Too close to the edge", a))
    print("Four styles match the exported picture", flush=True)


@contextmanager
def setting(**values):
    """Environment for the next launch. None removes a value."""
    old = {k: os.environ.get(k) for k in values}
    try:
        for k, v in values.items():
            os.environ.pop(k, None) if v is None else os.environ.__setitem__(k, str(v))
        yield
    finally:
        for k, v in old.items():
            os.environ.pop(k, None) if v is None else os.environ.__setitem__(k, v)


def stand_in(exe, delay=0, deaf=100000):
    return setting(LOGICCUT_SPEECH_ENGINE=exe.parent / "examples/beep_engine.exe", BEEP_DELAY_MS=delay, BEEP_LOSES_AFTER=deaf)


def live(app):
    """Wait until the first part is finished and the second has begun."""
    job = app.wait("()=>toolDesk.jobs().find(j=>j.tool==='words'&&j.status==='running'&&j.progress>0)", 90)
    return job, app.tools()


def ended(processes, job):
    import psutil
    check(len(processes) >= 2, "The program and its engine were seen running")
    _, alive = psutil.wait_procs(processes, timeout=10 * PATIENCE)
    check(not alive, ("Programs were left running", alive))


def interrupted(root, exe):
    """Cancel, a project switch, closing Studio and ending it by force, each during a long job."""
    out = folder(root, "jobs")
    long = beeps(out, "Long talk.mp4", 600)
    number = 400
    with stand_in(exe, 4000), sync_playwright() as engine:
        with App(exe, out, engine) as app:
            app.open_movie(movie("Long", [long], seconds=600))
            app.make()
            job, tools = live(app)
            text = app.page.locator(".cap-main").inner_text()
            check(re.search(r"Listening · \d+%", text) and "left" in text, text)
            app.looks("busy", ("dark",))
            app.button("Cancel").click()
            app.view("trouble", 20)
            check("Nothing was changed" in app.page.locator(".cap-main").inner_text() and not app.captions(), "Cancel says what happened")
            ended(tools, job["id"])
            check(not (out / "logiccut-jobs" / job["id"] / "work").exists(), "A cancelled job left files")
            # Asking again does not start by itself after a cancel.
            app.button("Close captions").click()
            app.make()
            app.view("trouble", 20)
            app.button("Listen again").click()
            app.view("busy", 20)
            second, _ = live(app)
            # Another project opens while it listens.
            a = app.ev("projectDesk.summary().id")
            app.ev("()=>projectDesk.open(null,null,'Other')")
            check(not app.page.locator(".cap-panel").count(), "The panel stayed in another project")
            other = beeps(out, "Other talk.mp4", 20, 2.5)
            b = app.open_movie(movie("Other", [other], seconds=20))
            seen = []
            until = time.monotonic() + 120 * PATIENCE
            while jobs.record(out, second["id"])["status"] == "running":
                check(time.monotonic() < until, "It did not finish")
                seen += app.jobs() + app.ev("()=>toolDesk.jobs()")
                time.sleep(.2)
            app.page.wait_for_timeout(1000)
            whole = jobs.record(out, second["id"])["seconds"]
            check(a != b and not seen and not app.captions() and jobs.record(out, second["id"])["status"] == "done", ("The other project saw it", seen))
            for action in ("words", "correct"):
                refused = app.ev("""async([action,id])=>{try{await native('studio_tool',{action,args:{id,edits:{fix:{},add:[]}},project:{id:projectDesk.summary().id,open:projectDesk.windowTicket()}});return ''}catch(e){return String(e)}}""", [action, second["id"]])
                check(refused, "Another project can read these words")
            app.make()
            app.view("words", 60)
            check(len(app.words()) == 8, app.words())
            app.reopen(a)
            app.make()
            app.view("words", 60)
            check(len(app.words()) == number, len(app.words()))
            check(not app.errors, app.errors)
            app.ev("()=>projectDesk.open(null,null,'Closed')")
            closed = app.open_movie(movie("Closed", [long], seconds=600))
            app.make()
            first, tools = live(app)
            app.close()
            ended(tools, first["id"])
        with App(exe, out, engine) as app:
            app.reopen(closed)
            app.make()
            app.view("trouble", 30)
            text = app.page.locator(".cap-main").inner_text()
            check("Studio closed before it finished. What it already heard is kept." in text, text)
            app.looks("carry-on", ("dark",))
            app.button("Carry on").click()
            job, tools = live(app)
            check(job["id"] != first["id"], "Every attempt has its own folder")
            app.child.kill()
            app.child.wait(timeout=15)
            ended(tools, job["id"])
        with App(exe, out, engine) as app:
            app.reopen(closed)
            app.make()
            app.view("trouble", 30)
            app.button("Carry on").click()
            app.view("words", 90)
            check(len(app.words()) == number, len(app.words()))
            last = app.jobs()[0]
            check(last["id"] not in (first["id"], job["id"]) and last["seconds"] < whole - 4, ("Finished parts were not used", last["seconds"], whole))
            check(not list((out / "logiccut-jobs").glob("*/work")), "Old parts stay behind")
            check(not app.errors, app.errors)
            app.close()
    print("Carried on in", round(last["seconds"], 1), "s, the whole took", round(whole, 1), "s", flush=True)


def edits(root, exe):
    """Cuts, speed, frame rates, two microphones, missed places and many clips."""
    out = folder(root, "edits")
    take = beeps(out, "Beeps.mp4", 40, 2, .7)  # Long enough for the tool to list what stays unheard.
    mute = out / "takes/No sound.mp4"
    ff("-i", take, "-an", "-c:v", "copy", mute)
    quiet = film(out, "Quiet.mp4", take, "640x360", extra="volume=0")
    with stand_in(exe, deaf=20), setting(BEEP_SURE=.36), sync_playwright() as engine, App(exe, out, engine) as app:
        p = app.page
        # The pure rules, on made-up words.
        got = app.ev("""()=>{
         const D=captionDesk.model,set=(id,words,x={})=>({id,words,ends:[],missed:[],noisy:[],edits:null,...x});
         const clip=(id,o)=>({id,kind:'video',track:'t',asset:'a',at:0,n:300,src:0,speed:1,...o}),fps=30000/1001;
         const words=[['one',1,1.4,0],['two',3,3.4,0],['three',5,5.4,3],['four',9.7,10.1,0]];
         const at=(clips,sets)=>D.onTimeline(clips,new Map(sets),fps).items.map(w=>[w.text,Math.round(w.at)]);
         const twice=D.onTimeline([clip('c',{}),clip('d',{asset:'b'})],new Map([['a',set('x',words)],['b',set('y',words.map(([t,a,b,f])=>[t,a+.1,b+.1,f]))]]),fps).items.map(w=>w.text);
         const fixed=set('x',words,{duration:12,edits:{fix:{0:'',1:'too much'},add:[[6,7,'typed here']]},missed:[[6,7],[8,9]]}),o=D.onTimeline([clip('c',{})],new Map([['a',fixed]]),fps);
         return {trim:at([clip('c',{src:2,n:100,at:50})],[['a',set('x',words)]]),fast:at([clip('c',{speed:2,n:150})],[['a',set('x',words)]]),
          cut:at([clip('c',{n:60}),clip('d',{src:4,at:60,n:60})],[['a',set('x',words)]]),odd:at([clip('c',{reverse:true}),clip('d',{speed:0})],[['a',set('x',words)]]),
          twice,fixed:o.items.map(w=>w.text),spots:o.spots.map(s=>s.range),spoken:D.spoken(o.items,fps).map(w=>w.text),
          quiet:[D.onTimeline([clip('c',{n:900})],new Map([['a',set('x',words,{duration:40,noisy:[[25,30]]})]]),fps).spots.map(s=>[s.kind,...s.range]),
           D.onTimeline([clip('c',{n:900}),clip('d',{asset:'b',n:900})],new Map([['a',set('x',words,{duration:30})],['b',set('y',[['far',20,20.4,0]],{duration:30})]]),fps).spots.filter(s=>s.job==='x').length],
          checks:D.checks(o.items,o.spots,15).map(c=>c.kind),
          stops:D.checks([['a',0,10,0],['is',11,14,1],['b',15,20,0],['The',60,62,1],['c',63,70,0],['um',71,75,2],['d',76,80,0]].map(([text,at,to,flag])=>({id:text,text,at,to,flag})),[],15).map(c=>[c.kind,c.from]),
          find:[D.search(['Hello,','the','small','lamp'],'the small'),D.search(['Café','therapist'],'cafe'),D.search(['therapist'],'rapist'),D.search(['beautiful'],'beautifull'),D.search(['今日','は','晴れ'],'日は'),D.search(['a'],'  ')],
          time:[D.estimate(600,[[60,30],[1200,240]]),D.estimate(60,[])]};}""")
        check(got["trim"] == [["two", 80], ["three", 140]], got["trim"])
        check(got["fast"] == [["one", 15], ["two", 45], ["three", 75], ["four", 145]], got["fast"])
        check(got["cut"] == [["one", 30], ["three", 90]], got["cut"])
        check(got["odd"] == [] and got["twice"] == ["one", "two", "three", "four"], (got["odd"], got["twice"]))
        check(got["fixed"] == ["too much", "three", "typed here", "four"] and got["spots"] == [[8, 9]], got)
        check(got["spoken"] == ["too", "much", "three", "typed", "here", "four"] and got["checks"] == ["time", "missed"], got)
        check(got["stops"] == [["time", 3], ["word", 5]], ("Only a doubtful time beside a pause is a stop", got["stops"]))
        check(got["quiet"] == [[["quiet", 10.1, 25], ["noisy", 25, 30]], 0], got["quiet"])
        a, b, c, d, e, f = got["find"]
        check((a[0]["from"], a[0]["upto"], a[0]["near"]) == (1, 2, False) and len(b) == 1 and not b[0]["near"], (a, b))
        check(all(x["near"] for x in c) and d[0]["near"] and len(e) == 1 and f == [], (c, d, e, f))
        check(got["time"] == [120, None], got["time"])

        app.open_movie(movie("Cuts", [take], 640, 360, 30000 / 1001, 30))
        # The language decides where a line may end, and Japanese is written without spaces.
        lines = app.ev("""async()=>{const ask=(words,language)=>native('studio_tool',{action:'fit',args:{words:words.map((w,i)=>[w,i*.3,i*.3+.28]),fps:'30',duration:20,chars:14,lines:2,language},project:{id:projectDesk.summary()?.id??null,open:projectDesk.windowTicket()}}).then(r=>r.cues.map(c=>c[2]));
         return {ja:await ask(['今日','は','晴れ','です'],'ja'),es:await ask(['Llegamos','hasta','los','jardines','grandes'],'es'),en:await ask(['Llegamos','hasta','los','jardines','grandes'],null)}}""")
        check(lines["ja"] == ["今日は晴れです"] and not any(re.search(r"\blos$", x, re.M) for x in lines["es"]), lines)
        fps = 30000 / 1001
        app.seek(round(5 * fps))
        p.locator("[data-item='" + app.video() + "']").first.click(position={"x": 200, "y": 20})
        app.seek(round(5 * fps))
        p.keyboard.press("Escape")
        p.locator("#movieSplit").click()
        first = min((c for c in app.data()["clips"]), key=lambda c: c["at"])
        p.locator("[data-item='" + first["id"] + "']").first.click()
        p.keyboard.press("Shift+Delete")
        clips = app.data()["clips"]
        check(len(clips) == 1 and clips[0]["at"] == 0 and abs(clips[0]["src"] - 5) < .05, clips)
        app.make()
        app.view("words", 60)
        words = app.words()
        # The stand-in is deaf after 20 s and says so. That stretch is a place to listen to.
        spots = p.locator(".cap-spot")
        check(words[0] == "beep-number-3" and len(words) == 7 and spots.count() >= 1, (words, spots.count()))
        check("complete" not in p.locator(".cap-panel").inner_text().lower() and "can be missing" in p.locator(".cap-panel").inner_text(), "It says that words can be missing")
        p.keyboard.press("F8")
        check("Words may be missing here" in p.locator(".cap-check").inner_text() and p.evaluate("document.activeElement.classList.contains('cap-spot')"), "One key goes to the place")
        app.looks("missed")
        at = app.at()
        p.keyboard.press("Space")
        app.wait("()=>document.querySelector('#moviePlay').dataset.label==='Pause'", 5)
        p.keyboard.press("Space")
        p.keyboard.press("Enter")
        p.keyboard.type("typed by hand")
        p.keyboard.press("Enter")
        app.wait("()=>[...document.querySelectorAll('.cap-word')].some(n=>n.textContent==='typed by hand')", 5)
        p.wait_for_timeout(500)
        app.place()
        # Each caption starts on the frame where its first beep is heard.
        made = app.captions()
        said = {f"beep-number-{i}": i * 2 for i in range(20)}
        for c in made:
            word = c["text"].split()[0]
            if word in said:
                true = (said[word] - clips[0]["src"]) * fps
                check(abs(c["at"] - true) <= 1.5, (c["text"], c["at"], true))
        check(any("typed" in c["text"] for c in made), [c["text"] for c in made])
        # The edit moves on. The words follow and the captions can be updated.
        app.seek(round(4 * fps))
        p.keyboard.press("Escape")
        check(p.locator(".cap-panel").count() == 1, "Escape on the timeline leaves the words open")
        # No sound, and sound without speech.
        app.ev("()=>projectDesk.open(null,null,'Silent')")
        app.open_movie(movie("Silent", [mute], 640, 360))
        check(p.locator("#movieCaptions").is_disabled(), "There is nothing to listen to")
        refused = app.ev("async()=>{try{await captionDesk.open();return ''}catch(e){return e.message}}")
        check("no speech" in refused, refused)
        app.ev("()=>projectDesk.open(null,null,'Quiet')")
        app.open_movie(movie("Quiet", [quiet], 640, 360))
        app.make()
        app.view("words", 60)
        check("No speech was found" in p.locator(".cap-words").inner_text() and p.locator(".cap-foot [data-key=go]").is_disabled(), "It says that it found none")
        app.shot("none")
        check(not app.errors, app.errors)
        app.close()


def setup(root, exe):
    """No engine, then no model, then both. The clear next step is on the page each time."""
    out = folder(root, "setup")
    talk = film(out, "Talk.mp4", speak(out, "Hello and welcome back to the channel.", "Microsoft Zira Desktop", "hello"), "640x360")
    good = os.environ["LOGICCUT_PYTHON"]
    model = next(Path(os.environ["USERPROFILE"], ".cache/huggingface/hub").glob("*--faster-whisper-small/snapshots/*/model.bin")).parent
    (out / "nothing").mkdir()
    # Every Windows PC has a python.exe that only opens the Store. This one is no Python either.
    store = out / "store"
    store.mkdir()
    shutil.copy2(Path(os.environ["SystemRoot"], "System32/where.exe"), store / "python.exe")
    windows = os.pathsep.join(str(p) for p in (store, Path(os.environ["SystemRoot"], "System32"), Path(shutil.which("ffmpeg")).parent))
    with sync_playwright() as engine:
        # From source, Studio's own movie worker uses the Python on PATH, so the project is made first.
        with App(exe, out, engine) as app:
            project = app.open_movie(movie("Talk", [talk], 640, 360, seconds=3))
            app.close()
        with setting(LOGICCUT_PYTHON=None, PATH=str(store) + os.pathsep + os.environ["PATH"], HF_HUB_CACHE=out / "nothing"), App(exe, out, engine) as app:
            app.reopen(project)
            app.make()
            app.view("setup", 60)
            text = app.page.locator(".cap-main").inner_text()
            check("Speech engine: not found" in text and "pip install faster-whisper" in text and "Speech model: not found" in text and "Choose LogicCut folder" in text, text)
            named = app.page.locator(".cap-code code").first.inner_text()
            check(str(store).lower() not in named.lower() and Path(re.search(r'"(.+?)"', named)[1]).is_file(), ("It names a program that is not Python", named))
            check(not app.jobs() and "error" not in text.lower(), "A missing part must not start or fail a job")
            app.looks("setup")
            app.close()
        with setting(LOGICCUT_PYTHON=None, PATH=windows, HF_HUB_CACHE=out / "nothing"), App(exe, out, engine) as app:
            app.reopen(project)
            app.make()
            app.view("setup", 60)
            text = app.page.locator(".cap-main").inner_text()
            check("did not find Python" in text and "pip install" not in text, text)
            app.shot("no-python")
            app.close()
        with setting(HF_HUB_CACHE=out / "nothing"), App(exe, out, engine) as app:
            app.reopen(project)
            app.make()
            app.view("setup", 60)
            text = app.page.locator(".cap-main").inner_text()
            check("Speech engine: ready" in text and "Speech model: not found" in text, text)
            shelf = Path(app.page.locator(".cap-code code").last.inner_text())
            check(shelf.is_relative_to(out) and shelf.name == "small" and shelf.parent.is_dir(), shelf)
            app.shot("model-missing")
            app.button("Look again").click()
            app.wait("()=>/Speech model: not found/.test(document.querySelector('.cap-main').innerText)", 60)
            # The person puts the model there, and carries on from the same place.
            shutil.copytree(model, shelf)
            app.button("Look again").click()
            app.view("words", 240)
            check(wrong(plain("Hello and welcome back to the channel."), plain(" ".join(app.words()))) <= 1, app.words())
            # It goes away again. The words that are here stay.
            shutil.rmtree(shelf)
            app.page.locator(".cap-foot [data-key=style]").click()
            app.page.locator(".cap-foot [data-key=more]").click()
            app.button("Listen again now").click()
            app.view("setup", 60)
            app.button("Back to the words").click()
            app.view("words", 10)
            check(len(app.jobs()) == 1, "It started a job that could not work")
            check(not app.errors, app.errors)
            app.close()


def long(root, exe):
    """Thirteen minutes of real speech with two voices and loud noise over one stretch, and a vertical short with two microphones and music."""
    out = folder(root, "long")
    lines = (CRATE / "tests/script-main.txt").read_text(encoding="utf-8").splitlines()
    text = " ".join(lines)
    takes = [speak(out, text, f"Microsoft {v} Desktop", f"{v}{n}") for n in range(4) for v in ("David", "Zira")]
    # Loud hiss over half a minute of the third take.
    clean = takes[2].with_name("clean.wav")
    takes[2].rename(clean)
    ff("-i", clean, "-f", "lavfi", "-i", "anoisesrc=c=pink:r=16000:a=1:seed=4,volume=1.6", "-filter_complex",
       "[1]volume='if(between(t,20,50),1,0)':eval=frame[n];[0][n]amix=2:duration=first:normalize=0", takes[2])
    noise = length(takes[0]) + length(takes[1]) + 20
    listing = out / "takes.txt"
    listing.write_text("".join(f"file '{w.as_posix()}'\n" for w in takes), encoding="utf-8")
    whole = out / "whole.wav"
    ff("-f", "concat", "-safe", "0", "-i", listing, "-c", "copy", whole)
    video = film(out, "Long workshop.mp4", whole, "640x360")
    one = speak(out, lines[0], "Microsoft Zira Desktop", "short")
    tall = film(out, "Short.mp4", one, "1080x1920")
    mic = out / "takes/Microphone.wav"
    ff("-i", one, "-af", "adelay=60,volume=.7", mic)
    seconds = length(whole)
    music = out / "takes/Music.wav"
    ff("-f", "lavfi", "-i", "sine=f=330:r=48000:d=20", music)
    with sync_playwright() as engine, App(exe, out, engine) as app:
        p = app.page
        app.open_movie(movie("Short", [tall], 1080, 1920, 30, length(one), extra=[{"name": "Microphone", "role": "dialogue", "clips": [{"path": str(mic)}]}, {"name": "Music", "role": "music", "clips": [{"path": str(music)}]}]))
        app.make()
        notes = set()
        while app.ev(VIEW) != "words":
            notes.add(p.locator(".cap-main").inner_text().split("\n")[0])
            p.wait_for_timeout(150)
        check(any("1 of 2" in n for n in notes) and any("2 of 2" in n for n in notes), notes)
        errors = wrong(plain(lines[0]), plain(" ".join(app.words())))
        print("Two microphones:", errors, "of", len(plain(lines[0])), "words wrong", flush=True)
        check(errors <= 6, " ".join(app.words()))
        app.place()
        made = app.captions()
        check(all(c["x"] >= 0 and c["x"] + c["w"] <= 1080 and c["y"] + c["h"] <= 1920 * .81 for c in made), "Captions leave the picture")
        app.seek(made[1]["at"] + 2)
        app.looks("vertical", ("dark",))
        app.ev("()=>projectDesk.open(null,null,'Long')")
        app.open_movie(movie("Long", [video], 640, 360, 30, seconds - .2))
        app.make()
        lines_seen, began = [], time.monotonic()
        while app.ev(VIEW) != "words":
            now = p.locator(".cap-main").inner_text().split("\n")
            note = " | ".join(x for x in now[:3] if x)
            if not lines_seen or lines_seen[-1][1] != note:
                lines_seen.append((round(time.monotonic() - began), note))
            check(time.monotonic() - began < 1500 * PATIENCE, "It took too long")
            p.wait_for_timeout(500)
        for n in lines_seen[::max(1, len(lines_seen) // 12)]:
            print("  ", n, flush=True)
        left = [(float(re.search(r"(\d+)%", n)[1]), int(m[1])) for _, n in lines_seen if (m := re.search(r"About (\d+) minutes left", n)) and "%" in n]
        check(left and all(b[1] <= a[1] for a, b in zip(left, left[1:]) if a[0] == b[0]), ("The time left must not grow while a part is heard", left))
        job = app.jobs()[0]
        spots = [(round(s, 1), round(e, 1), kind) for kind in ("missed", "noisy") for s, e in jobs.record(out, job["id"])["result"][kind]]
        shown = app.ev("()=>[...document.querySelectorAll('.cap-spot')].map(n=>n.innerText)")
        starts = sorted([w[1] for w in jobs.record(out, job["id"])["result"]["words"]] + [s for s, _, _ in spots])
        # Whatever the loud stretch swallowed is on the page as a place to check.
        hole = max((b - a, a) for a, b in zip(starts, starts[1:]))
        check(shown and (hole[0] < 10.5 or any(s.startswith("No words") for s in shown)), ("The loud stretch is not marked", noise, spots, shown, hole))
        print("On the page:", shown, flush=True)
        print("Marked:", spots, "noise at", round(noise), flush=True)
        errors = wrong(plain(" ".join([text] * 8)), plain(" ".join(app.words())))
        print("Long speech:", errors, "of", len(plain(text)) * 8, "words wrong,", round(seconds), "s heard in", round(job["seconds"]), "s,", p.locator(".cap-spot").count(), "missed or noisy places,",
              p.locator(".cap-word:is(.doubt,.late)").count(), "doubtful words", flush=True)
        check(errors < len(plain(text)) * 8 * .06, errors)
        # The person hears something in the long gap, stops there and types it.
        gap = p.locator(".cap-spot", has_text="No words").first
        gap.locator("span").first.click()
        app.looks("gap", ("dark", "light"))
        frame = app.at() + 300
        app.seek(frame)
        gap.get_by_role("button", name="Type words at the playhead").click()
        p.keyboard.type("measure the four posts")
        p.keyboard.press("Enter")
        app.wait("()=>[...document.querySelectorAll('.cap-word')].some(n=>n.textContent==='measure the four posts')", 10)
        p.locator(".cap-word", has_text="measure the four posts").first.click()
        check(abs(app.at() - frame) <= 1, ("Typed words go where the playhead was", app.at(), frame))
        check(p.locator(".cap-spot", has_text="No words").count() >= 1, "The rest of the gap stays listed")
        cost = app.ev("""async()=>{const t=performance.now(),f=document.querySelector('.cap-find input');f.value='wooden lantern';f.dispatchEvent(new Event('input'));const search=performance.now()-t;
         return {search,hits:document.querySelectorAll('.cap-word.hit').length,words:document.querySelectorAll('.cap-word').length}}""")
        check(cost["hits"] >= 14 and cost["search"] < 1500, cost)
        app.place()
        made = app.captions()
        check(all(a["at"] + a["n"] <= b["at"] for a, b in zip(made, made[1:])), "Captions overlap")
        print("Long captions:", len(made), cost, flush=True)
        app.looks("long", ("dark",))
        p.locator("#movieUndo").click()
        check(not app.captions(), "One undo removes them all")
        check(not app.errors, app.errors)
        app.close()


def packed(root, exe):
    """The download: the tools come from its own bin folder, and PATH has no FFmpeg and no tool."""
    app_exe, path = jobs.packaged(root, exe)
    out = folder(root, "packed")
    said = "Welcome back. Today we measure the four posts and cut them to length."
    talk = film(out, "Talk.mp4", speak(out, said, "Microsoft Zira Desktop", "talk"), "640x360")
    with sync_playwright() as engine, App(app_exe, out, engine, path) as app:
        app.open_movie(movie("Talk", [talk], 640, 360, seconds=length(out / "talk.wav") - .1))
        app.make()
        app.view("words", 240)
        check(wrong(plain(said), plain(" ".join(app.words()))) <= 1, app.words())
        app.place()
        check(app.captions(), "No captions")
        app.page.locator(".cap-foot [data-key=srt]").click()
        check(len(times(deliver(app).read_text(encoding="utf-8-sig"))) == len(app.captions()), "The subtitle file does not match")
        check(not app.errors, app.errors)
        app.close()


PARTS = {"talk": talk, "jobs": interrupted, "edits": edits, "setup": setup, "long": long, "packed": packed}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--exe", type=Path, default=Path(os.environ.get("LOGICCUT_VERIFY_EXE", ROOT / "target/debug/logiccut-studio.exe")))
    parser.add_argument("--only", nargs="+", choices=PARTS)
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    for part in args.only or PARTS:
        PARTS[part](args.out.resolve(), args.exe.resolve())
        print("Passed:", part, flush=True)
