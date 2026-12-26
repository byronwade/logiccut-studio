# LogicCut Studio

**AI-native live production, capture, and editing studio for Windows.**

Website & Download: https://byronwade.github.io/logiccut-studio/  
Latest Release: https://github.com/byronwade/logiccut-studio/releases/latest

## Highlights

- **Six Studio Rooms:** Inputs, Edit, Live, Color, Audio, and Deliver in a calm, minimalistic desktop workspace.
- **Cinematic, Customizable UI:** Resizable split panes, collapsible rails, workspace presets, Zen/Cinema Mode, Light / Dark / Pure Obsidian themes, accent palettes, and density controls.
- **Steady Live Video & WASAPI Audio:** Monotonic frame pacing, smooth scene and LUT switching, peak-hold audio metering, device recovery, and RTMP stability telemetry.
- **AI Command Bar & Local MCP:** Control scenes, audio, color, stream health, and LogicCut handoff from Ctrl+K or the floating AI Studio panel.
- **Portable Out-of-the-Box Windows Bundle:** Extract `LogicCut-Studio-v1.0.1-win64.zip` to a folder where you can save files, such as a new folder on drive C. Then run `logiccut-studio.exe`. The OBS runtime is included.

Windows WebView2 is required for the native UI. AI features require the native Codex runtime and a ChatGPT account. Processing presets need a separate LogicCut engine with its own Python, which is not part of this bundle. If you have it, set the `LOGICCUT_PROCESSING_FOLDER` environment variable to its folder. Exports need Python and FFmpeg on your PC, and 9 GB of free space on the drive that Studio is on. An export stops after 10 minutes, so a long video may not finish.

Studio can't show web pages as a source.

Streaming was only tried with stand-in services on the PC that Studio was made on, not with YouTube, Twitch or any other real service.

Studio keeps your recordings, replays, settings and, if you sign in, your Codex account in the `target` folder beside the program. The recording engine also saves prepared graphics files in `C:\ProgramData\obs-studio`, the folder that OBS Studio uses. Never give someone a Studio folder you have used. Give them the original zip.

## Running several focused tests

When the dependencies are already cached, run related tests from the same library in one Cargo invocation. This example uses two offline tests and one test thread.

```powershell
$cases = @(
    'scale::tests::invalid_routing_does_not_mutate_channels'
    'feature_prompts::tests::a_full_path_is_found_on_any_drive'
)
cargo test --locked --offline -j 2 -p studio-app --lib -- --exact --test-threads=1 @cases
```

Check that both names appear and both pass. A stale filter can match nothing and still exit successfully. Keep tests that need separate processes in separate runs, and run the full suite before release.

## Building from Source (Windows x64)

```powershell
cargo build --release
```

The release binary is built at `target/release/logiccut-studio.exe`. At runtime, `logiccut-studio.exe` checks `OBS_DLL_PATH`, then `OBS_ROOT/bin/64bit/obs.dll`, then `./obs-runtime/bin/64bit/obs.dll` beside the executable, and finally the system runtime. Explicit overrides fail clearly if invalid.

## License

LogicCut Studio is licensed under the GNU General Public License v2.0 (see `LICENSE` and `THIRD_PARTY_NOTICES.md`).
