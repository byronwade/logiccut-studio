"""Capture synthetic OBS colors in a fresh native Studio, then verify their pixels.

Run serially with the installed development OBS runtime. The development exe
and separate artifact directory are required. This never opens a real device.
"""

from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import uuid

ROOT = Path(os.environ.get("LOGICCUT_TEST_REPO", Path.cwd())).resolve()
if not (ROOT / "scripts/verify_studio_mcp_ui.py").is_file():
    ROOT = Path(__file__).resolve().parents[1]


def local_tool(name):
    exe = os.environ.get(f"LOGICCUT_TEST_{name.upper()}") or shutil.which(name)
    if not exe or not Path(exe).is_file():
        raise RuntimeError(
            f"Set LOGICCUT_TEST_{name.upper()} to a local {name} executable"
        )
    return str(Path(exe).resolve(strict=True))


def process(cmd):
    result = subprocess.run(
        cmd,
        capture_output=True,
        timeout=30,
        check=True,
        creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
    )
    assert not result.stderr, result.stderr.decode(errors="replace")
    return result.stdout


def probe(clip, root, audio, ffprobe, ffmpeg, dominant=None):
    path = Path(clip["path"]).resolve(strict=True)
    assert path.is_relative_to(root) and path.stat().st_size > 0, path
    info = json.loads(
        process(
            [
                ffprobe,
                "-v",
                "error",
                "-protocol_whitelist",
                "file",
                "-count_frames",
                "-show_entries",
                "format=duration:stream=codec_type,codec_name,width,height,nb_read_frames",
                "-of",
                "json",
                str(path),
            ]
        )
    )
    video = [s for s in info["streams"] if s["codec_type"] == "video"]
    assert len(video) == 1 and int(video[0]["nb_read_frames"]) >= 12, info
    assert sum(s["codec_type"] == "audio" for s in info["streams"]) == audio, info
    assert float(info["format"]["duration"]) + 0.12 >= clip["duration"], (
        info,
        clip["duration"],
    )
    if dominant is not None:
        assert video[0]["codec_name"] == "h264", video
        assert [video[0]["width"], video[0]["height"]] == [
            clip["width"],
            clip["height"],
        ]
        pixel = process(
            [
                ffmpeg,
                "-nostdin",
                "-v",
                "error",
                "-protocol_whitelist",
                "file",
                "-i",
                str(path),
                "-an",
                "-vf",
                "scale=1:1,format=rgb24",
                "-frames:v",
                "1",
                "-f",
                "rawvideo",
                "-",
            ]
        )
        assert (
            len(pixel) == 3
            and pixel[dominant]
            >= max(x for i, x in enumerate(pixel) if i != dominant) + 60
        ), list(pixel)
        info["pixel"] = list(pixel)
    return info


SETUP = """async()=>{
    const scene=current().id;
    const add=(name,color,width,height)=>tool('obs_add_source',{scene_id:scene,name,kind:'color',settings:{color,width,height}});
    const plate=await add('Night background',0xffdd3010,1600,900);
    const feed=await add('Second angle',0xff2040e0,320,180);
    await tool('obs_set_scene_item_state',{scene,source:plate.id,state:{crop:{left:16,right:0,top:0,bottom:0}}});
    const overlay=await webGraphics.add('shape',current(),{shape:'Rectangle',title:'',radius:0},{x:460,y:410},false);
    await tool('obs_set_scene_item_state',{scene,source:feed.id,state:{visible:false}});
    await fullRefresh();
    const item=current().items.find(i=>i.id===overlay.id);
    return {plate:plate.source.id,feed:feed.source.id,item:feed.id,graphic:item.source.id};
}"""


