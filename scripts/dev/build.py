"""Build LogicCut Studio Dev, the copy that shows studio-ui as it changes.

    python scripts/dev/build.py HOME --target-dir PATH [--jobs 3] [--offline] [--shortcut FOLDER]

Run it after a change to Rust code. An open Studio Dev puts the new build in by
itself: it waits until nothing is recording, streaming or running and nobody
has touched it for a moment, saves the project and opens again. Changes to the
pages need no build. Nothing here touches tauri.conf.json or a release.
"""
import argparse
import datetime
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

sys.dont_write_bytecode = True
from server import ADDRESS, CONFIG, ROOT

TITLE = 'LogicCut Studio Dev'
PROGRAM = 'logiccut-studio-dev.exe'
TOOLS = ['media-tools', 'media-deliver', 'media-transcript', 'media-captions', 'media-textedit']


def config():
    """Only what differs. Tauri replaces whole lists, so the window comes along complete."""
    base = json.loads(CONFIG.read_text(encoding='utf-8'))
    windows = [{**window, 'title': TITLE} for window in base['app']['windows']]
    # Its own identifier keeps page storage away from the installed app.
    return {'identifier': base['identifier']+'.dev', 'build': {'devUrl': ADDRESS}, 'app': {'windows': windows}}


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('home', type=Path)
    parser.add_argument('--target-dir', type=Path, required=True)
    parser.add_argument('--jobs', default='3')
    parser.add_argument('--offline', action='store_true')
    parser.add_argument('--shortcut', type=Path, help='also put a shortcut in this folder')
    options = parser.parse_args()
    home, target = options.home.resolve(), options.target_dir.resolve()
    env = {**os.environ, 'TAURI_CONFIG': json.dumps(config()), 'LOGICCUT_DEV_PAGES': ADDRESS}
    flags = ['--locked', '-j', options.jobs, '--target-dir', str(target)] + ['--offline']*options.offline
    subprocess.run(['cargo', 'build', '-p', 'studio-app', '--bin', 'logiccut-studio', *flags], cwd=ROOT, env=env, check=True)
    for tool in TOOLS:
        subprocess.run(['cargo', 'build', '--bin', tool, *flags], cwd=ROOT/'crates'/tool, check=True)

    # Fill a side folder first. build.json goes in last and marks it complete.
    fresh, making = home/'next', home/'next-unfinished'
    for folder in (making, fresh):
        if folder.exists():
            shutil.rmtree(folder)
    making.mkdir(parents=True)
    shutil.copy2(target/'debug/logiccut-studio.exe', making/PROGRAM)
    for tool in TOOLS:
        shutil.copy2(target/f'debug/{tool}.exe', making)
    now = datetime.datetime.now().isoformat(timespec='seconds')
    (making/'build.json').write_text(json.dumps({'id': now, 'pages': ADDRESS, 'source': str(ROOT)}, indent=1), encoding='utf-8')
    making.rename(fresh)
    print('Ready:', fresh)
    if options.shortcut:
        shortcut(home, options.shortcut.resolve())


def shortcut(home, folder):
    python = Path(sys.base_prefix)/'pythonw.exe'
    icon = home/'studio.ico'
    shutil.copy2(ROOT/'crates/studio-app/icons/icon.ico', icon)
    script = ('$s=(New-Object -ComObject WScript.Shell).CreateShortcut($env:DEV_LINK);$s.TargetPath=$env:DEV_PYTHON;'
              '$s.Arguments=$env:DEV_ARGS;$s.WorkingDirectory=$env:DEV_HOME;$s.IconLocation=$env:DEV_ICON;'
              '$s.Description="LogicCut Studio with the newest design, updated while it is open";$s.Save()')
    values = {'DEV_LINK': folder/f'{TITLE}.lnk', 'DEV_PYTHON': python, 'DEV_HOME': home, 'DEV_ICON': f'{icon},0',
              'DEV_ARGS': f'"{ROOT/"scripts/dev/launch.pyw"}" "{home}"'}
    subprocess.run(['powershell', '-NoProfile', '-Command', script], check=True,
                   env={**os.environ, **{k: str(v) for k, v in values.items()}})
    print('Shortcut:', values['DEV_LINK'])


if __name__ == '__main__':
    main()
