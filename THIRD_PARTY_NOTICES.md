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
- **Microsoft Visual C++ Runtime** (`msvcp140.dll`, `msvcp140_1.dll`, `msvcp140_2.dll`, `vcruntime140.dll`, `vcruntime140_1.dll`)
  - License: Microsoft Visual Studio 2022 license terms, distributable code. The files are unchanged.
  - Upstream: https://learn.microsoft.com/cpp/windows/latest-supported-vc-redist

## Fonts & UI Libraries

- **Inter** (SIL Open Font License 1.1)
- **Geist Mono** (SIL Open Font License 1.1)
- **Tauri 2** (Apache-2.0 / MIT)

All custom LogicCut Studio Rust crates, desktop UI, AI control layer, and branding are original work by Byron Wade.

## Three.js 0.188.0

The local viewport includes selected Three.js modules, OrbitControls, TransformControls and RoundedBoxGeometry. Build inputs and the pinned lockfile live in `scripts/viewport`. [Source and license](https://github.com/mrdoob/three.js/tree/r188).

The MIT License

Copyright © 2010-2026 three.js authors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in
all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
THE SOFTWARE.

## Desktop movie tools

The Windows preview includes the [CPython 3.14.11 embeddable package](https://www.python.org/downloads/release/python-31411/). The unmodified distribution includes its license in `bin/python/LICENSE.txt`.

[FFmpeg and FFprobe 9.1](https://www.gyan.dev/ffmpeg/builds/) are separate executables from the Gyan full Windows build. Its GPLv3 license and build details are in `licenses/FFmpeg-GPL.txt` and `licenses/FFmpeg-README.txt`. [FFmpeg source](https://ffmpeg.org/download.html).

`bin/media-tools.exe`, `bin/media-deliver.exe`, `bin/media-transcript.exe`, `bin/media-captions.exe` and `bin/media-textedit.exe` are Studio's own programs. They run the FFmpeg and FFprobe above as separate programs and use the Rust crates `serde_json`, `sha2`, `same-file`, `unicode-linebreak`, `unicode-normalization`, `unicode-width` and their dependencies, under the MIT, Apache 2.0 or Unlicense licenses.

Speech recognition is not included. `bin/media-transcript.exe` can use [faster-whisper](https://github.com/SYSTRAN/faster-whisper) and a speech model that you install yourself, under their own licenses.

Blender is a separate optional installation. See [Blender licensing](https://www.blender.org/about/license/).
