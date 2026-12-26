"""Open LogicCut Studio Dev. The desktop shortcut runs this without a console.

    pythonw scripts/dev/launch.pyw HOME

HOME holds everything this build owns: the program, its library, settings,
sign-in and logs. The real Studio folders are never used. This process serves
the pages, starts the app, and ends when the app closes. When a new build is
ready, the window asks for it and closes, and a fresh copy of this script puts
the build in and opens Studio again.
"""
import ctypes
from ctypes import wintypes
import datetime
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import threading
import time
import urllib.request

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
from server import ADDRESS, ROOT, Server, Watch, pages

TITLE = 'LogicCut Studio Dev'
PROGRAM = 'logiccut-studio-dev.exe'
QUIET = os.environ.get('LOGICCUT_DEV_HIDDEN') == '1'  # Tests run without a window or a message.
COPIES = 12


def tell(text):
    if not QUIET:
        ctypes.windll.user32.MessageBoxW(None, text, TITLE, 0x40)


def handles(pid):
    """The visible main window of this process, if there is one."""
    user = ctypes.windll.user32
    found = []

    def look(handle, _):
        owner = wintypes.DWORD()
        user.GetWindowThreadProcessId(handle, ctypes.byref(owner))
        text = ctypes.create_unicode_buffer(80)
        user.GetWindowTextW(handle, text, 80)
        if owner.value == pid and text.value == TITLE and user.IsWindowVisible(handle):
            found.append(handle)
        return True

    user.EnumWindows(ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)(look), 0)
    return found


def front(pid):
    """Bring the open window forward. True when there is one."""
    user = ctypes.windll.user32
    found = handles(pid)
    for handle in found:
        if user.IsIconic(handle):
            user.ShowWindow(handle, 9)
        user.SetForegroundWindow(handle)
    return bool(found)


class Placement(ctypes.Structure):
    _fields_ = [('length', wintypes.UINT), ('flags', wintypes.UINT), ('show', wintypes.UINT),
                ('smallest', wintypes.POINT), ('largest', wintypes.POINT), ('normal', wintypes.RECT)]


def where(handle):
    """Place, size and state of a window, and whether the person was in it."""
    user, place = ctypes.windll.user32, Placement(length=ctypes.sizeof(Placement))
    if not user.GetWindowPlacement(wintypes.HWND(handle), ctypes.byref(place)):
        return ''
    n = place.normal
    return ','.join(str(int(v)) for v in (place.show, n.left, n.top, n.right, n.bottom, user.GetForegroundWindow() == handle))


def put(handle, text):
    """Give a window the place another one had. It doesn't come in front of other work."""
    show, left, top, right, bottom, inside = (int(v) for v in text.split(','))
    user, place = ctypes.windll.user32, Placement(length=ctypes.sizeof(Placement))
    # 7 is minimized and 4 is shown, both without taking the keyboard. 3 is full size.
    place.show = 7 if show == 2 else 3 if show == 3 else 4
    place.normal = wintypes.RECT(left, top, right, bottom)
    user.SetWindowPlacement(wintypes.HWND(handle), ctypes.byref(place))
    if inside:
        user.SetForegroundWindow(wintypes.HWND(handle))


def already_open():
    """The process ID of a Studio Dev that is running, or None."""
    try:
        opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
        with opener.open(ADDRESS+'/__dev/status', timeout=3) as answer:
            status = json.load(answer)
        return status['pid'] if status.get('name') == TITLE else None
    except (OSError, ValueError, KeyError):
        return None


def safety(home):
    """Copy projects and settings aside. Recordings are big and never change, and
    stream keys stay in one place only."""
    library, copies = home/'data/library', home/'safety'
    name = datetime.datetime.now().strftime('%Y%m%d-%H%M%S')
    making = copies/(name+'-unfinished')
    for path in library.rglob('*'):
        inside = path.relative_to(library)
        if (inside.parts[0] == 'obs-module-config' or path.name.startswith('phase6-destinations') or path.suffix.lower() in ('.lock', '.tmp')
                or not path.is_file() or path.stat().st_size > 2 << 20):
            continue
        (making/inside).parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(path, making/inside)
    if making.exists():
        making.rename(copies/name)
    for old in sorted(p for p in copies.glob('2*') if p.is_dir())[:-COPIES]:
        shutil.rmtree(old)


def install(home):
    """Put a finished new build in place before the program is started. True when it did."""
    fresh, current, old = home/'next', home/'program', home/'program-before'
    if not (fresh/'build.json').is_file():
        return False
    safety(home)
    if old.exists():
        shutil.rmtree(old)
    if current.exists():
        current.rename(old)
    try:
        fresh.rename(current)
    except OSError:
        if old.exists():
            old.rename(current)
        raise
    return True


