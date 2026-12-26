"""Offline movie service. One invocation owns a new Studio-created directory.

The Rust gateway authorizes each input. The worker uses only those exact paths,
never a file name or URL extracted from an imported timeline or filter text.
"""
from __future__ import annotations

import base64
import contextlib
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
import math
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import time
from fractions import Fraction

# Isolated Python (-I) excludes the script directory. Only import bundled siblings.
sys.path.insert(0, str(Path(__file__).resolve().parent))

MAX_SECONDS = 24 * 60 * 60
MAX_CLIPS = 20000
MAX_ASSETS = 4096
MAX_TRACKS = 128
MAX_INPUTS = 14
MAX_REVERSE_STORAGE = 224 * 1024 * 1024
FPS = ("24000/1001", "24", "25", "30000/1001", "30", "48", "50", "60000/1001", "60", "100", "120")
IMAGE = {"png", "bmp", "tga", "jpg", "jpeg", "tif", "tiff", "webp", "exr", "dpx", "avif"}
VIDEO = {"mp4", "m4v", "mov", "mkv", "webm", "avi", "mpg", "mpeg", "m2v", "mxf", "m2ts", "ts", "mts", "flv", "ogv", "3gp", "gif", "vob", "dv", "wmv"}
AUDIO = {"mp3", "mp2", "flac", "aif", "aiff", "wav", "m4a", "aac", "ogg", "opus", "weba", "wma", "ac3", "caf", "dts", "mka", "alac"}
PROJECT = {"prproj", "xml", "fcpxml", "lcmovie", "srt", "vtt"}
DEMUX = "mov,mp4,m4a,3gp,3g2,mj2,matroska,webm,avi,mpeg,mpegvideo,mxf,mpegts,mpegtsraw,flv,ogg,dv,gif,asf,aac,mp3,wav,flac,aiff,ac3,dts,caf,image2,jpeg_pipe,png_pipe,webp_pipe,tiff_pipe,bmp_pipe,exr_pipe,dpx_pipe"
CREATE = getattr(subprocess, "CREATE_NO_WINDOW", 0)
FFMPEG = os.environ.get("STUDIO_FFMPEG") or "ffmpeg"
FFPROBE = os.environ.get("STUDIO_FFPROBE") or "ffprobe"


class MovieError(Exception):
    """A bounded error that can be shown in the editor."""


def require(test, message):
    if not test:
        raise MovieError(message)


def num(value, low, high, name="value"):
    require(type(value) in (int, float) and math.isfinite(value) and low <= value <= high,
            f"Choose a {name} between {low} and {high}.")
    return value


def integer(value, low, high, name="frame"):
    require(type(value) is int, f"Choose a whole number for {name}.")
    return num(value, low, high, name)


def number(value, fallback=0):
    try:
        value = float(value)
        return value if math.isfinite(value) else fallback
    except (ValueError, TypeError):
        return fallback


def safe_id(value):
    require(isinstance(value, str) and re.fullmatch(r"[\w-]{1,96}", value, re.ASCII), "Choose a valid item.")
    return value


def stamp(value):
    return f"{float(value):.10f}".rstrip("0").rstrip(".") or "0"


def local(path, extensions):
    require(isinstance(path, str) and not path.startswith(("//", "\\\\")) and not any(ord(c) < 32 for c in path),
            "Choose a local file.")
    p = Path(path)
    require(p.is_absolute() and ".." not in p.parts and p.suffix.lower()[1:] in extensions,
            "Choose a supported local file.")
    try:
        target = p.resolve(strict=True)
        require(target.is_file() and target.suffix.lower() == p.suffix.lower() and not str(target).startswith(("//", "\\\\")),
                "Choose an ordinary file on a local drive.")
        return target
    except OSError as exc:
        raise MovieError("Relink this file in the media library.") from exc


def run(cmd, timeout=20, *, binary=False):
    try:
        out = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, stdin=subprocess.DEVNULL,
                             timeout=timeout, creationflags=CREATE)
    except FileNotFoundError as exc:
        raise MovieError("Install FFmpeg and FFprobe to use local media tools.") from exc
    except subprocess.TimeoutExpired as exc:
        raise MovieError("The media tool took too long. Try a shorter range.") from exc
    if out.returncode:
        print(out.stderr[-1200:].decode("utf-8", "replace"), file=sys.stderr)
        raise MovieError("Studio could not decode this file. Try a different copy or codec.")
    return out.stdout if binary else out.stdout.decode("utf-8", "replace")


def guard(path, still=False, rate="25"):
    result = ["-protocol_whitelist", "file,pipe", "-format_whitelist", DEMUX, "-threads", "1"]
    if still:
        result += ["-f", "image2", "-pattern_type", "none", "-loop", "1", "-framerate", str(rate)]
    return result


def probe(path):
    data = run([FFPROBE, "-v", "error", *guard(path), "-show_entries",
                "format=duration,start_time,format_name:stream=index,codec_type,codec_name,width,height,pix_fmt,avg_frame_rate,r_frame_rate,duration,channels,channel_layout,sample_rate,nb_frames,color_transfer,color_space,sample_aspect_ratio,start_time:stream_disposition=attached_pic:stream_side_data=rotation:stream_tags=language,timecode",
                "-of", "json", str(path)])
    info = json.loads(data)
    video = next((s for s in info.get("streams", []) if s.get("codec_type") == "video"
                  and not s.get("disposition", {}).get("attached_pic")), {})
    audio = [s for s in info.get("streams", []) if s.get("codec_type") == "audio"]
    require(video or audio, "No playable picture or sound in this file.")
    width, height = int(video.get("width", 0)), int(video.get("height", 0))
    rotation = next((s["rotation"] for s in video.get("side_data_list", []) if "rotation" in s), 0)
    if abs(rotation) % 180 == 90:
        width, height = height, width
    require(width <= 16384 and height <= 16384 and width * height <= 8192 * 8192, "Use an image up to 64 megapixels.")
    require(len(audio) <= 64, "Select a file with 64 or fewer audio streams.")
    kind = ("image" if path.suffix.lower()[1:] in IMAGE else "video") if video else "audio"
    fmt = info["format"]
    duration = max(number(fmt.get("duration")), number(video.get("duration")), *(number(s.get("duration")) for s in audio))
    if kind == "image":
        duration = 5
    require(0 < duration <= MAX_SECONDS, "Choose a playable file of up to 24 hours.")
    try:
        rate = Fraction(video.get("avg_frame_rate", "0"))
        if rate <= 0:
            rate = Fraction(video.get("r_frame_rate", "0"))
    except (ValueError, ZeroDivisionError):
        rate = Fraction(0)
    pixel = video.get("pix_fmt", "")
    return {"kind": kind, "duration": duration, "width": width, "height": height,
            "timecode": video.get("tags", {}).get("timecode", "")[:40],
            "fps": str(rate) if rate else "", "nativeRate": video.get("r_frame_rate",""),
            "frames": int(number(video.get("nb_frames"))),
            "color": video.get("color_space", ""), "transfer": video.get("color_transfer", ""),
            "pixel": pixel, "format": fmt.get("format_name", "").split(",")[0],
            "alpha": pixel.startswith(("rgba", "bgra", "abgr", "argb", "yuva", "gbrap", "ya", "pal8")),
            "codec": video.get("codec_name", audio[0].get("codec_name", "") if audio else ""),
            "audio": [{"codec": s.get("codec_name", ""), "channels": int(number(s.get("channels"))),
                       "rate": int(number(s.get("sample_rate"))), "language": s.get("tags", {}).get("language", "")[:16],
                       "duration": number(s.get("duration"), duration),
                       "start": number(s.get("start_time")) - number(fmt.get("start_time"))} for s in audio],
            "size": path.stat().st_size, "modified": str(path.stat().st_mtime_ns)}


def thumbnail(path, meta):
    if meta["kind"] == "audio":
        return ""
    cmd = [FFMPEG, "-nostdin", "-loglevel", "error", "-filter_threads", "1", *guard(path)]
    if meta["kind"] == "video":
        cmd += ["-ss", stamp(min(2, meta["duration"] * 0.12))]
    cmd += ["-i", str(path), "-map", "0:V:0", "-an", "-sn", "-dn", "-vf",
            "scale=240:136:force_original_aspect_ratio=decrease:force_divisible_by=2",
            "-frames:v", "1", "-threads", "1", "-q:v", "5", "-c:v", "mjpeg", "-f", "image2pipe", "pipe:1"]
    with contextlib.suppress(MovieError):
        image = run(cmd, timeout=10, binary=True)
        if 0 < len(image) < 64000:
            return "data:image/jpeg;base64," + base64.b64encode(image).decode("ascii")
    return ""


def inspect(entries):
    require(isinstance(entries, list) and 1 <= len(entries) <= 32, "Inspect up to 32 items at once.")
    result = []
    for e in entries:
        tag = safe_id(e["id"])
        try:
            path = local(e["path"], IMAGE | VIDEO | AUDIO)
            meta = probe(path)
            row = {"id": tag, **meta}
            if e.get("thumb", True):
                row["thumb"] = thumbnail(path, meta)
        except MovieError as exc:
            row = {"id": tag, "error": str(exc)}
        result.append(row)
    return {"entries": result}


