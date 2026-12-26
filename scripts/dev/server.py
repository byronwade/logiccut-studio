"""Serve the pages of LogicCut Studio Dev and tell open windows what changed.

This computer only, reading only, and only from one page folder. The page
script it adds (live.js) lives here, outside the pages, so a release can never
hold it.
"""
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import queue
import shutil
import socket
import subprocess
import threading
import time
from urllib.parse import unquote, urlsplit

ROOT = Path(__file__).resolve().parents[2]
CONFIG = ROOT/'crates/studio-app/tauri.conf.json'
CLIENT = Path(__file__).with_name('live.js')
# The program is built for this address, so the port can't change on its own.
# Tests use another port, and a program built for that one.
HOST, PORT = '127.0.0.1', int(os.environ.get('LOGICCUT_DEV_PORT') or 47823)
ADDRESS = f'http://{HOST}:{PORT}'
STEP = .2
QUIET = .6  # A change is often saved in several files. Wait until they rest.
STYLE = .35  # A style alone goes in sooner.

# Windows lets other programs change what .js means, so name the types here.
TYPES = {'.html': 'text/html; charset=utf-8', '.js': 'text/javascript; charset=utf-8', '.css': 'text/css; charset=utf-8',
         '.svg': 'image/svg+xml', '.json': 'application/json', '.woff2': 'font/woff2', '.txt': 'text/plain; charset=utf-8'}
HIDDEN = getattr(subprocess, 'CREATE_NO_WINDOW', 0)


def pages(home):
    """The joined pages in HOME, or studio-ui when there are none."""
    made = home/'pages'
    return made if (made/'prototype.html').is_file() else ROOT/'studio-ui'


def policy():
    """The same page rules as the app. Tauri doesn't add them to a local address."""
    return json.loads(CONFIG.read_text(encoding='utf-8'))['app']['security']['csp']


def marks(folder):
    found = {}
    for path in folder.rglob('*'):
        try:
            if path.is_file():
                info = path.stat()
                found[path.relative_to(folder).as_posix()] = (info.st_mtime_ns, info.st_size)
        except OSError:
            pass  # It is being replaced. The next look finds it.
    return found


def digest(path):
    try:
        return hashlib.sha256(path.read_bytes()).hexdigest()
    except OSError:
        return None


# Reads all scripts in one go. Starting Node once for each took 20 seconds on a busy PC.
READ = """const fs=require('fs'),vm=require('vm'),bad=[];
for(const f of process.argv.slice(1))try{new vm.Script(fs.readFileSync(f,'utf8'),{filename:f})}catch{bad.push(f)}
console.log(JSON.stringify(bad))"""


def doubtful(node, folder, names):
    """The scripts that need a closer look. All of them when the quick look fails."""
    names = [n for n in names if n.endswith('.js') and (folder/n).is_file()]
    if not node or not names:
        return []
    try:
        done = subprocess.run([node, '-e', READ, *(str(folder/n) for n in names)], capture_output=True, text=True,
                              encoding='utf-8', errors='replace', timeout=30, creationflags=HIDDEN)
        bad = set(json.loads(done.stdout))
    except (OSError, ValueError, subprocess.TimeoutExpired):
        return names
    return [n for n in names if str(folder/n) in bad]


def broken(folder, names):
    """The first script that can't run, in words for the window."""
    node = shutil.which('node')
    for name in doubtful(node, folder, names):
        try:
            check = subprocess.run([node, '--check', str(folder/name)], capture_output=True, text=True,
                                   encoding='utf-8', errors='replace', timeout=20, creationflags=HIDDEN)
        except (OSError, subprocess.TimeoutExpired):
            continue
        if check.returncode:
            lines = check.stderr.splitlines()
            line = lines[0].rsplit(':', 1)[-1] if lines else '?'
            reason = next((s for s in lines if 'Error:' in s), 'It cannot run.')
            return f'{name}, line {line}: {reason}'
    return None


class Watch:
    """Looks for changes and passes them to every open window."""

    def __init__(self, folder, program=None, log=print):
        self.folder = folder
        self.program, self.log = program, log  # program() names a finished build that isn't open yet.
        self.again = threading.Event()  # The window closes to come back with a new build.
        self.note = None  # One thing to say in the window after a start.
        self.windows, self.lock, self.stop = set(), threading.Lock(), threading.Event()
        self.seen = marks(folder)
        self.known = {name: digest(folder/name) for name in self.seen}
        self.pending = set()
        self.pages, self.build, self.fault = 0, None, None
        self.loaded = None  # The page set a window opened last. The same number as pages when it is up to date.

    def send(self, event):
        self.log(json.dumps(event))
        with self.lock:
            for window in self.windows:
                window.put(event)

    def join(self):
        window = queue.Queue()
        with self.lock:
            self.windows.add(window)
            window.put({'type': 'hello', 'pages': self.pages, 'build': self.build, 'fault': self.fault, 'renews': True, 'note': self.note})
            self.note = None
            self.loaded = self.pages
        self.log(f'A window has page set {self.pages}')
        return window

    def leave(self, window):
        with self.lock:
            self.windows.discard(window)

    def run(self):
        waiting, rested = set(), time.monotonic()
        while not self.stop.wait(STEP):
            now = marks(self.folder)
            moved = {n for n in now.keys() | self.seen.keys() if now.get(n) != self.seen.get(n)}
            self.seen = now
            if moved:
                waiting |= moved
                rested = time.monotonic()
            elif waiting:
                alone = all(n.endswith('.css') for n in waiting)
                if time.monotonic()-rested >= (STYLE if alone else QUIET):
                    self.settle(waiting)
                    waiting = set()
            build = self.program() if self.program else None
            if build != self.build:
                self.build = build
                if build:
                    self.send({'type': 'build', 'build': build})

    def settle(self, names):
        changed = []
        for name in sorted(names):
            fresh = digest(self.folder/name)
            if fresh != self.known.get(name):
                self.known[name] = fresh
                changed.append(name)
        styles = [n for n in changed if n.endswith('.css') and self.known[n]]
        rest = [n for n in changed if n not in styles and not n.endswith('.txt')]
        if not rest:
            # Styles that belong to new scripts come with the reload. The page in use would look wrong with them.
            if styles and not self.pending:
                self.send({'type': 'style', 'files': styles})
            return
        # Check everything that changed since the last good set, not only the newest file.
        self.pending |= set(rest)
        self.fault = broken(self.folder, sorted(self.pending))
        if self.fault:
            return self.send({'type': 'fault', 'text': self.fault})
        self.pending = set()
        self.pages += 1
        self.send({'type': 'pages', 'pages': self.pages, 'files': rest})


