"""Keyboard targets, the assistant notice and small-window layout in the real pages.

Runs the Rust gateway with simulated capture. Assistant replies are answered in
the browser, so nothing leaves this PC. LOGICCUT_ARTIFACT_DIR must point to a
test folder. Set LOGICCUT_UI_DIR to read the pages from a folder instead of the
built program.
"""
import contextlib
import json
import mimetypes
import os
from pathlib import Path
import subprocess
import time
import urllib.parse

from playwright.sync_api import sync_playwright

from verify_comfort_ui import NOTICE, REPLY, ROOT, wait_for

ARTIFACTS = Path(os.environ['LOGICCUT_ARTIFACT_DIR'])
OUT = ARTIFACTS/'review-ui'
checks = []


def check(value, label):
    assert value, label
    checks.append(label)


@contextlib.contextmanager
def server():
    exe = Path(os.environ.get('LOGICCUT_VERIFY_EXE', ROOT/'target/release/logiccut-studio.exe'))
    OUT.mkdir(parents=True, exist_ok=True)
    meta = ARTIFACTS/'phase6-server.json'
    keep = {name: (ARTIFACTS/name).read_bytes() if (ARTIFACTS/name).exists() else None
            for name in ('phase6-settings.json', 'phase6-destinations.json')}
    for name in (meta.name, *keep):
        (ARTIFACTS/name).unlink(missing_ok=True)
    log = (OUT/'server.log').open('wb')
    child = subprocess.Popen([str(exe), '--serve-ui'], cwd=ROOT, env=dict(os.environ, LOGICCUT_MOCK_OBS='1'),
                             stdout=log, stderr=log, creationflags=subprocess.CREATE_NO_WINDOW)
    try:
        end = time.monotonic()+90
        while not meta.exists() or not meta.stat().st_size:
            assert child.poll() is None and time.monotonic() < end, 'The test server did not start'
            time.sleep(.05)
        with sync_playwright() as pw:
            browser = pw.chromium.launch(headless=True, channel=os.environ.get('LOGICCUT_BROWSER_CHANNEL', 'msedge'))
            try:
                yield browser, json.loads(meta.read_text())['url']
            finally:
                browser.close()
    finally:
        child.kill()
        child.wait()
        log.close()
        for name, data in keep.items():
            (ARTIFACTS/name).unlink(missing_ok=True) if data is None else (ARTIFACTS/name).write_bytes(data)


@contextlib.contextmanager
def studio(browser, url, size, **options):
    context = browser.new_context(viewport=dict(width=size[0], height=size[1]), **options)
    page = context.new_page()
    page.set_default_timeout(8000)
    errors = []
    page.on('pageerror', lambda e: errors.append(str(e)))
    pages = os.environ.get('LOGICCUT_UI_DIR')

    def local(route):
        name = urllib.parse.urlsplit(route.request.url).path.strip('/') or 'prototype.html'
        file = Path(pages)/name
        if route.request.method != 'GET' or not file.is_file():
            return route.continue_()
        reply = route.fetch()
        headers = {k: v for k, v in reply.headers.items() if k != 'content-length'}
        if reply.status != 200:
            headers = {'content-type': mimetypes.guess_type(name)[0] or 'text/plain'}
        route.fulfill(status=200, headers=headers, body=file.read_bytes())
    if pages:
        page.route('**/*', local)
    page.goto(url, wait_until='domcontentloaded')
    wait_for(page, 'window.studio?.state?.studio&&window.studio.state.settings', 60)
    page.wait_for_timeout(600)
    try:
        yield page
        check(not errors, 'No page errors: '+str(errors[:3]))
    finally:
        context.close()


def room(page, name):
    page.evaluate('n=>studio.showRoom(n)', name)
    page.wait_for_timeout(500)


def box(page, selector):
    return page.evaluate("""s=>{const e=[...document.querySelectorAll(s)].find(e=>e.checkVisibility());
      if(!e)return null;const r=e.getBoundingClientRect();return [r.left,r.top,r.right,r.bottom]}""", selector)


