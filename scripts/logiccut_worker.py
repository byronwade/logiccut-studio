"""Isolated LogicCut jobs. Inputs are read-only; all caches/outputs stay in this harness."""
import contextlib
import json
import math
import os
from pathlib import Path
import shutil
import subprocess
import sys
import wave

ROOT = Path(__file__).resolve().parents[1]
def artifact_folder():
    override = os.environ.get('LOGICCUT_ARTIFACT_DIR')
    if override:
        return Path(override).resolve()
    if sys.platform == 'win32':
        user = Path(os.environ['LOCALAPPDATA'])
    elif sys.platform == 'darwin':
        user = Path.home() / 'Library' / 'Application Support'
    else:
        user = Path(os.environ.get('XDG_DATA_HOME', Path.home() / '.local/share'))
    return (user / 'LogicCut Studio' / 'Library').resolve()


ARTIFACTS = artifact_folder()
if (ROOT / 'bin' / 'ffmpeg.exe').is_file():
    os.environ['PATH'] = str(ROOT / 'bin') + os.pathsep + os.environ.get('PATH', '')
ARTIFACTS.mkdir(parents=True, exist_ok=True)

TEMP_ROOT = ARTIFACTS / 'worker-cache'
sys.dont_write_bytecode = True


def run(command, cwd=None):
    proc = subprocess.run(command, cwd=cwd, stdin=subprocess.DEVNULL, capture_output=True, timeout=540,
                          creationflags=getattr(subprocess, 'CREATE_NO_WINDOW', 0))
    if proc.returncode:
        raise RuntimeError(proc.stderr.decode('utf-8', 'replace')[-1500:])
    return proc.stdout


def processing_folder():
    """Studio passes the folder that the person chose in Settings."""
    value = os.environ.get('LOGICCUT_PROCESSING_FOLDER', '')
    folder = Path(value)
    if not value or not folder.is_absolute() or not (folder / 'logiccut' / '__init__.py').is_file():
        raise ValueError('Choose the LogicCut processing folder in Settings')
    return folder


# Every file a job reads is noted here, then checked again when the job ends.
ORIGINALS = {}


def fingerprint(path):
    """Size, time and both ends. Reading a long recording twice would double the wait."""
    import hashlib
    before = path.stat()
    digest = hashlib.sha256()
    with path.open('rb') as f:
        digest.update(f.read(4 << 20))
        if before.st_size > 4 << 20:
            f.seek(max(4 << 20, before.st_size - (4 << 20)))
            digest.update(f.read())
    return before.st_size, before.st_mtime_ns, digest.hexdigest()


def originals_unchanged():
    """True only after comparing the files. A changed source makes the result unsafe to trust."""
    for path, before in ORIGINALS.items():
        try:
            same = fingerprint(path) == before
        except OSError:
            same = False
        if not same:
            raise ValueError(f'{path.name} changed during processing. Check the original, then run this again.')
    return True


def media_file(value):
    text = str(value).replace('\\', '/')
    if text.startswith('//') or '..' in text.split('/') or not Path(value).is_absolute():
        raise ValueError('Select a normal absolute local media path')
    p = Path(value).resolve(strict=True)
    if not p.is_file() or p.suffix.lower() not in ['.wav','.mp4','.mkv','.mov','.webm','.avi','.flac','.mp3','.m4a','.aac','.ogg']:
        raise ValueError('Select an existing local media file')
    if p not in ORIGINALS:
        ORIGINALS[p] = fingerprint(p)
    return p


def export_selection(config, mode):
    selection = config.get('selection')
    if selection is None:
        if config.get('scope') == 'whole':
            return 0.0, None
        if config.get('scope') == 'first':
            return 0.0, 30.0
        if mode not in ('clip', 'shorts'):
            return 0.0, None
        seconds = float(config.get('seconds', 30))
        if not 1 <= seconds <= 180:
            raise ValueError('Clip duration must be 1–180 seconds')
        return 0.0, seconds
    if not isinstance(selection, dict):
        raise ValueError('Invalid selection')
    start, end = (float(selection.get(key, -1)) for key in ('start', 'end'))
    if not (math.isfinite(start) and math.isfinite(end) and 0 <= start < end
            and end - start >= .09999):
        raise ValueError('Select at least 0.1 seconds')
    # The user has explicitly marked both bounds. The preset may change
    # resolution and framing but must never silently shorten this interval.
    return start, end - start