def capture(p, wait_for, out, editor):
    p.set_default_timeout(12_000)
    for file in ["isolated.js", "isolated.css", "live.js"]:
        actual = p.evaluate("async path=>(await fetch(path)).text()", file)
        assert actual.replace("\r\n", "\n") == (ROOT / "studio-ui" / file).read_text(
            encoding="utf-8-sig"
        ), file
    assert p.evaluate(
        "state.preview.connected_cameras.length===0 && !state.studio.recording?.active"
    )
    assert p.evaluate(
        "async()=>{try{await native('studio_isolated',{action:'session',args:{id:'../../other'}});return false;}catch{return true;}}"
    )
    assert (
        p.evaluate(
            "id=>native('studio_isolated',{action:'session',args:{id}})",
            str(uuid.uuid4()),
        )
        is None
    )
    ids = p.evaluate(SETUP)
    p.evaluate("showRoom('live',false)")
    assert len(set(ids.values())) >= 3, ids
    panel = p.locator("#utility[data-panel=isolated]")
    clean = p.get_by_label("Clean background", exact=True)
    angle = p.get_by_label("Save Second angle separately", exact=True)
    grant = p.get_by_label("Allow off-program recording of Second angle", exact=True)
    overlay = panel.locator(f'.iso-row input[value="{ids["graphic"]}"]')
    start = panel.locator(".iso-setup .commit")

    def shot(name):
        assert panel.evaluate(
            "el=>el.scrollWidth<=el.clientWidth+1 && el.querySelector('#panelContent').scrollWidth<=el.querySelector('#panelContent').clientWidth+1"
        ), name
        p.screenshot(path=out / f"{name}.png")

    def open_setup():
        p.locator("#liveMore").click()
        p.get_by_role("button", name="Separate feeds", exact=True).click()
        panel.wait_for(state="visible")
        assert clean.input_value() == "" and panel.locator("input:checked").count() == 0
        assert start.is_disabled()

    open_setup()
    shot("01-setup")
    angle.check()
    assert start.is_disabled() and not grant.is_checked()
    # The browser's synthetic click is rejected by the operator-only gate.
    grant.evaluate("el=>el.click()")
    assert start.is_disabled() and not grant.is_checked()
    grant.check()
    assert start.is_enabled()
    panel.get_by_label("Cancel separate recording").click()
    open_setup()
    clean.select_option(value=ids["plate"])
    size = p.get_by_label("Maximum feed size", exact=True)
    assert size.input_value() == "1280"
    size.select_option(value="960")
    assert "960 × 540" in panel.locator(".iso-clean .iso-name small").inner_text()
    assert panel.locator(f'.iso-row input[value="{ids["plate"]}"]').is_disabled()
    angle.check()
    overlay.check()
    assert start.is_disabled()
    shot("02-review")
    grant.check()
    assert start.is_disabled()
    full = p.get_by_label("Allow full-source recording of Night background", exact=True)
    assert not full.is_checked()
    full.check()
    assert start.is_enabled()
    start.evaluate("el=>el.click()")
    assert p.evaluate("!state.studio.recording?.active")
    start.click()
    wait_for(
        p,
        "!!state.studio.recording?.active || !!document.querySelector('.iso-warning:not([hidden])')",
    )
    assert p.evaluate("state.studio.recording?.active"), panel.inner_text()
    wait_for(
        p,
        "state.preview.isolation?.recording===2 || !!state.preview.isolation?.missing || !!state.preview.isolation?.issue",
    )
    info = p.evaluate("state.preview.isolation")
    assert info["recording"] == 2 and not info["missing"] and not info["issue"], info
    assert p.locator("#isoIndicator").is_visible()
    shot("03-capturing")
    p.wait_for_timeout(500)
    p.evaluate(
        """async id=>{
      const s=current();
      await tool('obs_set_scene_item_state',{scene:s.id,source:id,state:{visible:true}});
      const item=current().items.find(row=>row.id===id);
      const transform={...item.transform,pos:[64,102],crop:{...item.transform.crop,left:8}};
      await tool('obs_set_transform',{item_id:id,transform});
      await api('recording_marker',{label:'Reveal'});
    }""",
        ids["item"],
    )
    p.wait_for_timeout(1100)
    # A stale panel must never end a feed in a newer take.
    invalid_stop = """async args=>{
      try{await native("studio_isolated",{action:"stop_feed",args});return false;}
      catch{return true;}
    }"""
    for wrong in [
        {"id": str(uuid.uuid4()), "number": 1},
        {"id": info["id"], "number": 7},
    ]:
        assert p.evaluate(invalid_stop, wrong)
    stop = panel.get_by_role(
        "button", name="Stop separate feed Second angle", exact=True
    )
    stop.evaluate("el=>el.click()")
    assert p.evaluate(
        "async()=> (await native('studio_isolated',{action:'status'})).recording===2"
    )
    stop.click()
    wait_for(
        p,
        "state.preview.isolation?.feeds.some(v=>v.name==='Second angle'&&v.state==='stopped') || !!state.preview.isolation?.missing",
    )
    cut = p.evaluate("state.preview.isolation")
    assert cut["recording"] == 1 and cut["active"] and not cut["missing"], cut
    assert p.evaluate("state.studio.recording.active")
    assert p.evaluate(invalid_stop, {"id": info["id"], "number": 2})
    shot("04-feed-stopped")
    p.wait_for_timeout(950)
    panel.locator(".iso-review .commit").click()
    wait_for(p, "!state.studio.recording?.active && !togglingRecord")
    recording = p.evaluate("state.studio.recording")
    assert not recording.get("error") and not recording.get("finalize_pending"), (
        recording
    )
    shot("05-finished")
    path = Path(recording["config"]["output_path"])
    assert path.stem == info["id"]
    doc = p.evaluate("path=>isolatedDesk.session({path})", str(path))
    assert doc and doc["format"] == "logiccut.isolated/1" and doc["id"] == info["id"]
    assert (
        p.evaluate("path=>isolatedDesk.session({path})", str(out / "takes" / path.name))
        is None
    )
    assert doc["clean"]["sourceId"] == ids["plate"]
    assert [doc["clean"]["width"], doc["clean"]["height"]] == [960, 540]
    assert doc["program"]["audioTracks"] == recording["config"]["audio_tracks"]
    assert any(m["name"] == "Reveal" for m in doc["markers"]), doc["markers"]
    picture = next(row for row in doc["layers"] if row.get("sourceId") == ids["feed"])
    solid = next(row for row in doc["layers"] if row.get("sourceId") == ids["graphic"])
    assert any(x["kind"] == "solid" for x in solid["clips"]), solid
    assert all(x["mute"] for x in picture["clips"])
    assert picture["start"] + picture["duration"] < doc["duration"] - 0.4
    assert any(
        o["name"] == "Second angle" and "operator" in o["reason"]
        for o in doc["omissions"]
    )
    assert (
        doc["clean"]["start"] + doc["clean"]["duration"]
        > picture["start"] + picture["duration"] + 0.4
    )
    assert any(not x["visible"] for x in picture["clips"])
    assert any(x["visible"] and x["crop"]["left"] == 8 for x in picture["clips"]), (
        picture
    )
    for row in [doc["clean"], picture]:
        assert row["mute"] and row["audioTracks"] == doc["program"]["audioTracks"][:1]
        delta = (int(row["firstNs"]) - int(doc["program"]["firstNs"])) / 1e9
        assert abs(row["start"] - row["in"] - delta) < 1e-6
    assert len({doc["program"]["path"], doc["clean"]["path"], picture["path"]}) == 3
    receipt = (out / "recordings" / "isolated" / doc["id"] / "capture.json").read_text(
        encoding="utf-8"
    )
    for banned in [
        "video_device_id",
        "device_id",
        "password",
        "stream_key",
        "https://",
        '"path":',
        r"\\?\\",
    ]:
        assert banned not in receipt, banned
    if editor:
        assert p.evaluate("typeof editorDesk.importIsolated==='function'")
        await_edit = """async path=>{await editorDesk.editTake({path});return editorDesk.context();}"""
        opened = p.evaluate(await_edit, str(path))
        assert opened["clipCount"] >= 3, opened
        p.screenshot(path=out / "06-edit.png")
    assert p.evaluate("!state.preview.connected_cameras.length && !state.streaming")
    return doc, picture


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument(
        "--editor",
        action="store_true",
        help="Also verify the installed isolated editor importer",
    )
    args = parser.parse_args()
    sys.dont_write_bytecode = True
    sys.path.insert(0, str(ROOT / "scripts"))
    from verify_studio_mcp_ui import desktop, wait_for

    exe = args.exe.resolve(strict=True)
    ffprobe = local_tool("ffprobe")
    ffmpeg = local_tool("ffmpeg")
    out = (args.out / ("iso-" + uuid.uuid4().hex)).resolve()
    out.mkdir(parents=True, exist_ok=False)
    print("Separate feeds", out, flush=True)
    with desktop(exe, out) as (page, _):
        doc, picture = capture(page, wait_for, out, args.editor)
    recordings = out / "recordings"
    proof = {
        "capture": doc["id"],
        "format": doc["format"],
        "duration": doc["duration"],
        "program": probe(
            doc["program"],
            recordings,
            len(doc["program"]["audioTracks"]),
            ffprobe,
            ffmpeg,
        ),
        "backdrop": probe(doc["clean"], recordings, 1, ffprobe, ffmpeg, 2),
        "angle": probe(picture, recordings, 1, ffprobe, ffmpeg, 0),
        "omissions": doc["omissions"],
        "markers": doc["markers"],
        "editor": args.editor,
    }
    (out / "verified.json").write_text(json.dumps(proof, indent=2), encoding="utf-8")
    print(json.dumps(proof, indent=2), flush=True)


if __name__ == "__main__":
    main()
