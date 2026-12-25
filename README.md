# LogicCut Studio

**AI-native live production, capture, and editing studio for Windows.**

Website & Download: https://byronwade.github.io/logiccut-studio/  
Latest Release: https://github.com/byronwade/logiccut-studio/releases/latest

## Production status

The development workspace groups inputs and layers under Scenes. Editing and Live share the header switcher. Outputs are available in Settings. The published 1.0 package predates these changes.

## Version 1.0 highlights

- **Six Studio Rooms:** Inputs, Edit, Live, Color, Audio, and Deliver in a calm, minimalistic desktop workspace.
- **Cinematic, Customizable UI:** Resizable split panes, collapsible rails, workspace presets, Zen/Cinema Mode, Light / Dark / Pure Obsidian themes, accent palettes, and density controls.
- **Steady Live Video & WASAPI Audio:** Monotonic frame pacing, smooth scene and LUT switching, peak-hold audio metering, device recovery, and RTMP stability telemetry.
- **AI Command Bar & Local MCP:** Control scenes, audio, color, stream health, and LogicCut handoff from Ctrl+K or the floating AI Studio panel.
- **Portable Out-of-the-Box Windows Bundle:** Extract `LogicCut-Studio-v1.0.0-win64.zip` anywhere and run `logiccut-studio.exe` with the bundled OBS runtime.

Windows WebView2 is required for the native UI. AI features require the native Codex runtime and a ChatGPT account. Processing presets currently use an existing LogicCut Python environment; that environment is not included in the portable OBS runtime bundle.

## Building from Source (Windows x64)

```powershell
python scripts/build_release.py
```

The release binary is built at `target/release/logiccut-studio.exe`. The script runs `cargo build --release`, keeps your user name and folders out of the program and checks the result. A plain `cargo build --release` works for local use, but the packaging script refuses to ship it. At runtime, `logiccut-studio.exe` checks `OBS_DLL_PATH`, then `OBS_ROOT/bin/64bit/obs.dll`, then `./obs-runtime/bin/64bit/obs.dll` beside the executable, and finally the system runtime. Explicit overrides fail clearly if invalid.

## License

LogicCut Studio is licensed under the GNU General Public License v2.0 (see `LICENSE` and `THIRD_PARTY_NOTICES.md`).
