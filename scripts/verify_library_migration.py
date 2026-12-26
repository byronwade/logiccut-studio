"""Exercise a packaged Windows Studio library with synthetic, isolated local data.

Run serially. This creates a fresh package copy and two disposable installation
roots. Neither the user's library nor the supplied installation is launched.
The GUI passes use the mock compositor, a private WebView profile and local
CDP. No device, server, provider credential or existing project is needed.
"""
from __future__ import annotations

import argparse
import base64
import ctypes
import hashlib
import json
import math
import os
from pathlib import Path
import shutil
import socket
import stat
import struct
import subprocess
import tempfile
import time
import urllib.request
import uuid
import wave

from playwright.sync_api import sync_playwright


APP = "logiccut-studio.exe"
OBS = "obs-runtime/bin/64bit/obs.dll"
SETTINGS = "phase6-settings.json"
VAULT = "phase6-destinations.json"
MARKER = ".studio-library-v1.json"
CREATE = getattr(subprocess, "CREATE_NO_WINDOW", 0)
NOW = "LogicCut-Studio-v9.0.0-win64"
OLD = "LogicCut-Studio-v0.1.0-preview.9-win64"
LOCKED = "LogicCut-Studio-v0.1.0-preview.8-win64"


def require(test, reason):
    if not test:
        raise AssertionError(reason)


def data(path: Path):
    return json.loads(path.read_text(encoding="utf-8-sig"))


def ordinary(path: Path):
    info = path.lstat()
    require(not stat.S_ISLNK(info.st_mode) and not (
        getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT
    ), "Use an ordinary local test folder without links or junctions.")
    return info


def checksum(path: Path):
    ordinary(path)
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def snapshot(root: Path):
    """Include directories. A create-delete cycle normally changes their mtimes."""
    result = {}
    pending = [root]
    while pending:
        path = pending.pop()
        item = ordinary(path)
        result[path.relative_to(root).as_posix()] = (item.st_mtime_ns, item.st_size, item.st_ino)
        if stat.S_ISDIR(item.st_mode):
            pending.extend(path.iterdir())
        else:
            require(stat.S_ISREG(item.st_mode), "Unexpected file type in disposable package.")
    return result


def stable(root: Path, previous, label):
    current = snapshot(root)
    changed = sorted(k for k in set(previous) | set(current) if previous.get(k) != current.get(k))
    require(not changed, f"{label} changed at {changed[:3]}")


def copy_file(source: Path, destination: Path):
    require(ordinary(source) and source.is_file(), "Missing package file " + str(source.name))
    destination.parent.mkdir(parents=True, exist_ok=True)
    require(not destination.exists(), "The disposable package must be fresh.")
    shutil.copyfile(source, destination)
    require(checksum(source) == checksum(destination), "Package copy is incomplete.")


def packaged(path: Path, root: Path):
    """Copy only application components. Never enumerate the original target."""
    for parent in [path, *path.parents[:-1]]:
        ordinary(parent)
    output = root / "releases" / NOW
    roots = [APP, OBS, "scripts/studio_movie.py", "scripts/studio_movie_exchange.py"]
    for f in path.iterdir():
        if f.is_file() and f.suffix.lower() == ".dll":
            roots.append(f.name)
    for file in roots:
        src = path / file
        require(src.is_relative_to(path), "Unexpected packaged path.")
        for parent in src.parents:
            if parent == path:
                break
            ordinary(parent)
        copy_file(src, output / file)
    require((path / "bin/python/python.exe").is_file(), "Package CPython in bin/python first.")
    for rel in ("bin", "bin/python", "bin/ffmpeg", "ffmpeg/bin", ""):
        folder = path / rel
        if not folder.is_dir():
            continue
        ordinary(folder)
        for src in folder.iterdir():
            if not src.is_file():
                continue
            name = src.name.lower()
            if rel == "bin/python":
                keep = src.suffix.lower() in (".dll", ".exe", ".pyd", ".zip", "._pth", ".cat")
            else:
                keep = name in ("ffmpeg.exe", "ffprobe.exe") or (rel and src.suffix.lower() == ".dll")
            if keep:
                copy_file(src, output / rel / src.name)
    binary = lambda name: next((output / sub / name for sub in ("bin","bin/ffmpeg","ffmpeg/bin","")
                                if (output / sub / name).is_file()), None)
    require(binary("ffprobe.exe") and binary("ffmpeg.exe"), "Package the FFmpeg and ffprobe binaries first.")
    # The earlier version is recognized by adjacent desktop and OBS binaries.
    # It needs no worker or dependency tree. Never run this installation.
    previous = output.parent / OLD
    for file in (APP, OBS):
        copy_file(output/file, previous/file)
    return output, previous, binary("ffmpeg.exe")


