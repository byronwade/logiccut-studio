"""Recorded takes and the long tools together, in the real Windows app.

A take can be locked, in use, swapped or behind a link while the tools start long
jobs and keep what they find. Each part opens Studio on a private library of its
own, with generated media and the test engine, and uses the app's own buttons and
keys. Only the file dialog is answered for the app, and a stand-in hears one word
for each beep. Every part runs, and every failure is named. Keep --out short: a tool
refuses a very long folder.
"""
import argparse
import os
import shutil
import subprocess
import sys
import threading
import time
import traceback
from contextlib import contextmanager
from pathlib import Path

from playwright.sync_api import sync_playwright

from verify_movie import check, ff
from verify_take_recovery_ui import IDS, held, swap, take
from verify_tool_jobs import App, session

ROOT = Path(__file__).resolve().parents[1]
LOCKED = "The program is locked. Press C to return to the layers."
IN_USE = "This file is in use by another program. Close it there, then try again."
LINKED = "This file is in a library folder that now points somewhere else"
CHANGED = "This file changed since it was linked."
MEDIA = "()=>[...document.querySelectorAll('.movie-asset')].map(n=>n.innerText.replace(/\\s+/g,' '))"
TOAST = "()=>{const t=document.querySelector('#toast');return t.hidden?'':t.innerText.replace(/\\s+/g,' ').trim()}"
PANEL = "()=>{const u=document.querySelector('#utility');return u?.getClientRects().length?u.innerText.replace(/\\s+/g,' '):''}"
SEEN = "s=>!!document.querySelector(s)?.getClientRects().length"
# The page notes its messages and what it asks of Windows, holds a question back, and answers a file
# dialog itself, so a real one never opens. A network route cannot do this: in some launches it sees nothing.
HEAR = """()=>{const real=window.fetch,box=document.querySelector('#toast');window.heard={asked:[],files:[],hold:null,said:[]};
  new MutationObserver(()=>{if(!box.hidden)heard.said.push(box.innerText);}).observe(box,{childList:true,subtree:true,characterData:true,attributes:true});
  window.fetch=async(url,o)=>{
   if(!String(url).includes('/studio_movie'))return real(url,o);
   const {action}=JSON.parse(o.body);heard.asked.push(action);
   if(action==='choose')return new Response(JSON.stringify({paths:heard.files.shift()||[]}),{headers:{'Content-Type':'application/json','Tauri-Response':'ok'}});
   if(action==='link')await heard.hold;
   return real(url,o);
  };}"""
# Whether a person can see what has the focus: two of three points on it are not covered by anything.
FOCUS = """()=>{const n=document.activeElement;if(!n||n===document.body)return null;
  const r=n.getBoundingClientRect(),y=(r.top+r.bottom)/2,hits=[1,2,3].filter(i=>{const h=document.elementFromPoint(r.left+r.width*i/4,y);return h&&(n.contains(h)||h.contains(n)&&h.tagName==='LABEL')}).length;
  return {name:n.getAttribute('aria-label')||n.textContent.trim().slice(0,40)||n.id||n.tagName,seen:hits>1,inside:!!n.closest('#utility'),at:[r.left,r.top,r.right,r.bottom].map(Math.round)};}"""
# A toolbar button that something else covers, or that sticks out of the bar.
COVERED = """()=>{const t=document.querySelector('#movieToolbar'),T=t.getBoundingClientRect(),bad=[];
  for(const n of t.querySelectorAll('button')){const r=n.getBoundingClientRect();if(r.width<2||r.height<2||getComputedStyle(n).visibility==='hidden')continue;
   const h=document.elementFromPoint((r.left+r.right)/2,(r.top+r.bottom)/2);
   if(!n.contains(h)||r.right>T.right+1||r.left<T.left-1)bad.push([innerWidth,n.id||n.textContent.trim(),h?.id||h?.className||'']);}
  return bad;}"""


def media(out):
    """A camera with three hard cuts, a short one, a program with two mixes and a clip from elsewhere."""
    made = {}
    tone = ("-f", "lavfi", "-i", "aevalsrc=if(lt(mod(t\\,1)\\,.3)\\,.3*sin(2*PI*440*t)):s=48000")  # One beep each second.
    code = ("-c:v", "libx264", "-preset", "ultrafast", "-threads:v", "1", "-pix_fmt", "yuv420p", "-c:a", "aac", "-threads:a", "1")
    for name, size, buses, scenes in (
            ("program", "640x360", 2, ("testsrc2", "smptebars", "testsrc2", "smptebars")), ("wide", "320x180", 1, ("smptebars", "testsrc2", "color=0x2858AE", "testsrc")),
            ("other", "640x360", 2, ("smptebars", "color=0x208050", "testsrc", "testsrc2"))):
        made[name] = out / (name + ".mkv")
        parts = [a for s in scenes for a in ("-f", "lavfi", "-i", f"{s}{':' if '=' in s else '='}s={size}:r=30:d=1")]
        ff(*parts, *tone, "-filter_complex", "".join(f"[{n}]format=yuv420p,setsar=1[v{n}];" for n in range(4)) + "[v0][v1][v2][v3]concat=n=4:v=1[v]",
           "-map", "[v]", *["-map", "4:a"] * buses, *code, "-t", "4", made[name])
    made["close"] = out / "close.mkv"
    ff("-f", "lavfi", "-i", "color=c=0xAE5828:s=320x180:r=30:d=1.5", *tone, "-map", "0:v", "-map", "1:a", *code, "-t", "1.5", made["close"])
    made["loose"] = out / "Interview.mp4"
    ff("-i", made["other"], "-map", "0:v", "-map", "0:a:0", "-c", "copy", made["loose"])
    return made