def export_filter(mode, framing, focus):
    sizes = {'master': (1920, 1080), 'shorts': (1080, 1920), 'clip': (1280, 720)}
    width, height = sizes[mode]
    if framing not in ('fit', 'fill') or not 0 <= focus <= 1:
        raise ValueError('Invalid framing options')
    # Derive square-pixel sizes from the source display aspect ratio, matching
    # object-fit on the preview. Even dimensions allow 4:2:0 encoding.
    op, rounding = ('max', 'ceil') if framing == 'fill' else ('min', 'floor')
    wide = f"max(2,2*{rounding}({op}({width},{height}*dar)/2))"
    high = f"max(2,2*{rounding}({op}({height},{width}/dar)/2))"
    scale = f"scale=w='{wide}':h='{high}',setsar=1,"
    if framing == 'fill':
        return scale + f'crop={width}:{height}:(iw-ow)*{focus:.6f}:(ih-oh)*{focus:.6f}'
    return scale + f'pad={width}:{height}:(ow-iw)/2:(oh-ih)/2:color=black'


def grade_filter(output, values):
    """The same affine sRGB grade as the interactive preview in color.js.
    A cube handles negative offsets and gains beyond colorchannelmixer limits.
    Only numeric values reach the lookup table and the file name is local.
    """
    if not values:
        return ''
    if not isinstance(values, dict):
        raise ValueError('Invalid color settings')
    def bounded(key, low=-1, high=1):
        n = values.get(key, 0)
        if type(n) not in (int, float) or not low <= n <= high:
            raise ValueError('Invalid ' + key)
        return n

    sat = 1 + bounded('saturation', -1, 2)
    c = 1 + bounded('contrast')
    lift = .15 * bounded('exposure', -2, 2) + .5 * (1-c)
    temp, tint = bounded('temperature'), bounded('tint')
    gains = [1+min(0, temp)*.3-max(0, tint)*.1, 1-abs(tint)*.25, 1-max(0, temp)*.3+min(0, tint)*.1]
    look = {'neutral': (1, 1, 1), 'warm': (1, .97, .88), 'cool': (.9, .98, 1)}.get(values.get('look', 'neutral'))
    if not look:
        raise ValueError('Unknown look')
    if sat == c == 1 and not any((lift, temp, tint)) and look == (1, 1, 1):
        return ''
    gains = [g*l for g, l in zip(gains, look)]
    import hashlib
    name = 'grade-' + hashlib.sha256(str((gains, c, sat, lift)).encode()).hexdigest()[:20] + '.cube'
    path = output / name
    if not path.exists():
        # The affine transform is exactly representable at the eight
        # vertices. FFmpeg keeps out-of-range float entries until sampling.
        with path.open('x', encoding='ascii') as cube:
            print('LUT_3D_SIZE 2', file=cube)
            for b in (0, 1):
                for g in (0, 1):
                    for r in (0, 1):
                        luma = .2126*r + .7152*g + .0722*b
                        print(*(f'{gain * (c * (luma*(1-sat) + channel*sat) + lift):.9f}'
                                for gain, channel in zip(gains, (r, g, b))), file=cube)
    return f'format=gbrp,lut3d=file={name}:interp=trilinear,'


def export_copy(output, config):
    source = media_file(config.get('file', ''))
    mode = config.get('preset', 'master')
    if mode not in ('master', 'shorts', 'clip', 'audio'):
        raise ValueError('Unknown export preset')
    audio = mode == 'audio'
    start, duration = export_selection(config, mode)
    framing = config.get('framing', 'fill' if mode == 'shorts' else 'fit')
    focus = float(config.get('focus', .5))
    destination = output / (mode + ('.wav' if audio else '.mp4'))
    # Each request has a fresh job directory. Never overwrite a prior result.
    command = ['ffmpeg', '-nostdin', '-n', '-v', 'error', '-protocol_whitelist', 'file,pipe']
    if start:
        command += ['-ss', f'{start:.6f}']
    command += ['-i', str(source)]
    if duration is not None:
        command += ['-t', f'{duration:.6f}']
    if audio:
        command += ['-map', '0:a:0', '-vn', '-c:a', 'pcm_s24le']
    else:
        command += ['-map', '0:V:0', '-map', '0:a:0?', '-vf', grade_filter(output, config.get('color')) + export_filter(mode, framing, focus),
                    '-pix_fmt', 'yuv420p', '-c:v', 'libx264', '-preset', 'veryfast', '-crf', '20',
                    '-c:a', 'aac', '-movflags', '+faststart']
    run(command + [str(destination)], cwd=output)
    probe = json.loads(run(['ffprobe', '-v', 'error', '-show_entries',
                            'format=duration:stream=codec_type,width,height', '-of', 'json', str(destination)]))
    actual = float(probe['format'].get('duration', 0))
    expected = 'audio' if audio else 'video'
    if not actual > 0 or not any(item['codec_type'] == expected for item in probe['streams']):
        raise ValueError('No playable media in this selection')
    if config.get('selection') and abs(actual-duration) > .15:
        raise ValueError('The source does not cover the full selection. Check the end time.')
    result = dict(preset='export', format=mode, source=source.name, output=str(destination),
                  start=start, duration=actual, original_preserved=originals_unchanged(), review_required=True)
    if not audio:
        result.update(framing=framing, focus=focus)
        if config.get('color'):
            result['color'] = config['color']
    (output / 'receipt.json').write_text(json.dumps(result, indent=2), encoding='utf-8')
    return result


