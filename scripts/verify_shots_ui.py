"""Graphics-only Windows workbench tests. No device, network, or user project.
Use a local Blender 5 installation and FFmpeg. --render creates a 1-second
alpha shot, auto-links it, replaces it with an editable revision, then cancels
a third job without touching the current source. --character runs the real
Blender model workflow with a new Mica rig generated inside the test profile.
--geometry imports a synthetic color scan and renders a two-character scene.
"""

import argparse
import json
import os
from pathlib import Path
import subprocess
import time
import uuid

from verify_studio_mcp_ui import ROOT, desktop


def character_workflow(p, out, wait, call, shot):
    """The ordinary picker can return only the generated in-process test rig."""

    def click(label):
        p.get_by_role("button", name=label, exact=True).first.click(timeout=120_000)

    def source_snapshot():
        return p.evaluate(
            """current().items.map(i=>[i.id,i.source.id,i.source.settings?.local_file||null])"""
        )

    # A path or a forged ticket must fail before launching or inspecting a file.
    denied = p.evaluate("""async ()=>{
        const bad=[
            ['pick',{file:'unapproved.blend'}],
            ['probe',{trusted:true,path:'unapproved.blend'}],
            ['probe',{trusted:true,ticket:'not-a-picker-ticket'}],
            ['probe',{trusted:false}]
        ];
        for(const [action,args] of bad){
            try{await native('studio_shot',{action,args});return false;}catch{}
        }
        return true;
    }""")
    assert denied, "The character test accepted a file outside the test fixture."
    old = source_snapshot()
    click("Open a trusted Blender model")
    p.locator(".rig-setup").wait_for(timeout=120_000)
    assert "Mica" in p.locator(".rig-setup").text_content()
    shot("character-trust")
    click("Inspect trusted skeleton")
    p.locator(".rig-bones").wait_for(timeout=120_000)
    slot = lambda key: p.locator('.rig-bones [data-slot="' + key + '"] select')
    assert slot("root").input_value() == "mixamorig:Hips"
    assert slot("upper.L").input_value() == "mixamorig:LeftArm"
    assert slot("thigh.R").input_value() == "mixamorig:RightUpLeg"
    shot("character-bones")
    click("Use this skeleton for animation")
    prompt = "Walk in from the left while waving, then bow"
    field = p.get_by_role("textbox", name="Direct this character", exact=True)
    field.fill(prompt)
    field.press("Enter")
    wait("!!document.querySelector('#motionDesk .motion-gesture')", 25)
    wait(
        "Array.from(document.querySelectorAll('#motionDesk .motion-block')).some(el=>/bow/i.test(el.getAttribute('aria-label')||el.textContent))"
    )
    shot("character-motion")
    click("Render")
    click("Render character")
    wait("!!shotDesk.summary().running", 25)
    key = p.evaluate("shotDesk.summary().running")
    print("Rendering test character", key, flush=True)
    deadline = time.monotonic() + 300
    while time.monotonic() < deadline:
        result = call("status", id=key)
        if result["state"] != "running":
            break
        p.wait_for_timeout(350)
    assert result["state"] == "ready", result
    wait("!shotDesk.summary().running", 25)
    assert result["artist"] and result["editable"]
    assert result["retarget"]["armature"] == "Mica"
    assert result["retarget"]["preset"] == "humanoid"
    assert result["retarget"]["framing"] == "studio"
    assert result["info"]["cacheable"] is False
    assert any(
        c["action"] == "walk" and c.get("gesture", {}).get("action") == "wave"
        for c in result["recipe"]["sequence"]
    )
    assert any(c["action"] == "bow" for c in result["recipe"]["sequence"])
    assert source_snapshot() == old, (
        "Directing a character must stop at review by default."
    )
    movie = Path(result["file"])
    assert movie.is_file() and movie.is_relative_to(out)
    assert (movie.parent / "shot.blend").stat().st_size > 1024
    fixtures = list((out / "character-fixtures").glob("*/source/shot.blend"))
    assert len(fixtures) == 1
    assert fixtures[0].read_bytes() == (movie.parent / "artist.blend").read_bytes()
    probe = json.loads(
        subprocess.check_output(
            [
                "ffprobe",
                "-v",
                "error",
                "-count_frames",
                "-select_streams",
                "v:0",
                "-show_streams",
                "-of",
                "json",
                str(movie),
            ]
        )
    )["streams"][0]
    assert (
        int(probe["nb_read_frames"])
        == result["recipe"]["fps"] * result["recipe"]["seconds"]
    )
    assert [probe["width"], probe["height"]] == result["info"]["dimensions"]
    shot("character-review")
    again = call("probe", trusted=True, prior=key, original=True)
    assert len(again["rigs"]) == 1 and again["rigs"][0]["compatible"]
    assert again["rigs"][0]["armature"] == "Mica"
    assert again["rigs"][0]["bones"] == result["retarget"]["bones"]
    assert not list((out / "character-probes").glob("*/artist.blend"))
    print(
        "Verified local picker isolation, probe, gesture transfer, original and editable copy, movie, and review",
        flush=True,
    )