class Desk(App):
    """Studio with one recorded take in its library."""

    def __init__(self, exe, out, engine, made):
        self.made, self.root = made, out / "recordings"
        self.again = lambda: Desk(exe, out, engine, made)  # The next launch on the same library.
        if not self.root.exists():
            self.root.mkdir()
            take(self.root, "damaged", made)  # Only the ID is reused. Nothing is damaged here.
            (out / "takes").mkdir()
            shutil.copy2(made["loose"], out / "takes" / "Interview.mp4")
        self.program = self.root / (IDS["damaged"] + ".mkv")
        self.loose = out / "takes" / "Interview.mp4"  # Studio links what is in this folder without a dialog.
        self.wide, self.close_up = (self.root / "isolated" / IDS["damaged"] / f"feed-0{n}.mkv" for n in (1, 2))
        super().__init__(exe, out, engine)
        self.ev(HEAR)
        self.page.set_default_timeout(60000)
        # No part takes this long. Studio is never left open on this PC.
        limit = threading.Timer(900, self.child.kill)
        limit.daemon = True
        limit.start()

    def choose(self, *files):
        """The next file dialog gets this answer."""
        self.ev("files=>{heard.files.push(files)}", [str(f) for f in files])

    def asked(self, action):
        return self.ev("a=>heard.asked.includes(a)", action)

    def open_take(self):
        self.ev("path=>editorDesk.editTake({path})", str(self.program))
        self.wait("()=>editorDesk.context()?.clips.length>1")
        self.settle()

    def settle(self):
        self.ev("async()=>{await editorDesk.drain()}")
        self.page.wait_for_timeout(250)

    def role(self):
        return self.ev("()=>{const d=editorDesk.serialize();return d.items.find(s=>s.id===d.current).data.capture?.role}")

    def switch(self, times=1, wait=True):
        for _ in range(times):
            before = self.role()
            self.page.focus("#movieRail")
            self.page.keyboard.press("c")
            self.wait("r=>{const d=editorDesk.serialize();return d.items.find(s=>s.id===d.current).data.capture?.role!==r}", 10, before)
            if wait:
                self.settle()

    def move(self, source, to):
        """Move a file or folder as soon as Studio lets go of it."""
        until = time.monotonic() + 30
        while True:
            try:
                return source.rename(to)
            except PermissionError:
                check(time.monotonic() < until, ("Studio still holds", source.name))
                time.sleep(.3)

    def toast(self):
        return self.ev(TOAST)

    def quiet(self):
        self.ev("()=>{const t=document.querySelector('#toast');t.hidden=true;t.textContent='';heard.said=[]}")

    def said(self, words, seconds=30):
        """A message that was shown counts, however slow this PC is. It then stays until Studio takes it away."""
        try:
            self.wait("w=>{const yes=heard.said.some(t=>t.includes(w));if(yes)clearTimeout(toastTimer);return yes;}", seconds, words)
        except AssertionError:
            raise AssertionError(("Studio did not say", words, "but", self.ev("()=>heard.said"))) from None

    def answer(self, words):
        """Press the button in the message."""
        self.ev("w=>[...document.querySelectorAll('#toast button')].find(b=>b.innerText.includes(w)).click()", words)

    def command(self, words):
        self.quiet()
        self.page.keyboard.press("Control+k")
        self.page.keyboard.type(words)
        self.page.wait_for_timeout(300)
        self.page.keyboard.press("Enter")
        self.page.wait_for_timeout(500)

    def seen(self, selector):
        return self.ev(SEEN, selector)

    def rows(self):
        return self.ev(MEDIA)

    def row(self, name):
        return self.page.locator(".movie-asset", has_text=name).first

    def clip(self, name):
        self.page.locator("#movieRail [data-item]", has_text=name).first.click(position={"x": 30, "y": 12})
        self.page.wait_for_timeout(200)

    def cuts(self, name="Wide", seconds=240):
        """Look for cuts in one camera, for real, and wait for the marks."""
        self.clip(name)
        self.page.click("#movieCuts")
        self.wait("()=>document.querySelectorAll('.tool-mark').length===3", seconds)

    def bar(self, words, seconds=30):
        self.wait("w=>(document.querySelector('.tool-bar')?.innerText||'').includes(w)", seconds, words)

    def captions(self):
        return sorted((c["at"], c["n"], c["text"]) for c in self.data()["clips"] if c["kind"] == "caption")

    def words(self, seconds=240):
        """Open the captions panel and wait for the words."""
        self.saved()  # While Studio saves a project, a tool asks for a moment.
        self.page.click("#movieCaptions")
        try:
            self.wait("()=>document.querySelector('.cap-main')?.dataset.view==='words'", seconds)
        except AssertionError:
            raise AssertionError(("No words", self.ev("()=>document.querySelector('.cap-panel')?.innerText"), self.toast())) from None
        return self.ev("()=>[...document.querySelectorAll('.cap-word')].map(n=>n.textContent)")

    def place(self):
        """Put the words on the timeline, or update what is there."""
        self.page.locator(".cap-foot [data-key=go]").click()
        self.page.wait_for_timeout(400)
        yes = self.page.locator(".cap-foot [data-key=yes]")
        if yes.count():
            yes.click()
        return self.wait("()=>{const t=document.querySelector('.cap-note')?.innerText||'';return /on the timeline|There are no|keeps changing/.test(t)&&t}", 90)

    def saved(self):
        self.ev("async()=>{await projectDesk.flush()}")
        return self.ev("()=>projectDesk.summary().id")

    def button(self, words, inside="#utility"):
        return self.page.locator(inside + " button", has_text=words).first


