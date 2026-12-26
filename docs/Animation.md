# Animation in LogicCut Studio

Start in **Scenes** and open **Animation** for a layer, or use **Edit → Animation**. The stage, playback controls and motion track share the Edit workspace. Use the back button to return to the scene, clip or timeline that you came from. Press **Space** with the stage focused to play. Press **Esc** with no menu or text field open to go back.

## Direct a performance

1. Start with a 3D or cut-paper character. Give the take a recognizable name.
2. Try “Walk in from the left while waving, then bow.” Scrub across the walk, greeting and bow. Adjust each movement on the track. Split a movement to edit its second half while preserving its phase.
3. Turn on the skeleton to inspect the pose. At a particular frame, key a joint angle, hand target or facial expression. For dialogue, choose a local audio or video clip. You can drive the mouth with the guide and leave the guide out of the final soundtrack.
4. Choose framing and light. The camera can hold, arc, push or tilt. Key its aim to follow a gesture. Check the first frame, last frame and any cut or contact.
5. Choose a destination. **Quick take** records the viewport to an opaque MP4 in the library. **Render** builds the editable Blender project and a finished movie. Use **Render & add** for a new layer or **Render & update** for a linked layer. Keep an active broadcast on review until you are ready to place the result.

Motion uses a shared, frame-sampled pose table. The viewport reads the table during playback. Blender writes ordinary keyframes into an armature. The viewport is a motion sketch. Judge soft shadows, materials, facial shapes, depth of field and compositing in the render.

### Several performers and props

A set accepts up to eight extra actors and 48 objects. Each actor has its own floor position, rotation, scale, colors, sequence, upper-body gesture, face keys and hand targets.

Use a shared dialogue guide or assign individual local clips to performers. Positive frame offsets delay a line. Negative offsets trim the start. Adjust each gain from −48 to +12 dB. Muted guides still animate the mouth. Every assigned performer gets an isolated, aligned 48 kHz mono WAV file and an editable sound strip. The original excerpt stays available for revisions. The mix includes only audible guides. Review the face after trimming or changing a line. Mouth movement estimates sound activity and articulation, and an artist can correct the timing with expression keys.

Use a stable ID for an object that carries other objects. Put the parent first. For example, attach a nameplate and a ring to the same pedestal, then rotate the pedestal. Child positions are measured from the parent's center. The object's initial size defines its shape. Animated changes in size carry and scale descendants too.

Key the placement of a prop or performer independently from its performance. Set its position, rotation and size at each key. Performers use a single scale to keep their proportions. The first and last keys hold before and after the movement. Choose **Smooth** for a gradual start and stop, **Linear** for a constant speed or **Hold** to keep the first value until the next key. A 720° turn makes two revolutions. Spin adds continuous rotation, even during a hold.

Each placement track supports 120 complete keys in increasing frame order. Frame numbers start at one. Blender stores a separate placement object with nine editable location, rotation and scale channels. Pose keys drive the skeleton beneath that placement. A model moving on a pedestal combines its own motion with the movement of its parent.

The coordinate system is right handed with Z up. Positions are in meters. Rotations follow local XYZ in degrees. A scanned model is centered on its bounds and normalized to a longest side of one unit. Set its size uniformly to preserve its proportions. White retains the imported vertex colors.

### Direct a Blender character

Use **Model** to select a trusted local, packed `.blend` on Windows. Studio opens a copy with automatic script execution and online access disabled. Blender still parses the file. Only choose files from a trusted source. A procedural rig that requires custom add-ons, scripts, remote textures or external libraries should be baked and packed first.

1. Choose **Inspect trusted skeleton**. Check the proposed body, arm and leg names. Review left and right from the character's perspective.
2. Choose the matched armature and **Use this skeleton for animation**. Give the character direction. The displayed character is a stand-in while directing a custom rig.
3. Render and review the result in the library. Check arm reach, ground contact, facial expressions and camera framing before placing the shot.
4. For fine adjustments, open the rendered take in **Blender**, edit the working copy and save it. **Refresh** creates another take. Compare the same frame across versions before updating the live layer.

