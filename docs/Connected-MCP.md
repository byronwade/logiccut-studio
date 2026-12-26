# Connect Codex to the open studio

Open **Settings → Accounts** and choose **Set up** beside the app you use. If it is not in the list, use **Another app**. Pressing **Ctrl+K** and searching for **Connected apps** leads there too. This is local control of the project in the desktop window. It uses the same layers, transforms and graphics renderer as the editor.

## Pair a client

1. Open **Set up Codex or another app**. Copy the Codex settings to your [Codex MCP configuration](https://developers.openai.com/codex/mcp/) or copy the JSON entry to a compatible stdio client. The path points to this copy of LogicCut Studio. If a server with this name already exists, replace that entry. Reload the client.
2. Choose **View only**, **Review each edit** or **Allow direct edits**. Choose a session length and turn on title sharing only if the client needs to read those words.
3. Turn on **May work in Studio from its own window**. In the floating panel the button is **Start session**. Ask your client to call `studio_connect`. Compare the six characters in the client and Studio. Approve only the request you started. An app name is self-reported.
4. Ask the client to inspect the layout, then describe the result you want. A reviewed proposal lists the destination and changed properties. Use **Allow once** to apply it or **Decline** to leave the scene alone.
5. Open the status bar's **Connected apps** button to see activity or undo the latest eligible edit. **Disconnect** revokes the grant. Closing the floating panel keeps the connection available.

Try asking the client to create a scene named Interview, add a lower third for Rowan Ellis and place a four-message chat box in the bottom right. Ask it to verify the placement and keep Program on the original scene. Audience messages still need the operator's approval in Channels.

## Permissions

| Selection | Client can request |
| --- | --- |
| View only | Scene and layer structure, geometry, color choices, output activity, clip timings, active character movements, gestures and linked render status. |
| Review each edit | The same metadata, plus an individual approval for each scene, graphic, color, timeline or shot change. |
| Allow direct edits | Routine edits without a prompt. Creating or nesting a scene, changing shared or non-graphic layers, changing animation tracks or shared 3D models, removing timeline clips, invoking Blender and remote undo still require review. |

Scene names and graphic titles are private by default. When sharing is on, the client can read names and short titles. Keep it off if your labels contain private information. The client may send anything it receives to its own model provider. The connection never sends frames, microphone audio, material files, conversation history, device identifiers, channel credentials or recording paths.

Edits pause while recording, streaming, buffering replays or using a virtual camera. There is no tool for starting outputs, publishing, authenticating, connecting devices, evaluating code, reading arbitrary paths or importing scripts. A connected app may request an original Blender render using the constrained shot controls. Only a person in Studio can approve that render.

## Working with the tools

| Tool | Purpose |
| --- | --- |
| `studio_connect` | Request a local pairing code or check the approval state. |
| `studio_inspect` | Page scenes, or supply `scene` to page its layers. Use the returned exact references and revision for edits. Read timeline and shot metadata on the project page. |
| `studio_scene` | Create, open, duplicate or nest a scene. Opening changes the editor view and leaves Program alone. |
| `studio_compose` | Add up to eight layers in back-to-front order under one approval. Choose `shape` with `text`, `ink` and `fill` to put words on a box. |
| `studio_layer` | Move, rotate, resize, crop, hide, reorder or restyle one unlocked layer. |
| `studio_motion` | Propose a [scene layer animation](Layer-animation.md) with up to 128 ordered keys. Supply both `scene` and `layer` to `studio_inspect` to read its keys. Only an operator can play it. |
| `studio_performance` | Read body actions and gestures in the open character draft. Supply a scene and layer together to inspect a matching completed Studio character in the current production. |
| `studio_direct` | Propose one reviewed movement change. Opening a revised draft leaves the original render in the scene. This tool cannot rename the take, render, publish or play it. |
| `studio_grade` | Update color controls on a visual source. Other placements of a shared source use the same grade. |
| `studio_model` | Adjust the transform, spin, tint or material settings of one shared model placement. Each change needs approval. |
| `studio_shot` | Prepare, reopen, render, revise, place or cancel a local shot. Check `studio_inspect` for render progress. Rendering requires a compatible Blender installation. |
| `studio_movie` | Select, seek, cut, trim, move, adjust or caption the open movie. Approve each library placement and camera cut individually. |
| `studio_undo` | Reverse the latest eligible connected edit. Check `canUndo` first. |
| `studio_disconnect` | End access for this worker. |

A `studio_shot` proposal can contain up to 48 objects and eight additional characters. Object IDs and actor IDs share a namespace. To group parts, set `parent` to the ID of an earlier object. Each additional character has its own transform and bounded motion, gesture and pose fields. An `objects` shot can include a cast without any geometric props. The review shows the cast and each nested track. Connected apps cannot choose local files, submit speech recordings or run scripts.

For a multicamera edit, read `movie.cameras`. Each entry exposes a session reference, position in the angle list and three flags. `active` and `available` describe the playhead. `master` identifies the main angle. Propose a timeline cut with `{"op":"camera","track":"t2","at":12.5,"revision":"…"}`, substituting the actual reference and current revision. A camera cut edits the selected production. It cannot switch live inputs or open device capture.

Scene and layer references belong to one connection. Pass the opaque handles unchanged. Layout changes invalidate pending proposals. Inspect again after a conflict, cancellation, timeout or reconnect. If Studio reports a partial edit, check the current picture and saved versions before continuing. A queued render may continue after disconnecting, and an operation already committed by the editor may have taken effect.

### Work with an imported model or a scan

1. Open the shot in **Edit → Animation**. Import the model or add a completed scan. In **Connected apps**, expand **Share 3D models**. Only models attached to the open editable draft appear as choices.
2. Select **Share** next to the model. A grant covers every placement of that model in the current draft and lets the client propose reuse in the same project. Up to eight models can be shared at once. View-only clients can read their metadata. Other clients still need approval for each change.
3. Ask the client to inspect the project and adjust one placement. A useful instruction is “Turn the shared model 30 degrees around Z. Keep the camera, cast and other props as they are.” Review the original and proposed values. **Allow once** changes the draft. Use **Undo** before other edits to restore it.
4. Select **Stop** on the shared model, or **Stop sharing** during review, to revoke its grant. Closing the draft clears placement references. The grant remains available for approved reuse until you stop sharing, switch projects, disconnect or the session expires. Revocation cannot undo work already committed or stop queued renders.

For a client, use `studio_inspect.models` to read the dimensions, vertex and triangle counts, texture and simplification flags, plus each placement’s transform and material settings. The response omits file paths, raw asset IDs, object names, texture images, geometry buffers and source photos. Call `studio_model` with `asset`, `placement`, `revision` and only changed fields. Rotation uses XYZ degrees and spin uses turns. Reuse a grant in `studio_shot.objects` with `{"shape":"mesh","asset":"g1"}`, substituting the live reference. Studio checks the model contents again before committing a proposal. If a model changed, review the file locally and share it again.

**Animate a placement.** Inspect with the matching `asset` and `placement` to page its full transform keys. The first frame is 1. Keep an unchanged copy of the current keys. A `studio_model` proposal containing `poses` replaces that placement’s entire transform track. An empty array clears the track. Omit `poses` to leave it alone. Each object key needs the frame, XYZ position, XYZ rotation in degrees and XYZ size. Each additional actor key uses a single `scale` instead of size.

Use up to 120 strictly increasing keys within the shot. The optional `curve` sets how a key leads to the next one. Choose `smooth`, `linear` or `hold`. A complete turn needs an unwrapped rotation such as 360°. A separate spin adds to that movement. Body actions and gestures keep their own timing. For example, this two-key track moves a model from left to right while turning once over a 24-frame take.

```json
[
  {"frame": 1, "position": [-1, 0, 1], "rotation": [0, 0, 0], "size": [1, 1, 1], "curve": "smooth"},
  {"frame": 24, "position": [1, 0, 1], "rotation": [0, 0, 360], "size": [1, 1, 1]}
]
```

To reopen a rendered take, inspect the scene and find a media layer with a `shot` reference. Propose `studio_shot` with `op` set to `open`, that shot reference as `id`, the matching `scene` and `layer`, and the latest revision. The operator approves a new draft while the rendered layer stays in place. If the shot uses imported models, first open it in Studio and explicitly share those models. Artist files, voice guides and advanced render passes stay local.

## Revise a character

1. Open a character in **Animation**. Ask the connected app to inspect the performance. Alternatively select a scene layer marked `character` in the layout response. Studio only matches completed Studio rig renders already attached to this production.
2. Use the returned `performance.id`, scene, layer if present, and move ID for a `studio_direct` update. Supply only the fields that should change. For example, `{"gesture":{"side":"L"}}` keeps the gesture’s offset, length and strength. Set `gesture` to null to remove just that overlay.
3. Review the before and after values in Connected apps. The approval card can appear over the open animation so reviewing leaves your draft in place. A changed or closed draft invalidates the request.
4. Scrub the result before rendering. Character actions start at frame 1. Their end frame is inclusive. Gesture offsets start at 0 within the body action. Actions cannot overlap and a gesture must fit its action. The returned move IDs apply only to that performance and connection.

The character read omits model geometry, filenames, external artist files and raw take IDs. A connected client never receives a folder to browse. Each successful edit preserves unmentioned timing and pose fields. Use the latest eligible Undo while the same draft is open.

## Place media in the open movie

Add files to the production in Editing first. The connected client sees up to 120 available assets through `studio_inspect.movie.assets`. Each entry includes a temporary reference, type, duration and available dimensions. Filenames and paths stay private. Give `studio_movie` the operation `place`, an `asset` reference, an `at` time in seconds and the latest revision. Check the local media name and placement before approving the edit. Relinking or changing the project invalidates older proposals.

## Integration and verification

The desktop executable accepts `--studio-mcp` by itself. The companion `logiccut-mcp --studio` forwards stdio to its sibling desktop executable. The original mock and independent capture modes remain separate. The worker implements the [MCP stdio transport](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/stdio), [per-request discovery](https://modelcontextprotocol.io/specification/2026-07-28/server/discover) and [legacy initialization](https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle).

A single temporary local connection accepts one worker. The rendezvous descriptor is protected by Windows DPAPI on Windows and owner-only permissions on Unix. Pairing still requires operator approval. This boundary assumes a trusted OS account. Each edit needs a short-lived ticket tied to its request. Only the main desktop window can claim it. The descriptor is removed on normal shutdown. A project switch, client disconnect, cancelled request or elapsed session stops access. The activity log is session-only.

Run the Rust tests and desktop proof serially from this checkout after building both development executables.

```
cargo test --locked -p studio-app --lib studio_mcp:: -- --test-threads=1
python -B scripts/verify_studio_mcp_ui.py --exe target/debug/logiccut-studio.exe --cli target/debug/logiccut-mcp.exe
```

The Windows proof uses an isolated directory, a graphics-only compositor and a local stdio test client. It checks permissions, stale proposals, grouped insertion and undo, real output locks, disconnection, cancellation and layout at two window sizes. It does not connect a cloud account or use physical capture devices.

With a compatible Blender installation, append `--render` for a synthetic object or `--actor` for a one-second character render, linked movement edit and check that the original take stays intact. Use `--model-take` to include a locally approved synthetic model in that same character render, restore the linked original, then verify that revocation blocks a new draft while the rendered layer stays in place.

Append `--library` to build a local three-asset fixture with FFmpeg and check that only an approved, current-project item can be placed and undone. Use `--camera` to include a reviewed multicamera cut and restoration. Use `--cast` to check a proposed two-character draft with linked props. The shorter `--focused --cast --camera` path exercises the two additions without a Blender render. Use `--focused --models` for a synthetic binary PLY scan, local grant, placement approval and undo, revocation during review, a new grant and reuse in another draft. Studio also checks denial if the synthetic model changes during review. Use `--focused --poses` to cover complete actor and object keys, paged model reads and track undo without a Blender render.
