"""Privacy notice, keyboard focus and room layout in the real pages.

Runs the Rust gateway with simulated capture. Assistant replies are answered in
the browser, so nothing leaves this PC. LOGICCUT_ARTIFACT_DIR must point to a
test folder.
"""
import json
import os
from pathlib import Path
import subprocess
import time

from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parents[1]
ARTIFACTS = Path(os.environ['LOGICCUT_ARTIFACT_DIR'])
NOTICE = 'Read what the assistant sends before your first message.'
REPLY = r"""notice=>{
 window.sentChats=[];const real=window.fetch,encoder=new TextEncoder();
 window.fetch=async(url,opts)=>{
  if(url!=='/api/chat/stream')return real(url,opts);
  const args=JSON.parse(opts.body).args;sentChats.push(args);
  const ready=args.acknowledged||studio.state.settings.assistantNotice>=1;
  const event=ready?{type:'complete',result:{reply:'Fixture reply',cards:[],engine:'Fixture'}}:{type:'error',error:notice};
  return new Response(encoder.encode('data: '+JSON.stringify(event)+'\n\n'));
 };
}"""
SOLID = r"""()=>{
 const probe=document.createElement('i');probe.style.color='var(--fg)';document.body.append(probe);
 const strong=getComputedStyle(probe).color;probe.remove();
 return [...document.querySelectorAll('.titlebar button,#main button')].filter(b=>b.checkVisibility()&&!b.disabled&&getComputedStyle(b).backgroundColor===strong).map(b=>b.id||b.textContent.trim());
}"""


def wait_for(page, expression, seconds=20):
    # The production content policy blocks wait_for_function.
    end = time.monotonic()+seconds
    while not page.evaluate(expression):
        assert time.monotonic() < end, 'Timed out: '+expression
        page.wait_for_timeout(50)