def main(preset, output, config):
    output = Path(output).resolve()
    if not output.is_relative_to(ARTIFACTS / 'logiccut-jobs'):
        raise ValueError('Job output must stay inside the Studio job library')
    output.mkdir(parents=True, exist_ok=True)
    work = TEMP_ROOT / output.name
    work.mkdir(parents=True, exist_ok=True)
    if shutil.disk_usage(ARTIFACTS).free < 9 * 1024**3:
        raise ValueError('Processing paused: keep C: above 8 GiB free')
    if preset == 'export':
        return export_copy(output, config)
    sys.path.insert(0, str(processing_folder()))
    # Redirect the imported runtime's scratch root before importing media modules.
    from logiccut import common
    common.ROOT = work
    os.environ['TMP'] = str(work)
    os.environ['TEMP'] = str(work)
    os.environ['PYTHONDONTWRITEBYTECODE'] = '1'
    from logiccut.common import ff, ffmpeg, probe
    if preset == 'crispvoice':
        from logiccut import intake
        from logiccut.crispvoice import export
        source = media_file(config.get('file', ''))
        # Explicit raw microphone processing; preserve picture and create a fresh master.
        info = intake.streams(source)
        destination = output / ('master.mp4' if 'video' in info else 'master.wav')
        result = export(dict(file=str(source), out=str(destination), audio_track=config.get('audio_track', 0),
                             crispvoice=dict(enabled=True, required=True, cache_dir=str(work / 'crispvoice-cache'))))
        if 'target_lufs' in config:
            target = float(config['target_lufs'])
            if not -24 <= target <= -9:
                raise ValueError('Target loudness must be -24 to -9 LUFS')
            mastered = output / ('loudness.mp4' if 'video' in info else 'loudness.wav')
            measure = subprocess.run(['ffmpeg', '-nostdin', '-v', 'info', '-i', str(destination), '-af', f'loudnorm=I={target}:TP=-2:LRA=11:print_format=json', '-f', 'null', '-'], stdin=subprocess.DEVNULL, capture_output=True, timeout=180, creationflags=getattr(subprocess, 'CREATE_NO_WINDOW', 0))
            text = measure.stderr.decode('utf-8', 'replace')
            measured = json.loads(text[text.rfind('{'):text.rfind('}')+1])
            loudnorm = f"loudnorm=I={target}:TP=-2:LRA=11:measured_I={measured['input_i']}:measured_TP={measured['input_tp']}:measured_LRA={measured['input_lra']}:measured_thresh={measured['input_thresh']}:offset={measured['target_offset']}:linear=true:print_format=json"
            command = ['ffmpeg', '-nostdin', '-v', 'error', '-i', str(destination), '-af', loudnorm]
            command += ['-c:v', 'copy', '-c:a', 'aac'] if 'video' in info else ['-c:a', 'pcm_s24le']
            run(command + [str(mastered)])
            result = dict(crispvoice=result, output=str(mastered), target_lufs=target, measured_input=measured)
        return dict(preset=preset, result=result, original_preserved=originals_unchanged(), review_required=True)

    import numpy as np
    mappings = config.get('mapping') or []
    source = media_file(config.get('file') or mappings[0].get('camera'))
    info = probe(source)
    duration = max(s['seconds'] for s in info.values())
    if not 0 < duration <= 3600:
        raise ValueError('This interactive job supports recordings up to one hour')
    video = 'video' in info

    def energy(path, index):
        temp = output / f'mic-{index}.wav'
        ff('-i', path, '-vn', '-ac', 1, '-ar', 16000, '-c:a', 'pcm_s16le', temp)
        with wave.open(str(temp), 'rb') as f:
            samples = np.frombuffer(f.readframes(f.getnframes()), dtype='<i2').astype(np.float32) / 32768
        return samples

    intervals = []
    if preset == 'speaker-switch':
        if not 1 <= len(mappings) <= 8:
            raise ValueError('Provide 1–8 camera/mic mappings for a processing job; live device lists support 120 each')
        cameras = [media_file(m['camera']) for m in mappings]
        waves = [energy(media_file(m['mic']), i) for i, m in enumerate(mappings)]
        # One-second RMS windows, 3 dB hysteresis, two-second minimum hold.
        selected, held = 0, 0
        for second in range(math.ceil(duration)):
            rms = []
            for m, samples in zip(mappings, waves):
                start = round((second + float(m.get('offset', 0))) * 16000)
                section = samples[max(0, start):max(0, start) + 16000] if start >= 0 else np.array([])
                rms.append(float(np.sqrt(np.mean(section**2))) if section.size else 0)
            winner = int(np.argmax(rms))
            if held >= 2 and rms[winner] > rms[selected] * 1.413:
                selected, held = winner, 0
            end = min(duration, second + 1)
            if intervals and intervals[-1]['camera'] == selected:
                intervals[-1]['end'] = end
            else:
                intervals.append(dict(start=float(second), end=end, camera=selected))
            held += 1
    elif preset == 'silence-trim':
        cameras = [source]
        samples = energy(source, 0)
        hop = 1600
        flags = [float(np.sqrt(np.mean(samples[i:i+hop]**2))) > .00794 for i in range(0, len(samples), hop)]
        # Retain 200 ms around speech. Approved filler intervals are optional and explicit.
        keep = np.zeros(len(flags), dtype=bool)
        for i, active in enumerate(flags):
            if active:
                keep[max(0, i-2):min(len(flags), i+3)] = True
        for interval in config.get('approved_filler_intervals', []):
            a, b = float(interval['start']), float(interval['end'])
            keep[max(0, int(a*10)):min(len(keep), int(b*10))] = False
        begin = None
        for i, active in enumerate([*keep, False]):
            if active and begin is None:
                begin = i / 10
            if not active and begin is not None:
                intervals.append(dict(start=begin, end=min(duration, i/10), camera=0))
                begin = None
        if not intervals:
            raise ValueError('No speech above threshold; no output created')
    else:
        raise ValueError('Unknown preset')

    if len(intervals) > 300:
        raise ValueError('More than 300 cuts; use a shorter review excerpt')
    parts = []
    for index, segment in enumerate(intervals):
        destination = work / f'part-{index:04}.mkv'
        if video:
            # Camera image is selected by mic energy, while the original main mix is retained.
            camera = cameras[segment['camera']]
            offset = float(mappings[segment['camera']].get('offset', 0)) if preset == 'speaker-switch' else 0
            ff('-ss', max(0, segment['start'] + offset), '-i', camera, '-ss', segment['start'], '-i', source,
               '-t', segment['end'] - segment['start'], '-map', '0:v:0', '-map', '1:a:0',
               '-vf', 'scale=1280:720:force_original_aspect_ratio=decrease,pad=1280:720:(ow-iw)/2:(oh-ih)/2,setsar=1,fps=30',
               '-c:v', 'libx264', '-preset', 'veryfast', '-crf', 20, '-c:a', 'pcm_s16le', destination)
        else:
            ff('-ss', segment['start'], '-i', source, '-t', segment['end']-segment['start'], '-vn', '-c:a', 'pcm_s16le', destination)
        parts.append(destination)
        if shutil.disk_usage(ARTIFACTS).free < 8.5 * 1024**3:
            raise ValueError('Job stopped to preserve 8 GiB free space; partial review segments retained')
    manifest = work / 'parts.txt'
    manifest.write_text('\n'.join("file '" + p.as_posix().replace("'", "'\\''") + "'" for p in parts), encoding='utf-8')
    destination = output / ('review.mkv' if video else 'review.wav')
    ff('-f', 'concat', '-safe', 0, '-i', manifest, '-c', 'copy', destination)
    result = dict(preset=preset, output=str(destination), segments=intervals, original_preserved=originals_unchanged(), review_required=True,
                  audio='Original main mix on retained intervals', filler_removal='Only explicitly approved intervals')
    (output / 'receipt.json').write_text(json.dumps(result, indent=2), encoding='utf-8')
    return result


if __name__ == '__main__':
    try:
        config = json.load(sys.stdin)
        with contextlib.redirect_stdout(sys.stderr):
            result = main(sys.argv[1], sys.argv[2], config)
        print(json.dumps(result))
    except Exception as exc:
        print(json.dumps(dict(error=f'{type(exc).__name__}: {exc}')))
        if '--json-result' not in sys.argv[3:]:
            raise SystemExit(1)