FOCUS = "n=>[...document.querySelectorAll('#designTree button')].find(b=>b.getAttribute('aria-label')===n).focus()"
OPEN = """()=>({menu:document.getElementById('contextPop').hidden?null:document.getElementById('popTarget').textContent,
 modal:document.getElementById('modalBackdrop').hidden?null:document.querySelector('.modal,#modal').innerText+' '+(document.querySelector('.modal input,#modal input')?.value||''),
 picked:sceneDesk.selected().map(i=>i.source.name),scene:sceneDesk.scene().name,program:studio.state.studio.active_scene})"""


def list_keys(browser, url):
    with studio(browser, url, (1440, 900)) as page:
        room(page, 'design')
        program = page.evaluate('studio.state.studio.active_scene')
        shown = "n=>studio.state.studio.scenes.find(s=>s.name===studio.state.studio.active_scene).items.find(i=>i.source.name===n).transform.visible"

        def press(row, key):
            page.locator('#designTree [aria-label="Select Presenter"]').first.click()
            page.wait_for_timeout(350)
            page.evaluate(FOCUS, row)
            page.keyboard.press(key)
            page.wait_for_timeout(600)
            return page.evaluate(OPEN)

        def close():
            page.evaluate('closeModal()')
            if page.evaluate("!document.getElementById('contextPop').hidden"):
                page.keyboard.press('Escape')
            page.wait_for_timeout(200)

        found = press('Select Blueprint backdrop', 'Shift+F10')
        check(found['menu'] == 'Blueprint backdrop' and found['picked'] == ['Blueprint backdrop'], 'The menu names the focused layer: '+str(found))
        page.get_by_role('menuitem', name='Hide layer').press('Enter')
        page.wait_for_timeout(800)
        check(not page.evaluate(shown, 'Blueprint backdrop') and page.evaluate(shown, 'Presenter'), 'Hide changes only the focused layer')
        page.evaluate(FOCUS, 'Show Blueprint backdrop')
        page.keyboard.press('Enter')
        page.wait_for_timeout(500)
        found = press('Select Blueprint backdrop', 'F2')
        check('Blueprint backdrop' in (found['modal'] or '') and 'Presenter' not in found['modal'], 'F2 renames the focused layer: '+str(found))
        close()
        found = press('Select Blueprint backdrop', 'Delete')
        check('Blueprint backdrop' in (found['modal'] or '') and 'Presenter' not in found['modal'], 'Delete asks about the focused layer: '+str(found))
        close()
        # A scene row is a scene, not the last layer.
        found = press('Edit scene Screen + PiP', 'Shift+F10')
        check(found['menu'] == 'Screen + PiP' and found['program'] == program, 'A scene row opens the scene menu: '+str(found))
        close()
        for key in ('F2', 'Delete'):
            found = press('Edit scene Screen + PiP', key)
            check('Presenter' not in (found['modal'] or ''), key+' on a scene never reaches a layer: '+str(found))
            close()
        # A row in another open scene opens that scene first. Program stays.
        page.locator('#designTree [aria-label="Expand Screen + PiP"]').click()
        page.wait_for_timeout(300)
        other = page.evaluate("""()=>[...document.querySelectorAll('#designTree .layer-row')].find(r=>r.dataset.owner!==sceneDesk.scene().id)?.querySelector('[data-pick]').getAttribute('aria-label')""")
        page.locator('#designTree [aria-label="Select Presenter"]').first.click()
        page.wait_for_timeout(350)
        page.evaluate("""()=>[...document.querySelectorAll('#designTree .layer-row')].find(r=>r.dataset.owner!==sceneDesk.scene().id).querySelector('[data-pick]').focus()""")
        page.keyboard.press('Shift+F10')
        page.wait_for_timeout(900)
        found = page.evaluate(OPEN)
        check(other == 'Select '+str(found['menu']) and found['scene'] == 'Screen + PiP' and found['program'] == program,
              'A layer in another scene keeps its own scene: '+str((other, found)))
        close()
        # The canvas still uses its own selection.
        page.locator('#designTree [aria-label="Edit scene '+program+'"]').click()
        page.wait_for_timeout(500)
        page.locator('#designTree [aria-label="Select Presenter"]').first.click()
        page.wait_for_timeout(350)
        page.locator('#designViewport').focus()
        page.keyboard.press('F2')
        page.wait_for_timeout(300)
        check('Presenter' in (page.evaluate(OPEN)['modal'] or ''), 'The canvas keeps the selected layer')
        close()


