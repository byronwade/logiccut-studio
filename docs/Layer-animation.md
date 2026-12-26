# Animate a scene in LogicCut Studio

Right-click a visual layer in **Scenes** and choose **Animate layer**. The timeline opens beneath the picture. Choose **Preset → Enter left**, then press Play. Use Stop to restore the layer’s original position. Your keys stay in the production.

A motion track belongs to one placement. Another placement of the same source can follow a different path. Text, shapes, nested scenes, camera layers and rendered character or model layers all use the same position controls. To direct the character’s body or facial performance, open **Animation**.

## Place and retime a layer

1. Move the playhead to your starting frame and press **K**. A diamond marks the pose.
2. Scrub to another time. Drag the selected layer, resize a corner or turn the round rotation handle. Studio adds a key at the new time.
3. Drag a diamond on its lane to retime it. Drag a dot on the canvas to change that pose. At the same instant, one layer can have one key.
4. Open **Timing, easing and pose** to set exact positions, size, rotation and visibility. A curve controls the movement **after** its key. Hold keeps the pose until the following key.
5. Use **Restore** to return to the original layout after play, **Hold end** to keep the last pose until Stop, or **Loop** for repeated motion.

For multiple layers, Shift-click them or select an existing group. Set **Span** for each preset’s duration and **Stagger** for the delay between layers, in seconds. Choose a preset to place keys from the playhead forward. This replaces keys within the preset’s time range. The timeline has its own Undo and Redo buttons.

Point at a lane and use Ctrl or Command with the mouse wheel to zoom in time. Drag the top of the timeline to change its height. Right-click a key for duplicate, timing, visibility, hold, removal and assistant actions. Muting an animation track leaves the original layer in the picture.

| Shortcut in the motion editor | Action |
| --- | --- |
| Space | Play or pause |
| K | Set a key at this frame |
| Left or Right | Move one frame, or ten with Shift |
| [ or ] | Previous or next key |
| Home or End | First or last frame |
| Delete or Backspace | Remove selected keys at this time |
| Ctrl or Command + Z | Undo a motion edit |
| Ctrl or Command + Shift + Z | Redo |
| Escape | Cancel a drag, stop a preview, then close the timeline |

## Describe a move

With a layer selected, try “Animate this layer across the frame over 2 seconds”, “Move this layer 160 pixels right over 1 second” or “Animate these layers in from the left over 1 second, stagger by 0.2 seconds”. Local direction creates editable keys. It cannot press Play on a running output.

Connected clients use [Connected apps](Connected-MCP.md). The reviewed `studio_motion` tool can replace or remove the selected layer’s motion track. Supply `scene` and `layer` to `studio_inspect` to page through its keys. Connected edits cannot start playback or write visibility keys. Stop any active preview first.

## Record or stream

Rehearse before starting the output. Studio stops the editing preview when a recording starts. In Motion, press Play again and review the scene, layers, playback range, hidden-layer warnings and end behavior. Only **Play on output** authorizes the run. Changing the output set, switching Program or changing a moving layer’s authored transform stops playback. Stop restores the latest scene layout.

When an output is active, scrubbing only changes the drafting overlay. A paused output holds its current pose. Stop before changing the animation. Timeline overlays, paths and handles stay outside the recorded picture.

## Playback and verification

The native player runs on Studio’s existing OBS owner thread. It measures elapsed time against a monotonic clock and skips missed frames without extending the motion. Each layer uses a binary search over its keys. The player writes changed transforms only and leaves the stored project layout alone. The WebView draws a local playhead with occasional status checks. Preview image refresh can lag the program feed.

Current bounds are 128 top-level visual layers and 4,096 keys per scene, 1–120 fps and ten minutes. Frame zero is the first layer key. The character editor uses one-based Blender frames. Locked layers, audio-only sources and native groups must be edited separately. The timeline does not seek a media file or retrigger a character clip. Position edits animate the whole rendered layer.

Run verification serially with a development executable on Windows, Python, Playwright and FFmpeg.

```
cargo test --locked -p obs-bridge layer_motion:: -- --test-threads=1
python -B scripts/verify_layer_motion_ui.py --exe target/debug/logiccut-studio.exe
```

The graphics-only proof creates a fresh project, moves a shape and title, edits and retimes keys, checks undo and reopen, and records an approved local take. FFmpeg measures the moving shape in the encoded frames while the test blocks JavaScript for 720 ms. The proof does not use cameras, microphones, stream accounts or a live destination. See the run’s `motion.json` for timing and measured positions.
