# Edit a movie in LogicCut Studio

The movie timeline is independent of Program. You can arrange shots, create a title, change a recorded camera cut or listen to a new mix while leaving the live show untouched. A project can contain several movies. A clip remembers its file, start, length, position and effects. Removing a clip leaves its original on disk.

## Start with a recording

1. Open **Edit → Timeline**. Choose **Media** to find recent recordings or use **Add → Media or project** to open files. If you want a particular canvas or rate, choose **New movie** first.
2. Open a take. Studio gives recordings with automatically generated IDs a local date and time in the media library. Select **Location** under media details for the original file. A blank untitled timeline adopts the first compatible video's dimensions and nearest supported frame rate. A recording session with isolated files can instead open as aligned picture, titles, narration and music tracks.
3. Drag a file from Media to a lane, or right-click it to append, place, insert or overwrite. Insert moves later content. Overwrite replaces the range on the destination and its linked clips. The timeline keeps a separate clip for every placement.
4. Select a clip to drag it on the picture. Drag a corner to resize. Hold **Shift** to preserve proportions while sizing or **Alt** to bypass magnetic edges. Double-click a title to type directly. Press **Enter** to finish, **Shift Enter** for another line or **Esc** to cancel.
5. Double-click the timeline block for timing, color, position, keyframes, sound or transitions. Available controls follow the selected clip. Right-click for actions such as splitting, detaching sound or opening the original.
6. Use **Check the finished frame** for an exact still picture. Use **Make a preview** for effect timing, audio processing and mix decisions. **Ctrl Shift E** opens the export panel. Nothing in this workflow publishes a file.

A finished stream is a single picture and mix. To remove a baked-in overlay or one person's microphone after the fact, preserve the clean recording and isolated sources **before** capture. Editing a flattened video cannot reconstruct hidden pixels or recover separate voices.

## Cut precisely

| Control | Result |
| --- | --- |
| Space and J, K, L | Play or pause, run backward, pause or run forward |
| Left and Right | Step one frame. Hold Shift for about one second |
| Time display | Jump by seconds, a frame number such as `145f`, four-field timecode or a named marker |
| I, O and Alt X | Set the start and exclusive end of a range, or clear it |
| M and T | Place a marker or add a title |
| B and V | Switch between the blade and pointer |
| S | Split at the playhead, including linked media that crosses the cut |
| Ctrl G and Ctrl Shift G | Link a multiple selection or unlink its group |
| Delete and Shift Delete | Remove selected placements or remove their time across tracks |
| Ctrl D | Duplicate a selection together with its linked clips |
| Ctrl C and Ctrl V | Copy the selection and paste at the playhead, including between movies in this project |
| Ctrl Z and Ctrl Y | Undo or redo a timeline gesture |
| Shift F | Fit the whole edit in view |

Drag a clip edge for a trim. **Shift** with an edge also moves the later clips (**Trim and move later clips**). **Alt** with an edge moves the cut between two clips. For precise changes use **Timing**. **Change which part plays** keeps the clip in place and shows another part of the original. **Move and trim the clips beside it** moves a clip and adjusts both neighbors. A lock blocks edits touching a protected track. Unlock deliberately or use another track. Hold **Alt** only on the body of a clip to move without snapping.

The record clock uses integer frames. Fractions such as 30000/1001 retain their exact rate in the renderer. Four-field timecode is a nominal, non-drop count. Source times use seconds. The first frame of a range is included and the end is excluded, so `10f` to `40f` contains 30 frames.

Open **More movie actions → Shortcuts** to search the timeline commands and assign keys. Select a shortcut and press a new combination. Studio checks whether another command is already using it. **Undo** reverses the most recent change. The curved arrow beside a custom binding restores its default. **Use defaults** restores all movie bindings. Your custom controls stay on this workstation.

**Ctrl M** belongs to the studio microphone by default. **Ctrl Shift E** reviews an export. During a live countdown the timeline yields to the countdown controls.

When copying linked clips, the picture, detached voice and any linked graphics stay together. Pasting into another edit adjusts the frame rate and canvas coordinates, then reconnects only the required originals. If an original changed or is missing, find it again before copying. The destination uses free lanes so that existing clips remain accessible. New copies have independent links. Undo removes the pasted placements and any new library links together.

