"""Serial Windows desktop checks with an isolated artifact directory per case.
Uses the graphics-only native verification runtime for real canvas and output checks.
The device selector and thousand-placement fixture always use the mock backend.
No external model, camera, microphone, channel or user production is needed.
"""

import argparse
import json
import os
import socket
import subprocess
import time
import urllib.request
import uuid
from pathlib import Path

from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parents[1]
CASES = [
    "assistant",
    "outline",
    "insert",
    "devices",
    "board",
    "large",
    "performance",
    "proposal",
]


def run(case, folder, exe):
    fixture = case == "devices"
    out = folder / (case + "-" + uuid.uuid4().hex)
    out.mkdir(parents=True)
    print(case, out, flush=True)
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    env = dict(
        os.environ,
        LOGICCUT_MOCK_OBS="1" if fixture else "0",
        LOGICCUT_ARTIFACT_DIR=str(out),
        WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f"--remote-debugging-port={port} --disable-background-networking --no-first-run",
        WEBVIEW2_USER_DATA_FOLDER=str(out / "webview"),
    )
    http = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    child = subprocess.Popen(
        [str(exe), "--verify-ui"] + ([] if fixture else ["--verify-compositor"]),
        env=env,
        cwd=exe.parent,
        creationflags=subprocess.CREATE_NO_WINDOW,
    )
    try:
        deadline = time.monotonic() + 40
        while time.monotonic() < deadline:
            assert child.poll() is None, child.returncode
            try:
                info = json.load(
                    http.open(f"http://127.0.0.1:{port}/json/version", timeout=1)
                )
                break
            except OSError:
                time.sleep(0.25)
        else:
            raise RuntimeError("No WebView")
        with sync_playwright() as pw:
            browser = pw.chromium.connect_over_cdp(info["webSocketDebuggerUrl"])
            while time.monotonic() < deadline:
                pages = [
                    p
                    for c in browser.contexts
                    for p in c.pages
                    if "tauri.localhost" in p.url
                ]
                if pages:
                    break
                browser.contexts[0].pages[0].wait_for_timeout(250) if browser.contexts[
                    0
                ].pages else time.sleep(0.2)
            assert pages
            p = pages[0]
            p.set_default_timeout(7000)
            errors = []
            p.on("pageerror", lambda exc: errors.append(str(exc)))
            try:
                for _ in range(60):
                    if p.evaluate("!!window.studio?.state?.studio"):
                        break
                    p.wait_for_timeout(250)
                assert p.evaluate(
                    '!!window.studio?.state?.studio && studio.state.studio.obs_mode === "native"'
                ) == (not fixture)
                assert p.evaluate(
                    'typeof recallSlot==="function" && !!roomTools.properties && !!workspaceUI.add'
                )
                dest = out / "evidence"
                dest.mkdir(exist_ok=True)
                for f in (ROOT / "studio-ui").iterdir():
                    if f.suffix not in [".js", ".svg", ".css"]:
                        continue
                    source = f.read_text(encoding="utf-8-sig")
                    embedded = p.evaluate(
                        "async file => (await fetch(file)).text()", f.name
                    ).replace("\r\n", "\n")
                    assert source == embedded, (f.name, len(source), len(embedded))
                print("Active assets match working tree", out, flush=True)

                def shot(name, delay=320, p=p):
                    p.mouse.move(8, 5)
                    p.wait_for_timeout(delay)
                    p.screenshot(path=dest / (name + ".png"))
                    print(name, errors, flush=True)

                def wait(expr, p=p):
                    for _ in range(135):
                        if p.evaluate(expr):
                            return
                        p.wait_for_timeout(90)
                    raise TimeoutError(
                        "Timed out " + expr,
                        errors,
                        p.evaluate('document.getElementById("toast").textContent'),
                    )

                def click(name, p=p):
                    p.locator("#" + name).click()

                def key(k, p=p):
                    p.keyboard.press(k)

                def focus():
                    p.locator("#stage").focus()

                def room(name):
                    p.evaluate("(r)=>studio.showRoom(r)", name)

                def named(text, p=p):
                    return p.get_by_role("button", name=text, exact=True).first

                def visible(sel, p=p):
                    return p.locator(sel).first.is_visible()

                def window(panel):
                    for t in range(80):
                        for c in browser.contexts:
                            for x in c.pages:
                                if "panel=" + panel in x.url:
                                    x.on(
                                        "pageerror", lambda exc: errors.append(str(exc))
                                    )
                                    wait("!!window.studio?.state?.studio", x)
                                    x.wait_for_timeout(300)
                                    return x
                        p.wait_for_timeout(150)
                    raise Exception(
                        "No child window " + panel,
                        [x.url for x in browser.contexts[0].pages],
                    )

                if case == "assistant":
                    wait("document.querySelector('#designStream').naturalWidth")
                    p.evaluate("""async()=>{
      window.nativeCalls=[];window.aiRequests=[];
      window.chatStream=async function(args){aiRequests.push(args.prompt);return {engine:'Unmatched prompt',cards:[],reply:'UNMATCHED'}};
      const g=await webGraphics.add('shape',current(),{radius:0},{x:384,y:197},false);
      await sceneDesk.open(current().id,g.id);studio.toggleAI(true);
     }""")
                    shot("ready")

                    def turn(prompt):
                        before = p.locator(".assistant").count()
                        p.locator("#chatPrompt").fill(prompt)
                        key("Enter")
                        wait(
                            '!$("sendChat").disabled && document.querySelectorAll("#chatThread .assistant").length>'
                            + str(before)
                        )
                        value = p.locator(".assistant .reply-body").last.text_content()
                        print(prompt, "=>", value, errors, flush=True)
                        return value

                    prompts = [
                        "remove the tan box form the live stream",
                        "add a streamer chat box to the live stream",
                        "you could add a box here wityh the name Avery Lane in itr",
                        "I dont see avery lane in it, edit the color",
                        "black",
                        "the avery lane text over the box",
                        "yes",
                    ]
                    for index, prompt in enumerate(prompts):
                        value = turn(prompt)
                        if index == 6:
                            shot("step" + str(index))
                    print(
                        p.evaluate(
                            "JSON.stringify([aiRequests,activeChat.recent.length,current().items.map(i=>[i.id,i.transform.visible,i.source.settings.template,i.source.settings.title,i.source.settings.ink])])"
                        )
                    )
                    assert p.evaluate(
                        """aiRequests.length===0 && !current().items[0].transform.visible && current().items.some(i=>i.source.settings.template==='chat') && current().items.some(i=>i.transform.visible&&i.source.settings.title==='Avery Lane'&&i.source.settings.ink==='#000000')"""
                    )
                    assert p.locator("#chatThread pre").count() == 0
                    assert p.evaluate("activeChat.recent.length===7")
                    assert p.evaluate(
                        "[...document.querySelectorAll('#chatThread .assistant')].every(el=>!el.textContent.includes('obs_'))"
                    )
                    click("aiClose")
                    shot("result")

                    def testAction(actions):
                        ans = p.evaluate(
                            """async actions=>studioCopilot.finish({engine:'ChatGPT subscription',actions},studioCopilot.context(),'')""",
                            actions,
                        )
                        print("Action", ans["reply"], flush=True)
                        assert all(
                            c["status"] == "done" for c in ans.get("cards", [])
                        ), ans
                        return ans

                    p.evaluate(
                        """()=>{window.notes=[];const original=toast;window.toast=t=>{notes.push(t);original(t)};}"""
                    )
                    click("aiToggle")
                    assert "blue" in turn("make the text blue").lower()
                    assert p.evaluate(
                        "current().items.at(-1).source.settings.ink==='#3478f6'"
                    )
                    p.locator("#chatThread .assistant").last.locator(
                        ".revert-change"
                    ).click()
                    wait(
                        "current().items.at(-1).source.settings.ink==='#000000' && document.querySelector('.assistant:last-child .revert-change').textContent==='Redo'"
                    )
                    p.locator("#chatThread .assistant").last.locator(
                        ".revert-change"
                    ).click()
                    wait(
                        "current().items.at(-1).source.settings.ink==='#3478f6' && document.querySelector('.assistant:last-child .revert-change').textContent==='Undo'"
                    )
                    turn("make the text black")
                    turn("move it to the bottom left")
                    assert p.evaluate(
                        "current().items.at(-1).transform.pos[0]<140 && current().items.at(-1).transform.pos[1]>750"
                    )
                    turn("undo")
                    assert p.evaluate("current().items.at(-1).transform.pos[0]>450")
                    turn("add a blue box and make it 20% smaller")
                    assert p.evaluate(
                        "current().items.at(-1).source.settings.accent==='#3478f6' && current().items.at(-1).transform.bounds[0]<480"
                    )
                    turn("undo")
                    print("Remaining layers", p.evaluate("current().items.length"))
                    assert p.evaluate("current().items.length===3")

                    def labelId():
                        return p.evaluate(
                            "current().items.find(i=>i.source.settings.title==='Avery Lane').id"
                        )

                    testAction(
                        [
                            dict(
                                tool="effect",
                                kind="sharpen",
                                layer=labelId(),
                                amount=30,
                            )
                        ]
                    )
                    assert p.evaluate(
                        "current().items.find(i=>i.source.settings.title==='Avery Lane').source.filters.length===1"
                    )
                    testAction(
                        [
                            dict(
                                tool="grade",
                                layer=labelId(),
                                exposure=-0.1,
                                temperature=0.14,
                            )
                        ]
                    )
                    testAction([dict(tool="appearance", theme="light", accent="steel")])
                    shot("light", 720)
                    testAction([dict(tool="appearance", theme="dark", accent="amber")])
                    testAction(
                        [
                            dict(tool="scene", op="create", name="Quiet room"),
                            dict(
                                tool="graphic",
                                template="title",
                                text="Above the clouds",
                                scene="Quiet room",
                                ink="#fdf7ee",
                            ),
                            dict(
                                tool="layer",
                                op="move",
                                layer="last",
                                at="top",
                                scene="Quiet room",
                            ),
                        ]
                    )
                    assert p.evaluate(
                        "sceneDesk.scene().name==='Quiet room' && current().name==='Stage' && sceneDesk.scene().items.length===1"
                    )
                    p.evaluate("()=>sceneDesk.open(current().id)")
                    p.evaluate(
                        """async()=>{await chatOverlay.approve(current().id,'youtube',{id:'q2',name:'Taylor',text:'What lens are you using?'});await chatOverlay.approve(current().id,'twitch',{id:'t',name:'Charlie',text:'<script> not a tag </script> & hello!'});}"""
                    )
                    assert not p.evaluate(
                        "JSON.stringify(studioCopilot.context()).includes('Taylor')"
                    )
                    click("aiClose")
                    shot("chatStack", 760)
                    click("aiToggle")
                    p.locator(".chat-more").click()
                    shot("menu")
                    p.locator("#chatToolsMenu .pop-button").click()
                    pane = window("chat")
                    wait(
                        "document.querySelectorAll('#chatThread .assistant').length>=7",
                        pane,
                    )
                    shot("outside", p=pane)
                    pane.locator("#chatPrompt").fill("add a name tag for Rowan")
                    key("Enter", pane)
                    wait("current().items.some(i=>i.source.settings.title==='Rowan')")
                    wait(
                        "document.querySelector('#chatThread .assistant:last-child .revert-change')!=null",
                        pane,
                    )
                    pane.locator("#chatThread .assistant").last.locator(
                        ".revert-change"
                    ).click()
                    wait("!current().items.some(i=>i.source.settings.title==='Rowan')")
                    shot("outsideUndo", p=pane)
                    assert p.evaluate("aiRequests.length===0")
                elif case == "outline":
                    wait('document.querySelector("#designStream").naturalWidth')
                    assert p.evaluate(
                        "state.room==='design'&&current().name==='Stage' && !state.preview.connected_cameras.length"
                    )
                    p.evaluate("""async()=>{
      const back=async(s,color,title)=>{
       const bg=await webGraphics.add('custom',s,{width:1920,height:1080,markup:'<div class="bg"></div>',css:'.bg {width:100%;height:100%;background:radial-gradient(ellipse at 68% 42%,#ead0ad33,transparent 65%),linear-gradient(115deg,'+color+',#10111d)}'},{x:960,y:540},false);
       const item=await webGraphics.add('lower',s,{title,subtitle:s.name==='Stage'?'Director of photography':'Executive producer'},null,false);
      };
      await back(current(),'#1a5094','Dara Stone');
      await tool('obs_create_scene',{name:'Guest'});
      await back(state.studio.scenes[1],'#da5430','Kelly James');
      await fullRefresh();
      await sceneDesk.open(current().id);
     }""")
                    wait("state.preview.has_non_black_frame")

                    shot("tree")
                    assert not p.locator("#designTabs").count()
                    assert p.locator(".outline-scene").count() == 2

                    def gid(n):
                        return p.evaluate("n=>state.studio.scenes[n].id", n)

                    a, b = gid(0), gid(1)

                    def header(owner):
                        return p.locator('[data-scene="' + owner + '"].outline-scene')

                    def layers(owner):
                        return p.locator('.layer-row[data-owner="' + owner + '"]')

                    if not layers(b).count():
                        header(b).locator(".scene-toggle").click()
                    assert layers(b).count() == 2 and layers(a).count() == 2
                    title = p.evaluate(
                        "sceneDesk.scene().items.find(i=>i.source.settings.title==='Dara Stone').id"
                    )
                    row = p.locator('[data-layer="' + title + '"]')
                    off = layers(b).first
                    off.locator(".visibility").click()
                    wait(
                        "state.studio.scenes[1].items.some(i=>!i.transform.visible)&&sceneDesk.scene().id===current().id"
                    )
                    click("outlineFilter")
                    wait('document.querySelectorAll(".layer-row").length===3')
                    click("outlineFilter")
                    off.locator(".visibility").click()
                    wait("state.studio.scenes[1].items.every(i=>i.transform.visible)")
                    off.hover()
                    off.locator(".lock-layer").click()
                    wait(
                        'document.querySelectorAll(".lock-layer[aria-pressed=true]").length===1'
                    )
                    assert p.evaluate("sceneDesk.scene().id===current().id")
                    off.hover()
                    off.locator(".lock-layer").click()
                    wait(
                        '!document.querySelectorAll(".lock-layer[aria-pressed=true]").length'
                    )
                    off.locator(".resource").click(button="right")
                    wait('!$("contextPop").hidden')
                    assert p.evaluate(
                        "sceneDesk.scene().name==='Guest'&&current().name==='Stage'"
                    )
                    shot("menu")
                    key("Escape")
                    header(a).locator(".scene-label").click()
                    wait("sceneDesk.scene().id===current().id")

                    def drag(src, dst):
                        sp = src.bounding_box()
                        ep = dst.bounding_box()
                        p.mouse.move(sp["x"] + 20, sp["y"] + sp["height"] / 2)
                        p.mouse.down()
                        p.mouse.move(ep["x"] + 30, ep["y"] + ep["height"] / 2, steps=15)
                        p.mouse.up()

                    drag(row.locator(".resource"), header(b))
                    wait(
                        "state.studio.scenes[1].items.length===3&&sceneDesk.scene().name==='Guest'"
                    )
                    assert p.evaluate(
                        "current().name==='Stage'&&current().items.length===2"
                    )
                    wait(
                        "sceneDesk.selected()[0]?.source.settings.title==='Dara Stone'"
                    )
                    shot("shared")
                    p.locator("#findLayer").fill("dara")
                    assert p.locator(".layer-row").count() == 2
                    shot("search")
                    p.locator("#findLayer").fill("")
                    if (
                        p.locator(".shelf-root .shelf-title").get_attribute(
                            "aria-expanded"
                        )
                        != "true"
                    ):
                        p.locator(".shelf-root .shelf-title").click()
                    p.locator(".shelf-group .shelf-title").filter(
                        has_text="Graphics"
                    ).click()
                    shot("library")
                    p.locator("#findLayer").fill("shape")
                    shape = named("Add Shape")
                    assert shape.is_visible()
                    drag(shape, p.locator("#designSurface"))
                    wait(
                        "sceneDesk.scene().items.some(i=>i.source.settings.template==='shape')"
                    )
                    shot("graphic")
                    p.locator("#findLayer").fill("")
                    p.locator(".outline-heading").first.locator(
                        '[aria-label="New scene"]'
                    ).click()
                    p.get_by_label("New scene name").fill("Studio")
                    named("Create empty scene").click()
                    wait("sceneDesk.scene()?.name==='Studio'")
                    drag(header(b).locator(".scene-label"), header(gid(2)))
                    wait("sceneDesk.scene().items[0]?.source.kind.custom==='scene'")
                    assert p.evaluate(
                        "current().name==='Stage'&&sceneDesk.scene().name==='Studio'"
                    )
                    shot("nested")
                    key("Control+s")
                    p.wait_for_timeout(600)
                elif case == "insert":
                    wait('document.querySelector("#designStream").naturalWidth')
                    assert p.evaluate(
                        "state.room==='design'&&current().name==='Stage' && !state.preview.connected_cameras.length"
                    )
                    p.evaluate("""async()=>{
      const back=async(s,color,title)=>{
       const bg=await webGraphics.add('custom',s,{width:1920,height:1080,markup:'<div class="bg"></div>',css:'.bg {width:100%;height:100%;background:radial-gradient(ellipse at 68% 42%,#ead0ad33,transparent 65%),linear-gradient(115deg,'+color+',#10111d)}'},{x:960,y:540},false);
       const item=await webGraphics.add('lower',s,{title,subtitle:s.name==='Stage'?'Director of photography':'Executive producer'},null,false);
      };
      await back(current(),'#1a5094','Dara Stone');
      await tool('obs_create_scene',{name:'Guest'});
      await back(state.studio.scenes[1],'#da5430','Kelly James');
      await fullRefresh();
      await sceneDesk.open(current().id);
     }""")
                    wait("state.preview.has_non_black_frame")

                    shot("tree")

                    def avail(label):
                        return p.locator(
                            '#insertMenu .insert-choice[aria-label="Insert '
                            + label
                            + '"]'
                        )

                    click("headerInsert")
                    wait('!!$("insertMenu")')
                    shot("insert")
                    p.locator("#insertQuery").fill("lower third")
                    p.locator(
                        '#insertMenu .pin-source[aria-label="Pin Lower third"]'
                    ).click()
                    shot("favorite")
                    key("Escape")
                    wait('!$("insertMenu")&&sourceLibrary.serialize().length===1')
                    p.locator('.quick-sources [aria-label="Insert Text"]').click()
                    wait('!!document.querySelector(".inline-graphic")')
                    p.keyboard.insert_text("New York")
                    key("Enter")
                    wait(
                        "sceneDesk.scene().items.some(i=>i.source.settings.title==='New York')"
                    )
                    shot("text")
                    p.locator("#designViewport").focus()
                    wait("!sceneDesk.busy()")
                    key("Control+z")
                    wait(
                        "sceneDesk.scene().items.some(i=>i.source.settings.title==='Your text')"
                    )
                    wait("!sceneDesk.busy()")
                    key("Control+z")
                    wait("sceneDesk.scene().items.length===2")
                    wait("!sceneDesk.busy()")
                    key("Control+y")
                    wait("sceneDesk.scene().items.length===3")
                    wait("!sceneDesk.busy()")
                    key("Control+y")
                    wait(
                        "sceneDesk.scene().items.some(i=>i.source.settings.title==='New York')"
                    )
                    print("Shortcuts", p.evaluate("state.settings.shortcuts"))
                    shot("restored")
                    p.locator("#designViewport").focus()
                    key("/")
                    wait('!!$("insertMenu")')
                    p.locator("#insertQuery").fill("Guest")
                    avail("Guest").click()
                    wait(
                        'sceneDesk.scene().items.some(i=>i.source.kind.custom==="scene")'
                    )
                    shot("nested")
                    wait("!sceneDesk.busy()")
                    key("Control+z")
                    wait(
                        '!sceneDesk.scene().items.some(i=>i.source.kind.custom==="scene")'
                    )
                    p.locator("#designViewport").focus()
                    key("r")
                    wait("sceneDesk.selected()[0]?.source.settings.template==='shape'")
                    shot("shape")
                    r = p.locator("#designTree [aria-selected=true].layer-row")
                    r.locator(".visibility").click()
                    wait("!sceneDesk.selected()[0].transform.visible")
                    wait("!sceneDesk.busy()")
                    key("Control+z")
                    wait("sceneDesk.selected()[0]?.transform.visible")
                    click("headerInsert")
                    p.locator("#insertQuery").fill("color")
                    key("Enter")
                    wait(
                        "sceneDesk.selected()[0]?.source.kind==='color'&& !$('utility').hidden"
                    )
                    shot("tint")
                    click("panelClose")
                    p.evaluate("""async()=>{
      const job=await projectDesk.save(true);
      await projectDesk.open(null,null,'Fresh test');
      if(sourceLibrary.serialize().length)throw Error('Pins leaked');
      await projectDesk.open(job.id);
     }""")
                    wait(
                        'sourceLibrary.serialize().length===1&&!!document.querySelector(".inline-source [aria-label=\\"Unpin Lower third\\"]")'
                    )
                    shot("reopened")
                    p.locator('.inline-source [aria-label="Unpin Lower third"]').click()
                    assert p.evaluate("sourceLibrary.serialize().length===0")

                    p.locator("#designViewport").focus()
                    key("t")
                    wait('!!document.querySelector(".inline-graphic")')
                    p.keyboard.insert_text("Text test / r")
                    key("Enter")
                    wait(
                        "sceneDesk.scene().items.some(i=>i.source.settings.title==='Text test / r')"
                    )
                    assert p.evaluate("state.settings.appearance.theme==='dark'")
                    key("Control+Alt+t")
                    wait("state.settings.appearance.theme==='light'")
                    shot("light")
                    key("Control+Alt+t")
                    wait("state.settings.appearance.theme==='dark'")
                    p.locator("#findLayer").fill("Text test / r")
                    p.locator("#designTree .layer-row .resource").first.click(
                        button="right"
                    )
                    p.get_by_role("menuitem", name="Pin to Sources", exact=True).click()
                    p.locator("#findLayer").fill("")
                    title = p.evaluate(
                        "sceneDesk.scene().items.find(i=>i.source.settings.title==='Text test / r').source.name"
                    )
                    p.locator(
                        '#designTree .scene-label[aria-label="Edit scene Guest"]'
                    ).click()
                    wait(
                        "sceneDesk.scene()?.name==='Guest' &&!!document.querySelector('.scene-label[aria-current=true][aria-label=\"Edit scene Guest\"]')"
                    )
                    p.locator(".inline-source").filter(
                        has=p.locator('[aria-label="Unpin ' + title + '"]')
                    ).locator(".resource").click()
                    wait(
                        "sceneDesk.scene().items.some(i=>i.source.settings.title==='Text test / r')"
                    )
                    assert p.evaluate(
                        "current().name==='Stage'&&sceneDesk.scene().name==='Guest'"
                    )
                    shot("reused")
                    for target in ["Guest", "Stage"]:
                        p.evaluate(
                            "async name=>{const s=state.studio.scenes.find(i=>i.name===name);await sceneDesk.open(s.id,s.items.find(i=>i.source.settings.title==='Text test / r').id)}",
                            target,
                        )
                        p.locator("#designViewport").focus()
                        key("Delete")
                        named("Remove from scene").click()
                        wait(
                            "!sceneDesk.scene().items.some(i=>i.source.settings.title==='Text test / r')"
                        )
                    assert not p.locator(
                        '.inline-source [aria-label="Unpin ' + title + '"]'
                    ).count()
                    assert p.evaluate("!sourceLibrary.serialize().length")
                    p.evaluate("""()=>{shortcutSettings(true)}""")
                    p.locator("[data-shortcut=scene_text]").press("Alt+t")
                    named("Save shortcuts").click()
                    wait(
                        "$('modalBackdrop').hidden&&state.settings.shortcuts.scene_text==='Alt+T'"
                    )
                    p.locator("#designViewport").focus()
                    key("Alt+t")
                    wait('!!document.querySelector(".inline-graphic")')
                    key("Escape")
                    click("headerInsert")
                    assert (
                        p.locator(
                            '.insert-choice[aria-label="Insert Text"] kbd'
                        ).inner_text()
                        == "Alt+T"
                    )
                    key("Escape")
                    images = out / "Motion.png"
                    vfile = out / "Studio film.mp4"
                    for path, src in [
                        (images, "color=c=0x2a6cb3:s=640x360"),
                        (vfile, "testsrc2=s=640x360:r=30"),
                    ]:
                        subprocess.run(
                            [
                                "ffmpeg",
                                "-hide_banner",
                                "-loglevel",
                                "error",
                                "-nostdin",
                                "-f",
                                "lavfi",
                                "-i",
                                src,
                            ]
                            + (
                                ["-frames:v", "1"]
                                if path == images
                                else [
                                    "-t",
                                    "4",
                                    "-pix_fmt",
                                    "yuv420p",
                                    "-c:v",
                                    "libx264",
                                    "-threads",
                                    "2",
                                ]
                            )
                            + [str(path)],
                            check=True,
                            creationflags=subprocess.CREATE_NO_WINDOW,
                        )
                        awaitFile = p.evaluate(
                            "async f=>{const r=await sourceLibrary.file(f,sceneDesk.scene(),{x:700,y:450});return [r.source.name,r.transform.bounds]}",
                            str(path),
                        )
                        assert (
                            awaitFile[0] == path.stem
                            and abs(awaitFile[1][0] - 729.6) < 1
                        )
                    shot("file")
                    assert p.evaluate("sceneDesk.selected()[0].source.kind==='media'")
                    p.evaluate(
                        "async()=>{await sceneDesk.open(state.studio.scenes[1].id);await sceneDesk.reconcile()}"
                    )
                    for width, height in [
                        (1140, 730),
                        (1680, 960),
                        (940, 648),
                        (1440, 900),
                    ]:
                        p.set_viewport_size(dict(width=width, height=height))
                        click("headerInsert")
                        p.wait_for_timeout(125)
                        err = p.evaluate(
                            """()=>['#designLibrary','.quick-sources','#insertMenu','#designViews','#designBottom'].filter(s=>{const n=document.querySelector(s),r=n.getBoundingClientRect();return n.clientWidth+2<n.scrollWidth||r.right>innerWidth+1||r.left<0||r.bottom>innerHeight+1})"""
                        )
                        print(
                            width,
                            "overflow",
                            err,
                            p.evaluate(
                                """()=>[...document.querySelectorAll('.quick-source')].map(b=>{const label=b.querySelector(':scope>span:last-child');return [label.innerText,label.clientWidth,label.scrollWidth]})"""
                            ),
                        )
                        shot("size" + str(width))
                        assert not err
                        key("Escape")
                elif case == "devices":
                    room("design")
                    wait("!!document.querySelector('.quick-source')")
                    p.evaluate("""async()=>{
      const prior=api;window.routes=[];
      const devices=kind=>Array.from({length:6},(_,n)=>({device_id:kind+n,name:kind+' '+(n+1)}));
      window.api=async(op,args)=>{
       if(op==='device_inventory')return {connected_cameras:devices('Lens'),microphones:devices('Voice'),display_monitors:[]};
       if(op==='device_route'){routes.push(args);return {id:'fixture',scene:current().name};}
       return prior(op,args);
      };
      await deviceDesk.refresh(true);
      sceneDesk.refreshOutline();
     }""")
                    shot("allDevices")
                    p.locator('.quick-sources [aria-label="Insert Camera"]').click()
                    wait(
                        "document.querySelectorAll('#insertMenu .insert-choice').length===6"
                    )
                    shot("cameras")
                    p.locator(
                        '#insertMenu .insert-choice[aria-label="Insert Lens 5"]'
                    ).click()
                    wait("routes.length===1")
                    p.locator('.quick-sources [aria-label="Insert Microphone"]').click()
                    wait(
                        "document.querySelectorAll('#insertMenu .insert-choice').length===6"
                    )
                    shot("mics")
                    key("ArrowDown")
                    key("Enter")
                    wait("routes.length===2")
                    assert p.evaluate(
                        "routes[0].device_id==='Lens4'&&routes[1].device_id==='Voice1'&&routes.every(r=>r.mode==='add'&&r.scene===current().id)"
                    )
                    p.wait_for_timeout(480)
                    p.evaluate("""()=>{
      const s=state.studio.scenes[1],it=current().items[0];
      s.items=Array.from({length:1000},(_,n)=>({
       ...it,id:'i'+n,source:{id:'s'+n,name:'Plate '+n,kind:'media',settings:{}},transform:{...it.transform,order:n,visible:!!(n%2)}
      }));window.scaleScene=s.id;
      window.t0=performance.now();
      document.querySelector('.outline-scene[data-owner="'+scaleScene+'"] .scene-toggle').click();
     }""")
                    report = p.evaluate(
                        """()=>{const t=$('designTree');const report={height:t.scrollHeight,rendered:t.querySelectorAll('[data-layer]').length,total:state.studio.scenes[1].items.length,ms:performance.now()-t0};t.scrollTop=16000;return report}"""
                    )
                    print("Scale", report)
                    assert (
                        report["total"] == 1000
                        and report["rendered"] <= 70
                        and report["height"] >= 32000
                    )
                    wait(
                        "Array.from(document.querySelectorAll('#designTree [data-layer]')).some(n=>n.textContent.includes('Plate 51'))"
                    )
                    p.locator("#designTree [data-layer] .resource").nth(25).focus()
                    for _ in range(65):
                        key("ArrowDown")
                    assert p.evaluate(
                        "document.activeElement.hasAttribute('data-pick')"
                    )
                    shot("keyboard")
                    p.locator("#findLayer").fill("Plate 722")
                    assert p.locator("#designTree [data-layer]").count() == 1
                    click("outlineFilter")
                    assert p.locator("#designTree [data-layer]").count() == 0
                    click("outlineFilter")
                    shot("filter")
                elif case == "board":
                    wait('document.querySelector("#designStream").naturalWidth')
                    assert p.evaluate(
                        "state.room==='design'&&current().name==='Stage' && !state.preview.connected_cameras.length"
                    )
                    p.evaluate("""async()=>{
      const back=async(s,color,title)=>{
       const bg=await webGraphics.add('custom',s,{width:1920,height:1080,markup:'<div class="bg"></div>',css:'.bg {width:100%;height:100%;background:radial-gradient(ellipse at 68% 42%,#ead0ad33,transparent 65%),linear-gradient(115deg,'+color+',#10111d)}'},{x:960,y:540},false);
       const item=await webGraphics.add('lower',s,{title,subtitle:s.name==='Stage'?'Director of photography':'Executive producer'},null,false);
      };
      await back(current(),'#1a5094','Dara Stone');
      await tool('obs_create_scene',{name:'Guest'});
      await back(state.studio.scenes[1],'#da5430','Kelly James');
      await fullRefresh();
      await sceneDesk.open(current().id);
     }""")
                    wait("state.preview.has_non_black_frame")

                    p.evaluate("""async()=>{
      const stage=current(),guest=state.studio.scenes[1];
      for(const [name,template,title,sub] of [['Opening','countdown','Night shift','Live from Studio B'],['Intermission','break','Back shortly','Stay with us']]){
       await tool('obs_create_scene',{name});
       const s=state.studio.scenes.find(g=>g.name===name);
       await webGraphics.add(template,s,{title,subtitle:sub},null,false);
      }
      await fullRefresh();
      await sceneDesk.open(stage.id);
     }""")
                    click("allScenes")
                    wait("sceneBoard.stats().paintCount>=5")
                    print("initial", p.evaluate("sceneBoard.stats()"))
                    assert p.evaluate(
                        "sceneBoard.stats().feeds===1&&sceneBoard.stats().visible===3&&current().name==='Stage'"
                    )
                    shot("board")

                    def plate(n):
                        return p.locator(
                            '[data-board-scene="'
                            + p.evaluate("n=>state.studio.scenes[n].id", n)
                            + '"]'
                        )

                    plate(1).click()
                    wait(
                        "sceneDesk.scene().name==='Guest'&&sceneBoard.stats().visible===3&&document.querySelectorAll('#sceneBoard .ready').length===3"
                    )
                    shot("edit")
                    assert p.evaluate("current().name==='Stage'")
                    bounds = p.locator("#designSurface").bounding_box()
                    x = bounds["x"] + bounds["width"] * 0.20
                    y = bounds["y"] + bounds["height"] * 0.87
                    p.mouse.move(x, y)
                    p.mouse.down()
                    p.mouse.move(x + 60, y - 75, steps=10)
                    p.mouse.up()
                    wait(
                        "!sceneDesk.busy()&&sceneDesk.selected()[0]?.source.settings.title==='Kelly James'"
                    )
                    assert p.evaluate(
                        "sceneDesk.selected()[0].transform.pos[1]<700&&current().name==='Stage'"
                    )
                    shot("placed")
                    key("Control+z")
                    wait("sceneDesk.selected()[0]?.transform.pos[1]>745")
                    p.mouse.move(592, 483)
                    p.mouse.wheel(0, -378)
                    wait("sceneBoard.stats().scale>1.15")
                    shot("zoom")
                    named("Fit all visible frames").click()
                    wait("sceneBoard.stats().scale===1")
                    named("Focus selected scene · Esc").click()
                    wait("!sceneBoard.on()")
                    assert p.evaluate(
                        "sceneDesk.scene().name==='Guest'&&current().name==='Stage'"
                    )
                    click("activeSources")
                    wait("sceneBoard.stats().paintCount>3")
                    print("sources", p.evaluate("sceneBoard.stats()"))
                    shot("sources")
                    assert p.evaluate("sceneBoard.stats().visible===6")
                    named("Only sources visible on Program").click()
                    wait("sceneBoard.stats().visible===2")
                    shot("program")
                    assert p.evaluate(
                        "current().name==='Stage'&&!$('designStream').getAttribute('src')"
                    )
                    key("Escape")
                    wait("!sceneBoard.on()&&$('designStream').naturalWidth>0")
                    p.locator("#designViewport").focus()
                    key("Shift+Digit2")
                    wait("sceneBoard.sourceMode()&&sceneBoard.stats().paintCount>2")
                    p.locator("#sceneBoard [data-board-source]").first.click()
                    wait("!sceneBoard.on()&&!!sceneDesk.selected().length")
                    p.evaluate("""async()=>{await sceneDesk.open(current().id);
      await sceneDesk.changeState(sceneDesk.scene().items[1],{visible:false})}""")
                    key("Shift+Digit2")
                    wait(
                        "sceneBoard.stats().visible===5&&sceneBoard.stats().paintCount>2"
                    )
                    assert p.evaluate(
                        "![...document.querySelectorAll('[data-board-source]')].some(b=>b.dataset.boardSource===current().items[1].source.id)"
                    )
                    shot("hidden")
                    room("live")
                    wait("!sceneBoard.on()&&sceneBoard.stats().feeds===0")
                    assert p.evaluate("current().name==='Stage'")
                    room("design")
                    wait("!!$('designStream').naturalWidth")
                    key("Shift+Digit1")
                    wait("sceneBoard.on()&&sceneBoard.stats().paintCount>2")
                    shot("again")
                elif case == "large":
                    wait('document.querySelector("#designStream").naturalWidth')
                    assert p.evaluate(
                        "state.room==='design'&&current().name==='Stage' && !state.preview.connected_cameras.length"
                    )
                    p.evaluate("""async()=>{
      const back=async(s,color,title)=>{
       const bg=await webGraphics.add('custom',s,{width:1920,height:1080,markup:'<div class="bg"></div>',css:'.bg {width:100%;height:100%;background:radial-gradient(ellipse at 68% 42%,#ead0ad33,transparent 65%),linear-gradient(115deg,'+color+',#10111d)}'},{x:960,y:540},false);
       const item=await webGraphics.add('lower',s,{title,subtitle:s.name==='Stage'?'Director of photography':'Executive producer'},null,false);
      };
      await back(current(),'#1a5094','Dara Stone');
      await tool('obs_create_scene',{name:'Guest'});
      await back(state.studio.scenes[1],'#da5430','Kelly James');
      await fullRefresh();
      await sceneDesk.open(current().id);
     }""")
                    wait("state.preview.has_non_black_frame")

                    times = p.evaluate("""async()=>{
       const r=[],source=current().items[0].source.id;
       for(let n=1;n<=35;n++){
         const t=performance.now();
         const sc=await api('tool',{tool:'obs_create_scene',arguments:{name:'View '+n}});
         if(!sc.id)throw Error("Missing new scene");
         await api('source_link',{scene:sc.id,source_id:source});
         r.push(performance.now()-t);
       }
       await fullRefresh();
       await sceneDesk.open(current().id); return r;
     }""")
                    print(
                        "Create + link times",
                        min(times),
                        max(times),
                        sum(times) / len(times),
                    )
                    start = time.monotonic()
                    click("allScenes")
                    wait("sceneBoard.stats().paintCount>2")
                    print(
                        "first preview",
                        time.monotonic() - start,
                        p.evaluate("sceneBoard.stats()"),
                    )
                    wait("document.querySelectorAll('#sceneBoard .ready').length>=36")
                    print(
                        "all previews",
                        time.monotonic() - start,
                        p.evaluate("sceneBoard.stats()"),
                    )
                    shot("all")
                    assert p.evaluate(
                        "sceneBoard.stats().visible===36&&sceneBoard.stats().feeds===1"
                    )
                    p.mouse.move(869, 445)
                    for _ in range(5):
                        p.mouse.wheel(0, -235)
                        p.wait_for_timeout(50)
                    wait("sceneBoard.stats().scale>3&&sceneBoard.stats().visible<=16")
                    p.wait_for_timeout(600)
                    before = p.evaluate("sceneBoard.stats()")
                    p.mouse.move(770, 431)
                    p.mouse.down(button="middle")
                    p.mouse.move(1180, 668, steps=18)
                    p.mouse.up(button="middle")
                    wait("sceneBoard.stats().dx>200")
                    wait(
                        "document.querySelectorAll('#sceneBoard .ready').length===sceneBoard.stats().visible&&sceneBoard.stats().paintCount>"
                        + str(before["paintCount"] + 7)
                    )
                    print("zoomed and panned", p.evaluate("sceneBoard.stats()"))
                    shot("pan")
                    key("Shift+Digit2")
                    wait(
                        "sceneBoard.sourceMode()&&sceneBoard.stats().visible===4&&sceneBoard.stats().paintCount>1"
                    )
                    shot("dedup")
                    key("Escape")
                    wait(
                        "!sceneBoard.on()&&sceneBoard.stats().feeds===0&&$('designStream').naturalWidth>0"
                    )
                    assert p.evaluate(
                        "current().name==='Stage'&&$('designStream').naturalWidth>0&&state.studio.scenes.length===37"
                    )
                elif case == "performance":
                    room("design")
                    wait("!!sceneDesk.scene()")
                    ctx = lambda: p.evaluate("motionSequence.context()")
                    rail = p.locator("#motionDesk .motion-rail")
                    blocks = p.locator(".motion-lane[data-track=body] .motion-block")
                    gestures = p.locator(".motion-gesture")
                    tip = p.locator(".motion-result")

                    def run(raw):
                        prompt = p.locator("#motionDesk .motion-direction")
                        prompt.fill(raw)
                        prompt.press("Enter")
                        wait(
                            '!document.querySelector(".motion-direction").value||document.querySelector(".motion-result.bad")!==null'
                        )
                        assert not p.locator(".motion-result.bad").count(), (
                            raw,
                            tip.text_content(),
                        )
                        print(raw, tip.text_content(), flush=True)

                    def scrub(t):
                        p.locator(".shot-time").evaluate(
                            "(el,t)=>{el.value=t;el.dispatchEvent(new Event('input'));el.dispatchEvent(new Event('change'))}",
                            t,
                        )

                    def say(raw):
                        p.evaluate("raw=>studio.sendChat(raw)", raw)
                        p.evaluate("toggleAI(false)")

                    def slide(locator, delta):
                        b = locator.bounding_box()
                        x = b["x"] + b["width"] * 0.5
                        y = b["y"] + b["height"] / 2
                        p.mouse.move(x, y)
                        p.mouse.down()
                        p.mouse.move(x + delta, y, steps=6)
                        p.mouse.up()

                    def unit():
                        return rail.bounding_box()["width"] / (
                            ctx()["fps"] * ctx()["seconds"]
                        )

                    p.evaluate("async()=>{await motionSequence.open()}")
                    shot("initial")
                    run("Walk in from the left while waving twice, then nod.")
                    scrub(29)
                    assert ctx()["sequence"][0]["gesture"]["cycles"] == 2
                    assert gestures.count() == 1
                    shot("overlap")
                    run("Make the wave shorter")
                    scrub(15)
                    assert ctx()["sequence"][0]["gesture"]["length"] == 36
                    slide(gestures.first, 6 * unit())
                    assert ctx()["sequence"][0]["gesture"]["offset"] == 6, ctx()
                    gestures.first.dblclick()
                    shot("adjust")
                    assert visible(".motion-options")
                    named("Close controls").click()
                    scrub(19)
                    named("Split at playhead · S").click()
                    assert gestures.count() == 2
                    assert ctx()["sequence"][0]["gesture"]["length"] == 12, ctx()[
                        "sequence"
                    ]
                    assert ctx()["sequence"][1]["gesture"]["length"] == 24
                    assert ctx()["sequence"][1]["gesture"]["phaseIn"] == 12 / 35
                    shot("split")
                    named("Undo animation edit").click()
                    assert gestures.count() == 1
                    run("Walk in from the left, wave, then look at the camera.")
                    run("Make the wave twice as slow")
                    assert ctx()["sequence"][1]["cycles"] == 1
                    run("Smile and blink during the wave")
                    run("Follow the walk with the camera")
                    scrub(81)
                    named("Show all keyframe tracks").click()
                    shot("performance")
                    blocks.nth(1).dblclick()
                    shot("timing")
                    assert visible(".motion-options")
                    p.get_by_label("Frames", exact=True).fill("64")
                    key("Enter")
                    assert ctx()["sequence"][1]["end"] == 112
                    named("Close controls").click()
                    named("Undo animation edit").click()
                    assert ctx()["sequence"][1]["end"] == 120
                    slide(blocks.nth(1).locator(".motion-edge.end"), -12 * unit())
                    assert ctx()["sequence"][1]["end"] == 108, ctx()["sequence"]
                    named("Undo animation edit").click()
                    fir = p.locator(".motion-lane[data-track=face] .motion-dot").nth(1)
                    t = ctx()["face"][1]["frame"]
                    slide(fir, 4 * unit())
                    assert ctx()["face"][1]["frame"] == t + 4, (ctx()["face"], t)
                    fir.click(button="right")
                    shot("facekey")
                    key("Escape")
                    named("Undo animation edit").click()
                    assert ctx()["face"][1]["frame"] == t
                    p.locator(".shot-title").fill("Kite in motion")
                    scrub(71)
                    named("Saved performances").click()
                    named("Save reusable motion").click()
                    assert len(p.evaluate("motionSequence.serialize().clips")) == 1
                    p.evaluate("panels.hide(false)")
                    saved = p.evaluate(
                        "async()=>{await projectDesk.flush();return {id:projectDesk.summary().id,body:motionSequence.serialize()}}"
                    )
                    print("saved", saved["id"], flush=True)
                    assert len(saved["body"]["takes"]) == 1
                    assert saved["body"]["takes"][0]["frame"] == 71
                    p.evaluate("async()=>{await projectDesk.open(null,null,'Empty')}")
                    assert not p.evaluate("motionSequence.serialize().takes.length")
                    p.evaluate("async id=>projectDesk.open(id)", saved["id"])
                    assert p.evaluate("motionSequence.serialize()") == saved["body"]
                    p.evaluate("async()=>motionSequence.resume()")
                    assert ctx()["name"] == "Kite in motion" and ctx()["frame"] == 71, (
                        ctx()
                    )
                    shot("restored")
                    say("Make the wave half speed")
                    assert ctx()["sequence"][1]["end"] == 192, ctx()
                    say("undo")
                    assert ctx()["sequence"][1]["end"] == 120
                    p.evaluate("panels.hide(false)")
                    say(
                        "Animate a new 2D character. Walk in from the left, clap twice, then bow"
                    )
                    assert (
                        ctx()["subject"] == "rig2d" and len(ctx()["sequence"]) == 3
                    ), ctx()
                    scrub(18)
                    named("Saved performances").click()
                    p.locator(".motion-import button").first.click()
                    wait("motionSequence.context().sequence[1].action==='wave'")
                    assert ctx()["subject"] == "rig2d"
                    shot("paper")
                    print("SUCCESS", errors, flush=True)
                elif case == "proposal":
                    room("design")
                    wait("!!sceneDesk.scene()")
                    p.evaluate("async()=>motionSequence.open()")
                    result = p.evaluate("""async()=>{
      const edit=async text=>motionSequence.prompt(text,studioCopilot.context());
      const fresh=()=>motionSequence.connected().value;
      const same=(a,b)=>JSON.stringify(a)===JSON.stringify(b);
      const job=(seq,patch={})=>({actions:[{op:'draft',tool:'shot',sequence:seq,...patch}],engine:'test'});
      await edit('Make this robot walk in from the left while waving, then nod');
      const a=motionSequence.connected(),ctx=studioCopilot.context();
      const before=fresh(),snapshot=structuredClone(before.sequence);
      const proposed=structuredClone(snapshot);proposed[0].gesture.side='R';
      const report={};
      await edit('Make the wave shorter');
      const after=fresh();
      try{await motionSequence.accept(job(proposed),ctx);}catch{report.stale=same(after,fresh());}
      try{await motionSequence.amend(a.owner,before,{sequence:proposed});}catch{report.mcp=same(after,fresh());}
      const deadlines=[
       job([{...proposed[0],start:-1}]),job([{...proposed[0],gesture:{...proposed[0].gesture,exec:'x'}}]),
       job(proposed,{face:[{frame:5,blink:9}]}),job(proposed,{fps:30}),job(proposed,{subject:'rig2d'}),job([])];
      let rejected=0;
      for(const plan of deadlines){
       try{await motionSequence.accept(plan,studioCopilot.context());}catch{if(same(fresh(),after))rejected++;}
      }
      report.invalid=rejected;
      const approved=structuredClone(after.sequence);approved[0].gesture.side='R';
      const aligned=structuredClone(after);aligned.sequence=approved;
      await motionSequence.accept(job(approved),studioCopilot.context());
      report.good=same(fresh(),aligned);
      await edit('undo');report.back=same(fresh(),after);
      const later=studioCopilot.context(),hold=projectDesk.summary()?.id;
      panels.hide(false);await projectDesk.flush();
      await projectDesk.open(null,null,'Elsewhere');
      await motionSequence.open();const next=fresh();
      try{await motionSequence.accept(job(approved),later);}catch{report.switched=same(fresh(),next);}
      return report;
     }""")
                    print("Editor boundaries", result, flush=True)
                    assert result == dict(
                        stale=True,
                        mcp=True,
                        invalid=6,
                        good=True,
                        back=True,
                        switched=True,
                    )
                    assert not errors
                print("Session passed", errors)
                assert not errors
            except Exception:
                print("Failure", errors)
                try:
                    p.screenshot(path=dest / "failure.png")
                except Exception:
                    pass
                raise
            finally:
                try:
                    p.evaluate('document.querySelector("#windowClose").click()')
                except Exception:
                    pass
        child.wait(timeout=15)
        assert child.returncode == 0
    finally:
        if child.poll() is None:
            child.terminate()
            child.wait(timeout=10)

    print("Verified", case)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--case", choices=CASES, action="append")
    parser.add_argument(
        "--exe",
        type=Path,
        default=Path(
            os.environ.get(
                "LOGICCUT_VERIFY_EXE", ROOT / "target/debug/logiccut-studio.exe"
            )
        ),
    )
    parser.add_argument(
        "--out",
        type=Path,
        default=Path(os.environ.get("LOGICCUT_ARTIFACT_DIR", ROOT / "target"))
        / "ui-verification",
    )
    args = parser.parse_args()
    if os.name != "nt" or not args.exe.is_file() or not __debug__:
        raise RuntimeError(
            "Use normal Python on Windows and point --exe at a current Studio build."
        )
    for case in args.case or CASES:
        run(case, args.out.resolve(), args.exe.resolve())
