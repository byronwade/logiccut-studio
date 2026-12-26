"""Serial Windows desktop checks with an isolated artifact directory per case.
Uses the graphics-only native verification runtime for real canvas and output checks.
All other cases use isolated mock capture. Each run checks the previous file contents.
No external model, camera, microphone, channel or user production is needed.
"""
import argparse
import os,stat,socket,subprocess,json,urllib.request,time,uuid,hashlib
from pathlib import Path
from playwright.sync_api import sync_playwright

ROOT=Path(__file__).resolve().parents[1]
# Studio must take its helpers with it. WebView2 closes on its own a little later.
def children(pid):
 query="Get-CimInstance Win32_Process -Filter 'ParentProcessId=%d'|Where-Object Name -ne 'msedgewebview2.exe'|ForEach-Object{$_.Name+' '+$_.ProcessId}"%pid
 found=subprocess.run(['powershell','-NoProfile','-Command',query],capture_output=True,text=True,timeout=60,creationflags=subprocess.CREATE_NO_WINDOW)
 assert found.returncode==0,found.stderr
 return found.stdout.split('\n')[:-1]
CASES=["switch","switch_gpu","damaged","consent","interrupt","retry_gpu","first_launch","late_edit","other_window","unsaved","live_keys","recordings","save_fail","camera_start"]
def run_case(case,folder,exe,reopen=None):
 resume=None
 fixture=not case.endswith('_gpu')
 out=reopen[0] if reopen else folder/(case+'-'+uuid.uuid4().hex)
 out.mkdir(parents=True,exist_ok=reopen is not None)
 print(case, out, flush=True)
 if case=='damaged':
  documents={'phase6-settings.json':b'{"shortcuts":{},"layout":false}', 'phase6-destinations.json':b'{"keys":{"one":"synthetic-secret"},"destinations":null}'}
  for name,raw in documents.items():
   (out/name).write_bytes(raw)
 if case=='recordings':(out/'recordings').write_bytes(b'not a folder')
 if case in ('consent','first_launch'):
  import base64
  auth=out/'isolatedAuth'
  auth.mkdir()
  (auth/'studio-isolated').write_bytes(b'')
  claim=base64.urlsafe_b64encode(json.dumps({'email':'test@example.test','exp':int(time.time())+1800,'https://api.openai.com/auth':{'chatgpt_account_id':'verification-account','chatgpt_plan_type':'plus'}}).encode()).rstrip(b'=').decode()
  synthetic='x.'+claim+'.test'
  (auth/'auth.json').write_text(json.dumps({'auth_mode':'chatgpt','tokens':{'access_token':synthetic,'id_token':synthetic,'account_id':'verification-account','refresh_token':'synthetic-refresh'}}))
 with socket.socket() as sock:
  sock.bind(('127.0.0.1',0))
  port=sock.getsockname()[1]
 env=dict(os.environ,LOGICCUT_MOCK_OBS='1' if fixture else '0',LOGICCUT_ARTIFACT_DIR=str(out),LOGICCUT_AUTH_HOME=str(out/'isolatedAuth'),
  WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f'--remote-debugging-port={port} --disable-background-networking --no-first-run',
  WEBVIEW2_USER_DATA_FOLDER=str(out/'webview'))
 if case=='first_launch':
  user=out/'user'
  shared=user/'.codex'
  local=user/'AppData'/'Local'
  local.mkdir(parents=True)
  shared.mkdir(parents=True)
  env.pop('LOGICCUT_AUTH_HOME',None)
  env.update(USERPROFILE=str(user), HOME=str(user),LOCALAPPDATA=str(local),CODEX_HOME=str(shared),APPDATA=str(user/'AppData/Roaming'))
  for key in ('CODEX_ACCESS_TOKEN','OPENAI_API_KEY','CODEX_API_KEY','OPENAI_BASE_URL'):
   env.pop(key,None)
  original=auth/'auth.json'
  data=original.read_bytes()
  original.replace(shared/'auth.json')
  auth=local/'LogicCut Studio'/'Codex'
  assert not auth.exists()
  assert str(user)!=os.getenv('USERPROFILE') and str(local)!=os.getenv('LOCALAPPDATA')
  # Preflight upgrades only existing Studio copies, even if Codex is signed in.
  subprocess.run([str(exe),'--protect-studio-session'],env=env,cwd=exe.parent,check=True,timeout=60,creationflags=subprocess.CREATE_NO_WINDOW)
  assert not any(auth.glob('*.dpapi')) and not (auth/'auth.json').exists()
  assert (shared/'auth.json').read_bytes()==data
  # Launch the normal account path against this sealed disposable profile.
  # --verify-ui deliberately hides any available Codex profile. A nonempty
  # disposable Library also prevents discovery of neighboring installations.
  user_library=local/'LogicCut Studio'/'Library'
  user_library.mkdir(exist_ok=True)
  (user_library/'fixture.marker').write_bytes(b'isolated')
  assert env['LOGICCUT_MOCK_OBS']=='1' and user_library.is_relative_to(out)
  env.pop('LOGICCUT_ARTIFACT_DIR',None)
 flags=[] if case=='first_launch' else ['--verify-ui']
 startup=subprocess.STARTUPINFO()
 startup.dwFlags|=subprocess.STARTF_USESHOWWINDOW
 startup.wShowWindow=subprocess.SW_HIDE
 http=urllib.request.build_opener(urllib.request.ProxyHandler({}))
 child=subprocess.Popen([str(exe)]+flags+([] if fixture else ['--verify-compositor']),env=env,cwd=exe.parent,startupinfo=startup,creationflags=subprocess.CREATE_NO_WINDOW)
 try:
  deadline=time.monotonic()+110
  while time.monotonic()<deadline:
   assert child.poll() is None,child.returncode
   try:
    info=json.load(http.open(f'http://127.0.0.1:{port}/json/version',timeout=1))
    break
   except OSError:time.sleep(.25)
  else:raise RuntimeError('No WebView')
  with sync_playwright() as pw:
   browser=pw.chromium.connect_over_cdp(info['webSocketDebuggerUrl'])
   deadline=time.monotonic()+80
   pages=[]
   while time.monotonic()<deadline:
    pages=[p for c in browser.contexts for p in c.pages if 'tauri.localhost' in p.url]
    if pages:break
    browser.contexts[0].pages[0].wait_for_timeout(250) if browser.contexts[0].pages else time.sleep(.2)
   assert pages
   p=pages[0]
   p.set_default_timeout(7000)
   errors=[]
   p.on('pageerror',lambda exc:errors.append(str(exc)))
   try:
    for _ in range(60):
     if p.evaluate('!!window.studio?.state?.studio'):break
     p.wait_for_timeout(250)
    assert p.evaluate('!!window.studio?.state?.studio && studio.state.studio.obs_mode === "native"') == (not fixture)
    assert p.evaluate('typeof recallSlot==="function" && !!roomTools.properties && !!workspaceUI.add')
    dest=out/'evidence'
    dest.mkdir(exist_ok=True)
    for f in (ROOT/'studio-ui').iterdir():
     if f.suffix not in ['.js','.svg','.css']:continue
     source=f.read_text(encoding='utf-8-sig')
     embedded=p.evaluate('async file => (await fetch(file)).text()',f.name).replace('\r\n','\n')
     assert source==embedded,(f.name,len(source),len(embedded))
    print('Active assets match working tree',out,flush=True)
    def shot(name,delay=320,p=p):
     p.mouse.move(8,5);p.wait_for_timeout(delay)
     p.screenshot(path=dest/(name+'.png'))
     print(name,errors,flush=True)
    def wait(expr,p=p):
     for _ in range(135):
      if p.evaluate(expr):return
      p.wait_for_timeout(90)
     raise TimeoutError('Timed out '+expr,errors,p.evaluate('document.getElementById("toast").textContent'))
    def click(name,p=p):p.locator('#'+name).click()
    def key(k,p=p):p.keyboard.press(k)
    def focus():p.locator('#stage').focus()
    def room(name):p.evaluate('(r)=>studio.showRoom(r)',name)
    def named(text,p=p):return p.get_by_role('button',name=text,exact=True).first
    def visible(sel,p=p):return p.locator(sel).first.is_visible()
    def window(panel):
     for t in range(80):
      for c in browser.contexts:
       for x in c.pages:
        if 'panel='+panel in x.url:
         x.on('pageerror',lambda exc:errors.append(str(exc)))
         wait('!!window.studio?.state?.studio',x)
         x.wait_for_timeout(300)
         return x
      p.wait_for_timeout(150)
     raise Exception('No child window '+panel, [x.url for x in browser.contexts[0].pages])
    if case in ("switch","switch_gpu"):
     def run(script,*args):
      return p.evaluate('async arg=>{'+script+'}',args[0] if args else None)
     def fingerprint():
      return {str(f.relative_to(out)):hashlib.sha256(f.read_bytes()).hexdigest() for f in sorted((out/'productions').glob('*/*.lcs'))}
     def current(label):
      got=run("""return [projectDesk.title(),state.settings.lastProduction,JSON.stringify(editorDesk.serialize()),
                state.studio.scenes.map(s=>s.name),projectDesk.paused()]""")
      assert got[0]=='Project '+label and got[1]==ids[label] and 'Title '+label in got[2] and 'Scene '+label in got[3] and not got[4],(label,got)
      other='B' if label=='A' else 'A'
      assert 'Title '+other not in got[2] and 'Scene '+other not in got[3],(label,got)
     if reopen:
      _,ids,after=reopen
      wait("projectDesk.title()==='Project B'&&!projectDesk.loading()")
      assert after==fingerprint()
      current('B')
      assert run("return JSON.stringify(editorDesk.serialize()).includes('Only on B')")
      run("await projectDesk.open(arg)",ids['A'])
      current('A')
      assert not run("return JSON.stringify(editorDesk.serialize()).includes('Only on B')")
      assert after==fingerprint()
      shot('reopened')
      print('Reopened both projects after Quit with saving paused, verified all four hashes.')
     else:
      ids={}
      for label in ['A','B']:
       ids[label]=run("""await projectDesk.open(null,null,'Project '+arg);
                await tool('obs_create_scene',{name:'Scene '+arg});
                editorDesk.open();
                await editorDesk.action({op:'title',text:'Title '+arg});
                await projectDesk.checkpoint();
                return projectDesk.summary().id;""",label)
       current(label)
      run("await projectDesk.open(arg)",ids['A'])
      current('A')
      p.wait_for_timeout(1200)
      baseline=fingerprint()
      assert len(baseline)==4,baseline.keys()
      for where in ('refresh','editor','mixer','missing'):
       result=run("""const previous=fullRefresh,editor=editorDesk.restore,reset=mixer.reset;
           const fail=async()=>{throw Error('Injected '+arg.where+' failure')};
           if(arg.where==='refresh')fullRefresh=fail;
           if(arg.where==='editor')editorDesk.restore=fail;
           if(arg.where==='mixer')mixer.reset=fail;
           try{
             await projectDesk.open(arg.where==='missing'?crypto.randomUUID():arg.id);
             return false;
           }catch(e){
             const before=projectDesk.summary()?.id;
             projectDesk.touch();
             const stopped=[];
             for(const run of [()=>projectDesk.save(),()=>projectDesk.flush(),()=>projectDesk.checkpoint(),()=>projectDesk.save(true,true,'Crossed')]){
              try{await run();stopped.push(false)}catch{stopped.push(true)}
             }
             return [before,state.settings.lastProduction,projectDesk.paused(),...stopped];
           }finally{fullRefresh=previous;editorDesk.restore=editor;mixer.reset=reset}""",{'where':where,'id':ids['B']})
       assert result==[ids['A'],ids['A'],True,True,True,True,True],(where,result)
       assert visible('#projectRecovery')
       p.keyboard.press('Escape')
       p.keyboard.press('Control+s')
       p.wait_for_timeout(970)
       assert visible('#projectRecovery')
       assert baseline==fingerprint(),where
       if where=='refresh':shot('saving-paused')
       named('Reopen Project A').click()
       wait("!projectDesk.loading()&&!document.getElementById('projectRecovery')")
       current('A')
       assert baseline==fingerprint(),(where,'recovery changed files')
      run("await Promise.all([projectDesk.open(arg.b),projectDesk.open(arg.a)])",{'a':ids['A'],'b':ids['B']})
      current('B')
      run("editorDesk.open();await editorDesk.action({op:'title',text:'Only on B'});await projectDesk.flush();await projectDesk.open(arg);",ids['A'])
      current('A')
      assert not run("return JSON.stringify(editorDesk.serialize()).includes('Only on B')")
      run("await projectDesk.open(arg)",ids['B'])
      current('B')
      assert run("return JSON.stringify(editorDesk.serialize()).includes('Only on B')")
      after=fingerprint()
      assert len(after)==4 and [k for k in after if after[k]!=baseline[k]]==[str(Path('productions')/ids['B']/'working.lcs')], (baseline,after)
      print('Both movie timelines and scene collections verified after 4 failures, recovery, racing opens and editing B.',flush=True)
      shot('recovered')
      # Check the unavailable-monitor UI independently of the injected native fault test.
      assert run("""projectDesk.previewState(true);
         const b=document.getElementById('retryProgramPreview');if(!b)return false;
         b.click();return b.disabled;""")
      wait("!document.getElementById('retryProgramPreview')")
      current('B')
      # Force another failure after a good save. Quit directly from recovery.
      run("""state.settings.restoreProduction=true;await studioSafety.preferences();
            const refresh=fullRefresh;
            try{
              fullRefresh=async()=>{throw Error('Verify restart')};
              await projectDesk.open(arg);
            }catch(e){if(!projectDesk.paused())throw e}
            finally{fullRefresh=refresh}
            if(!projectDesk.paused())throw Error('A failed open should pause saving');""",ids['A'])
      assert visible('#projectRecovery') and fingerprint()==after
      resume=(out,ids,after)
 
    elif case=="late_edit":
     import wave
     files=[out/'recordings'/f'test-mark-{i}.wav' for i in range(14)]
     def open_clip(path):
      p.evaluate("""file=>{
       if(editorDesk.active())editorDesk.source();
       if(state.room!=='edit')showRoom('edit');
       setMediaField('logiccutFile',file);
      }""",str(path))
      wait("timeline.description()?.duration===4")
     def digest(id):
      return hashlib.sha256((out/'productions'/id/'working.lcs').read_bytes()).hexdigest()
     if not reopen:
      files[0].parent.mkdir(exist_ok=True)
      for f in files:
       assert not f.exists()
       with wave.open(str(f),'wb') as sample:
        sample.setnchannels(1);sample.setsampwidth(2);sample.setframerate(8000)
        sample.writeframes(bytes(64000))
      p.evaluate("projectDesk.open(null,null,'Clip A')")
      for index,path in enumerate(files):
       open_clip(path)
       p.evaluate("""async index=>{
        await timeline.action({op:'range',start:.25,end:3});
        await timeline.action({op:'marker',time:1.5,name:'Take '+index});
        await timeline.action({op:'seek',time:1.25});
       }""",index)
      wait("!document.getElementById('clipPlayer').seeking")
      open_clip(files[0])
      assert p.evaluate("timeline.description().markers[0].name==='Take 0'&&timeline.serialize().items.length===14")
      wait("Math.abs(timeline.description().time-1.25)<.002")
      click('markerList')
      p.locator('#modalBody .marker-edit input').first.fill('Discard me')
      p.evaluate('closeModal()')
      p.evaluate("projectDesk.checkpoint()")
      first=p.evaluate('projectDesk.summary().id')
      first_hash=digest(first)
      # Route a pending edit through the same delay as a media drop.
      p.evaluate("""()=>{
       const drain=editorDesk.drain;
       editorDesk.drain=async()=>{
        editorDesk.drain=drain;
        await drain();
        await new Promise(done=>setTimeout(done,80));
        await timeline.action({op:'marker',name:'Copy only',time:2.25});
       };
       projectDesk.namePrompt('copy');
      }""")
      p.locator('#modalBody input').fill('Clip B')
      p.locator('#modalBody').get_by_role('button',name='Save a copy',exact=True).click()
      wait("projectDesk.title()==='Clip B'&&!projectDesk.dirty()")
      second=p.evaluate('projectDesk.summary().id')
      assert first!=second and digest(first)==first_hash
      assert p.evaluate("timeline.description().markers[1].name==='Copy only'")
      p.evaluate("id=>projectDesk.open(id)",first)
      open_clip(files[0])
      assert p.evaluate("timeline.description().markers.map(m=>m.name).join(',')==='Take 0'")
      p.evaluate("id=>projectDesk.open(id)",second)
      open_clip(files[0])
      assert p.evaluate("timeline.description().markers.map(m=>m.name).join(',')==='Take 0,Copy only'")
      shot('clip-copy')
      # Simulate an already-accepted edit finishing while preferences save.
      p.evaluate("""()=>{
       const preferences=studioSafety.preferences;
       studioSafety.preferences=async()=>{
        await preferences(); await new Promise(done=>setTimeout(done,80));
        await timeline.action({op:'marker',name:'During quit',time:2.75});
       };
      }""")
      resume=(out,first,second,first_hash)
     else:
      _,first,second,first_hash=reopen
      wait("projectDesk.title()==='Clip B'&&!projectDesk.loading()")
      assert p.evaluate('projectDesk.summary().id')==second
      assert p.evaluate('!state.clipPath&&timeline.serialize().items.length===14')
      open_clip(files[0])
      assert p.evaluate("timeline.description().markers.map(m=>m.name).join(',')==='Take 0,Copy only,During quit'")
      wait("Math.abs(timeline.description().time-1.25)<.002")
      assert digest(first)==first_hash
      shot('clip-restart')
      print('Verified 14 clips, cache eviction, playhead, marker cancellation, late Save a copy and late Quit edits after a full restart.')
    elif case=="other_window":
     # The same source and scene IDs exist in both projects. An edit made in a
     # detached window must only ever reach the project it was opened from.
     def color(target=p):
      return target.evaluate("async()=>{const b=await api('bootstrap');return b.studio.scenes.flatMap(s=>s.items).find(i=>i.source.name==='Shared color').source.settings.color}")
     def scenes():
      return p.evaluate("async()=>(await api('bootstrap')).studio.scenes.map(s=>s.name)")
     def detach():
      p.evaluate("()=>{const g=state.studio.scenes.find(s=>s.items.some(i=>i.source.name==='Shared color'));return panels.detach('source',{scene:g.id,id:g.items.find(i=>i.source.name==='Shared color').source.id})}")
      c=window('source');wait("!!document.querySelector('[aria-label=\"Layer hex color\"]')",c);return c
     def closed():wait("!panels.has('source')")
     if reopen:
      _,first,second=reopen
      wait("projectDesk.title()==='Window B'&&!projectDesk.loading()")
      assert color()==0xff0000cc,(hex(color()))
      # Edits accepted before the pause are saved. Refused ones never appear.
      late=p.evaluate("JSON.parse(localStorage.lateEdits)")
      assert late['refused']>0 and sorted(n for n in scenes() if n.startswith('Late'))==sorted(late['accepted']),(late,scenes())
      p.evaluate("id=>projectDesk.open(id)",first)
      assert color()==0xff0000aa and not [n for n in scenes() if n.startswith('Late')]
      print('An edit pending in another window was saved before Quit. Every accepted edit was kept and later ones were refused.')
     else:
      p.evaluate("""async()=>{
       await projectDesk.open(null,null,'Window A');
       await api('tool',{tool:'obs_add_source',arguments:{scene_id:state.studio.scenes[0].id,name:'Shared color',kind:'color',settings:{color:0xff111111}}});
       await fullRefresh();await projectDesk.checkpoint();
      }""")
      first=p.evaluate('projectDesk.summary().id')
      p.evaluate("projectDesk.namePrompt('copy')")
      p.locator('#modalBody input').fill('Window B')
      p.locator('#modalBody').get_by_role('button',name='Save a copy',exact=True).click()
      wait("projectDesk.title()==='Window B'&&!projectDesk.dirty()&&!projectDesk.switching()")
      second=p.evaluate('projectDesk.summary().id')
      ids="()=>JSON.stringify(state.studio.scenes.map(s=>[s.id,s.items.map(i=>i.source.id)]))"
      p.evaluate("id=>projectDesk.open(id)",second)
      identity=p.evaluate(ids)
      p.evaluate("id=>projectDesk.open(id)",first)
      assert p.evaluate(ids)==identity,('This check needs repeated IDs',identity,p.evaluate(ids))
      # An action still waiting for a device belongs to the project it began in.
      items="()=>state.studio.scenes[0].items.map(i=>i.source.name)"
      p.evaluate("""()=>{window.realRefresh=deviceDesk.refresh;const gate=new Promise(r=>window.release=r);
       deviceDesk.refresh=async()=>{await gate;return {connected_cameras:[],display_monitors:[{id:'test',name:'Test display'}],microphones:[]}};
       window.late=null;sourceLibrary.newItem({id:'display_capture',name:'Display'},state.studio.scenes[0]).then(()=>late='done',e=>late=e.message)}""")
      p.evaluate("id=>projectDesk.open(id)",second)
      had=p.evaluate(items);p.evaluate("()=>release()");wait("late!==null");p.wait_for_timeout(700)
      assert p.evaluate(items)==had and 'project changed' in p.evaluate("late"),(p.evaluate("late"),p.evaluate(items))
      p.evaluate("()=>{deviceDesk.refresh=realRefresh;closeModal()}")
      p.evaluate("id=>projectDesk.open(id)",first)
      # The last edit of a window that closes at once is still saved.
      disk=out/'productions'/first/'working.lcs'
      p.evaluate("projectDesk.checkpoint()");p.evaluate("panels.detach('outputs')")
      c=window('outputs');wait("projectDesk.windowTicket()!==null",c);saved=disk.read_bytes()
      c.evaluate("""()=>{native('studio_phase6',{op:'tool',args:{tool:'obs_create_scene',arguments:{name:'Parting edit'}},project:projectDesk.windowTicket()});
       native('studio_panel',{panel:'outputs',action:'close'})}""")
      wait("!panels.has('outputs')")
      for _ in range(80):
       if disk.read_bytes()!=saved:break
       p.wait_for_timeout(100)
      else:raise AssertionError('An edit accepted from a closing window was never saved')
      # What reached the disk, not only this session.
      assert 'Parting edit' in scenes()
      p.evaluate("id=>projectDesk.open(id)",second);p.evaluate("id=>projectDesk.open(id)",first)
      assert 'Parting edit' in scenes(),scenes()
      # Tools that change a filter are saved. Reads are not edits.
      assert p.evaluate("['obs_update_filter','obs_get_scene'].map(tool=>projectDesk.changesProject('tool',{tool}))")==[True,False]
      old=p.evaluate('projectDesk.windowTicket()')
      c=detach()
      # Still inside its typing delay when the project changes.
      c.get_by_label('Layer hex color',exact=True).fill('#AA0000')
      p.evaluate("id=>projectDesk.open(id)",second)
      closed()
      assert color()==0xff111111,hex(color())
      late=lambda t:t.evaluate("""async arg=>{
       const out=[];
       for(const [op,args] of [['tool',{tool:'obs_create_scene',arguments:{name:'Late edit'}}],
        ['tool',{tool:'obs_update_source_settings',arguments:{scene:arg.scene,source:arg.source,settings_patch:{color:1},refresh_browser:false}}]]){
        try{await native('studio_phase6',{op,args,project:arg.old});out.push('accepted')}catch(e){out.push(String(e))}
       }
       return out;
      }""",{'old':old,'scene':json.loads(identity)[0][0],'source':json.loads(identity)[0][1][0]})
      refused=late(p)
      assert all('project changed' in x for x in refused),refused
      p.evaluate("panels.detach('outputs')")
      c=window('outputs')
      wait("projectDesk.windowTicket()!==null",c)
      refused=late(c)
      assert all('project changed' in x for x in refused),refused
      assert color()==0xff111111 and 'Late edit' not in scenes()
      # Stopping an output must not depend on which project is open.
      stop=c.evaluate("async old=>{try{await native('studio_phase6',{op:'tool',args:{tool:'obs_stop_replay_buffer',arguments:{}},project:old});return ''}catch(e){return String(e)}}",old)
      assert 'project' not in stop.lower(),stop
      # A window that never finishes keeps the current project open.
      c.evaluate("()=>{window.realDrain=roomTools.drain;roomTools.drain=()=>new Promise(()=>{})}")
      # Quit must not claim that the project is saved while that edit is open.
      p.evaluate("projectDesk.checkpoint()");p.evaluate("projectDesk.close()")
      p.locator('#closeFailed').wait_for();text=p.locator('#closeFailed').inner_text();shot('close-unfinished')
      assert 'may not be saved' in text and 'is saved' not in text and 'Quit anyway' not in text,text
      assert 'Quit without saving' in text and 'Save a copy elsewhere' in text,text
      p.locator('#closeFailed').get_by_role('button',name='Keep working',exact=True).click()
      p.locator('#closeFailed').wait_for(state='detached');wait("!document.body.inert",c)
      # A copy made now also says so when this window has changes of its own.
      p.evaluate("()=>{projectDesk.touch();return projectDesk.close()}");p.locator('#closeFailed').wait_for()
      p.route('**/studio_save_project_copy*',lambda route:route.fulfill(status=200,headers={'Tauri-Response':'ok','Content-Type':'application/json','Access-Control-Allow-Origin':'*','Access-Control-Expose-Headers':'*'},body='"E:/Show.lcs"'))
      p.locator('#closeFailed').get_by_role('button',name='Save a copy elsewhere',exact=True).click()
      wait("document.getElementById('closeHeading').textContent==='A copy is saved'")
      assert 'doesn’t include the unfinished change' in p.locator('#closeFailed').inner_text()
      p.unroute('**/studio_save_project_copy*');key('Escape')
      p.locator('#closeFailed').wait_for(state='detached');wait("!document.body.inert",c)
      message=p.evaluate("async id=>{try{await projectDesk.open(id);return ''}catch(e){return e.message}}",first)
      assert 'outputs window is still saving' in message,message
      assert p.evaluate("projectDesk.title()")=='Window B' and not p.evaluate("projectDesk.switching()")
      wait("!document.body.inert",c)
      c.evaluate("()=>{roomTools.drain=realDrain}")
      # A window kept open across a change follows the new project.
      p.evaluate("id=>projectDesk.open(id)",first)
      # It reloads to do that, so a check can land between the two pages.
      current=p.evaluate('projectDesk.windowTicket()')
      for _ in range(80):
       try:
        if c.evaluate("typeof projectDesk!=='undefined'&&projectDesk.windowTicket()")==current:break
       except Exception:pass
       p.wait_for_timeout(100)
      else:raise AssertionError('The other window kept the previous project')
      assert color()==0xff0000aa,'The pending edit belongs to Window A'
      p.evaluate("id=>projectDesk.open(id)",second)
      p.evaluate("native('studio_panel',{panel:'outputs',action:'close'})")
      wait("!panels.has('outputs')")
      p.evaluate("()=>{state.settings.restoreProduction=true}")
      c=detach();shot('window',p=c)
      c.evaluate("""()=>{const log={accepted:[],refused:0};let n=0;setInterval(async()=>{
       if(!document.body.inert)return;
       const name='Late '+(++n);
       try{await native('studio_phase6',{op:'tool',args:{tool:'obs_create_scene',arguments:{name}},project:projectDesk.windowTicket()});log.accepted.push(name)}
       catch{log.refused++}
       localStorage.lateEdits=JSON.stringify(log);},4)}""")
      c.get_by_label('Layer hex color',exact=True).fill('#CC0000')
      resume=(out,first,second)
    elif case=="unsaved":
     p.evaluate("""()=>{
      window.realApi=api;window.fail=false;
      api=async function(op,args,owner){
       if(window.fail&&(['grade','retry_edit'].includes(op)||op==='tool'&&args.tool==='obs_update_source_settings'))throw Error('The device is busy.');
       return realApi(op,args,owner);
      };
     }""")
     def failing(on,t=p):t.evaluate("on=>{window.fail=on}",on)
     def stored(name):
      return p.evaluate("async name=>(await api('bootstrap')).studio.scenes.flatMap(s=>s.items).find(i=>i.source.name===name).source",name)
     def blocked(run):
      # Switch, Save a copy and Quit all stop and show the change.
      assert not visible('#modalBackdrop')
      p.evaluate(run)
      wait("!!document.querySelector('.unsaved-row')&&!document.getElementById('modalBackdrop').hidden&&!projectDesk.switching()&&!document.body.inert")
      assert p.evaluate("projectDesk.title()")=='Unsaved A' and child.poll() is None
     def copies():return len(p.evaluate("native('studio_production',{action:'list',args:{}})")['projects'])
     everything=["()=>void projectDesk.open(window.other)","()=>void projectDesk.close()"]
     p.evaluate("""async()=>{
      await projectDesk.open(null,null,'Unsaved B');await projectDesk.checkpoint();window.other=projectDesk.summary().id;
      await projectDesk.open(null,null,'Unsaved A');
      const add=(name,kind,settings)=>api('tool',{tool:'obs_add_source',arguments:{scene_id:state.studio.scenes[0].id,name,kind,settings}});
      await add('Backdrop','color',{color:0xff111111});
      await api('tool',{tool:'obs_create_scene',arguments:{name:'Second'}});await fullRefresh();
      const source=state.studio.scenes[0].items[0].source;
      await api('source_link',{scene:state.studio.scenes.find(s=>s.name==='Second').id,source_id:source.id});
      await fullRefresh();await projectDesk.checkpoint();
     }""")
     total=copies()
     # Source
     edit_source="()=>{const g=state.studio.scenes[0];roomTools.properties(g.items.find(i=>i.source.name==='Backdrop').source,g)}"
     hexbox=p.get_by_label('Layer hex color',exact=True)
     panel=p.locator('#utility')
     failing(True)
     p.evaluate(edit_source)
     hexbox.fill('#3366CC')
     wait("document.querySelector('#utility .control-footer').textContent.includes('Not saved')")
     assert hexbox.input_value()=='#3366CC' and panel.get_by_role('button',name='Retry saving this change').is_visible()
     assert not visible('#unsavedEdits') and stored('Backdrop')['settings']['color']==0xff111111
     shot('source')
     p.evaluate("panels.hide()")
     assert visible('#unsavedEdits') and p.locator('#unsavedEdits').inner_text().strip()=='1 change not saved'
     shot('status')
     for run in everything:
      blocked(run)
      p.evaluate('closeModal()')
     p.evaluate("projectDesk.namePrompt('copy')")
     p.locator('#modalBody input').fill('Must not exist')
     p.locator('#modalBody').get_by_role('button',name='Save a copy',exact=True).click()
     wait("!!document.querySelector('.unsaved-row')&&!projectDesk.switching()")
     assert copies()==total
     assert '#3366CC' in p.locator('.unsaved-row').inner_text()
     shot('review')
     p.locator('.unsaved-row').get_by_role('button',name='Retry saving this change').click()
     wait("document.querySelector('.unsaved-row small').textContent.includes('busy')&&!document.querySelector('.unsaved-row button').disabled")
     p.evaluate('closeModal()')
     # Reopening the source shows the same unsaved value.
     p.evaluate(edit_source)
     assert hexbox.input_value()=='#3366CC'
     failing(False)
     panel.get_by_role('button',name='Retry saving this change').click()
     wait("document.querySelector('#utility .control-footer').textContent.includes('Saved')")
     assert stored('Backdrop')['settings']['color']==0xffcc6633 and not visible('#unsavedEdits')
     # A later change through another scene wins over the old retry.
     failing(True)
     hexbox.fill('#00FF00')
     wait("document.querySelector('#utility .control-footer').textContent.includes('Not saved')")
     failing(False)
     p.evaluate("""async()=>{const g=state.studio.scenes.find(s=>s.name==='Second');
      await realApi('tool',{tool:'obs_update_source_settings',arguments:{scene:g.id,source:g.items[0].source.id,settings_patch:{color:0xff777777},refresh_browser:false}});}""")
     panel.get_by_role('button',name='Retry saving this change').click()
     wait("document.querySelector('#utility .control-footer').textContent.includes('changed after this edit')")
     assert stored('Backdrop')['settings']['color']==0xff777777
     assert not panel.get_by_role('button',name='Retry saving this change').is_visible()
     shot('newer')
     # Undo and typing again are held to the same rule until it is discarded.
     panel.get_by_role('button',name='Undo source change').click()
     p.wait_for_timeout(500)
     hexbox.fill('#0000FF')
     p.wait_for_timeout(500)
     wait("document.querySelector('#utility .control-footer').textContent.includes('changed after this edit')")
     assert stored('Backdrop')['settings']['color']==0xff777777,hex(stored('Backdrop')['settings']['color'])
     panel.get_by_role('button',name='Discard this change').click()
     wait("document.querySelector('[aria-label=\"Layer hex color\"]').value==='#777777'")
     assert stored('Backdrop')['settings']['color']==0xff777777
     # Color
     room('color')
     p.evaluate("()=>{panels.hide();grading.target(liveSources().find(s=>s.name==='Backdrop'))}")
     slide="v=>{const el=document.querySelector('[data-grade=contrast]');el.value=v;el.dispatchEvent(new Event('input'))}"
     failing(True)
     p.evaluate(slide,.4)
     wait("document.getElementById('gradeStatus').textContent.includes('Not saved')")
     assert p.evaluate("document.querySelector('[data-grade=contrast]').value")=='0.4' and not stored('Backdrop')['filters']
     shot('color')
     for run in everything:
      blocked(run)
      p.evaluate('closeModal()')
     controls=p.locator('.grade-controls')
     failing(False)
     controls.get_by_role('button',name='Retry saving this change').click()
     wait("document.getElementById('gradeStatus').textContent.includes('sample preview')&&grading.getInitial(unsavedEdits.source(liveSources().find(s=>s.name==='Backdrop').id)).contrast===.4")
     failing(True)
     p.evaluate(slide,.7)
     wait("document.getElementById('gradeStatus').textContent.includes('Not saved')")
     controls.get_by_role('button',name='Discard this change').click()
     wait("document.querySelector('[data-grade=contrast]').value==='0.4'")
     failing(False)
     assert next(f for f in stored('Backdrop')['filters'] if f['name']=='Studio primaries')['settings']['contrast']==.4
     # Graphic
     room('design')
     p.evaluate("webGraphics.add('lower',state.studio.scenes[0],{title:'First'})")
     graphic="()=>state.studio.scenes[0].items.find(i=>webGraphics.is(i.source)).source"
     name=p.evaluate(graphic)['name']
     failing(True)
     title=panel.get_by_label('Title',exact=True)
     title.fill('Second title')
     wait("document.querySelector('#utility .control-footer').textContent.includes('Not saved')")
     shot('graphic')
     p.evaluate("panels.hide()")
     for run in everything:
      blocked(run)
      assert 'Second title' in p.locator('.unsaved-row').inner_text()
      p.evaluate('closeModal()')
     p.evaluate("()=>webGraphics.edit(("+graphic+")(),state.studio.scenes[0])")
     assert title.input_value()=='Second title'
     failing(False)
     p.evaluate("""async source=>api('tool',{tool:'obs_update_source_settings',arguments:{scene:state.studio.scenes[0].id,source,settings_patch:{subtitle:'Later'},refresh_browser:false}})""",p.evaluate(graphic)['id'])
     panel.get_by_role('button',name='Retry saving this change').click()
     wait("document.querySelector('#utility .control-footer').textContent.includes('Saved')")
     got=stored(name)['settings']
     assert got['title']=='Second title' and got['subtitle']=='Later',got
     p.evaluate("panels.hide()")
     failing(True)
     p.evaluate("()=>webGraphics.saveTitle(("+graphic+")(),state.studio.scenes[0],'On canvas').catch(()=>{})")
     assert visible('#unsavedEdits')
     click('unsavedEdits')
     p.locator('.unsaved-row').get_by_role('button',name='Discard this change').click()
     wait("!document.querySelector('.unsaved-row')&&!document.getElementById('unsavedEdits')")
     assert stored(name)['settings']['title']=='Second title'
     failing(False)
     # A detached window, closed with a failed change and then mid-typing.
     def detach():
      p.evaluate("()=>{const g=state.studio.scenes[0];return panels.detach('source',{scene:g.id,id:g.items.find(i=>i.source.name==='Backdrop').source.id})}")
      c=window('source');wait("!!document.querySelector('[aria-label=\"Layer hex color\"]')",c);return c
     def leave():
      p.evaluate("native('studio_panel',{panel:'source',action:'close'})");wait("!panels.has('source')")
     c=detach()
     c.evaluate("()=>{const send=api;api=async function(op,args,owner){if(op!=='bootstrap'&&op!=='preview')throw Error('The device is busy.');return send(op,args,owner)}}")
     c.get_by_label('Layer hex color',exact=True).fill('#112233')
     wait("document.querySelector('#utility .control-footer').textContent.includes('Not saved')",c)
     shot('other-window',p=c)
     blocked(everything[0]);p.evaluate('closeModal()')
     wait("!document.body.inert",c)
     assert c.get_by_label('Layer hex color',exact=True).input_value()=='#112233'
     leave()
     assert visible('#unsavedEdits')
     blocked(everything[1])
     p.locator('.unsaved-row').get_by_role('button',name='Retry saving this change').click()
     wait("!document.querySelector('.unsaved-row')&&!document.getElementById('unsavedEdits')")
     assert stored('Backdrop')['settings']['color']==0xff332211
     # Opened again, the window shows the failed value. Saving another field
     # keeps it until it is retried or discarded.
     c=detach()
     c.evaluate("()=>{const send=api;api=async function(op,args,owner){if(op!=='bootstrap'&&op!=='preview')throw Error('The device is busy.');return send(op,args,owner)}}")
     c.get_by_label('Layer hex color',exact=True).fill('#AA2244')
     wait("document.querySelector('#utility .control-footer').textContent.includes('Not saved')",c)
     leave();assert visible('#unsavedEdits')
     c=detach()
     wait("document.querySelector('[aria-label=\"Layer hex color\"]').value==='#AA2244'&&document.querySelector('#utility .control-footer').textContent.includes('Not saved')",c)
     shot('reopened',p=c)
     tall=c.get_by_label('Height',exact=True).first;tall.fill('900');tall.press('Tab')
     p.wait_for_timeout(1500)
     kept=c.locator('#utility .control-footer').inner_text()
     got=stored('Backdrop')['settings']
     assert got['color']==0xff4422aa or 'Not saved' in kept and visible('#unsavedEdits'),(got,kept)
     if got['color']!=0xff4422aa:
      c.locator('#utility').get_by_role('button',name='Retry saving this change').click()
      wait("document.querySelector('#utility .control-footer').textContent.includes('Saved')",c)
     got=stored('Backdrop')['settings']
     assert got['color']==0xff4422aa and got['height']==900,got
     wait("!document.getElementById('unsavedEdits')");leave()
     c=detach()
     c.evaluate("()=>{const box=document.querySelector('[aria-label=\"Layer hex color\"]');box.value='#445566';box.oninput();native('studio_panel',{panel:'source',action:'close'})}")
     wait("!panels.has('source')")
     p.wait_for_timeout(700)
     assert stored('Backdrop')['settings']['color']==0xff665544,hex(stored('Backdrop')['settings']['color'])
     assert not visible('#unsavedEdits')
     # Color open while the project changes: the next edit belongs to the new one.
     p.evaluate("""async()=>{await projectDesk.checkpoint();window.first=projectDesk.summary().id;}""")
     room('color')
     p.evaluate("()=>{panels.hide();grading.target(liveSources().find(s=>s.name==='Backdrop'))}")
     p.evaluate("projectDesk.open(window.other)");p.evaluate("projectDesk.open(window.first)")
     room('color')
     grade="()=>grading.getInitial(unsavedEdits.source(liveSources().find(s=>s.name==='Backdrop').id)).contrast"
     p.evaluate("()=>grading.target(liveSources().find(s=>s.name==='Backdrop'))")
     p.evaluate(slide,.2)
     wait("("+grade+")()===.2")
     assert not visible('#unsavedEdits') and 'Not saved' not in p.locator('#gradeStatus').inner_text()
     # The same in a detached Color window, then one that fails and is closed.
     p.evaluate("panels.detach('color')")
     c=window('color')
     wait("projectDesk.windowTicket()!==null&&!document.querySelector('[data-grade=contrast]').disabled",c)
     c.evaluate("()=>grading.target(liveSources().find(s=>s.name==='Backdrop'))")
     c.evaluate(slide,.3)
     for _ in range(60):
      if next(f for f in stored('Backdrop')['filters'] if f['name']=='Studio primaries')['settings']['contrast']==.3:break
      p.wait_for_timeout(100)
     else:raise AssertionError(('Detached color was not stored',c.locator('#gradeStatus').inner_text()))
     c.evaluate("()=>{const send=api;api=async function(op,args,owner){if(['grade','retry_edit'].includes(op))throw Error('The device is busy.');return send(op,args,owner)}}")
     c.evaluate(slide,.6)
     wait("document.getElementById('gradeStatus').textContent.includes('Not saved')",c)
     p.evaluate("native('studio_panel',{panel:'color',action:'close'})");wait("!panels.has('color')")
     wait("!!document.getElementById('unsavedEdits')||document.getElementById('gradeStatus').textContent.includes('Not saved')")
     blocked(everything[0])
     assert 'Contrast: 0.6' in p.locator('.unsaved-row').inner_text(),p.locator('.unsaved-row').inner_text()
     p.locator('.unsaved-row').get_by_role('button',name='Retry saving this change').click()
     wait("!document.querySelector('.unsaved-row')&&("+grade+")()===.6")
     p.evaluate("projectDesk.open(window.other)")
     assert p.evaluate("projectDesk.title()")=='Unsaved B'
     p.evaluate("()=>{api=realApi}")
     print('Failed source, color and graphic changes stayed visible through switch, copy, window close and Quit.')
    elif case=="live_keys":
     faults=[]
     def check(ok,message):
      if not ok:faults.append(message);print('FAULT',message,flush=True)
     air=lambda:p.evaluate("async()=>(await realApi('bootstrap')).studio.active_scene")
     p.evaluate("""async()=>{
      window.realApi=api;await projectDesk.open(null,null,'Live keys');
      await tool('obs_create_scene',{name:'Second'});await tool('obs_create_scene',{name:'Third'});await fullRefresh();
      window.sent=[];api=async(op,args,owner)=>{
       const name=op==='tool'?args.tool:op;
       if(!/^(preview|bootstrap|destinations|recordings|logiccut_jobs|design_view|device_inventory|subscription|output_stats|settings)$|list|status|get_/.test(name))sent.push(name);
       return realApi(op,args,owner);};
      // Space must press the focused control. Swallow the press here so that
      // every control can be tried without starting its own action.
      window.presses=[];window.swallow=false;
      window.addEventListener('click',e=>{if(!swallow)return;presses.push(e.target);e.preventDefault();e.stopImmediatePropagation();},true);
      window.addEventListener('toggle',e=>{if(swallow)presses.push(e.target);},true);
     }""")
     room('live')
     p.evaluate("async()=>{if(!state.studio.studio.transitions.studio_mode)await toggleStudio();await fullRefresh();const program=current().name;await director.go(state.studio.scenes.find(s=>s.name!==program).name,{action:'cue'});await fullRefresh();}")
     program=air()
     assert p.evaluate("state.studio.studio.transitions.preview")!=program
     p.wait_for_timeout(500)
     shot('live')
     controls="""()=>{const all=[...document.querySelectorAll('button,summary,a[href],[role=button],[role=option],[role=tab],[role=menuitem],[role=switch],input[type=checkbox],input[type=radio]')];
      window.targets=all.filter(n=>n.isConnected&&!n.disabled&&n.tabIndex>=0&&n.checkVisibility({visibilityProperty:true})&&n.getClientRects().length&&!n.closest('[inert]'));
      return targets.map(n=>(n.getAttribute('aria-label')||n.id||n.textContent||n.className||n.tagName).trim().slice(0,60));}"""
     for name in ['live','design','inputs','color','audio','deliver','edit']:
      room(name);p.wait_for_timeout(450)
      labels=p.evaluate(controls)
      p.evaluate("()=>{swallow=true}")
      tried=0
      for index,label in enumerate(labels):
       if not p.evaluate("i=>{const n=targets[i];if(!n?.isConnected)return false;presses=[];sent=[];n.focus();return document.activeElement===n}",index):continue
       tried+=1
       key('Space')
       p.wait_for_timeout(12)
       result=p.evaluate("i=>({pressed:presses.length&&presses.every(n=>targets[i].contains(n)||n.contains(targets[i]))?presses.length:0,sent})",index)
       check(result['pressed']==1 and not result['sent'],f'Space in {name} on "{label}": {result}')
      p.evaluate("()=>{swallow=false}")
      assert tried>4,(name,tried)
      check(air()==program,'Space changed the program scene in '+name)
      print(name,'controls tried:',tried,flush=True)
     # The shortcut still works when no control has focus.
     room('live')
     p.evaluate("async()=>{await fullRefresh();const program=current().name;await director.go(state.studio.scenes.find(s=>s.name!==program).name,{action:'cue'});await fullRefresh();}")
     program=air();focus();key('Space')
     p.wait_for_timeout(900)
     check(air()!=program,'Space no longer takes the preview when the stage has focus')
     # Cue with the mouse, then take with Space. This is the basic live move.
     cued="state.studio.studio.transitions.preview"
     def take(label,press):
      p.evaluate("async()=>{await fullRefresh();const program=current().name;await director.go(state.studio.scenes.find(s=>s.name!==program).name,{action:'cue'});await fullRefresh();}")
      press();p.wait_for_timeout(1300);p.evaluate("closeModal()")
      was=air();want=p.evaluate(cued)
      if want==was:
       p.evaluate("async()=>{const program=current().name;await director.go(state.studio.scenes.find(s=>s.name!==program).name,{action:'cue'});await fullRefresh();}")
       want=p.evaluate(cued)
      key('Space');p.wait_for_timeout(1300)
      check(air()==want,f'After a click on {label}, Space left {air()} on air instead of {want}')
     for name in ['Third','Second']:
      take(name,lambda:p.locator('.cue-switch').filter(has_text=name).first.click())
     for button in ['nextShot','backShot','cutButton','fadeButton']:take(button,lambda:click(button))
     # Space would take the break off again, so only the focus is checked.
     click('solo-break');p.wait_for_timeout(700)
     check(p.evaluate("document.activeElement?.id!=='solo-break'"),'Focus stayed on Break after a mouse press')
     if p.evaluate("streamer.breakActive()"):
      # Studio ignores Return while the break is still starting.
      back=p.get_by_role('button',name='Return to show',exact=True)
      for _ in range(40):
       p.evaluate("streamer.resume()")
       if back.count():break
       p.wait_for_timeout(250)
      back.click();wait("!streamer.breakActive()")
     p.evaluate("fullRefresh()")
     # Everything else that can hold focus keeps Space away from the program.
     for name in ['live','design','inputs','color','audio','deliver','edit']:
      room(name);p.wait_for_timeout(400)
      p.evaluate("async()=>{const program=current().name;await director.go(state.studio.scenes.find(s=>s.name!==program).name,{action:'cue'});await fullRefresh();}")
      for label in p.evaluate("()=>{window.others=[...document.querySelectorAll('[tabindex]')].filter(n=>n.tabIndex>=0&&n.id!=='stage'&&!n.matches('button,input,select,textarea,a')&&n.checkVisibility({visibilityProperty:true})&&!n.closest('[inert]'));return others.map(n=>n.getAttribute('aria-label')||n.id||n.className)}"):
       index=p.evaluate("()=>{window.at=(window.at??-1)+1;const n=others[at];n?.focus();return at}")
       was=air();key('Space');p.wait_for_timeout(500)
       check(air()==was,f'Space on "{label}" in {name} changed the program')
      p.evaluate("()=>{delete window.at}")
     room('live')
     # One press on Record is one change, however it is made.
     toggles=lambda:p.evaluate("sent.filter(x=>/^obs_(start|stop)_recording$/.test(x))")
     p.evaluate("()=>{sent=[]}");p.locator('#recordQuick').focus()
     p.evaluate("()=>{const b=$('recordQuick');b.dataset.held=1}")
     p.keyboard.down('Enter')
     for _ in range(20):p.keyboard.down('Enter');p.wait_for_timeout(40)
     p.keyboard.up('Enter');p.wait_for_timeout(600)
     check(toggles()==['obs_start_recording'],'Holding Enter on Record sent '+str(toggles()))
     p.evaluate("toggleRecord()");p.wait_for_timeout(700);p.evaluate("()=>{sent=[]}")
     box=p.locator('#recordQuick').bounding_box();x,y=box['x']+box['width']/2,box['y']+box['height']/2
     p.mouse.click(x,y);p.wait_for_timeout(180);p.mouse.click(x,y,click_count=2);p.wait_for_timeout(700)
     check(toggles()==['obs_start_recording'],'A double-click on Record sent '+str(toggles()))
     p.evaluate("toggleRecord()");p.wait_for_timeout(700);p.evaluate("()=>{sent=[]}")
     key('Control+Shift+r');p.wait_for_timeout(180);key('Control+Shift+r');p.wait_for_timeout(700)
     check(toggles()==['obs_start_recording'],'Pressing the Record shortcut twice sent '+str(toggles()))
     p.evaluate("toggleRecord()");p.wait_for_timeout(700)
     # The monitor bar is black in every theme.
     faint=p.evaluate("""()=>{const root=document.documentElement,was=[root.dataset.theme,root.dataset.accent],bad=[];
      const paint=document.createElement('canvas').getContext('2d',{willReadFrequently:true});
      const light=color=>{paint.fillStyle='#111';paint.fillRect(0,0,1,1);paint.fillStyle=color;paint.fillRect(0,0,1,1);
       return [...paint.getImageData(0,0,1,1).data].slice(0,3).map(v=>(v/=255)<=.03928?v/12.92:((v+.055)/1.055)**2.4).reduce((s,v,i)=>s+v*[.2126,.7152,.0722][i],0)};
      for(const theme of ['light','dark','obsidian'])for(const accent of [was[1]||'','cobalt','emerald','steel']){root.dataset.theme=theme;root.dataset.accent=accent;
       for(const n of document.querySelectorAll('#liveMonitor .stage-label')){if(!n.checkVisibility())continue;
        const s=getComputedStyle(n);n.style.transition='none';const ratio=(light(getComputedStyle(n).color)+.05)/(light('#111')+.05);n.style.transition='';
        window.labels=(window.labels||0)+1;if(ratio<4.5)bad.push([theme,accent,n.textContent.trim(),ratio.toFixed(2)]);}}
      if(was[0])root.dataset.theme=was[0];else delete root.dataset.theme;if(was[1])root.dataset.accent=was[1];else delete root.dataset.accent;return bad}""")
     check(p.evaluate("window.labels>=12") and not faint,'Monitor labels are too faint: '+str(faint))
     # A mouse press leaves Space free. A keyboard press keeps its place.
     for button in ['recordQuick','goLive']:
      p.locator('#'+button).click();p.wait_for_timeout(700)
      p.evaluate("closeModal()")
      check(p.evaluate("id=>document.activeElement?.id!==id",button),'Focus stayed on '+button+' after a mouse press')
      room('live')
     check(p.evaluate("!!state.studio.recording?.active"),'Record did not start')
     program=air();key('Space');p.wait_for_timeout(700)
     check(p.evaluate("async()=>!!(await realApi('bootstrap')).studio.recording?.active"),'Space after a mouse press stopped the recording')
     p.locator('#recordQuick').focus();key('Space')
     wait("!state.studio.recording?.active")
     check(p.evaluate("document.activeElement.id==='recordQuick'"),'A keyboard press on Record lost its focus')
     # Nothing is sent. This test host is local and each countdown is cancelled.
     p.evaluate("async()=>{await realApi('destination_save',{name:'Countdown test',server_url:'rtmps://localhost/live',stream_key:'test-key',enabled:true});renderDestinations(await realApi('destinations'));}")
     room('live')
     def begin(keyboard=False):
      if keyboard:p.locator('#goLive').focus();key('Enter')
      else:p.locator('#goLive').click()
      p.locator('#startCountdown').wait_for()
      p.evaluate("()=>{const s=document.querySelector('.air-review select');s.add(new Option('90 seconds','90'));s.value='90'}")
      if keyboard:p.locator('#startCountdown').focus();key('Enter')
      else:p.locator('#startCountdown').click()
      wait("!document.getElementById('countdown').hidden")
     begin();shot('countdown')
     program=air()
     p.evaluate("()=>{sent=[];window.later=[];window.addEventListener('keydown',e=>later.push(e.key));document.addEventListener('keydown',e=>later.push(e.key));}")
     before=p.evaluate("JSON.stringify([state.room,state.studio.scenes.map(s=>s.name),state.settings.layout,state.settings.appearance])")
     bound=p.evaluate("Object.values(state.settings.shortcuts)")
     for k in bound+['Alt+1','Alt+2','Alt+0','Control+z','Control+y','Control+d','Control+g','Delete','k','[','v','i','o','s','m','ArrowLeft','Home','F2']:
      if k=='Space':continue
      key(k.replace('Ctrl+','Control+'))
     check(visible('#countdown'),'A shortcut closed the countdown')
     for action in ['break','clip','mark','next','back','take','shot-1','shot-2','pad-1']:
      p.evaluate("id=>streamer.dispatch(id)",action)
     p.wait_for_timeout(400)
     check(visible('#countdown'),'A game shortcut closed the countdown')
     check(p.evaluate("later")==[],'Shortcuts ran behind the countdown: '+str(p.evaluate("later")))
     check(p.evaluate("sent")==[],'The countdown let through '+str(p.evaluate("sent")))
     check(air()==program and p.evaluate("JSON.stringify([state.room,state.studio.scenes.map(s=>s.name),state.settings.layout,state.settings.appearance])")==before,'The studio changed behind the countdown')
     # A key still held down from starting must not cancel it.
     p.evaluate("()=>document.activeElement.dispatchEvent(new KeyboardEvent('keydown',{key:'Enter',code:'Enter',repeat:true,bubbles:true,cancelable:true}))")
     check(visible('#countdown'),'A held key cancelled the countdown')
     key('Escape')
     check(not visible('#countdown') and not p.evaluate("state.streaming"),'Escape did not cancel the countdown')
     p.wait_for_timeout(300)
     check(p.evaluate("document.activeElement?.id!=='goLive'"),'Cancel returned mouse focus to Go live')
     key('Alt+1');p.wait_for_timeout(500)
     check('direct' in p.evaluate("sent"),'Live shortcuts did not return: '+str(p.evaluate("sent")))
     key('1');check(p.evaluate("state.room")=='design','Room shortcuts did not return')
     key('t');p.wait_for_timeout(700);check(any('graphic' in x or 'source' in x for x in p.evaluate("sent")),'Editing shortcuts did not return: '+str(p.evaluate("sent")))
     room('live');begin(True);key('Escape')
     check(p.evaluate("document.activeElement?.id==='goLive'"),'Keyboard focus did not return to Go live')
     # The key that cancels does nothing else until it is let go.
     p.wait_for_timeout(300);begin(True)
     p.keyboard.down('Space')
     for _ in range(12):p.keyboard.down('Space');p.wait_for_timeout(35)
     p.keyboard.up('Space');p.wait_for_timeout(300)
     check(not visible('#countdown') and not visible('#modalBackdrop'),'A held Space opened the go-live dialog again')
     p.evaluate("closeModal()")
     # Another window shows the countdown, holds its scenes and can cancel it.
     p.evaluate("panels.detach('live')");side=window('live');begin()
     wait("!document.getElementById('countdown').hidden",side);shot('countdown-window',p=side)
     was=[air(),p.evaluate(cued)]
     side.evaluate("()=>[...document.querySelectorAll('.cue-switch')].find(b=>b.getAttribute('aria-pressed')!=='true')?.click()")
     p.wait_for_timeout(700)
     check([air(),p.evaluate(cued)]==was,'A scene changed from another window during the countdown')
     side.locator('#cancelLive').click()
     wait("document.getElementById('countdown').hidden");wait("document.getElementById('countdown').hidden",side)
     check(not p.evaluate("state.streaming"),'Cancel in another window did not stop the start')
     p.evaluate("native('studio_panel',{panel:'live',action:'close'})");wait("!panels.has('live')");room('live')
     # Preparing the countdown is already part of it.
     p.evaluate("()=>{const stop=layerMotion.stop;layerMotion.stop=async()=>{await new Promise(r=>setTimeout(r,900));return stop();};}")
     p.locator('#goLive').click();p.locator('#startCountdown').click();p.evaluate("()=>{later=[];sent=[]}")
     key('Alt+1');key('1')
     check(p.evaluate("later.length===0&&sent.length===0&&state.room==='live'"),'A shortcut ran while the countdown was opening')
     key('Escape');p.wait_for_timeout(1300)
     check(not visible('#countdown') and not p.evaluate("state.streaming"),'Escape while opening did not cancel')
     p.evaluate("()=>{api=realApi}")
     assert not faults,'\n'.join(faults)
     print('Space pressed each focused control, the countdown held every shortcut, and all bindings returned.')
    elif case=="camera_start":
     # Sources only. The test backend never opens a camera or contacts a phone.
     cams="Object.fromEntries(state.studio.scenes.flatMap(s=>s.items).filter(i=>['Desk','Twin','Phone'].includes(i.source.name)).map(i=>[i.source.name,i.source.kind==='droid_cam'?i.source.settings.activated===true:i.source.settings.active!==false]))"
     step=reopen[1] if reopen else 0
     disk=lambda:json.loads((out/'phase6-settings.json').read_text(encoding='utf-8'))
     def leave(n):
      p.evaluate("()=>void projectDesk.close()");child.wait(timeout=45)
      return (out,n)
     if step==0:
      p.evaluate("""async()=>{
       await projectDesk.open(null,null,'Camera test');const scene_id=state.studio.scenes[0].id;
       await tool('obs_add_source',{scene_id,name:'Desk',kind:'camera_dshow',settings:{video_device_id:'Cam:a'}});
       await tool('obs_add_source',{scene_id,name:'Twin',kind:'camera_dshow',settings:{video_device_id:'Cam:b'}});
       await tool('obs_add_source',{scene_id,name:'Phone',kind:'droid_cam',settings:{wifi_ip:'127.0.0.1',app_port:4747,activated:true}});
       await fullRefresh();await projectDesk.checkpoint();state.settings.restoreProduction=true;
       state.settings.lastCamera={kind:'droidcam_obs',id:'127.0.0.1:4747'};saveSettings();}""")
      assert p.evaluate(cams)=={'Desk':True,'Twin':True,'Phone':True},p.evaluate(cams)
      p.evaluate("projectDesk.open(projectDesk.summary().id)")
      assert p.evaluate(cams)=={'Desk':True,'Twin':True,'Phone':True},'Opening a project by hand turned its cameras off'
      resume=leave(1)
     elif step==1:
      assert p.evaluate("projectDesk.title()")=='Camera test'
      assert p.evaluate(cams)=={'Desk':False,'Twin':False,'Phone':False},('A camera turned on at startup',p.evaluate(cams))
      assert p.evaluate("deviceDesk.heldCamera().name")=='Phone'
      # Multiview opens every camera, so it must wait for a click too.
      wall="[deviceDesk.here(),$('multiStage').hidden]"
      assert p.evaluate(wall)==[False,True]
      p.evaluate("showRoom('inputs')");p.wait_for_timeout(1500);assert p.evaluate(wall)==[False,True],'Inputs opened the cameras'
      # Graphics can hide the monitor's own prompt. The status bar keeps one.
      flag=p.locator('#cameraOff');flag.wait_for();assert flag.inner_text().strip()=='Connect Phone'
      # The preview message for a real session, without one.
      p.evaluate("()=>{showRoom('live');window.realPreview=applyPreview;applyPreview({...state.preview,obs_live:true,connected_cameras:[],active_camera:{}});}")
      assert p.evaluate("[$('monitorStatusText').textContent,$('chooseCapture').textContent.trim(),$('chooseCapture').hidden]")==['Phone is off','Connect camera',False]
      p.evaluate("showRoom('design')")
      p.evaluate("roomTools.properties(state.studio.scenes.flatMap(s=>s.items).find(i=>i.source.name==='Desk').source)")
      note=p.get_by_role('button',name='Connect Desk',exact=True);note.wait_for();shot('off')
      note.click();note.wait_for(state='detached')
      assert p.evaluate(cams)=={'Desk':True,'Twin':False,'Phone':False},p.evaluate(cams)
      # Editing it afterwards must not turn it off again.
      p.evaluate("api('tool',{tool:'obs_update_source_settings',arguments:{scene:state.studio.active_scene,source:'Desk',settings_patch:{res_type:0}}})")
      p.evaluate("fullRefresh()");assert p.evaluate(cams)['Desk']
      p.evaluate("()=>{closeModal();$('appearanceSettings').click()}")
      box=p.get_by_label('Reconnect my last camera');box.wait_for()
      assert not box.is_checked(),'Reconnecting must be a choice'
      p.get_by_role('button',name='Go to Camera',exact=True).click();shot('setting')
      box.check();p.evaluate("closeModal()");p.wait_for_timeout(900)
      assert disk()['reconnectCamera'] is True
      resume=leave(2)
     else:
      # Only the exact last camera returns. The others wait.
      assert p.evaluate(cams)=={'Desk':False,'Twin':False,'Phone':True},p.evaluate(cams)
      # The next camera that is still off is offered, never turned on.
      assert p.evaluate("deviceDesk.heldCamera().name")!='Phone'
      flag=p.locator('#cameraOff');flag.wait_for();assert flag.inner_text().strip()!='Connect Phone'
      assert p.evaluate("deviceDesk.monitorHeld({active_camera:{identity:{}}})")is None
      # A double press turns on one camera. The next offer waits a moment.
      on=lambda:sum(p.evaluate(cams).values())
      box=flag.bounding_box();x,y=box['x']+20,box['y']+box['height']/2
      p.mouse.click(x,y);p.wait_for_timeout(250);p.mouse.click(x,y,click_count=2);p.wait_for_timeout(700)
      assert on()==2,('A double press turned on another camera',p.evaluate(cams))
      flag.wait_for();p.wait_for_timeout(300);flag.click();p.wait_for_timeout(700)
      assert on()==3,p.evaluate(cams)
      print('Cameras stay off at startup, Connect turns on one, and only the chosen last camera returns.')
    elif case=="save_fail":
     if reopen:
      names=p.evaluate("state.studio.scenes.map(s=>s.name)")
      assert p.evaluate("projectDesk.title()")=='Save test'
      assert 'Saved later' in names and 'Never saved' not in names and 'From a window' not in names,names
      print('Quit without saving kept the last good save and nothing after it.')
      # Leaving is still possible when a take can't be finished.
      p.evaluate("toggleRecord()")
      sidecar=Path(p.evaluate("state.studio.recording.config.output_path")).with_suffix('.studio.json')
      assert sidecar.is_relative_to(out);sidecar.mkdir()
      click('windowClose');p.get_by_role('button',name='Stop outputs and quit',exact=True).click()
      p.locator('#closeFailed').get_by_role('button',name='Quit anyway',exact=True).click()
      child.wait(timeout=45)
     else:
      p.evaluate("""async()=>{
       window.realApi=api;await projectDesk.open(null,null,'Save test');await projectDesk.checkpoint();
       await api('destination_save',{name:'Local test',server_url:'rtmps://localhost/live',stream_key:'test-key',enabled:true});renderDestinations(await api('destinations'));
       window.scene=name=>tool('obs_create_scene',{name});
      }""")
      current=out/'productions'/p.evaluate("projectDesk.summary().id")/'working.lcs'
      saves=[]
      p.on('request',lambda r:saves.append(r.url) if 'studio_production' in r.url and '"action":"save"' in (r.post_data or '') else None)
      def outputs():
       # Synthetic outputs in the test backend. Nothing leaves this process.
       p.evaluate("""async()=>{
        await api('destination_start',{expected:state.destinations.map(d=>({id:d.id,revision:d.revision||''}))});renderDestinations(await api('destinations'));
        await tool('obs_start_virtual_cam');await tool('obs_configure_replay_buffer',{max_seconds:20,max_mb:128});await tool('obs_start_replay_buffer');state.replay=true;
        await toggleRecord();await fullRefresh();}""")
      def running():
       return p.evaluate("""async()=>{const {studio}=await realApi('bootstrap'),s=studio.studio.status,d=await realApi('destinations');
        return [d.active.length&&'stream',s.virtual_cam?.active&&'camera',s.replay_buffer?.active&&'replay',(studio.recording?.active||studio.recording?.finalize_pending)&&'recording'].filter(Boolean)}""")
      failed="document.getElementById('projectStatus').querySelector('small').textContent==='Save failed'"
      saved="document.getElementById('projectStatus').querySelector('small').textContent==='Saved'"
      act=lambda name:p.locator('#closeFailed').get_by_role('button',name=name,exact=True)
      outputs();assert running()==['stream','camera','replay','recording'],running()
      os.chmod(current,stat.S_IREAD)
      p.evaluate("scene('Saved later')")
      wait(failed)
      assert visible('#toast')
      assert saves,'Save requests are not visible to this check'
      p.evaluate("()=>{$('toast').hidden=true}");saves.clear()
      p.wait_for_timeout(8200)
      assert len(saves)>=2,('The save was not tried again',len(saves))
      assert not visible('#toast'),'Each retry interrupts'
      click('windowClose')
      p.get_by_role('button',name='Stop outputs and quit',exact=True).click()
      p.locator('#closeFailed').wait_for()
      assert running()==[],running()
      assert not p.evaluate("document.body.inert") and not visible('#modalBackdrop')
      text=p.locator('#closeFailed').inner_text()
      assert 'Your project isn’t saved' in text and 'Nothing is recording or streaming' in text and 'could not save' in text and 'Error:' not in text,text
      assert all(act(name).is_visible() for name in ['Retry','Save a copy elsewhere','Quit without saving','Keep working'])
      shot('not-saved')
      act('Retry').click();p.wait_for_timeout(900)
      p.locator('#closeFailed').wait_for()
      # The Windows dialog can't run here. Rust tests write and open the real file.
      calls=[]
      def reply(value,kind='ok'):
       def handle(route):
        calls.append(route.request.post_data)
        route.fulfill(status=200,headers={'Tauri-Response':kind,'Content-Type':'application/json','Access-Control-Allow-Origin':'*','Access-Control-Expose-Headers':'*'},body=json.dumps(value))
       return handle
      p.route('**/studio_save_project_copy*',reply(None))
      act('Save a copy elsewhere').click();p.wait_for_timeout(300)
      assert act('Quit without saving').is_visible()
      p.unroute('**/studio_save_project_copy*');p.route('**/studio_save_project_copy*',reply('E:/Show.lcs'))
      act('Save a copy elsewhere').click()
      wait("document.getElementById('closeHeading').textContent==='A copy is saved'")
      sent=json.loads(calls[-1])['args']
      assert sent['title']=='Save test' and sent['open'] and 'movie' in sent['edit']
      # Studio checks this ID against the open project.
      assert sent['id']==p.evaluate("projectDesk.summary().id"),sent.get('id')
      assert 'E:/Show.lcs' in p.locator('#closeFailed').inner_text() and act('Quit').is_visible()
      shot('copy-saved')
      key('Escape')
      p.wait_for_timeout(200)
      assert not visible('#closeFailed') and child.poll() is None
      # Closing during the countdown cancels it. Nothing starts behind the dialog.
      room('live');click('goLive');p.locator('#startCountdown').wait_for()
      p.evaluate("()=>{const s=document.querySelector('.air-review select');s.add(new Option('3 seconds','3'));s.value='3'}")
      click('startCountdown');wait("!document.getElementById('countdown').hidden")
      p.evaluate("()=>$('windowClose').click()");p.locator('#closeFailed').wait_for()
      p.wait_for_timeout(4500)
      assert running()==[] and not visible('#countdown'),('Closing did not stop the countdown',running())
      assert 'Nothing is recording or streaming' in p.locator('#closeFailed').inner_text()
      # The sentence follows what really runs.
      p.evaluate("toggleRecord()")
      wait("!document.getElementById('closeFailed').innerText.includes('Nothing is recording')")
      p.evaluate("toggleRecord()")
      wait("document.getElementById('closeFailed').innerText.includes('Nothing is recording or streaming')")
      key('Escape');p.locator('#closeFailed').wait_for(state='detached')
      # The next attempt succeeds without another edit.
      os.chmod(current,stat.S_IWRITE)
      wait(saved)
      print('Autosave recovered by itself.',flush=True)
      # An unfinished take still reaches the same choice.
      p.evaluate("toggleRecord()")
      take=Path(p.evaluate("state.studio.recording.config.output_path"))
      assert take.is_relative_to(out)
      sidecar=take.with_suffix('.studio.json');sidecar.mkdir(parents=True)
      click('windowClose');p.get_by_role('button',name='Stop outputs and quit',exact=True).click()
      p.locator('#closeFailed').wait_for()
      text=p.locator('#closeFailed').inner_text()
      assert 'recordings folder' in text and 'Quit anyway' in text,text
      shot('take')
      sidecar.rmdir();closing=len(calls)
      p.route('**/studio_window_close*',reply('Held open for this check.','error'))
      act('Retry').click();p.wait_for_timeout(1500)
      assert len(calls)>closing,'Retry did not reach the final close'
      assert running()==[],running()
      p.unroute('**/studio_window_close*')
      if visible('#closeFailed'):key('Escape')
      # An edit from another window can't hold a deliberate quit.
      p.evaluate("panels.detach('live')")
      side=window('live')
      os.chmod(current,stat.S_IREAD)
      p.evaluate("scene('Never saved')");wait(failed)
      side.evaluate("api('tool',{tool:'obs_create_scene',arguments:{name:'From a window'}})")
      p.wait_for_timeout(1200)
      click('windowClose')
      p.locator('#closeFailed').wait_for()
      act('Quit without saving').click()
      child.wait(timeout=45)
      os.chmod(current,stat.S_IWRITE)
      resume=(out,)
      print('Every output stopped, each choice worked, and Studio closed with a failed save.')
    elif case=="recordings":
     faults=[]
     def check(ok,message):
      if not ok:faults.append(message);print('FAULT',message,flush=True)
     listed=lambda:p.locator('#recordingsList').inner_text()
     p.evaluate("()=>{window.realApi=api}")
     room('deliver');p.wait_for_timeout(1200)
     shot('failed')
     check('Recordings could not be opened' in listed() and 'No recordings yet' not in listed(),'A failed folder said: '+listed())
     check('Error:' not in p.locator('#deliveryLibrary').inner_text()+p.locator('#toast').text_content(),'The message shows an internal prefix')
     check(p.locator('#recordingsCount').inner_text()=='','A failed folder shows a count')
     check(not visible('#noRecordingMatches'),'A failed folder shows a search result')
     # The job list and saved destinations do not depend on that folder.
     check(p.evaluate("Array.isArray(state.destinations)"),'Destinations did not load')
     retry=p.locator('#recordingsList').get_by_role('button',name='Try again')
     check(retry.count()==1,'There is no Try again')
     if retry.count():retry.click();p.wait_for_timeout(500);check('Recordings could not be opened' in listed(),'A second failure lost the message')
     (out/'recordings').unlink()
     p.evaluate("()=>{window.gate=new Promise(r=>window.release=r);api=async(op,...rest)=>{if(op==='recordings')await gate;return realApi(op,...rest)}}")
     if retry.count():retry.click()
     else:p.evaluate("()=>void refreshDelivery()")
     p.wait_for_timeout(300)
     check('Opening recordings' in listed() and 'No recordings yet' not in listed(),'While loading it said: '+listed())
     shot('loading')
     p.evaluate("()=>release()")
     p.wait_for_timeout(900)
     check('No recordings yet' in listed(),'An empty folder said: '+listed())
     shot('empty')
     folder_path=out/'recordings';folder_path.mkdir(exist_ok=True)
     (folder_path/'First.mkv').write_bytes(b'x'*2048)
     p.evaluate("()=>{api=realApi;return refreshDelivery()}")
     check('First.mkv' in listed() and p.locator('#recordingsCount').inner_text()=='1 file','A recording was not listed')
     # An old answer that arrives late must not replace a newer one.
     p.evaluate("""async()=>{let first=true;api=async(op,...rest)=>{if(op!=='recordings'||!first)return realApi(op,...rest);
       first=false;await new Promise(r=>setTimeout(r,700));throw Error('Late failure')};const old=refreshDelivery().catch(()=>{});await new Promise(r=>setTimeout(r,60));await refreshDelivery();await old;api=realApi}""")
     check('First.mkv' in listed(),'A late failure replaced a newer list')
     # Nothing on disk is hidden, however many other files share the folder.
     for n in range(300):
      f=folder_path/f'Take {n:04}.mkv';f.write_bytes(b'x'*64);os.utime(f,(1.7e9+n*60,)*2)
     for n in range(2100):(folder_path/f'A{n:05}.studio.json').write_bytes(b'{}')
     p.evaluate("refreshDelivery()")
     rows=lambda:p.evaluate("[...document.querySelectorAll('.recording-row')].filter(r=>!r.hidden).length")
     count=lambda:p.locator('#recordingsCount').inner_text()
     check(count()=='Newest 100 of 301' and rows()==100,'A long folder said '+count())
     search=p.locator('#recordingSearch');search.fill('Take 0005');p.wait_for_timeout(1500)
     check('Take 0005.mkv' in listed() and not visible('#noRecordingMatches'),'A recording on disk could not be found')
     shot('search');search.fill('no such take');p.wait_for_timeout(1500)
     check(visible('#noRecordingMatches') and 'No recordings yet' not in listed(),'A search without results said: '+listed())
     search.fill('');p.wait_for_timeout(1500)
     p.get_by_role('button',name='Show more recordings').click();p.wait_for_timeout(900)
     check(rows()==300,'Show more listed '+str(rows()));p.get_by_role('button',name='Show more recordings').click();p.wait_for_timeout(900)
     check(rows()==301 and count()=='301 files','The whole folder said '+count())
     # A refresh says that it is working, and says so when it takes long.
     p.evaluate("()=>{const gate=new Promise(r=>window.release=r);api=async(op,...rest)=>{if(op==='recordings')await gate;return realApi(op,...rest)};void refreshDelivery()}")
     check(p.locator('#refreshRecordings').get_attribute('aria-busy')=='true','A refresh showed no progress')
     p.wait_for_timeout(8600)
     check('taking a long time' in listed() and 'First.mkv' in listed() and p.locator('#recordingsList').get_by_role('button',name='Try again').count()==1,'A slow folder said nothing')
     shot('slow');p.evaluate("()=>{api=realApi;release()}");p.wait_for_timeout(1200)
     check('taking a long time' not in listed() and p.locator('#refreshRecordings').get_attribute('aria-busy') is None,'The slow notice stayed')
     # A queue that cannot be read must not hide the recordings.
     p.evaluate("""async()=>{api=async(op,...rest)=>{if(op==='logiccut_jobs')throw Error('Queue unavailable');return realApi(op,...rest)};$('recordingsList').replaceChildren();await refreshDelivery().catch(()=>{});api=realApi}""")
     check('First.mkv' in listed(),'A failed queue hid the recordings')
     room('edit');p.evaluate("()=>{api=async(op,...rest)=>{if(op==='recordings')throw Error('Folder unavailable');return realApi(op,...rest)};editorDesk.library()}")
     p.wait_for_timeout(700);shot('movie-library')
     check('Recordings could not be opened' in p.locator('body').inner_text(),'The movie library hid the failure')
     p.evaluate("()=>{api=realApi}")
     assert not faults,'\n'.join(faults)
     print('Loading, failed, empty and filled recordings each had their own state.')
    elif case=="damaged":
     assert visible('#storageIssue') and visible('#storageNotice')
     shot('read-only-alert')
     click('storageIssue')
     wait("document.getElementById('modalTitle').textContent==='Local files'")
     shot('review-files')
     p.locator('.safety-file-details summary').first.click()
     p.locator('.safety-file-details summary').nth(1).click()
     assert p.locator('#modalBody').inner_text().count('.bak')==2
     assert 'synthetic-secret' not in p.locator('body').inner_text()
     named('Done').click()
     p.evaluate("toggleTheme()")
     p.wait_for_timeout(410)
     assert p.evaluate("""async()=>{
      const checks=[['settings',state.settings],['destination_save',{name:'Studio test',server_url:'rtmps://localhost/live',stream_key:'test-key'}]];
      for(const [op,args] of checks){
       try{await api(op,args);return false;}catch{}
      }
      return (await api('destinations')).targets.length===0;}""")
     p.evaluate("studioHeader.outputs(true)")
     wait("document.getElementById('destinationForm').hidden")
     shot('protected-output')
     p.evaluate("projectDesk.open(null,null,'My project')")
     assert p.evaluate("projectDesk.summary().title==='My project'")
     for name,original in documents.items():
      copies=list(out.glob(name+'.unreadable-*.bak'))
      assert len(copies)==1 and copies[0].read_bytes()==original and (out/name).read_bytes()==original
     print('Protected both damaged files while saving an independent project.')
    elif case=="consent":
     assert not (auth/'auth.json').exists()
     assert (auth/'previous-sign-in.dpapi').is_file()
     assert not (auth/'studio-session.dpapi').exists()
     status=p.evaluate("state.subscription")
     assert not status['connected'] and status['can_import'] and status['needs_consent'],status
     p.evaluate("studioSafety.account()")
     assert visible('#importPreviousSession') and not visible('#importCodexSession')
     assert p.evaluate("document.activeElement.textContent.trim()==='Cancel'")
     shot('account-choice')
     named('Cancel').click()
     assert not (auth/'studio-session.dpapi').exists()
     assert p.evaluate("""async()=>{try{await api('auth',{action:'adopt_existing'});return false}catch{return true}}""")
     p.evaluate("studioSafety.account()")
     click('importPreviousSession')
     wait("state.subscription.connected")
     assert (auth/'studio-session.dpapi').is_file()
     assert p.evaluate("state.subscription.storage==='windows_dpapi'&&state.subscription.account_label==='test@example.test'")
     for x in auth.glob('*.dpapi'):
      raw=x.read_bytes()
      assert raw.startswith(b'LC-DPAPI-1\0') and synthetic.encode() not in raw and b'synthetic-refresh' not in raw
     assert p.evaluate('()=>!document.body.textContent.includes("synthetic-refresh")')
     p.evaluate("studioSafety.account()")
     click_selector=p.locator('.account-choice')
     click_selector.click()
     wait('!state.subscription.connected')
     assert not (auth/'studio-session.dpapi').exists()
     print('Explicit adoption and isolated logout verified.')
    elif case=="interrupt":
     p.evaluate("""()=>{
      window.originalApi=api;window.originalTake=editorDesk.take;window.importCount=0;
      editorDesk.take=async()=>{window.importCount++};
      window.stopped={active:false,started_utc:new Date(Date.now()-6400).toISOString(),duration_ms:4850,error:'There is no more disk space.',config:{output_path:'C:/Studio/Take.mkv'}};
      api=async function(op,args){const result=await originalApi(op,args);if(op==='preview')result.recording=window.stopped;return result;};
     }""")
     wait("!!document.getElementById('recordingNotice')")
     assert p.locator('#recordQuick').get_attribute('aria-label')=='Record'
     assert p.locator('#recordClock').text_content()=='00:00:04'
     assert 'disk space' in p.locator('#recordingNotice').inner_text()
     shot('stopped')
     named('Dismiss Recording interrupted').click()
     p.wait_for_timeout(1310)
     assert not visible('#recordingNotice') and visible('#recordingIssue')
     assert p.locator('#recordClock').text_content()=='00:00:04'
     p.evaluate("captureComplete(stopped.config.output_path)")
     assert not p.evaluate("importCount")
     click('recordingIssue')
     assert visible('#recordingNotice')
     p.evaluate("()=>{window.stopped={...stopped,active:true,finalize_pending:true,error:'Finalization delayed.'}}")
     wait("document.querySelector('#recordingNotice')?.textContent.includes('Finalization delayed')")
     p.wait_for_timeout(1350)
     assert p.locator('#recordClock').text_content()=='00:00:04'
     p.evaluate("()=>{api=window.originalApi;editorDesk.take=window.originalTake;}")
     wait("!document.getElementById('recordingNotice')")
     print('A simulated disk error stopped both indicators, presented once and never imported a partial take.')
    elif case=="retry_gpu":
     p.evaluate("""()=>{window.actualTake=editorDesk.take;window.imported=0;editorDesk.take=async t=>{window.imported++;return actualTake(t)};}""")
     click('recordQuick')
     wait("!!state.studio.recording?.active")
     path=Path(p.evaluate("state.studio.recording.config.output_path"))
     assert path.parent.resolve()==(out/'recordings').resolve()
     sidecar=path.with_suffix('.studio.json')
     sidecar.mkdir()
     p.wait_for_timeout(1120)
     click('recordQuick')
     wait("state.studio.recording?.finalize_pending===true")
     assert p.evaluate("!state.studio.recording.active && imported===0")
     assert p.locator('#recordQuick').get_attribute('aria-label')=='Retry Stop'
     assert path.is_file() and path.stat().st_size>0
     assert not p.evaluate("api('recordings')")
     shot('retry-stop')
     stamp=p.evaluate('state.studio.recording.duration_ms')
     p.wait_for_timeout(950)
     sidecar.rmdir()
     click('recordQuick')
     wait("state.studio.recording?.finalize_pending===false&&!state.studio.recording?.active&&imported===1")
     assert sidecar.is_file() and sidecar.stat().st_size>0
     assert p.evaluate("state.studio.recording.duration_ms")==stamp
     assert len(p.evaluate("api('recordings')"))==1
     assert not visible('#recordingIssue')
     shot('retry-saved')
     print('Original take finalized once after a real destination conflict.',stamp,path.stat().st_size)
    elif case=="first_launch":
     assert not (auth/'auth.json').exists()
     assert not any(auth.glob('*.dpapi'))
     assert not (auth/'studio-session.dpapi').exists()
     status=p.evaluate("state.subscription")
     assert not status['connected'] and status['can_import'] and not status['needs_consent'],status
     p.evaluate("studioSafety.account()")
     assert visible('#importCodexSession') and not visible('#importPreviousSession')
     assert p.evaluate("document.activeElement.textContent.trim()==='Cancel'")
     shot('account-choice')
     named('Cancel').click()
     assert not (auth/'studio-session.dpapi').exists()
     assert p.evaluate("""async()=>{try{await api('auth',{action:'adopt_existing'});return false}catch{return true}}""")
     p.evaluate("studioSafety.account()")
     assert not any(auth.glob('*.dpapi'))
     click('importCodexSession')
     wait("state.subscription.connected")
     assert (auth/'studio-session.dpapi').is_file()
     assert p.evaluate("state.subscription.storage==='windows_dpapi'&&state.subscription.account_label==='test@example.test'")
     for x in auth.glob('*.dpapi'):
      raw=x.read_bytes()
      assert raw.startswith(b'LC-DPAPI-1\0') and synthetic.encode() not in raw and b'synthetic-refresh' not in raw
     assert p.evaluate('()=>!document.body.textContent.includes("synthetic-refresh")')
     p.evaluate("studioSafety.account()")
     click_selector=p.locator('.account-choice')
     click_selector.click()
     wait('!state.subscription.connected')
     assert not (auth/'studio-session.dpapi').exists()
     print('First launch, Cancel, explicit Codex adoption, encrypted storage and independent logout verified.')
    print('Session passed',errors)
    assert not errors
   except Exception:
    print('Failure',errors)
    try:p.screenshot(path=dest/'failure.png')
    except Exception:pass
    raise
   finally:
    try:p.evaluate('document.querySelector("#windowClose").click()')
    except Exception:pass
  child.wait(timeout=45)
  assert child.returncode==0
  for _ in range(5):
   left=children(child.pid)
   if not left:break
   time.sleep(1)
  assert not left,('Studio left processes behind',left)
  if case=='first_launch':
   assert (shared/'auth.json').read_bytes()==data and not (auth/'auth.json').exists() and not (auth/'studio-session.dpapi').exists()
  if case=='damaged':
   for name,original in documents.items(): assert (out/name).read_bytes()==original
 finally:
  if child.poll() is None:
   child.terminate()
   child.wait(timeout=10)

 if resume:run_case(case,folder,exe,resume)
 print('Verified',case)
if __name__=='__main__':
 parser=argparse.ArgumentParser(description=__doc__)
 parser.add_argument('--case',choices=CASES,action='append')
 parser.add_argument('--exe',type=Path,default=Path(os.environ.get('LOGICCUT_VERIFY_EXE',ROOT/'target/debug/logiccut-studio.exe')))
 parser.add_argument('--out',type=Path,default=Path(os.environ.get('LOGICCUT_ARTIFACT_DIR',ROOT/'target'))/'ui-verification')
 args=parser.parse_args()
 if os.name!='nt' or not args.exe.is_file() or not __debug__:
  raise RuntimeError('Use normal Python on Windows and point --exe at a current Studio build.')
 for case in args.case or CASES:
  run_case(case,args.out.resolve(),args.exe.resolve())