def check(exe, out, render, character=False, geometry=False):
    out.mkdir(parents=True)
    if character:
        os.environ["LOGICCUT_VERIFY_CHARACTER"] = "1"
        (out / ".verify-character").write_bytes(b"logiccut/character-check/1")
    print("Animation test", out, flush=True)
    with desktop(exe, out) as (p, _):

        def wait(expr, seconds=15):
            deadline = time.monotonic() + seconds
            while time.monotonic() < deadline:
                if p.evaluate(expr):
                    return
                p.wait_for_timeout(100)
            raise TimeoutError(
                expr,
                p.locator("#toast").text_content(),
                p.evaluate("document.querySelector('.shot-status')?.textContent"),
            )

        def shot(name):
            p.mouse.move(4, 4)
            p.wait_for_timeout(200)
            p.screenshot(path=out / (name + ".png"))

        def call(action, **args):
            return p.evaluate(
                """({action,args})=>native('studio_shot',{action,args})""",
                {"action": action, "args": args},
            )

        def click(name):
            p.locator("#motionDesk").get_by_role(
                "button", name=name, exact=True
            ).first.click()

        def scrub(frame):
            p.locator("#motionDesk input.shot-time").evaluate(
                """(el,t)=>{
                el.value=t; el.dispatchEvent(new Event('input'));el.dispatchEvent(new Event('change'));
            }""",
                frame,
            )

        def in_animation():
            wait(
                "state.room==='edit' && animationDesk.active() && document.documentElement.classList.contains('animation-mode') && !!document.querySelector('#animationWorkspace #motionDesk')"
            )
            assert p.evaluate("""()=>{
                const r=document.getElementById('motionDesk').getBoundingClientRect();
                return r.width>300&&r.height>200&&r.x>=-1&&r.y>=-1&&r.right<=innerWidth+1&&r.bottom<=innerHeight+1;
            }"""), "Animation must fit in the Edit workspace."

        def back_to_scene():
            p.evaluate("async ()=>await animationDesk.back()")
            wait(
                "state.room==='design' && !animationDesk.active() && !document.documentElement.classList.contains('animation-mode')"
            )

        for name in ["shot-desk.js", "shot-desk.css", "animation-workspace.js"]:
            actual = p.evaluate("async path=>(await fetch(path)).text()", name).replace(
                "\r\n", "\n"
            )
            assert actual == (ROOT / "studio-ui" / name).read_text(encoding="utf-8-sig")
        capabilities = call("capabilities")
        assert capabilities["installed"] and capabilities["ffmpeg"], capabilities
        init = {
            "name": "Lantern",
            "subject": "rig3d",
            "width": 640,
            "seconds": 1,
            "fps": 12,
            "sequence": [
                {"id": "one", "action": "wave", "cycles": 1, "start": 1, "end": 6},
                {"id": "two", "action": "jump", "start": 7, "end": 12},
            ],
        }
        recipe = call("validate", recipe=init)["recipe"]
        frames = call("poses", recipe=recipe)
        assert len(frames) == 12 and all(len(row) == 37 for row in frames)
        assert frames[2] != frames[0] and frames[8][2] > 1000
        if geometry:
            from verify_shots_geometry import imported_cast

            recipe = imported_cast(out, call)
        p.evaluate("async ()=>await sceneDesk.open(current().id)")
        p.evaluate("async draft=>shotDesk.open(current(),null,{draft})", recipe)
        in_animation()
        if character:
            character_workflow(p, out, wait, call, shot)
            back_to_scene()
            return
        if geometry:
            scrub(5)
            shot("geometry-cast")
        else:
            shot("draft")
            click("Animation motion")
            scrub(3)
            shot("wave")
            scrub(9)
            shot("jump")
            click("Animation camera")
            shot("lighting")
            click("Animation design")
            click("Animation library")
            shot("library")
            click("Back to animation")
        if not render and not geometry:
            back_to_scene()
            print("Workbench verified", flush=True)
            return

        def poll(k, deadline=240):
            start = time.monotonic()
            while time.monotonic() - start < deadline:
                job = call("status", id=k)
                if job["state"] != "running":
                    print("Renderer", k, job["state"], job.get("info"), flush=True)
                    return job
                p.wait_for_timeout(220)
            raise TimeoutError("Blender render did not finish.", k)

        def model():
            return p.evaluate("current().items.find(i=>i.source.settings?.local_file)")

        click("Render & add")
        wait("!!shotDesk.summary().running")
        key = p.evaluate("shotDesk.summary().running")
        shot("render")
        first = poll(key)
        assert first["state"] == "ready", first
        assert first["info"]["bones"] >= 16 and first["info"]["poses"] >= 10
        movie = Path(first["file"])
        assert movie.is_file() and movie.is_relative_to(out)
        assert (movie.parent / "shot.blend").stat().st_size > 1024
        info = json.loads(
            subprocess.check_output(
                [
                    "ffprobe",
                    "-v",
                    "error",
                    "-count_frames",
                    "-show_streams",
                    "-of",
                    "json",
                    str(movie),
                ]
            )
        )["streams"][0]
        assert info["codec_name"] == "prores" and info["pix_fmt"].startswith("yuva")
        assert [info["width"], info["height"], int(info["nb_read_frames"])] == [
            640,
            360,
            12,
        ]
        wait("!!current().items.find(i=>i.source.settings?.local_file)")
        wait("!shotDesk.summary().running")
        original = model()
        assert Path(original["source"]["settings"]["local_file"]) == movie
        shot("added")
        back_to_scene()
        assert model()["id"] == original["id"]
        shot("scene-placement")
        if geometry:
            assert first["info"]["actors"] == 2 and first["info"]["bones"] >= 32
            assert first["info"]["imports"] == 1 and first["info"]["shapes"] >= 12
            crystal = next(
                o for o in first["recipe"]["objects"] if o.get("id") == "crystal"
            )
            assert (
                crystal["asset"] == recipe["objects"][2]["asset"]
                and crystal["parent"] == "deck"
            )
            file = movie.parent / ("asset-" + crystal["asset"] + ".lcm")
            assert file.is_file() and file.stat().st_size == 16 + 36 * 6 + 12 * 8
            assert call("model", id=crystal["asset"])["vertices"] == 6
            print(
                "Verified RGB scan import, actor poses, render, linked layer, and model lookup",
                flush=True,
            )
            return
        p.evaluate(
            """async draft=>{
            const item=current().items.find(i=>i.source.settings?.local_file);
            await shotDesk.open(current(),item,{draft});
        }""",
            {
                **recipe,
                "sequence": [
                    recipe["sequence"][0],
                    {**recipe["sequence"][1], "action": "clap"},
                ],
            },
        )
        in_animation()
        click("Render & update")
        wait("!!shotDesk.summary().running")
        second = poll(p.evaluate("shotDesk.summary().running"))
        assert second["state"] == "ready", second
        assert second["parent"] == key
        assert Path(second["file"]) != movie and movie.is_file()
        wait("!shotDesk.summary().running")
        wait(
            """!!current().items.find(i=>i.source.settings?.local_file?.includes('"""
            + second["id"]
            + "'))"
        )
        new = model()
        assert (
            original["id"] == new["id"]
            and original["source"]["id"] == new["source"]["id"]
        )
        assert original["transform"] == new["transform"], (
            "The layer moved during the refresh."
        )
        click("Compare this frame with the previous version")
        wait("!!document.querySelector('.shot-comparison')")
        shot("versions")
        canceled = call("render", recipe=recipe)
        assert call("cancel", id=canceled["id"])
        assert poll(canceled["id"])["state"] == "canceled"
        assert model() == new
        back_to_scene()
        assert model()["id"] == new["id"]
        shot("scene-revision")
        print(
            "Verified animation, alpha, revision, comparison and cancellation",
            flush=True,
        )


if __name__ == "__main__":
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument(
        "--exe",
        type=Path,
        default=Path(
            os.environ.get(
                "LOGICCUT_VERIFY_EXE", ROOT / "target/debug/logiccut-studio.exe"
            )
        ),
    )
    ap.add_argument("--out", type=Path, default=ROOT / "target/ui-verification")
    mode = ap.add_mutually_exclusive_group()
    mode.add_argument("--render", action="store_true")
    mode.add_argument("--character", action="store_true")
    mode.add_argument("--geometry", action="store_true")
    args = ap.parse_args()
    if os.name != "nt" or not args.exe.is_file() or not __debug__:
        raise RuntimeError(
            "Use normal Python on Windows with a development build of Studio."
        )
    check(
        args.exe.resolve(),
        args.out.resolve() / ("shots-" + uuid.uuid4().hex),
        args.render,
        args.character,
        args.geometry,
    )
