"""Drive the real Windows WebView2 and stdio worker with synthetic graphics.

No device or external MCP client is required. Use a current development
executable. Both processes point to a fresh verification directory.
"""

import argparse
import json
import os
import queue
import socket
import subprocess
import threading
import time
import urllib.request
import uuid
from contextlib import contextmanager
from pathlib import Path

from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parents[1]


def wait_for(p, expression):
    for _ in range(140):
        if p.evaluate(expression):
            return
        p.wait_for_timeout(100)
    raise TimeoutError(expression)


class Mcp:
    """A tiny local test client. The subprocess speaks ordinary stdio."""

    def __init__(self, exe, env, *, forward=False):
        self.seq = 0
        self.pending = 0
        self.modern = False
        self.replies = queue.Queue()
        cmd = [str(exe), "--studio" if forward else "--studio-mcp"]
        self.child = subprocess.Popen(
            cmd,
            env=dict(env, LOGICCUT_MOCK_OBS="1"),
            cwd=exe.parent,
            creationflags=subprocess.CREATE_NO_WINDOW,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
        )
        self.thread = threading.Thread(target=self.read, daemon=True)
        self.thread.start()

    def read(self):
        for line in self.child.stdout:
            self.replies.put(line)
        self.replies.put(None)

    def close(self):
        self.child.stdin.close()
        try:
            self.child.wait(timeout=8)
        except subprocess.TimeoutExpired:
            self.child.terminate()
            self.child.wait(timeout=5)
            raise
        self.thread.join(timeout=3)
        self.child.stdout.close()
        assert self.child.returncode == 0, self.child.returncode

    def send(self, method, params=None, *, notify=False):
        params = dict(params or {})
        if self.modern and not notify:
            params["_meta"] = {
                "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                "io.modelcontextprotocol/clientInfo": {
                    "name": "Studio test",
                    "version": "1",
                },
                "io.modelcontextprotocol/clientCapabilities": {},
            }
        msg = {"jsonrpc": "2.0", "method": method, "params": params}
        if not notify:
            self.seq += 1
            msg["id"] = self.seq
        self.child.stdin.write((json.dumps(msg) + "\n").encode("utf-8"))
        self.child.stdin.flush()
        return self.seq

    def read_id(self, seq):
        raw = self.replies.get(timeout=12)
        assert raw is not None, ("stdio stopped", self.child.poll())
        reply = json.loads(raw)
        assert reply["jsonrpc"] == "2.0" and reply["id"] == seq, reply
        return reply

    def rpc(self, method, params=None):
        reply = self.read_id(self.send(method, params))
        assert "result" in reply, reply
        if self.modern:
            assert reply["result"]["resultType"] == "complete", reply
        return reply["result"]

    def hello(self, modern=False):
        self.modern = modern
        if modern:
            info = self.rpc("server/discover")
            assert "2026-07-28" in info["supportedVersions"]
        else:
            info = self.rpc(
                "initialize",
                {
                    "protocolVersion": "2025-11-25",
                    "clientInfo": {"name": "Studio test", "version": "1"},
                    "capabilities": {},
                },
            )
            assert info["protocolVersion"] == "2025-11-25"
            self.send("notifications/initialized", notify=True)
        assert "tools" in info["capabilities"]
        self.rpc("ping")
        tools = self.rpc("tools/list")["tools"]
        assert {
            "studio_connect",
            "studio_inspect",
            "studio_scene",
            "studio_layer",
            "studio_compose",
            "studio_motion",
            "studio_performance",
            "studio_direct",
            "studio_shot",
            "studio_model",
            "studio_movie",
            "studio_grade",
            "studio_undo",
            "studio_disconnect",
        } <= {t["name"] for t in tools}
        assert all(t["inputSchema"]["additionalProperties"] is False for t in tools)
        seq = self.send("tools/call", {"name": "obs_start_streaming", "arguments": {}})
        assert self.read_id(seq)["error"]["code"] == -32602

    def begin(self, tool, **args):
        self.pending = self.send("tools/call", {"name": tool, "arguments": args})

    def finish(self, *, error=False):
        reply = self.read_id(self.pending)
        result = reply["result"]
        assert result["isError"] == error, reply
        text = result["content"][0]["text"]
        if error:
            return text
        assert json.loads(text) == result["structuredContent"]
        return result["structuredContent"]

    def call(self, tool, *, error=False, **args):
        self.begin(tool, **args)
        return self.finish(error=error)