class Server(ThreadingHTTPServer):
    daemon_threads = True
    # Windows would otherwise let a second program share the port.
    allow_reuse_address = False

    def __init__(self, watch, status, leaving=lambda: None):
        self.watch, self.status, self.leaving = watch, status, leaving
        super().__init__((HOST, PORT), Pages)

    def server_bind(self):
        if hasattr(socket, 'SO_EXCLUSIVEADDRUSE'):
            self.socket.setsockopt(socket.SOL_SOCKET, socket.SO_EXCLUSIVEADDRUSE, 1)
        super().server_bind()

    def handle_error(self, request, client_address):
        pass  # A window closed while it was being answered.


class Pages(BaseHTTPRequestHandler):
    protocol_version = 'HTTP/1.1'

    def log_message(self, *_):
        pass

    def reply(self, code, kind, body=None, **more):
        self.send_response(code)
        self.send_header('Content-Type', kind)
        for name, value in more.items():
            self.send_header(name.replace('_', '-'), value)
        self.send_header('Cache-Control', 'no-store')
        self.send_header('X-Content-Type-Options', 'nosniff')
        self.send_header('Cross-Origin-Resource-Policy', 'same-origin')
        self.send_header('Referrer-Policy', 'no-referrer')
        if body is None:
            self.send_header('Connection', 'close')
        else:
            self.send_header('Content-Length', str(len(body)))
        self.end_headers()
        if body is not None:
            self.wfile.write(body)

    def do_GET(self):
        if self.headers.get('Host') != f'{HOST}:{PORT}':
            return self.reply(403, 'text/plain', b'This address is only for LogicCut Studio Dev.')
        path = unquote(urlsplit(self.path).path)
        if path == '/__dev/status':
            return self.reply(200, TYPES['.json'], json.dumps(self.server.status()).encode())
        if path == '/__dev/live.js':
            return self.reply(200, TYPES['.js'], CLIENT.read_bytes())
        if path == '/__dev/changes':
            return self.changes()
        name = path.lstrip('/')
        # Check the name before Windows sees it. Looking up \\computer\share would sign in to that computer.
        if not name or any(c in name for c in '\\:\0') or '..' in name.split('/'):
            return self.reply(404, 'text/plain', b'Not found')
        folder = self.server.watch.folder
        try:
            file = (folder/name).resolve()
            fits = file.is_relative_to(folder.resolve()) and file.is_file()
            body = file.read_bytes() if fits else None
        except (OSError, ValueError):
            return self.reply(503, 'text/plain', b'This file is being saved.')
        if body is None:
            return self.reply(404, 'text/plain', b'Not found')
        kind = TYPES.get(file.suffix, 'application/octet-stream')
        if file.suffix != '.html':
            return self.reply(200, kind, body)
        # First in the page, so it can still help when an app script is broken.
        mark = b'<meta charset="UTF-8">'
        body = body.replace(mark, mark+b'<script src="/__dev/live.js"></script>', 1)
        self.reply(200, kind, body, Content_Security_Policy=policy())

    def do_POST(self):
        # Another website could reach this address too, but it can't send this header here.
        self.close_connection = True
        name = urlsplit(self.path).path
        ours = (self.headers.get('Host') == f'{HOST}:{PORT}' and self.headers.get('Origin') == ADDRESS
                and self.headers.get('X-Studio-Dev') == '1')
        if not ours or name not in ('/__dev/again', '/__dev/stay'):
            return self.reply(403, 'text/plain', b'Not allowed')
        if name == '/__dev/again':
            self.server.leaving()
            self.server.watch.again.set()
        else:
            self.server.watch.again.clear()
        self.reply(200, TYPES['.json'], b'{}')

    def changes(self):
        window = self.server.watch.join()
        self.close_connection = True
        try:
            self.reply(200, 'text/event-stream')
            while True:
                try:
                    text = 'data: '+json.dumps(window.get(timeout=10))+'\n\n'
                except queue.Empty:
                    text = ': here\n\n'
                self.wfile.write(text.encode())
                self.wfile.flush()
        except OSError:
            pass
        finally:
            self.server.watch.leave(window)
