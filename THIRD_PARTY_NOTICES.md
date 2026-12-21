# Third-Party Notices

LogicCut Studio is licensed under the GNU General Public License v2.0 (or later).

## Bundled Runtime Components

The portable Windows distribution of LogicCut Studio bundles compiled runtime libraries from the OBS Project (`libobs` and core plugins) in `obs-runtime/` to provide hardware-accelerated video compositing, capture, encoding, and RTMP streaming:

- **OBS Studio / libobs**
  - License: GNU General Public License v2.0 or later (GPL-2.0-or-later)
  - Source & Upstream: https://github.com/obsproject/obs-studio
- **FFmpeg** (via libobs runtime DLLs: `avcodec`, `avformat`, `avutil`, `avfilter`, `swscale`, `swresample`)
  - License: LGPL-2.1-or-later / GPL-2.0-or-later
  - Upstream: https://ffmpeg.org/
- **x264** (`libx264`)
  - License: GPL-2.0-or-later
  - Upstream: https://www.videolan.org/developers/x264.html

## Fonts & UI Libraries

- **Inter** (SIL Open Font License 1.1)
- **Geist Mono** (SIL Open Font License 1.1)
- **Tauri 2** (Apache-2.0 / MIT)

All custom LogicCut Studio Rust crates, desktop UI, AI control layer, and branding are original work by Byron Wade.