def environment(test: Path, name: str):
    home = test/"profiles"/name
    local = home/"AppData"/"Local"
    values = {
        "USERPROFILE":home, "HOME":home, "LOCALAPPDATA":local, "APPDATA":home/"AppData"/"Roaming",
        "TEMP":home/"Temp", "TMP":home/"Temp", "CODEX_HOME":home/".codex",
        "LOGICCUT_AUTH_HOME":home/"isolated-signin",
    }
    for directory in values.values():
        directory.mkdir(parents=True, exist_ok=True)
    env = {k:v for k,v in os.environ.items() if k.upper() in {
        "SYSTEMROOT", "WINDIR", "PROGRAMDATA", "PROGRAMFILES", "PROGRAMFILES(X86)", "PROGRAMW6432",
        "COMSPEC", "COMMONPROGRAMFILES", "COMMONPROGRAMFILES(X86)", "COMMONPROGRAMW6432",
        "PROCESSOR_ARCHITECTURE", "NUMBER_OF_PROCESSORS", "USERNAME", "SESSIONNAME",
        "SYSTEMDRIVE", "OS", "PATHEXT", "ALLUSERSPROFILE", "PUBLIC", "USERDOMAIN",
    }}
    system = Path(os.environ["SystemRoot"])
    env.update({key:str(folder) for key,folder in values.items()})
    env.update(PATH=os.pathsep.join(map(str,(system/"System32", system))), LOGICCUT_MOCK_OBS="1",
               HOMEDRIVE=home.drive, HOMEPATH=str(home)[len(home.drive):], NO_PROXY="127.0.0.1,localhost")
    library = local/"LogicCut Studio"/"Library"
    require(library.is_relative_to(test) and str(local) != os.getenv("LOCALAPPDATA"), "Profile isolation failed.")
    return env, library


def decrypt_fixture(path_or_bytes):
    """Only call with DPAPI data just created by the synthetic test profile."""
    class Blob(ctypes.Structure):
        _fields_ = [("size", ctypes.c_ulong), ("ptr", ctypes.c_void_p)]
    raw = base64.b64decode(path_or_bytes, validate=True)
    buf = ctypes.create_string_buffer(raw)
    incoming, outgoing = Blob(len(raw), ctypes.addressof(buf)), Blob()
    crypt = ctypes.WinDLL("crypt32", use_last_error=True).CryptUnprotectData
    crypt.argtypes = [ctypes.POINTER(Blob), *([ctypes.c_void_p]*4), ctypes.c_ulong, ctypes.POINTER(Blob)]
    crypt.restype = ctypes.c_int
    free = ctypes.WinDLL("kernel32").LocalFree
    free.argtypes, free.restype = [ctypes.c_void_p], ctypes.c_void_p
    require(crypt(ctypes.byref(incoming),None,None,None,None,1,ctypes.byref(outgoing)), "Synthetic DPAPI verification failed.")
    try:
        return ctypes.string_at(outgoing.ptr, outgoing.size)
    finally:
        free(outgoing.ptr)


