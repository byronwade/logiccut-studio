"""Serial editor smoke test with a disposable Studio profile and synthetic takes."""
import argparse
import json
import os
import socket
import subprocess
import tempfile
import time
import urllib.request
from pathlib import Path

from playwright.sync_api import sync_playwright

from verify_movie import check, ff, file_hash

ROOT = Path(__file__).resolve().parents[1]


def verify_take_frame(src, proof):
    """Compare a generated native recording with its real output frame."""
    from verify_movie import service
    source=service.probe(src)
    rendered=service.probe(proof)
    canvas=(source["width"],source["height"])
    check(canvas==(rendered["width"],rendered["height"]),"The proof must use the take resolution")
    def decode(path,*args):
        return ff(*args,"-i",path,"-map","0:V:0","-an","-frames:v","1",
                  "-vf","scale=480:270:flags=area,format=rgb24","-threads","1","-f","rawvideo","pipe:1")
    a=decode(src,"-ss","0.3")
    b=decode(proof)
    check(len(a)==len(b)==480*270*3,"Decoded take and proof pixels")
    chosen=[i for i in range(0,len(a),3) if max(a[i:i+3]+b[i:i+3])>124]
    check(len(chosen)>64,"A nonempty title must be visible")
    error=sum(abs(a[i+j]-b[i+j]) for i in chosen for j in range(3))/(3*len(chosen))
    check(error<16,f"Title sample error {error:.2f}")
    return {"canvas":list(canvas),"comparedTitlePixels":len(chosen),"meanByteError":round(error,3)}


def inputs(out):
    takes = out / "takes"
    takes.mkdir()
    camera = takes / "Camera · A.mp4"
    sound = takes / "Narration.wav"
    music = takes / "Theme.wav"
    ff("-f", "lavfi", "-i", "gradients=size=640x360:rate=30:duration=4:c0=0x0A1734:c1=0x985334:c2=0xE7B574:nb_colors=3:speed=.08:seed=27",
       "-vf", "format=yuv420p", "-c:v", "libx264", "-crf", "12", "-preset", "veryfast", "-threads", "2", camera)
    ff("-f", "lavfi", "-i", "aevalsrc=if(between(t\\,1\\,2.7)\\,0\\,0.24*sin(2*PI*400*t)):d=4:s=48000",
       "-c:a", "pcm_s16le", sound)
    ff("-f", "lavfi", "-i", "aevalsrc=0.08*sin(2*PI*200*t)*(sin(6*t)+1):d=4:s=48000", "-c:a", "pcm_s16le", music)
    return {
        "name": "Golden hour",
        "width": 640, "height": 360, "fps": 30, "duration": 4,
        "layers": [
            {"name": "Music", "role": "music", "clips": [{"path": str(music)}]},
            {"name": "Dialogue", "role": "dialogue", "clips": [{"path": str(sound)}]},
            {"name": "Picture", "role": "picture", "clips": [{"path": str(camera)}]},
            {"name": "Titles", "role": "title", "clips": [{"text": "Golden hour", "size": 48, "x": 0, "w": 640, "y": 100, "h": 160}]},
        ],
        "markers": [{"name": "Intro", "at": 1}],
    }