## Cut between cameras

Choose **Add → Camera angles**. Open camera recordings together or pick two or more existing picture tracks. New recordings start at the same point. Drag each clip to line up a clap. Choose a camera microphone to keep that sound across cuts, or keep **Original mix** when the sound was recorded separately.

- The **Angles** view shows the selected shot and samples from other cameras at the paused playhead. Playback prioritizes the chosen picture. Press **1** through **9** or select a camera to cut at the current frame.
- Select a different camera at the same frame to replace a decision. The ruler marks the cuts. Use the previous and next buttons to jump between shots or **Remove cut** to continue the preceding choice.
- **Media** returns to the library while retaining the cuts. **Remove camera cuts** removes the switching decisions. Undo restores them.
- A camera change never splits the uninterrupted master sound. Dialogue, music and effect tracks remain independent. A selected camera with a gap will have no picture during that gap. Inspect the end of short recordings.
- A recorded camera decision is local to this movie. Live switching belongs to the live workspace. Synchronization here uses the supplied session times or manual alignment.

## Reuse an edit or animation

**Add → Linked movie** can put this movie inside a new one or insert an existing movie. Linked movies use a common frame rate and canvas. Drag the linked movie to reposition it. Select it to set its position in this movie and where it starts and ends in the original. Its context menu opens the original, refreshes it, turns it into clips or removes it.

Refresh is explicit. This keeps the previous cut playable if the original changes or becomes shorter. Refresh and trim do not move later clips. This movie uses its own canvas and sound settings. For an exact copy of a finished mix, export the linked movie and place the result. Circular links are rejected. **Delete and close gap** may move the whole linked movie, but a cut through the middle of it needs an edit inside it, or **Turn into clips** first.

**Add → Animate** opens the animation workspace when available. Returning a finished shot links it here. Double-click that shot or use **Edit animation** to return to its document. A replacement preserves this placement's timing, source trim and effects. A shorter result may need the clip trimmed first. A standalone copy of a movie carries the rendered shot. Keep its authoring project if you need to edit the rig later.

## Refine the mix and look

Select a clip and open **Sound** to choose a recorded sound track, move the sound left or right, or change its volume. The mixer includes track volume, mute, solo, track types, **Prevent distortion** and **Lower music under speech**. Use a separate dialogue track for narration and a music track for beds. Detaching the sound of a clip creates a linked clip and mutes the sound inside the picture.

**Review quiet sections** analyzes the selected forward-playing voice or camera and preserves margins on both ends of suggested cuts. Listen first. Check other speakers and music that cross the interval. Only the marked ranges are removed, across all tracks, in a single reversible change. A quiet waveform alone does not establish a safe story cut.

Color and motion update in the interactive viewer. Motion and gain keys support interpolation and custom tangents. The monitor approximates audio levels, color and spatial effects. The interactive player does not reproduce **Prevent distortion**, **Remove a color**, speech cleanup or reverse sound. Make a preview of the marked range before approving those changes. **Check the finished frame** is also useful for reviewing font fallback and transparent layers.

For ProRes, FFV1 and other pictures the system player cannot decode, the editor asks FFmpeg for a single transparent frame up to 1280 × 720 while paused. It waits for a quiet moment after a seek and ignores results from older frames. These background reads pause during capture and streaming. Use **Make a preview** to review motion and sound or to compare transparent edges at full output size.

## Make captions from speech

1. Choose **Captions** in the timeline toolbar for the whole edit, or right-click a clip and choose **Make captions**. Studio listens on this PC and uploads nothing. You can keep editing while it works.
2. The words appear beside the picture. Click one to go to it. Press **Enter** to correct it, **Delete** to take it out, **Space** to play from it. **Find words** also finds words that are nearly the same.
3. Press **F8** to go to the next place to check: missing words, noise, long stretches without words, and words that are in doubt. Press **Space** there to listen. Words can be missing where it is noisy, also in places that are not marked.
4. **Style** has four looks and three positions. **Put captions on the timeline** adds them as one track that you can edit. One undo takes them away. If you change words later, choose **Update captions**. Studio asks before it replaces captions that you changed by hand.
5. **Export with captions** draws them in the picture. **SRT or VTT** saves a subtitle file.

