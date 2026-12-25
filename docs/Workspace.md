# LogicCut Studio workspace

The default workspace uses dark gray panels, a black monitor, and a left sidebar. Studio keeps your existing preferences. To try the new arrangement, click the sliders in the title bar.

1. In **Appearance**, choose **Dark** and set **Room position** to **Left sidebar**.
2. In **Assistant**, set **Placement** to **Floating** and **Chat position** to **Automatic**.
3. In **Monitor**, choose **Black** for a blank idle monitor, or **Dusk** for the landscape. Press **Escape** to return to the workspace.

## Give the picture room

Use the six rooms on the left, or press **1–6** with focus outside a text field. **[** toggles the library and **]** toggles the assistant. Press **F** for cinema mode and **Escape** to return.

In Inputs, scenes sit above the searchable source list. Click the filter beside Sources for cameras or audio. Use **↑** and **↓** to move between sources, then **Enter** to inspect one. The eye stays in place when lock and solo controls appear. Close the inspector with **×** to return the space to the picture.

The monitor preserves the picture’s aspect ratio. Empty space around the image is black. Hover over the picture or focus the monitor to see **Guides**. Cycle through thirds, safe areas, both, and off. The rectangles sit 5% and 10% inside the image. Guides and assistant overlays stay inside the workspace and are separate from the program output.

## Build a scene

Choose **Add input** or the **+** beside Sources. Type to filter the choices and press **Enter** to open the first result. Use the arrow keys to move between options.

- **Camera or display** lists detected devices and screens. **Refresh** checks for new ones. **Microphone** opens audio inputs. **Phone camera** opens the DroidCam setup.
- Choose **Media file**, **Image**, **Text**, **Solid color**, or **Browser** to add a layer. Give it a unique name and check the destination scene before clicking **Add source**. The new layer is visible immediately in that scene.
- A solid color can be set with the swatch or a hex value. For media, choose a local file and turn on looping if needed. The inspector lets you change those choices later.
- **Advanced source settings** opens the underlying source command for other types and settings.

## Ask LogicCut

Click **Ask LogicCut**. Drag its title bar to move the floating window. Drag the lower-right grip to resize it. Before the first message the composer fits its contents. After the conversation opens, the grip adjusts height as well. Automatic placement keeps playback controls clear and uses the space beside portrait video when it fits. Choose a fixed position or drag to override it.

- **Double-click the title bar** to reset size and position. Focus the grip or move handle and press the arrow keys for precise adjustments. Hold **Shift** for larger steps.
- **+** opens suggestions. The first suggestion changes with your room. **List my scenes** runs a local query immediately. Other suggestions insert drafts. A **Local** label means Studio handled the command directly. Expand an action to see its command and result.
- Select a source or drag across the picture to include its name and region coordinates. The name in the command bar shows the current assistant selection. It can differ from the file in Edit. A region includes coordinates only. Use the × above the draft to clear the selection and keep your draft.
- Pick a model below the draft. **Enter** sends, **Shift+Enter** inserts a line. Use the account icon to check or refresh the connection.
- **Ctrl+F** in the assistant searches the current conversation. Press **Enter** or **Shift+Enter** to cycle through matches. **Reuse** inserts a previous message as a draft. **Copy** copies a reply. **Quote** adds it to your draft so you can ask a follow-up. Edit or remove the quoted text before sending.
- While LogicCut is working, use the square **Stop reply** button to cancel the response. You can already type your next draft. Actions that have finished stay in effect. An action underway may finish before the assistant stops.
- Use **−** to hide message history, the diagonal arrow to minimize to a bubble, or the panel icon to dock on the right. The × closes the assistant. Reopening keeps your draft and messages in this session.

## Keep separate conversations

