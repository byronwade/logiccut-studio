"""Speech helper for LogicCut Studio. One JSON request per line in, one JSON answer per line out.

First line: {"model": folder, "device": "cpu"|"cuda", "threads": n}  -> {"ready": "engine name"}
Then:       {"audio": wav file, "language": code or null}
            -> {"language": code, "segments": [{"words": [{"text", "start", "end", "confidence"}]}],
                "stretches": [[start, end]], "voices": [[start, end]]}
Any answer may instead be {"error": message, "missing": true if the engine is not installed}.

"stretches" and "voices" may be left out. Stretches are the pieces of sound the engine was
given, joined without the pauses between them. Voices are the places that sound like speech,
whether or not words came out. A segment may have "again": true if it comes from a second try
at sound the engine first passed over. Such text counts only when its confidence is high.
"""
import sys

sys.path[:] = [p for p in sys.path if p not in ("", ".")]  # never import from the working folder


def no_network(event, args):
    if event in ("socket.connect", "socket.getaddrinfo", "socket.sendto"):
        raise OSError("Speech recognition is offline and may not use the network")


sys.addaudithook(no_network)

import json, os, queue, threading, traceback, wave

answers = os.fdopen(os.dup(1), "w", encoding="utf-8", newline="\n")
os.dup2(2, 1)  # stray library prints must not reach the answers
# Windows blocks any library that so much as looks at standard input while a thread is
# waiting on it, so read a private copy and leave an empty one in its place.
incoming = os.fdopen(os.dup(0), "rb")
os.dup2(os.open(os.devnull, os.O_RDONLY), 0)


def answer(value):
    answers.write(json.dumps(value) + "\n")
    answers.flush()


def fail(message, **more):
    traceback.print_exc()  # the technical reason goes to engine.log
    answer({"error": message, **more})


requests = queue.Queue()


def listen():
    for line in incoming:
        requests.put(json.loads(line))
    os._exit(0)  # Studio closed or was killed: stop at once, even in the middle of a part


threading.Thread(target=listen, daemon=True).start()
setup = requests.get()
try:
    import ctranslate2, faster_whisper, numpy
    from faster_whisper.transcribe import restore_speech_timestamps
    from faster_whisper.vad import VadOptions, get_speech_timestamps

    # The engine hears every faint stretch that has a clear voice somewhere in it. Clear voices
    # alone would cut out whole sentences when the background is as loud as the voice, and faint
    # stretches alone let the engine invent words in hiss.
    FAINT = VadOptions(threshold=0.2)
    CLEAR = VadOptions(threshold=0.5, min_silence_duration_ms=300, speech_pad_ms=0)
except Exception as e:
    if isinstance(e, ImportError) and not any(m in str(e) for m in ("DLL", "cannot import name")):
        fail("The speech engine is not installed", missing=True)
    else:
        fail("The speech engine is installed but cannot start. Install faster-whisper 1.2 again. Details are in engine.log.")
    sys.exit()


class Listener(faster_whisper.WhisperModel):
    """Hears up to 30 seconds at a time. When the text of such a window ends with a lone time mark,
    the engine takes the rest of the window for silence and skips it. Where the sound changes, as from
    a clean voice to a noisy one, the text often ends early, and up to 25 seconds of speech were lost.
    So if a voice is left after the mark, go on from the mark instead."""
    voices = []  # seconds in the sound being heard
    skipped = []  # what the engine alone would have skipped, also in seconds

    def _split_segments_by_timestamps(self, **now):
        segments, seek, ended = super()._split_segments_by_timestamps(**now)
        start, end = now["seek"], now["seek"] + now["segment_size"]  # hundredths of a second
        mark = start + (now["tokens"][-1] - now["tokenizer"].timestamp_begin) * 2 if ended else end
        left = sum(max(0, min(v[1], end / 100) - max(v[0], mark / 100)) for v in self.voices)
        # A window that moved less than a second could go on for ever.
        if mark >= start + 100 and left >= 0.5:
            self.skipped.append([mark / 100, end / 100])
            return segments, mark, False
        return segments, seek, ended


try:
    cuda = setup["device"] == "cuda"
    if cuda and not ctranslate2.get_cuda_device_count():
        answer({"error": "Speech recognition cannot use this PC's graphics card. Choose the processor instead."})
        sys.exit()
    model = Listener(
        setup["model"], device=setup["device"], compute_type="int8_float32" if cuda else "int8",
        cpu_threads=setup["threads"], local_files_only=True)
except Exception as e:
    if isinstance(e, MemoryError) or any(m in str(e).lower() for m in ("out of memory", "bad allocation")):
        fail("There is not enough free memory for this speech model. Close other programs or choose a smaller model.")
    else:
        fail("The speech model cannot be loaded. It may be damaged. Install it again or choose another. Details are in engine.log.")
    sys.exit()
answer({"ready": f"faster-whisper {faster_whisper.__version__}"})

def seconds(places):
    return [[p["start"] / 16000, p["end"] / 16000] for p in places]


def joined(places, pieces):
    """Where places in the recording fall once only its pieces are left, end to end."""
    found, before = [], 0
    for piece in pieces:
        for p in places:
            start, end = max(p["start"], piece["start"]), min(p["end"], piece["end"])
            if start < end:
                found.append({"start": before + start - piece["start"], "end": before + end - piece["start"]})
        before += piece["end"] - piece["start"]
    return found


def note_again(segments, again):
    for s in segments:
        again.append(any(a <= (s.start + s.end) / 2 < b for a, b in model.skipped))
        yield s


while True:
    request = requests.get()
    try:
        with wave.open(request["audio"]) as f:
            sound = numpy.frombuffer(f.readframes(f.getnframes()), "<i2").astype(numpy.float32) / 32768
        clear = get_speech_timestamps(sound, CLEAR)
        heard = [f for f in get_speech_timestamps(sound, FAINT)
                 if any(c["start"] < f["end"] and c["end"] > f["start"] for c in clear)]
        if not heard:
            answer({"language": request["language"], "segments": []})
            continue
        # A part must come out the same whether or not the job was interrupted before it.
        ctranslate2.set_random_seed(0)
        model.voices, model.skipped, again = seconds(joined(clear, heard)), [], []
        segments, info = model.transcribe(
            numpy.concatenate([sound[h["start"]:h["end"]] for h in heard]), language=request["language"],
            word_timestamps=True, vad_filter=False, condition_on_previous_text=False)
        # Text from sound the engine meant to skip is marked "again": it is more often invented.
        found = [{"again": again[-1], "words": [{"text": w.word.strip(), "start": float(w.start), "end": float(w.end),
                             "confidence": float(w.probability)} for w in s.words or []]}
                 for s in restore_speech_timestamps(note_again(segments, again), heard, 16000)]
        answer({"language": info.language, "segments": found, "stretches": seconds(heard), "voices": seconds(clear)})
    except Exception:
        fail("The speech engine failed on this recording. Finished parts are kept. Details are in engine.log.")