def media(folder: Path, ffmpeg: Path, env):
    folder.mkdir(parents=True, exist_ok=True)
    camera = folder/"Wide shot · 01.mp4"
    microphone = folder/"Voice track.wav"
    subprocess.run([str(ffmpeg), "-nostdin", "-v", "error", "-filter_threads", "1",
                    "-f", "lavfi", "-i", "testsrc2=size=192x108:rate=30:duration=2",
                    "-an", "-c:v", "libx264", "-threads", "1", "-preset", "ultrafast",
                    "-pix_fmt", "yuv420p", "-n", str(camera)],
                   cwd=folder, env=env, check=True, timeout=75, creationflags=CREATE)
    samples = [int(2600*math.sin(n*math.tau*220/48000)) for n in range(96000)]
    with wave.open(str(microphone), "wb") as audio:
        audio.setparams((1, 2, 48000, 0, "NONE", "NONE"))
        audio.writeframes(struct.pack("<96000h", *samples))
    return camera,microphone


def wait(page, predicate, seconds=45):
    deadline=time.monotonic()+seconds
    while not page.evaluate(predicate):
        require(time.monotonic()<deadline,"The isolated app did not reach the expected state.")
        page.wait_for_timeout(125)


def ui(exe: Path, env, data_root: Path, stage: str, test_fn):
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    launch = dict(env, LOGICCUT_ARTIFACT_DIR=str(data_root),
                  WEBVIEW2_USER_DATA_FOLDER=str(Path(env["USERPROFILE"])/("web-"+stage)),
                  WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=(
                      f"--remote-debugging-port={port} --remote-debugging-address=127.0.0.1 "
                      "--disable-background-networking --mute-audio --no-first-run"))
    http = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    print("Mock desktop", stage, flush=True)
    child = subprocess.Popen([str(exe),"--verify-ui"], cwd=exe.parent, env=launch, creationflags=CREATE)
    try:
        deadline = time.monotonic()+100
        while time.monotonic() < deadline:
            require(child.poll() is None, f"Studio exited early during {stage}.")
            try:
                version = json.load(http.open(f"http://127.0.0.1:{port}/json/version", timeout=1))
                break
            except OSError:
                time.sleep(.25)
        else:
            raise RuntimeError("Studio verification profile did not start.")
        with sync_playwright() as engine:
            browser = engine.chromium.connect_over_cdp(version["webSocketDebuggerUrl"])
            while time.monotonic() < deadline:
                pages = [p for ctx in browser.contexts for p in ctx.pages if "tauri.localhost" in p.url]
                if pages:
                    break
                time.sleep(.25)
            require(pages,"No app WebView.")
            p = pages[0]
            p.set_default_timeout(35000)
            errors=[]
            p.on("pageerror",lambda e:errors.append(type(e).__name__))
            try:
                wait(p,"() => !!window.studio?.state?.studio && !!document.querySelector('#movieDesk') && !projectDesk.loading()")
                require(p.evaluate("studio.state.studio.obs_mode!=='native'"),"Expected mock capture only.")
                result=test_fn(p)
                require(not errors,"Studio reported a WebView error.")
            finally:
                try:
                    p.evaluate("document.querySelector('#windowClose').click()")
                except Exception:
                    pass
        child.wait(timeout=30)
        require(child.returncode==0,f"Unexpected desktop exit code during {stage}.")
        return result
    finally:
        if child.poll() is None:
            child.terminate()
            child.wait(timeout=12)