def filmstrip(entry):
    """Sample only the requested frames. One seek and one decoder at a time."""
    positions = entry.get("positions")
    require(isinstance(positions, list) and 1 <= len(positions) <= 16, "Choose up to 16 filmstrip frames.")
    values = [num(n, 0, MAX_SECONDS, "sample time") for n in positions]
    frame = entry.get("frame") is True
    path = local(entry["path"], VIDEO | IMAGE if frame else VIDEO)
    info = probe(path)
    require(info["kind"] == "video" or (frame and info["kind"] == "image"), "Choose an image or a video clip.")
    fps = None
    try:
        native = Fraction(info["nativeRate"])
        if 1 <= native <= 240 and native == Fraction(info["fps"]):
            fps = float(native)
    except (ValueError, ZeroDivisionError):
        pass
    # Quantize and deduplicate against the same source clock as the renderer.
    # Decode neighboring thumbnails together without opening spare decoders.
    points = []
    for pos in values:
        seek = min(pos, max(0, info["duration"] - (1 / fps if fps else .001)))
        points.append(math.floor(seek * fps + 1e-5) if fps else seek)
    if frame:
        require(len(points) == 1, "Choose one playhead frame.")
        # Keep alpha while editing a flattened animation plate, including
        # QuickTime ProRes 4444 with an embedded transparent background.
        seek = max(0, points[0] / fps - .0011) if fps else points[0]
        still = info["kind"] == "image"
        cmd = [FFMPEG, "-nostdin", "-loglevel", "error", "-filter_threads", "1", *guard(path, still)]
        if not still and seek:
            cmd += ["-ss", stamp(seek)]
        width, height = min(info["width"], 1280), min(info["height"], 720)
        require(width > 0 and height > 0, "This picture has no dimensions.")
        filt = f"scale={width}:{height}:force_original_aspect_ratio=decrease:flags=bicubic,format=rgba"
        cmd += ["-i", str(path), "-map", "0:V:0", "-an", "-dn", "-sn", "-vf", filt,
                "-frames:v", "1", "-threads", "1", "-c:v", "png", "-compression_level", "2",
                "-f", "image2pipe", "pipe:1"]
        blob = run(cmd, timeout=8, binary=True)
        require(blob.startswith(b"\x89PNG\r\n\x1a\n") and len(blob) < 3900000, "This frame could not be previewed.")
        return {"samples": ["data:image/png;base64," + base64.b64encode(blob).decode("ascii")]}
    pixel_budget = 140_000_000 // max(1, info["width"] * info["height"])
    span = max(1, min(480, pixel_budget, int((fps or 1) * 10)))
    groups = []
    for point in sorted(set(points)):
        if groups and fps and point - groups[-1][0] < span:
            groups[-1].append(point)
        else:
            groups.append([point])
    deadline = time.monotonic() + 12
    result = {}
    for group in groups:
        if time.monotonic() >= deadline:
            break
        seek = max(0, group[0] / fps - .0011) if fps else group[0]
        filt = "scale=144:80:force_original_aspect_ratio=decrease:force_divisible_by=2"
        if len(group) > 1:
            selected = "+".join(f"eq(n,{p-group[0]})" for p in group)
            filt = f"select='{selected}',{filt}"
        period = (group[-1] - group[0] + 2) / fps if fps else 2
        cmd = [FFMPEG, "-nostdin", "-loglevel", "error", "-filter_threads", "1", *guard(path),
               "-ss", stamp(seek), "-t", stamp(period), "-i", str(path), "-map", "0:V:0", "-an", "-dn", "-sn",
               "-vf", filt, "-fps_mode", "passthrough", "-frames:v", str(len(group)), "-threads", "1",
               "-q:v", "7", "-c:v", "mjpeg", "-f", "image2pipe", "pipe:1"]
        with contextlib.suppress(MovieError):
            blob = run(cmd, timeout=4, binary=True)
            # Adjacent SOI / EOI markers delimit our own freshly encoded MJPEG.
            if blob.startswith(b"\xff\xd8") and blob.endswith(b"\xff\xd9"):
                for point, segment in zip(group, blob[2:-2].split(b"\xff\xd9\xff\xd8")):
                    image = b"\xff\xd8" + segment + b"\xff\xd9"
                    if len(image) < 24576:
                        result[point] = "data:image/jpeg;base64," + base64.b64encode(image).decode("ascii")
    samples = [result.get(p, "") for p in points]
    return {"samples": samples}


def wave(entry):
    path = local(entry["path"], IMAGE | VIDEO | AUDIO)
    duration = num(entry["duration"], .001, MAX_SECONDS, "duration")
    index = integer(entry.get("stream", 0), 0, 63, "audio stream")
    detail = entry.get("window")
    # astats returns one maximum per bin, so no decoded PCM is sent to the UI.
    # Full-file thumbnails and pause review have different precision budgets.
    seek = []
    if detail is not None:
        require(isinstance(detail, dict), "Choose a valid pause review range.")
        start = num(detail.get("start"), 0, duration, "review start")
        span = num(detail.get("duration"), .001, min(duration + .001 - start, 7200), "review duration")
        step = max(120, math.ceil(span * 12000 / 120000))
        if start:
            seek = ["-ss", stamp(start)]
    else:
        start, span = 0, duration
        step = min(240000, max(32, math.ceil(duration * 12000 / 4096)))
    filt = (f"aresample=12000:async=1:first_pts=0,asetnsamples=n={step}:p=1,"
            "astats=metadata=1:reset=1:measure_overall=Peak_level:measure_perchannel=none,"
            "ametadata=print:key=lavfi.astats.Overall.Peak_level:file=-")
    text = run([FFMPEG, "-nostdin", "-loglevel", "error", "-filter_threads", "1", *guard(path),
                *seek, "-t", stamp(span), "-i", str(path), "-map", f"0:a:{index}", "-vn", "-dn",
                "-sn", "-af", filt, "-f", "null", "-"], timeout=90)
    values = [int(max(0, min(255, 255 * (1 + number(line.split("=")[1], -72) / 72))))
              for line in text.splitlines() if line.startswith("lavfi.astats.Overall.Peak_level=")]
    count = math.ceil(span * 12000 / step)
    if detail is not None:
        require(values, "No audio samples were decoded in the selected range.")
        peaks = values[:count]
    else:
        peaks = (values + [0] * count)[:count]
    return {"peaks": peaks, "start": start, "bin": step / 12000, "duration": span}


# name, extension, video encoder, audio encoder, pixel format, video and audio options.
# Options here are fixed. Neither presets nor user-facing fields become arbitrary filter text.
PROFILES = {
    "web": ("MP4 · H.264", "mp4", "libx264", "aac", "yuv420p", "-crf 17 -preset fast -movflags +faststart", "-b:a 256k"),
    "hevc": ("MP4 · HEVC 10-bit", "mp4", "libx265", "aac", "yuv420p10le", "-crf 18 -preset fast -x265-params pools=2:frame-threads=2:log-level=error -tag:v hvc1 -movflags +faststart", "-b:a 256k"),
    "av1": ("MP4 · AV1", "mp4", "libsvtav1", "aac", "yuv420p10le", "-crf 25 -preset 8 -svtav1-params lp=2 -movflags +faststart", "-b:a 256k"),
    "vp9": ("WebM · VP9", "webm", "libvpx-vp9", "libopus", "yuv420p", "-crf 24 -b:v 0 -row-mt 1 -cpu-used 4", "-b:a 192k"),
    "mkv": ("Matroska · H.264", "mkv", "libx264", "aac", "yuv420p", "-crf 17 -preset fast", "-b:a 256k"),
    "quicktime": ("QuickTime · H.264", "mov", "libx264", "pcm_s24le", "yuv420p", "-crf 17 -preset fast -movflags +faststart", ""),
    "prores": ("ProRes 422 HQ", "mov", "prores_ks", "pcm_s24le", "yuv422p10le", "-profile:v 3 -vendor apl0", ""),
    "alpha": ("ProRes 4444 · alpha", "mov", "prores_ks", "pcm_s24le", "yuva444p10le", "-profile:v 4 -alpha_bits 16", ""),
    "dnx": ("DNxHR HQX", "mov", "dnxhd", "pcm_s24le", "yuv422p10le", "-profile:v dnxhr_hqx", ""),
    "lossless": ("FFV1 · lossless", "mkv", "ffv1", "pcm_s24le", "yuva444p10le", "-level 3 -coder 1 -context 1 -slicecrc 1", ""),
    "transport": ("MPEG transport · H.264", "ts", "libx264", "aac", "yuv420p", "-crf 17 -preset fast", "-b:a 256k"),
    "archive": ("AVI · Motion JPEG", "avi", "mjpeg", "pcm_s16le", "yuvj422p", "-q:v 2", ""),
    "gif": ("GIF · animated", "gif", "gif", "", "pal8", "-loop 0", ""),
    "webp": ("WebP · animated", "webp", "libwebp_anim", "", "bgra", "-quality 88 -loop 0", ""),
    "wav": ("WAV · PCM 24-bit", "wav", "", "pcm_s24le", "", "", "-rf64 auto"),
    "flac": ("FLAC · lossless", "flac", "", "flac", "", "", "-compression_level 8 -sample_fmt s32"),
    "aiff": ("AIFF · PCM 24-bit", "aiff", "", "pcm_s24be", "", "", ""),
    "mp3": ("MP3 · 320 kbps", "mp3", "", "libmp3lame", "", "", "-b:a 320k"),
    "m4a": ("M4A · AAC", "m4a", "", "aac", "", "", "-b:a 256k"),
    "opus": ("Opus · 192 kbps", "opus", "", "libopus", "", "", "-b:a 192k"),
    "ogg": ("Ogg · Vorbis", "ogg", "", "libvorbis", "", "", "-q:a 8"),
    "aac": ("AAC · ADTS", "aac", "", "aac", "", "", "-b:a 256k"),
    "png": ("PNG · one frame", "png", "png", "", "rgba", "-frames:v 1 -update 1", ""),
    "jpg": ("JPEG · one frame", "jpg", "mjpeg", "", "yuvj444p", "-frames:v 1 -update 1 -q:v 2", ""),
    "tiff": ("TIFF · one frame", "tiff", "tiff", "", "rgba64le", "-frames:v 1 -update 1 -compression_algo deflate", ""),
    "prores_proxy": ("ProRes 422 Proxy", "mov", "prores_ks", "pcm_s24le", "yuv422p10le", "-profile:v 0", ""),
    "prores_lt": ("ProRes 422 LT", "mov", "prores_ks", "pcm_s24le", "yuv422p10le", "-profile:v 1", ""),
    "prores_422": ("ProRes 422", "mov", "prores_ks", "pcm_s24le", "yuv422p10le", "-profile:v 2", ""),
    "prores_xq": ("ProRes 4444 XQ · alpha", "mov", "prores_ks", "pcm_s24le", "yuva444p10le", "-profile:v 5 -alpha_bits 16", ""),
    "dnx_lb": ("DNxHR LB", "mov", "dnxhd", "pcm_s24le", "yuv422p", "-profile:v dnxhr_lb", ""),
    "dnx_sq": ("DNxHR SQ", "mov", "dnxhd", "pcm_s24le", "yuv422p", "-profile:v dnxhr_sq", ""),
    "dnx_hq": ("DNxHR HQ", "mov", "dnxhd", "pcm_s24le", "yuv422p", "-profile:v dnxhr_hq", ""),
    "dnx_444": ("DNxHR 444", "mov", "dnxhd", "pcm_s24le", "yuv444p10le", "-profile:v dnxhr_444", ""),
    "cineform": ("GoPro CineForm HD", "mov", "cfhd", "pcm_s24le", "yuv422p10le", "-quality 4", ""),
    "cineform_alpha": ("CineForm 4:4:4 · alpha", "mov", "cfhd", "pcm_s24le", "gbrap12le", "-quality 4", ""),
    "utvideo": ("Ut Video · lossless alpha", "avi", "utvideo", "pcm_s24le", "gbrap", "", ""),
    "v210": ("Uncompressed 10-bit 4:2:2", "mov", "v210", "pcm_s24le", "yuv422p10le", "", ""),
    "qtrle": ("QuickTime Animation · alpha", "mov", "qtrle", "pcm_s24le", "argb", "", ""),
    "png_movie": ("QuickTime PNG · alpha", "mov", "png", "pcm_s24le", "rgba", "-compression_level 4", ""),
    "rgb": ("H.264 RGB · lossless", "mkv", "libx264rgb", "flac", "rgb24", "-crf 0 -preset fast", "-sample_fmt s32"),
    "av1_web": ("WebM · AV1", "webm", "libaom-av1", "libopus", "yuv420p", "-crf 26 -b:v 0 -cpu-used 6 -row-mt 1", "-b:a 192k"),
    "vp8": ("WebM · VP8", "webm", "libvpx", "libvorbis", "yuv420p", "-crf 9 -b:v 8M -deadline good -cpu-used 4", "-q:a 7"),
    "wav_16": ("WAV · PCM 16-bit", "wav", "", "pcm_s16le", "", "", "-rf64 auto"),
    "wav_float": ("WAV · 32-bit float", "wav", "", "pcm_f32le", "", "", "-rf64 auto"),
    "alac": ("Apple Lossless · M4A", "m4a", "", "alac", "", "", "-sample_fmt s32p"),
    "caf": ("Core Audio · 32-bit float", "caf", "", "pcm_f32le", "", "", ""),
    "mp2": ("MPEG Layer II · 256 kbps", "mp2", "", "mp2", "", "", "-b:a 256k"),
    "ac3": ("AC-3 · 256 kbps", "ac3", "", "ac3", "", "", "-b:a 256k"),
    "exr": ("OpenEXR · half float", "exr", "exr", "", "gbrapf32le", "-frames:v 1 -update 1 -format half -compression zip1", ""),
    "dpx": ("DPX · RGB 16-bit", "dpx", "dpx", "", "rgb48be", "-frames:v 1 -update 1", ""),
    "tga": ("Targa · RGBA", "tga", "targa", "", "bgra", "-frames:v 1 -update 1", ""),
    "bmp": ("Bitmap · RGB", "bmp", "bmp", "", "bgr24", "-frames:v 1 -update 1", ""),
    "webp_still": ("WebP · lossless frame", "webp", "libwebp", "", "bgra", "-lossless 1 -frames:v 1", ""),
    "avif": ("AVIF · one frame", "avif", "libaom-av1", "", "yuv444p10le", "-frames:v 1 -still-picture 1 -crf 15 -cpu-used 6", ""),
}
STILLS = {"png", "jpg", "tiff", "exr", "dpx", "tga", "bmp", "webp_still", "avif"}
TRANSPARENT = {"alpha", "prores_xq", "cineform_alpha", "utvideo", "lossless", "qtrle", "png_movie", "webp", "webp_still", "png", "tiff", "tga", "exr"}
DNX = {"dnx", "dnx_lb", "dnx_sq", "dnx_hq", "dnx_444"}
MASTERS = DNX | {"prores", "prores_lt", "prores_proxy", "prores_422", "alpha", "prores_xq",
                  "cineform", "cineform_alpha", "utvideo", "v210", "png_movie", "qtrle", "rgb", "lossless", "archive"}
