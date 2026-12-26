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

## Building from Source (Windows x64)

```powershell
cargo build --release
```

The release binary is built at `target/release/logiccut-studio.exe`. At runtime, `logiccut-studio.exe` checks `OBS_DLL_PATH`, then `OBS_ROOT/bin/64bit/obs.dll`, then `./obs-runtime/bin/64bit/obs.dll` beside the executable, and finally the system runtime. Explicit overrides fail clearly if invalid.

### Repeating a focused Rust test

For a series of edits to the same crate, run this from the checkout root.

```powershell
cargo test-edit --locked -j 2 -p studio-app --lib scale::tests::
```

`test-edit` passes your arguments to `cargo test` and enables incremental compilation for the test profile on that invocation. The first run writes a local compiler cache. Reuse the same checkout and target directory for later edits. Use ordinary `cargo test` for a one-off check or when disk space is tight. The focused example runs the two synthetic channel tests. Keep the full suite for final verification.

## License

LogicCut Studio is licensed under the GNU General Public License v2.0 (see `LICENSE` and `THIRD_PARTY_NOTICES.md`).