def seed(p, paths, key):
    return p.evaluate("""async input=>{
        const [picture,voice]=input.paths;
        await projectDesk.open(null,null,'Disposable rehearsal');
        const settings=structuredClone(studio.state.settings);
        settings.movieShortcuts={...settings.movieShortcuts,split:'Ctrl+Shift+F7'};
        studio.state.settings.movieShortcuts=settings.movieShortcuts;
        await api('settings',settings);
        await api('destination_save',{id:'test-only',name:'Private test sink',enabled:false,
            server_url:'rtmps://example.invalid/never-start',stream_key:input.key});
        await editorDesk.importSession({name:'Library rehearsal',width:192,height:108,fps:30,duration:2,
          layers:[{name:'Camera',role:'picture',clips:[{path:picture}]},
            {name:'Speech',role:'dialogue',clips:[{path:voice}]},
            {name:'Caption',role:'title',clips:[{text:'Second take',size:18,x:0,y:35,w:192,h:34}]}]});
        editorDesk.open();
        const doc=editorDesk.serialize();
        const edit=doc.items.find(d=>d.id===doc.current).data;
        const camera=edit.clips.find(c=>c.kind==='video');
        await editorDesk.action({tool:'movie',op:'split',clip:camera.id,at:1});
        await editorDesk.drain();
        const saved=await projectDesk.save(true,true,'Synthetic migration master');
        return {id:saved.id,revision:saved.revision,count:editorDesk.context().clipCount};
    }""",{"paths":list(map(str,paths)), "key":key})


def inspect_reopened(p, saved, expected, proof):
    status=p.evaluate("""async id=>{
        await projectDesk.open(id);
        editorDesk.open();
        await editorDesk.drain();
        const doc=editorDesk.serialize();
        const data=doc.items.find(d=>d.id===doc.current).data;
        const destination=(await api('destinations')).targets.find(d=>d.id==='test-only');
        return {paths:data.assets.map(a=>a.path),offline:data.assets.some(a=>a.offline||a.changed),
                visible:editorDesk.context().assets.length,count:data.clips.length,
                regions:data.clips.filter(c=>c.kind==='video').map(c=>[c.at,c.n,c.src||0]).sort((a,b)=>a[0]-b[0]),
                shortcut:studio.state.settings.movieShortcuts?.split,
                protected:!!(destination&&!destination.enabled&&destination.key_present)};
    }""",saved["id"])
    require({Path(f) for f in status.pop("paths")} == set(expected),"An input still points to the old installation.")
    require(not status["offline"] and status["visible"]==2, "Rebased media was not authorized by Studio.")
    require(status["count"]==4 and status["regions"]==[[0,30,0],[30,30,1]], "The source cuts changed.")
    require(status["shortcut"]=="Ctrl+Shift+F7" and status["protected"], "Settings or disabled output did not reopen.")
    p.evaluate("editorDesk.action({tool:'movie',op:'seek',at:1.25})")
    wait(p,"()=>Array.from(document.querySelectorAll('#moviePlane video')).some(v=>v.videoWidth===192&&v.readyState>=2)")
    p.screenshot(path=proof)
    changed=p.evaluate("""async()=>{
        const label=editorDesk.context().clips.find(c=>c.kind==='title');
        await editorDesk.action({tool:'movie',op:'content',clip:label.id,text:'After migration'});
        const next=await projectDesk.save(true);
        return next.revision;
    }""")
    require(changed and changed!=saved["revision"],"The migrated project could not be edited.")
    return status