SENT = 'sentChats.map(a=>[a.prompt,!!a.acknowledged])'
CARD = '.chat-message.notice'


def notice(browser, url):
    def ready(page, text):
        page.evaluate('studio.state.settings.assistantNotice=0')
        page.evaluate(REPLY, NOTICE)
        page.evaluate('studio.toggleAI(true)')
        field = page.locator('#chatPrompt')
        field.fill(text)
        field.focus()
        return field

    with studio(browser, url, (1440, 900)) as page:
        ready(page, 'Write a poem about rivers')
        for _ in range(40):  # A held key repeats.
            page.keyboard.down('Enter')
            page.wait_for_timeout(33)
        check(page.locator(CARD).count() == 1 and not any(a for _, a in page.evaluate(SENT)), 'A held Enter never approves the notice')
        check(page.evaluate("document.querySelector('.chat-message.notice .commit').disabled"), 'Send waits until Enter is released')
        page.keyboard.up('Enter')
        page.wait_for_timeout(900)
        check(not any(a for _, a in page.evaluate(SENT)) and not page.evaluate('studio.state.settings.assistantNotice'), 'Nothing was approved on release')
        check(page.evaluate("document.activeElement.matches('.chat-message.notice strong')"), 'The notice starts at its heading')
        page.locator(CARD+' .commit').focus()
        page.keyboard.press('Enter')
        wait_for(page, 'sentChats.some(a=>a.acknowledged)')
        check(page.evaluate('studio.state.settings.assistantNotice') == 1, 'A deliberate Enter on Send still works')

    with studio(browser, url, (1440, 900)) as page:
        ready(page, 'Write a poem about hills')
        page.keyboard.press('Enter')
        page.wait_for_timeout(120)
        page.keyboard.press('Enter')
        page.wait_for_timeout(900)
        check(page.locator(CARD).count() == 1 and not any(a for _, a in page.evaluate(SENT)), 'A double press never approves the notice')

    with studio(browser, url, (1440, 900)) as page:
        field = ready(page, 'Write a title for my client Dana Private')
        page.keyboard.press('Enter')
        page.locator(CARD).wait_for()
        field.fill('Write a title for my client')
        page.locator('#sendChat').click()
        page.wait_for_timeout(500)
        check(page.locator(CARD).count() == 1, 'Only one notice waits at a time')
        field.fill('Write a title for a client')
        page.locator(CARD+' .commit').click()
        wait_for(page, 'sentChats.some(a=>a.acknowledged)')
        sent = [p for p, a in page.evaluate(SENT) if a]
        check(sent == ['Write a title for a client'], 'Send uses the words in the box: '+str(sent))
        wait_for(page, "!document.getElementById('sendChat').disabled")
        check(field.input_value() == '', 'The sent words leave the box')

    with studio(browser, url, (1440, 900)) as page:
        field = ready(page, 'An unrelated draft')
        page.evaluate("void studio.sendChat('Suggest three intros for the show')")
        page.locator(CARD).wait_for()
        check('Suggest three intros for the show' in page.locator(CARD).inner_text(), 'A message that is not in the box is shown in the notice')
        page.locator(CARD+' .commit').click()
        wait_for(page, 'sentChats.some(a=>a.acknowledged)')
        check([p for p, a in page.evaluate(SENT) if a] == ['Suggest three intros for the show'] and field.input_value() == 'An unrelated draft',
              'The draft stays and is not sent')

    with studio(browser, url, (960, 540), color_scheme='dark') as page:
        ready(page, 'Write a short opening line')
        page.keyboard.press('Enter')
        page.locator(CARD).wait_for()
        page.wait_for_timeout(900)
        page.screenshot(path=OUT/'notice-960.png')
        thread, title, words = (box(page, s) for s in ('#chatThread', CARD+'>strong', CARD+' .assistant-notice p'))
        send, no = box(page, CARD+' .commit'), box(page, CARD+' .safety-actions button')
        check(all(b[1] >= thread[1]-1 and b[3] <= thread[3]+1 for b in (title, words, send, no)),
              'Title, main sentence and both buttons are in view: '+str((thread, title, words, send, no)))

    # The same notice as a dialog, for fields that ask without the chat.
    with studio(browser, url, (1440, 900)) as page:
        page.evaluate("window.answer=null;void studioSafety.notice(true).then(v=>{window.answer=v})")
        page.keyboard.press('Enter')
        page.wait_for_timeout(150)
        page.keyboard.press('Enter')
        page.wait_for_timeout(200)
        check(page.evaluate('window.answer') is None, 'Enter does not approve the notice dialog before it can be read')
        page.get_by_role('button', name='Not now').click()
        wait_for(page, 'window.answer===false')


