"""Phase 8 browser acceptance against the Rust gateway (explicit synthetic capture).

The 120+120 workload is synthetic and cannot be enabled on the native backend.
Operator settings and the DPAPI vault are restored even on a failing assertion.
"""
from datetime import datetime, timezone
import hashlib
import json
import os
import re
from pathlib import Path
import subprocess
import time
import urllib.parse
import urllib.request

import html5lib
from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parents[1]
ARTIFACTS = Path(os.environ.get('LOGICCUT_ARTIFACT_DIR', ROOT/'target'))
ARTIFACTS.mkdir(parents=True, exist_ok=True)

SIZES = [(1024, 680), (1280, 800), (1440, 900), (1920, 1080)]
ROOMS = ['inputs', 'edit', 'live', 'color', 'audio', 'deliver']
AUDIT = r'''() => {
 // An audit is synchronous and read-only. Siblings share their ancestors'
 // clipping rectangles until this evaluation returns.
 const clips = new Map([[null, {left:0, top:0, right:innerWidth, bottom:innerHeight}]]);
 function clipFor(parent) {
   if (clips.has(parent)) return clips.get(parent);
   let clip = clipFor(parent.parentElement);
   const s = getComputedStyle(parent);
   if (/hidden|auto|scroll|clip/.test(s.overflow+s.overflowX+s.overflowY)) {
     const rect = parent.getBoundingClientRect();
     clip = {left: Math.max(clip.left,rect.left), right: Math.min(clip.right,rect.right),
             top: Math.max(clip.top,rect.top), bottom: Math.min(clip.bottom,rect.bottom)};
   }
   clips.set(parent,clip);
   return clip;
 }
 function visible(e) {
   if (!e || e.closest('[hidden]')) return false;
   const r = e.getBoundingClientRect(), s = getComputedStyle(e);
   if (s.visibility==='hidden' || s.display==='none' || r.width<1 || r.height<1) return false;
   const clip = clipFor(e.parentElement);
   return Math.min(r.right,clip.right)>Math.max(r.left,clip.left) &&
          Math.min(r.bottom,clip.bottom)>Math.max(r.top,clip.top);
 }
 const small=[];let textCount=0;
 for (const e of document.querySelectorAll('body *')) {
   if (!['INPUT','TEXTAREA','SELECT'].includes(e.tagName) &&
       ![...e.childNodes].some(n=>n.nodeType===3 && n.textContent.trim())) continue;
   if (!visible(e)) continue;
   textCount++;
   const size = getComputedStyle(e).fontSize;
   if (parseFloat(size)<12) small.push({id:e.id,tag:e.tagName,size});
 }
 const panels=['titlebar','deck','main','aiPanel'].map(id=>document.getElementById(id)).filter(visible),overlaps=[],outside=[];
 for(let i=0;i<panels.length;i++){const a=panels[i].getBoundingClientRect();if(a.left<-.5||a.top<-.5||a.right>innerWidth+.5||a.bottom>innerHeight+.5)outside.push(panels[i].id);for(let j=i+1;j<panels.length;j++){const b=panels[j].getBoundingClientRect();if(Math.min(a.right,b.right)-Math.max(a.left,b.left)>1&&Math.min(a.bottom,b.bottom)-Math.max(a.top,b.top)>1)overlaps.push([panels[i].id,panels[j].id]);}}
 const overflow=[];for(const e of document.querySelectorAll('.titlebar,.dock-heading,.mixer-row,.source-row,.stage-heading,.stage-foot,.inspector-tabs,.statusbar,.proposal-bar,.transition-row,.room-heading,.audio-master,.publish-row,.grade-controls,.export-controls'))if(visible(e)&&e.scrollWidth>e.clientWidth+1)overflow.push({class:e.className,id:e.id,scroll:e.scrollWidth,width:e.clientWidth});
 const view=document.querySelector('[data-view="'+studio.state.room+'"]');if(view.scrollHeight>view.clientHeight+2)overflow.push({id:'room-height',scroll:view.scrollHeight,height:view.clientHeight});
 return {textCount,small,overlaps,outside,overflow,documentOverflow:document.documentElement.scrollWidth>innerWidth};
}'''


def wait_for(page, expression, **kwargs):
    # Playwright's wait_for_function uses eval inside the page. Keep the real
    # production CSP enforced and poll through the debugger's evaluate instead.
    deadline=time.monotonic()+kwargs.get('timeout',30000)/1000
    while not page.evaluate(expression):
        assert time.monotonic()<deadline, 'Timed out: '+expression
        page.wait_for_timeout(50)


def show_layout(page, room, *, focus_main=False):
    # showRoom queues the virtual rows for the next frame. A drawer resize or
    # a delivery refresh can still be in progress when that frame arrives.
    page.evaluate("""async ({room, focus}) => {
        const workspace = document.getElementById('workspace');
        const previous = studio.state.destinations;
        // A resize can start another draw before a DOM observer sees the last
        // one finish. Capture the generation when draw starts, before awaiting it.
        const lists = [studio.sources, studio.mixer];
        const rendered = new Map();
        const own = lists.map(list => Object.getOwnPropertyDescriptor(list, 'draw'));
        try {
            for (const list of lists) {
                const draw = list.draw;
                list.draw = async function(...args) {
                    const before = this.generation;
                    const work = draw.apply(this, args);
                    const generation = this.generation;
                    const result = await work;
                    if (generation !== before && generation === this.generation)
                        rendered.set(this, generation);
                    return result;
                };
            }
            studio.showRoom(room);
            if (studio.state.room !== room) throw Error('Room did not open: ' + room);
            if (focus) document.getElementById('main').focus();
            const deadline = performance.now() + 5000;
            let stable = 0;
            while (stable < 2) {
                await new Promise(requestAnimationFrame);
                const resizing = workspace.getAnimations().some(a =>
                    a.transitionProperty === 'grid-template-columns' && a.playState !== 'finished');
                const redrawing = lists.some(list => list.el.getClientRects().length &&
                    (list.scheduled || rendered.get(list) !== list.generation));
                const loading = room === 'deliver' && studio.state.destinations === previous;
                if (performance.now() > deadline) {
                    throw Error('Layout did not settle in ' + room + ': ' +
                        JSON.stringify({resizing, redrawing, loading, fonts: document.fonts.status}));
                }
                stable = resizing || redrawing || loading || document.fonts.status === 'loading'
                    ? 0 : stable + 1;
            }
        } finally {
            lists.forEach((list, i) => {
                if (own[i]) Object.defineProperty(list, 'draw', own[i]);
                else delete list.draw;
            });
        }
    }""", dict(room=room, focus=focus_main))