The first time, Studio may ask you to set up speech recognition. It needs Python with faster-whisper and a speech model. Neither comes with Studio, and Studio does not download them. The panel shows what is missing and where it goes.

## Import, save and deliver

- **Open media** accepts local movies, WAV and other audio, stills and supported interchange files. Decoding depends on the installed FFmpeg build. A missing or changed file is marked **Missing** until you find it. Choose **Media → Find missing files** and pick originals together for unambiguous filename matches. Right-click a file and choose **Find or replace file** for one at a time.
- **Project** accepts supported Premiere XML and gzip-compressed `.prproj` projects, Final Cut XML, FCPXML, SRT and WebVTT. Review the chosen movie and import notes before you find its files. Nested sequences from Premiere may expand into separate clips. Third-party effects, exact transitions, title typography, variable time remaps, automation and unsupported media do not reliably transfer. Cross-check a reference render with the source application. If direct Premiere import cannot read a version, try exporting [Final Cut Pro XML from Premiere](https://helpx.adobe.com/uk/premiere/desktop/render-and-export/export-files/export-a-project-as-a-final-cut-pro-xml-file.html).
- **Save version** keeps the project and its timelines. It refers to original media. Keep originals in place. A `.lcmovie` export includes this movie's library files, including unused files, and verifies their SHA-256 hashes on restore. Inspect the library before sharing. The archive includes the saved versions of linked movies. Their own timelines and the live studio are part of the original project.
- **Ctrl Shift E** opens export. Select the whole movie or the marked range. For audio, choose **Sound → Main mix**, all tracks of one type such as dialogue, or one track. The panel checks the selected range against mute and solo settings. A missing unrelated picture does not prevent exporting a usable dialogue stem. Still exports use the current frame. Interchange uses the whole timeline. **Exports** shows progress, supports cancellation, and lets you review and retry with the latest edit. **Save a copy** chooses a new file. The original media and prior completed exports stay intact.

| Output | Shown first | Professional formats |
| --- | --- | --- |
| Video | H.264, HEVC or AV1 in MP4, VP9 in WebM, H.264 in MOV, GIF | AV1 or VP8 in WebM, H.264 in MKV or MPEG transport stream, WebP |
| High quality | ProRes 422 HQ or 4444, DNxHR HQX, FFV1 with PCM | ProRes Proxy, LT, 422 or 4444 XQ, DNxHR LB, SQ, HQ or 444, CineForm, CineForm with alpha, Ut Video, uncompressed v210, QuickTime Animation, PNG in MOV, lossless H.264 RGB, Motion JPEG in AVI |
| Audio | 24-bit WAV, MP3, M4A, FLAC | 16-bit or 32-bit float WAV, AIFF, Apple Lossless, CAF, Opus, Ogg Vorbis, ADTS AAC, MP2, AC-3 |
| Still | PNG, JPEG, TIFF | OpenEXR, DPX, TGA, BMP, lossless WebP, AVIF |
| Project | Final Cut XML, FCPXML, SRT, WebVTT, portable LogicCut movie | |

The renderer uses local encoders and requires no cloud render credits. Availability depends on the encoder list. Turn on **Professional formats** in the export panel to add the last column to the list. Each format shows what it is for.

For transparency use ProRes 4444 or 4444 XQ, CineForm with alpha, FFV1, Ut Video, QuickTime Animation, PNG in MOV, WebP, PNG, TIFF, OpenEXR or TGA and enable the transparent background. CineForm needs a width that divides by 16, so it cannot make a 1080 × 1920 movie. OpenEXR stills hold linear light with premultiplied alpha. Test graphics in the intended destination application.

GIF and WebP play at up to 50 frames per second, because browsers slow down faster loops. A 60, 100 or 120 fps edit keeps its length and uses fewer frames. Video needs an even width and height. Stills can have any size. CineForm needs at least 48 × 48 pixels, or 32 × 32 with alpha.

HDR footage in PQ or HLG is converted to standard BT.709 color in previews and exports, and the finished export says so. HDR export is not available. If your FFmpeg lacks the `zscale` or `tonemap` filter, Studio stops and explains instead of exporting washed-out color. HDR still images are not converted.

## Open an edit after upgrading

On Windows, Studio keeps projects and local media under `%LOCALAPPDATA%\LogicCut Studio\Library`. On first launch with an empty library, it can copy work from a previous installation's `target` folder. If Studio finds several eligible versions, choose the one containing your most recent work. An existing library takes priority.

Studio checks the copied bytes before using the new library. It leaves the original files and protected project versions intact. When you reopen a production, clips from the old installation can use their verified copies. Footage outside that installation stays linked to its existing location. If a file is still missing, use **Find missing files**. Inspect the edit, save a version and check a rendered frame before retiring an old installation.

Keep a separate backup of the production and its media. Windows protects local production versions and stream keys for the account that saved them. For an edit that needs to open on another computer, export a portable `.lcmovie` archive and check the included library first.

## Direct a timeline edit

With the movie timeline active, use the assistant to request an edit. These phrases are handled by the local timeline actions.

- “Add a title North ridge”
- “Change the title to \"Byron Wade\"” and “Make the title black”
- “Place \"Theme.wav\" on Music at 4 seconds”
- “Slip selected clip by 0.2 seconds”
- “Cut to camera 2 at 1.5 seconds”
- “Review pauses”
- “Duck music”

Place or replace uses a linked media item. A missing or ambiguous name needs a choice in Media. Remote context exposes only bounded edit metadata, opaque references and timing. Absolute paths, filenames, grants and title text are excluded from the movie action context. Remote review and authorization are the host's responsibility. The export action opens the review panel.

## Technical limits and checks

The workstation uses the native `studio_movie` command, local file authorization, a serial render queue, a standard-library Python 3.11 or newer worker and a full recent [FFmpeg](https://ffmpeg.org/ffmpeg.html) build with ffprobe. Filter scripts use `-/filter_complex`. Exports are tested with FFmpeg 9.1, the build in the portable app. Older builds may lack the color and alpha labels that exports rely on. Verify the included encoders and filters before distributing a build.

The current document limits are 64 movie edits per production, 128 tracks per movie, 4,096 assets, 20,000 placements, 10,000 camera decisions and a 24-hour clock. Throughput depends on processor, storage, codec and resolution. Large renders use bounded windows, with up to 14 media inputs and 96 layers active at once. The interactive viewer limits active layers to 16. Bake unusually dense sections into a local intermediate before adding further layers. Keep additional space for intermediate files. Reverse playback is limited to 90 seconds of source per placement.

The tests below write synthetic media and reports under a chosen working directory. Run them serially. The Windows UI test requires an installed Playwright Python client and a Studio verification executable built with matching embedded assets. The movie worker and model tests use Python, FFmpeg, ffprobe and Node. Use the current checkout's `studio-ui` code. In the examples below, set `$work` to a separate test directory and `$exe` to the matching Windows verification executable.

```powershell
python -B scripts/verify_movie_model.py
python -B scripts/verify_movie_tracks.py --out "$work"
python -B scripts/verify_movie.py --out "$work" --profiles
python -B scripts/verify_movie_production.py --out "$work" --all --rates
python -B scripts/verify_movie_exchange.py --out "$work"
python -B scripts/verify_movie_ui.py --out "$work" --exe "$exe" --extended --roundtrip --compositions
python -B scripts/verify_movie_ui.py --out "$work" --exe "$exe" --only integration
```

The focused integration run checks nested edits and camera changes, alpha-frame seeking, recovery of an unknown edit version, queue cancellation, reviewed retry, custom bindings, input focus and linked clipboard edits. To test a device-free native take, run the UI test separately with `--only capture`. The verification profile writes to an isolated artifact directory. It must use synthetic graphics and muted audio. The smoke test does not start a live output or connect to a paid service.

For a packaged Windows build, set `$package` to the application directory containing the executable, the OBS runtime and the bundled movie tools. Choose a short disposable work directory outside the installation. Run this check separately from other desktop tests.

```powershell
python -B scripts/verify_library_migration.py --package "$package" --out "$work"
```

This test runs a copy of the packaged application with isolated profiles, synthetic recordings and a disabled test destination. It checks project encryption, a split shot after relocation, saving another revision, reopening the library and recovering withheld settings. It also checks that neither installation changed during the move.