def private(browser, url):
    sample = """({devices:{cameras:['Pat Example iPhone'],microphones:['Pat Headset']},kind:'camera',name:'Sam Old Webcam',
      controls:['Show microphones'],
      canvas:{name:'pat example iphone',layers:[{id:'1',name:'Pat Example iPhone',kind:'camera'},{id:'2',name:'Sam Old Webcam',kind:'camera'},{id:'3',name:'Title',kind:'title'}]},
      scenes:[{name:'Main',layers:[['9','Sam Other Cam','camera'],['8','Sam Spare Mic','audio'],['7','Game sound','audio']]}],
      sound:[{name:'Pat Headset',kind:'audio_input'},{name:'Sam Unplugged Mic',kind:'audio_input'},{name:'Game sound',kind:'audio_output'}],
      previous_exchanges:[{user:'Hide SAM OLD WEBCAM please',assistant:'Done'}]})"""
    with studio(browser, url, (1440, 900)) as page:
        send = lambda text: json.dumps(page.evaluate('p=>studioCopilot.outgoing('+sample+',p)', text))
        for text in ('Put the title in the middle of the screen', 'What does this display text say', 'Write this in the voice of a pirate',
                     'Make the title bigger', 'Monitor the capture and show my phone number', 'Take input from the audience'):
            found = send(text)
            check('Pat' not in found and 'Sam' not in found and 'SAM' not in found and 'pat ' not in found and 'devices' not in found,
                  'No camera or microphone names go with: '+text+' '+found)
            check('Game sound' in found and 'Title' in found and 'Show microphones' in found, 'Other names stay: '+text)
        for text in ('Which camera is best?', 'Mute my mic', 'The sound is too low', 'Move Pat Example iPhone left', 'Connect my phone'):
            check('Pat Example iPhone' in send(text), 'Device names go with: '+text)
        # A short device name must not damage ordinary words.
        found = page.evaluate("studioCopilot.outgoing({canvas:{layers:[{name:'Art',kind:'camera'}]},text:'Start the Art show'},'Trim it')")
        check(found == dict(canvas=dict(layers=[dict(name='Camera 1', kind='camera')]), text='Start the Art show'), 'Short names: '+str(found))
        paths = page.evaluate(r"""studioCopilot.outgoing({a:'C:\\Users\\Pat',b:'C:/Users/Pat/',c:'Saved to C:\\Users\\Pat Smith now',d:'C:\\\\Users\\\\Pat\\\\x.mp4',
          e:'file:///C:/Users/Pat/x.mp4',f:'/Users/pat/x.mp4',g:'/home/pat',h:'file:///home/pat smith/clips/x.mov',i:'%5CUsers%5CPat',j:'\\\\server\\Pat Files',
          k:'https://example.com/home/news',l:'D:\\Pat Jobs\\one.mp4 and E:\\Pat Jobs\\two.mp4',m:'16/9 and/or 4/3',['C:\\Users\\Pat\\k.mp4']:1},'Trim it')""")
        check('pat' not in json.dumps(paths).lower(), 'No path keeps a person or folder name: '+str(paths))
        check(paths['k'] == 'https://example.com/home/news' and paths['m'] == '16/9 and/or 4/3' and paths['f'] == 'x.mp4' and paths['d'] == 'x.mp4'
              and paths['h'] == 'x.mov' and 'k.mp4' in paths, 'File names and links stay: '+str(paths))