The transfer compensates for bone orientation and rest pose. The worker retains nonmapped parts of the character and scene. Compatible mouth and eye shape keys can follow the performance. Control rigs, constraint stacks, nonhuman skeletons, unusual bind poses and linked assets each need an artist review. A trusted project with its own camera can also render as an artist shot without directing a character.

## Bring a scan into the set

The native geometry reader accepts local OBJ, PLY and embedded GLB 2.0 geometry. A generated scan can use a private binary PLY in the artifact folder or pass a binary mesh directly from the scan worker. Both routes produce the same renderable asset. A single picture has limited depth information. Review side angles and hidden surfaces before a wide camera move.

| Source | Geometry used | Details |
| --- | --- | --- |
| PLY | Triangles, polygon fans or points | ASCII or little- and big-endian binary, named XYZ, normal and RGB fields |
| OBJ | Positions, split vertex normals and optional vertex RGB | Positive or relative indices, no loading of neighboring material files |
| GLB | Embedded mesh buffers, node transforms, base-color maps and material color | Uncompressed points, triangles, strips and fans, interleaved buffers, mirrored transforms, normalized colors and UV transforms |

For predictable shading, export a triangulated model with normals. A GLB can include up to 16 embedded PNG or JPEG base-color maps in up to 96 sections. Each image can use up to 4096 pixels per side and 8 MiB. The total limits are 16 MiB and approximately 25 million pixels. UV scale, rotation and offset are applied at import. Large simplified previews show vertex colors. Inspect fine texture details in Blender. Skinning, animation clips, sparse accessors, other texture channels, Draco and meshopt compression are outside this reader. Use the packed Blender route for a rigged asset.

An import accepts up to 128 MiB, 1.5 million vertices and 3 million triangles. A scene has a 256 MiB geometry budget including repeated instances. The viewer can use a reduced preview above 110,592 vertices or 200,000 triangles. Blender receives the complete normalized numeric arrays. Files are referenced in a take by asset ID. An external file picker ticket is local, single use and expires after 30 minutes.

### Edit an animated GLB

In the Windows app, open **Animate**, choose **Design** and select **Edit GLB…**. The file opens as a 3D set beside your shot. Choose a layer from the list or click it in the picture. You can move, rotate and scale layers and joints, set face targets, change surface color, roughness and metal, adjust lights and change the camera's field of view. Values use meters and degrees with Z up, as in Blender.

An animated layer or joint is keyed at the playhead. Other layers change for the whole take. Each change is saved as a version. Undo, redo and the version list move between them. **Save copy** writes a new GLB that keeps the joints, face targets, cameras, textures and names. It never replaces an existing file, and Studio never changes the original.

A set keeps up to 256 versions or 512 MB, whichever comes first, because each version is a full copy. A 100 MB set reaches that after about four changes. Studio says when three changes remain. After that it continues in a new set and undo starts again from there. The earlier versions stay in this computer's library, because a saved project may still use them. Studio does not remove unused sets yet.

The editor can show 4,096 layers, 1,400 surfaces, 750,000 vertices, 1,000,000 triangles and 16 MB of mesh data. Mesh data usually runs out first: positions, normals and triangle indices for about 340,000 vertices fill it. A larger set is refused with its size and the limit, and no copy is kept. Files can be up to 128 MB, so textures have room.

The project remembers its set, version, playhead and view. The set itself stays in this computer's Studio library. A `.lcset` or portable project does not include it, so use **Save copy** to move it.

The preview shows surface colors without textures and uses the first eight lights. The saved file keeps all of them. The editor needs the Windows app. The browser preview does not offer it.

### Move a set between computers

Save a portable animation set as a `.lcset` file. It contains the recipe, cast, poses, grouped props, normalized model geometry, UVs and embedded base-color maps. Import the set in another copy of Studio. Models with identical IDs and content are reused. If an ID already refers to other content, Studio assigns a new ID and updates the imported objects. Relinking is available for a missing or damaged local model. Keep the previous version if the replacement has a different scale or up axis.

Keep local dialogue files, an external artist project, final movies and the surrounding edit separately. They are outside the portable set. For a fully rendered production, retain the take folder with its packed Blender file, rendered movie and any audio or EXR exports.

### Share an editable scene

