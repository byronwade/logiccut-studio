# LogicCut Studio · Windows Preview 2

Open **LogicCut Studio** from the desktop. For a separate installation, extract the entire ZIP into its own folder and run `logiccut-studio.exe` there. Keep your older folder for recovery.

## Before you start

- **Library**  Press **Win + R**, paste `%LOCALAPPDATA%\LogicCut Studio\Library` and press Enter. This folder holds Studio projects, recordings and settings for the current Windows account. Keep the original files you linked from other folders as well.
- **Upgrade**  On the first run, Studio checks for an earlier library in the current installation or a neighboring LogicCut release. If several are available, select the one you last used. A copied library is verified before it opens. Originals stay in place. Later launches use the new library. An older build still uses its old files and can create a separate, outdated edit.
- **ChatGPT**  Open **Settings** and choose **Connect ChatGPT**. You can keep editing without signing in. If Studio finds your local Codex session, **Use my existing Codex sign-in** makes an encrypted copy only after you choose it. An earlier Studio sign-in is protected and left disconnected until you choose to reconnect. Browser sign-in is another option. Signing out of Studio leaves Codex alone.

## Try a new production

1. Open **Projects** with **Ctrl + O**. Create a project for testing. **Ctrl + S** saves a version you can return to. Opening a version makes a separate working copy.
2. In **Scenes**, press **/** to insert a source. Add text with **T** or a shape with **R**. Drag layers on the canvas or use a layer’s context menu. Press **Shift + 1** to see the scenes together or **Shift + 2** to check active sources.
3. Try a local prompt such as “Add a box with the name Avery Lane”. Follow up with “Make the text black”. Review the visible result in the scene before going live.
4. Choose **Animate** on a supported layer to open **Edit**. Use the timeline to change an action or shot, preview the result and return to the scene. A quick take uses the graphics processor. Final Blender rendering requires a compatible installation.
5. Make a short **local recording** before configuring any live destinations. Stop and check the take in **Edit**. Play your export all the way through before sending it to a channel.

## If Studio needs attention

**Saving paused** means a project did not finish opening. Reopen the previous project or try the new one again. Until the project opens completely, saving stays blocked. **Retry preview** only restarts the picture. The open project stays selected.

**Recording interrupted** means Studio detected a failure. Open the recordings folder and keep any partially written file. A partial file may be unusable. If **Retry Stop** appears, resolve the reported space or file conflict and use that button to finish the same take.

**Review files** explains any settings that could not be read safely. Close other instances first. Check folder permissions and disk space, then reopen Studio. If a file is damaged, keep the original and preserved copy, and restore a verified earlier version with Studio closed. A preserved copy can contain the same damage.

## Scope

This is a Windows preview. It includes an OBS runtime, a movie worker, FFmpeg and FFprobe. Some advanced processing uses a separate LogicCut environment. Captions from speech need Python with faster-whisper and a speech model, which you install yourself. The Captions panel shows what is missing. Online assistance needs a compatible local Codex installation and an authorized account. Platform connections require their own setup. Test devices, channel routing and storage on the computer you will use before a production.

An ordinary recording contains a finished picture. Keep scene versions and original isolated sources when you need separate layers later. The feature checklist in this folder distinguishes verified workflows from work still in progress.
