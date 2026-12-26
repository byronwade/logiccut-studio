"""Exercise the installed UI's Solo and Create handlers without opening capture devices."""
from pathlib import Path
import re
from playwright.sync_api import sync_playwright

UI = Path(__file__).resolve().parents[1] / "studio-ui"


def main():
    markup = (UI / "prototype.html").read_text(encoding="utf-8")
    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(channel="msedge")
        page = browser.new_page()
        errors = []
        page.on("pageerror", lambda error: errors.append(str(error)))
        page.route("**/*", lambda route: route.abort())
        page.route("http://studio.test/", lambda route: route.fulfill(
            content_type="text/html", body=re.sub(r"<script\b[^>]*>.*?</script>", "", markup, flags=re.S)
        ))
        page.goto("http://studio.test/")
        # Keep startup paused on its first bootstrap. Only invoke the handlers under test.
        page.evaluate("() => { window.fetch = () => new Promise(() => {}); }")
        page.add_script_tag(path=str(UI / "studio.js"))
        assert not errors, errors
        page.evaluate("""() => {
            let calls = [], draws = 0, failAt = 0;
            const rows = Array.from({length: 12}, (_, i) => ({
                source: {id: i, name: 'cam' + i, kind: 'camera'}, transform: {visible: i % 3 !== 1}
            }));
            const mics = rows.map((_, i) => ({
                id: i, name: 'mic' + i, kind: 'audio_input', audio: {muted: i % 3 === 1}
            }));
            state.studio = {active_scene: 'B', scenes: [{name:'B', items:rows}], studio: {audio_sources:mics}};
            mixer.draw = () => { draws++; };
            applyPreview = applyOutputs = renderStudio = () => {};
            api = async (op, args = {}) => {
                calls.push({op, args});
                if (op === 'tool' && failAt && calls.filter(c => c.op === 'tool').length === failAt)
                    throw Error('injected failure');
                if (op === 'preview') return {scene:'B'};
                if (op === 'bootstrap') return {studio:state.studio};
                return {};
            };
            window.exercise = async (mic, fail) => {
                calls = []; draws = 0; failAt = fail;
                let error;
                try {
                    if (mic) await soloMic(liveMics()[0]);
                    else await soloSource(liveSources()[0]);
                } catch (e) { error = e.message; }
                return {calls, draws, error, muted: liveMics().map(m => m.muted)};
            };
            window.addScene = async () => {
                calls = []; failAt = 0;
                $('addScene').click();
                $('modalBody').querySelector('input').value = 'Added';
                await $('modalBody').querySelector('button').onclick();
                return calls.map(c => c.op);
            };
        }""")
        for mic in (True, False):
            for enable, fail in [(True, 0), (False, 3), (False, 0), (True, 3), (False, 0)]:
                result = page.evaluate("([mic, fail]) => exercise(mic, fail)", [mic, fail])
                assert result.get("error") == ("injected failure" if fail else None), result
                expected = []
                for i in range(fail or 12):
                    muted = (i != 0) if enable else (i % 3 == 1)
                    expected.append({"op": "tool", "args": {
                        "tool": "obs_set_audio_mixer" if mic else "obs_set_scene_item_state",
                        "arguments": {"source": f"mic{i}", "patch": {"muted": muted}} if mic else
                                     {"scene": "B", "source": f"cam{i}", "state": {"visible": not muted}},
                    }})
                assert result["calls"] == expected + [{"op": "preview", "args": {}}], result
                if mic:
                    assert result["draws"] == 1
                    if not fail:
                        assert result["muted"] == [c["args"]["arguments"]["patch"]["muted"] for c in expected]
        assert page.evaluate("addScene()") == ["tool", "bootstrap", "preview"]
        assert not errors, errors
        browser.close()


if __name__ == "__main__":
    main()