@contextmanager
def desktop(exe, out, scene="Stage"):
    """Start only the graphics fixture. An unmodified installed app is never used."""
    if (exe.parent / "obs-runtime/bin/64bit/obs.dll").is_file():
        raise ValueError(
            "Point --exe at the development build, outside the installed runtime."
        )
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    env = dict(
        os.environ,
        LOGICCUT_MOCK_OBS="0",
        LOGICCUT_ARTIFACT_DIR=str(out),
        WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f"--remote-debugging-port={port} --disable-background-networking --no-first-run",
        WEBVIEW2_USER_DATA_FOLDER=str(out / "webview"),
    )
    http = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    child = subprocess.Popen(
        [str(exe), "--verify-ui", "--verify-compositor"],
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
                time.sleep(0.2)
        else:
            raise RuntimeError("WebView did not start")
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
                if browser.contexts[0].pages:
                    browser.contexts[0].pages[0].wait_for_timeout(150)
                else:
                    time.sleep(0.2)
            assert pages
            p = pages[0]
            p.set_default_timeout(8000)
            errors = []
            p.on("pageerror", lambda e: errors.append(str(e)))
            try:
                wait_for(
                    p,
                    "window.studio?.state?.studio?.obs_mode==='native' && !!document.getElementById('designStream')?.naturalWidth",
                )
                assert p.evaluate(
                    "name=>current().name===name&&!state.preview.connected_cameras.length",
                    scene,
                )
                for f in ["studio-mcp.js", "studio-mcp.css"]:
                    actual = p.evaluate(
                        "async path => (await fetch(path)).text()", f
                    ).replace("\r\n", "\n")
                    assert actual == (ROOT / "studio-ui" / f).read_text(
                        encoding="utf-8-sig"
                    )
                yield p, env
                assert not errors, errors
            except Exception:
                print("WebView errors", errors, flush=True)
                try:
                    print("Notice", p.locator("#toast").text_content(), flush=True)
                    p.screenshot(path=out / "failure.png")
                except Exception:
                    pass
                raise
            finally:
                try:
                    p.evaluate("document.getElementById('windowClose').click()")
                except Exception:
                    pass
        child.wait(timeout=20)
        assert child.returncode == 0
    finally:
        if child.poll() is None:
            child.terminate()
            child.wait(timeout=8)


def performance(p, m, allow, click, out, latest):
    """A real open shot, scoped IDs and draft-only changes, with no render."""
    assert not m.call("studio_performance")["performance"]
    scene = latest["program"]
    before = allow(
        "studio_shot",
        op="draft",
        scene=scene,
        revision=latest["revision"],
        name="Private character",
        subject="rig3d",
        width=640,
        fps=24,
        seconds=3,
        sequence=[
            {
                "id": "private-first",
                "action": "walk",
                "start": 1,
                "end": 36,
                "to": [1, 0, 0],
                "strength": 0.8,
                "gesture": {
                    "action": "wave",
                    "offset": 5,
                    "length": 18,
                    "side": "R",
                    "strength": 0.75,
                },
            },
            {
                "id": "private-last",
                "action": "bow",
                "start": 37,
                "end": 56,
                "from": [1, 0, 0],
                "to": [1, 0, 0],
            },
        ],
    )
    assert before["changed"]
    wait_for(p, "!!motionSequence.connected()")
    original = p.evaluate("motionSequence.connected().value")
    assert original["name"] == "Private character"
    current = m.call("studio_performance")
    assert "private" not in json.dumps(
        current
    ).lower() and "local_file" not in json.dumps(current)
    perf = current["performance"]
    assert perf["open"] and perf["scene"] == scene and perf["subject"] == "rig3d"
    assert perf["moves"][0]["gesture"]["side"] == "R"
    target = {"scene": scene, "performance": perf["id"]}
    patch = {
        **target,
        "op": "update",
        "move": perf["moves"][0]["id"],
        "change": {"action": "run", "gesture": {"side": "L"}},
    }
    m.begin("studio_direct", **patch, revision=current["revision"])
    ui = p.locator("#mcpMotionReview")
    ui.wait_for()
    assert ui.get_by_text("Gesture side", exact=True).count()
    assert p.evaluate("motionSequence.connected().value") == original
    p.mouse.move(2, 12)
    p.screenshot(path=out / "review-performance.png")
    click("Allow this edit once")
    changed = m.finish()
    assert changed["changed"] and changed["canUndo"]
    assert p.evaluate("!shotDesk.summary().running&&!!motionSequence.connected()")
    expected = json.loads(json.dumps(original))
    expected["sequence"][0]["action"] = "run"
    expected["sequence"][0]["gesture"]["side"] = "L"
    assert p.evaluate("motionSequence.connected().value") == expected
    assert changed["performance"]["moves"][0]["id"] == patch["move"]
    undone = allow("studio_undo", revision=changed["revision"])
    assert (
        undone["changed"] and p.evaluate("motionSequence.connected().value") == original
    )
    # A change to the underlying take must invalidate the proposal, even if
    # the names, placement and active scene remain the same.
    m.begin("studio_direct", **patch, revision=undone["revision"])
    ui.wait_for()
    p.evaluate("""async()=>{
      const d=motionSequence.connected(),v=structuredClone(d.value);
      v.sequence[1].strength=.63;
      await motionSequence.amend(d.owner,d.value,v);
    }""")
    click("Allow this edit once")
    assert "newer" in m.finish(error=True)
    expected = json.loads(json.dumps(original))
    expected["sequence"][1]["strength"] = 0.63
    assert p.evaluate("motionSequence.connected().value") == expected
    rev = m.call("studio_performance")["revision"]
    overlap = m.call(
        "studio_direct",
        op="insert",
        **target,
        revision=rev,
        change={"action": "look", "start": 3, "end": 5},
        error=True,
    )
    assert overlap and not ui.is_visible()
    inserted = allow(
        "studio_direct",
        op="insert",
        **target,
        revision=rev,
        change={"action": "look", "start": 57, "end": 72, "gaze": "camera"},
    )
    added = inserted["performance"]["moves"][-1]
    assert added["action"] == "look" and added["gaze"] == "camera"
    result = allow(
        "studio_direct",
        op="remove",
        **target,
        revision=inserted["revision"],
        move=added["id"],
    )
    assert len(result["performance"]["moves"]) == 2
    assert p.evaluate("motionSequence.connected().value") == expected
    p.evaluate(
        "typeof animationDesk!=='undefined'&&animationDesk.active()?animationDesk.back():panels.hide(false)"
    )
    assert not m.call("studio_performance")["performance"]
    p.evaluate("studioMcp.open()")
    print(
        "Reviewed performance, gestures, movement IDs, undo and stale refusal passed",
        flush=True,
    )
    return m.call("studio_inspect")


def show_models(p):
    details = p.locator(".mcp-models")
    details.wait_for()
    if details.get_attribute("open") is None:
        details.locator("summary").click()


def shared_prop(p, m, out):
    """Attach one local fixture to a draft before the operator permits reuse."""
    from verify_shots_geometry import sample_scan

    key = sample_scan(out)
    local = p.evaluate(
        """async id=>{
       const mesh=await native('studio_shot',{action:'import_scan',args:{id}});
       const draft={name:'Prop design',subject:'objects',width:640,fps:12,seconds:1,
            objects:[{id:'signal',shape:'mesh',asset:mesh.id,name:'Beacon',size:[.75,.75,.75]}]};
       await shotDesk.open(current(),null,{draft});
       return mesh.id;
    }""",
        key,
    )
    wait_for(
        p,
        "shotDesk.stage()?.active() && shotDesk.stage().snapshot().objects[0].name==='Beacon'",
    )
    p.evaluate("studioMcp.open()")
    show_models(p)
    assert not m.call("studio_inspect")["models"]
    p.get_by_role("button", name="Share Beacon", exact=True).click()
    p.get_by_role("button", name="Stop sharing Beacon", exact=True).wait_for()
    approved = m.call("studio_inspect")
    assert local not in json.dumps(approved)
    [model] = approved["models"]
    p.evaluate("animationDesk.back()")
    p.evaluate("studioMcp.open()")
    return local, dict(
        shape="mesh",
        id="beacon",
        asset=model["id"],
        position=[1.6, 0, 1.5],
        size=[0.75, 0.75, 0.75],
        spin=[0, 0, 1],
    )


def verify_actor_take(p, m, allow, out, latest, model_take=False):
    """Use a real, project-linked local character without publishing."""
    local, prop = shared_prop(p, m, out) if model_take else (None, None)
    before = m.call("studio_inspect", scene=latest["program"])
    loaded = allow(
        "studio_shot",
        scene=latest["program"],
        revision=before["revision"],
        op="render",
        name="Actor on stage",
        objects=[prop] if prop else [],
        subject="rig2d",
        quality="preview",
        transparent=True,
        width=640,
        fps=12,
        seconds=1,
        sequence=[
            {
                "id": "stage-block",
                "action": "walk",
                "start": 1,
                "end": 12,
                "from": [-1, 0, 0],
                "to": [1, 0, 0],
                "gesture": {"action": "wave", "side": "R", "offset": 2, "length": 9},
            },
        ],
    )
    assert loaded["shots"]
    deadline = time.monotonic() + 150
    while time.monotonic() < deadline:
        latest = m.call("studio_inspect")
        shots = latest["shots"]["recent"]
        assert not any(
            s["state"] in ("missing", "failed", "interrupted") for s in shots
        ), shots
        stack = m.call("studio_inspect", scene=latest["program"])
        characters = [i for i in stack["layers"] if i.get("character")]
        if characters:
            break
        p.wait_for_timeout(700)
    else:
        raise TimeoutError("Studio did not attach the rendered character")
    assert stack["count"] == before["count"] + 1 and len(characters) == 1
    layer = characters[0]["id"]
    current = m.call("studio_performance", scene=latest["program"], layer=layer)
    perf = current["performance"]
    assert not perf["open"] and perf["subject"] == "rig2d"
    assert "stage-block" not in json.dumps(perf)
    assert "Actor on stage" not in json.dumps(perf) and ".mov" not in json.dumps(perf)
    assert len(perf["moves"]) == 1 and perf["moves"][0]["gesture"]["offset"] == 2
    staged = allow(
        "studio_direct",
        op="update",
        scene=latest["program"],
        layer=layer,
        revision=current["revision"],
        performance=perf["id"],
        move=perf["moves"][0]["id"],
        change={"gesture": {"side": "L"}},
    )
    assert staged["changed"] and staged["performance"]["open"]
    assert staged["performance"]["moves"][0]["gesture"]["side"] == "L"
    assert p.evaluate(
        "motionSequence.connected().value.name==='Actor on stage'&&!shotDesk.summary().running"
    )
    p.screenshot(path=out / "linked-performance.png")
    p.evaluate(
        "typeof animationDesk!=='undefined'&&animationDesk.active()?animationDesk.back():panels.hide(false)"
    )
    original = m.call("studio_performance", scene=latest["program"], layer=layer)[
        "performance"
    ]
    assert not original["open"] and original["moves"][0]["gesture"]["side"] == "R"
    assert original["id"] == perf["id"]
    p.evaluate("studioMcp.open()")
    d = m.call("studio_inspect")
    take = characters[0]["shot"]
    args = dict(
        scene=latest["program"], layer=layer, id=take, op="open", revision=d["revision"]
    )
    assert m.call("studio_shot", **{**args, "id": "b9999"}, error=True)
    opened = allow("studio_shot", **args)
    assert opened["changed"]
    wait_for(p, "shotDesk.stage()?.active() && !!motionSequence.connected()")
    assert p.evaluate(
        "motionSequence.connected().value.sequence[0].gesture.side==='R' && !shotDesk.summary().running"
    )
    if model_take:
        assert p.evaluate(
            "id=>shotDesk.stage().snapshot().objects.some(o=>o.shape==='mesh'&&o.asset===id)",
            local,
        )
        assert local not in json.dumps(opened)
        assert opened["models"][0]["placements"][0]["position"] == prop["position"]
        p.screenshot(path=out / "reopened-model.png")
    p.evaluate("animationDesk.back()")
    p.evaluate("studioMcp.open()")
    if model_take:
        show_models(p)
        p.get_by_role("button", name="Stop sharing Beacon", exact=True).click()
        after = m.call("studio_inspect")
        assert not after["models"]
        assert m.call(
            "studio_shot", **{**args, "revision": after["revision"]}, error=True
        )
        assert not p.evaluate("animationDesk.active()")
        placed = m.call("studio_inspect", scene=latest["program"])
        assert any(i["id"] == layer and i.get("shot") == take for i in placed["layers"])
        print(
            "Linked model render, original reopen and revocation denial passed",
            flush=True,
        )
    print("Native linked shot read, gesture revision and original reopened", flush=True)
    return m.call("studio_inspect")


def motion_keys(actor=False, prop=False):
    return [
        dict(
            frame=n,
            position=[-1.6 + x * 0.4, 0, 0]
            if actor
            else [x * 0.5 - 0.65, 0.32, 0.17]
            if prop
            else [x, 0, 1],
            rotation=[0, 0, z],
            curve=curve,
            **(
                {"scale": round(scale * 0.77, 3)}
                if actor
                else {"size": [round(scale * 0.29, 3)] * 3}
                if prop
                else {"size": [scale] * 3}
            ),
        )
        for n, x, z, scale, curve in [
            (1, -0.5, 0, 0.9, "smooth"),
            (6, 0, 180, 1.3, "linear"),
            (12, 0.5, 720, 1.0, "hold"),
        ]
    ]


def verify_cast(p, m, allow, out, poses=False):
    """Draft a nested prop assembly, two named rigs and independent pose data."""
    d = m.call("studio_inspect")
    recipe = dict(
        op="draft",
        scene=d["program"],
        revision=d["revision"],
        subject="rig3d",
        name="Ensemble study",
        width=640,
        fps=12,
        seconds=2,
        motion="idle",
        objects=[
            dict(
                id="set",
                shape="plane",
                name="Stage",
                position=[0, 0, -0.01],
                size=[5.7, 3.75, 0.05],
                color="#303844",
            ),
            dict(
                id="disc",
                parent="set",
                shape="cylinder",
                name="Marker",
                position=[-0.83, 0.3, 0.15],
                size=[0.29, 0.29, 0.29],
                color="#ffb760",
            ),
        ],
        actors=[
            dict(
                id="one",
                name="Guide",
                subject="rig2d",
                position=[-1.76, 0, 0],
                color="#ca6a42",
                accent="#f8cb77",
                scale=0.72,
                sequence=[dict(id="hello", action="wave", start=1, end=24)],
            ),
            dict(
                id="two",
                name="Friend",
                subject="rig3d",
                position=[1.78, 0, 0],
                color="#4072a7",
                accent="#f4bc78",
                scale=0.8,
                face=[
                    dict(frame=1, blink=0),
                    dict(frame=8, blink=1),
                    dict(frame=10, blink=0),
                ],
            ),
        ],
    )
    if poses:
        recipe["objects"][1]["poses"] = motion_keys(prop=True)
        recipe["actors"][0]["poses"] = motion_keys(actor=True)
        for field, models in (
            ("objects", [{"shape": "box", "poses": motion_keys(actor=True)}]),
            ("actors", [{"id": "extra", "poses": motion_keys()}]),
        ):
            assert m.call("studio_shot", **{**recipe, field: models}, error=True)
    for field, values in dict(
        objects=[dict(shape="mesh", asset="example"), dict(shape="box", parent="self")],
        actors=[dict(id="set"), dict(id="character", voice=True)],
    ).items():
        for bad in values:
            assert m.call("studio_shot", **{**recipe, field: [bad]}, error=True)
    approved = allow("studio_shot", **recipe)
    assert approved["changed"]
    wait_for(p, "!!motionSequence.connected()")
    current = p.evaluate("motionSequence.connected().value")
    assert current["objects"][1]["parent"] == "set"
    assert current["actors"][0]["sequence"][0]["action"] == "wave"
    assert current["actors"][1]["face"][1]["blink"] == 1
    if poses:
        assert current["objects"][1]["poses"] == motion_keys(prop=True)
        assert current["actors"][0]["poses"] == motion_keys(actor=True)
    assert not p.evaluate("!!shotDesk.summary().running")
    shared = m.call("studio_performance")
    assert "Guide" not in json.dumps(shared) and "Friend" not in json.dumps(shared)
    p.screenshot(path=out / "cast.png")
    p.evaluate("animationDesk.back()")
    p.evaluate("studioMcp.open()")
    print("Reviewed multi-actor draft and nested props passed", flush=True)


def verify_models(p, m, allow, click, out, shot, poses=False):
    """Local synthetic geometry only. No picker, image capture or physical input."""
    from verify_shots_geometry import sample_scan

    key = sample_scan(out)
    private = p.evaluate(
        """async id=>{
        const action=(action,args)=>native('studio_shot',{action,args});
        const model=await action('import_scan',{id});
        const meta=await action('model_info',{id:model.id});
        const draft={name:'Glass study',subject:'objects',objects:[
            {id:'mount',shape:'plane',position:[0,0,0],size:[4.3,2.2,.05],color:'#353a45'},
            {id:'scan',parent:'mount',shape:'mesh',name:'Prism',asset:model.id,
            position:[0,0,1],size:[1,1,1],color:'#ffffff'}],width:640,fps:12,seconds:1,
            actors:[{id:'lead',name:'Pino',subject:'rig2d',position:[-1.25,0,0]}]};
        await shotDesk.open(current(),null,{draft});
        return {key:id,model:model.id,seal:meta.signature,vertices:meta.fullVertices,triangles:meta.fullTriangles};
    }""",
        key,
    )
    wait_for(
        p,
        "shotDesk.stage()?.active() && shotDesk.stage().snapshot().objects?.[1]?.shape==='mesh'",
    )
    snap = "shotDesk.stage().snapshot()"
    initial = p.evaluate(snap)
    assert initial["objects"][1]["asset"] == private["model"]
    p.evaluate("studioMcp.open()")
    assert p.evaluate(
        """async asset=>{
       const command={tool:'shot',op:'draft',subject:'objects',objects:[{shape:'mesh',asset}]};
       for(const run of [{steps:[]},{steps:[],check:()=>true},{steps:[],check:()=>true,approvedModels:new Set()}]){
          try {await shotDesk.action(command,current(),run);return false;} catch {}
       }
       return true;
    }""",
        private["model"],
    )
    assert p.evaluate(snap) == initial
    show_models(p)

    def inspect():
        info = m.call("studio_inspect")
        for value in [
            key,
            private["model"],
            private["seal"],
            "Prism",
            "Glass study",
            "Pino",
            ".ply",
            str(out),
        ]:
            assert value not in json.dumps(info), value
        return info

    assert not inspect()["models"]
    share = p.get_by_role("button", name="Share Prism", exact=True)
    share.evaluate("b=>b.click()")
    assert not inspect()["models"]
    share.click()
    p.get_by_role("button", name="Stop sharing Prism", exact=True).wait_for()
    shot("model-grant")
    before = inspect()
    [model] = before["models"]
    assert set(model) == {
        "id",
        "placements",
        "vertices",
        "triangles",
        "textured",
        "simplified",
        "dimensions",
    }
    assert (
        model["vertices"] == private["vertices"]
        and model["triangles"] == private["triangles"]
    )
    assert model["id"].startswith("g") and len(model["placements"]) == 1
    [placement] = model["placements"]
    assert placement["id"].startswith("j") and placement["position"] == [0, 0, 1]
    args = dict(
        revision=before["revision"],
        asset=model["id"],
        placement=placement["id"],
        position=[0.75, 0, 1],
        spin=[0, 0, 0.5],
        color="#f4c29a",
    )
    if poses:
        args["poses"] = motion_keys()
        assert placement["frames"] == 12 and placement["poseCount"] == 0
        assert m.call("studio_inspect", asset=args["asset"], error=True)
        assert m.call(
            "studio_model",
            **{**args, "poses": list(reversed(args["poses"]))},
            error=True,
        )
        beyond = motion_keys()
        beyond[-1]["frame"] = 13
        assert m.call("studio_model", **{**args, "poses": beyond}, error=True)
    for name, bad in [
        ("asset", private["model"]),
        ("asset", "g9999"),
        ("placement", "j9999"),
        ("path", "model.ply"),
    ]:
        assert m.call("studio_model", **{**args, name: bad}, error=True)
    m.begin("studio_model", **args)
    p.locator(".mcp-proposal").wait_for()
    shot("model-review")
    click("Allow this edit once")
    applied = m.finish()
    assert (
        applied["changed"]
        and applied["canUndo"]
        and applied["models"][0]["placements"][0]["position"] == args["position"]
    )
    expected = json.loads(json.dumps(initial))
    expected["objects"][1].update({k: args[k] for k in ("position", "spin", "color")})
    if poses:
        expected["objects"][1]["poses"] = motion_keys()
        filters = dict(asset=args["asset"], placement=args["placement"])
        page = m.call("studio_inspect", limit=2, **filters)
        assert (
            page["count"] == 3
            and page["next"] == 2
            and page["poses"] == motion_keys()[:2]
        )
        last = m.call("studio_inspect", offset=2, **filters)
        assert last["next"] is None and last["poses"] == motion_keys()[2:]
        assert m.call("studio_inspect", **{**filters, "placement": "j9999"}, error=True)
    assert p.evaluate(snap) == expected
    assert m.call("studio_model", **args, error=True)
    assert allow("studio_undo", revision=applied["revision"])["changed"]
    assert p.evaluate(snap) == initial
    if poses:
        assert not m.call("studio_inspect", **filters)["poses"]
    args.update(revision=inspect()["revision"])
    m.begin("studio_model", **args)
    p.locator(".mcp-proposal").wait_for()
    click("Stop sharing Prism")
    assert m.finish(error=True)
    assert not inspect()["models"] and p.evaluate(snap) == initial
    assert m.call(
        "studio_model", **{**args, "revision": inspect()["revision"]}, error=True
    )
    share.click()
    p.get_by_role("button", name="Stop sharing Prism", exact=True).wait_for()
    current = inspect()
    new = current["models"][0]["id"]
    assert new != model["id"]
    recipe = dict(
        scene=current["program"],
        op="draft",
        revision=current["revision"],
        name="Second model study",
        subject="objects",
        seconds=1,
        width=640,
        fps=12,
    )
    mesh = dict(shape="mesh", asset=new, position=[-1, 0, 1], size=[1.5, 1.5, 1.5])
    for bad in [private["model"], model["id"], "g9999", "model.ply"]:
        assert m.call(
            "studio_shot", objects=[{**mesh, "asset": bad}], **recipe, error=True
        )
    reused = allow("studio_shot", objects=[mesh], **recipe)
    assert (
        reused["changed"]
        and reused["models"][0]["placements"][0]["position"] == mesh["position"]
    )
    assert p.evaluate(snap)["objects"][0]["asset"] == private["model"]
    assert not p.evaluate("!!shotDesk.summary().running")
    p.screenshot(path=out / "model-reuse.png")
    # Corrupt only our isolated, generated scan between review and approval.
    # Restoring the file must not quietly reinstate the old grant.
    original = p.evaluate(snap)
    attached = inspect()
    active = attached["models"][0]["placements"][0]
    m.begin(
        "studio_model",
        revision=attached["revision"],
        asset=new,
        placement=active["id"],
        position=[0, 1, 1],
    )
    p.locator(".mcp-proposal").wait_for()
    blob = out / "models" / private["model"] / "geometry.lcm"
    assert (
        blob.resolve() == blob
        and blob.stat().st_nlink == 1
        and blob.stat().st_size < 4096
    )
    data = blob.read_bytes()
    try:
        blob.write_bytes(data[:-1] + bytes([data[-1] ^ 1]))
        click("Allow this edit once")
        assert m.finish(error=True)
    finally:
        blob.write_bytes(data)
    assert p.evaluate(snap) == original and not inspect()["models"]
    p.evaluate("animationDesk.back()")
    p.evaluate("studioMcp.open()")
    print(
        "Approved 3D model grant, reversible edit, revocation, reuse and changed-file denial passed",
        flush=True,
    )


def verify_camera_edit(p, m, allow, out, data):
    path = data["layers"][2]["clips"][0]["path"]
    session = {
        "name": "Dual",
        "width": 640,
        "height": 360,
        "fps": 30,
        "duration": 3,
        "layers": [
            {
                "name": n,
                "role": "picture",
                "angle": True,
                "clips": [{"path": path, "in": i * 0.25}],
            }
            for i, n in enumerate(("First camera", "Second camera"))
        ],
        "multicam": {"master": 0},
    }
    p.evaluate("s=>editorDesk.importSession(s)", session)
    wait_for(p, "editorDesk.context()?.cameras?.length===2")
    p.evaluate("studioMcp.open()")
    before = m.call("studio_inspect")
    cameras = before["movie"]["cameras"]
    assert len(cameras) == 2 and [x["index"] for x in cameras] == [1, 2]
    assert all(
        set(c) == {"index", "id", "master", "active", "available"} for c in cameras
    )
    assert cameras[0]["master"] and cameras[0]["active"]
    args = {
        "op": "camera",
        "track": cameras[1]["id"],
        "at": 1.0,
        "revision": before["revision"],
    }
    assert m.call("studio_movie", **{**args, "track": "t99999"}, error=True)
    assert m.call(
        "studio_movie", **{**args, "at": before["movie"]["duration"]}, error=True
    )
    result = allow("studio_movie", **args)
    assert result["changed"] and result["canUndo"]
    assert m.call("studio_movie", **args, error=True)
    p.evaluate(
        "editorDesk.action({tool:'movie',op:'seek',at:1.25},current(),{steps:[]})"
    )
    after = m.call("studio_inspect")
    assert after["movie"]["cameras"][1]["active"]
    assert after["movie"]["cameras"][0]["master"]
    assert after["program"] == before["program"]
    p.screenshot(path=out / "multicam.png")
    undone = allow("studio_undo", revision=after["revision"])
    assert (
        undone["changed"] and m.call("studio_inspect")["movie"]["cameras"][0]["active"]
    )
    p.evaluate("editorDesk.action({tool:'movie',op:'redo'},current(),{steps:[]})")
    assert p.evaluate(
        "editorDesk.context().cameras[1].active && editorDesk.context().cameras[0].master"
    )
    p.evaluate("editorDesk.action({tool:'movie',op:'undo'},current(),{steps:[]})")
    assert p.evaluate("editorDesk.context().cameras[0].active")
    print("Reviewed camera cut and restoration passed", flush=True)


def verify_media_placement(p, m, allow, click, out, camera=False):
    """No arbitrary filesystem accesses are available through MCP."""
    from verify_movie_ui import inputs

    data = inputs(out)
    p.evaluate("s=>editorDesk.importSession(s)", data)
    wait_for(p, "editorDesk.context()?.assets?.length>=3")
    p.evaluate("studioMcp.open()")
    prior = m.call("studio_inspect")
    d = prior["movie"]
    assert d and len(d["assets"]) >= 3
    assert "Theme.wav" not in json.dumps(d) and "Camera" not in json.dumps(d)
    assert ".mp4" not in json.dumps(d) and "Golden hour" not in json.dumps(d)
    video = next(v for v in d["assets"] if v["kind"] == "video")
    assert video["width"] == 640 and video["height"] == 360
    assert set(video) <= {"id", "kind", "width", "height", "duration"}
    insert = {
        "op": "place",
        "asset": video["id"],
        "at": d["duration"],
        "revision": prior["revision"],
    }
    assert m.call("studio_movie", **{**insert, "asset": "a99999"}, error=True)
    m.begin("studio_movie", **insert)
    p.locator(".mcp-proposal").wait_for()
    assert p.evaluate("editorDesk.context().clipCount") == d["count"]
    p.screenshot(path=out / "library-review.png")
    click("Decline edit")
    assert "declined" in m.finish(error=True)
    result = allow("studio_movie", **insert)
    assert result["changed"] and result["canUndo"]
    assert result["movie"]["count"] == d["count"] + 1
    assert result["movie"]["duration"] > d["duration"]
    undone = allow("studio_undo", revision=result["revision"])
    assert undone["changed"]
    latest = m.call("studio_inspect")
    assert latest["movie"]["count"] == d["count"]
    assert latest["movie"]["duration"] == d["duration"]
    print(
        "Library allowlist, placement review, opaque reference and undo passed",
        flush=True,
    )
    if camera:
        verify_camera_edit(p, m, allow, out, data)
        return m.call("studio_inspect")
    return latest


def run(
    exe,
    out,
    cli=None,
    render=False,
    actor=False,
    library=False,
    focused=False,
    cast=False,
    camera=False,
    models=False,
    poses=False,
    model_take=False,
):
    out.mkdir(parents=True)
    print("Connected apps", out, flush=True)
    with desktop(exe, out) as (p, env):

        def click(text):
            p.get_by_role("button", name=text, exact=True).first.click()

        def ready(status):
            p.locator(f'#mcpApp[data-status="{status}"]').wait_for()

        def shot(name):
            p.mouse.move(12, 10)
            p.wait_for_timeout(140)
            p.screenshot(path=out / (name + ".png"))
            overflow = p.evaluate("""()=>{
            const host=$('utility'),box=host.getBoundingClientRect();
            return {outside:box.bottom>innerHeight+1||box.right>innerWidth+1||box.x<0||box.y<0,
            overflow:[...document.querySelectorAll('#mcpApp,#panelContent,.mcp-identity,.mcp-actions,.mcp-form,.mcp-grant')].filter(n=>n.scrollWidth>n.clientWidth+2).map(n=>n.id||n.className)}
            }""")
            print(name, overflow, flush=True)
            assert not overflow["outside"] and not overflow["overflow"], overflow

        def approval(mode="review", labels=False):
            p.evaluate("studioMcp.open()")
            ready("off")
            p.get_by_label("Access", exact=True).select_option(mode)
            p.get_by_label("Share scene names and titles", exact=True).set_checked(
                labels
            )
            click("Start local session")
            ready("waiting")
            pair = m.call("studio_connect")
            assert pair["status"] == "approval", pair
            ready("approval")
            assert pair["pairingCode"] == p.locator(".mcp-code").text_content()
            assert "approval" in m.call("studio_inspect", error=True)
            if mode == "review":
                shot("pair")
            click("Approve connection")
            ready("connected")
            assert m.call("studio_connect")["status"] == "connected"

        def allow(tool, **kwargs):
            m.begin(tool, **kwargs)
            p.locator(".mcp-proposal").wait_for()
            click("Allow this edit once")
            return m.finish()

        def wait_closed():
            p.locator("#mcpMarker").wait_for(state="detached")
            deadline = time.monotonic() + 4
            while (out / ".connected-apps").exists():
                assert time.monotonic() < deadline
                p.wait_for_timeout(80)

        if focused:
            m = Mcp(cli or exe, env, forward=bool(cli))
            try:
                m.hello(modern=True)
                approval("edit")
                if cast:
                    verify_cast(p, m, allow, out, poses)
                if actor:
                    verify_actor_take(
                        p, m, allow, out, m.call("studio_inspect"), model_take
                    )
                if models:
                    verify_models(p, m, allow, click, out, shot, poses)
                if library:
                    verify_media_placement(p, m, allow, click, out, camera)
                m.call("studio_disconnect")
                wait_closed()
            finally:
                m.close()
            print("Selected native Connected apps checks passed", flush=True)
            return

        p.evaluate("""async()=>{
           const s=current();
           await webGraphics.add('custom',s,{width:1920,height:1080,
              markup:'<div class="sky"></div>',
              css:'.sky{width:100%;height:100%;background:radial-gradient(ellipse at 69% 47%,#f9b35a77,transparent 70%),linear-gradient(135deg,#132444,#682e32)}'
           },{x:960,y:540},false);
           await webGraphics.add('lower',s,{title:'Private stage marker',subtitle:'Do not share'},null,false);
           await fullRefresh();await sceneDesk.open(s.id)
        }""")
        p.evaluate("studioMcp.open()")
        ready("off")
        for width, height in [(910, 560), (1440, 900)]:
            p.set_viewport_size({"width": width, "height": height})
            p.evaluate("studioMcp.open()")
            shot("setup-" + str(width))
        m = Mcp(exe, env)
        try:
            m.hello()
            assert "session" in m.call("studio_connect", error=True)
            approval()
            graph = m.call("studio_inspect")
            stage = graph["program"]
            assert graph["scenes"] == [{"id": stage, "layers": 2}], graph
            stack = m.call("studio_inspect", scene=stage, limit=2)
            assert len(stack["layers"]) == 2 and stack["count"] == 2
            for private in (
                "Private stage marker",
                "Do not share",
                "settings",
                "device_id",
                "css",
                "markup",
                "bearer",
                "local_file",
            ):
                assert private not in json.dumps(stack)
            assert m.call(
                "studio_layer",
                scene=stage,
                layer="l1",
                opacity=12,
                revision="r1111111111111111",
                error=True,
            )
            proposal = dict(
                scene=stage,
                revision=graph["revision"],
                layers=[
                    {
                        "template": "shape",
                        "text": "Studio B",
                        "ink": "#141514",
                        "fill": "#ffe2bc",
                        "x": 125,
                        "y": 109,
                        "width": 440,
                        "height": 126,
                    },
                    {
                        "template": "chat",
                        "messages": 4,
                        "at": "bottom right",
                        "width": 430,
                        "height": 530,
                    },
                ],
            )
            m.begin("studio_compose", **proposal)
            p.locator(".mcp-proposal").wait_for()
            shot("review")
            assert p.locator(".mcp-sample").first.evaluate(
                "(n)=>getComputedStyle(n).backgroundColor==='rgb(255, 226, 188)'"
            )
            p.locator(".mcp-diff summary").click()
            assert "#141514" in p.locator(".mcp-diff").inner_text()
            p.locator(".mcp-diff summary").click()
            p.set_viewport_size({"width": 910, "height": 560})
            shot("review-small")
            assert abs(p.locator("#utility").bounding_box()["x"] + 395 + 22 - 910) < 4
            header = p.locator("#panelHeader").bounding_box()
            x, y = header["x"] + 51, header["y"] + 15
            p.mouse.move(x, y)
            p.mouse.down()
            p.mouse.move(x - 176, y, steps=8)
            p.mouse.up()
            moved = p.locator("#utility").bounding_box()["x"]
            assert moved < header["x"] - 160, moved
            p.set_viewport_size({"width": 1440, "height": 900})
            p.wait_for_timeout(100)
            assert abs(p.locator("#utility").bounding_box()["x"] - moved) < 2
            p.locator("#panelHeader").dblclick(position={"x": 52, "y": 18})
            wait_for(
                p,
                "Math.abs(innerWidth-$('utility').getBoundingClientRect().right-22)<3",
            )
            click("Decline edit")
            assert "declined" in m.finish(error=True)
            assert p.evaluate("current().items.length===2")
            created = allow("studio_compose", **proposal)
            assert (
                created["changed"]
                and created["canUndo"]
                and len(created["layers"]) == 2
            ), created
            assert p.evaluate(
                "current().items.some(v=>v.source.settings.title==='Studio B')&&current().items.length===4"
            )
            assert "Studio B" not in json.dumps(created)
            shot("composed")
            undone = allow("studio_undo", revision=created["revision"])
            assert undone["changed"] and not undone["canUndo"]
            assert p.evaluate("current().items.length===2")
            shot("undone")
            # Reject an operator edit made while a proposal was waiting.
            m.begin("studio_compose", **{**proposal, "revision": undone["revision"]})
            p.locator(".mcp-proposal").wait_for()
            p.evaluate(
                "sceneDesk.changeState(sceneDesk.scene().items[1],{visible:false})"
            )
            if not p.locator(".mcp-proposal").is_visible():
                p.locator("#mcpMarker").click()
            click("Allow this edit once")
            assert "newer" in m.finish(error=True)
            assert p.evaluate(
                "current().items.length===2&&!current().items[1].transform.visible"
            )
            m.call("studio_disconnect")
            wait_closed()
            approval("inspect")
            snap = m.call("studio_inspect")
            assert "read only" in m.call(
                "studio_scene",
                op="create",
                name="Forbidden",
                revision=snap["revision"],
                error=True,
            )
            assert p.evaluate("state.studio.scenes.length===1")
            click("Disconnect connected app")
            wait_closed()
            assert m.call("studio_inspect", error=True)
            approval("edit", True)
            stack = m.call("studio_inspect", scene=m.call("studio_inspect")["program"])
            assert "Private stage marker" in json.dumps(stack)
            rev = stack["revision"]
            # Invalid second placement should unwind the first graphic.
            before = p.evaluate("current().items.length")
            m.call(
                "studio_compose",
                scene=stack["scene"],
                revision=rev,
                layers=[
                    {"template": "plain", "text": "Temporary"},
                    {"template": "shape", "x": 16000},
                ],
                error=True,
            )
            assert p.evaluate("current().items.length") == before
            latest = m.call("studio_inspect")
            other = allow(
                "studio_scene",
                op="create",
                name="Interview",
                revision=latest["revision"],
            )
            assert p.evaluate(
                "current().name==='Stage'&&sceneDesk.scene().name==='Interview'"
            )
            response = m.call(
                "studio_compose",
                scene=other["scene"],
                revision=other["revision"],
                layers=[
                    {
                        "template": "lower",
                        "text": "Rowan Ellis",
                        "subtitle": "Production designer",
                    }
                ],
            )
            layer = response["layers"][0]
            assert layer["kind"] == "lower"
            # Even direct-edit grants need approval for animation tracks.
            track = {"scene": other["scene"], "layer": layer["id"]}
            motion = allow(
                "studio_motion",
                **track,
                op="replace",
                revision=response["revision"],
                fps=24,
                keys=[
                    {"frame": 0, "x": -180, "ease": "out"},
                    {"frame": 18, "x": 140, "y": 580},
                    {"frame": 38, "x": 170, "rotation": -7},
                ],
            )
            assert motion["changed"] and motion["canUndo"] and not motion["motionBusy"]
            assert not p.evaluate("layerMotion.status().active")
            head = m.call("studio_inspect", **track, limit=2)
            assert head["motion"]["fps"] == 24 and head["next"] == 2
            tail = m.call("studio_inspect", **track, offset=2)
            assert tail["count"] == 3 and tail["next"] is None
            assert tail["keys"][0]["rotation"] == -7 and tail["keys"][0]["y"] == 580
            reverted = allow("studio_undo", revision=tail["revision"])
            assert reverted["changed"] and not m.call("studio_inspect", **track)["keys"]
            edit = m.call(
                "studio_layer",
                scene=other["scene"],
                layer=layer["id"],
                revision=reverted["revision"],
                text="R. Ellis",
                ink="#50edbe",
                dx=58,
            )
            assert edit["changed"] and edit["layers"][0]["style"]["text"] == "R. Ellis"
            assert "newer" in m.call(
                "studio_layer",
                scene=other["scene"],
                layer=layer["id"],
                revision=response["revision"],
                text="Stale",
                error=True,
            )
            assert p.evaluate(
                "state.studio.scenes[1].items[0].source.settings.title==='R. Ellis'"
            )
            p.evaluate("studioMcp.open()")
            p.evaluate("toggleTheme()")
            shot("activity-light")
            click("Undo last connected edit")
            wait_for(
                p,
                "state.studio.scenes[1].items[0].source.settings.title==='Rowan Ellis'",
            )
            p.evaluate("toggleTheme()")
            grade = m.call(
                "studio_grade",
                scene=other["scene"],
                layer=layer["id"],
                revision=m.call("studio_inspect")["revision"],
                exposure=0.25,
            )
            assert grade["changed"]
            # The graphics-only harness has no physical devices or destinations.
            p.evaluate("tool('obs_start_recording')")
            try:
                locked = m.call("studio_inspect")
                assert locked["outputActive"]
                assert "output" in m.call(
                    "studio_layer",
                    scene=other["scene"],
                    layer=layer["id"],
                    revision=locked["revision"],
                    text="No",
                    error=True,
                )
            finally:
                p.evaluate("tool('obs_stop_recording')")
            assert p.evaluate(
                "state.studio.scenes[1].items[0].source.settings.title==='Rowan Ellis'"
            )
            p.evaluate("projectDesk.open(null,null,'Other production')")
            wait_closed()
            assert p.evaluate("projectDesk.title()==='Other production'")
            assert m.call("studio_inspect", error=True)
        finally:
            m.close()
        m = Mcp(cli or exe, env, forward=bool(cli))
        try:
            m.hello(modern=True)
            approval("edit")
            latest = m.call("studio_inspect")
            m.begin(
                "studio_shot",
                op="render",
                scene=latest["program"],
                revision=latest["revision"],
                subject="objects",
                name="Orb",
                objects=[{"shape": "sphere", "color": "#79afcc", "metal": 0.6}],
            )
            if p.evaluate(
                "typeof shotDesk!=='undefined'&&typeof shotDesk.action==='function'"
            ):
                p.locator(".mcp-proposal").wait_for()
                shot("shot-review")
                click("Decline edit")
                assert "declined" in m.finish(error=True)
                latest = performance(p, m, allow, click, out, latest)
                if render:
                    before = m.call("studio_inspect", scene=latest["program"])
                    submitted = allow(
                        "studio_shot",
                        op="render",
                        scene=latest["program"],
                        revision=before["revision"],
                        name="Orbit form",
                        subject="objects",
                        motion="spin",
                        transparent=True,
                        width=640,
                        fps=12,
                        seconds=1,
                        objects=[
                            {
                                "shape": "gem",
                                "color": "#79afcc",
                                "metal": 0.6,
                                "spin": [0, 0, 1],
                            }
                        ],
                    )
                    assert submitted["shots"]
                    deadline = time.monotonic() + 150
                    while time.monotonic() < deadline:
                        latest = m.call("studio_inspect")
                        shots = latest["shots"]["recent"]
                        assert not any(
                            s["state"] in ("missing", "failed", "interrupted")
                            for s in shots
                        ), shots
                        stack = m.call("studio_inspect", scene=latest["program"])
                        if (
                            any(s["state"] == "ready" for s in shots)
                            and stack["count"] > before["count"]
                        ):
                            break
                        p.wait_for_timeout(700)
                    else:
                        raise TimeoutError("Blender did not place the approved shot")
                    assert any(i["kind"] == "media" for i in stack["layers"])
                    assert "local_file" not in json.dumps(
                        stack
                    ) and ".mov" not in json.dumps(stack)
                    shot("rendered")
                    latest = m.call("studio_inspect")
                if actor:
                    latest = verify_actor_take(p, m, allow, out, latest, model_take)
            else:
                assert not render and not actor, (
                    "Build Studio with the Blender UI before testing --render"
                )
                assert "unavailable" in m.finish(error=True)
            if cast:
                verify_cast(p, m, allow, out, poses)
                latest = m.call("studio_inspect")
            if models:
                verify_models(p, m, allow, click, out, shot, poses)
                latest = m.call("studio_inspect")
            if library:
                latest = verify_media_placement(p, m, allow, click, out, camera)
            m.begin(
                "studio_scene",
                op="create",
                name="Cancelled",
                revision=latest["revision"],
            )
            p.locator(".mcp-proposal").wait_for()
            m.send("notifications/cancelled", {"requestId": m.pending}, notify=True)
            wait_closed()
            assert p.evaluate("!state.studio.scenes.some(s=>s.name==='Cancelled')")
        finally:
            m.close()
        print("Native Connected apps passed", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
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
        "--cli",
        type=Path,
        help="Also exercise the sibling logiccut-mcp --studio launcher",
    )
    parser.add_argument("--out", type=Path, default=ROOT / "target/ui-verification")
    parser.add_argument(
        "--render",
        action="store_true",
        help="Render a one-second synthetic Blender object via MCP and verify placement in the open production",
    )
    parser.add_argument(
        "--actor",
        action="store_true",
        help="Render a synthetic 2D character locally and open a gesture revision without replacing the original",
    )
    parser.add_argument(
        "--library",
        action="store_true",
        help="Create isolated synthetic media and verify project-only movie placement with operator approval.",
    )
    parser.add_argument(
        "--cast",
        action="store_true",
        help="Draft a pair of independent actors and hierarchical props",
    )
    parser.add_argument(
        "--camera",
        action="store_true",
        help="Exercise approved timeline camera changes in local synthetic clips",
    )
    parser.add_argument(
        "--models",
        action="store_true",
        help="Exercise reviewed edits and reuse of an isolated synthetic 3D scan",
    )
    parser.add_argument(
        "--model-take",
        action="store_true",
        help="Include a granted synthetic mesh in the one-second actor render and check linked permission boundaries",
    )
    parser.add_argument(
        "--poses",
        action="store_true",
        help="Exercise reviewed pose tracks for actors, nested objects and explicitly shared models",
    )
    parser.add_argument(
        "--focused",
        action="store_true",
        help="Only exercise selected actor, cast, model, camera or library scenarios.",
    )
    args = parser.parse_args()
    if args.model_take:
        args.actor = True
    if args.poses:
        args.models = args.cast = True
    if args.camera:
        args.library = True
    if args.focused and (
        args.render or not (args.actor or args.library or args.cast or args.models)
    ):
        parser.error(
            "--focused needs an actor, cast, model, camera or library scenario and excludes --render"
        )
    if os.name != "nt" or not __debug__ or not args.exe.is_file():
        raise RuntimeError(
            "Use regular Windows Python and a current development build."
        )
    if args.cli and (
        not args.cli.is_file() or args.cli.resolve().parent != args.exe.resolve().parent
    ):
        raise ValueError("Use the logiccut-mcp from the same build.")
    run(
        args.exe.resolve(),
        args.out.resolve() / ("mcp-" + uuid.uuid4().hex),
        args.cli.resolve() if args.cli else None,
        args.render,
        args.actor,
        args.library,
        args.focused,
        args.cast,
        args.camera,
        args.models,
        args.poses,
        args.model_take,
    )
