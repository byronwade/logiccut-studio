"""Verify timed layer motion against the native graphics-only Studio fixture.

This records only locally generated shapes and typography. It never opens a
physical device, streams to a service, or touches an existing project.
"""

import argparse
import json
import os
import shutil
import subprocess
import uuid
from pathlib import Path

from verify_studio_mcp_ui import ROOT, desktop, wait_for


def recording_metrics(file):
    width, height = 240, 136
    frame = width * height * 3
    raw = subprocess.check_output(
        [
            "ffmpeg",
            "-nostdin",
            "-v",
            "error",
            "-threads",
            "2",
            "-i",
            str(file),
            "-an",
            "-vf",
            f"fps=24,scale={width}:{height}",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
            "-",
        ],
        timeout=45,
    )
    assert raw and len(raw) % frame == 0
    samples = []
    for start in range(0, len(raw), frame):
        f = raw[start : start + frame]
        xs = [
            j // 3 % width
            for j in range(0, frame, 3)
            if f[j] > 156 and f[j + 1] < 105 and f[j + 2] < 102 and f[j] > f[j + 1] + 80
        ]
        samples.append(round(sum(xs) / len(xs), 2) if len(xs) > 24 else None)
    visible = [x for x in samples if x is not None]
    print("Recorded x coordinates", samples, flush=True)
    assert (
        len(visible) > 18
        and min(visible) < width * 0.23
        and max(visible) > width * 0.74
    )
    assert len({round(x) for x in visible}) > 16
    middle = [x for x in visible if width * 0.18 < x < width * 0.78]
    # The last frames return to the *authored* pose at 19% of width.
    assert sum(1 for a, b in zip(middle, middle[1:]) if b > a + 1.4) > 12
    assert 0.13 * width < visible[-1] < 0.25 * width, visible[-4:]
    return {"frames": len(samples), "samples": samples, "uniqueX": len(set(visible))}