def prepare(exe: Path, env, name, expected):
    require(Path(name).name == name, "A previous installation name is required.")
    require("LOGICCUT_ARTIFACT_DIR" not in env, "The library preflight cannot use a test override.")
    result=subprocess.run([str(exe),"--prepare-library",name], cwd=exe.parent, env=env, timeout=100,
                          creationflags=CREATE, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    require(result.returncode==expected, f"Library preflight returned {result.returncode}, expected {expected}.")
    return result.returncode


def check_ciphertext(folder, saved, media_paths, key):
    home=folder/"productions"/saved["id"]
    version=home/(saved["revision"]+".lcs")
    working=home/"working.lcs"
    for f in [working, version]:
        encrypted=f.read_bytes()
        require(b"Synthetic migration master" not in encrypted, "Unprotected project.")
        decoded=json.loads(decrypt_fixture(encrypted))
        require(decoded["format"]=="logiccut-production/1", "Unexpected production format.")
        movie=decoded["edit"]["movie"]
        data=next(i["data"] for i in movie["items"] if i["id"]==movie["current"])
        require({Path(a["path"]) for a in data["assets"]} == set(media_paths), "Unexpected saved locations.")
        require(len(data["clips"])==4, "Expected four editable clips in the encrypted file.")
    protected=folder/VAULT
    require(key.encode() not in protected.read_bytes(), "The synthetic key was saved as plaintext.")
    vault=json.loads(protected.read_text(encoding="utf-8"))
    require(decrypt_fixture(vault["keys"]["test-only"])==key.encode(), "The test key changed.")
    return [working,version,protected,folder/SETTINGS,*media_paths]


def run(package: Path, out: Path):
    require(os.name=="nt","Windows DPAPI, Studio and WebView2 are required.")
    require(out.is_absolute() and package.is_absolute() and not out.resolve().is_relative_to(package.resolve()),
            "Place the disposable test directory outside the installation.")
    out.mkdir(parents=True,exist_ok=True)
    for parent in [out,*out.parents[:-1]]:
        ordinary(parent)
    test=Path(tempfile.mkdtemp(prefix="l-",dir=out))
    print("Disposable package",test,flush=True)
    root,previous,ffmpeg=packaged(package,test)
    exe=root/APP
    legacy=previous/"target"
    baseline=snapshot(root)
    originals={p:checksum(root/p) for p in baseline if (root/p).is_file()}
    source_env,unused=environment(test,"seed")
    media_paths=media(legacy/"recordings",ffmpeg,source_env)
    key=uuid.uuid4().hex
    saved=ui(exe,source_env,legacy,"build",lambda p:seed(p,media_paths,key))
    require(saved["count"]==4,"Could not prepare the split timeline.")
    require(not unused.exists(), "Seed touched a second library.")
    stable(root,baseline,"Application root during fixture generation")
    paths=check_ciphertext(legacy,saved,media_paths,key)
    expected={f.relative_to(legacy):checksum(f) for f in paths}
    # Synthetic decoys must never enter the live storage, even when adjacent
    # to a valid profile. No real account, WebView or installer data are read.
    decoys=["Codex/auth.json","phase6-server.json","debug/studio-cache.bin",
            ".connected-apps/active.json","recordings/auth.json","shots/new/worker.py"]
    for name in decoys:
        f=legacy/name
        f.parent.mkdir(parents=True,exist_ok=True)
        require(not f.exists(),"Unexpected synthetic filename collision.")
        f.write_text('{"synthetic":"ignore this sentinel"}',encoding="utf-8")
    old_snapshot=snapshot(previous)
    old_hashes={p:checksum(previous/p) for p in old_snapshot if (previous/p).is_file()}

    print("Run first-launch preflight",flush=True)
    env,library=environment(test,"new")
    code1=prepare(exe,env,OLD,0)
    receipt=data(library/MARKER)
    require(receipt["status"]=="migrated" and Path(receipt["source"])==legacy,"Wrong migration source.")
    require(not receipt["warnings"] and not receipt["skipped"],"A safe fixture was skipped.")
    for rel,digest in expected.items():
        copied=library/rel
        original=legacy/rel
        require(checksum(copied)==digest and not copied.samefile(original),"Copies must have independent, identical bytes.")
        require(copied.stat().st_mtime_ns==original.stat().st_mtime_ns,"An original file timestamp changed.")
    require(all(not (library/f).exists() for f in decoys),"Private or temporary data entered the library.")
    check_ciphertext(library,saved,media_paths,key)  # The encrypted bytes stay identical until the next edit.
    before=snapshot(library)
    code2=prepare(exe,env,OLD,0)
    stable(library,before,"Second preflight")
    stable(previous,old_snapshot,"Original installation")
    stable(root,baseline,"New installation")

    redirected=[library/f.relative_to(legacy) for f in media_paths]
    status=ui(exe,env,library,"reopen",lambda p:inspect_reopened(p,saved,redirected,test/"reopened.png"))
    doc=library/"productions"/saved["id"]
    changes=json.loads(decrypt_fixture((doc/"working.lcs").read_bytes()))
    movie=changes["edit"]["movie"]
    book=next(i["data"] for i in movie["items"] if i["id"]==movie["current"])
    require(any(c.get("text")=="After migration" for c in book["clips"]),"Migrated edit did not persist.")
    require({Path(a["path"]) for a in book["assets"]}==set(redirected),"New revision still links to the installer.")
    revision=Path("productions")/saved["id"]/(saved["revision"]+".lcs")
    require(checksum(library/revision)==expected[revision],"The historical version changed.")
    require(checksum(library/VAULT)==expected[Path(VAULT)],"The protected key changed.")
    updated=snapshot(library)
    code3=prepare(exe,env,OLD,0)
    stable(library,updated,"Relaunch after editing")
    require(not (root/"target").exists(),"The new installation created target.")

    print("Check withheld preferences and user recovery",flush=True)
    bad=root.parent/LOCKED
    for name in (APP, OBS):
        copy_file(root/name,bad/name)
    held=bad/"target"
    held.mkdir()
    (held/SETTINGS).write_text('{"nested":{"access_token":"synthetic-test"}}',encoding="utf-8")
    (held/VAULT).write_text('{"keys":{"x":"synthetic-test"},"destinations":{}}',encoding="utf-8")
    locked_state=snapshot(bad)
    safe_env,safe_root=environment(test,"restore")
    codes=[prepare(exe,safe_env,LOCKED,3),prepare(exe,safe_env,LOCKED,3)]
    report=data(safe_root/MARKER)
    require(set(report["skipped"])=={SETTINGS,VAULT},"Unsafe labels did not survive relaunch.")
    require(not (safe_root/SETTINGS).exists() and not (safe_root/VAULT).exists(),"Unsafe plaintext was copied.")
    copy_file(legacy/SETTINGS,safe_root/SETTINGS)
    codes.append(prepare(exe,safe_env,LOCKED,3))
    copy_file(legacy/VAULT,safe_root/VAULT)
    codes.append(prepare(exe,safe_env,LOCKED,0))
    stable(bad,locked_state,"Original untrusted settings")
    stable(previous,old_snapshot,"Original application and recordings")
    stable(root,baseline,"New application installation")
    for path,stored in ((previous,old_hashes),(root,originals)):
        require(all(checksum(path/f)==digest for f,digest in stored.items()),"Installation contents changed.")
    summary={
        "status":"passed","packageBinarySha256":originals[APP],
        "preflightExitCodes":[code1,code2,code3],"recoveryExitCodes":codes,
        "copiedFiles":receipt["files"],"copiedBytes":receipt["bytes"],"verifiedOriginalFiles":len(old_hashes),
        "encryptedProductionAndCheckpoint":True,"preservedDisabledDestination":True,
        "versionsIndependent":True,"sourceUnchanged":True,"installationUnchanged":True,
        "noNewTarget":True,"newRevisionPersisted":True,"oldMediaPathsRebased":len(media_paths),
        "reopened":status,"runtime":"Packaged CPython, FFmpeg and ffprobe",
    }
    (test/"checks.json").write_text(json.dumps(summary,indent=2)+"\n",encoding="utf-8")
    print(json.dumps(summary),flush=True)


if __name__=="__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    source=parser.add_mutually_exclusive_group(required=True)
    source.add_argument("--package",type=Path,help="Root of the new Windows desktop package")
    source.add_argument("--exe",type=Path,help="logiccut-studio.exe inside the new package")
    parser.add_argument("--out",type=Path,required=True,help="Disposable verification directory outside the app")
    args=parser.parse_args()
    if args.exe:
        require(args.exe.name.lower()==APP and args.exe.is_file(),"Select the packaged Studio executable.")
    run((args.package or args.exe.parent).absolute(),args.out.absolute())
