"""Time and peak memory on a long recording. Usage: python speed.py PROGRAM WORK_FOLDER [MINUTES]"""
import ctypes, json, os, subprocess, sys, time

program, work, minutes = os.path.abspath(sys.argv[1]), sys.argv[2], int(sys.argv[3]) if len(sys.argv) > 3 else 70
os.makedirs(work, exist_ok=True)
minute, source = os.path.join(work, "minute.mp4"), os.path.join(work, f"long-{minutes}.mp4")
words, speech = [], []
at = 0.3
while at < 59:  # a word every half second, with a longer pause after each eighth word
    words.append((at, at + 0.35))
    at += 1.6 if len(words) % 8 == 0 else 0.45
on = "+".join(f"between(t,{a:.2f},{b:.2f})" for a, b in words[:90])
if not os.path.exists(source):
    subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=1920x1080:r=30:d=60", "-f", "lavfi",
        "-i", "anoisesrc=r=48000:a=0.3:d=60:c=pink", "-af", f"volume='if({on},1,0.002)':eval=frame,aformat=channel_layouts=stereo",
        "-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p", "-threads", "2", "-c:a", "aac", minute], check=True)
    subprocess.run(["ffmpeg", "-v", "error", "-y", "-stream_loop", str(minutes - 1), "-i", minute, "-c", "copy", source], check=True)
length = float(subprocess.run(["ffprobe", "-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", source], capture_output=True, text=True).stdout)
loop = length / minutes  # a looped minute is a few milliseconds longer than 60 s
spoken = [{"text": "um" if i % 12 == 5 else f"w{i}", "start": a + loop * m, "end": b + loop * m} for m in range(minutes) for i, (a, b) in enumerate(words)]


class Memory(ctypes.Structure):
    _fields_ = [("size", ctypes.c_uint32), ("faults", ctypes.c_uint32)] + [(f"v{i}", ctypes.c_size_t) for i in range(8)]


def job(preset, **settings):
    out = os.path.join(work, f"{preset}-{time.time_ns()}")
    started = time.time()
    p = subprocess.Popen([program, preset, out, "--json-result"], stdin=subprocess.PIPE, stdout=subprocess.PIPE)
    result = json.loads(p.communicate(json.dumps(settings).encode())[0])
    seconds, m = time.time() - started, Memory()
    m.size = ctypes.sizeof(m)
    ctypes.windll.kernel32.K32GetProcessMemoryInfo(ctypes.c_void_p(int(p._handle)), ctypes.byref(m), m.size)
    keep = {k: v for k, v in result.items() if not isinstance(v, (list, dict)) and k not in ("file", "edit", "output", "cache", "levels")}
    print(f"{preset}: {seconds:.1f} s, peak {m.v0 / 1e6:.0f} MB, {keep} {result.get('seconds', '')}", flush=True)
    assert "error" not in result, result
    return result


cache = os.path.join(work, "cache")
print(f"{minutes} minutes, {os.path.getsize(source) / 1e6:.0f} MB, {len(spoken)} words", flush=True)
quiet = job("silence", file=source, words=spoken)
fillers = job("fillers", words=spoken)
approved = [{"range": s["range"], "text": s["text"]} for s in fillers["suggestions"]]
edit = job("edit", file=source, words=spoken, levels=quiet["levels"], ops=[quiet["op"], {"op": "fillers", "approved": approved}])
job("preview", edit=edit["edit"], cache=cache)
again = job("edit", previous=edit["edit"], ops=[{"op": "remove", "ranges": [[1000, 1003]]}])
job("preview", edit=again["edit"], cache=cache)
job("preview", edit=again["edit"], cache=cache, start=600, seconds=6, height=720)
job("edit", previous=again["edit"], ops=[{"op": "restore_all"}])