LOOPS = {"gif", "webp"}
# GIF counts time in hundredths of a second, and players slow down frames shorter than two of them.
LOOP_FPS = "50"
PALETTE = "palettegen=stats_mode=diff:reserve_transparent=0"
USE_PALETTE = "paletteuse=dither=sierra2_4a"
CINEFORM = {"cineform", "cineform_alpha"}
# JPEG and VP8 readers assume this older color matrix, whatever the rest of the edit uses.
BT601 = {"jpg", "archive", "vp8"}
MATRICES = {"bt709", "smpte170m", "bt470bg", "bt2020nc"}
HDR = {"smpte2084", "arib-std-b67"}
# Shown first in the export list, in this order. Everything else is one step further away.
COMMON = ("web", "hevc", "av1", "vp9", "quicktime", "gif", "prores", "alpha", "dnx", "lossless",
          "wav", "mp3", "m4a", "flac", "png", "jpg", "tiff")
# What each format is for, in plain words.
ABOUT = {
    "web": "Plays almost everywhere. The best choice for YouTube, Twitch, phones and sharing.",
    "hevc": "Smaller files than H.264 at similar quality. Some older devices and browsers cannot play it.",
    "av1": "The smallest files for modern browsers and YouTube. Slower to make.",
    "vp9": "For websites and browsers. Many phones and TVs prefer MP4.",
    "quicktime": "H.264 picture with uncompressed sound, for Mac and editing apps.",
    "mkv": "H.264 in an open container. Handy for media players and archives.",
    "transport": "H.264 in a stream file, for broadcast tools and joining parts.",
    "gif": "A short silent loop with up to 256 colors. Works in chats and documents.",
    "webp": "A short silent loop with better color than GIF. Can keep transparency.",
    "av1_web": "AV1 for websites, with Opus sound. Slow to make.",
    "vp8": "An older web format for browsers and tools that cannot read VP9.",
    "prores": "A high-quality master for Premiere, Final Cut and Resolve. Large files.",
    "alpha": "ProRes with transparency, for titles and graphics placed over other video.",
    "dnx": "A 10-bit high-quality master, often used with Avid and Resolve. Large files.",
    "lossless": "No compression loss, with transparency. For archives. Few editing apps open it.",
    "archive": "Motion JPEG for older software. Large files with some compression.",
    "prores_proxy": "The smallest ProRes. For rough cuts, not for finished work.",
    "prores_lt": "A lighter ProRes that saves space while editing.",
    "prores_422": "Standard ProRes for editing and handoff. Smaller than 422 HQ.",
    "prores_xq": "The highest-quality ProRes, with transparency. Very large files.",
    "dnx_lb": "A small 8-bit DNxHR for offline editing. Not for finished work.",
    "dnx_sq": "A standard 8-bit DNxHR for everyday editing.",
    "dnx_hq": "A high-quality 8-bit DNxHR master.",
    "dnx_444": "A 10-bit DNxHR with full color detail. Very large files.",
    "cineform": "A 10-bit editing format for Premiere and Resolve. The width must divide by 16.",
    "cineform_alpha": "CineForm with full color detail and transparency. The width must divide by 16.",
    "utvideo": "Lossless 8-bit compression with transparency, for Windows editing apps with Ut Video installed.",
    "v210": "Uncompressed 10-bit picture for broadcast and finishing systems. Enormous files.",
    "qtrle": "The older QuickTime Animation format, with transparency. Best for simple graphics.",
    "png_movie": "Every frame as a lossless PNG, with transparency. Large files.",
    "rgb": "H.264 in 8-bit RGB with no compression loss. For screen work and archives. Few players open it.",
    "wav": "Uncompressed 24-bit sound. Opens in every audio and video editor.",
    "mp3": "A small file that plays everywhere. Good for podcasts and sharing.",
    "m4a": "Clearer than MP3 at the same size. Good for phones and Apple devices.",
    "flac": "No compression loss, and smaller than WAV. Good for archives.",
    "aiff": "Uncompressed 24-bit sound, often used on a Mac.",
    "opus": "Very good sound in a small file, for web and chat apps.",
    "ogg": "An open format used by games and some web tools.",
    "aac": "A bare AAC stream, for broadcast tools. Choose M4A for normal listening.",
    "wav_16": "Uncompressed 16-bit sound, for tools that cannot read 24-bit files.",
    "wav_float": "Extra headroom for mixing in another audio app.",
    "alac": "Apple's lossless format. Smaller than WAV with no compression loss.",
    "caf": "Apple's Core Audio file, for Logic and other Mac apps.",
    "mp2": "An older broadcast sound format.",
    "ac3": "Stereo Dolby Digital sound, for discs and home theater equipment.",
    "png": "A sharp still with transparency. Good for thumbnails and graphics.",
    "jpg": "A small still for the web. No transparency.",
    "tiff": "A 16-bit still with transparency, for print and photo editing.",
    "exr": "Linear light with premultiplied transparency, for compositing in Nuke, Blender or After Effects.",
    "dpx": "A 16-bit film frame in display color, for finishing systems.",
    "tga": "An 8-bit still with transparency, for games and older graphics tools.",
    "bmp": "An uncompressed 8-bit still for older Windows tools.",
    "webp_still": "A small still with no compression loss and transparency, for websites.",
    "avif": "A very small still for modern browsers.",
}
MUXERS = {"ts": "mpegts", "mkv": "matroska", "m4a": "ipod", "aac": "adts"}
SAMPLES = (44100, 48000, 96000)
RATE_LOCKED = {"libopus"}
CD_OR_VIDEO = {"libmp3lame", "mp2", "ac3", "libvorbis", "aac"}
INTERNAL = {
    "_preview": ("Timeline preview", "mp4", "libx264", "aac", "yuv420p", "-crf 18 -preset veryfast -movflags +faststart", "-b:a 192k"),
    "_chunk": ("Render part", "nut", "ffv1", "pcm_f32le", "yuva444p10le", "-level 3 -slicecrc 1", ""),
}


def muxer(key):
    ext = PROFILES[key][1]
    return "image2" if key in STILLS and ext not in {"webp", "avif"} else MUXERS.get(ext, ext)


def audio_rates(encoder):
    if not encoder:
        return ()
    if encoder in RATE_LOCKED:
        return (48000,)
    if encoder in CD_OR_VIDEO:
        return SAMPLES[:2]
    return SAMPLES


def inventory(tool=run):
    # These lists are local build capabilities. Never execute codec names
    # returned by FFmpeg or accept arbitrary arguments from a movie.
    commands = {
        "encoder": ("-encoders", r"^[ \t]*[VA][A-Z.]{5}[ \t]+([\w-]+)"),
        "muxer": ("-muxers", r"^[ \t]*E[ \t]+([\w,.-]+)"),
        "pixel format": ("-pix_fmts", r"^[ \t]*[I.][O.][H.][P.][B.][ \t]+([\w]+)"),
        "filter": ("-filters", r"^[ \t]*[TSC.]{2,3}[ \t]+([\w]+)[ \t]+"),
    }
    # FFmpeg can take seconds to start on a busy computer, so ask everything at once.
    with ThreadPoolExecutor(len(commands)) as pool:
        texts = pool.map(lambda c: tool([FFMPEG, "-nostdin", "-hide_banner", c[0]]), commands.values())
        report = {}
        for (kind, (_, pattern)), text in zip(commands.items(), texts):
            tokens = re.findall(pattern, text, re.MULTILINE)
            report[kind] = {name for row in tokens for name in row.split(",")}
            require(report[kind], "Could not read FFmpeg’s list of available " + kind + "s.")
    return report


def filters_available():
    text = run([FFMPEG, "-nostdin", "-hide_banner", "-filters"], 60)
    return set(re.findall(r"^[ \t]*[TSC.]{2,3}[ \t]+([\w]+)[ \t]+", text, re.MULTILINE))


def to_standard(info):
    """Tone-map PQ or HLG footage to BT.709. Without this it looks flat and washed out."""
    matrix = info["color"] if info["color"] in ("bt2020nc", "bt2020c", "bt709") else "bt2020nc"
    pixels = "gbrapf32le" if info["alpha"] else "gbrpf32le"
    return [f"zscale=tin={info['transfer']}:min={matrix}:pin=bt2020:t=linear:p=bt709:m=gbr:r=pc:npl=100", f"format={pixels}",
            "tonemap=tonemap=hable:desat=0", "zscale=t=bt709:p=bt709:m=bt709:r=tv",
            "format=yuva444p10le" if info["alpha"] else "format=yuv444p10le"]