def main():
    run = ARTIFACTS/'phase8-ui'/datetime.now(timezone.utc).strftime('%Y%m%dT%H%M%SZ')
    run.mkdir(parents=True)
    report = dict(passed=False, checks=0, errors=[], layouts=[], scale={}, output=str(run))
    assets=['prototype.html','studio.js','studio.css','logo-mark.svg']
    report['asset_hashes']={name:hashlib.sha256((ROOT/'studio-ui'/name).read_bytes()).hexdigest() for name in assets}
    exe = Path(os.environ.get('LOGICCUT_VERIFY_EXE', ROOT/'target/release/logiccut-studio.exe'))
    report['executable'] = dict(path=str(exe), bytes=exe.stat().st_size, sha256=hashlib.sha256(exe.read_bytes()).hexdigest())
    parser = html5lib.HTMLParser(strict=False)
    parser.parse((ROOT/'studio-ui/prototype.html').read_text('utf-8'))
    report['html_errors'] = [str(e) for e in parser.errors]
    meta = ARTIFACTS/'phase6-server.json';meta.unlink(missing_ok=True)
    env = dict(os.environ, LOGICCUT_MOCK_OBS='1')
    log = (ARTIFACTS/'ui-server.log').open('w', encoding='utf-8')
    vault = ARTIFACTS/'phase6-destinations.json';vault_snapshot = vault.read_bytes() if vault.exists() else None
    child = subprocess.Popen([str(exe), '--serve-ui'], cwd=ROOT, env=env, stdout=log, stderr=log, creationflags=subprocess.CREATE_NO_WINDOW)
    http = urllib.request.build_opener(urllib.request.ProxyHandler({}));saved = None;auth = None;browser = None

    def check(condition, label):
        if not condition: raise AssertionError(label)
        report['checks'] += 1

    def api(op, args=None):
        req = urllib.request.Request(base+'/api', data=json.dumps(dict(op=op, args=args or {})).encode(), headers={'Content-Type':'application/json','X-Studio-Token':auth})
        v = json.load(http.open(req, timeout=110))
        if not v['ok']: raise RuntimeError(v['error'])
        return v['result']

    try:
        deadline=time.monotonic()+60
        while not meta.exists():
            assert child.poll() is None and time.monotonic()<deadline,'Rust server did not start'
            time.sleep(.05)
        url=json.loads(meta.read_text())['url'];parts=urllib.parse.urlsplit(url);auth=urllib.parse.parse_qs(parts.fragment)['token'][0];base=f'{parts.scheme}://{parts.netloc}'
        boot=api('bootstrap');saved=boot['settings']
        check(boot['studio']['obs_mode']!='native','Scale fixtures cannot touch physical capture devices')
        # Verify the assets actually delivered by this binary before interacting with it.
        # Hashing only the checkout misses an older executable with embedded assets.
        for file,digest in report['asset_hashes'].items():
            with http.open(base+'/'+file,timeout=10) as response:
                check(hashlib.sha256(response.read()).hexdigest()==digest, f'Gateway serves the current {file}')
        check('access_token' not in json.dumps(boot) and 'refresh_token' not in json.dumps(boot),'No credentials cross IPC')
        defaults={'shortcuts':{'palette':'Ctrl+K','ai':'Ctrl+Shift+A','ai_alt':'Ctrl+/','record':'Ctrl+Shift+R','stream':'Ctrl+Shift+S','mute':'Ctrl+M','studio':'Ctrl+Shift+T','transition':'Space','help':'?','left_drawer':'[','right_drawer':']','theme':'T','cinema':'F',**{'room_'+r:str(i+1) for i,r in enumerate(ROOMS)}},'layout':{'left':250,'right':320,'mixer':200,'left_open':True,'right_open':False},'appearance':{'theme':'dark','room':'inputs'}}
        api('settings',defaults)
        with sync_playwright() as pw:
            browser=pw.chromium.launch(headless=True,channel=os.environ.get('LOGICCUT_BROWSER_CHANNEL','msedge'));page=browser.new_page(viewport=dict(width=1440,height=900))
            page.on('pageerror',lambda e:report['errors'].append(str(e)))
            page.on('console',lambda m:report['errors'].append(m.text) if m.type=='error' else None)
            page.on('response',lambda r:report['errors'].append(f'HTTP {r.status} {r.url.split("?")[0]}') if r.status>=400 else None)
            def request_failed(request):
                url_path=urllib.parse.urlsplit(request.url).path
                op=request.post_data_json.get('op','') if url_path=='/api' and request.method=='POST' else ''
                report['errors'].append(f'Network failure {url_path} {op} during check {report["checks"]} ({request.failure})')
            page.on('requestfailed',request_failed)
            page.goto(url,wait_until='domcontentloaded');wait_for(page,'window.studio?.state?.studio')
            check(not report['html_errors'],'HTML parses without errors')
            check(page.locator('#rooms [data-room]').count()==6,'Six room tabs')
            check(page.evaluate('document.querySelectorAll("[id]").length===new Set([...document.querySelectorAll("[id]")].map(e=>e.id)).size'),'Unique element IDs')
            wait_for(page,"document.fonts.check('13px Inter') && document.fonts.check('12px \"Geist Mono\"')")
            check(page.evaluate('performance.getEntriesByType("resource").every(r=>r.name.startsWith(location.origin))'),'No external fonts, icons or network resources')
            for room,name in [('live','#recordButton'),('inputs','#addInputMain')]:
                page.evaluate('room=>studio.showRoom(room)',room)
                main_button=page.locator(name);color='e=>getComputedStyle(e).backgroundColor'
                page.mouse.move(2,2);page.wait_for_timeout(300);resting=main_button.evaluate(color)
                main_button.hover();page.wait_for_timeout(300)
                check(main_button.evaluate(color)==resting,'Pointing at a main button keeps its color and label: '+name)
            check(page.locator('#scaleMode,#useC922Quick').count()==0,'No developer button and no button for one webcam')
            page.locator('#addInputMain').click();page.locator('[data-source-kind=phone]').click()
            check(page.locator('#modalBody input').first.input_value()=='','The phone form starts without an address')
            page.keyboard.press('Escape')
            # The live picture is black until something is added. The words over it must
            # not wait for the first four seconds of the page to pass.
            shown=page.evaluate('''async()=>{
                const image=document.getElementById('livePreviewImg'),before=state.preview,clock=performance.now;
                const empty={...before,obs_live:true,preview_url:'http://127.0.0.1:1/preview.mjpg',has_non_black_frame:false,camera_status:'Add a camera or your screen'};
                state.closed=true;performance.now=()=>1500;
                try{
                    applyPreview(empty);
                    const black=document.createElement('canvas');black.width=16;black.height=9;
                    image.src=black.toDataURL();await image.decode();applyPreview(empty);
                    const words=document.getElementById('monitorStatus');
                    return [image.naturalWidth,words.getClientRects().length>0,words.innerText];
                }finally{performance.now=clock;previewUrl='';image.removeAttribute('src');applyPreview(before);state.closed=false;}
            }''')
            check(shown[0]==16 and shown[1] and 'Add a camera or your screen' in shown[2],f'The first screen says what to do at once: {shown}')
            page.locator('.source-row').first.click();selected=page.locator('.source-row strong').first.inner_text()
            check(page.locator('#ctxName').inner_text()==selected,'Selected source appears in Ask chip')
            field=page.locator('.source-property input[type=number]').first
            if field.count():
                old=field.input_value()
                field.fill('1280' if old!='1280' else '640')
                check(field.input_value() in page.locator('.settings-json textarea').input_value(),'Source fields update the JSON draft')
                page.locator('.property-actions button').first.click()
                check(field.input_value()==old,'Source reset restores the prior value')
            page.keyboard.press('Control+k');check(page.locator('#commandSearch').evaluate('e=>e===document.activeElement'),'Ctrl+K focuses Ask bar')
            page.locator('#commandSearch').fill('lgctprc');check(page.locator('.command-row').count()>0,'Fuzzy command matching');page.keyboard.press('Enter');check(page.locator('[data-view=edit]').is_visible(),'Command executes room action')
            page.locator('#main').focus();page.keyboard.press('[');check(page.locator('#deck').is_hidden(),'Left drawer collapses');page.keyboard.press('[');check(page.locator('#deck').is_visible(),'Left drawer reopens')
            page.keyboard.press(']');check(page.locator('#aiPanel').is_visible(),'Agent drawer opens');page.locator('#main').focus();page.keyboard.press(']');check(page.locator('#aiPanel').is_hidden(),'Agent drawer closes')
            def saved_settings(response):
                if response.url != base + '/api' or response.request.method != 'POST':
                    return {}
                payload = response.request.post_data_json
                return payload.get('args', {}) if payload.get('op') == 'settings' else {}

            with page.expect_response(
                lambda r: saved_settings(r).get('appearance', {}).get('theme') == 'light',
                timeout=5000,
            ) as saved_theme:
                page.keyboard.press('t')
                check(page.locator('html').get_attribute('data-theme') == 'light', 'Theme shortcut')
            check(saved_theme.value.json().get('ok') is True, 'Rust accepted the theme change')
            check(api('settings')['appearance']['theme'] == 'light', 'Theme persisted by Rust')
            page.keyboard.press('t')
            for i,room in enumerate(ROOMS):
                page.locator('#main').focus();page.keyboard.press(str(i+1));check(page.locator(f'[data-view={room}]').is_visible(),f'Room shortcut {i+1}')
            page.locator('#main').focus();page.keyboard.press('?');check(page.locator('#modalBackdrop').is_visible(),'Shortcut help');page.keyboard.press('Escape')
            page.evaluate('studio.showRoom("inputs")');page.locator('.source-row').first.click(button='right');check(page.locator('#contextPop').is_visible(),'Inline AI popover');check(page.locator('#popSugg button').count()>0,'Contextual suggestions');page.keyboard.press('Escape')
            box=page.locator('#videoWell').bounding_box();page.mouse.move(box['x']+box['width']*.2,box['y']+box['height']*.2);page.mouse.down();page.mouse.move(box['x']+box['width']*.7,box['y']+box['height']*.7,steps=5);page.mouse.up()
            check(page.locator('#contextPop').is_visible(),'Drag-on-picture prompt');check(page.evaluate('studio.state.context.region.width>0.4'),'Normalized region attached');page.keyboard.press('Escape')
            page.evaluate('studio.toggleAI(true)');page.locator('#chatPrompt').fill('list scenes');page.locator('#sendChat').click();page.wait_for_selector('.tool-card[data-status=done]')
            card=page.locator('.tool-card').first
            check('List scenes' in card.inner_text() and card.locator('.tool-id').is_hidden(),'Default tool summary uses a readable name')
            card.locator('summary').click()
            check('obs_list_scenes' in card.inner_text() and card.locator('pre').is_visible(),'Expanded tool includes stable name and structured result')
            card.locator('summary').click()
            wait_for(page,'!document.getElementById("sendChat").disabled')
            check('Local' in page.locator('.assistant small').first.inner_text(),'Local command identified without a model claim')
            check(page.evaluate('document.querySelector(".assistant .reply-body").textContent.includes(studio.state.studio.active_scene)'),'Local answer includes the active scene name')
            page.evaluate('(prompt)=>studio.sendChat(prompt)', '/obs_create_scene '+json.dumps(dict(name='Phase 8 UI scene')))
            wait_for(page,'studio.state.studio.scenes.some(s=>s.name==="Phase 8 UI scene")')
            check('Phase 8 UI scene' in page.locator('#sceneList').inner_text(),'AI tool mutations refresh the scene registry')
            status=api('subscription');check(('Ready' in page.locator('#subscriptionStatus').inner_text())==status['connected'],'Subscription badge reflects usable OAuth credentials');check('refresh needed' not in page.locator('#subscriptionStatus').inner_text(),'Expired ID token does not produce stale badge');page.evaluate('studio.toggleAI(false)')
            page.evaluate('studio.toggleAI(true)')
            # The default assistant intentionally floats over the program picture.
            # Verify its geometry separately, then retain the full tiled layout audit.
            check(page.locator('#aiPanel.floating').is_visible(),'Chat floats by default')
            page.locator('#findChat').click()
            page.locator('#chatQuery').fill('list scenes')
            check(page.locator('#chatThread .hit').count()==1,'Search highlights matching conversation turn')
            page.keyboard.press('Escape')
            check(page.locator('#chatSearchRow').is_hidden(),'Escape dismisses search first')
            page.locator('.reuse-prompt').first.click()
            check(page.locator('#chatPrompt').input_value()=='list scenes','Reuse inserts an editable draft')
            page.locator('#miniChat').click()
            check(page.locator('#chatBubble').is_visible(),'Minimized assistant leaves a restore button')
            page.locator('#chatBubble').click()
            check(page.locator('#chatPrompt').input_value()=='list scenes','Minimize preserves a draft')
            page.locator('#chatFold').click()
            check(page.locator('#chatThread').is_hidden(),'Composer-only mode hides history')
            page.locator('#chatFold').click()
            def drag_handle(selector,dx,dy):
                bounds=page.locator(selector).bounding_box()
                x,y=bounds['x']+bounds['width']/2,bounds['y']+bounds['height']/2
                page.mouse.move(x,y)
                page.mouse.down()
                page.mouse.move(x+dx,y+dy,steps=8)
                page.mouse.up()
                page.wait_for_timeout(120)
            panel=page.locator('#aiPanel')
            start=panel.bounding_box()
            drag_handle('#moveChat',-70,-60)
            moved=panel.bounding_box()
            check(moved['x']<start['x']-55 and moved['y']<start['y']-45,'Floating chat drag moves the window')
            drag_handle('#chatResize',50,30)
            resized=panel.bounding_box()
            check(resized['width']>start['width']+40 and resized['height']>start['height']+20,'Floating assistant resizes in two dimensions')
            page.locator('#moveChat').focus()
            page.keyboard.press('ArrowLeft')
            check(panel.bounding_box()['x']<resized['x'],'Arrow keys move floating assistant')
            page.locator('#moveChat').dblclick()
            check(abs(panel.bounding_box()['width']-start['width'])<2,'Reset restores default chat size')
            page.locator('#chatPrompt').fill('')
            # Only local scene queries are used. Observe the real request just before the gateway.
            page.evaluate('''()=>{
                window.captureChatFetch=window.fetch;
                window.selectionLog=[];
                window.fetch=(url,opts)=>{
                    if(url==='/api/chat/stream')selectionLog.push(JSON.parse(opts.body).args.context);
                    return captureChatFetch(url,opts);
                };
            }''')
            try:
                prompt=page.locator('#chatPrompt')
                toggle=page.locator('#chatListToggle')
                prompt.fill('Keep the first draft')
                page.evaluate('studio.selectContext("source","First selection","first")')
                first_model=page.locator('#aiModel').input_value()
                first_thread=page.locator('#chatThread > *').all_text_contents()
                check(len(first_thread)>1 and page.locator('#chatThread details').count()>=1,'Conversation contains earlier turns and tool results')
                toggle.click()
                check(not page.locator('#includeRecent').is_checked(),'Previous messages are opt-in')
                page.locator('#newChat').click()
                check(prompt.input_value()=='' and page.locator('#chatThread > *').count()==0 and page.locator('#chatContext').is_hidden(),'A second chat starts with an empty draft and no selection')
                def local_turn():
                    prompt.fill('list scenes')
                    page.locator('#sendChat').click()
                    wait_for(page,'!document.getElementById("sendChat").disabled')
                local_turn()
                local_turn()
                check(page.evaluate('selectionLog.length===2&&selectionLog.every(context=>!("previous_exchanges" in context))'),'Default requests omit chat history')
                toggle.click()
                page.locator('.session-item:has([aria-current=true]) .rename-session').click()
                name_field=page.locator('.session-name')
                name_field.fill('Camera notes')
                name_field.press('Enter')
                check(page.locator('#sessionName').inner_text()=='Camera notes','Rename distinguishes conversations with matching first prompts')
                page.locator('.session-item:has([aria-current=true]) .rename-session').click()
                name_field.fill('Discarded title')
                name_field.press('Escape')
                check(page.locator('#sessionName').inner_text()=='Camera notes' and page.locator('#chatList').is_visible(),'Escape cancels renaming and keeps the list open')
                page.locator('#includeRecent').check()
                page.keyboard.press('Escape')
                check(page.locator('#recentScope').is_visible() and page.locator('#chatList').is_hidden(),'Including previous exchanges has a visible reminder')
                local_turn()
                check(page.evaluate('selectionLog.at(-1).previous_exchanges.length===2 && selectionLog.at(-1).previous_exchanges.every(t=>t.user==="list scenes"&&typeof t.assistant==="string"&&Object.keys(t).length===2)'),'Follow-ups include only finished text exchanges from the active session')
                local_turn()
                local_turn()
                check(page.evaluate('selectionLog.at(-1).previous_exchanges.length===3'),'Recent context is limited to three exchanges')
                page.locator('#recentScope').click()
                local_turn()
                check(page.evaluate('!("previous_exchanges" in selectionLog.at(-1))'),'Removing the history reminder restores single-message send')
                thread=page.locator('#chatThread')
                thread.evaluate('el=>el.scrollTop=0')
                page.locator('#chatLatest').wait_for(state='visible')
                check(thread.evaluate('el=>el.scrollTop===0'),'Older messages remain readable')
                page.locator('#chatLatest').click()
                check(thread.evaluate('el=>Math.abs(el.scrollHeight-el.clientHeight-el.scrollTop)<2'),'Jump to latest brings the last reply into view')
                prompt.fill('Second draft')
                toggle.click()
                page.locator('.session-item [aria-current=false]').first.click()
                check(prompt.input_value()=='Keep the first draft' and page.locator('#chatTarget').inner_text()=='First selection' and page.locator('#aiModel').input_value()==first_model,'Switching chats restores draft, selection and model')
                check(page.locator('#chatThread > *').all_text_contents()==first_thread,'Other messages and tool cards are isolated')
                toggle.click()
                page.locator('.session-item [aria-current=false]').first.click()
                check(prompt.input_value()=='Second draft' and page.locator('#chatThread .assistant').count()==6,'Return to a conversation preserves its own messages and draft')
                toggle.click()
                page.locator('.session-item:has([aria-current=true]) .remove-session').click()
                check(page.locator('.session-item').count()==2,'Removing a conversation requires confirmation')
                page.locator('.remove-session.confirm').click()
                check(prompt.input_value()=='Keep the first draft' and page.locator('#chatList').is_hidden(),'Confirmed removal returns to the earlier draft')
                page.locator('#clearTarget').click()
                prompt.fill('')
            finally:
                page.evaluate('window.fetch=window.captureChatFetch;delete window.captureChatFetch;delete window.selectionLog')
            # Quoting must never submit a message, replace a draft, or insert markup as HTML.
            page.locator('#chatPrompt').fill('Follow up')
            page.locator('.quote-response').first.click()
            draft=page.locator('#chatPrompt').input_value()
            check(draft.startswith('Follow up\n\n> ') and page.evaluate('studio.state.studio.active_scene') in draft,'Quote appends readable context to a draft')
            check(page.locator('#chatPrompt').evaluate('el=>el===document.activeElement'),'Quote returns focus to the prompt')
            check(not api('cancel_ai')['cancelled'],'Gateway rejects cancelling an idle turn')
            # Simulate a slow stream so Stop can be tested without a network AI turn.
            # Leave every other request on the normal Rust gateway.
            page.evaluate(r"""() => {
              window.savedStudioFetch=window.fetch;
              const encoder=new TextEncoder();
              let stream;
              window.fetch=async (url,opts)=>{
                if(url==='/api/chat/stream'){
                  return new Response(new ReadableStream({start(controller){
                    stream=controller;
                    stream.enqueue(encoder.encode('data: {"type":"progress","stage":"accepted"}\n\n'));
                  }}));
                }
                if(url==='/api'&&JSON.parse(opts.body).op==='cancel_ai'){
                  stream.enqueue(encoder.encode('data: {"type":"error","error":"AI turn cancelled"}\n\n'));
                  stream.close();
                  return Response.json({ok:true,result:{cancelled:true}});
                }
                return savedStudioFetch(url,opts);
              };
            }""")
            try:
                page.locator('#chatPrompt').fill('Slow response fixture')
                page.locator('#sendChat').click()
                page.wait_for_selector('#stopChat:enabled')
                check(page.locator('#chatListToggle').is_disabled(),'Switching chats waits for an active reply to settle')
                check(page.locator('#sendChat').is_hidden() and page.locator('#stopChat').is_visible(),'Working assistant offers Stop in place of Send')
                page.locator('#chatPrompt').fill('Draft for the next turn')
                page.locator('#stopChat').click()
                page.wait_for_selector('#sendChat:enabled')
                check(page.locator('.chat-stopped').inner_text()=='Reply stopped','Stopped response is distinguished from a failure')
                check(page.locator('#stopChat').is_hidden() and page.locator('#chatPrompt').input_value()=='Draft for the next turn','Stopping a reply preserves the next draft')
            finally:
                page.evaluate('window.fetch=window.savedStudioFetch; delete window.savedStudioFetch')
            page.locator('#chatPrompt').fill('show scenes')
            page.locator('#sendChat').click()
            wait_for(page,'!document.getElementById("sendChat").disabled')
            check('Phase 8 UI scene' in page.locator('.assistant .reply-body').last.inner_text(),'Real local tool responds after a simulated cancellation')
            page.locator('#chatMode').click()
            wait_for(page,'document.getElementById("workspace").classList.contains("right-open")')
            check(page.locator('#aiPanel.floating').count()==0,'Assistant docks on demand')
            # A pasted file is independent of the OS dialog and never starts an export on its own.
            page.evaluate('studio.showRoom("deliver")')
            check(page.locator('#queueChoose').inner_text()=='Enter a path','The local gateway offers a path instead of an unavailable Windows picker')
            page.locator('#queueChoose').click()
            check(page.evaluate('document.activeElement.id==="exportFile"'),'Export action focuses the path field')
            sample=ARTIFACTS/'phase6-narration.wav'
            page.locator('#exportFile').fill('"'+str(sample)+'"')
            page.locator('#exportFile').press('Tab')
            check(page.locator('#exportFile').input_value()==str(sample),'Explorer quotes are stripped on change')
            check(page.locator('#queueFile').inner_text()==sample.name and page.locator('.export-field .media-name').inner_text()==sample.name,'Compact fields display the filename')
            page.locator('#queueExport').click()
            check(page.locator('#toast').inner_text()=='Choose a video file for export.' and page.evaluate('!Object.keys(studio.state.jobData).length'),'An audio file cannot start a video export')
            page.locator('#exportFile').fill('')
            page.evaluate('studio.showRoom("edit")')
            check(page.locator('#logiccutFile').input_value()=='' and page.locator('#clipTransport').is_hidden(),'The export path leaves the editing input and monitor untouched')
            page.locator('#logiccutFile').fill(str(ARTIFACTS/'phase6-narration.wav'));page.locator('#logiccutPreset').select_option('silence-trim');page.locator('#proposeEdit').click();wait_for(page,'studio.state.proposal?.status==="proposed"');check(page.locator('#propApply').is_disabled(),'Apply waits for review');page.locator('#propReview').click();page.wait_for_selector('#modalBackdrop:not([hidden])');check(page.locator('#modalTitle').inner_text()=='Review silence-trim','Proposal review shows real config');page.keyboard.press('Escape');check(page.locator('#propApply').is_enabled(),'Reviewed proposal can apply');page.locator('#propDismiss').click();wait_for(page,'studio.state.proposal.status==="dismissed"');check(page.locator('#propApply').is_disabled(),'Dismissed proposal cannot run')
            if (ARTIFACTS/'phase6-narration.wav').exists():
                page.locator('#proposeEdit').click();wait_for(page,'studio.state.proposal.status==="proposed"');page.locator('#propReview').click();page.wait_for_selector('#modalBackdrop:not([hidden])');page.keyboard.press('Escape');page.locator('#propApply').click();wait_for(page,'Object.values(studio.state.jobData).some(j=>j.status==="done")',timeout=90000);check(page.locator('.timeline-segment').count()>0,'Applied real silence edit populates timeline')
                page.locator('#logiccutJobs .job-row button').first.click()
                completed=page.locator('#renderQueue article[data-status="done"]').first
                check(completed.is_visible() and completed.locator('.job-state').inner_text()=='Complete','Completed edits open in Deliver with their actual job status')
                check(not completed.locator('details').get_attribute('open') and not completed.locator('pre').is_visible(),'Processing details stay collapsed by default')
                completed.locator('summary').click()
                check(completed.locator('pre').is_visible() and 'segments' in completed.locator('pre').inner_text(),'Job details include the actual worker response')
            # Test empty channels before switching to the synthetic 120+120 catalog.
            page.evaluate('studio.showRoom("inputs")')
            page.set_viewport_size(dict(width=1024,height=680))
            page.wait_for_timeout(320)
            check(page.locator('#connectAudio').is_visible() and page.evaluate("""()=>{
                const button=document.querySelector('#connectAudio').getBoundingClientRect();
                const host=document.querySelector('#inputMixer').getBoundingClientRect();
                return button.top>=host.top&&button.bottom<=host.bottom&&button.right<=host.right;
            }"""),'Empty mixer keeps the connect button entirely visible beside docked chat')
            page.set_viewport_size(dict(width=1440,height=900))
            page.locator('#addInputMain').click()
            check(page.locator('[data-source-kind]').count()==7,'Add input opens the source picker')
            check(page.locator('[data-source-kind=browser]').count()==0,'A web page would stay empty, so it is not offered')
            search=page.get_by_role('searchbox',name='Search input types')
            search.fill('background')
            check(page.locator('[data-source-kind]:visible').count()==1,'Background finds the solid color form')
            search.press('Enter')
            name=page.locator('#newSourceName')
            name.fill(page.evaluate('studio.state.studio.active_scene'))
            page.locator('.new-source .commit').click()
            check(name.evaluate('el=>!el.validity.valid'),'Duplicate scene or source names are rejected')
            name.fill('Layer color test')
            page.get_by_role('textbox',name='Hex color').fill('#cc8844')
            page.locator('.new-source .commit').click()
            wait_for(page,'studio.state.selected?.name==="Layer color test"')
            check(page.evaluate('studio.state.selected?.settings?.color===0xff4488cc'),'Layer color is stored in OBS channel order')
            hexfield=page.get_by_role('textbox',name='Layer hex color')
            hexfield.fill('#0055AA')
            check(json.loads(page.locator('.settings-json textarea').input_value())['color']==0xffaa5500,'Swatch and advanced settings share one draft')
            page.locator('.property-actions button').first.click()
            check(hexfield.input_value()=='#CC8844','Reset restores the original color')
            hexfield.fill('#4477BB')
            page.locator('.property-actions button').last.click()
            wait_for(page,'studio.state.selected?.settings?.color===0xffbb7744')
            page.locator('.property-actions button').first.click()
            check(hexfield.input_value()=='#4477BB','Apply persists the new color')
            page.locator('#closeInspector').click()
            page.locator('#addSource').click()
            page.locator('[data-source-kind=text]').click()
            name.fill('Title test')
            page.locator('#sourceText').fill('An on-screen title')
            page.locator('.new-source .commit').click()
            wait_for(page,'studio.state.selected?.name==="Title test"')
            check(page.locator('.inspector-entry textarea').input_value()=='An on-screen title','Text arrives in the inspector')
            page.locator('#addSource').click()
            page.locator('.advanced-source').click()
            check(page.locator('#toolArgs').is_visible() and page.locator('#toolSelect').input_value()=='obs_add_source','Advanced add opens the tool settings even with a selected layer')
            page.locator('#closeInspector').click()
            page.evaluate('studio.selectContext("studio","Studio")')
            page.evaluate('studio.showRoom("inputs");studio.loadScale()');wait_for(page,'document.getElementById("sourceList").dataset.total==="240"')
            check(page.locator('.source-row').count()<30,'240 source rows are virtualized');check(page.locator('.mixer-row').count()<20,'120 mic rows are virtualized');page.locator('#sourceList').evaluate('e=>e.scrollTop=e.scrollHeight');page.wait_for_timeout(200);check(page.locator('.source-row').count()<30,'Scrolled source DOM stays bounded');page.locator('#sourceList').evaluate('e=>e.scrollTop=0')
            start=time.monotonic();page.locator('#sourceSearch').fill('119');wait_for(page,'document.getElementById("sourceList").dataset.total==="2"');report['scale']['filter_ms']=round((time.monotonic()-start)*1000,2);check(report['scale']['filter_ms']<750,'240-channel filter remains responsive')
            page.locator('#mixerSearch').fill('120');wait_for(page,'document.getElementById("mixerList").dataset.total==="1"');page.locator('#muteAll').click();page.wait_for_timeout(250);check(api('scale_window',dict(kind='microphone',query='120'))['rows'][0]['muted'],'Bulk mute reaches Rust');page.locator('#soloAll').click();page.wait_for_timeout(250);check(api('scale_window',dict(kind='microphone',query='120'))['rows'][0]['solo'],'Bulk solo reaches Rust');page.locator('#bulkTrack').select_option('6');page.wait_for_timeout(250);check(api('scale_window',dict(kind='microphone',query='120'))['rows'][0]['tracks']==[6],'Six-track routing reaches Rust')
            report['scale'].update(cameras=120,microphones=120,serialized_window_bytes=len(json.dumps(api('scale_window',dict(limit=24))).encode()))
            page.locator('#sourceSearch').fill('');page.locator('#mixerSearch').fill('');page.evaluate('studio.cameraPicker()');page.wait_for_selector('.camera-row');check(page.locator('.camera-row').count()<24,'Camera picker is virtualized');page.get_by_role('searchbox',name='Search cameras',exact=True).fill('119');wait_for(page,'document.querySelector(".camera-window").dataset.total==="1"');check('119' in page.locator('.camera-row').inner_text(),'Camera picker filtering')
            page.get_by_role('searchbox',name='Search cameras',exact=True).fill('no_such_device')
            wait_for(page,'document.querySelector(".camera-window").dataset.total==="0"')
            check('No matching devices' in page.locator('.camera-window .list-empty').inner_text(),'Empty capture search is specific to video devices')
            page.locator('.camera-window .list-empty button').click()
            wait_for(page,'document.querySelector(".camera-window").dataset.total==="120"')
            check(page.locator('.camera-row').count()<24,'Clearing search restores a bounded camera list')
            page.keyboard.press('Escape')
            # Real gateway validation of encrypted destination state; no external broadcast.
            page.evaluate('studio.showRoom("deliver")');page.locator('#destinationName').fill('Phase 8 local fixture');page.locator('#destinationUrl').fill('rtmp://127.0.0.1:9/live');page.locator('#streamKey').fill('phase8-private-fixture');check(page.locator('#streamKey').get_attribute('type')=='password','Stream key masked');page.locator('#showStreamKey').click();check(page.locator('#streamKey').get_attribute('type')=='text','Explicit newly entered key reveal');page.get_by_role('button',name='Save destination',exact=True).click();page.wait_for_selector('.destination-row');check('phase8-private-fixture' not in page.locator('#destinations').inner_text(),'Saved keys stay masked');check('phase8-private-fixture' not in vault.read_text(),'DPAPI vault contains no plaintext key');target=next(d for d in api('destinations')['targets'] if d['name']=='Phase 8 local fixture');api('destination_remove',dict(id=target['id']))
            for theme in ['dark','obsidian','light']:
                page.evaluate('(theme)=>{document.documentElement.dataset.theme=theme;studio.state.settings.appearance.theme=theme}',theme)
                # Resolve modern CSS colors and alpha through the browser's sRGB canvas.
                # Keep the original WCAG threshold and assertions unchanged.
                colors=page.evaluate("""() => {
                    const drawer=document.querySelector('.drawer'),canvas=document.createElement('canvas');
                    canvas.width=canvas.height=1;
                    const ctx=canvas.getContext('2d',{willReadFrequently:true}),chain=[];
                    for(let el=drawer;el;el=el.parentElement)chain.unshift(el);
                    for(const el of chain){ctx.fillStyle=getComputedStyle(el).backgroundColor;ctx.fillRect(0,0,1,1);}
                    const background=ctx.getImageData(0,0,1,1);
                    const rgb=data=>'rgb('+[...data].slice(0,3).join(', ')+')';
                    function foreground(el){
                        ctx.putImageData(background,0,0);
                        let opacity=1;
                        for(let p=el;p&&p!==drawer;p=p.parentElement)opacity*=Number(getComputedStyle(p).opacity);
                        ctx.globalAlpha=opacity;ctx.fillStyle=getComputedStyle(el).color;ctx.fillRect(0,0,1,1);ctx.globalAlpha=1;
                        return rgb(ctx.getImageData(0,0,1,1).data);
                    }
                    return [rgb(background.data),foreground(document.body),foreground(drawer.querySelector('.muted'))];
                }""")
                def luminance(color):
                    assert color.startswith('rgb('),f'Expected opaque sRGB, got {color}'
                    rgb=[int(v)/255 for v in re.findall(r'\d+',color)[:3]]
                    rgb=[v/12.92 if v<=.04045 else ((v+.055)/1.055)**2.4 for v in rgb]
                    return .2126*rgb[0]+.7152*rgb[1]+.0722*rgb[2]
                background=luminance(colors[0])
                ratios=[(max(background,luminance(c))+.05)/(min(background,luminance(c))+.05) for c in colors[1:]]
                report.setdefault('contrast',{})[theme]=dict(primary=round(ratios[0],2),muted=round(ratios[1],2))
                check(min(ratios)>=4.5,theme+' text contrast meets 4.5:1')
                for width,height in SIZES:
                    page.set_viewport_size(dict(width=width,height=height))
                    for right in [False,True]:
                        page.evaluate('(right)=>studio.toggleAI(right)',right)
                        for room in ROOMS:
                            show_layout(page, room, focus_main=True)
                            audit=page.evaluate(AUDIT);report['layouts'].append(dict(theme=theme,size=[width,height],room=room,agent=right,**audit));check(not any(audit[k] for k in ['small','overlaps','outside','overflow','documentOverflow']),f'{theme} {width}x{height} {room} agent={right}: {audit}')
            # Floating mode layers over main by design. Validate its bounds, the
            # underlying tiled panels, and unchanged video aspect independently.
            page.evaluate('studio.toggleAI(true)')
            page.locator('#chatMode').click()
            wait_for(page,'document.getElementById("aiPanel").classList.contains("floating")')
            for theme in ['dark','obsidian','light']:
                page.evaluate('(theme)=>{studio.state.settings.appearance.theme=theme;studio.toggleAI(true)}',theme)
                for width,height in SIZES:
                    page.set_viewport_size(dict(width=width,height=height))
                    for room in ROOMS:
                        show_layout(page, room)
                        audit=page.evaluate(AUDIT)
                        report['layouts'].append(dict(theme=theme,size=[width,height],room=room,agent='floating',**audit))
                        check(not any(audit[k] for k in ['small','outside','overflow','documentOverflow']) and all('aiPanel' in pair for pair in audit['overlaps']),f'Floating mode {theme} {width} {room}: {audit}')
                        panel=page.locator('#aiPanel').bounding_box()
                        check(panel['y']>=page.locator('#workspace').bounding_box()['y'] and panel['y']+panel['height']<=page.locator('.statusbar').bounding_box()['y']+1,'Floating assistant stays inside workspace')
                        if room in ['inputs','edit','color','live']:
                            box=page.locator('#videoWell').bounding_box()
                            check(box is not None and abs(box['width']-box['height']*16/9)<2,'Picture aspect preserved')
            page.evaluate('studio.toggleAI(false)')
            # 1.0 customization is verified through the same real settings API.
            page.set_viewport_size(dict(width=1440,height=900))
            page.evaluate('studio.toggleAI(false);studio.showRoom("inputs")')
            page.locator('#appearanceSettings').click()
            for theme in ['dark','obsidian','light']:
                page.locator('#preference-theme').select_option(theme)
                check(page.locator('html').get_attribute('data-theme')==theme,'Appearance theme '+theme)
            for accent in ['amber','cobalt','emerald','steel']:
                page.locator('#preference-accent').select_option(accent)
                check(page.locator('html').get_attribute('data-accent')==accent,'Accent palette '+accent)
            for density in ['compact','comfortable','spacious']:
                page.locator('#preference-density').select_option(density)
                check(page.locator('html').get_attribute('data-density')==density,'Density '+density)
            for preset in ['Minimal Canvas','Director','Live Switcher','Audio & Color','AI-First']:
                page.locator('#preference-preset').select_option(preset)
                page.wait_for_timeout(250)
                check(page.evaluate('studio.state.settings.appearance.preset')==preset,'Workspace preset '+preset)
            page.locator('#preference-preset').select_option('Director')
            page.locator('#preference-theme').select_option('obsidian')
            page.locator('#preference-accent').select_option('amber')
            page.locator('#preference-density').select_option('comfortable')
            page.keyboard.press('Escape')
            page.evaluate('studio.showRoom("inputs")');page.locator('#main').focus()
            page.keyboard.press('f')
            check(page.locator('#cinemaBar').is_visible() and page.locator('#titlebar').is_hidden(),'F enables cinema with floating commands')
            page.keyboard.press('Escape')
            check(page.locator('#titlebar').is_visible(),'Escape exits cinema')
            page.locator('#commandSearch').fill('f')
            check(not page.evaluate('studio.state.settings.appearance.cinema'),'Typing F never enters cinema')
            page.keyboard.press('Escape');page.locator('#commandSearch').fill('')
            handle=page.locator('.pane-resizer.left')
            handle.hover()
            box=handle.bounding_box()
            with page.expect_response(
                lambda r: saved_settings(r).get('layout', {}).get('left', 0) >= 275,
                timeout=5000,
            ) as saved_position:
                page.mouse.move(box['x']+3,box['y']+100)
                page.mouse.down()
                page.mouse.move(box['x']+33,box['y']+100,steps=5)
                page.mouse.up()
            check(saved_position.value.json().get('ok') is True, 'Rust accepted the split pane change')
            check(api('settings')['layout']['left']>=275,'Dragged split pane persists through Rust')
            before=api('settings');page.reload();wait_for(page,'window.studio?.state?.studio')
            check(page.evaluate('studio.state.settings.appearance.theme')=='obsidian','Obsidian theme survives reload')
            check(page.evaluate('studio.state.settings.layout.left')==before['layout']['left'],'Panel size survives reload')
            check(not re.search(r'\bOBS(?: Studio)?\b',page.locator('body').inner_text()),'UI has no upstream product branding')
            page.locator('#appearanceSettings').click();page.locator('#preference-preset').select_option('Director');page.keyboard.press('Escape')
            page.set_viewport_size(dict(width=1440,height=900));page.evaluate('studio.toggleAI(false);studio.showRoom("inputs")');page.screenshot(path=str(run/'inputs.png'));page.evaluate('studio.showRoom("live");studio.toggleAI(true)');page.screenshot(path=str(run/'live.png'))
            # Workspace customization and monitor overlays use the isolated settings fixture.
            page.set_viewport_size(dict(width=1440,height=900))
            page.evaluate('studio.toggleAI(false);studio.showRoom("inputs")')
            page.locator('#appearanceSettings').click()
            for key,value in [('navigation','icons'),('scenery','night'),('guides','both'),('chrome','fixed'),('accent','cobalt')]:
                page.locator('#preference-'+key).select_option(value)
            page.locator('[data-panel=left_open]').uncheck()
            page.locator('.slot button').first.click()
            page.locator('[data-panel=left_open]').check()
            def saved_workspace(response):
                settings = saved_settings(response)
                return ('A' in settings.get('workspaceSlots', {}) and
                        settings.get('appearance', {}).get('theme') == 'light')

            with page.expect_response(saved_workspace, timeout=5000) as saved_slot:
                page.locator('#preference-theme').select_option('light')
                page.keyboard.press('Escape')
                wait_for(page,'studio.state.settings.workspaceSlots.A.appearance.theme==="obsidian"')
            check(saved_slot.value.json().get('ok') is True, 'Rust accepted the saved workspace')
            check(api('settings')['workspaceSlots']['A']['appearance']['theme']=='obsidian','Saved workspace is independent of later changes')
            page.reload()
            wait_for(page,'window.studio?.state?.studio')
            page.keyboard.press('Control+k')
            page.locator('#commandSearch').fill('Recall workspace A')
            page.keyboard.press('Enter')
            wait_for(page,'document.documentElement.dataset.theme==="obsidian"')
            check(page.locator('#deck').is_hidden(),'Saved closed drawer stays closed during room restoration')
            page.locator('#drawerOpen').click()
            check(page.locator('#guideLines').is_visible(),'Workspace recall restores composition guides')
            check(page.locator('html').get_attribute('data-navigation')=='icons','Room icon preference persists')
            page.locator('#guides').click()
            check(page.locator('#guideLines').is_hidden(),'Guide cycle includes off')
            page.locator('#sourceSearch').fill('nonexistent fixture row')
            page.locator('#sourceList .list-empty button').click()
            check(not page.locator('#sourceSearch').input_value(),'Clear filters recovers empty source list')
            page.wait_for_selector('.source-row')
            page.evaluate('studio.toggleAI(true)')
            wait_for(page,'document.getElementById("chatPrompt").clientWidth>180')
            check(page.locator('#chatPrompt').bounding_box()['width']>180,'Assistant composer has usable text width')
            check(page.locator('#refreshSubscription').evaluate('e=>e.type==="button"'),'Refresh cannot submit the assistant form')
            page.evaluate('studio.toggleAI(false)')
            page.set_viewport_size(dict(width=1024,height=680))
            page.locator('#appearanceSettings').click()
            for section in ['Appearance','Workspace','Assistant','Monitor','Saved layouts']:
                link=page.get_by_role('button',name='Go to '+section,exact=True)
                link.click()
                check(link.get_attribute('aria-current')=='location','Current section highlighted '+section)
                check(page.evaluate('''()=>{const box=document.activeElement.getBoundingClientRect(), host=document.querySelector(".preference-content").getBoundingClientRect();return box.top>=host.top&&box.bottom<=host.bottom}'''),'Keyboard focus in settings section '+section)
            page.locator('#preference-rail').select_option('top')
            check(page.locator('#rooms').bounding_box()['width']>800,'Optional top navigation')
            page.locator('#preference-rail').select_option('left')
            page.locator('#preference-navigation').select_option('full')
            check(page.locator('#rooms button[data-room] .glyph:visible').count()==6,'Left rail icons survive the minimum window width')
            check(page.locator('#agentWord').is_visible(),'Assistant remains labeled on a small desktop')
            page.locator('#preference-sourceStyle').select_option('simple')
            page.keyboard.press('Escape')
            wait_for(page,'document.querySelector(".source-row")?.offsetHeight===40')
            check(page.locator('#rooms').bounding_box()['x']==0,'Left navigation restored')
            page.locator('.source-row').first.focus()
            page.keyboard.press('ArrowDown')
            check(page.locator('.source-row').nth(1).evaluate('e=>e===document.activeElement'),'Arrow navigation across sources')
            page.evaluate('studio.loadScale()')
            page.locator('#sourceFilterToggle').click()
            page.locator('[data-kind="camera"]').click()
            wait_for(page,'document.getElementById("sourceList").dataset.total==="120"')
            page.locator('[data-kind=""]').click()
            page.locator('#foldMix').click()
            check(page.locator('#inputMixer').bounding_box()['height']<55,'Mixer collapses to one row')
            page.locator('#foldMix').click()
            check(page.locator('#inputMixer').bounding_box()['height']>100,'Mixer restores its height')
            for w,h in [(1024,680),(1440,900),(1920,1080)]:
                page.set_viewport_size(dict(width=w,height=h))
                page.wait_for_timeout(210)
                bounds=page.locator('#mixerList').evaluate('''el=>{
                    const list=el.getBoundingClientRect();
                    const channel=el.querySelector('.mixer-row').getBoundingClientRect();
                    return [el.clientHeight/channel.height,list.width,channel.height]
                }''')
                check(bounds[0]>=.99 and abs(bounds[0]-round(bounds[0]))<.01 and bounds[2]>=48,'Whole unobscured mixer rows at '+str(w))
            page.set_viewport_size(dict(width=1024,height=680))
            page.evaluate('studio.state.settings.appearance.chatMode="dock";studio.toggleAI(true)')
            page.wait_for_timeout(330)
            check(page.locator('#mixerList').evaluate('''el=>{
                const r=el.querySelector('.mixer-row'), b=r.getBoundingClientRect();
                return el.scrollWidth===el.clientWidth && b.height>=48 && b.height<=el.clientHeight+1 &&
                  [...r.querySelectorAll('button,.mixer-name,.meter-well,.peak')].every(child=>{
                    const c=child.getBoundingClientRect();
                    return c.left>=b.left-1&&c.top>=b.top-1&&c.right<=b.right+1&&c.bottom<=b.bottom+1;
                  });
            }'''),'Every track control stays inside the narrow docked mixer')
            page.locator('#mixerList').evaluate('el=>el.scrollTop=el.scrollHeight')
            wait_for(page,'document.getElementById("mixerList").textContent.includes("Microphone 120")')
            check(page.locator('#mixerList').evaluate('''el=>Math.abs(el.getBoundingClientRect().bottom-el.querySelector('.mixer-row:last-child').getBoundingClientRect().bottom)<1'''),'Last microphone reachable after adaptive resize')
            page.evaluate('studio.state.settings.appearance.chatMode="float"')
            # Isolate image geometry after the gateway scenarios. Frames here are
            # deterministic synthetic canvases and never touch a capture device.
            page.evaluate('studio.toggleAI(false);studio.showRoom("inputs");studio.state.closed=true')
            page.wait_for_timeout(650)
            page.evaluate('studio.state.settings.appearance.guides="both";updateGuides()')
            for width,height in [(1920,1080),(640,640),(540,960),(1600,680)]:
                geometry=page.evaluate('''async ([w,h])=>{
                    const scratch=document.createElement('canvas');scratch.width=w;scratch.height=h;
                    const image=document.getElementById('livePreviewImg');
                    image.hidden=true;image.src=scratch.toDataURL();await image.decode();
                    image.hidden=false;document.getElementById('monitorStatus').hidden=true;
                    await new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)));
                    return ['videoWell','guideLines','livePreviewImg'].map(id=>{
                        const r=document.getElementById(id).getBoundingClientRect();
                        return [r.x,r.y,r.width,r.height];
                    });
                }''',[width,height])
                x,y,w,h=geometry[0]
                check(w>0 and h>0 and abs(w-h*width/height)<1.1,f'Frame {width} by {height} has its native aspect')
                check(all(abs(a-b)<1.1 for rect in geometry[1:] for a,b in zip(rect,geometry[0])),f'Frame and guides coincide at {width} by {height}')
            page.evaluate('studio.state.closed=false')
            # What the engine ended by itself must not go on looking active. Later polls
            # carry the same message again, and it is shown once.
            page.evaluate("""()=>{const ended={notices:[{id:9001,problem:true,text:'The replay buffer stopped.'}],studio:{status:{replay_buffer:{active:false}}},outputs:{}};
                applyOutputs({studio:{status:{replay_buffer:{active:true}}},outputs:{replay_buffer:{live:true,saving:true}}});
                window.saving=[replayButton.textContent,saveReplay.textContent,saveReplay.disabled];
                applyOutputs(ended);applyOutputs(ended);}""")
            check(page.evaluate('window.saving')==['Stop replay','Saving replay…',True],'A replay that is being saved is shown')
            check(page.locator('#replayButton').inner_text()=='Replay buffer' and page.locator('#saveReplay').is_hidden(),'An ended replay buffer can be started again')
            check(page.locator('.notice').count()==1,'A loss is told once')
            page.evaluate("()=>applyOutputs({notices:[{id:9002,problem:true,text:'The replay buffer stopped.'}]})")
            check(page.locator('.notice').count()==1,'The same loss again does not pile up')
            page.wait_for_timeout(5000)
            check(page.locator('.notice').is_visible(),'It stays until it is closed')
            page.locator('.notice button').click();check(page.locator('.notice').count()==0,'It can be closed')
            streams=page.evaluate("""()=>{const old=studio.state.destinations,out=[],show=outputs=>{applyOutputs({outputs});out.push([vaultSummary.textContent.split(' · ').slice(2).join(' '),streamButton.textContent.trim()]);};
                show({'destination:a':{live:false}});show({'destination:a':{live:true}});show({});renderDestinations(old);return out;}""")
            check(streams==[['0 live connecting…','Stop streams'],['1 live','Stop streams'],['0 live','Start stream']],f'Only a connected stream is live: {streams}')
            # Alt+F4 and the taskbar reach the page as this call, a moment after a change.
            theme=page.evaluate('document.documentElement.dataset.theme')
            page.evaluate("()=>{document.getElementById('themeToggle').click();return closeStudio();}")
            kept=json.loads((ARTIFACTS/'phase6-settings.json').read_text('utf-8'))
            check(kept['appearance']['theme']!=theme,'A setting changed just before closing is kept')
            check(not report['errors'],f'Console/JS/network errors: {report["errors"]}')
            check(all(hashlib.sha256((ROOT/'studio-ui'/name).read_bytes()).hexdigest()==digest for name,digest in report['asset_hashes'].items()),'UI assets stayed unchanged throughout verification')
            report['passed']=True;browser.close();browser=None
    except Exception as exc:
        report['failure']=str(exc)
        if browser:
            try: page.screenshot(path=str(run/'failure.png'))
            except Exception: pass
        raise
    finally:
        if browser:
            try: browser.close()
            except Exception: pass
        if auth:
            try:
                if saved: api('settings',saved)
                api('shutdown')
            except Exception: pass
        try:child.wait(timeout=25)
        except subprocess.TimeoutExpired:child.terminate();child.wait(timeout=10)
        log.close()
        if vault_snapshot is not None:vault.write_bytes(vault_snapshot)
        else:vault.unlink(missing_ok=True)
        report['server_exit_code']=child.returncode
        (run/'verification.json').write_text(json.dumps(report,indent=2),encoding='utf-8')
        (ARTIFACTS/'phase8-ui-latest.json').write_text(json.dumps(dict(path=str(run/'verification.json'),passed=report['passed'],checks=report['checks'],failure=report.get('failure')),indent=2))
        print(json.dumps({k:v for k,v in report.items() if k!='layouts'},indent=2),flush=True)

if __name__=='__main__':main()
