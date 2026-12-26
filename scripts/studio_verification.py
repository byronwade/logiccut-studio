"""Serial process ownership and HTTP helpers shared by Phase 8 verification."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import time
import urllib.error
import urllib.parse
import urllib.request

ROOT = Path(__file__).resolve().parents[1]
ARTIFACTS = Path(os.environ.get('LOGICCUT_ARTIFACT_DIR', ROOT/'target'))
ARTIFACTS.mkdir(parents=True, exist_ok=True)

EXTERNAL = ARTIFACTS
EXTERNAL.mkdir(parents=True, exist_ok=True)
HTTP = urllib.request.build_opener(urllib.request.ProxyHandler({}))


def isolated_auth_file():
    home = Path(os.environ['LOGICCUT_AUTH_HOME']).resolve()
    protected = (Path.home()/'.codex').resolve()
    assert home != protected and not home.is_relative_to(protected), 'Verification requires an isolated Studio account'
    path = (home/'auth.json').resolve()
    assert path.parent == home, 'Studio auth file must not alias another account store'
    return path


def auth_hash():
    return hashlib.sha256(isolated_auth_file().read_bytes()).hexdigest()


def isolated_auth_state():
    path = isolated_auth_file()
    raw = path.read_bytes()
    account = json.loads(raw)
    tokens = account.get('tokens', {})
    assert account.get('auth_mode') == 'chatgpt', 'Live verification requires ChatGPT authentication'
    assert all(isinstance(tokens.get(key), str) and tokens[key].strip()
               for key in ['account_id', 'access_token', 'id_token', 'refresh_token']), 'Studio account credentials must be complete'
    # Compare identity, not rotating OAuth secrets. No credential crosses reports.
    return dict(home=str(path.parent), account_sha256=hashlib.sha256(tokens['account_id'].encode()).hexdigest(),
                credential_sha256=hashlib.sha256(raw).hexdigest())


class Gateway:
    def __init__(self, name, live=False, env=None):
        self.name, self.live, self.overrides = name, live, env or {}
        self.child = self.log = None

    def __enter__(self):
        metadata = ARTIFACTS/'phase6-server.json'
        metadata.unlink(missing_ok=True)
        self.exe = Path(os.environ.get('LOGICCUT_VERIFY_EXE', ROOT/'target/release/logiccut-studio.exe'))
        env = dict(os.environ, PYTHONDONTWRITEBYTECODE='1', TEMP=str(EXTERNAL), TMP=str(EXTERNAL))
        env.update(self.overrides)
        if self.live:
            env.pop('LOGICCUT_MOCK_OBS', None)
        else:
            env['LOGICCUT_MOCK_OBS'] = '1'
        self.logpath = EXTERNAL/(self.name+'-studio.log')
        self.log = self.logpath.open('wb')
        argv = [str(self.exe), '--serve-ui']
        self.child = subprocess.Popen(argv, cwd=ROOT, env=env, stdout=self.log, stderr=self.log, creationflags=subprocess.CREATE_NO_WINDOW)
        deadline = time.monotonic()+60
        try:
            while not metadata.exists() or metadata.stat().st_size==0:
                assert self.child.poll() is None and time.monotonic()<deadline, 'Studio startup failed'
                time.sleep(.05)
            receipt = json.loads(metadata.read_text())
            assert receipt['pid']==self.child.pid, 'Server ownership mismatch'
            parts = urllib.parse.urlsplit(receipt['url'])
            self.origin = f'{parts.scheme}://{parts.netloc}'
            self.token = urllib.parse.parse_qs(parts.fragment)['token'][0]
            self.port = parts.port
            if self.live:
                # Studio opens with no camera or microphone on. Live tests choose their own.
                camera = next(c for c in self.tool('obs_list_cameras')['connected_cameras'] if 'c922' in c['name'].lower())
                self.tool('obs_select_camera', camera)
                self.api('connect_microphone', next(m for m in self.api('microphones')['microphones'] if 'Shure MV7+' in m['name']))
            return self
        except BaseException:
            self.__exit__(None, None, None)
            raise

    def request(self, op, args=None, token=None, headers=None, raw=None, path='/api'):
        head = {'Content-Type':'application/json', 'X-Studio-Token':self.token if token is None else token}
        head.update(headers or {})
        body = raw if raw is not None else json.dumps(dict(op=op, args=args or {})).encode()
        req = urllib.request.Request(self.origin+path, data=body, headers=head)
        try:
            response = HTTP.open(req, timeout=150)
        except urllib.error.HTTPError as response:
            return response.code, dict(response.headers), response.read()
        with response:
            return response.status, dict(response.headers), response.read()

    def api(self, op, args=None):
        code, _, body = self.request(op, args)
        assert code==200, f'{op}: HTTP {code}'
        value = json.loads(body)
        if not value['ok']:
            raise RuntimeError(value['error'])
        return value['result']

    def tool(self, name, args=None):
        return self.api('tool', dict(tool=name, arguments=args or {}))

    def stream(self, prompt):
        request = urllib.request.Request(self.origin+'/api/chat/stream', data=json.dumps(dict(op='chat',args=dict(prompt=prompt,model='gpt-6.1-sol'))).encode(), headers={'Content-Type':'application/json','X-Studio-Token':self.token})
        events, result = [], None
        start = time.perf_counter()
        with HTTP.open(request, timeout=150) as response:
            assert response.headers['Content-Type']=='text/event-stream'
            for line in response:
                if not line.startswith(b'data: '):
                    continue
                event = json.loads(line[6:])
                event['elapsed_ms'] = round((time.perf_counter()-start)*1000,3)
                events.append(event)
                if event['type']=='error':
                    raise RuntimeError(event['error'])
                if event['type']=='complete':
                    result = event['result']
        assert result, 'Streaming connection ended without completion'
        return dict(prompt=prompt, events=events, total_ms=round((time.perf_counter()-start)*1000,3), progress_first_ms=events[0]['elapsed_ms'], model_ttft_ms=next((e['elapsed_ms'] for e in events if e['type']=='model_delta'),None), result=result)

    def __exit__(self, *_):
        if self.child and self.child.poll() is None:
            try:
                self.api('auth',dict(action='cancel_login'))
                self.api('shutdown')
                self.child.wait(timeout=25)
            except Exception:
                self.child.terminate()
                self.child.wait(timeout=10)
        if self.log:
            self.log.close()


def write_report(name, report):
    (ARTIFACTS/name).write_text(json.dumps(report,indent=2),encoding='utf-8')
    print(json.dumps(report,indent=2),flush=True)