def small_window(browser, url):
    for height in (540, 500):
        with studio(browser, url, (960, height)) as page:
            page.evaluate('studio.toggleAI(false)')
            room(page, 'live')
            page.screenshot(path=OUT/f'live-{height}.png')
            # Give Program a layer that can be heard.
            room(page, 'design')
            show = page.locator('#designTree [aria-label="Show Intro media"]')
            if show.count():
                show.click()
                page.wait_for_timeout(700)
            page.evaluate("""async()=>{const s=studio.state.studio.studio.audio_sources.find(s=>s.name==='Intro media');
              if(s.audio.muted)await patchMic(s,{muted:false})}""")
            room(page, 'live')
            page.wait_for_timeout(700)
            mute = page.locator('#liveAudio').get_by_role('button', name='Mute all capture audio')
            check(mute.count() == 1 and mute.is_visible() and mute.is_enabled(), f'Mute all is visible at {height}')
            mute.click()
            page.wait_for_timeout(700)
            check(page.evaluate("studio.state.studio.studio.audio_sources.find(s=>s.name==='Intro media').audio.muted"), f'Mute all works at {height}')
            page.locator('#liveMore').click()
            mixer = page.locator('.stream-controls').get_by_role('button', name='Full mixer')
            mixer.click()
            page.wait_for_timeout(500)
            check(page.locator('#liveMixer').is_visible(), f'More opens the full mixer at {height}')
            page.wait_for_timeout(1200)
            check(mixer.get_attribute('aria-pressed') == 'true', 'More shows that the mixer is open')
            # With the chat open there is no space for the panel. Mute all is then one press away.
            page.keyboard.press('Escape')
            room(page, 'live')
            page.evaluate('studio.toggleAI(true)')
            page.wait_for_timeout(700)
            check(page.locator('#aiPanel').is_visible() and not mute.is_visible(), f'The chat takes the place of the panel at {height}')
            page.locator('#drawerOpen').click()
            page.wait_for_timeout(300)
            check(mute.count() == 1 and mute.is_visible(), f'One press shows Mute all beside the chat at {height}')
            page.evaluate("""async()=>{const s=studio.state.studio.studio.audio_sources.find(s=>s.name==='Intro media');
              if(s.audio.muted)await patchMic(s,{muted:false})}""")
            page.wait_for_timeout(700)
            check(mute.is_enabled(), f'Mute all can be used beside the chat at {height}')
            mute.click()
            page.wait_for_timeout(700)
            check(page.evaluate("studio.state.studio.studio.audio_sources.find(s=>s.name==='Intro media').audio.muted"), f'Mute all works beside the chat at {height}')
    with studio(browser, url, (1440, 900)) as page:
        room(page, 'live')
        names = page.evaluate("[...document.querySelectorAll('#liveAudio button')].filter(b=>b.checkVisibility()&&/Mute all/.test(b.getAttribute('aria-label'))).length")
        check(names == 1, 'A tall window has one Mute all')
    with studio(browser, url, (960, 540)) as page:
        page.locator('#goLive').click()
        page.locator('#airReason').wait_for()
        page.wait_for_timeout(400)
        page.screenshot(path=OUT/'key-540.png')
        show, toast = box(page, '#showStreamKey'), box(page, '#toast')
        reason, form = box(page, '#airReason'), box(page, '#destinationForm')
        check(reason[0] < form[2] and reason[1] < 540, 'The reason sits with the form: '+str((reason, form)))
        check('Add or enable a destination' in page.locator('#airReason').inner_text() and not (toast and toast[2] > show[0] and toast[0] < show[2] and toast[3] > show[1] and toast[1] < show[3]),
              'The reason is in the form and Show stays clear')