def describe(key, support):
    title, ext, video, audio, pixels, _, _ = PROFILES[key]
    required = [("encoder", video), ("encoder", audio), ("muxer", muxer(key)), ("pixel format", pixels)]
    filters = []
    if video:
        filters += ["color", "format", "scale", "trim", "settb", "setpts", "overlay", "tpad", "fps"]
    if key == "exr":
        filters += ["geq"]
    if key == "gif":
        filters += ["palettegen", "paletteuse"]
    if audio:
        filters += ["anullsrc", "atrim", "aformat", "amix", "apad", "aresample", "volume", "asetpts"]
    required += [("filter", f) for f in filters]
    missing = [kind + " " + name for kind, name in required if name and name not in support[kind]]
    group = ("still" if key in STILLS else "sound" if not video else "finish" if key in MASTERS else "watch")
    minimum = [256, 120] if key in DNX else [64, 64] if key == "av1" else [32, 32] if key == "cineform_alpha" else [48, 48] if key == "cineform" else [16, 16]
    return {"id": key, "name": title, "about": ABOUT[key], "common": key in COMMON, "ext": ext, "video": bool(video), "audio": bool(audio),
            "still": key in STILLS, "loop": key in LOOPS, "alpha": key in TRANSPARENT, "pixel": pixels,
            "group": group, "muxer": muxer(key), "vcodec": video, "acodec": audio, "minimum": minimum, "widthStep": 16 if key in CINEFORM else 2,
            "sampleRates": audio_rates(audio), "frameRates": FPS if video and key not in STILLS | LOOPS else (),
            "maxRate": int(LOOP_FPS) if key in LOOPS else 0,
            "available": not missing, "missing": missing}


def formats():
    with ThreadPoolExecutor(1) as pool:
        banner = pool.submit(run, [FFMPEG, "-version"], 60)
        support = inventory(lambda command: run(command, 60))
        version = banner.result()
    version = version.splitlines()[0].split(" Copyright")[0][:100]
    return {"profiles": [describe(key, support) for key in (*COMMON, *(k for k in PROFILES if k not in COMMON))], "version": version}


def color(s):
    require(isinstance(s, str) and re.fullmatch("#[0-9a-fA-F]{6}", s), "Choose an RGB color.")
    return "0x" + s[1:]


def entries(values, name, limit):
    require(isinstance(values, list) and len(values) <= limit, f"Limit this edit to {limit} {name}.")
    result = {}
    for item in values:
        require(isinstance(item, dict), f"Check the {name} in this sequence.")
        key = safe_id(item.get("id"))
        require(key not in result, f"Duplicate {name} in this sequence.")
        result[key] = item
    return result


def curve(points, fallback, low, high, clock, maximum):
    """An FFmpeg expression and an evaluator with identical cubic Hermite interpolation."""
    num(fallback, low, high)
    if not points:
        return stamp(fallback)
    require(isinstance(points, list) and len(points) <= 128, "Use up to 128 keys on one control.")
    pairs = [(integer(p.get("frame"), 0, maximum), num(p.get("value"), low, high)) for p in points]
    result = stamp(pairs[-1][1])
    for j in range(len(pairs) - 2, -1, -1):
        start, first = pairs[j]
        end, last = pairs[j + 1]
        require(end > start, "Move neighboring keyframes apart.")
        t = f"clip(({clock}-{start})/{end-start},0,1)"
        kind = points[j].get("ease", "linear")
        if kind == "hold":
            val = stamp(first)
        elif kind in {"smooth", "custom"}:
            # Ease values are dimensionless slopes relative to the secant.
            m = num(points[j].get("out", 0), 0, 4, "curve tangent")
            n = num(points[j+1].get("in", 0), 0, 4, "curve tangent")
            val = (f"{stamp(first)}+({stamp(last-first)})*({t}*"
                   f"({stamp(m)}+{t}*({stamp(3-2*m-n)}+{t}*({stamp(m+n-2)}))))")
        else:
            require(kind == "linear", "Choose linear, hold or smooth interpolation.")
            val = f"{stamp(first)}+({stamp(last-first)})*{t}"
        result = f"if(lt({clock},{end}),{val},{result})"
    return result


def look_filter(settings, work):
    """Match Studio's affine sRGB grade, retaining channel precision and alpha."""
    if not settings:
        return ""
    require(isinstance(settings, dict), "Check this color adjustment.")
    def value(k, lo=-1, hi=1):
        return num(settings.get(k, 0), lo, hi, k)
    chroma = 1 + value("saturation", -1, 2)
    contrast = 1 + value("contrast")
    exposure = .15 * value("exposure", -2, 2) + .5 * (1 - contrast)
    temp, tint = value("temperature"), value("tint")
    look = {"neutral": (1, 1, 1), "warm": (1, .97, .88), "cool": (.9, .98, 1)}.get(settings.get("look", "neutral"))
    require(look, "Unknown color treatment.")
    if chroma == contrast == 1 and not any((exposure, temp, tint)) and look == (1, 1, 1):
        return ""
    gains = [1 + min(0, temp) * .3 - max(0, tint) * .1, 1 - abs(tint) * .25, 1 - max(0, temp) * .3 + min(0, tint) * .1]
    table = ["LUT_3D_SIZE 2"]
    for vertex in range(8):
        rgb = [(vertex >> k) & 1 for k in range(3)]
        gray = sum(a * b for a, b in zip(rgb, (.2126, .7152, .0722)))
        table.append(" ".join(f"{g * gain * (contrast * (gray * (1-chroma) + c * chroma) + exposure):.10f}"
                              for g, gain, c in zip(gains, look, rgb)))
    text = "\n".join(table) + "\n"
    name = "grade-" + hashlib.sha256(text.encode()).hexdigest()[:24] + ".cube"
    if not (work / name).exists():
        (work / name).write_text(text, encoding="ascii")
    return f"format=gbrap16le,lut3d=file={name}:interp=trilinear"


def tempo(speed):
    # Split extreme rates to retain WSOLA processing instead of discarding samples.
    chain = []
    while speed > 2:
        chain.append("atempo=2")
        speed /= 2
    while speed < .5:
        chain.append("atempo=0.5")
        speed *= 2
    if abs(speed-1) > 1e-8:
        chain.append(f"atempo={stamp(speed)}")
    return chain


def even(size):
    return max(2, 2 * round(size / 2))


def title_font(face, text):
    # FFmpeg's direct FreeType path does not substitute glyphs automatically.
    # Prefer an installed language-specific face before using a generic family.
    names = {
        "Sans": ("segoeui.ttf", "/System/Library/Fonts/Supplemental/Arial.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"),
        "Bold": ("segoeuib.ttf", "/System/Library/Fonts/Supplemental/Arial Bold.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf"),
        "Serif": ("georgia.ttf", "/System/Library/Fonts/Supplemental/Georgia.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSerif.ttf"),
        "Mono": ("consola.ttf", "/System/Library/Fonts/SFNSMono.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf"),
    }
    labels = {"Sans": "DejaVu Sans", "Bold": "DejaVu Sans Bold", "Serif": "DejaVu Serif", "Mono": "DejaVu Sans Mono"}
    require(face in names, "Choose a supported typeface.")
    win, mac, nix = names[face]
    path = Path(os.environ.get("WINDIR", "C:/Windows")) / "Fonts" / win if os.name == "nt" else Path(mac if sys.platform == "darwin" else nix)
    matches = lambda ranges: any(lo <= ord(ch) <= hi for ch in text for lo,hi in ranges)
    family = None
    if matches([(0xAC00,0xD7AF),(0x1100,0x11FF)]):
        family = (["malgunbd.ttf" if face == "Bold" else "malgun.ttf"],"AppleSDGothicNeo.ttc","NotoSansCJK-Regular.ttc")
    elif matches([(0x3040,0x30FF)]):
        family = (["YuGothB.ttc" if face == "Bold" else "YuGothM.ttc", "msgothic.ttc"],"ヒラギノ角ゴシック W3.ttc","NotoSansCJK-Regular.ttc")
    elif matches([(0x3400,0x9FFF),(0xF900,0xFAFF)]):
        family = (["msyhbd.ttc" if face == "Bold" else "msyh.ttc","simsun.ttc"], "PingFang.ttc", "NotoSansCJK-Regular.ttc")
    elif matches([(0x900,0xDFF),(0xE00,0xE7F)]):
        family = (["Nirmala.ttf","tahoma.ttf"], "Supplemental/Arial Unicode.ttf", "NotoSansDevanagari-Regular.ttf")
    if family:
        winfiles, macfile, nixfile = family
        candidates = [Path(os.environ.get("WINDIR", "C:/Windows")) / "Fonts" / p for p in winfiles] if os.name == "nt" else [
            Path("/System/Library/Fonts")/macfile, Path("/usr/share/fonts/opentype/noto")/nixfile,
            Path("/usr/share/fonts/truetype/noto")/nixfile]
        path = next((p for p in candidates if p.is_file()),None)
        require(path, "Install a typeface for the language in this title, then export again.")
    if path.is_file() and re.fullmatch(r"[\w:/.\- ]+", path.as_posix()):
        escaped = path.as_posix().replace(":", r"\:")
        return f"fontfile='{escaped}'"
    return "font=" + labels[face]


def decimals(samples, rate=48000):
    return stamp(Fraction(samples, rate))