Click **LogicCut** or the conversation title at the top of chat. **New chat** opens a fresh draft. Return to the list to resume an earlier chat with its draft, model and selection. The pencil renames a chat. Press **Enter** to save or **Escape** to cancel. Removing a chat takes two clicks. You can also search for **New chat** or **Session conversations** with **Ctrl+K**.

- Studio keeps up to ten conversations in memory until you close the app. Closing the floating panel keeps the session available. Wait for a reply to finish or stop it before switching.
- Previous exchanges are excluded from follow-up requests by default. Turn on **Include recent messages** for the active chat to include text from the last three completed exchanges, up to 1,400 characters per message. Use the × on the reminder above the draft to stop including them. For a single passage, use **Quote**.
- Scroll up to read earlier messages. The down arrow above your draft returns to the latest reply.

## Preview, edit and export

1. In **Edit**, choose **Open media** or use the folder button beside **Media file**. The Windows picker accepts local audio and video. You can also paste a file path. The field shows the filename and reveals the full path when focused.
2. Preview starts paused and muted. Click the picture to play or pause. With the monitor focused, press **Space** for playback and **←** or **→** to seek five seconds. Use the scrubber for fine control, or change the preview speed. **Show studio** returns to the live picture. Leaving Edit stops playback.
3. Choose a **Type of edit**, then **Prepare edit**. **Review** shows the file and what the edit will do. **Start reviewed edit** saves a new copy. **Dismiss** leaves the file as it is. **Start edit** skips the review and edits a copy right away.
4. In **Deliver**, select a recording or choose a video, select a preset and click **Queue export**. For completed jobs, use **Copy path**, **Use in Edit**, or **Use for export** where available. Expand **Job details** to inspect the worker result.

Preview uses Windows WebView2 codecs. Studio can preview files you chose in Windows and recordings or renders in its own media folders. If a pasted path needs access, choose that file with the folder button. Processing can still be available when a codec cannot play in the monitor.

## Mix and inspect

The mixer contracts when there are no inputs. Choose **Connect microphone** to add one. Drag the top edge to change the mixer height. The channels adjust to fit. Use the chevron to collapse or reopen the mixer. Filter microphones before using bulk controls. The numbered buttons control tracks 1–6. In Audio, select a microphone to see its peak history. Pause or clear the graph without changing the signal.

Common source properties have labeled controls. **Advanced settings** exposes the same draft as JSON. **Reset** discards unsaved changes. **Apply** updates the source, including other scenes sharing it.

## Personalize the workspace

Open the sliders in the title bar, or press **Ctrl+K** and search for **Appearance**. The settings sidebar groups the controls.

- **Appearance** changes the theme, accent, density, navigation position, room icons and source rows.
- **Workspace** controls the preset, panel visibility and mixer height.
- **Assistant** changes placement, size, text, tool details, and frosted or solid surfaces.
- **Monitor** changes the idle artwork, control visibility and guides.
- **Saved layouts** stores three arrangements. Save to A, B, or C. To overwrite one, press **Save** then **Replace?** within three seconds. Use **Ctrl+K** and search for **Recall workspace A** to restore it.

Saved layouts include appearance, room, panel geometry and visibility. Camera settings, credentials, output destinations and conversation text stay outside the saved layout. Recall exits cinema mode.

The shortcuts in this guide are the defaults. The keyboard icon at the bottom of the left rail shows your active bindings.

## Running the Windows build

The v1.0.0 portable release bundles its OBS runtime in `obs-runtime/`; it does not require an OBS Studio installation. WebView2 is required. The local review build and screenshot gallery described below are separate review artifacts.

On a PC with OBS Studio and WebView2 installed, open the executable directly. This build uses the local OBS runtime. Processing and export use your existing LogicCut Python environment. Model replies require the Codex runtime and a connected ChatGPT account.

The accompanying **Studio review** is an offline gallery of screenshots captured with synthetic media. Choose **More views** to see the file player, portrait layout, export and other workflows. Press **B** to compare designs, then drag the divider. The earlier layout is on the left.