def verify(p, out, session, graphics=False, extended=False, roundtrip=False, compositions=False, only=None):
    errors = []
    p.on("pageerror", lambda e: errors.append(str(e)))
    p.on("console", lambda m: errors.append(m.text[:350]) if m.type == "error" else None)
    p.set_default_timeout(18000)

    def shot(tag, delay=250):
        p.wait_for_timeout(delay)
        p.screenshot(path=out / (tag + ".png"))
        print(tag, flush=True)

    def act(op, **params):
        return p.evaluate("a=>editorDesk.action(a)", {"tool": "movie", "op": op, **params})

    def wait(expr, timeout=15000):
        until = time.monotonic() + timeout / 1000
        while not p.evaluate(expr):
            if time.monotonic() > until:
                raise RuntimeError(expr)
            p.wait_for_timeout(100)

    def context():
        return p.evaluate("editorDesk.context()")

    def recovery_check(saved):
        previous=context()["clipCount"]
        for n, payload in enumerate([{"format":"logiccut.edits/99","data":[{"original":"Unrecognized version"}]},
                                     {"format":"logiccut.edits/1","items":[{"data":{"damaged":True}}]}]):
            # Each case starts with a clean, synthetic collection. Do not
            # carry source IDs from a restored case into its successor.
            p.evaluate("n=>projectDesk.open(null,null,'Recovery test '+n)", n)
            p.evaluate("payload=>editorDesk.restore(payload)",payload)
            p.evaluate("showRoom('design')")
            p.evaluate("async n=>{await webGraphics.add('lower',current(),{title:'Recovery check '+n},null,false);await webGraphics.drain()}",n)
            doc_id=p.evaluate("async name=>(await projectDesk.save(true,true,name)).id", "Recovery fixture "+str(n))
            p.evaluate("id=>projectDesk.open(id)",doc_id)
            check(p.evaluate("editorDesk.serialize()")==payload, "Preserve unreadable edit after a scene change")
        p.evaluate("d=>editorDesk.restore(d)",saved)
        p.evaluate("editorDesk.open()")
        check(context()["clipCount"]==previous,"Restore valid movie")

    def clipboard_check():
        def active_data():
            return p.evaluate("()=>{const d=editorDesk.serialize();return d.items.find(s=>s.id===d.current).data}")

        source=json.loads(json.dumps(session))
        for layer in source["layers"][1:]:
            layer["clips"][0]["group"]="take_group"
        p.evaluate("(s)=>editorDesk.importSession(s)",source)
        original=active_data()
        video=next(c for c in context()["clips"] if c["kind"]=="video")
        act("select",clip=video["id"])
        p.focus("#movieRail")
        p.keyboard.press("Control+c")
        p.keyboard.press("Control+d")
        check(context()["clipCount"]==7,"Duplicate selected picture with linked title and sound")
        copied=[c for c in active_data()["clips"] if c["at"]>=120]
        check(len(copied)==3 and len({c["group"] for c in copied})==1,"New linked copy")
        check(copied[0]["group"]!="take_group","Independent group identity")
        p.keyboard.press("Control+z")
        check(active_data()==original,"Undo duplicate")
        p.evaluate("editorDesk.create()")
        p.fill("[aria-label='Movie name']","Alternate cut")
        p.locator(".movie-sheet select").last.select_option("24")
        p.click("[aria-label='Create timeline']")
        p.focus("#movieRail")
        p.keyboard.press("Control+v")
        wait("()=>editorDesk.context()?.clipCount===3",45000)
        target=active_data()
        check(target["rate"]=="24" and len(target["assets"])==2,"Only needed files are linked")
        check(all(c["at"]==0 and c["n"]==96 for c in target["clips"]),"Frame-rate conversion")
        title=next(c for c in target["clips"] if c["kind"]=="title")
        check(title["size"]==144 and title["y"]==300,"Canvas conversion")
        check(len({c["group"] for c in target["clips"]})==1 and title["group"]!="take_group","Pasted clips linked")
        wait("()=>Array.from(document.querySelectorAll('#moviePlane video')).some(v=>v.videoWidth===640)")
        shot("clipboard")
        p.focus("#movieRail")
        p.keyboard.press("Control+z")
        check(not active_data()["clips"] and not active_data()["assets"],"Undo relink and placements together")
        check(p.evaluate("editorDesk.serialize().items.some(d=>d.data.title==='Golden hour')"),"Original edit retained")
        p.keyboard.press("Control+y")
        check(active_data()==target,"Exact redo of pasted edit")

    def shortcuts_check():
        p.evaluate("(s)=>editorDesk.importSession(s)",session)
        video=next(c for c in context()["clips"] if c["kind"]=="video")
        act("select",clip=video["id"])
        act("seek",at=1)
        count=context()["clipCount"]
        p.click("#movieMenu")
        p.click(".movie-menu [aria-label='Shortcuts']")
        search=p.locator("[aria-label='Find a movie shortcut']")
        search.fill("split")
        field=p.locator("[aria-label='Split at playhead shortcut']")
        check(field.input_value()=="S","Default split shortcut")
        field.press("t")
        check(field.input_value()=="S" and "already used" in p.locator(".movie-key-message").inner_text(),"Duplicate warning")
        field.press("Control+Shift+F7")
        check(field.input_value()=="Ctrl+Shift+F7","New shortcut")
        wait("async()=>(await api('bootstrap')).settings.movieShortcuts?.split==='Ctrl+Shift+F7'")
        check(context()["clipCount"]==count,"No editing while entering a shortcut")
        search.fill("")
        shot("shortcuts")
        p.evaluate("panels.hide(false)")
        p.focus("#movieRail")
        p.keyboard.press("s")
        check(context()["clipCount"]==count,"Old shortcut released")
        p.keyboard.press("Control+Shift+F7")
        check(context()["clipCount"]==count+1,"Remapped split")
        p.keyboard.press("Control+z")
        check(context()["clipCount"]==count,"Undo remapped split")
        p.focus("#movieSearch")
        p.keyboard.press("Control+Shift+F7")
        check(context()["clipCount"]==count,"Typing focus protects timeline")
        p.evaluate("editorDesk.shortcuts()")
        p.click("[aria-label='Restore Split at playhead to S']")
        wait("async()=>!(await api('bootstrap')).settings.movieShortcuts?.split")
        p.evaluate("panels.hide(false)")
        p.focus("#movieRail")
        # A temporary visual state exercises event precedence without starting
        # any countdown, issuing a production command or contacting outputs.
        received=p.evaluate("""()=>{
            const overlay=document.getElementById('countdown'),hidden=overlay.hidden;
            let got=false;
            const intercept=()=>{got=true;};
            try{
                overlay.hidden=false;
                document.addEventListener('keydown',intercept,true);
                const key=new KeyboardEvent('keydown',{key:'s',code:'KeyS',bubbles:true,cancelable:true});
                document.body.dispatchEvent(key);
                return {prevented:key.defaultPrevented,leaked:got};
            }finally{
                overlay.hidden=hidden;document.removeEventListener('keydown',intercept,true);
            }
        }""")
        check(received == {"prevented": True, "leaked": False}, ("Countdown owns keyboard focus", received))
        check(context()["clipCount"] == count, "Countdown protects the timeline")
        p.keyboard.press("s")
        check(context()["clipCount"]==count+1,"Restored shortcut")
        p.keyboard.press("Control+z")
        p.keyboard.press("Control+Shift+e")
        p.wait_for_selector("[aria-label='Start local export']")
        p.evaluate("panels.hide(false)")

    def formats_check():
        """Common formats first, professional ones one step away, each explained, and one really exported."""
        p.evaluate("(s)=>editorDesk.importSession(s)",session)
        p.click("#movieSound")
        panel=p.locator(".movie-option-stack")
        formats=p.locator("[aria-label='Export format']")
        about=p.locator("#movieFormatAbout")
        more=p.locator("[aria-label='Professional formats']")
        start=p.locator("[aria-label='Start local export']")
        def choices(group=False):
            return p.evaluate("g=>[...document.querySelectorAll(`[aria-label='Export format'] ${g?'optgroup ':''}option`)].map(o=>o.value)",group)
        def tab(name):
            p.locator(f".movie-segments [aria-label='{name}']").click()
        if only=="formats":
            # The first look at the list. Make that one check fail to see the way back.
            p.evaluate("""()=>{
                const real=window.fetch;
                window.fetch=async(url,init)=>{
                    if(!String(url?.url||url).includes('studio_movie'))return real(url,init);
                    window.fetch=real;
                    return new Response(JSON.stringify('FFmpeg did not answer.'),{headers:{'Content-Type':'application/json','Tauri-Response':'error'}});
                };
            }""")
            p.evaluate("void editorDesk.exportMovie()")
            again=p.locator("[aria-label='Check the formats again']")
            again.wait_for()
            check("FFmpeg did not answer" in panel.inner_text(),"Explain why the list is missing")
            shot("formats-failed")
            again.click()
            p.locator("[aria-label='Checking formats']").wait_for()
            shot("formats-checking",0)
            tab("Project")
            check(formats.input_value()=="archiveMovie" and start.is_enabled(),"Project files need no format check")
            tab("Video")
            formats.wait_for(timeout=95000)
        else:
            p.evaluate("editorDesk.exportMovie()")
        check(formats.input_value()=="web" and "almost everywhere" in about.inner_text(),"Start with the format that plays everywhere")
        check(not more.is_checked() and not choices(True),"Professional formats start out of the way")
        shot("formats-common")
        common={}
        for name in ("Video","Master","Audio","Still"):
            tab(name)
            common[name]=choices()
            check(2<=len(common[name])<=6,("Short first list",name,common[name]))
        tab("Master")
        more.click()
        check(more.is_checked() and more.evaluate("n=>n===document.activeElement"),"Keep the keyboard on the control")
        seen=set()
        for name in common:
            tab(name)
            full=choices()
            check(full[:len(common[name])]==common[name] and full[len(common[name]):]==choices(True) and choices(True),("Common formats stay first",name,full))
            for key in full:
                formats.select_option(key)
                text=about.inner_text()
                check(formats.input_value()==key and 20<len(text)<=120 and text.endswith("."),("Describe",key,text))
                seen.add(key)
        check(len(seen)==54,("Every format is reachable",len(seen)))
        tab("Master")
        formats.select_option("prores_lt")
        check(start.is_enabled(),"A normal size can be exported")
        shot("formats-professional")
        more.click()
        check(formats.input_value() in common["Master"],"Hiding professional formats returns to a common one")
        more.click()
        formats.select_option("prores_lt")
        # The queue check may have left finished exports behind.
        finished="document.querySelectorAll('#movieQueueList [aria-label^=\"Save a copy of\"]').length"
        before_export=p.evaluate("async ()=>(await native('studio_movie',{action:'watch'})).jobs.filter(j=>j.status==='done').length")
        start.click()
        wait(f"()=>{finished}==={before_export+1}",120000)
        job=p.evaluate("async ()=>(await native('studio_movie',{action:'watch'})).jobs")[0]
        path=Path(job["result"]["path"]).resolve()
        check(path.is_relative_to(out/"movies"),path)
        found=json.loads(subprocess.run(["ffprobe","-v","error","-count_frames","-select_streams","v:0","-show_entries",
            "stream=codec_name,profile,pix_fmt,nb_read_frames,width,height","-of","json",str(path)],capture_output=True,check=True,timeout=120).stdout)["streams"][0]
        check([found["codec_name"],found["profile"],found["nb_read_frames"],found["width"],found["height"]]==["prores","LT","120",640,360],found)
        print("Decoded",found,flush=True)
        shot("formats-done")
        p.evaluate("(s)=>editorDesk.importSession(s)",{**session,"width":1080,"height":1920})
        p.evaluate("editorDesk.exportMovie()")
        tab("Master")
        if not more.is_checked():
            more.click()
        formats.select_option("cineform")
        check(start.is_disabled() and "divides by 16" in panel.inner_text(),"Explain a size this format cannot take")
        shot("formats-size")
        p.locator("[aria-label='Dimensions']").select_option("720x1280")
        check(start.is_enabled() and "divides by 16, and" not in panel.inner_text(),"Another size fixes it")
        # Fast loops play too slowly in browsers, so the panel shows the frames the file will have.
        p.evaluate("(s)=>editorDesk.importSession(s)",{**session,"fps":120})
        p.evaluate("editorDesk.exportMovie()")
        tab("Video")
        spec=p.locator(".movie-spec")
        formats.select_option("web")
        check("480 frames · 120 fps" in spec.inner_text(),spec.inner_text())
        formats.select_option("gif")
        check("200 frames · 50 fps" in spec.inner_text(),spec.inner_text())

    def queue_check():
        from verify_movie import audio, rms
        p.evaluate("(s)=>editorDesk.importSession(s)",session)
        p.click("#movieSound")
        original=p.evaluate("editorDesk.serialize()")
        submitted=p.evaluate("""async()=>{
            const waitFor=async(test)=>{
                const until=performance.now()+15000;
                while(!test()){
                    if(performance.now()>until)throw Error('The export list did not update');
                    await new Promise(done=>setTimeout(done,10));
                }
            };
            for(const count of [1,2]){
                await editorDesk.exportMovie();
                document.querySelector('[aria-label="Start local export"]').click();
                await waitFor(()=>document.querySelectorAll('#movieQueueList .movie-job').length===count);
            }
            const jobs=(await native('studio_movie',{action:'watch'})).jobs;
            if(jobs.length!==2||jobs[0].status!=='queued'||jobs[1].status!=='running')throw Error('Serial export state '+JSON.stringify(jobs.map(j=>j.status)));
            // Stop the waiting job before the running one can exit.
            for(const job of jobs){
                const button=document.querySelector('#movieQueueList button[data-task="'+job.id+'"]');
                if(button?.getAttribute('aria-label')!=='Cancel this export')throw Error('Missing cancel action');
                button.click();
                await waitFor(()=>document.querySelector('#movieQueueList button[data-task="'+job.id+'"]')?.getAttribute('aria-label')==='Review current edit and retry');
            }
            return jobs.map(j=>j.status);
        }""")
        check(submitted==["queued","running"],submitted)
        shot("cancelled")
        p.locator("[aria-label='Review current edit and retry']").first.click()
        p.locator(".movie-segments [aria-label='Audio']").click()
        p.locator("[aria-label='Export format']").select_option("wav")
        p.locator("[aria-label='Sound source']").select_option("role:dialogue")
        shot("retry-dialogue")
        p.click("[aria-label='Start local export']")
        wait("()=>!!document.querySelector('#movieQueueList .movie-job .commit')",65000)
        jobs=p.evaluate("async ()=>(await native('studio_movie',{action:'watch'})).jobs")
        check([j["status"] for j in jobs]==["done","cancelled","cancelled"],jobs)
        result=Path(jobs[0]["result"]["path"]).resolve()
        check(result.is_relative_to(out/"movies") and result.suffix==".wav",result)
        check(not list((out/"movies").glob("*/*.mp4")),"Cancelled renders left a movie")
        check(not list((out/"movies").glob("*/build.tmp.*")),"Cancelled renders left partial files")
        mix=audio(result)
        check(len(mix)==48000*2*4 and rms(mix[:48000])>.035,"Dialogue export length and start")
        check(rms(mix[2*48000*2:2*48000*2+24000])<.00001,"Music excluded from dialogue")
        check(p.evaluate("editorDesk.serialize()")==original,"Export preserved movie decisions")
        shot("queue-done")

    def alpha_check():
        p.evaluate("(s)=>editorDesk.importSession(s)", session)
        p.click("#movieSound")
        placed = p.evaluate("path=>editorDesk.importAnimation({id:'alpha-rig',path,name:'Transparent plate',at:0})",
                            str(out / "takes" / "plate.mov"))
        act("select", clip=placed["clip"])
        ready = "()=>{const i=document.querySelector('.movie-paused-frame');return i&&!i.hidden&&i.complete&&i.naturalWidth===192}"
        def sample(n):
            wait(ready, 65000)
            colors = p.evaluate("""()=>{
                const img=document.querySelector('.movie-paused-frame');
                const ctx=document.createElement('canvas').getContext('2d');
                ctx.drawImage(img,0,0);
                return [32,96,160].map(x=>Array.from(ctx.getImageData(x,24,1,1).data));
            }""")
            check(colors[0][3]==0 and abs(colors[1][3]-128)<=2 and colors[2][3]==255, colors)
            check(abs(colors[2][0]-20-6*n)<=4, f"Expected plate {n}. Got {colors}")
        sample(0)
        p.evaluate("""async()=>{for(const n of [20,4,27,8,14])
            await editorDesk.action({tool:'movie',op:'seek',at:n/30});}""")
        sample(14)
        shot("paused-animation")
        p.evaluate("editorDesk.renderPreview(true)")
        wait("() => document.querySelector('.movie-proof-content img')?.naturalWidth===640",45000)
        p.locator(".movie-compare-bar input").evaluate("(el)=>{el.value=47;el.dispatchEvent(new Event('input'))}")
        wait("() => document.querySelector('img.movie-compare')?.naturalWidth===192")
        shot("alpha-compare")
        p.click(".movie-compare-bar button")
        act("seek",at=.1)
        sample(3)
        act("seek",at=.9)
        sample(27)

    def compositions_check(saved):
        def project():
            return p.evaluate("()=>{const d=editorDesk.serialize();return d.items.find(s=>s.id===d.current).data}")

        path=session["layers"][2]["clips"][0]["path"]
        example={"name":"Three cameras","width":640,"height":360,"fps":30,"duration":3,
                 "layers":[{"name":name,"role":"picture","angle":True,
                            "clips":[{"path":path,"in":pos/30,"duration":3}]} for name,pos in
                           (("Wide",0),("Medium",6),("Close",18))],
                 "multicam":{"cuts":[{"start":1,"layer":2}]}}
        p.evaluate("s=>editorDesk.importSession(s)",example)
        wait("() => document.querySelectorAll('.movie-angle-card').length===3")
        act("seek",at=.8)
        p.keyboard.press("2")
        wait("() => document.querySelectorAll('.movie-camera-mark').length===2")
        angles=project()["angles"]
        check([c["at"] for c in angles["cuts"]]==[0,24,30],angles)
        check(angles["cuts"][1]["track"]==angles["tracks"][1],"Angle keyboard cut")
        p.locator(".movie-angle-card").first.click()
        check(project()["angles"]["cuts"][1]["track"]==angles["tracks"][0],"Replace cut")
        act("undo")
        check(project()["angles"]==angles,"Undo replacement")
        wait("() => Array.from(document.querySelectorAll('.movie-angle-thumb img')).filter(i=>i.naturalWidth).length===3",65000)
        response=p.evaluate("editorDesk.prompt('cut to camera 1 at 1.5 seconds')")
        check(response and project()["angles"]["cuts"][-1]["at"]==45,"Prompted frame cut")
        check(context()["cameras"][0]["active"],"Camera context reflects playhead")
        act("undo")
        shot("angles")
        p.click("#movieInsert")
        p.click(".movie-menu button[aria-label='Nested movie']")
        p.click("[aria-label='Create a parent movie with this edit inside']")
        check(project()["nests"][0]["n"]==90,"Nested duration")
        p.click(".movie-nest")
        p.fill("[aria-label='First source frame']","10f")
        p.fill("[aria-label='End before']","70f")
        shot("nested-settings")
        p.click("[aria-label='Update from original']")
        wait("()=>editorDesk.context()?.duration===2")
        check(context()["duration"]==2,"Trim linked movie")
        shot("nested")
        p.click(".movie-nest",button="right")
        p.click(".movie-menu [aria-label='Detach as editable layers']")
        check(not project()["nests"] and all(not t.get("locked") for t in project()["tracks"]),"Detach layers")
        act("undo")
        copy=p.evaluate("editorDesk.serialize()")
        p.evaluate("d=>editorDesk.restore(d)",copy)
        check(project()["nests"][0]["n"]==60,"Nested recovery")
        p.evaluate("editorDesk.suspend()")
        check(context() is None,"Animation suspension")
        p.evaluate("showRoom('edit')")
        check(context()["clipCount"]>0,"Edit brings the movie back after an animation")
        p.evaluate("editorDesk.open()")
        placed=p.evaluate("path=>editorDesk.importAnimation({id:'synthetic-rig',path,name:'Trail sign',at:.5})",path)
        check(placed["clip"] and placed["id"]=="synthetic-rig","Linked shot")
        act("select",clip=placed["clip"])
        act("trim",start=.8,end=2.7)
        p.evaluate("editorDesk.animationBridge(args=>{window.lastAnimation=args;})")
        shot_clip=p.locator('.movie-block[data-item="'+placed["clip"]+'"]')
        shot_clip.click(button="right")
        p.click(".movie-menu [aria-label='Edit animation']")
        wait("()=>window.lastAnimation?.id==='synthetic-rig'")
        p.evaluate("window.lastAnimation=null")
        shot_clip.dblclick()
        wait("()=>window.lastAnimation?.id==='synthetic-rig'")
        opened=p.evaluate("window.lastAnimation")
        check(opened["edit"]==placed["edit"] and opened["clip"]==placed["clip"],"Edit original shot reference")
        request={**placed,"id":"synthetic-rig-2","previous":placed["id"],"name":"Revision","path":path}
        updated=p.evaluate("o=>editorDesk.importAnimation(o)",request)
        check({**placed,"id":request["id"]}==updated,"Update existing shot")
        clip=next(c for c in project()["clips"] if c["id"]==placed["clip"])
        check((clip["at"],clip["n"],clip["src"],clip["name"],clip["animation"])==(24,57,.3,"Revision",request["id"]),clip)
        p.evaluate("window.lastAnimation=null")
        shot_clip.dblclick()
        wait("()=>window.lastAnimation?.id==='synthetic-rig-2'")
        stale=p.evaluate("async o=>{try{await editorDesk.importAnimation(o);return false}catch{return true}}",
                         {**request,"id":"synthetic-rig-3"})
        check(stale,"Stale render rejected")
        act("undo")
        check(next(c for c in project()["clips"] if c["id"]==placed["clip"])["animation"]==placed["id"],"Undo revision")
        act("redo")
        check(next(c for c in project()["clips"] if c["id"]==placed["clip"])==clip,"Redo revision")
        shot("updated-shot")
        p.evaluate("d=>editorDesk.restore(d)",saved)

    try:
        wait("() => !!window.studio?.state?.studio", timeout=18000)
        check(p.evaluate("studio.state.studio.obs_mode==='native'") == graphics, "Unexpected compositor")
        for f in (ROOT / "studio-ui").glob("movie*"):
            source = f.read_text(encoding="utf-8-sig")
            actual = p.evaluate("async f => (await fetch(f)).text()", f.name)
            check(source == actual.replace("\r\n", "\n"), f"Rebuild with {f.name}")
        p.evaluate("showRoom('edit')")
        shot("source")
        if not context():
            if p.locator('#movieStart').is_visible(): p.click('#movieStart')
            elif p.locator('#headerTimeline').is_visible(): p.click('#headerTimeline')
            else: p.evaluate('editorDesk.open()')
        p.wait_for_selector("#movieDesk")
        shot("first")
        check(context()["clipCount"] == 0, "Blank timeline")
        if graphics:
            # The graphics-only compositor forbids capture devices and live outputs.
            p.evaluate("async()=>{showRoom('design');await webGraphics.add('lower',current(),{title:'Edit take',subtitle:'Graphics recording'},null,false);await webGraphics.drain()}")
            p.wait_for_timeout(400)
            shot("generated-title")
            p.evaluate("()=>tool('obs_start_recording')")
            try:
                p.wait_for_timeout(1900)
            finally:
                source = p.evaluate("async()=>(await tool('obs_stop_recording')).config.output_path")
            src = Path(source).resolve()
            check(src.is_relative_to(out) and src.is_file() and src.stat().st_size > 0, "Graphics take")
            before = file_hash(src)
            p.evaluate("path=>editorDesk.editTake({path})", source)
            c = context()
            check(c["clipCount"] == 1 and c["duration"] > 0, c)
            check(src.stem not in p.locator("#movieDesk").inner_text() or len(src.stem)!=36, "Friendly take name")
            act("seek", at=.3)
            p.evaluate("editorDesk.renderPreview(true)")
            wait("() => document.querySelector('.movie-proof-content img')?.naturalWidth>0")
            shot("take-proof")
            proofs=list((out/"movies").glob("*/*.png"))
            check(len(proofs)==1,"One active preview frame")
            measured=verify_take_frame(src,proofs[0])
            (out/"take-proof.json").write_text(json.dumps(measured),encoding="utf-8")
            print("Verified title",measured,flush=True)
            p.click(".movie-compare-bar button")
            act("split", at=.4)
            check(context()["clipCount"] == 2, context())
            check(file_hash(src) == before, "Take remains unchanged")
            p.evaluate("editorDesk.restore(null)")
            if not context(): p.evaluate('editorDesk.open()')
        if only:
            before=p.evaluate("editorDesk.serialize()")
            cases={"compositions":lambda:compositions_check(before),"alpha":alpha_check,
                   "recovery":lambda:recovery_check(before),"queue":queue_check,"formats":formats_check,"shortcuts":shortcuts_check,"clipboard":clipboard_check}
            failures=[]
            for key,fn in cases.items():
                if only=="controls":
                    if key not in ("compositions","shortcuts","clipboard"):
                        continue
                elif only not in (key,"integration"):
                    continue
                if only in ("integration","controls"):
                    p.evaluate("panels.hide(false)")
                    p.evaluate("d=>editorDesk.restore(d)",before)
                    p.evaluate("editorDesk.open()")
                print("Checking",key,flush=True)
                try:
                    fn()
                    print("Passed",key,flush=True)
                except Exception as exc:
                    print("Failed",key,exc,flush=True)
                    shot(key+"-failure")
                    failures.append(exc)
            if failures:
                raise ExceptionGroup("Movie verification failures",failures)
            check(not errors, errors)
            return
        imported = p.evaluate("(s)=>editorDesk.importSession(s)", session)
        check(imported["clips"] == 4, imported)
        p.click("#movieSound")  # Keep the synthetic tone out of the room.
        wait("() => Array.from(document.querySelectorAll('#moviePlane video')).some(v=>v.videoWidth===640)")
        c = context()
        check("path" not in json.dumps(c) and "Golden hour" not in json.dumps(c), "Context privacy")
        video = next(k["id"] for k in c["clips"] if k["kind"] == "video")
        speaker = next(k["id"] for k in c["clips"] if k["role"] == "dialogue")
        act("select", clip=video)
        act("seek", at=1.5)
        wait("() => document.querySelectorAll('.movie-wave').length === 2 && Array.from(document.querySelectorAll('.movie-filmstrip img')).filter(i => i.naturalWidth).length >= 3", 65000)
        shot("timeline", 500)
        p.click("#movieSplit")
        check(context()["clipCount"] == 5, context())
        p.click("#movieUndo")
        check(context()["clipCount"] == 4, context())
        act("select", clip=video)
        act("seek", at=0.5)
        p.click("#movieProps")
        shot("properties")
        p.evaluate("panels.hide(false)")
        p.evaluate("editorDesk.renderPreview(true)")
        wait("() => document.querySelector('.movie-proof-content img')?.naturalWidth===640")
        p.locator(".movie-compare-bar input").evaluate("(el)=>{el.value=36;el.dispatchEvent(new Event('input'))}")
        shot("proof")
        p.click(".movie-compare-bar button")
        if extended:
            before = context()
            p.evaluate("editorDesk.prompt('add a title North ridge')")
            check(context()["clipCount"] == before["clipCount"] + 1, "Local edit intent")
            act("undo")
            check(context()["revision"] == before["revision"], "Restored movie decisions")
            act("select", clip=video)
            act("seek", at=.5)
            p.click("#moviePlay")
            wait("() => editorDesk.context().at > .83")
            p.click("#moviePlay")
            check(p.evaluate("document.querySelector('#moviePlay').dataset.label==='Play'"), "Pause")
            p.click("#headerGrade")
            p.locator("[aria-label='Exposure']").evaluate("(el)=>{el.value=0.8;el.dispatchEvent(new Event('input'))}")
            wait("() => !!document.querySelector('#moviePlane video')?.style.filter")
            shot("grade")
            p.evaluate("panels.hide(false)")
            act("undo")
            act("select", clip=video)
            act("seek", at=.5)
            p.evaluate("editorDesk.renderPreview(false)")
            wait("() => document.querySelector('.movie-proof-content video')?.readyState>=2")
            shot("rendered")
            p.click(".movie-compare-bar button")
            clip = p.locator(f'.movie-block[data-item="{video}"]')
            clip.click(button='right')
            wait("() => !!document.querySelector('.movie-menu button')")
            shot("clip-menu")
            p.keyboard.press("Escape")
            edge=clip.locator("[data-edge='right']").bounding_box()
            x, y = edge["x"]+edge["width"]*.5, edge["y"]+edge["height"]*.5
            p.mouse.move(x,y)
            p.mouse.down()
            p.mouse.move(x-90, y, steps=6)
            p.mouse.up()
            check(next(c["end"] for c in context()["clips"] if c["id"]==video)<4, "Pointer-edge trim")
            p.keyboard.press("Control+z")
            check(next(c["end"] for c in context()["clips"] if c["id"]==video)==4, "Keyboard undo")
        act("select", clip=speaker)
        p.evaluate("editorDesk.reviewPauses()")
        check(p.locator(".movie-pause-list input").count() == 1, "Quiet passage")
        p.check(".movie-pause-list input")
        shot("pauses")
        p.click("[aria-label='Ripple selected pauses across tracks']")
        check(2.55 < context()["duration"] < 2.9, context())
        check(context()["clipCount"] == 8, "Ripple also split music and picture")
        act("undo")
        check(context()["duration"] == 4 and context()["clipCount"] == 4, "Restored edit")
        saved = p.evaluate("editorDesk.serialize()")
        p.evaluate("editorDesk.restore(null)")
        check(context() is None, "Clear")
        p.evaluate("d=>editorDesk.restore(d)", saved)
        check(context()["clipCount"] == 4, context())
        wait("() => Array.from(document.querySelectorAll('#moviePlane video')).some(v=>v.videoWidth===640)")
        p.evaluate("editorDesk.exportMovie()")
        shot("export")
        p.click("[aria-label='Start local export']")
        wait("() => !!document.querySelector('#movieQueueList .movie-job .commit')", 18000)
        shot("exported")
        p.evaluate("panels.hide(false)")
        outputs = list((out/"movies").glob("*/*.mp4"))
        check(outputs and all(f.stat().st_size for f in outputs), outputs)
        if roundtrip:
            def active_movie():
                return p.evaluate("()=>{const d=editorDesk.serialize();return d.items.find(s=>s.id===d.current).data}")

            def intent(prompt):
                reply=p.evaluate("q=>editorDesk.prompt(q)", prompt)
                check(reply and reply["cards"] and reply["cards"][0]["status"]=="done", reply)

            before=context()
            original=active_movie()
            check(len(before["assets"])==3, "Linked media")
            ident=next(i["id"] for i in before["assets"] if i["kind"]=="video")
            check(p.evaluate("id=>editorDesk.assetLabel(id)",ident)=="Camera · A.mp4","Operator label")
            check("Camera" not in json.dumps(before) and ".mp4" not in json.dumps(before),"Metadata privacy")
            intent('place "Camera · A.mp4" at 2 seconds')
            check(context()["duration"]==6, "Place at time")
            shot("place")
            act("undo")
            intent('place "Theme.wav" on Music at 4 seconds')
            check(context()["duration"]==8, "Place on named track")
            act("undo")
            act("select",clip=video)
            act("trim",start=.1,end=3)
            intent("slip selected clip by 0.2 seconds")
            check(abs(next(c["src"] for c in active_movie()["clips"] if c["id"]==video)-.3)<1e-7, "Slip")
            act("undo")
            act("undo")
            title=next(c["id"] for c in context()["clips"] if c["kind"]=="title")
            act("select",clip=title)
            intent('change the title to "Byron Wade"')
            intent("make the title black")
            changed=next(c for c in active_movie()["clips"] if c["id"]==title)
            check(changed["text"]=="Byron Wade" and changed["color"]=="#000000", "Edit existing text")
            shot("caption-color")
            act("undo")
            act("undo")
            act("select",clip=video)
            act("trim",start=.2,end=2)
            intent("ripple delete selected clip")
            check(abs(context()["duration"]-2.2)<.001, "Ripple by prompt")
            act("undo")
            act("undo")
            check(active_movie()==original, "All prompts undone")
            offline=json.loads(json.dumps(saved))
            item=next(d for d in offline["items"] if d["id"]==offline["current"])
            target=next(a for a in item["data"]["assets"] if a["kind"]=="video")
            target["path"]=str(out/"takes"/"missing.mp4")
            p.evaluate("d=>editorDesk.restore(d)",offline)
            check(not any(a["kind"]=="video" for a in context()["assets"]), "Offline media unavailable to assistants")
            p.evaluate("editorDesk.exportMovie()")
            check(p.locator("[aria-label='Start local export']").is_disabled(), "Offline preflight")
            shot("offline")
            p.evaluate("panels.hide(false)")
            recovery_check(saved)
        if compositions:
            compositions_check(saved)
        p.evaluate("editorDesk.source()")
        check(context() is None, "Exit timeline")
        p.evaluate("showRoom('design');showRoom('edit')")
        check(context() is None, "The clip view stays open until the timeline is chosen")
        shot("legacy")
        check(not errors, errors)
    except Exception:
        print("error", errors, flush=True)
        shot("failure")
        print(p.evaluate("document.body.innerText.slice(-1000)"))
        raise
    finally:
        (out / "errors.json").write_text(json.dumps(errors), encoding="utf-8")