def locked(d):
    """E4. A long job never starts in the program, where its result could not be used."""
    d.open_take()
    d.switch()
    check(d.role() == "program", d.role())
    check(not d.seen("#movieCuts") and not d.seen("#movieCaptions"), "The program offers Find cuts or Make captions")
    for words in ("find cuts", "captions from speech"):
        d.command(words)
        d.said(LOCKED)
        check(not d.seen(".tool-bar") and not d.seen(".cap-panel"), words + " opened in the program")
    d.ev("()=>{heard.asked=[]}")
    d.ev("()=>{window.refusal='';editorDesk.reviewPauses().catch(e=>{window.refusal=e.message})}")
    d.page.wait_for_timeout(1200)
    check(d.ev("()=>window.refusal") == LOCKED and not d.asked("wave"), ("Quiet sections", d.ev("()=>[window.refusal,heard.asked]")))
    check(d.jobs() == [], d.jobs())
    d.quiet()
    d.command("find cuts")
    d.switch()
    check(not d.toast() and d.seen("#movieCuts") and d.seen("#movieCaptions"), ("Back on the layers", d.toast()))


def room(d):
    """E3. Nothing covers a toolbar button in any window, also beside a docked chat, and Loop never goes away."""
    d.open_take()
    bad = []

    def look(page, how):
        d.page.wait_for_timeout(250)
        bad.extend((page, how, *b) for b in d.ev(COVERED))
        # The others a narrow room hides have a key. Loop has only this button.
        if not d.seen("#movieLoop"):
            bad.append((page, how, d.ev("()=>innerWidth"), "movieLoop", "is not there"))
    chat = """w=>{Object.assign(state.settings.layout,{left_open:false,right_open:w>0,right:w});
      state.settings.appearance.chatMode=w?'dock':'float';applyLayout()}"""
    for page in ("layers", "program"):
        check((d.role() == "program") == (page == "program"), d.role())
        for theme in ("dark", "light", "obsidian"):
            d.ev("t=>{state.settings.appearance.theme=t;applyLayout()}", theme)
            for width in (1440, 1300, 1250, 1181, 1150, 1100, 1024, 1012, 1000, 940):
                d.page.set_viewport_size({"width": width, "height": 900 if width == 1440 else 500})
                look(page, theme)
            d.shot("room-940-" + page + "-" + theme)
        # The chat gives way first, down to 320, then the sidebar, from 240 to 56, then the media list of 264.
        # The picture keeps 560. The toolbar goes under the list and the picture.
        for width, wide, work in ((1200, 340, 824), (1100, 320, 724), (1000, 360, 624), (940, 340, 564), (940, 420, 564)):
            d.page.set_viewport_size({"width": width, "height": 500})
            d.ev(chat, wide)
            look(page, "chat docked at " + str(wide))
            left = d.ev("()=>Math.round(document.querySelector('#movieToolbar').getBoundingClientRect().width)")
            check(abs(left - work) < 3, ("the chat takes its room", width, wide, left))
        d.shot("room-chat-" + page)
        d.ev(chat, 0)
        d.switch()
    check(not bad, bad)


def tab(d):
    """E5. Tab always gets past the timeline, also with a tool open in the smallest window."""
    d.open_take()
    d.page.set_viewport_size({"width": 940, "height": 500})
    d.cuts()

    def leaves(what):
        d.page.focus("#movieRail")
        for n in range(60):
            d.page.keyboard.press("Tab")
            d.page.wait_for_timeout(40)
            if not d.ev("()=>document.querySelector('#movieRail').contains(document.activeElement)"):
                if d.ev("()=>document.activeElement!==document.body"):
                    return print("Tab leaves the timeline after", n + 1, "steps with", what, flush=True)
        raise AssertionError("Tab never leaves the timeline with " + what)
    leaves("the cuts bar")
    d.shot("cuts-940")
    d.page.locator(".tool-now").focus()
    d.page.keyboard.press("Escape")
    d.command("captions from speech")
    d.wait(SEEN, 20, ".cap-panel")
    leaves("captions")
    # The panel takes the room of the media list here, so there is nothing its button could show.
    check(not d.seen(".movie-browser") and not d.seen("#movieLibrary"), "A button for a list that is not there")
    d.page.set_viewport_size({"width": 1440, "height": 900})
    d.page.wait_for_timeout(300)
    check(d.seen(".movie-browser") and d.seen("#movieLibrary"), "The media list and its button in a larger window")


def listening(d):
    """E7. Playing around one cut ends when the person changes the page."""
    d.open_take()
    d.cuts()
    playing = "()=>document.querySelector('#moviePlay').getAttribute('aria-label')==='Pause movie'"
    d.page.locator(".tool-now").focus()
    d.page.keyboard.press("Home")
    d.page.keyboard.press("Space")
    d.wait(playing, 15)
    d.switch(wait=False)
    d.page.wait_for_timeout(1500)
    check(not d.ev(playing), "The movie plays on after the page was changed")


