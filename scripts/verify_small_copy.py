"""Small copies for teammates: the same pictures at the same times, and every sound track. No network.

    python -B scripts/verify_small_copy.py [--only NAME]
"""
import argparse
from array import array
import json
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import tempfile

import studio_movie as service
from verify_movie import check, clip, ff, new_movie, run


def times(path):
    rows = run([service.FFPROBE, "-v", "error", "-select_streams", "V:0", "-show_entries", "frame=best_effort_timestamp_time",
                "-of", "csv=p=0", str(path)]).decode().split()
    first = service.probe(path)
    values = [float(r.strip(",")) for r in rows]
    start = float(json.loads(run([service.FFPROBE, "-v", "error", "-show_entries", "format=start_time", "-of", "json", str(path)]))["format"]["start_time"])
    return [v - start for v in values], first


def frames(path, size=(64, 36)):
    return ff("-i", path, "-map", "0:V:0", "-an", "-vf", f"scale={size[0]}:{size[1]}:flags=area,format=gray", "-fps_mode", "passthrough", "-f", "rawvideo", "pipe:1")


def beep(path, stream):
    """When the sound of a track begins, on the clock of the file. Found the way a render finds it."""
    blob = ff("-i", path, "-map", f"0:a:{stream}", "-af", "aresample=48000:async=1:first_pts=0", "-ac", "1", "-f", "s16le", "pipe:1")
    level = array("h", blob)
    top = max(map(abs, level), default=0)
    return None if not top else next(i for i, v in enumerate(level) if abs(v) > top / 5) / 48000


PIC = "testsrc2=size={0}:rate={1}:duration={2}"
SOUND = "aevalsrc=if(gte(t\\,1)\\,0.5*sin(2*PI*{0}*t)\\,0):d=3:s={1}"


def sources(work):
    def make(name, *args):
        path = work / name
        ff(*args, path)
        return path
    lav = lambda text: ("-f", "lavfi", "-i", text)
    yield "camera 4K, two sound tracks, one late", make("camera.mp4", *lav(PIC.format("3840x2160", 30, 3)), *lav(SOUND.format(440, 48000)), "-itsoffset", "0.5", *lav(SOUND.format(880, 48000)),
        "-map", "0", "-map", "1", "-map", "2", "-c:v", "libx264", "-preset", "ultrafast", "-crf", "6", "-pix_fmt", "yuv420p", "-c:a", "aac"), (1920, 1080)
    yield "ProRes at 59.94 with time code", make("master.mov", *lav(PIC.format("1920x1080", "60000/1001", 2)), *lav(SOUND.format(440, 48000)), "-timecode", "01:00:00;00",
        "-c:v", "prores_ks", "-profile:v", "1", "-pix_fmt", "yuv422p10le", "-c:a", "pcm_s24le"), (1920, 1080)
    yield "HDR phone film", make("phone.mov", *lav(PIC.format("2560x1440", 25, 2)), *lav(SOUND.format(440, 44100)), "-c:v", "libx265", "-preset", "ultrafast", "-pix_fmt", "yuv420p10le",
        "-x265-params", "log-level=error:colorprim=bt2020:transfer=arib-std-b67:colormatrix=bt2020nc", "-color_primaries", "bt2020", "-color_trc", "arib-std-b67", "-colorspace", "bt2020nc", "-c:a", "aac"), (1920, 1080)
    yield "uneven frame times", make("screen.mkv", *lav(PIC.format("1280x720", 30, 3)), *lav(SOUND.format(440, 48000)), "-vf", "select='not(mod(n,3))+gt(n,60)'", "-fps_mode", "vfr",
        "-c:v", "libx264", "-preset", "ultrafast", "-qp", "0", "-pix_fmt", "yuv444p", "-c:a", "libopus"), (1280, 720)
    yield "old camera with odd sound", make("old.avi", *lav(PIC.format("720x576", 25, 2)), *lav(SOUND.format(440, 11025)), "-c:v", "mjpeg", "-q:v", "2", "-pix_fmt", "yuvj420p", "-c:a", "pcm_u8", "-ac", "1"), (720, 576)
    yield "eight sound channels", make("field.mov", *lav(PIC.format("1920x1080", 24, 2)), *lav("anoisesrc=a=0.3:d=2:r=48000"), "-c:v", "mpeg2video", "-q:v", "1", "-pix_fmt", "yuv422p", "-c:a", "pcm_s16le", "-ac", "8"), (1920, 1080)
    upright = make("flat.mp4", *lav(PIC.format("3840x2160", 30, 1)), "-c:v", "libx264", "-preset", "ultrafast", "-crf", "8", "-pix_fmt", "yuv422p")
    yield "upright phone film", make("upright.mp4", "-display_rotation", "90", "-i", upright, "-c", "copy"), (1080, 1920)


