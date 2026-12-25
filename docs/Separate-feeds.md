# Record separate feeds

Use this mode if you want the finished program and separate pictures to recut afterward. The normal Record button still saves the program alone.

## Before you record

1. Add your cameras, screen, clips and graphics to Scenes.
2. Open **Live**, choose **More**, then **Separate feeds**. Each take starts with no feeds selected.
3. For a clean background, pick one source without overlays. This becomes the base of the editable cut. It is a separate view of that source, so anything in its original picture remains.
4. Choose the other pictures to keep. Confirm each off-program feed, cropped picture, screen, window or game capture. The separate recording includes the complete source even when another layer covers part of it. For an editable text title or plain rectangle, select that graphic too.
5. Choose a maximum size, review the expected dimensions beside each selected picture and confirm the guide audio bus. Start the recording from this panel.

Each selected feed continues recording after scene changes and while hidden. Select only feeds you have permission to record. A screen capture can include private material outside the visible crop. Source effects are baked into the feed, while scene position, cropping and visibility are recorded separately.

Studio checks the source, program visibility and audio bus again at start. If a source changed, refresh the selection. The review expires after four minutes and is valid for one start only. Separate recording is available in the main desktop window.

## During a take

The header shows the number of feeds receiving video. Open its indicator for the size and state of each one. **Check feeds** means that a feed started late, stopped, failed to start or reached a limit. The program recorder runs independently. A failed angle does not trigger a program stop or a switch to another device.

Choose **Stop** beside one feed to end that file for the rest of the take. Studio keeps its confirmed footage. The other feeds and the program continue. Replacing a camera, window, screen or media file also ends the affected separate feed. Start a new take and review the replacement if you need to record it separately.

Use **Mark take** for editing notes. Change scenes, move a picture, crop it or hide it while recording. Use the usual **Stop recording** action to finish the program and separate files together. Let Studio finish before closing it or disconnecting a drive.

## Editing and recovery

Choose **Edit** after a successful take. The program remains available as a reference. Compare the reconstructed layers against it before exporting.

- The program contains the selected audio tracks. Each separate video file also contains a guide copy of the first selected program bus. The editable cut mutes those copies to avoid doubling the mix.
- Independent files use their own first video timestamps. A late source leaves a gap at the start. An angle that stops early ends at its last confirmed span. Studio checks the saved sizes and modification times of the files. A missing or changed angle is left out with a notice.
- Hidden intervals are available to reveal in the edit. An approved title or rectangle is reconstructed as an editable element. Font details, effects, transitions, compositing and intricate masks may differ from the recorded program.
- If Studio reports that it could not save the layout, keep it open, check free space and choose **Retry save**. A failed or interrupted program requires manual review. Keep all original files and the recording history together.

The original take stays in `recordings/<take-id>.<container>`. The additional files live in `recordings/isolated/<take-id>/`, with one `feed-NN.mkv` per picture, a `capture.json` history and a `samples.json`. The samples are short fingerprints of the files. Studio compares them when the date of a file has changed. If `samples.json` is damaged, the edit shows **Not compared** beside the files of that take. The history contains timing, geometry, source labels and approved editable text. It excludes native device descriptors, connection settings, arbitrary file paths and media bytes. Treat the directory as private.

## Capture limits

One take supports six additional video feeds, one clean background and twelve simple graphics. At least one independent video is required. The maximum-size choice sets a ceiling on the long edge. Studio avoids upscaling and divides a 210-million-pixel-per-second encoding budget across the selected feeds. The original pictures also share a separate 61,931,520-pixel limit on native rendering surfaces. Very large images can require fewer feeds even when you save a smaller version. Test your planned source count and resolution in a short rehearsal, with the same encoder and scene settings you intend to use.

Native source views use H.264 and AAC in Matroska. The master uses the normal Studio recording settings. Source choices include loaded cameras, screens, windows, game capture, video clips, images and colors. The selection list is capped at 2,048 sources. Studio records at most 16,000 changes, 1,024 cuts and 512 graphic variations in a take under 24 hours. If a limit is reached, check later edits against the program. A camera driver can continue reporting valid dimensions while sending frozen or black pictures. Rehearse and monitor the real image.

## Implementation notes

The native capture owner creates a separate [OBS view](https://docs.obsproject.com/reference-core) for each chosen picture. [Encoded output callbacks](https://docs.obsproject.com/reference-outputs) collect only timestamp counters. The owner saves held layout changes on the program clock and reconstructs time ranges at edit time. Program files pass the same completion checks as ordinary recordings.

The desktop proof in `scripts/verify_isolated_ui.py` runs against an isolated development build with generated color sources. It verifies explicit selection, hidden and uncropped picture consent, a visibility and crop edit, a marker, independently decoded colors, timing offsets and track counts. The ignored native test `isolated_native_angles_survive_one_failed_writer_and_keep_master` additionally exercises a failed writer, sparse audio buses, a scene cut, a missing file and a normal follow-up recording. It checks an input change by swapping a synthetic red image for a green one and decoding the separate file to verify the replacement was excluded.