def message(d):
    """E10. Opening Take details leaves the message of a finished tool, and its button."""
    d.open_take()
    d.clip("Wide")
    d.page.click("#movieCuts")
    d.wait(SEEN, 20, ".tool-bar")
    d.page.locator(".tool-shut").click()
    d.said("are ready", 90)
    said = d.toast()
    d.page.locator("button", has_text="Take details").last.click()
    d.page.wait_for_timeout(400)
    check("Take details" in d.ev(PANEL) and d.toast() == said, ("The message went", said, d.toast()))
    d.ev("panels.hide(false)")
    d.answer("Show")
    d.wait("()=>document.querySelectorAll('.tool-mark').length===3")
    check(len(d.jobs()) == 1, "Show uses what was found")


def show(d):
    """E1. Show opens Edit first when the person is in another room."""
    d.open_take()
    d.clip("Wide")
    d.page.click("#movieCuts")
    d.wait(SEEN, 20, ".tool-bar")
    d.page.locator(".tool-shut").click()
    d.ev("()=>document.querySelector('button[data-room=live]').click()")
    d.wait("()=>!document.querySelector('#movieDesk')?.getClientRects().length")
    d.said("are ready", 90)
    d.answer("Show")
    d.wait("()=>document.querySelector('#movieDesk')?.getClientRects().length&&document.querySelector('.tool-bar')?.getClientRects().length", 15)


def elsewhere(d):
    """E1. Show leads to the clip from the program too, where a take has no camera of its own."""
    d.open_take()
    d.clip("Wide")
    d.page.click("#movieCuts")
    d.wait(SEEN, 20, ".tool-bar")
    d.page.locator(".tool-shut").click()
    d.switch()
    d.said("are ready", 90)
    check(d.role() == "program", d.role())
    d.ev("()=>{heard.said=[]}")
    d.answer("Show")
    d.page.wait_for_timeout(800)
    d.shot("elsewhere")
    check(d.role() == "layers", (d.role(), d.ev("()=>heard.said")))
    d.wait("()=>document.querySelectorAll('.tool-mark').length===3", 30)
    check(len(d.jobs()) == 1, "Show uses what was found")


def talks(d):
    """Two recordings that are not from a take, one after the other, with their captions."""
    files = [d.out / "takes" / name for name in ("First talk.mp4", "Second talk.mkv")]
    shutil.copy2(d.made["loose"], files[0])
    shutil.copy2(d.made["wide"], files[1])
    value = session("Two talks", files[0], 8)
    value["layers"][0]["clips"] = [{"path": str(f), "start": 4 * n, "duration": 4} for n, f in enumerate(files)]
    d.open_movie(value)
    d.words()
    d.place()
    made = d.captions()
    check(any(c[0] < 120 for c in made) and any(c[0] >= 120 for c in made), made)
    return files, made, d.saved()


@contextmanager
def away(d, file):
    """The file is not in its place for a while."""
    other = file.with_name("elsewhere.bin")
    d.move(file, other)
    try:
        yield
    finally:
        other.rename(file)


@contextmanager
def swapped_out(d, file):
    """Another recording lies in its place for a while."""
    with away(d, file):
        shutil.copy2(d.made["close"], file)
        try:
            yield
        finally:
            d.move(file, file.with_name(f"other {time.monotonic_ns()}.bin"))


def unreadable(d):
    """F1. Captions of a clip whose file cannot be read now are never taken away."""
    (_, second), made, project = talks(d)
    d.close()
    kept, lost = d.out / "as-it-was", []
    shutil.copytree(d.out / "productions", kept)

    def update(d, how):
        d.reopen(project)
        d.settle()
        check(d.captions() == made, "Opening the project changes nothing")
        d.words()
        d.page.wait_for_timeout(600)
        d.shot("update-" + how.replace(" ", "-").replace(",", ""))
        note = d.place()
        left = [c[2] for c in d.captions()]
        if left != [c[2] for c in made] or str(len(made)) + " caption" not in note:
            lost.append((how, len(made), "became", len(left), note))
        check(not d.errors, d.errors)
        d.close()
    ways = (("in use", lambda: held(second)), ("missing", lambda: away(d, second)), ("changed", lambda: swapped_out(d, second)))
    for words in ("", ", nothing heard"):
        if words:
            # Nothing is left of what was heard in the second talk.
            gone = [f.parent for f in (d.out / "logiccut-jobs").glob("*/record.json") if "Second talk" in f.read_text(encoding="utf-8")]
            check(len(gone) == 1, gone)
            shutil.rmtree(gone[0])
        for how, gate in ways:
            with gate(), d.again() as studio:
                update(studio, how + words)
            # The next one starts from the project as it was.
            shutil.rmtree(d.out / "productions")
            shutil.copytree(kept, d.out / "productions")
    check(not lost, lost)


def main_mix(d):
    """F1, F5. The recording of a take is in use, and a talk beside it is not."""
    d.open_take()
    talk = d.out / "takes" / "Talk.mkv"
    shutil.copy2(d.made["wide"], talk)
    d.page.focus("#movieRail")
    d.page.keyboard.press("End")
    d.choose(talk)
    d.ev("async()=>{await editorDesk.importMedia()}")
    d.settle()
    d.words()
    d.place()
    made, project = d.captions(), d.saved()
    check(any(c[0] < 120 for c in made) and any(c[0] >= 120 for c in made), made)
    with held(d.program):
        d.reopen(project)
        d.settle()
        check(any("In use" in r for r in d.rows()), d.rows())
        d.words()
        note = d.place()
        check(d.captions() == made, (len(made), "became", len(d.captions()), note))