CONTRAST = """()=>[...document.querySelectorAll('#designBottom button svg,#designTree svg')].filter(s=>s.checkVisibility()).map(s=>{
 const c=getComputedStyle(s),p=getComputedStyle(s.parentElement);return [s.parentElement.getAttribute('aria-label'),c.stroke,p.color,c.opacity]})"""


def details(browser, url):
    for scheme in ('light', 'dark'):
        with studio(browser, url, (1440, 900), forced_colors='active', color_scheme=scheme) as page:
            room(page, 'design')
            page.screenshot(path=OUT/f'contrast-{scheme}.png')
            wrong = [row for row in page.evaluate(CONTRAST) if row[1] != row[2] or row[3] != '1']
            check(not wrong, f'Icons use the text colour in {scheme} high contrast: '+str(wrong[:3]))
    with studio(browser, url, (1440, 900)) as page:
        page.evaluate("()=>{const keep=liveMics;liveMics=()=>[]}")
        room(page, 'audio')
        page.wait_for_timeout(1500)
        page.screenshot(path=OUT/'audio-empty.png')
        buttons = page.evaluate("[...document.querySelectorAll('button')].filter(b=>b.checkVisibility()&&b.textContent.trim()==='Connect microphone').map(b=>b.id)")
        check(buttons == ['connectFirstMic'], 'One Connect microphone button: '+str(buttons))
        check(page.locator('.first-mic h2').inner_text() == 'No microphone', 'The empty room says No microphone')
        area, group = box(page, '.loudness-view'), box(page, '.first-mic')
        check(abs((area[0]+area[2])-(group[0]+group[2])) < 3, 'The message is centred: '+str((area, group)))
        page.locator('#connectFirstMic').click()
        page.wait_for_timeout(600)
        check(page.evaluate("[...document.querySelectorAll('#utility,#modal,.modal')].some(e=>e.checkVisibility())"), 'Connect microphone opens the picker')
        page.keyboard.press('Escape')
        page.wait_for_timeout(200)
        room(page, 'plugins')
        page.locator('#pluginHome :is(h2,h3)').nth(2).wait_for()
        sizes = page.evaluate("[...document.querySelectorAll('#pluginHome :is(h2,h3)')].filter(h=>h.checkVisibility()).map(h=>getComputedStyle(h).fontSize)")
        check(len(sizes) >= 3 and set(sizes) == {'14px'}, 'Plugin headings share a size: '+str(sizes))
        room(page, 'color')
        heights = page.evaluate("[...document.querySelectorAll('.grade-value')].filter(b=>b.checkVisibility()).map(b=>b.getBoundingClientRect().height)")
        check(heights and min(heights) >= 24, 'Reset values are 24 px targets: '+str(heights[:3]))


def main():
    tests = dict(keys=list_keys, notice=notice, private=private, small=small_window, details=details)
    wanted = os.environ.get('LOGICCUT_ONLY', '').split()
    with server() as (browser, url):
        for name, run in tests.items():
            if wanted and name not in wanted:
                continue
            run(browser, url)
            print(name, 'passed', flush=True)
    print(json.dumps(dict(passed=True, checks=len(checks))))


if __name__ == '__main__':
    main()