On Windows, open a finished Studio-generated render. **Save editable Blender scene** writes a separate copy of the original take, including the rigs, grouped objects, camera, material maps and packed dialogue. Check guide tracks before sharing. Muted dialogue can still be embedded. Any changes made later in a separate Blender working copy stay in that copy.

**Export animated GLB** rebuilds a mesh scene from the validated take, original model identities and aligned dialogue. The offline worker exports a camera and sampled movement with the [Blender glTF scene exporter](https://docs.blender.org/manual/en/5.0/addons/import_export/scene_gltf2.html). Materials use the glTF representation. Sound, compositor passes, custom shaders and editable simulation settings remain in their respective source files. Export the WAV stems separately if needed. Use the Blender scene for point clouds or scenes above 1.5 million imported vertices or 3 million imported triangles.

Save As supports scenes up to 1 GiB. A local file picker owns the destination. A fresh Studio render is required for older projects, imports, retargeted artist files or viewport recordings. Keep an external Blender project as the authoritative source for an artist-authored character.

For an engine handoff, use a test project first. Check one known meter of length, the up axis, the front of the character, skin weights, materials, camera framing and the first and last contact pose. The intended import paths are [Unity glTFast](https://docs.unity3d.com/Packages/com.unity.cloud.gltfast@6.10/manual/ImportEditor.html) and [Unreal Engine glTF](https://dev.epicgames.com/documentation/unreal-engine/gltf-file-format-support-in-unreal-engine). The engine editors require independent verification. Keep the set and the Blender project for revisions.

## Delivery

| Choice | Intended use | Result |
| --- | --- | --- |
| Quick take | Review timing and framing without waiting for Blender | Opaque H.264 MP4 from the viewport, no guide audio |
| Preview | Iterate on staging | EEVEE, 5 samples |
| High | Finish an EEVEE shot | EEVEE, 64 samples |
| CPU | Check a scene on a machine with limited graphics support | Cycles, 5 samples |
| Film | Finish a path-traced shot | Cycles, 64 samples |

Select **Transparent** for ProRes 4444 MOV with alpha. Other Blender renders use H.264 MP4. A dialogue guide included in the movie uses 48 kHz PCM for MOV or AAC for MP4. Select multilayer OpenEXR for separate Combined, Z, Normal and object cryptomatte data. Vector appears when motion blur is off. Check reflections and fine details at delivery size.

Supported 16∶9 frame sizes run from 640 × 360 through 960 × 540, 1280 × 720, 1920 × 1080, 2560 × 1440 and 3840 × 2160. A take spans 1–15 whole seconds at 12, 24, 25 or 30 fps. A 1.3 billion pixel budget also applies. At 24 fps this allows 6 seconds at 4K or 15 seconds at 1080p. Build longer scenes by cutting and sequencing takes in Edit.

Studio looks for Blender 5 on the computer and for FFmpeg. Quick take also needs a compatible browser encoder and FFprobe. Where offered, **Get Blender** can download a private copy of Blender 5.2.6 for Windows x64, Windows ARM64 or Linux x64. The installer uses an official release URL and pinned SHA-256 checksum. It requires a deliberate confirmation. On macOS, install Blender in Applications. Automatic installation and local file selection depend on the platform.

### Versions, cancellation and storage

Every render gets a new take directory with its recipe and output. Generated and directed shots include a packed `shot.blend`. A working copy is distinct from the original. Canceling a job leaves the current scene layer in place. Choose **Resume** on an interrupted Studio take to recover eligible frames.

For compatible revisions, Studio compares the exact frame, evaluated transforms, poses, face channels, camera, settings, renderer and worker version. Matching PNGs can be reused after integrity checks. Simulations, artist files, motion blur and EXR take the full render path. The preview cache retains at most 512 MiB per take and 2 GiB overall. Larger takes keep samples across the sequence. The cache budget covers reusable frame data. Allow additional disk space for movies, projects, scans, passes and unfinished renders.

## Engineering and verification

The main desktop window owns `studio_shot`. Prompts can describe motion and set supported properties. A structured request cannot supply a script for Blender to execute. Artist files and imported models require local selection. Distinguish layer placement from rendering a library copy.

| Action | Input and response |
| --- | --- |
| `validate` | Accepts a recipe and returns its normalized form without changing the scene |
| `poses` and `actor_poses` | Return sampled body poses, using one-based recipe frames and fixed-point values scaled by 10,000 |
| `pick_model`, `import_model` and `import_scan` | Select an approved file, consume its ticket or load a Studio scan UUID |
| `import_hull` | Pass an inline binary little-endian PLY without a path. The limit is 18 MiB encoded, 13.5 MiB decoded |
| `model` | Returns the normalized preview by UUID, typed arrays encoded as base64 little-endian float32 positions, normals, linear RGB and uint32 indices |
| `model_info` | Verifies local content and returns numeric asset metadata and a revision signature for local approval |
| `save_set`, `pick_set`, `import_set` and `relink_model` | Save or restore a portable set, or use an approved model ticket to repair missing geometry |
| `open_glb_set`, `inspect_glb_set`, `read_glb_layer` and `read_glb_view` | Open a picked GLB as an editable set and read numbers by layer. Replies hold no names, paths or file content |
| `edit_glb_set`, `restore_glb_set`, `fork_glb_set` and `save_glb_copy` | Need the current `generation`. An older one is refused. Main window only, with no AI or MCP access |
| `save_stem` | Save one aligned actor WAV from a finished take |
| `save_blend` and `export_glb` | Supply a completed take ID to the local Save As dialog. Check `job.info.exchange` and `job.info.glb` first |
| `pick` and `probe` | Select a trusted Blender project and inspect its named armatures before assigning joints |
| `preview_start`, `preview_frame`, `preview_frames`, `preview_finish` and `preview_abort` | Accept ordered Annex B H.264 access units, with up to six frames and 4 MiB per batch, 128 MiB total and a 120 second idle limit |
| `render`, `status`, `cancel`, `resume` and `library` | Start, inspect, cancel, resume and list takes |

### Repeat the checks

Run checks serially in an isolated development profile. The Windows UI harness creates fresh synthetic scenes with the test compositor. It uses a private output folder, no physical capture devices and no live publishing.

```powershell
python scripts/verify_shots_ui.py --exe <development-build> --out <test-output>
python scripts/verify_shots_ui.py --exe <development-build> --out <test-output> --render
python scripts/verify_shots_ui.py --exe <development-build> --out <test-output> --character
python scripts/verify_shots_ui.py --exe <development-build> --out <test-output> --geometry
cargo test -p studio-app generated_blender_exchange -- --ignored --test-threads=1 --nocapture
```

The 3D set editor has its own checks. The window check replaces only the two file dialogs and needs a development build.

```powershell
python scripts/verify_set_worker.py
python scripts/verify_set_worker.py --python <portable-build>/bin/python/python.exe
node scripts/verify_set_session.cjs
python scripts/verify_set_ui.py --exe <development-build> --out <test-output>
```

The optional native exchange test requires Blender 5, FFmpeg and FFprobe. It creates a one-second scene from two synthetic tones, a colored octahedron and two rigged performers. It renders the shot, verifies the packed Blender copy and reimports the GLB. The placement check compares 72 transforms and counts 45 sparse channels. Run this case by itself on a machine with spare graphics capacity.

The baseline checks Edit navigation, playback and return to Scenes. The render case checks the 12-frame alpha movie, a revision with stable layer identity, comparison and cancellation. The character case generates a synthetic humanoid inside the profile, verifies the trusted picker boundary, directs overlapping gestures, preserves the original file and verifies the movie. The geometry case imports a tiny colored PLY, samples two independent actors, verifies the render and checks the linked scene layer.

Implementation references include the [Blender command line](https://docs.blender.org/manual/en/latest/advanced/command_line/arguments.html), [bone data](https://docs.blender.org/api/current/bpy.types.Bone.html), [render passes](https://docs.blender.org/manual/en/latest/render/layers/passes.html), [Blender 5.2 release files](https://download.blender.org/release/Blender5.2/), [glTF 2.0 specification](https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html) and [FFmpeg timestamp filter](https://ffmpeg.org/ffmpeg-bitstream-filters.html#setts).