def take_back(home):
    """The new build did not start. The one before it comes back. True when there is one."""
    current, old, failed = home/'program', home/'program-before', home/'program-failed'
    if not (old/PROGRAM).is_file():
        return False
    if failed.exists():
        shutil.rmtree(failed)
    current.rename(failed)
    old.rename(current)
    return True


def own_environment(home):
    """Everything Studio writes goes under HOME. Other Studio variables are dropped."""
    data = home/'data'
    # Tests ask for the stand-in capture engine. A shortcut never sets this.
    keep = {'LOGICCUT_MOCK_OBS', 'LOGICCUT_PROCESSING_FOLDER', 'LOGICCUT_PYTHON'}
    env = {k: v for k, v in os.environ.items() if not k.upper().startswith('LOGICCUT_') or k.upper() in keep}
    folders = {'LOGICCUT_ARTIFACT_DIR': 'library', 'LOGICCUT_AUTH_HOME': 'account',
               'WEBVIEW2_USER_DATA_FOLDER': 'webview', 'TEMP': 'temp', 'TMP': 'temp'}
    for name, folder in folders.items():
        (data/folder).mkdir(parents=True, exist_ok=True)
        env[name] = str(data/folder)
    return env


def main():
    home, more = Path(sys.argv[1]).resolve(), sys.argv[2:]
    again = '--again' in more
    place = next((s[8:] for s in more if s.startswith('--place=')), '')
    logs = home/'logs'
    logs.mkdir(parents=True, exist_ok=True)
    app = None

    def note(text):
        with (logs/'server.log').open('a', encoding='utf-8') as file:
            file.write(f'{datetime.datetime.now().isoformat(timespec="milliseconds")} {text}\n')

    def newer():
        try:
            return json.loads((home/'next/build.json').read_text(encoding='utf-8'))['id']
        except (OSError, ValueError, KeyError):
            return None

    def leaving():
        nonlocal place
        place = next(map(where, handles(app.pid)), '')

    watch = Watch(pages(home), newer, note)
    if '--back' in more:
        watch.note = 'The new version did not start, so this is the one before it.'
    server, until = None, time.monotonic()+(20 if again else 0)
    while server is None:
        try:
            server = Server(watch, lambda: {'name': TITLE, 'pid': app.pid if app else 0, 'server': os.getpid(), 'pages': watch.pages, 'loaded': watch.loaded}, leaving)
        except OSError:
            # Right after a restart Windows may still hold the address for a moment.
            if time.monotonic() >= until:
                break
            time.sleep(.2)
    if server is None:
        for _ in range(40):
            pid = already_open()
            if pid is None or pid and front(pid):
                break
            time.sleep(.25)
        if pid is None:
            tell(f'Another program is using {ADDRESS}, which Studio Dev needs. Close it, then try again.')
        return
    if not again:
        (logs/'server.log').write_text('', encoding='utf-8')
    fresh = False
    try:
        fresh = install(home)
    except OSError as error:
        note(f'The new build was not put in place: {error}')
    program = home/'program'/PROGRAM
    if not program.is_file():
        tell('Studio Dev has not been built yet. Run scripts/dev/build.py first.')
        return
    threading.Thread(target=server.serve_forever, daemon=True).start()
    threading.Thread(target=watch.run, daemon=True).start()
    if (logs/'studio.log').exists():
        os.replace(logs/'studio.log', logs/'studio-before.log')
    started = time.monotonic()
    startup = subprocess.STARTUPINFO()
    if QUIET:
        startup.dwFlags, startup.wShowWindow = subprocess.STARTF_USESHOWWINDOW, 0
    with (logs/'studio.log').open('wb') as log:
        app = subprocess.Popen([str(program), *['--verify-ui']*QUIET], cwd=ROOT, env=own_environment(home), stdin=subprocess.DEVNULL,
                               stdout=log, stderr=log, startupinfo=startup, creationflags=subprocess.CREATE_NO_WINDOW)
    note(f'Studio opened, process {app.pid}, {"new build, " if fresh else ""}pages {watch.folder} at {ADDRESS}')
    if place:
        while app.poll() is None and time.monotonic()-started < 30:
            if found := handles(app.pid):
                put(found[0], place)
                break
            time.sleep(.05)
    code = app.wait()
    lasted = time.monotonic()-started
    note(f'Studio closed after {lasted:.1f} s, code {code}')
    back = bool(fresh and code and lasted < 30 and take_back(home))
    server.shutdown()
    server.server_close()
    if back or watch.again.is_set():
        note('Studio opens again'+(' with the build before' if back else ''))
        subprocess.Popen([sys.executable, str(Path(__file__).resolve()), str(home), '--again', *['--back']*back, *[f'--place={place}']*bool(place)],
                         cwd=home, close_fds=True)
        return
    if code:
        tell(f'Studio Dev closed with a problem. The details are in\n{logs/"studio.log"}')


if __name__ == '__main__':
    main()