def refused(d):
    """E12, F5. A tool looks only at the file the person chose, and says why it cannot be used."""
    d.open_take()
    project = d.saved()

    def tries(words, how):
        """Each way to start both tools leads to the true reason and starts nothing."""
        d.reopen(project)
        d.settle()
        d.shot("refused-" + how)
        for start in (lambda: (d.clip("Wide"), d.page.click("#movieCuts")), lambda: (d.clip("Wide"), d.command("find cuts"))):
            start()
            d.bar(words)
            d.page.locator(".tool-shut").click()
        check(not d.ev("()=>document.querySelector('#movieCaptions').disabled"), "Make captions is off without a word")
        for start in (lambda: d.page.click("#movieCaptions"), lambda: d.command("captions from speech")):
            start()
            d.wait("w=>(document.querySelector('.cap-panel')?.innerText||'').includes(w)", 60, words)
            d.page.locator(".cap-panel .cap-head button").click()
        check(d.jobs() == [], ("A job started", d.jobs()))
    with held(d.wide), held(d.program):
        tries(IN_USE, "held")
        d.clip("Wide")
        d.page.click("#movieCuts")
        d.bar(IN_USE)
    d.page.locator(".tool-bar button", has_text="Try again").click()
    d.wait("()=>document.querySelectorAll('.tool-mark').length===3", 120)
    check([j["subject"] for j in d.jobs()] == [next(a["id"] for a in d.data()["assets"] if a["name"].startswith("Wide"))], "The chosen camera was searched")
    d.page.locator(".tool-shut").click()
    d.saved()
    # What was found in a recording never stands for another one in its place.
    with swapped_out(d, d.wide):
        d.reopen(project)
        d.settle()
        d.clip("Wide")
        d.page.click("#movieCuts")
        d.bar(CHANGED)
        check(not d.ev("()=>document.querySelectorAll('.tool-mark').length") and len(d.jobs()) == 1, d.jobs())


