"""Exercise clip playback and the docked chat in Windows WebView2 with synthetic media.

Set LOGICCUT_VERIFY_EXE to select a build and LOGICCUT_ARTIFACT_DIR for reports.
Requires ffmpeg, Python Playwright and the WebView2 runtime. Uses an isolated profile,
a mock studio and generated recordings. Does not open a physical capture device.
"""
import hashlib
import json
import os
from pathlib import Path
import socket
import subprocess
import time
import urllib.request
import uuid

from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parents[1]
EXE = Path(os.environ.get("LOGICCUT_VERIFY_EXE", ROOT / "target/release/logiccut-studio.exe")).resolve()
ARTIFACTS = Path(os.environ.get("LOGICCUT_ARTIFACT_DIR", ROOT / "target")).resolve()


def make_video(path, size, sar):
    subprocess.run([
        "ffmpeg", "-nostdin", "-hide_banner", "-loglevel", "error", "-n",
        "-f", "lavfi", "-i", f"testsrc2=size={size}:duration=3:rate=24",
        "-f", "lavfi", "-i", "anullsrc=channel_layout=stereo:sample_rate=48000",
        "-vf", f"setsar={sar}:max=1000", "-c:v", "libx264", "-threads", "2",
        "-preset", "veryfast", "-pix_fmt", "yuv420p", "-c:a", "aac",
        "-t", "3", "-movflags", "+faststart", str(path),
    ], timeout=30, check=True, creationflags=subprocess.CREATE_NO_WINDOW)


def until(predicate, label, seconds=12):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        result = predicate()
        if result:
            return result
        time.sleep(0.08)
    raise AssertionError("Timed out waiting for " + label)


def inspect_player(page, clips, unselected, report):
    page.set_default_timeout(8000)
    page.on("pageerror", lambda error: report["errors"].append(str(error)))
    until(lambda: page.evaluate("!!window.studio?.state?.studio"), "studio startup", 40)
    assert page.evaluate("studio.state.studio.obs_mode !== 'native'")
    page.evaluate("studio.showRoom('edit')")
    assert page.locator("#chooseRecording").is_visible()
    field = page.locator("#logiccutFile")
    # Typing an external path should never grant preview access.
    field.fill(str(unselected))
    field.press("Tab")
    until(lambda: "folder button" in page.locator("#clipHint").inner_text(), "choose-file hint")
    assert not page.locator("#clipPlayer").get_attribute("src")
    viewport = page.context.new_cdp_session(page)
    for file, display_ratio in clips:
        page.evaluate("studio.showRoom('deliver')")
        page.get_by_role("button", name="Select recording " + file.name, exact=True).click()
        page.evaluate("studio.showRoom('edit')")
        player = page.locator("#clipPlayer")
        until(lambda: player.evaluate("el=>el.readyState>=2"), "first decoded frame")
        assert player.evaluate("el=>el.paused&&el.muted&&el.currentTime===0")
        page.locator("#clipPlay").click()
        until(lambda: player.evaluate("el=>!el.paused&&el.currentTime>0"), "playback")
        page.locator("#clipPlay").click()
        assert player.evaluate("el=>el.paused")
        page.locator("#clipSeek").evaluate("e=>{e.value=1.5;e.dispatchEvent(new Event('input'))}")
        until(lambda: player.evaluate("el=>!el.seeking&&Math.abs(el.currentTime-1.5)<.05"), "seek")
        page.evaluate("studio.state.settings.appearance.guides='both';updateGuides()")
        for width, height in [(1024, 680), (1440, 900)]:
            viewport.send("Emulation.setDeviceMetricsOverride", {
                "width": width, "height": height, "deviceScaleFactor": 1, "mobile": False,
            })
            for placement in ("dock", "float", "off"):
                page.evaluate("""mode=>{
                    Object.assign(studio.state.settings.appearance,{chatMode:mode,chatAnchor:'auto'});
                    studio.toggleAI(mode!=='off');
                }""", placement)
                # The column transition can take longer on a busy PC. The final
                # shape is still checked below.
                still = []
                def settled():
                    still.append(page.locator("#videoWell").bounding_box())
                    page.wait_for_timeout(100)
                    return len(still) > 5 and all(box == still[-1] for box in still[-4:])
                until(settled, "layout")
                frame = page.locator("#videoWell").bounding_box()
                guides = page.locator("#guideLines").bounding_box()
                assert abs(frame["width"] / frame["height"] - display_ratio) < .001
                assert all(abs(guides[key] - value) < 1 for key, value in frame.items())
                # "float" can still be in an older settings file. The chat stays beside the picture.
                if placement != "off":
                    chat = page.locator("#aiPanel").bounding_box()
                    play = page.locator("#clipPlay").bounding_box()
                    assert chat["x"] >= frame["x"] + frame["width"], (chat, frame)
                    assert chat["x"] >= play["x"] + play["width"], (chat, play)
                    assert page.locator("#aiPanel.floating").count() == 0
                report["layouts"].append(dict(file=file.name, width=width, height=height,
                                              chat=placement, frame=frame))
        page.evaluate("studio.showRoom('inputs')")
        assert player.evaluate("el=>el.paused&&!el.hasAttribute('src')")
    viewport.send("Emulation.clearDeviceMetricsOverride")
    assert page.evaluate("Object.keys(studio.state.jobData).length===0")
    assert not report["errors"], report["errors"]