def one(name, path, size, work):
    folder = work / ("copy-" + path.stem)
    folder.mkdir()
    before = path.read_bytes()
    result = service.small({"path": str(path)}, folder)
    check(result.get("name") == "small.mp4", name + ": makes a copy")
    copy = folder / "small.mp4"
    check(path.read_bytes() == before, name + ": the original is untouched")
    check([p.name for p in folder.iterdir() if p.name not in ("progress.json", "encoder.log")] == ["small.mp4"], name + ": leaves nothing else")
    (a, was), (b, now) = times(path), times(copy)
    check((now["width"], now["height"]) == size, f"{name}: size {now['width']}x{now['height']}")
    check(len(a) == len(b), f"{name}: {len(a)} pictures became {len(b)}")
    worst = max(abs(x - y) for x, y in zip(a, b))
    # An Opus track begins a few milliseconds early, and the clock of its file with it.
    check(worst < (.008 if "uneven" in name else .0021), f"{name}: a picture moved by {worst:.4f} s")
    check(service.Fraction(was["fps"]).limit_denominator(2000) == service.Fraction(now["fps"]).limit_denominator(2000) or "uneven" in name, f"{name}: {was['fps']} became {now['fps']}")
    check(now["pixel"] == "yuv420p" and now["codec"] == "h264" and now["transfer"] not in service.HDR, name + ": plays everywhere")
    pair = [frames(p, (36, 64) if size[0] < size[1] else (64, 36)) for p in (path, copy)]
    count = 64 * 36
    limit = 60 if "HDR" in name else 7
    for i in range(0, len(pair[0]), count):
        error = sum(abs(x - y) for x, y in zip(pair[0][i:i + count], pair[1][i:i + count])) / count
        check(error < limit, f"{name}: picture {i // count} differs by {error:.1f}")
    check(len(was["audio"]) == len(now["audio"]), name + ": sound tracks")
    for i, track in enumerate(was["audio"]):
        x, y = beep(path, i), beep(copy, i)
        check(x is None and y is None or abs(x - y) < .003, f"{name}: sound {i} moved from {x} to {y}")
        check(now["audio"][i]["channels"] == (track["channels"] if track["channels"] <= 6 else 2), name + ": channels")
    return f"{name}: {path.stat().st_size / 1e6:.1f} MB became {copy.stat().st_size / 1e6:.1f} MB"


def whole(work):
    """Files that are small enough, or no video, go as they are."""
    lav = lambda text: ("-f", "lavfi", "-i", text)
    for name, args in {"fine.mp4": [*lav(PIC.format("1280x720", 30, 1)), "-c:v", "libx264", "-pix_fmt", "yuv420p"], "logo.png": [*lav(PIC.format("4000x4000", 1, 1)), "-frames:v", "1"],
                       "theme.wav": lav(SOUND.format(440, 48000)), "title.mov": [*lav("color=red@0.5:size=1920x1080:rate=30:duration=1,format=yuva444p10le"), "-c:v", "prores_ks", "-profile:v", "4"],
                       "loop.gif": lav(PIC.format("320x180", 10, 1))}.items():
        ff(*args, work / name)
        check(service.small({"path": str(work / name)}, work) == {"whole": True}, name + " goes as it is")
    return "small files, pictures, sound and see-through video go as they are"


def render(work):
    """A cropped shot lands in the same place, from the original and from its small copy."""
    source = work / "crop.mov"
    ff("-f", "lavfi", "-i", "testsrc2=size=3840x2160:rate=30:duration=1", "-c:v", "prores_ks", "-profile:v", "2", source)
    folder = work / "crop"
    folder.mkdir()
    service.small({"path": str(source)}, folder)
    out = []
    for i, path in enumerate((source, folder / "small.mp4")):
        for fit in ("contain", "fill", "stretch"):
            info = service.probe(path)
            asset = {"id": "one", "name": "one", **info, "width": 3840, "height": 2160, **({"small": {"width": info["width"], "height": info["height"]}} if i else {})}
            movie = new_movie()
            movie["assets"] = [asset]
            movie["clips"] = [clip("c", "one", 0, 5, x=20, y=10, w=200, h=150, fit=fit, crop={"left": 600, "top": 300, "right": 900, "bottom": 401}, src=.5)]
            job = work / f"render-{i}-{fit}"
            job.mkdir()
            made = service.render({"movie": movie, "profile": "png", "options": {"start": 2}}, {"one": path}, job)
            out.append(ff("-i", job / made["name"], "-f", "rawvideo", "-pix_fmt", "gray", "pipe:1"))
    for a, b in zip(out[:3], out[3:]):
        error = sum(abs(x - y) for x, y in zip(a, b)) / len(a)
        check(len(a) == len(b) and error < 3, f"a cropped shot differs by {error:.1f}")
    return "a cropped shot lands in the same place"


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--only", default="")
    only = parser.parse_args().only
    with tempfile.TemporaryDirectory(prefix="logiccut-small-") as folder:
        work = Path(folder).resolve()
        with ThreadPoolExecutor(3) as pool:
            jobs = [pool.submit(one, name, path, size, work) for name, path, size in sources(work) if only in name]
            jobs += [pool.submit(f, work) for f in (whole, render) if only in f.__name__]
            for job in jobs:
                print("ok  " + job.result(), flush=True)


if __name__ == "__main__":
    main()