def touched(d):
    """E6. New times on the files of a take change nothing that was found in them."""
    d.open_take()
    d.cuts()
    d.page.locator(".tool-shut").click()
    d.words()
    word = d.page.locator(".cap-word", has_text="beep-number-1").first
    word.focus()
    d.page.keyboard.press("Enter")
    d.page.keyboard.press("Control+a")
    d.page.keyboard.type("compressor")
    d.page.keyboard.press("Enter")
    d.page.wait_for_timeout(600)
    d.place()
    made, project, count = d.captions(), d.saved(), len(d.jobs())
    check(any("compressor" in c[2] for c in made), made)
    d.close()
    for turn in (1, 2):
        for file in (d.program, d.wide, d.close_up):
            now = file.stat().st_mtime_ns
            os.utime(file, ns=(0, (now // 2_000_000_000 - 3 * turn) * 2_000_000_000))
        with d.again() as d:
            d.reopen(project)
            # The first thing a person does. Nothing else has asked about these files yet.
            d.clip("Wide")
            d.page.click("#movieCuts")
            d.wait("()=>document.querySelectorAll('.tool-mark').length===3", 20)
            d.page.locator(".tool-shut").click()
            words = d.words(20)
            check("compressor" in words and "beep-number-1" not in words, words)
            d.place()
            check(d.captions() == made, (made, d.captions()))
            check(len(d.jobs()) == count, ("Work was done again", len(d.jobs()), count))
            d.saved()
            check(not d.errors, d.errors)
            d.close()
    # A swapped camera with the size and time of the original is still refused.
    swap(d.wide)
    with d.again() as d:
        d.reopen(project)
        d.settle()
        d.clip("Wide")
        d.page.click("#movieCuts")
        d.page.wait_for_timeout(1500)
        check(not d.ev("()=>document.querySelectorAll('.tool-mark').length") and len(d.jobs()) == count, "Cuts of another recording")
        d.close()


def details(d):
    """17. Source details offers nothing on the locked program that is then refused."""
    d.open_take()
    d.switch()
    d.page.locator(".movie-asset .movie-extra").first.click()
    d.wait("()=>document.querySelector('#panelTitle')?.textContent==='Source details'")
    check(not d.ev("()=>[...document.querySelectorAll('#utility input,#utility textarea,#utility select')].length"), "Fields that cannot be changed")
    text = d.ev(PANEL)
    check("Relink" not in text and "Remove from" not in text and "640 × 360" in text, text)
    d.switch()
    d.row("Wide").locator(".movie-extra").click()
    text = d.ev(PANEL)
    check("Relink or replace" in text and d.ev("()=>document.querySelectorAll('#utility input').length") == 5, text)


def keys(d):
    """Tab never leads to a control that lies under a window, in both directions and both sizes."""
    exported(d, "Keys")
    bad = []
    skipped = lambda: d.ev("()=>[...document.querySelectorAll('[tabindex=\"-1\"]')].filter(n=>!n.closest('#utility')).length")

    def walk(what, key, steps=90):
        inside = outside = 0
        for _ in range(steps):
            d.page.keyboard.press(key)
            d.page.wait_for_timeout(25)
            at = d.ev(FOCUS)
            if not at:
                continue
            inside, outside = inside + at["inside"], outside + (not at["inside"])
            if not at["seen"] and (what, at["name"]) not in bad:
                bad.append((what, at["name"]))
                d.shot("hidden-" + str(len(bad)))
        check(inside and outside, (what, key, "Tab stays in one place", inside, outside))
    for width, height in ((940, 500), (1440, 900)):
        d.page.set_viewport_size({"width": width, "height": height})
        d.page.wait_for_timeout(400)
        size, before = str(width), skipped()
        d.ev("editorDesk.exportMovie()")
        d.page.locator("[aria-label='Start local export']").wait_for(timeout=60000)
        d.page.wait_for_timeout(500)
        walk("Export at " + size, "Tab")
        walk("Export back at " + size, "Shift+Tab")
        d.ev("async()=>{await editorDesk.queue()}")
        d.button("Make versions").click()
        d.wait(SEEN, 20, ".tool-places")
        d.page.locator("#panelTitle").click()
        walk("Make versions at " + size, "Tab")
        walk("Make versions back at " + size, "Shift+Tab")
        d.ev("panels.hide(false)")
        d.page.wait_for_timeout(100)
        check(skipped() == before, ("Some controls stay out of reach", before, skipped()))
    check(not bad, ("The focus is hidden", bad))


def undo(d):
    """E15, E16. Undo gives back a usable file, and a message undoes only its own step."""
    d.open_take()
    d.choose(d.loose)
    d.ev("async()=>{await editorDesk.importMedia({binOnly:true})}")
    d.wait("()=>[...document.querySelectorAll('.movie-asset')].some(n=>n.innerText.includes('Interview'))")
    d.row("Interview").locator(".movie-extra").click()
    d.button("Remove from library").click()
    check(not any("Interview" in r for r in d.rows()), d.rows())
    d.ev("panels.hide(false)")
    d.switch(2)
    d.page.focus("#movieRail")
    d.page.keyboard.press("Control+z")
    d.wait("()=>[...document.querySelectorAll('.movie-asset')].some(n=>n.innerText.includes('Interview'))")
    check(not any("Relink" in r for r in d.rows()), d.rows())

    program = take(d.root, "unsaved", d.made)
    d.ev("path=>editorDesk.editTake({path}).catch(()=>{})", str(program))
    add = d.button("separate files")
    add.wait_for()
    d.quiet()
    add.click()
    d.said("Added")
    d.ev("()=>editorDesk.action({tool:'movie',op:'title',at:1,text:'Later'})")
    d.settle()
    size = lambda: (len(d.data()["clips"]), len(d.data()["assets"]))
    have = size()
    d.answer("Undo")
    d.said("This edit changed since then. Press Ctrl+Z to undo one step at a time.")
    check(size() == have, "The message undid a later step")


def in_use(d):
    """F5, F10, F11. A file that cannot be used now is named for what it is, with a way to try again."""
    d.open_take()
    # Copied while everything is fine, to paste later.
    d.clip("Close up")
    d.page.keyboard.press("Control+c")
    # The saved layout of the take is in use, so its files cannot be compared with it.
    with held(d.close_up.with_name("capture.json")):
        d.switch(2)
        check(any("Not compared" in r for r in d.rows()), d.rows())
        d.row("Close up").locator(".movie-extra").click()
        check("was not compared with its take" in d.ev(PANEL), d.ev(PANEL))
        d.shot("not-compared")
        d.quiet()
        d.button("Compare again").click()
        d.said("Still not compared.")
        d.settle()

    # Then Windows will not let Studio read one camera.
    rule = lambda *how: check(subprocess.run(["icacls", str(d.close_up), *how], capture_output=True).returncode == 0, how)
    rule("/deny", "*S-1-1-0:(RD)")
    try:
        d.quiet()
        d.button("Compare again").click()
        d.said("Windows could not read this file.")
        check(any("Not readable · try again" in r for r in d.rows()), d.rows())
        check(not any("Not compared" in r for r in d.rows()), d.rows())
    finally:
        rule("/remove:d", "*S-1-1-0")
    d.settle()
    d.ev("panels.hide(false)")

    # Then another program has it for itself.
    with held(d.close_up):
        d.quiet()
        d.row("Close up").locator(".movie-source").click()
        d.said("still using this file")
        check(any("In use · try again" in r for r in d.rows()), d.rows())
        d.settle()
        d.quiet()
        d.page.focus("#movieRail")
        d.page.keyboard.press("Control+v")
        d.said("then paste again.")
        d.quiet()
        d.clip("Close up")
        d.page.keyboard.press("Control+c")
        d.said("Studio cannot read a file here right now.")
        d.ev("editorDesk.exportMovie()")
        d.wait("()=>document.querySelector('[aria-label=\"Start local export\"]')", 60)
        text = d.ev(PANEL)
        check(IN_USE in text and "missing" not in text and "Close up" in text, text)
        d.shot("in-use")
        d.quiet()
        d.button("Try again").click()
        d.said("still using this file")
        d.settle()
    d.button("Try again").click()
    d.wait("w=>!document.querySelector('#utility').innerText.includes(w)", 15, IN_USE)
    check(not d.ev("()=>document.querySelector('[aria-label=\"Start local export\"]').disabled"), "Export is ready again")
    check(not any(w in r for r in d.rows() for w in ("In use", "Not ")), d.rows())


def damaged(d):
    """F6. When the samples of a take are damaged, nobody can tell whether a file was replaced, and Studio says so."""
    samples = d.close_up.with_name("samples.json")
    samples.write_bytes(b'{"0":')
    d.open_take()
    check(all("Not compared" in r for r in d.rows()), d.rows())
    d.row("Close up").locator(".movie-extra").click()
    check("was not compared with its take" in d.ev(PANEL), d.ev(PANEL))
    d.quiet()
    d.button("Compare again").click()
    d.said("Still not compared.")
    d.settle()
    # The files can still be used.
    d.ev("editorDesk.exportMovie()")
    d.wait("()=>document.querySelector('[aria-label=\"Start local export\"]')", 60)
    check(not d.ev("()=>document.querySelector('[aria-label=\"Start local export\"]').disabled"), d.ev(PANEL))
    d.ev("panels.hide(false)")
    # A take from an older version has no samples. Then the size and the exact time decide.
    samples.unlink()
    d.switch(2)
    check(not any("Not compared" in r for r in d.rows()), d.rows())


def swapped(d):
    """F12. A replaced file of another take is named the moment it is added."""
    d.open_take()
    program = take(d.root, "rounded", d.made)
    file = program.parent / "isolated" / program.stem / "feed-01.mkv"
    swap(file)
    d.choose(file)
    d.ev("async()=>{await editorDesk.importMedia({binOnly:true})}")
    d.wait("n=>editorDesk.serialize().items.some(i=>i.data.assets.some(a=>a.path?.includes(n)))", 30, program.stem)
    d.settle()
    asset = next(a for a in d.data()["assets"] if program.stem in a["path"])
    check(asset.get("replaced") is True, ("A replaced file passed without a word", asset["name"]))
    check(any("eplaced" in r for r in d.rows()), d.rows())


def program_file(d):
    """E11. The program's own missing file can be found again, and nothing else can take its place."""
    d.open_take()
    page = d.ev("()=>editorDesk.serialize().items.findIndex(i=>i.data.capture?.role==='program')")
    # With another movie on screen, Studio lets go of the file.
    d.open_movie(session("Other", d.loose, 1))
    away = d.root / "found-again.mkv"
    d.move(d.program, away)
    d.ev("editorDesk.library()")
    d.page.locator("#utility .movie-library-line").nth(page).click()
    d.settle()
    check(d.role() == "program", d.role())
    check(any("Relink source" in r for r in d.rows()), d.rows())
    other = d.root / "another.mkv"
    shutil.copy2(d.made["other"], other)
    d.choose(other)
    d.choose(away)
    d.quiet()
    d.page.locator(".movie-asset .movie-source").first.click()
    d.said("Choose the original file of this program.")
    d.quiet()
    d.page.locator(".movie-asset .movie-source").first.click()
    d.wait("()=>![...document.querySelectorAll('.movie-asset')].some(n=>n.innerText.includes('Relink source'))", 20)
    check(d.ev("()=>document.querySelector('#movieUndo').disabled") and d.role() == "program", "The program stays as it was")


def early(d):
    """E13. While files are being checked again, nothing says that they are missing."""
    d.open_take()
    d.clip("Wide")
    d.ev("()=>{heard.asked=[];heard.hold=new Promise(go=>{heard.go=go})}")
    d.switch(2, wait=False)
    d.page.wait_for_timeout(400)
    check(d.asked("link") and not any("Relink" in r for r in d.rows()), d.rows())
    check(not d.ev("()=>document.querySelector('#movieCuts').disabled||document.querySelector('#movieCaptions').disabled"), "Both tools stay available")
    d.command("find cuts")
    check(d.seen(".tool-bar") and "Select a video clip" not in d.toast(), d.toast())
    d.page.locator(".tool-shut").click()
    # An export waits for the answer, so it never uses a file that was swapped meanwhile.
    d.ev("editorDesk.exportMovie()")
    start = d.page.locator("[aria-label='Start local export']")
    start.wait_for(timeout=60000)
    d.ev("()=>{heard.asked=[]}")
    start.click()
    d.page.wait_for_timeout(1000)
    check(not d.asked("render") and not d.asked("archive"), d.ev("()=>heard.asked"))
    d.ev("()=>{heard.hold=null;heard.go()}")
    d.wait("async()=>(await native('studio_movie',{action:'watch'})).jobs.length===1", 30)


def exported(d, name):
    d.open_movie(session(name, d.loose, 4))
    d.ev("editorDesk.exportMovie()")
    start = d.page.locator("[aria-label='Start local export']")
    start.wait_for(timeout=60000)
    start.click()
    d.wait("async()=>(await native('studio_movie',{action:'watch'})).jobs.some(j=>j.status==='done'||j.status==='error')", 180)
    job = d.ev("async()=>(await native('studio_movie',{action:'watch'})).jobs[0]")
    check(job["status"] == "done", job)
    return job


def junction(link, to):
    done = subprocess.run(["cmd", "/c", "mklink", "/J", str(link), str(to)], capture_output=True, text=True)
    check(done.returncode == 0, done.stderr)


# How long the video is that the page can open, or nothing at all.
LENGTH = """path=>new Promise(done=>{const v=document.createElement('video');v.onloadedmetadata=()=>done(v.duration);v.onerror=()=>done(null);
  v.src=window.__TAURI__.core.convertFileSrc(path)+'?'+Math.random();setTimeout(()=>done('no answer'),15000)})"""


def links(d):
    """F3. An export folder, or an export, that became a link opens nothing behind it."""
    job = exported(d, "Linked")
    path, folder = job["result"]["path"], Path(job["result"]["path"]).parent
    check(round(d.ev(LENGTH, path)) == 4, "The export can be played")
    private = d.out / "private"
    private.mkdir()
    ff("-i", d.made["close"], "-c", "copy", private / Path(path).name)
    d.move(folder, d.out / "moved")
    junction(folder, private)
    d.ev("async()=>{await editorDesk.queue()}")
    d.page.wait_for_timeout(500)
    check(d.ev(LENGTH, path) is None, ("The page opened a private file through the link", d.ev(LENGTH, path)))
    d.quiet()
    d.button("Check this file").click()
    d.wait("w=>document.querySelector('#utility').innerText.includes(w)", 15, LINKED)
    check(d.jobs() == [], d.jobs())
    folder.rmdir()
    d.move(d.out / "moved", folder)
    d.ev("async()=>{await editorDesk.queue()}")
    check(round(d.ev(LENGTH, path)) == 4, "An ordinary folder again")
    d.move(Path(path), d.out / "kept.mp4")
    try:
        os.symlink(private / Path(path).name, path)
    except OSError as e:
        return print("NOT TRIED: Windows did not make a link to a file.", e)
    d.ev("async()=>{await editorDesk.queue()}")
    d.page.wait_for_timeout(500)
    check(d.ev(LENGTH, path) is None, "The page opened a private file, because the export itself is a link")


def closing(d):
    """F2. With the movies folder moved out of the library behind a link, Studio says why and still closes."""
    job = exported(d, "Linked")
    movies, outside = Path(job["result"]["path"]).parents[1], d.out.with_name(d.out.name + "-outside")
    d.move(movies, outside)
    for last in (False,) * 20 + (True,):
        try:
            junction(movies, outside)
            break
        except AssertionError:
            # Studio looked for its folder just now, and made an empty one.
            check(not last, "The link could not be made")
            movies.rmdir()
    d.quiet()
    d.ev("()=>{editorDesk.queue().catch(e=>{window.refusal=String(e.message||e)})}")
    d.wait("()=>(window.refusal||'').includes('The movies folder in your library now points somewhere else')")
    d.ev("panels.hide(false)")
    d.close()


def versions(d):
    """Finished versions have a folder of their own. They stay within reach while the movies folder is a link."""
    job = exported(d, "Linked")
    d.ev("async()=>{await editorDesk.queue()}")
    d.button("Make versions").click()
    d.wait(SEEN, 20, ".tool-places")
    for box in d.page.locator(".tool-places input[type=checkbox]").all():
        box.set_checked(box.get_attribute("value") == "square")
    d.page.locator("[data-task=go]").click()
    d.wait("()=>toolDesk.jobs().some(j=>j.tool==='versions'&&j.status==='done')", 240)
    d.ev("panels.hide(false)")
    project = d.saved()
    movies, outside = Path(job["result"]["path"]).parents[1], d.out.with_name(d.out.name + "-versions")
    d.close()
    movies.rename(outside)
    junction(movies, outside)
    with d.again() as d:
        # Exports is the first thing opened, so nothing else has asked for the versions yet.
        d.ev("async id=>{await projectDesk.open(id);editorDesk.open()}", project)
        d.quiet()
        d.ev("()=>{window.refusal='';editorDesk.queue().catch(e=>{window.refusal=String(e.message||e)})}")
        d.wait("()=>window.refusal.includes('The movies folder in your library now points somewhere else')")
        see = d.button("See versions")
        see.wait_for(timeout=20000)
        d.shot("versions")
        see.click()
        d.wait("()=>document.querySelectorAll('.tool-version video').length===1", 30)
        check("Studio can no longer" not in d.ev(PANEL), d.ev(PANEL))
        d.ev("panels.hide(false)")
        d.close()


PARTS = {f.__name__: f for f in (locked, room, tab, listening, message, show, elsewhere, unreadable, main_mix, refused, touched, details, keys,
                                 undo, in_use, damaged, swapped, program_file, early, links, closing, versions)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--exe", type=Path, default=Path(os.environ.get("LOGICCUT_VERIFY_EXE", ROOT / "target/debug/logiccut-studio.exe")))
    parser.add_argument("--only", nargs="+", choices=list(PARTS))
    args = parser.parse_args()
    check(os.name == "nt" and args.exe.is_file(), "Use a Windows build of Studio.")
    ears = args.exe.resolve().parent / "examples/beep_engine.exe"
    check(ears.is_file(), "Build the examples of media-transcript first.")
    os.environ.update(LOGICCUT_SPEECH_ENGINE=str(ears), BEEP_LOSES_AFTER="100000")  # It then numbers its words.
    base = args.out.resolve()
    base.mkdir(parents=True, exist_ok=True)
    stamp, failed = time.strftime("%H%M%S"), []
    source = base / ("m" + stamp)
    source.mkdir()
    made = media(source)
    for number, name in enumerate(args.only or PARTS):
        out = base / f"{number:02}{stamp}"
        out.mkdir()
        try:
            with sync_playwright() as engine, Desk(args.exe.resolve(), out, engine, made) as desk:
                try:
                    PARTS[name](desk)
                    check(not desk.errors, desk.errors)
                except BaseException:
                    if desk.child.poll() is None:
                        desk.page.screenshot(path=out / "issue.png")
                    raise
            print("passed", name, flush=True)
        except Exception as e:
            failed.append(name)
            print("FAILED", name + ":", str(e)[:3000], flush=True)
            traceback.print_tb(e.__traceback__, limit=-2)
    if failed:
        sys.exit("Failed: " + ", ".join(failed))
    print("Takes and tools together verified", base)


if __name__ == "__main__":
    main()