def main():
    run = ARTIFACTS / "preview-ui" / uuid.uuid4().hex
    recordings = run / "recordings"
    recordings.mkdir(parents=True)
    clips = []
    for name, size, sar, ratio in [
        ("Landscape test", "640x360", "1", 16 / 9),
        ("Portrait test", "360x640", "1", 9 / 16),
        ("Non-square pixels", "360x640", "404/405", 101 / 180),
    ]:
        file = recordings / (name + ".mp4")
        make_video(file, size, sar)
        clips.append((file, ratio))
    external = run / "External file.mp4"
    external.write_bytes(clips[0][0].read_bytes())
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    env = dict(os.environ, LOGICCUT_MOCK_OBS="1", LOGICCUT_ARTIFACT_DIR=str(run),
               WEBVIEW2_USER_DATA_FOLDER=str(run / "profile"),
               WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f"--remote-debugging-port={port} --no-first-run")
    http = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    report = dict(passed=False, sha256=hashlib.sha256(EXE.read_bytes()).hexdigest(), layouts=[], errors=[])
    child = subprocess.Popen([str(EXE), "--verify-ui"], cwd=EXE.parent, env=env,
                             creationflags=subprocess.CREATE_NO_WINDOW)
    try:
        def endpoint():
            assert child.poll() is None, "Studio exited during startup"
            try:
                with http.open(f"http://127.0.0.1:{port}/json/version", timeout=1) as response:
                    return json.load(response)["webSocketDebuggerUrl"]
            except OSError:
                return None

        with sync_playwright() as pw:
            browser = pw.chromium.connect_over_cdp(until(endpoint, "WebView2", 45))
            probe = browser.new_browser_cdp_session()

            def find_window():
                probe.send("Target.getTargets")
                return next((page for ctx in browser.contexts for page in ctx.pages
                             if "tauri.localhost" in page.url and "prototype.html" in page.url), None)

            page = until(find_window, "studio window", 25)
            probe.detach()
            try:
                inspect_player(page, clips, external, report)
            finally:
                page.evaluate("document.querySelector('#windowClose').click()")
        assert child.wait(timeout=15) == 0
        report["passed"] = True
    finally:
        if child.poll() is None:
            child.terminate()
            child.wait(timeout=10)
        report["exit_code"] = child.returncode
        path = run / "verification.json"
        path.write_text(json.dumps(report, indent=2), encoding="utf-8")
        print(json.dumps(dict(passed=report["passed"], layouts=len(report["layouts"]), report=str(path))))


if __name__ == "__main__":
    main()