class Timeline:
    def __init__(self, data, paths, profile, options):
        require(data.get("format") == "logiccut.movie/1", "Open a LogicCut movie sequence.")
        self.profile = profile
        self.options = options
        self.av = {**PROFILES, **INTERNAL}[profile]
        require(isinstance(options, dict), "Review the export options.")
        self.transparent = profile in TRANSPARENT and options.get("alpha") is True
        self.rate = str(data.get("rate", "30"))
        require(self.rate in FPS, "Choose a listed frame rate.")
        self.fps = Fraction(self.rate)
        for option in ("silent", "alpha"):
            require(type(options.get(option, False)) is bool, "Review the export switches.")
        if options.get("silent"):
            require(self.av[2] and self.av[3], "Choose a video format to remove sound.")
            self.av = (*self.av[:3], "", *self.av[4:])
        self.output_rate = str(options.get("frameRate", self.rate))
        allow_change = self.av[2] and profile not in STILLS | LOOPS and profile in PROFILES
        require(self.output_rate in FPS and (allow_change or self.output_rate == self.rate),
                "Choose an available frame rate.")
        if profile in LOOPS and self.fps > Fraction(LOOP_FPS):
            self.output_rate = LOOP_FPS
        self.output_fps = Fraction(self.output_rate)
        self.output_hz = integer(options.get("sampleRate", 48000), 44100, 96000, "sample rate")
        self.channels = integer(options.get("channels", 2), 1, 2, "channels")
        if self.av[3]:
            require(self.output_hz in audio_rates(self.av[3]), "Choose a sample rate supported by this format.")
        else:
            require(self.output_hz == 48000 and self.channels == 2, "Choose a format with sound first.")
        self.base_w = integer(data["width"], 16, 8192, "width")
        self.base_h = integer(data["height"], 16, 8192, "height")
        self.w = integer(options.get("width", self.base_w), 16, 8192, "width")
        self.h = integer(options.get("height", self.base_h), 16, 8192, "height")
        require(self.w * self.h <= 8192 * 4320, "Use dimensions up to 8K.")
        near = (self.w + self.w % 2, self.h + self.h % 2)
        # A still can have any size. Most video formats store color for pairs of pixels.
        require(profile in STILLS or near == (self.w, self.h),
                f"Video needs an even width and height. Export at {near[0]} by {near[1]} instead.")
        require(abs(self.w * self.base_h - self.h * self.base_w) <= 2 * max(self.base_w, self.base_h),
                "Choose the same aspect ratio as the edit.")
        if profile in DNX:
            require(self.w >= 256 and self.h >= 120, "DNxHR needs at least 256 by 120 pixels.")
        if profile in CINEFORM:
            require(not self.w % 16, "CineForm needs a width that divides by 16, such as 1280 or 1920. Choose ProRes for this size.")
            low = 48 if profile == "cineform" else 32
            require(self.w >= low and self.h >= low, f"CineForm needs at least {low} by {low} pixels.")
        if profile == "av1":
            require(self.w >= 64 and self.h >= 64, "AV1 needs at least 64 by 64 pixels.")
        self.scale = self.w / self.base_w
        self.paths = paths
        self.assets = entries(data.get("assets", []), "media items", MAX_ASSETS)
        self.tracks = entries(data["tracks"], "tracks", MAX_TRACKS)
        self.clips = entries(data["clips"], "clips", MAX_CLIPS)
        self.frames = 0
        self.max_frames = int(MAX_SECONDS * self.fps)
        for c in self.clips.values():
            at = integer(c.get("at"), 0, self.max_frames)
            length = integer(c.get("n"), 1, self.max_frames - at, "duration")
            require(c.get("track") in self.tracks, "Reconnect this clip to a track.")
            require(c.get("kind") in ("title", "caption", "solid", "audio", "video", "image"), "Choose a supported clip type.")
            self.frames = max(self.frames, at + length)
        require(self.frames, "Place a clip or a title before exporting.")
        self.first = integer(options.get("start", 0), 0, self.frames - 1)
        self.last = integer(options.get("end", self.frames), self.first + 1, self.frames)
        if profile in STILLS:
            self.last = self.first + 1
        # A rate switch is applied once, after compositing the entire sequence.
        # Keep the original edit clock for volume ramps, cuts, bus sync and holds.
        self.output_frames = max(1, math.floor((self.last-self.first) * self.output_fps/self.fps + Fraction(1,2)))
        self.output_samples = round(self.output_hz*self.last/self.fps) - round(self.output_hz*self.first/self.fps)
        self.background = color(data.get("background", "#000000"))
        self.solo = any(t.get("solo") for t in self.tracks.values())
        self.bus = options.get("bus", "mix")
        roles = ("dialogue", "music", "sound", "picture", "title")
        require(isinstance(self.bus, str), "Choose a sound bus.")
        kind, _, bus_id = self.bus.partition(":")
        if kind == "track" and bus_id:
            require(bus_id in self.tracks, "Choose an audio track.")
            routes = {bus_id}
        elif kind == "role" and bus_id:
            require(bus_id in roles, "Choose an audio role.")
            routes = {tag for tag,t in self.tracks.items() if t.get("role") == bus_id}
        else:
            # Older project clients sent bare IDs and role names.
            require(self.bus == "mix" or self.bus in roles or self.bus in self.tracks, "Choose a sound bus.")
            routes = {tag for tag,t in self.tracks.items() if self.bus in ("mix",tag,t.get("role"))}
        self.duck = bool(data.get("duck"))
        self.limit = data.get("limiter", True) is not False
        self.final_gain = num(data.get("master", 0), -60, 18, "master level")
        self.slots = []
        for track in self.tracks.values():
            for c in sorted((x for x in self.clips.values() if x["track"] == track["id"]), key=lambda x: x["at"]):
                if not (self.first < c["at"] + c["n"] and c["at"] < self.last):
                    continue
                media = c["kind"] in ("audio", "video", "image")
                asset = self.assets.get(c.get("asset"))
                if media:
                    require(asset, "Relink this clip in the media library.")
                picture = bool(self.av[2] and c["kind"] != "audio" and not c.get("hidden") and not track.get("hidden"))
                sound = bool(self.av[3] and media and asset.get("audio") and c["kind"] != "image"
                             and not c.get("mute") and not track.get("mute") and c.get("speed", 1) != 0
                             and (not self.solo or track.get("solo"))
                             and track["id"] in routes)
                if not picture and not sound:
                    continue
                if media:
                    require(asset["id"] in self.paths, "Relink every item used by this range. Hidden or muted media can be disabled.")
                    num(c.get("src", 0), 0, MAX_SECONDS, "source time")
                    speed = num(c.get("speed", 1), 0, 8, "playback rate")
                    require(not speed or speed >= .1, "Choose a speed from 0.1 to 8.")
                    require(not c.get("reverse") or c["n"] * speed / self.fps <= 90, "Reverse up to 90 seconds of source at once.")
                    if c["kind"] != "image":
                        duration = num(asset.get("duration"), .001, MAX_SECONDS, "media duration")
                        # At high speed the final output frame can extend past
                        # the source even though its sample still starts in it.
                        first, step = c.get("src", 0), speed / self.fps
                        require(first < duration and (
                                    first + c["n"] * step <= duration + .05 or
                                    first + (c["n"] - 1) * step < duration - 1e-9),
                                "A clip extends past its source. Shorten it or relink the original.")
                    if sound:
                        integer(c.get("audioTrack", 0), 0, len(asset["audio"]) - 1, "audio stream")
                self.slots.append((track, c, asset if media else None, picture, sound))
        self.hdr = {}
        self.choose_matrix()
        if not self.av[2]:
            require(any(s[4] for s in self.slots), "No audible clips in this export. Check the selected bus and mute controls.")
        if self.profile in LOOPS:
            require((self.last-self.first) / self.fps <= 120 and (self.last-self.first) * self.w * self.h <= 300_000_000,
                    "Use a shorter range or smaller frame for animated GIF and WebP.")
        if self.profile == "_preview":
            require((self.last-self.first) / self.fps <= 60 and self.w*self.h <= 1920*1080, "Preview up to a minute in HD.")

    def find_hdr(self):
        """Read HDR labels from the files. Saved projects do not record them."""
        used = {asset["id"] for _, _, asset, picture, _ in self.slots if picture and asset and asset["kind"] == "video"
                and asset.get("color") not in MATRICES - {"bt2020nc"}}
        if not used:
            return
        with ThreadPoolExecutor(4) as pool:
            for key, info in zip(used, pool.map(lambda k: probe(self.paths[k]), used)):
                if info["transfer"] in HDR:
                    self.hdr[key] = info
        if self.hdr:
            require({"zscale", "tonemap"} <= filters_available(),
                    "This edit has HDR footage, and this FFmpeg cannot convert it. Install a full FFmpeg build, "
                    "or convert the clip to standard video first.")
            self.choose_matrix()

    def choose_matrix(self):
        # One color matrix for the whole export, so parts rendered separately match when they are joined.
        # Tagged footage carries its own through the edit. Leave it open when footage disagrees or has no label.
        # HDR footage is converted to standard HD color as it is read.
        seen = {"bt709" if asset["id"] in self.hdr else asset.get("color") for _, _, asset, picture, _ in self.slots
                if picture and asset and asset["kind"] == "video"} or {"bt709"}
        self.matrix = next(iter(seen)) if len(seen) == 1 and seen <= MATRICES else None

    def sec(self, frame):
        return stamp(frame / self.fps)

    def sample(self, frame):
        return round(48000 * frame / self.fps)

    def active(self, first, last):
        return [s for s in self.slots if first < s[1]["at"]+s[1]["n"] and s[1]["at"] < last]

    def chunks(self):
        # Keep simultaneous decoders and command-line length bounded even on long sequences.
        ranges = []
        first = self.first
        while first < self.last:
            cuts = sorted((s for s in self.active(first, self.last) if s[2]), key=lambda s: s[1]["at"])
            end = self.last
            budget = 0
            for i, slot in enumerate(cuts):
                cost = len(str(self.paths[slot[2]["id"]])) + 300
                if i >= MAX_INPUTS or budget + cost > 24000:
                    end = slot[1]["at"]
                    break
                budget += cost
            require(end > first, f"Use up to {MAX_INPUTS} simultaneous media layers. Render a group to simplify this range.")
            active = self.active(first, end)
            if len(active) > 96:
                end = sorted(active, key=lambda s: s[1]["at"])[96][1]["at"]
                require(end > first, "Composite up to 96 simultaneous layers before exporting.")
            # Reverse filters retain their full input. Budget the already sized
            # 16-bit YUVA planes and audio separately, allowing at least one
            # frame for large canvases. No input metadata controls this budget.
            earliest, frame_cost = end, 0
            for _, c, _, picture, sound in active:
                if c["at"] >= end or not c.get("reverse") or not c.get("speed", 1):
                    continue
                earliest = min(earliest, max(first, c["at"]))
                if picture and c["kind"] == "video":
                    w = even(self.scale * num(c.get("w", self.base_w), 1, 32768, "width"))
                    h = even(self.h / self.base_h * num(c.get("h", self.base_h), 1, 32768, "height"))
                    frame_cost += ((w + 31) // 32) * 32 * h * 8
                if sound:
                    frame_cost += math.ceil(48000 * 8 * c.get("speed", 1) / self.fps)
            if frame_cost:
                end = min(end, earliest + max(1, MAX_REVERSE_STORAGE // frame_cost))
            ranges.append((first, end))
            first = end
        return ranges


class Graph:
    """One bounded window. Positions and ducking are evaluated on the sequence clock."""
    def __init__(self, timeline, work, first, last):
        self.t = timeline
        self.work = work
        self.first = first
        self.last = last
        self.length = last - first
        self.samples = self.t.sample(last) - self.t.sample(first)
        self.sources = []
        self.timing = {}
        self.input_no = 0
        self.nodes = []
        self.sound = []
        self.video = None
        self.matte = None  # Transparency, kept beside the picture. See build().
        self.tb = f"{self.t.fps.denominator}/{self.t.fps.numerator}"

    def add(self, before, chain, count=1):
        names = [f"[s{len(self.nodes)}_{i}]" for i in range(count)]
        self.nodes.append(before + ",".join(s for s in chain if s) + "".join(names))
        return names[0] if count == 1 else names

    def blank(self, fill, opacity, w, h, length):
        return [f"color=c={fill}@{stamp(opacity)}:s={w}x{h}:r={self.t.rate}",
                "format=yuva444p10le", f"trim=end_frame={length}"]

    def input(self, c, asset, offset, length, sound=False):
        path = self.t.paths[asset["id"]]
        rate = c.get("speed", 1)
        still = c["kind"] == "image"
        cmd = guard(path, still, self.t.rate)
        delta = phase = native = 0
        seek = 0
        aligned = False
        origin = start_frame = 0
        if not still:
            source = c.get("src", 0)
            shift = c["n"]-length-offset if c.get("reverse") else offset
            start = source + shift * rate / self.t.fps
            if c["kind"] == "video" and asset.get("fps"):
                try:
                    f = Fraction(asset["fps"])
                    if f == Fraction(asset.get("nativeRate", "")) and 1 <= f <= 240:
                        native = f
                except (ValueError, ZeroDivisionError):
                    pass
            # CFR containers can quantize timestamps to milliseconds. Seek just
            # before the correct picture, then trim sound on its own sample clock.
            if native:
                start_frame = math.floor(start*native + .00001)
                picture_start = float(start_frame/native)
                phase = max(0, float(start) - picture_start)
                seek = max(0, picture_start - min(.0011, .25 / float(native)))
            else:
                seek = start
            if sound and asset.get("format") == "matroska" and (native or c["kind"] == "audio"):
                # Matroska assigns millisecond timestamps even to sample-aligned
                # packets. Input-side accurate seek can drop a few dozen samples
                # or insert silence. Decode from an earlier keyframe and trim
                # on the source packet clock instead, using one decoder per clip.
                stream = asset["audio"][c.get("audioTrack", 0)]
                codec = str(stream.get("codec", ""))
                if stream.get("rate") == 48000 and (codec.startswith("pcm_") or codec in ("aac", "flac")):
                    aligned = True
                    origin = round(number(stream.get("start"))*48000)
                    seek = max(0, math.floor(float(start)*10)-4)/10
            delta = max(0, float(start-seek))
            if seek > .000001:
                cmd += ["-ss", stamp(seek)]
                if aligned:
                    cmd += ["-noaccurate_seek"]
        self.timing[self.input_no] = (delta, phase, native, aligned, float(seek), start_frame, origin)
        # With -noaccurate_seek, input -t counts from the preceding keyframe.
        # Keep the entire possible pre-roll. Both trim filters stop decoding at
        # their own exact end, including sources with long keyframe intervals.
        bound = delta + ((length * rate + 2) / self.t.fps if rate else .2)
        if aligned:
            bound += seek
        cmd += ["-t", stamp(bound), "-i", str(path)]
        self.sources += cmd
        self.input_no += 1
        return self.input_no - 1

    def text(self, c, width, height):
        role = c["kind"]
        text = c.get("text", "")
        require(isinstance(text, str) and 0 < len(text) <= 4096 and "\x00" not in text, "Give this title a shorter line of text.")
        name = "text-" + hashlib.sha256(text.encode()).hexdigest()[:24] + ".txt"
        if not (self.work / name).exists():
            # Windows line endings would draw an empty line between two lines.
            (self.work / name).write_text(text.replace("\r\n", "\n"), encoding="utf-8", newline="\n")
        face = c.get("font", "Sans" if role == "caption" else "Bold")
        font = title_font(face, text)
        size = max(1, round(self.t.scale * num(c.get("size", 48 if role == "caption" else 92), 4, 1600, "font size")))
        x = {"left": "0", "center": "(w-text_w)/2", "right": "w-text_w"}.get(c.get("align", "center"))
        require(x, "Choose left, center or right for the title.")
        ink = color(c.get("color", "#FFFFFF"))
        outline = round(num(c.get("outline", 0), 0, 64) * self.t.scale)
        # Lines are 1.2 letters apart, as in the preview. FFmpeg adds to the height of the font itself.
        gap = round(size * (1.2 - {"Serif": 1.136, "Mono": 1.17}.get(face, 1.33)))
        lines = {"center": ":text_align=C", "right": ":text_align=R"}.get(c.get("align", "center"), "") if "\n" in text else ""
        return (f"drawtext={font}:textfile={name}:expansion=none:fontsize={size}:fontcolor={ink}:"
                f"line_spacing={gap}{lines}:x={x}:y=(h-text_h)/2:borderw={outline}:bordercolor=black")

    def ramp(self, clip, key):
        if key not in clip:
            key = {"audioIn": "fadeIn", "audioOut": "fadeOut"}.get(key, key)
        length = integer(clip.get(key, 0), 0, clip["n"], "fade")
        if not length:
            return 0, 0, 0
        fx = clip.get("fx", {}).get(key, {})
        full = integer(fx.get("length", length), 1, self.t.max_frames, "fade")
        elapsed = integer(fx.get("offset", 0), 0, full - 1, "fade position")
        # For a cut within a ramp move its local timebase forward. Both
        # starts remain non-negative even if the original fade began before
        # this placement. These three values are all on the record clock.
        start = clip["n"] + elapsed - full if key.endswith("Out") else -elapsed
        return full, max(0, start), max(0, -start)

    def picture(self, c, asset, src, at, offset, length):
        t = self.t
        size_x = even(t.scale * num(c.get("w", t.base_w), 1, 32768, "width"))
        size_y = even(t.h / t.base_h * num(c.get("h", t.base_h), 1, 32768, "height"))
        require(size_x*size_y <= 8192*8192 and max(size_x,size_y) <= 16384, "Reduce the layer size before rendering.")
        duration = t.sec(length)
        kind = c["kind"]
        speed = c.get("speed", 1)
        opacity = num(c.get("opacity", 1), 0, 1, "opacity")
        fill = color(c.get("background", "#000000"))
        bg = num(c.get("backgroundOpacity", .72 if kind == "caption" else 0), 0, 1)
        prefix = ""
        if kind in ("caption", "title"):
            chain = self.blank(fill, bg, size_x, size_y, length)
            chain += [self.text(c, size_x, size_y)]
        elif kind == "solid":
            chain = self.blank(color(c.get("color", "#000000")), 1, size_x, size_y, length)
        else:
            prefix = f"[{src}:V:0]"
            chain = []
            if not speed:
                chain += ["trim=end_frame=1", "setpts=PTS-STARTPTS"]
            else:
                delta, phase, native, aligned, seek, first_frame, _ = self.timing[src]
                if native:
                    index = "N"
                    if aligned:
                        index = f"(N+round((STARTPTS*TB+{stamp(seek)})*{stamp(native)})-{first_frame})"
                    clock = f"({index}/{stamp(native)}-{stamp(phase)})/{stamp(speed)}/TB"
                else:
                    clock = f"(PTS-STARTPTS)/{stamp(speed)}"
                chain += ["settb=AVTB", f"setpts={clock}", f"fps=fps={t.rate}:start_time=0:round=up"]
            chain += [f"tpad=stop_mode=clone:stop={length}", f"trim=end_frame={length}"]
            crop = c.get("crop") or {}
            width, height = integer(asset.get("width"), 1, 16384), integer(asset.get("height"), 1, 16384)
            if asset.get("small"):
                # The edit is written for the original. Its small copy has fewer pixels.
                had, width, height = (width, height), integer(asset["small"].get("width"), 1, 16384), integer(asset["small"].get("height"), 1, 16384)
                crop = {k: integer(v, 0, 16384, k) * (width if k in ("left", "right") else height) // had[k in ("top", "bottom")] for k, v in crop.items()}
            if crop:
                left, top, right, bottom = [integer(crop.get(k, 0), 0, 16384, k) for k in ("left", "top", "right", "bottom")]
                width -= left+right
                height -= top+bottom
                require(width >= 2 and height >= 2, "Reduce this crop to keep part of the layer.")
                chain.append(f"crop={width}:{height}:{left}:{top}:exact=1")
            if asset["id"] in t.hdr:
                chain += to_standard(t.hdr[asset["id"]])
            if c.get("mirror"):
                chain.append("hflip")
            if c.get("flip"):
                chain.append("vflip")
            if c.get("key"):
                key = color(c["key"])
                similarity = num(c.get("similarity", .22), .01, 1)
                blend = num(c.get("softness", .08), 0, 1)
                chain += ["format=rgba", f"colorkey=color={key}:similarity={stamp(similarity)}:blend={stamp(blend)}"]
            fit = c.get("fit", "contain")
            require(fit in ("contain", "fill", "stretch"), "Choose Fit, Fill or Stretch.")
            if fit == "contain":
                scale = min(size_x/width, size_y/height)
                width, height = even(width*scale), even(height*scale)
                chain += [f"scale={width}:{height}:flags=lanczos"]
            elif fit == "fill":
                # Crop in original pixels first. This avoids huge intermediate frames on extreme aspect ratios.
                ratio = size_x/size_y
                cw, ch = max(1, min(width, round(height*ratio))), max(1, min(height, round(width/ratio)))
                chain += [f"crop={cw}:{ch}:exact=1", f"scale={size_x}:{size_y}:flags=lanczos"]
            else:
                chain += [f"scale={size_x}:{size_y}:flags=lanczos"]
            chain += ["setsar=1", look_filter(c.get("grade"), self.work), "format=yuva444p10le"]
            # Reverse buffers exactly the already-sized frames bounded in chunks().
            if c.get("reverse") and c["kind"] == "video" and speed:
                chain.append("reverse")
            blur = num(c.get("blur", 0), 0, 100)
            if blur:
                chain += [f"gblur=sigma={stamp(max(.1, blur*t.scale))}:planes=7"]
            sharpen = num(c.get("sharpen", 0), 0, 2)
            if sharpen:
                chain += [f"unsharp=5:5:{stamp(sharpen)}:5:5:0"]
        angle = num(c.get("rotation", 0), -3600, 3600, "angle")
        if angle:
            chain += [f"rotate={stamp(math.radians(angle))}:ow=rotw(iw*0+{stamp(math.radians(angle))}):oh=roth(ih*0+{stamp(math.radians(angle))}):c=none"]
        if opacity < 1:
            chain.append(f"lut=a=val*{stamp(opacity)}")
        chain += ["format=yuva444p10le", f"settb=expr={self.tb}"]
        for into, name in ((True, "fadeIn"), (False, "fadeOut")):
            n, start, phase = self.ramp(c, name)
            if n:
                chain += [f"setpts=N+{offset+phase}",
                          f"fade=t={'in' if into else 'out'}:alpha=1:st={t.sec(start)}:d={t.sec(n)}"]
        chain += [f"setpts=N+{at}"]
        layer = self.add(prefix, chain)
        frame = f"(n-1-{at}+{offset})"
        keys = c.get("keys", {})
        positions = []
        for key, size, ratio in (("x", size_x, t.scale), ("y", size_y, t.h/t.base_h)):
            pos = curve(keys.get(key), c.get(key, 0), -32768, 32768, frame, t.max_frames)
            axis = "overlay_w" if key == "x" else "overlay_h"
            positions.append(f"({pos})*{stamp(ratio)}+({size}-{axis})/2")
        slide, _, phase = self.ramp(c, "slideIn")
        if slide:
            positions[0] += f"+{t.w}*pow(1-clip(({frame}+{phase})/{slide},0,1),2)"
        start = t.sec(at - Fraction(1,2))
        end = t.sec(at+length - Fraction(1,2))
        overlay = (f"overlay=x='{positions[0]}':y='{positions[1]}':format=yuv444p10:eof_action=pass:"
                   f"repeatlast=0:alpha=straight:enable='gte(t,{start})*lt(t,{end})'")
        if self.matte:
            layer, copy = self.add(layer, ["split=2"], 2)
            self.matte = self.add(self.matte+copy, [overlay])
        self.video = self.add(self.video+layer, [overlay])

    def audio(self, c, track, src, at, offset, length):
        t = self.t
        sample = t.sample(self.first + at) - t.sample(self.first)
        length_samples = t.sample(self.first + at + length) - t.sample(self.first + at)
        speed = c.get("speed", 1)
        # Bound each stream in source time, then land on exact output sample indices.
        delta, _, _, aligned, seek, _, origin = self.timing[src]
        skip = round(delta*48000)
        chain = []
        if aligned and seek:
            # At 48 kHz timestamp rounding is bounded by 24 samples. Only
            # regular packets divisible by 64 qualify for clock correction.
            base = round(seek*48000) - origin
            chain += ["asettb=1/48000", f"asetpts='if(eq(mod(NB_SAMPLES,64),0),round((PTS+({base}))/64)*64-({base}),PTS)'"]
        chain += ["aresample=48000:async=1:first_pts=0", "aformat=sample_fmts=fltp:channel_layouts=stereo",
                  f"atrim=start_sample={skip}:end_sample={skip+max(1,round(length_samples*speed))}", "asetpts=N/SR/TB"]
        if c.get("reverse"):
            chain.append("areverse")
        chain += [*tempo(speed), f"apad=whole_len={length_samples}", f"atrim=end_sample={length_samples}"]
        if c.get("speech"):
            chain += ["highpass=f=75", "afftdn=nr=10:nf=-40", "acompressor=threshold=.125:ratio=3:attack=8:release=130:makeup=1.45"]
        if c.get("gate"):
            chain += ["agate=threshold=0.009:ratio=3:attack=5:release=160"]
        gain = curve(c.get("keys", {}).get("gain"), c.get("gain", 0), -60, 18,
                     f"({offset}+t*{stamp(t.fps)})", t.max_frames)
        fader = num(track.get("gain", 0), -60, 18, "track volume")
        chain += [f"volume='pow(10,(({gain})+{stamp(fader)})/20)':eval=frame"]
        pan = max(-1, min(1, num(c.get("pan", 0), -1, 1) + num(track.get("pan", 0), -1, 1)))
        if pan:
            chain += [f"pan=stereo|c0={stamp(1-max(0,pan))}*c0|c1={stamp(1+min(0,pan))}*c1"]
        for into, name in ((True, "audioIn"), (False, "audioOut")):
            n, start, phase = self.ramp(c, name)
            if n:
                chain += [f"asetpts=(N+{t.sample(offset+phase)})/SR/TB",
                          f"afade=t={'in' if into else 'out'}:ss={t.sample(start)}:ns={t.sample(n)}"]
        chain += ["asetpts=N/SR/TB"]
        if sample:
            chain += [f"adelay={sample}S:all=1"]
        index = c.get("audioTrack", 0)
        self.sound.append((track.get("role", "picture"), self.add(f"[{src}:a:{index}]", chain)))

    def combine(self, sources):
        if len(sources) == 1:
            return sources[0]
        return self.add("".join(sources), [f"amix=inputs={len(sources)}:duration=longest:dropout_transition=0:normalize=0"])

    def finish_sound(self):
        silence = self.add("", ["anullsrc=r=48000:cl=stereo", f"atrim=end_sample={self.samples}", "aformat=sample_fmts=fltp"])
        music = [key for role, key in self.sound if role == "music"]
        speech = [key for role, key in self.sound if role in ("dialogue", "picture")]
        rest = [key for role, key in self.sound if role not in ("music", "dialogue", "picture")]
        if self.t.duck and music and speech:
            stem = self.add(self.combine(speech), [f"apad=whole_len={self.samples}"])
            spoken, trigger = self.add(stem, ["asplit=2"], 2)
            lowered = self.add(self.combine(music)+trigger,
                               ["sidechaincompress=threshold=.04:ratio=8:attack=18:release=420:makeup=1:link=maximum"])
            tracks = [spoken, lowered, *rest]
        else:
            tracks = [key for _, key in self.sound]
        mixed = self.combine([silence, *tracks])
        filters = [f"volume={stamp(self.t.final_gain)}dB"]
        if self.t.limit:
            filters.append("alimiter=limit=.98:attack=5:release=80:level=0:latency=1")
        filters += [f"atrim=end_sample={self.samples}", "asetpts=N/SR/TB"]
        return self.add(mixed, filters)

    def build(self):
        t = self.t
        if t.av[2]:
            canvas = self.blank("0x000000" if t.transparent else t.background, 1, t.w, t.h, self.length)
            if t.matrix and not any(s[1]["kind"] == "video" and s[3] for s in t.active(self.first, self.last)):
                # Without footage to follow, FFmpeg would mix titles and stills as standard definition,
                # and HD players would show their colors slightly wrong.
                canvas[1] = f"format=yuva444p10le:color_spaces={t.matrix}:color_ranges=tv"
            clock = [f"settb=expr={self.tb}", "setpts=N"]
            self.video = self.add("", [*canvas, *clock])
            if t.transparent:
                # FFmpeg's 10-bit overlay gets alpha right on a clear canvas but darkens soft colors.
                # Mix color over black, mix alpha on its own, then divide one by the other at the end.
                self.matte = self.add("", [*self.blank("0x000000", 0, t.w, t.h, self.length), *clock])
        for track, c, asset, picture, sound in t.active(self.first, self.last):
            at = max(c["at"] - self.first, 0)
            offset = max(self.first - c["at"], 0)
            length = min(c["n"] - offset, self.length - at)
            src = self.input(c, asset, offset, length, sound) if asset else None
            if picture:
                self.picture(c, asset, src, at, offset, length)
            if sound:
                self.audio(c, track, src, at, offset, length)
        if self.matte:
            alpha = self.add(self.matte, ["alphaextract"])
            self.video = self.add(self.video+alpha, ["alphamerge", "setparams=alpha_mode=premultiplied",
                                                     "unpremultiply=inplace=1", "format=yuva444p10le"])
        if self.video:
            self.video = self.add(self.video, [f"trim=end_frame={self.length}", f"settb=expr={self.tb}", "setpts=N"])
        self.mix = self.finish_sound() if t.av[3] else None
        if t.profile == "exr":
            # OpenEXR holds linear light, with color already multiplied by alpha. 2.4 is the display curve for
            # standard video. One frame, so a formula for each pixel is quick enough and stays in floating point.
            # The labels stop FFmpeg from multiplying again on its own.
            light = ":".join(f"{x}='pow(max({x}(X,Y),0),2.4)*alpha(X,Y)'" for x in "rgb")
            self.video = self.add(self.video, ["format=gbrapf32le:alpha_modes=straight", f"geq={light}:a='alpha(X,Y)'",
                                               "setparams=alpha_mode=premultiplied"])
        return self

    def palette(self):
        """The last step for GIF. One palette covers the whole export, so parts never call this."""
        picture, stream = self.add(self.video, ["split=2"], 2)
        self.video = self.add(picture + self.add(stream, [PALETTE]), [USE_PALETTE])


def output_filters(t):
    """Apply delivery conversions once. Source timestamps never depend on an output preset."""
    video = []
    audio = []
    if t.av[2] and t.output_rate != t.rate:
        # Hold the final sample through the last output interval. The trim also
        # covers a one-frame range downsampled to less than one output frame.
        video = ["tpad=stop_mode=clone:stop=6", f"fps=fps={t.output_rate}:round=up:start_time=0",
                 f"trim=end_frame={t.output_frames}",
                 f"settb=expr={t.output_fps.denominator}/{t.output_fps.numerator}", "setpts=N"]
    if t.profile in BT601:
        video.append("scale=out_color_matrix=bt601")
    if t.av[3] and (t.output_hz != 48000 or t.channels != 2):
        if t.channels == 1:
            audio += ["pan=mono|c0=0.5*c0+0.5*c1"]
        if t.output_hz != 48000:
            audio += [f"aresample={t.output_hz}"]
        audio += [f"apad=whole_len={t.output_samples}", f"atrim=end_sample={t.output_samples}", "asetpts=N/SR/TB"]
    return video, audio


def encode_args(video, sound, profile, delivery=None):
    _, _, venc, aenc, pixels, vargs, aargs = {**PROFILES, **INTERNAL}[profile]
    args = ["-map_metadata", "-1", "-map_chapters", "-1", "-sn", "-dn"]
    if video:
        args += ["-map", video, "-c:v", venc, "-pix_fmt", pixels, "-threads:v", "2", *vargs.split()]
    if sound:
        hz = delivery.output_hz if delivery else 48000
        channels = delivery.channels if delivery else 2
        args += ["-map", sound, "-c:a", aenc, "-ar", str(hz), "-ac", str(channels), "-threads:a", "1", *aargs.split()]
    if profile in PROFILES:
        args += ["-f", muxer(profile)]
    return args


def publish(work, percent, phase="Rendering"):
    payload = json.dumps({"progress": max(0, min(1, percent)), "phase": phase})
    # Progress is advisory. Final output and the process exit code are authoritative.
    with contextlib.suppress(OSError):
        (work / "progress.json").write_text(payload, encoding="utf-8")


def encode(cmd, work, seconds, progress, strict=True):
    cmd = [FFMPEG, "-nostdin", "-loglevel", "error", *(["-xerror"] if strict else []), "-nostats", "-n",
           "-progress", "pipe:1", "-filter_threads", "2", "-filter_complex_threads", "2", *cmd]
    with (work / "encoder.log").open("wb") as log:
        with subprocess.Popen(cmd, cwd=work, stdout=subprocess.PIPE, stderr=log, stdin=subprocess.DEVNULL,
                              creationflags=CREATE) as proc:
            for row in proc.stdout:
                if row.startswith(b"out_time_us="):
                    fraction = max(0, min(1, number(row.split(b"=")[1]) / 1_000_000 / seconds))
                    publish(work, progress[0] + fraction * progress[1])
            code = proc.wait()
    if code:
        with (work / "encoder.log").open("rb") as log:
            log.seek(max(0, log.seek(0, 2) - 2000))
            detail = log.read().decode("utf-8", "replace")
        print(detail, file=sys.stderr)
        if "No space left" in detail:
            raise MovieError("Free disk space before exporting again.")
        if "Unknown encoder" in detail or "Encoder not found" in detail:
            raise MovieError("This FFmpeg installation lacks the selected encoder. Choose another format.")
        if "No such filter" in detail:
            raise MovieError("An effect is missing from FFmpeg. Use a full build or disable that effect.")
        raise MovieError("The encoder stopped. Check clip lengths, audio streams and the chosen format.")


def render(args, paths, work, preview=False):
    profile = ("png" if args.get("still") is True else "_preview") if preview else args.get("profile", "web")
    require(preview or profile in PROFILES, "Choose an export format.")
    t = Timeline(args["movie"], paths, profile, args.get("options", {}))
    t.find_hdr()
    stem = re.sub(r"[^\w .-]+", " ", str(args["movie"].get("title", "")), flags=re.UNICODE)
    stem = re.sub(r" {2,}", " ", stem)[:80].strip(". ") or "Movie"
    if (stem.casefold() + ".").startswith("build.tmp.") or re.fullmatch(r"(?:con|aux|prn|nul|com[1-9]|lpt[1-9])", stem.split(".")[0].rstrip(), re.I):
        stem = "Studio " + stem
    final = work / (stem + "." + t.av[1])
    destination = work / ("build.tmp." + t.av[1])
    require(not destination.exists() and not final.exists(), "Choose a new export location.")
    chunks = t.chunks()
    multiple = len(chunks) > 1
    seconds = (t.last-t.first) / t.fps
    video_filters, audio_filters = output_filters(t)
    if multiple and t.av[2]:
        # Reserve space conservatively for intermediate frames before creating a long job.
        estimate = (t.last-t.first) * t.w * t.h * 5
        require(shutil.disk_usage(work).free > estimate, "Choose a shorter range or free space for the intermediate render.")
    try:
        for i, (first, last) in enumerate(chunks):
            file = work / f"part-{i}.nut" if multiple else destination
            graph = Graph(t, work, first, last).build()
            if not multiple:
                if video_filters:
                    graph.video = graph.add(graph.video, video_filters)
                if profile == "gif":
                    graph.palette()
                if audio_filters:
                    graph.mix = graph.add(graph.mix, audio_filters)
            (work / "edit.graph").write_text(";\n".join(graph.nodes), encoding="utf-8")
            cmd = [*graph.sources, "-/filter_complex", "edit.graph",
                   *encode_args(graph.video, graph.mix, "_chunk" if multiple else profile,
                                None if multiple else t), str(file)]
            weight = .7 if multiple else .985
            progress = (weight * (first-t.first) / (t.last-t.first), weight * (last-first) / (t.last-t.first))
            encode(cmd, work, (last-first) / t.fps, progress)
        if multiple:
            listing = "\n".join(f"file part-{i}.nut\nduration {t.sec(last-first)}" for i, (first, last) in enumerate(chunks))
            (work / "parts.txt").write_text(listing + "\n", encoding="ascii")
            args = ["-protocol_whitelist", "file", "-f", "concat", "-safe", "1", "-threads", "2", "-i", "parts.txt"]
            if t.av[2]:
                # The intermediate file cannot store its color matrix.
                joined = [f"setparams=colorspace={t.matrix}:range=tv"] if t.matrix else []
                if video_filters:
                    # Concatenated chunk timestamps may be rounded by one sample.
                    joined += [f"settb=expr={t.fps.denominator}/{t.fps.numerator}", "setpts=N", *video_filters]
                if profile == "gif":
                    # Choose colors from every part, then draw with them. Two passes keep long loops out of memory.
                    encode([*args, "-map", "0:v:0", "-vf", ",".join([*joined, PALETTE]), "-frames:v", "1", "-update", "1",
                            "-c:v", "png", "palette.png"], work, seconds, (.7, .1))
                    args += ["-i", "palette.png", "-/filter_complex", "edit.graph"]
                    (work / "edit.graph").write_text(f"[0:v:0]{','.join(joined) or 'null'}[p];[p][1:v:0]{USE_PALETTE}[out]",
                                                     encoding="utf-8")
                elif joined:
                    args += ["-vf", ",".join(joined)]
                args += ["-r", t.output_rate, "-fps_mode", "cfr"]
            if audio_filters:
                args += ["-af", ",".join(audio_filters)]
            args += [*encode_args(None if not t.av[2] else "[out]" if profile == "gif" else "0:v:0", "0:a:0" if t.av[3] else None, profile, t), str(destination)]
            encode(args, work, seconds, (.8, .185) if profile == "gif" else (.7, .285))
        publish(work, .99, "Checking export")
        require(destination.is_file() and destination.stat().st_size, "The encoder produced an empty file.")
        # Probe before committing. Skip only frames or formats with no reliable container duration.
        metadata = None
        if profile not in STILLS | {"webp", "gif", "aac"}:
            metadata = probe(destination)
            if t.av[2]:
                require((metadata["width"], metadata["height"]) == (t.w, t.h), "Unexpected frame size in the output.")
            if t.av[3]:
                require(metadata["audio"], "The encoder did not deliver an audio track.")
                track = metadata["audio"][0]
                require(track["rate"] == t.output_hz and track["channels"] == t.channels,
                        "The encoder changed the audio format. Choose another sound setting.")
            else:
                require(not metadata["audio"], "Unexpected sound in a silent export.")
            if t.transparent:
                require(metadata["alpha"], "The encoder discarded transparency. Try ProRes 4444 or PNG.")
            tolerance = max(.14, float(2 / t.output_fps))
            require(abs(metadata["duration"] - float(seconds)) <= tolerance, "The output timing changed. Check the source streams.")
        if t.av[2] and profile != "webp":
            # File details can look right when the picture is unreadable. Many FFmpeg builds cannot read animated WebP.
            shown = subprocess.run([FFMPEG, "-nostdin", "-v", "error", "-xerror", *guard(destination), "-i", str(destination),
                                    "-map", "0:v:0", "-frames:v", "1", "-f", "framemd5", "pipe:1"], capture_output=True,
                                   stdin=subprocess.DEVNULL, timeout=120, creationflags=CREATE)
            require(not shown.returncode and any(row and not row.startswith(b"#") for row in shown.stdout.splitlines()),
                    "The finished file cannot be played back. Choose another size or format.")
        destination.rename(final)
        publish(work, 1, "Ready")
        return {"name": final.name, "profile": profile, "frames": t.output_frames, "duration": float(seconds),
                "rate": t.output_rate if t.av[2] and profile not in STILLS else "",
                "sampleRate": t.output_hz if t.av[3] else 0, "channels": t.channels if t.av[3] else 0,
                "alpha": t.transparent, "width": t.w if t.av[2] else 0, "height": t.h if t.av[2] else 0,
                "warnings": ["HDR footage was converted to standard color. HDR export is not available."] if t.hdr else [],
                "chunks": len(chunks), "bytes": final.stat().st_size, "probe": metadata}
    finally:
        for p in [destination, work / "parts.txt", work / "palette.png", work / "edit.graph", *work.glob("part-*.nut"), *work.glob("text-*.txt"), *work.glob("grade-*.cube")]:
            with contextlib.suppress(OSError):
                p.unlink(missing_ok=True)


SMALL = (1920, 1080)
LIGHT = 25 * 1024 * 1024  # Not worth a copy of its own.
AAC_RATES = (8000, 11025, 12000, 16000, 22050, 24000, 32000, 44100, 48000, 64000, 88200, 96000)


def needs_small(info):
    """Only a video that is large, or that a teammate's Studio could not play, gets a small copy."""
    if info["kind"] != "video" or info["alpha"] or info["format"] == "gif":
        return False
    long, short = max(info["width"], info["height"]), min(info["width"], info["height"])
    plays = info["codec"] == "h264" and info["pixel"] == "yuv420p" and info["format"] in ("mov", "matroska")
    slim = long <= SMALL[0] and short <= SMALL[1] and info["size"] * 8 / info["duration"] <= 8_000_000
    return not (plays and (slim or info["size"] <= LIGHT))


def small(entry, work):
    """A small copy that a teammate can edit with: the same pictures at the same times and every sound track,
    without where or with what it was filmed. The original stays as it is."""
    path = local(entry["path"], IMAGE | VIDEO | AUDIO)
    info = probe(path)
    if not needs_small(info):
        return {"whole": True}
    factor = min(1, SMALL[0] / max(info["width"], info["height"]), SMALL[1] / min(info["width"], info["height"]))
    width, height = even(info["width"] * factor), even(info["height"] * factor)
    chain = []
    if info["transfer"] in HDR and {"zscale", "tonemap"} <= filters_available():
        chain += to_standard(info)
    chain += [f"scale={width}:{height}:flags=bicubic:out_range=tv", "setsar=1", "format=yuv420p"]
    rate = float(Fraction(info["fps"])) if info["fps"] else 30
    peak = 8 if rate > 31 else 5.5
    # Half of the processor stays free, because somebody is editing meanwhile.
    threads = str(max(1, min(8, (os.cpu_count() or 2) // 2)))
    source = guard(path)
    source[source.index("-threads") + 1] = threads
    cmd = [*source, "-i", str(path), "-map", "0:V:0", "-map", "0:a?", "-sn", "-dn", "-map_metadata", "-1", "-map_chapters", "-1",
           "-vf", ",".join(chain), "-fps_mode", "passthrough", "-enc_time_base", "demux",
           "-c:v", "libx264", "-preset", "veryfast", "-crf", "23", "-maxrate", f"{peak}M", "-bufsize", f"{peak * 2}M",
           "-force_key_frames", "expr:gte(t,n_forced)", "-threads:v", threads, "-c:a", "aac"]
    for i, sound in enumerate(info["audio"]):
        channels = sound["channels"] if 1 <= sound["channels"] <= 6 else 2
        cmd += [f"-ac:a:{i}", str(channels), f"-b:a:{i}", f"{96 * max(channels, 1)}k"]
        if sound["rate"] not in AAC_RATES:
            cmd += [f"-ar:a:{i}", "48000"]
    room = info["duration"] * (peak * 1e6 + 2e5 * len(info["audio"])) / 8
    require(shutil.disk_usage(work).free > room + 2e9, "Free some disk space first. A small copy of this file needs it.")
    draft, final = work / "build.tmp.mp4", work / "small.mp4"
    try:
        # A damaged picture in a long recording must not stop the whole copy.
        encode([*cmd, "-movflags", "+faststart", "-f", "mp4", str(draft)], work, info["duration"], (0, .99), strict=False)
        made = probe(draft)
        require(len(made["audio"]) == len(info["audio"]) and (made["width"], made["height"]) == (width, height),
                "The small copy lost a part of this file.")
        require(made["duration"] >= info["duration"] - max(.25, info["duration"] * .002),
                "Parts of this file cannot be read, so its small copy would be shorter.")
        draft.rename(final)
        return {"name": final.name, "size": final.stat().st_size}
    finally:
        with contextlib.suppress(OSError):
            draft.unlink(missing_ok=True)


def dispatch(req, work):
    action = req["action"]
    args = req.get("args", {})
    if action == "formats":
        return formats()
    if action == "inspect":
        return inspect(args["entries"])
    if action == "strip":
        return filmstrip(args["entry"])
    if action == "wave":
        return wave(args["entry"])
    if action == "small":
        return small(args["entry"], work)
    if action in ("read", "write", "archive", "restore"):
        from studio_movie_exchange import exchange
        return exchange(req, work)
    if action in ("render", "preview"):
        paths = {safe_id(e["id"]): local(e["path"], IMAGE | VIDEO | AUDIO) for e in args["entries"]}
        return render(args, paths, work, preview=action == "preview")
    raise MovieError("Unknown movie request.")


def main():
    if __name__ == "__main__":
        # Sibling modules reuse this module's exception and validation helpers.
        sys.modules.setdefault("studio_movie", sys.modules[__name__])
    try:
        req = json.loads(sys.stdin.buffer.read(48 * 1024 * 1024 + 1))
        result = dispatch(req, Path.cwd())
    except MovieError as exc:
        result = {"error": str(exc)}
    except FileNotFoundError:
        result = {"error": "A required file is missing. Check FFmpeg and the linked media."}
    except OSError as exc:
        print(type(exc).__name__, exc.errno, file=sys.stderr)
        result = {"error": "Studio could not read or write this file. Check permissions and free storage."}
    except Exception as exc:
        import traceback
        traceback.print_exception(exc, file=sys.stderr)
        result = {"error": "Studio could not read this edit. Check the source format or relink missing files."}
    sys.stdout.buffer.write(json.dumps(result, ensure_ascii=False, separators=(",", ":"), allow_nan=False).encode("utf-8"))


if __name__ == "__main__":
    main()
