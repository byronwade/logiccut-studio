# LogicCut Studio 1.0 engineering notes

The Windows app uses the checked-in 33.0.3 header dependency in `vendor/libobs`. Build with the MSVC toolchain and LLVM/libclang installed; runtime libraries are loaded dynamically.

## Portable runtime

Discovery selects `OBS_DLL_PATH`, then `OBS_ROOT/bin/64bit/obs.dll`, then an existing `obs-runtime/bin/64bit/obs.dll` beside the executable, then the system runtime. Explicit overrides are authoritative: an invalid override fails instead of silently loading another installation. Preserve the runtime tree, including DLL dependencies, `data`, `core` and/or `obs-plugins/64bit`. The source checkout includes headers, not runtime DLLs.

## Picture and sound

The real-time callback never waits on the encoder or network. One latest-frame slot bounds latency; overwritten preview frames are counted separately from RTMP output drops. Immutable JPEG snapshots survive camera reconfiguration. A 600 ms grace window holds the last good frame during source/filter changes; brief black gaps are suppressed for at most 150 ms during normal capture. Intentional black becomes visible once the grace window expires. The frontend retains the decoded picture for at most 600 ms when reconnecting to a replacement preview server.

Frame timestamps use a monotonic session clock. `frame_time_p99_ms` measures intervals between raw preview callbacks over the last 120 samples. `p99_encode_ms` measures JPEG encode time. Output bitrate is measured from byte deltas; reconnecting and congestion come from native output getters. Dynamic bitrate and bounded video packet-drop thresholds let RTMP shed pressure without an application-side queue. Stop retains output references until native finalization completes; timed-out stops report failure and retain ownership for retry.

Audio uses adaptive buffering capped at 200 ms when supported. Native WASAPI sources retain their own device notification/reconnect workers, source identity, routing, gain and sync compensation during interruptions. Meter envelopes expire when callbacks stop, reset cleanly after a long interruption, hold peaks for one second and decay at 12 dB/second. Level decay is 24 dB/second; clipping latches for two seconds. A stale meter is not proof of a disconnected physical device. `av_sync_offset_ms` is configured compensation, not an estimate of measured A/V drift.

## Workspace

Appearance & workspace contains Minimal Canvas, Director, Live Switcher, Audio & Color and AI-First presets. Dark, Pure Obsidian and Light themes share four accent palettes and three spacing densities. Panel sizes and visibility persist through the existing validated settings API. Drag panel boundaries or focus a separator and use arrow keys. Keyboard shortcuts remain rebindable. F toggles cinema outside editable fields; Escape returns to the workspace.

## Verification artifacts

Set `LOGICCUT_ARTIFACT_DIR` to isolate runtime state, recordings, generated looks, processing outputs and verification reports. `LOGICCUT_VERIFY_EXE` selects the tested executable. Set TEMP and TMP before running checks to keep subprocess caches in the same approved location. These overrides leave source and the embedded frontend in the repository. Existing test assertions are retained; customization checks are additive. Real native checks require the connected camera/microphone fixtures and an available Studio subscription. Local RTMP receivers are test-only destinations.

## AI lifecycle

Studio cancels active AI turns when the stream disconnects or the app closes. Quiet account-runtime reads poll cancellation every 100 ms and keep the existing 120-second turn deadline. Windows job objects contain only Studio-launched runtime descendants, so inherited stdout handles cannot keep readers or shutdown hanging after a runtime exits. Busy state is released after cancellation; a closing app rejects new turns.
