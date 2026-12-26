"""Verify scene lighting with three acknowledged test fixtures and a synthetic Program.
The app disables its private-network adapter during this graphics-only run.
"""

import argparse
import json
import time
import uuid
from pathlib import Path

from verify_studio_mcp_ui import ROOT, desktop, wait_for


def run(exe, out):
    out.mkdir(parents=True, exist_ok=False)
    print("Lighting", out, flush=True)
    with desktop(exe, out) as (p, _):
        for f in ("lighting.js", "lighting.css"):
            actual = p.evaluate("async path => (await fetch(path)).text()", f).replace(
                "\r\n", "\n"
            )
            assert actual == (ROOT / "studio-ui" / f).read_text(encoding="utf-8-sig"), f

        def status():
            return p.evaluate("native('studio_light',{action:'status'})")

        def wait(test, timeout=14):
            deadline = time.monotonic() + timeout
            while time.monotonic() < deadline:
                v = status()
                if test(v):
                    p.wait_for_timeout(110)
                    return v
                p.wait_for_timeout(80)
            raise TimeoutError(status())

        def click(label):
            p.get_by_role("button", name=label, exact=True).first.click()

        def shot(name):
            p.wait_for_timeout(220)
            result = p.evaluate("""()=>{
             const panel=$('utility'), rect=panel.getBoundingClientRect();
             const overflow=Array.from(panel.querySelectorAll('.lt-root,.lt-bus,.lt-actions,.lt-limits,.lt-line,.lt-top,.lt-summary,#panelContent'))
               .filter(n=>n.scrollWidth>n.clientWidth+3).map(n=>n.className||n.id);
             return {overflow, outside:rect.right>innerWidth+1||rect.left<0||rect.top<0||rect.bottom>innerHeight+1,
                onTitle:$('titlebar').scrollWidth<=$('titlebar').clientWidth+2};
            }""")
            print(name, result, flush=True)
            p.screenshot(path=out / (name + ".png"))
            assert result["overflow"] == [] and not result["outside"]
            assert result["onTitle"]

        def author():
            return p.evaluate("lightsDesk.context(current())")

        def scene_level():
            return author()["slots"]["key"]["level"]

        def arm():
            click("Connect lights")
            click("Use test panels")
            wait(lambda v: len(v["panels"]) == 3)
            shot("calibrate-small" if p.evaluate("innerWidth") < 1000 else "calibrate")
            click("Review selected lights")
            click("Arm selected")
            v = wait(lambda v: v["armed"])
            assert not v["physical"] and v["testOnly"] and not v["approved"]
            assert v["remaining"] <= 1800
            return v

        p.set_viewport_size({"width": 1440, "height": 930})
        assert status()["testOnly"] and not status()["panels"]
        p.evaluate("""async()=>{
          const [w,h]=roomTools.frame();
          await webGraphics.add('shape',current(),{shape:'Rectangle',width:w,height:h,accent:'#455063'}, {x:w*.5,y:h*.5},false);
          await fullRefresh();
          lightsDesk.open(current());
        }""")
        wait_for(
            p, "panels.current()==='lighting'&&!!document.querySelector('.lt-tile')"
        )
        shot("natural")
        assert scene_level() == 48
        check = "()=>{const c=document.querySelector('.lt-tile');return Array.from(c.getContext('2d').getImageData(c.width/2,c.height*.4,1,1).data)}"
        before = p.evaluate(check)
        click("Warm lighting")
        p.wait_for_timeout(120)
        assert author()["preset"] == "warm" and before != p.evaluate(check)
        click("Undo lighting change")
        assert scene_level() == 48
        p.get_by_label("Key brightness", exact=True).press("ArrowRight")
        assert scene_level() == 49
        click("Undo lighting change")
        assert scene_level() == 48
        assert p.evaluate("""()=>{
          try{lightsDesk.action({op:'draft',host:'untrusted',level:80},current());return false;}catch{return true;}
        }""")
        assert p.evaluate("""()=>{
          try{lightsDesk.action({op:'arm'},current());return false;}catch{return true;}
        }""")
        p.evaluate("lightsDesk.prompt('Set the key light to 45% at 5200 K')")
        assert scene_level() == 45 and author()["slots"]["key"]["kelvin"] == 5200
        assert not status()["panels"]
        saved = p.evaluate("lightsDesk.serialize()")
        assert len(saved["scenes"]) == 1
        p.evaluate(
            """data=>{lightsDesk.restore({...data,armed:true,host:'blocked',devices:[1]});lightsDesk.open(current());}""",
            saved,
        )
        assert saved == p.evaluate("lightsDesk.serialize()")
        assert not status()["panels"] and not status()["armed"]

        click("Read a region of Program locally")
        wait_for(p, "!!document.querySelector('.lt-sample')")
        shot("meter")
        p.locator(".lt-sample").click(position={"x": 147, "y": 80})
        p.locator(".lt-sample").press("ArrowRight")
        click("Use suggested key level in draft")
        assert 1 <= scene_level() - 45 <= 4
        click("Undo lighting change")
        assert scene_level() == 45 and not status()["armed"]

        first = arm()
        shot("test-rig")
        assert p.evaluate(
            "!!document.getElementById('lightingIndicator') && !$('lightingIndicator').hidden"
        )
        click("Preview lighting for three seconds")
        click("Start preview")
        wait(lambda v: v["busy"] and v["panels"]["key"]["current"]["level"] == 45)
        shot("preview")
        after = wait(lambda v: not v["busy"])
        assert after["panels"] == first["panels"] and not after["canRestore"], after
        click("Review Program lighting")
        shot("permission")
        click("Approve look")
        sid = p.evaluate("current().id")
        wait(lambda v: sid in v["approved"])
        assert status()["panels"] == first["panels"]
        click("Take approved lighting")
        click("Take lighting now")
        v = wait(lambda v: not v["busy"] and v["canRestore"])
        assert v["panels"]["key"]["current"]["level"] == 45
        click("Restore previous levels")
        wait(lambda v: not v["busy"] and v["panels"] == first["panels"])
        assert p.evaluate("""()=>{
           try{lightsDesk.action({op:'draft',level:16},current());return false;}catch{return true;}
        }""")

        p.evaluate("""async()=>{
           await tool('obs_create_scene',{name:'Rehearsal'});
           await switchScene('Rehearsal');
        }""")
        wait_for(p, "current()?.name==='Rehearsal'")
        p.wait_for_timeout(340)
        assert status()["panels"] == first["panels"]
        p.evaluate("switchScene('Stage')")
        wait_for(p, "current()?.name==='Stage'")
        wait(lambda v: not v["busy"] and v["panels"]["key"]["current"]["level"] == 45)
        p.evaluate("lightsDesk.open(current())")
        shot("program-match")

        click("Cool lighting")
        v = wait(lambda v: not v["approved"] and not v["busy"])
        assert v["armed"] and v["panels"]["key"]["current"]["level"] == 45
        click("Preview lighting for three seconds")
        click("Start preview")
        wait(lambda v: v["busy"])
        click("Hold all scene lighting")
        v = wait(lambda v: v["held"] and not v["busy"])
        p.wait_for_timeout(580)
        assert status()["panels"] == v["panels"]
        shot("held")
        click("Resume checked lights")
        wait(lambda v: not v["held"])
        p.locator(".lt-sim summary").click()
        click("Simulate Manual")
        wait(lambda v: "Simulated fault" in v["detail"])
        click("Preview lighting for three seconds")
        click("Start preview")
        v = wait(lambda v: v["held"] and not v["busy"])
        assert "Manual change" in v["detail"] and not v["approved"], v
        shot("override")
        click("Disarm lighting")
        wait(lambda v: not v["armed"] and not v["panels"])
        assert not p.evaluate("!$('lightingIndicator').hidden")
        p.evaluate("panels.hide(false)")
        p.set_viewport_size({"width": 910, "height": 672})
        p.evaluate(
            "document.documentElement.dataset.theme='light'; lightsDesk.open(current())"
        )
        shot("compact-light")
        p.evaluate("document.documentElement.dataset.theme='dark'")
        arm()
        old = p.evaluate(
            """async()=>{
             await projectDesk.flush();
             return {id:projectDesk.summary().id,settings:lightsDesk.serialize()};
            }"""
        )
        p.evaluate("projectDesk.open(null,null,'Separate set')")
        assert p.evaluate("lightsDesk.serialize().scenes.length===0")
        v = status()
        assert not v["armed"] and not v["approved"] and not v["panels"]
        p.evaluate("id=>projectDesk.open(id)", old["id"])
        assert p.evaluate("lightsDesk.serialize()") == old["settings"]
        assert not status()["armed"]
        text = json.dumps(p.evaluate("lightsDesk.serialize()"))
        assert all(
            field not in text
            for field in [
                "host",
                "approved",
                "physical",
                "devices",
                "armed",
                "serial",
                "panels",
                "limits",
            ]
        )
        print(
            "Scene lighting rehearsal, private meter, cue review, hold and restore passed.",
            flush=True,
        )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    options = parser.parse_args()
    if not options.exe.is_file():
        parser.error("Choose the desktop development build.")
    run(options.exe.resolve(), options.out.resolve() / ("lighting-" + uuid.uuid4().hex))