def run(exe, out):
    out.mkdir(parents=True)
    print("Layer motion", out, flush=True)
    with desktop(exe, out) as (p, _):

        def shot(name):
            p.mouse.move(21, 18)
            p.evaluate("layerMotion.drain()")
            p.wait_for_timeout(930)
            p.screenshot(path=out / (name + ".png"))
            layout = p.evaluate("""()=>{
             const a=$('motionTimeline'),b=a.querySelector('.motion-bar');
             const r=$('designSurface').getBoundingClientRect(),a1=a.getBoundingClientRect(),v=$('designViewport').getBoundingClientRect();
             return [Math.round(a1.width),Math.round(a1.height),Math.round(b.scrollWidth-b.clientWidth),
                     Math.round(v.bottom-a1.top),Math.round(r.height)];
            }""")
            print(name, layout, flush=True)
            assert (
                layout[0] > 200
                and layout[1] > 95
                and layout[2] <= 2
                and abs(layout[3]) <= 2
                and layout[4] > 40
            ), layout

        def click(name):
            p.get_by_role("button", name=name, exact=True).first.click()

        def drag(el, dx, dy, steps=8):
            r = el.bounding_box()
            assert r
            x, y = r["x"] + r["width"] / 2, r["y"] + r["height"] / 2
            p.mouse.move(x, y)
            p.mouse.down()
            p.mouse.move(x + dx, y + dy, steps=steps)
            p.mouse.up()
            p.evaluate("layerMotion.drain()")

        def keys():
            return p.evaluate("layerMotion.context(current().id).tracks[0].keys")

        for name in ("layer-motion.js", "layer-motion.css"):
            check = p.evaluate("async path=>(await fetch(path)).text()", name).replace(
                "\r\n", "\n"
            )
            assert check == (ROOT / "studio-ui" / name).read_text(encoding="utf-8-sig")

        p.evaluate("""async()=>{
         const [w,h]=roomTools.frame();
         await webGraphics.add('custom',current(),{width:1920,height:1080,markup:'<div class="stage"></div>',
           css:'.stage {width:100%;height:100%;background:radial-gradient(ellipse at 70% 43%,#406a8588,transparent 56%),linear-gradient(120deg,#171d29,#142129)}'}, {x:w*.5,y:h*.5},false);
         const title=await webGraphics.add('plain',current(),{width:1540,height:200,fontSize:110,
             weight:620,title:'Orbital studies',ink:'#ecf3fb',align:'left'}, {x:w*.5,y:h*.24},false);
         const orb=await webGraphics.add('shape',current(),{accent:'#fd311e',shape:'Ellipse',width:214,height:214}, {x:w*.19,y:h*.65},false);
         window.motionTest={title:title.id,orb:orb.id,sid:current().id,base:orb.transform};
         await sceneDesk.open(current().id,orb.id);
         await layerMotion.open(current(),orb);
        }""")
        wait_for(p, "!!$('motionTimeline')")
        p.get_by_label("Motion preset", exact=True).select_option("rise")
        wait_for(
            p,
            "layerMotion.status().active&&layerMotion.context(current().id).tracks[0]?.keys.length===2",
        )
        a, b = keys()
        assert a["y"] > b["y"] and b["frame"] > 0
        shot("preset")
        p.evaluate(
            "layerMotion.seek(Math.floor(layerMotion.context(current().id).fps/2))"
        )
        p.locator("#motionKey").click()
        assert len(keys()) == 3
        prev = keys()[1]
        drag(p.locator("#motionStage .motion-dot.current"), 28, -13)
        assert keys()[1]["x"] > prev["x"] + 10 and keys()[1]["y"] < prev["y"] - 5
        drag(p.locator("#motionStage [data-handle=se]"), 18, 16)
        assert keys()[1]["w"] > prev["w"] + 10 and keys()[1]["h"] > prev["h"] + 10
        drag(p.locator("#motionStage [data-handle=rot]"), 13, 4)
        assert abs(keys()[1]["rotation"]) > 1
        drag(p.locator("#motionTimeline .motion-key.here"), 25, 0)
        assert keys()[1]["frame"] > prev["frame"]
        click("Undo motion edit")
        assert keys()[1]["frame"] == prev["frame"]
        click("Redo motion edit")
        assert keys()[1]["frame"] > prev["frame"]
        p.locator("#motionDetails").click()
        p.get_by_label("Interpolation to next key", exact=True).select_option("linear")
        assert keys()[1]["ease"] == "linear"
        p.locator("#motionTimeline .motion-key.here").click(button="right")
        wait_for(p, "!$('contextPop').hidden")
        shot("pose-menu")
        p.keyboard.press("Escape")
        p.evaluate("""()=>{
          sceneDesk.choose(sceneDesk.scene().items.find(i=>i.id===motionTest.title),true);
        }""")
        p.get_by_label("Stagger layers in seconds", exact=True).fill("0.25")
        p.keyboard.press("Enter")
        p.get_by_label("Motion preset", exact=True).select_option("pop")
        wait_for(p, "layerMotion.context(current().id).tracks.length===2")
        assert p.evaluate("""()=>{
           const d=layerMotion.context(current().id);
           return Math.abs(d.tracks[1].keys.at(-1).frame-d.tracks[0].keys.at(-1).frame)===Math.round(d.fps*.25);
        }""")
        shot("stagger")
        p.evaluate("toggleTheme()")
        shot("light")
        p.evaluate("toggleTheme()")
        saved = p.evaluate("""async()=>{
          await layerMotion.stop();await projectDesk.flush();
          return {id:projectDesk.summary().id,motion:layerMotion.serialize()};
        }""")
        assert len(saved["motion"]["scenes"][0]["tracks"]) == 2
        p.evaluate("projectDesk.open(null,null,'Separate production')")
        assert p.evaluate(
            "layerMotion.serialize().scenes.length===0&&!$('motionTimeline')"
        )
        p.evaluate("id=>projectDesk.open(id)", saved["id"])

        def normalized(value):
            if isinstance(value, float):
                return round(value, 6)
            if isinstance(value, list):
                return [normalized(x) for x in value]
            if isinstance(value, dict):
                return {k: normalized(v) for k, v in value.items()}
            return value

        actual = p.evaluate("layerMotion.serialize()")
        assert normalized(actual) == normalized(saved["motion"]), (
            actual,
            saved["motion"],
        )
        print("Restored layer motion after project switch", flush=True)

        # Rehearse a new clear motion, no effects from the earlier exercise.
        reply = p.evaluate("""async()=>{
          layerMotion.restore(null);
          const orb=current().items.find(i=>i.source.settings?.shape==='Ellipse');
          if(!orb)throw Error('Missing synthetic layer');
          await sceneDesk.open(current().id,orb.id);motionTest.orb=orb.id;
          motionTest.base=structuredClone(orb.transform);
          const ctx={canvas:{scene:current().id},focus:studioActions.target(current(),orb)};
          const r=await layerMotion.prompt('Animate this layer across the frame over 2 seconds',ctx);
          await layerMotion.drain();return r;
        }""")
        assert "Cross frame" in reply["reply"]
        assert p.evaluate("layerMotion.status().active")
        p.locator("#motionPlay").click()
        wait_for(p, "layerMotion.status().playing")
        p.wait_for_timeout(185)
        p.locator("#motionPlay").click()
        wait_for(p, "!layerMotion.status().playing")
        assert p.evaluate("layerMotion.status().at>0")
        p.locator("#motionStop").click()
        wait_for(p, "!layerMotion.status().active")
        p.evaluate("layerMotion.seek(0)")
        p.evaluate("layerMotion.stop()")
        p.evaluate("tool('obs_start_recording')")
        try:
            wait_for(p, "!!state.studio.recording?.active")
            denial = p.evaluate("""async()=>{
             const s=layerMotion.status(),d=layerMotion.context(current().id);
             d.tracks=d.tracks.map(({id,source,keys,stretch})=>{
              const i=current().items.find(i=>i.id===id);
              return {id,source,keys,stretch,origin:sceneDesk.box(i).origin,expected:i.transform};
             });
             try{await api('layer_motion',{action:'play',session:s.session,sequence:{...d,scene:s.scene}});return 'unguarded';}
             catch(e){return String(e);}
            }""")
            assert "active" in denial.lower() and "output" in denial.lower(), denial
            p.locator("#motionPlay").click()
            p.locator("#motionApprove").wait_for()
            assert not p.evaluate("layerMotion.status().playing")
            shot("approve")
            p.locator("#motionApprove").click()
            wait_for(p, "layerMotion.status().playing")
            # Block JavaScript rendering while the OBS owner animates. The
            # recorded centroid must still travel through intermediate poses.
            p.evaluate(
                "()=>{const end=performance.now()+720;while(performance.now()<end){}}"
            )
            wait_for(p, "!layerMotion.status().playing&&!layerMotion.status().active")
            status = p.evaluate("api('layer_motion',{action:'status'})")
            assert (
                not status["issue"] and status["samples"] > 12 and status["writes"] > 12
            )
            assert status["output"] and status["frame"] == status["end"]
            print("Native playback", status, flush=True)
            p.wait_for_timeout(360)
        finally:
            stopped = p.evaluate("tool('obs_stop_recording')")
        assert not stopped["active"]
        assert p.evaluate("""async()=>{
          await fullRefresh();
          const i=current().items.find(i=>i.id===motionTest.orb);
          return JSON.stringify(i.transform)===JSON.stringify(motionTest.base);
        }""")
        p.evaluate("layerMotion.close()")
    clip = Path(stopped["config"]["output_path"]).resolve()
    assert clip.is_relative_to(out) and clip.stat().st_size > 1024
    report = recording_metrics(clip)
    report["status"] = status
    (out / "motion.json").write_text(json.dumps(report, indent=2), encoding="utf-8")
    print("Layer animation checks passed.", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--exe", type=Path, required=True)
    parser.add_argument("--out", type=Path, default=ROOT / "target/ui-verification")
    args = parser.parse_args()
    if (
        os.name != "nt"
        or not __debug__
        or not args.exe.is_file()
        or not shutil.which("ffmpeg")
    ):
        raise RuntimeError(
            "Use Windows Python, a current development build and FFmpeg."
        )
    run(args.exe.resolve(), args.out.resolve() / ("layer-motion-" + uuid.uuid4().hex))