def main():
    exe = Path(os.environ.get('LOGICCUT_VERIFY_EXE', ROOT/'target/release/logiccut-studio.exe'))
    ARTIFACTS.mkdir(parents=True, exist_ok=True)
    out = ARTIFACTS/'comfort-ui'
    out.mkdir(exist_ok=True)
    meta = ARTIFACTS/'phase6-server.json'
    keep = {name: (ARTIFACTS/name).read_bytes() if (ARTIFACTS/name).exists() else None
            for name in ('phase6-settings.json', 'phase6-destinations.json')}
    for name in (meta.name, *keep):
        (ARTIFACTS/name).unlink(missing_ok=True)
    checks = []

    def check(value, label):
        assert value, label
        checks.append(label)

    log = (out/'server.log').open('wb')
    child = subprocess.Popen([str(exe), '--serve-ui'], cwd=ROOT, env=dict(os.environ, LOGICCUT_MOCK_OBS='1'),
                             stdout=log, stderr=log, creationflags=subprocess.CREATE_NO_WINDOW)
    try:
        end = time.monotonic()+90
        while not meta.exists() or not meta.stat().st_size:
            assert child.poll() is None and time.monotonic() < end, 'The test server did not start'
            time.sleep(.05)
        url = json.loads(meta.read_text())['url']
        with sync_playwright() as pw:
            browser = pw.chromium.launch(headless=True, channel=os.environ.get('LOGICCUT_BROWSER_CHANNEL', 'msedge'))
            page = browser.new_page(viewport=dict(width=1440, height=900))
            page.set_default_timeout(8000)
            errors = []
            page.on('pageerror', lambda e: errors.append(str(e)))
            page.goto(url, wait_until='domcontentloaded')
            wait_for(page, 'window.studio?.state?.studio&&window.studio.state.settings')
            page.wait_for_timeout(500)
            room = lambda name: (page.evaluate('n=>studio.showRoom(n)', name), page.wait_for_timeout(250))
            focused = lambda: page.evaluate('document.activeElement.id||document.activeElement.className||document.activeElement.tagName')

            # The assistant explains itself before the first message leaves.
            page.evaluate(REPLY, NOTICE)
            page.evaluate("deviceDesk.cameras=()=>[{name:'Pat Example iPhone'}]")
            question = 'Write a short opening line for this episode'
            page.evaluate('p=>void studio.sendChat(p)', question)
            page.locator('.chat-message.notice').wait_for()
            check(page.locator('.chat-message.user').count() == 0 and page.locator('#chatPrompt').input_value() == question,
                  'The unsent message stays in the box')
            check(not page.evaluate("sentChats.some(a=>a.acknowledged)"), 'Nothing is approved before the notice is read')
            page.screenshot(path=out/'notice.png')
            page.locator('.chat-message.notice').get_by_role('button', name='Do not send this message').click()
            check(page.locator('.chat-message.notice').count() == 0 and focused() == 'chatPrompt', 'Not now returns to the message')
            page.locator('#sendChat').click()
            page.locator('.chat-message.notice .commit').click()
            wait_for(page, "document.querySelector('.assistant .reply-body')?.textContent==='Fixture reply'")
            sent = page.evaluate('sentChats.at(-1)')
            check(sent.get('acknowledged') and 'Pat Example' not in json.dumps(sent) and 'devices' not in sent['context'],
                  'An ordinary message carries no device names')
            wait_for(page, "!document.getElementById('sendChat').disabled")
            count = page.evaluate('sentChats.length')
            page.evaluate("void studio.sendChat('Which camera should I use for a close shot?')")
            wait_for(page, 'sentChats.length>'+str(count))
            check('Pat Example iPhone' in json.dumps(page.evaluate('sentChats.at(-1)')), 'A camera question can name the camera')
            check(page.locator('.chat-message.notice').count() == 0, 'The notice appears once')
            wait_for(page, "!document.getElementById('sendChat').disabled")
            page.evaluate('studio.toggleAI(false)')

            # Closing a panel returns the keyboard to what opened it.
            page.locator('#projectButton').focus()
            page.keyboard.press('Enter')
            page.locator('#appMenu').get_by_text('More places').wait_for()
            page.keyboard.press('Escape')
            check(focused() == 'projectButton' and page.locator('#appMenu').count() == 0, 'Closing the project menu returns the focus: '+focused())
            page.locator('#aiToggle').focus()
            page.keyboard.press('Enter')
            page.locator('#aiPanel').wait_for()
            page.keyboard.press('Escape')
            check(page.locator('#aiPanel').is_visible(), 'Escape keeps the chat beside the work')
            page.locator('#aiClose').focus()
            page.keyboard.press('Enter')
            check(page.locator('#aiPanel').is_hidden(), 'Close closes the chat')
            check(focused() == 'aiToggle', 'Closing the assistant returns the focus: '+focused())
            page.locator('#aiToggle').focus()
            page.evaluate('appearanceSettings()')
            page.locator('.preference-content').wait_for()
            check(page.locator('.preference-menu [aria-current=location]').inner_text().strip() == 'Appearance', 'Settings starts on its first section')
            page.keyboard.press('Escape')
            check(focused() == 'aiToggle', 'Closing Settings returns the focus: '+focused())
            page.evaluate("document.activeElement.blur();appearanceSettings();document.getElementById('modalClose')?.focus()")
            page.keyboard.press('Escape')
            check(focused() not in ('recordQuick', 'goLive', 'BODY'), 'A lost opener never leaves the focus on a broadcast control: '+focused())

            # After the mouse, Space stays with the room.
            room('live')
            page.locator('#aiToggle').click()
            page.locator('#aiPanel').wait_for()
            page.locator('#aiPanel').get_by_role('button', name='Close').first.click()
            page.keyboard.press('Space')
            page.wait_for_timeout(300)
            check(page.locator('#aiPanel').is_hidden(), 'Space does not reopen a chat closed with the mouse')
            showing = page.evaluate('studio.state.studio.active_scene')
            page.locator('.cue-switch').nth(1).click(button='right')
            page.locator('#contextPop').wait_for()
            page.keyboard.press('Escape')
            check('cue-switch' not in focused(), 'Escape after a right-click leaves the scene button: '+focused())
            page.keyboard.press('Space')
            page.wait_for_timeout(600)
            check(page.evaluate('studio.state.studio.active_scene') == showing, 'Space after a right-click menu does not switch the program')

            # Folder names stay here, on this computer or on a shared drive.
            paths = page.evaluate(r"studioCopilot.outgoing({a:'C:\\Users\\Pat\\take.mp4',b:'\\\\server\\Pat Files\\take.mp4',c:'\\\\?\\UNC\\server\\Pat\\take.mp4',d:'https://example.com/a'},'Trim it')")
            check(paths == dict(a='take.mp4', b='take.mp4', c='take.mp4', d='https://example.com/a'), 'Only file names are sent: '+str(paths))

            # The picture shows when it holds the keyboard.
            room('design')
            page.locator('#designViewport').focus()
            page.keyboard.press('Shift')
            check(page.evaluate("getComputedStyle(document.getElementById('designViewport'),':after').borderTopStyle") == 'solid', 'The canvas shows keyboard focus')

            # Edit has one navigation row and an honest empty view.
            room('edit')
            check(page.locator('#editTabs').is_hidden(), 'Edit has one navigation row')
            page.evaluate('animationDesk.clip()')
            page.locator('#clipEmpty').wait_for()
            check(page.locator('#stage').is_hidden() and page.locator('#clipOpen').is_visible(), 'An empty Clip view offers Open media instead of the live picture')
            box = page.evaluate("(()=>{const at=i=>document.getElementById(i).getBoundingClientRect(),a=at('clipEmpty'),b=at('editMonitor');return Math.abs(a.width-b.width)+Math.abs(a.height-b.height)})()")
            check(box < 4, 'The empty Clip view fills its area')
            room('live')
            check(page.locator('#stage').is_visible(), 'The live picture returns outside Edit')

            # One solid button in each room.
            for name in ('design', 'edit', 'color', 'audio', 'deliver', 'inputs', 'live', 'plugins'):
                room(name)
                solid = page.evaluate(SOLID)
                check(len(solid) <= 1, name+' has more than one main button: '+str(solid))

            # Setting up a stream.
            page.evaluate("studio.showRoom('deliver');liveDesk.tab(true)")
            page.locator('#destinationForm').wait_for()
            check(page.locator('#vaultSummary').inner_text() == 'No destinations yet', 'An empty list says so')
            check(page.locator('#publishNow').is_disabled() and 'Add a destination' in page.locator('#publishNow').get_attribute('title'), 'Review stream explains why it is off')
            check(page.get_by_role('button', name='Cancel destination changes').is_hidden(), 'A first destination has nothing to cancel')
            page.locator('#destinationName').fill('Test channel')
            page.locator('#destinationUrl').fill('https://invalid.example/live')
            page.locator('#streamKey').fill('fixture-key')
            page.locator('#destinationForm .commit').click()
            page.locator('#destinationForm .source-error').wait_for()
            check(page.locator('#destinationForm .source-error').inner_text() != '', 'A problem appears in the form')
            page.locator('#destinationUrl').fill('rtmps://invalid.example/live')
            page.locator('#destinationForm .commit').click()
            wait_for(page, "document.getElementById('vaultSummary').textContent.includes('of 1')")
            wait_for(page, "!document.getElementById('publishNow').disabled")
            check(True, 'Review stream opens once a destination is on')

            # The countdown is spoken and names where it goes.
            for seconds in ('3', '5', '10'):
                page.locator('#publishNow').click()
                page.locator('#startCountdown').wait_for()
                page.get_by_role('dialog').get_by_label('Countdown', exact=True).select_option(seconds)
                page.locator('#startCountdown').click()
                page.locator('#countdown').wait_for()
                page.wait_for_timeout(300)
                check('Going live in '+seconds+' seconds' in page.locator('#countSpoken').text_content(), 'A countdown of '+seconds+' is spoken')
                if seconds != '10':
                    page.keyboard.press('Escape')
                    page.wait_for_timeout(150)
            named = page.evaluate("document.getElementById('countdown').getAttribute('aria-describedby').split(' ').map(i=>document.getElementById(i).textContent).join(' ')")
            check('Test channel' in named, 'The countdown names its destination')
            page.screenshot(path=out/'countdown.png')
            page.keyboard.press('Escape')
            check(page.locator('#countdown').is_hidden() and page.locator('#countSpoken').text_content() == '', 'Escape cancels it')
            check(not page.evaluate('!!studio.state.streaming'), 'Nothing was streamed')

            # Dialogs keep their buttons in the smallest window.
            page.set_viewport_size(dict(width=940, height=500))
            reach = lambda q: page.evaluate("q=>{const e=document.querySelector(q);e.scrollIntoView({block:'nearest'});const r=e.getBoundingClientRect(),x=document.elementFromPoint(r.x+r.width/2,r.y+r.height/2);return r.top>=0&&r.bottom<=innerHeight&&(e===x||e.contains(x))}", q)
            page.locator('#publishNow').click()
            page.locator('#startCountdown').wait_for()
            check(reach('#startCountdown') and reach('#closeModal'), 'The review fits a small window')
            page.screenshot(path=out/'review-940x500.png')
            page.get_by_role('dialog').get_by_label('Countdown', exact=True).select_option('3')
            page.locator('#startCountdown').click()
            page.locator('#countdown').wait_for()
            check(reach('#cancelLive'), 'Cancel is reachable in a small window')
            covered = page.evaluate("(()=>{const a=document.getElementById('cancelLive').getBoundingClientRect(),t=document.getElementById('toast');if(!t.checkVisibility())return false;const b=t.getBoundingClientRect();return b.bottom>a.top&&b.top<a.bottom})()")
            check(not covered, 'A message does not cover Cancel')
            page.screenshot(path=out/'countdown-940x500.png')

            # The test backend goes live. End stream works with no destination on.
            wait_for(page, 'studio.state.streaming===true', 15)
            page.set_viewport_size(dict(width=1440, height=900))
            room('deliver')
            page.evaluate('liveDesk.tab(true)')
            page.evaluate("(async()=>{const d=(await studio.api('destinations')).targets[0];await studio.api('destination_save',{...d,enabled:false}).catch(()=>0)})()")
            page.wait_for_timeout(1500)
            check(page.locator('#publishNow').is_enabled() and page.locator('#publishNow').inner_text() == 'End stream', 'End stream stays available')
            page.screenshot(path=out/'live-on.png')
            page.locator('#publishNow').click()
            page.locator('.air-review .danger-commit').click()
            wait_for(page, 'studio.state.streaming===false', 15)
            check(True, 'End stream ends it')

            # Every control stays reachable in a small window.
            for width, height in ((940, 648), (940, 500)):
                page.set_viewport_size(dict(width=width, height=height))
                for name in ('design', 'edit', 'live', 'color', 'audio', 'deliver', 'inputs', 'plugins'):
                    room(name)
                    cut = page.evaluate("""()=>[...document.querySelectorAll('.titlebar button,#side :is(.side-nav,#rooms,.side-foot) button,.transition-row button,.transition-row select')].filter(b=>b.checkVisibility()).filter(b=>{const r=b.getBoundingClientRect();return r.left<-1||r.right>innerWidth+1||r.bottom>innerHeight+1}).map(b=>b.id||b.textContent)""")
                    check(not cut and page.evaluate('document.documentElement.scrollWidth<=innerWidth'), f'{name} is cut off at {width}x{height}: {cut}')
                    page.screenshot(path=out/f'{name}-{width}x{height}.png')
            page.locator('#projectButton').click()
            check(page.locator('#appMenu button').count() >= 6, 'The project menu opens in a small window')
            spill = page.evaluate("[...document.querySelectorAll('#appMenu small,#appMenu span')].filter(e=>e.checkVisibility()&&e.scrollWidth>e.clientWidth+1&&getComputedStyle(e).display!=='inline').map(e=>e.textContent)")
            check(not spill, 'Project menu text fits: '+str(spill))
            page.keyboard.press('Escape')

            # Windows high contrast.
            page.set_viewport_size(dict(width=1280, height=800))
            page.emulate_media(forced_colors='active')
            room('live')
            check(page.evaluate("matchMedia('(forced-colors:active)').matches"), 'High contrast is simulated')
            room('deliver')
            pressed = page.evaluate("[...document.querySelectorAll('#main [aria-pressed=true]')].filter(e=>e.checkVisibility()).map(e=>getComputedStyle(e).outlineStyle)")
            check(pressed and all(x == 'solid' for x in pressed), 'A selection keeps an outline in high contrast')
            page.screenshot(path=out/'high-contrast.png')
            check(not errors, 'Page errors: '+str(errors))
            page.evaluate("studio.api('shutdown')")
            browser.close()
        child.wait(20)
    finally:
        if child.poll() is None:
            child.kill()
            child.wait()
        log.close()
        for name, data in keep.items():
            (ARTIFACTS/name).unlink(missing_ok=True) if data is None else (ARTIFACTS/name).write_bytes(data)
    print(json.dumps(dict(passed=True, checks=len(checks), output=str(out))))


if __name__ == '__main__':
    main()