def run(root, exe, graphics, extended, roundtrip, compositions=False, only=None):
    root.mkdir(parents=True, exist_ok=True)
    out = Path(tempfile.mkdtemp(prefix="edit-ui-", dir=root))
    print(out, flush=True)
    session = inputs(out)
    if only in ("alpha","integration"):
        from verify_movie_tracks import make_plate
        make_plate(out / "takes" / "plate.mov")
    originals = {f: file_hash(f) for f in (out / "takes").iterdir()}
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    env = dict(os.environ, LOGICCUT_ARTIFACT_DIR=str(out), LOGICCUT_MOCK_OBS="0" if graphics else "1",
               WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f"--remote-debugging-port={port} --disable-background-networking --mute-audio --no-first-run",
               WEBVIEW2_USER_DATA_FOLDER=str(out / "webview"))
    http = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    command = [str(exe), "--verify-ui"] + (["--verify-compositor"] if graphics else [])
    child = subprocess.Popen(command, env=env, cwd=exe.parent, creationflags=subprocess.CREATE_NO_WINDOW)
    try:
        deadline = time.monotonic() + 75
        while time.monotonic() < deadline:
            check(child.poll() is None, child.returncode)
            try:
                data = json.load(http.open(f"http://127.0.0.1:{port}/json/version", timeout=1))
                break
            except OSError:
                time.sleep(.25)
        else:
            raise RuntimeError("Studio did not start")
        with sync_playwright() as engine:
            browser = engine.chromium.connect_over_cdp(data["webSocketDebuggerUrl"])
            while time.monotonic() < deadline:
                pages = [p for b in browser.contexts for p in b.pages if "tauri.localhost" in p.url]
                if pages:
                    break
                # Only a Playwright wait delivers a page that opens after connecting.
                early = next((p for b in browser.contexts for p in b.pages), None)
                early.wait_for_timeout(250) if early else browser.contexts[0].wait_for_event("page", timeout=20000)
            check(pages, "No Studio webview")
            p = pages[0]
            try:
                verify(p, out, session, graphics, extended, roundtrip, compositions, only)
            finally:
                try:
                    p.evaluate("document.querySelector('#windowClose').click()")
                except Exception:
                    pass
        child.wait(timeout=15)
        check(child.returncode == 0, child.returncode)
        check(all(file_hash(f)==h for f,h in originals.items()), "Originals changed")
    finally:
        if child.poll() is None:
            child.terminate()
            child.wait(timeout=10)
    print("Movie UI verified", out)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--exe", type=Path, default=Path(os.environ.get("LOGICCUT_VERIFY_EXE", ROOT/"target/debug/logiccut-studio.exe")))
    parser.add_argument("--graphics", action="store_true", help="Record and reopen a graphics-only take in verification mode")
    parser.add_argument("--extended", action="store_true", help="Test prompts, transport, grading, rendered playback, context actions and pointer trim")
    parser.add_argument("--roundtrip", action="store_true", help="Test protected library, offline media and production recovery")
    parser.add_argument('--compositions', action='store_true', help='Test multicamera switching, nested shots and animation linkage')
    parser.add_argument("--only", choices=["compositions","recovery","capture","alpha","formats","queue","shortcuts","clipboard","controls","integration"], help="Run a focused native smoke check")
    args = parser.parse_args()
    check(os.name=="nt" and args.exe.is_file(), "Use the --verify-ui Studio build on Windows.")
    run(args.out.resolve(), args.exe.resolve(), args.graphics or args.only=="capture", args.extended, args.roundtrip, args.compositions, args.only)
