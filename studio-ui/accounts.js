'use strict';
// Settings, "Accounts": every AI a person can use here, one row each. A row says what is true now and
// has the button for the next step. The rest opens under it.
// What it shows comes from three places: the ChatGPT sign-in (state.subscription), the models and keys
// (modelDesk, contract `studio_models`) and the programs on this PC (`studio_accounts`).
// A typed key is sent once. The page keeps no copy and never shows a text that could hold it.
const accountsPage=(()=>{
 const FEW=6,SPARE=2,SEARCH_FROM=9;
 // The page fades out over its last 28 px.
 const EDGE=36;
 const art={person:'M8 8a4 4 0 1 0 8 0 4 4 0 1 0-8 0M4 21a8 7 0 0 1 16 0',key:'M3 15a4.500 4.500 0 1 0 9 0 4.500 4.500 0 1 0-9 0M10.800 11.900 20 2.700M15.500 7.200l3 3M7.500 15h.01',
  pc:'M3 5h18v11H3zM8 20h8M12 16v4',link:'M9 14a4 4 0 0 0 6 0l5-5a4 4 0 0 0-6-6l-3 3M15 10a4 4 0 0 0-6 0l-5 5a4 4 0 0 0 6 6l3-3',plus:'M12 5v14M5 12h14',
  star:'M12 3l2.700 5.700 6.300.900-4.500 4.400 1 6.200-5.500-2.900-5.500 2.900 1-6.200L3 9.600l6.300-.900z'};
 // The name people look for, for a key of each company.
 const families={anthropic:'Claude',google:'Gemini',openai:'OpenAI',xai:'Grok',openrouter:'OpenRouter',custom:'Another address'};
 const keyOf={claude:'anthropic',gemini:'google',grok:'xai'};
 // Already on this PC and used as they are, without a key.
 const HERE=['ollama','claude'];
 const WORDS={
  bill:'Messages sent with a key go to that company and are billed there.',
  kept:' Studio keeps the key on this PC, locked to your Windows account.',
  plan:'Messages count toward your Claude plan. If you turned on usage credits there, messages over the limit are charged.',
  theirs:'Studio cannot see which plan or key Claude Code uses here. Look there to see who pays for each message.',
  signed_out:'Open Claude Code and sign in there. Then press Check.',
  old:'Update Claude Code. Then press Check.',
  missing:'Install Claude Code again and press Check, or remove it here.',
  payer:'Claude Code now uses another plan or key than before. Press Check to see which one.',
  managed:'What your organization set for Claude Code could read or change your messages, so Studio does not use it.',
  passes:'OpenRouter passes your message to the company that runs the model, and bills you for it.',
  address:'Use a web address that starts with https, or http://127.0.0.1 for a model on this PC.',
  unsaved:'Studio could not save this. Nothing was changed. Try again.',
  failed:'Studio could not do that. Nothing was changed. Try again.',
  signedOut:'Signing out here leaves Codex and your browser signed in.'
 };
 // Kept between visits, so the page is complete at once.
 let programs=null,claude=null,ollama=null,looked=0,holder='apps';
 let ui=null;

 // A sentence may be shown. Anything with a long unbroken run could hold a key. `known` is a run we typed ourselves.
 const plain=(e,instead,known)=>{
  const s=typeof e==='string'?e:e?.message||'';
  return !s||s.length>240||/[^\s]{24,}/.test(known?s.split(known).join(' '):s)?instead:s;
 };
 const hostOf=address=>{try{return new URL(address).host;}catch{return '';}};
 const account=()=>state.subscription||{},snapshot=()=>modelDesk.now();
 const provider=id=>snapshot()?.providers.find(p=>p.id===id);
 // How the program names an address in its sentences.
 const spoken=p=>p.host?.split('/')[0]||'';
 const byName=(n,word)=>n+' '+word+(n===1?'':'s');
 const upper=s=>s[0].toUpperCase()+s.slice(1);

 // ---- What is on this PC. Looking reads only names of files. Nothing is started for it.
 async function look(){
  if(!native||panels.mode)return;
  looked=Date.now();
  try{programs=(await native('studio_accounts',{op:'look'})).programs;}catch{programs||=[];}
  ui?.sync();
 }
 // Two of them can say more about themselves, and only while this page is open. Each at most twice a minute.
 const asked={},due=id=>Date.now()-(asked[id]||0)>30000&&!!(asked[id]=Date.now());
 // What a message found out stays until somebody presses Check: asking the program only shows how it is set up.
 const plainly=()=>['works','unchecked','missing','old','managed'].includes(provider('claude').state);
 async function ask(){
  if(!native)return;
  const has=id=>programs?.some(p=>p.id===id),check=id=>native('studio_accounts',{op:'check',args:{id}}).catch(()=>null);
  await Promise.all([
   added('claude')?ui&&plainly()&&due('claude')&&run('key_check',{provider:'claude'}).then(()=>ui?.sync()):has('claude')&&due('claude')&&check('claude').then(v=>{claude=v;ui?.sync();}),
   added('ollama')?due('ollama')&&run('key_check',{provider:'ollama'}).then(()=>ui?.sync()):has('ollama')&&due('ollama')&&check('ollama').then(v=>{ollama=v;ui?.sync();})]);
 }
 const added=id=>{const p=provider(id);return !!p&&p.state!=='empty';};
 // A program, or a model in Ollama, can only have come or gone while another window was in front.
 addEventListener('focus',()=>{if(looked&&Date.now()-looked>10000)look().then(()=>(ui||added('ollama'))&&ask());});

 // ---- Talking to the program. Every answer is the whole new list.
 let line=Promise.resolve();
 async function run(op,args,{instead=WORDS.failed,known='',secret=false}={}){
  try{
   const v=await native('studio_models',{op,args});modelDesk.got(v);
   return v.problem?plain(v.problem,instead,known):'';
  }catch(e){
   modelDesk.read();
   // Whatever went wrong with a key, the text of the error stays unseen: it could repeat the key.
   return secret?instead:plain(e,instead,known);
  }
 }
 const prefs=args=>line=line.then(()=>run('prefs',args));
 const usual=()=>{const v=snapshot(),d=v?.default;return d?v.models.find(m=>m.id===d.model)?.name||'':'';};
 // The program picks another model for new chats when the chosen one goes.
 const moved=was=>{const now=usual();return !was||was===now?'':now?'New chats use '+now+' now.':'Choose another model for new chats.';};

 // ---- Which rows there are, and where
 function layout(){
  const v=account(),own=snapshot()?.providers||[],here=(programs||[]).map(p=>p.id);
  const mine=v.connected||v.needs_refresh||v.storage==='unavailable',codex=here.includes('codex')||v.can_import&&v.has_current_codex;
  return {
   yours:[...(mine?['chatgpt']:[]),...own.filter(p=>p.state!=='empty').map(p=>'own:'+p.id)],
   found:!native?[]:[...(codex?['codex']:[]),...(!v.connected&&v.can_import&&v.needs_consent?['earlier']:[]),
    ...here.filter(id=>id!=='codex'&&(id==='claude'?!added(id):id!=='ollama'||provider('ollama')?.state==='empty')),'apps'],
   add:[...(mine?[]:['chatgpt']),...(native&&snapshot()?['key']:[])]
  };
 }
 const without=()=>(snapshot()?.providers||[]).filter(p=>p.state==='empty'&&families[p.id]);
 const session=()=>studioMcp.now();
 const linked=id=>session().status&&holder===id;
 const linkWords=()=>({waiting:'Waiting for the app to connect',approval:'An app wants to connect. Check its code',connected:'Working in Studio now'})[session().status];

 // What a closed row says. `fix` is the next step, `more` opens the rest.
 function facts(id){
  const v=account();
  if(id==='chatgpt'){
   const codex=snapshot()?.chatgpt.codex||{},plan=v.plan?upper(v.plan)+' plan':'Signed in';
   if(v.connected)return {name:'ChatGPT',icon:'person',initial:String(v.account_label||'C')[0].toUpperCase(),bad:codex.status==='missing',more:'Manage',
    line:codex.status==='missing'?'Signed in, but Codex is not on this PC':codex.status==='update'?plan+'. Some models need a newer Codex':plan};
   if(!state.subscription)return {name:'ChatGPT',icon:'person',line:'Checking your sign-in'};
   if(v.storage==='unavailable')return {name:'ChatGPT',icon:'person',bad:true,line:'Windows could not open the place where sign-ins are kept',fix:{text:'Try again',run:r=>act(r,'Checking your sign-in',refresh)}};
   return {name:'ChatGPT',icon:'person',bad:v.needs_refresh,line:v.needs_refresh?'Your sign-in ran out':'Use the models in your plan. Signing in opens your browser',
    fix:{text:v.needs_refresh?'Sign in again':'Sign in',id:'browserSignIn',label:'Sign in with ChatGPT',main:true,run:signIn}};
  }
  if(id.startsWith('own:')){
   const p=provider(id.slice(4)),count=snapshot().models.filter(m=>m.provider===p.id),on=count.filter(m=>m.on!==false).length;
   const again={text:'Check again',run:r=>act(r,p.has_key?'Checking the key':'Checking',()=>run('key_check',{provider:p.id},{known:spoken(p)}))};
   const good=p.id==='claude'&&linked('claude')?linkWords():!on&&count.length?'Choose the models you want':p.id==='claude'?p.message:p.id==='ollama'?byName(count.length,'model')+' on this PC':p.local?'Runs on this PC':p.has_key?'Key works':'Address works';
   return {name:p.id==='custom'?spoken(p)||'Your address':HERE.includes(p.id)?p.name:families[p.id]+' key',icon:p.local||p.id==='claude'?'pc':'key',more:'Manage',bad:['refused','locked','no_credit','signed_out','old','missing','payer','managed'].includes(p.state),
    line:p.state==='works'?good:plain(p.message,'Saved, not checked yet',spoken(p)).replace(/\.$/,''),
    fix:p.state==='locked'&&HERE.includes(p.id)?{text:'Turn on again',run:r=>turnOn(p.id,r)}:['unchecked','offline','no_credit','signed_out','old','missing','payer','managed'].includes(p.state)?again:p.state==='refused'?{text:'Replace',run:r=>toggle(r,'key')}:null};
  }
  if(id==='key'){
   const left=without();
   if(!snapshot().providers.length)return {name:'Use a key',icon:'key',bad:true,line:plain(snapshot().failed,'Studio could not read your accounts'),fix:{text:'Try again',run:r=>act(r,'Reading your keys',()=>modelDesk.read())}};
   return {name:'Use a key',icon:'key',line:left.length?left.map(p=>p.id==='custom'?'another address':families[p.id]).join(', '):'You have added every company there is',more:left.length?'Add':''};
  }
  if(id==='earlier')return {name:'Earlier Studio',icon:'person',line:'Its ChatGPT sign-in is still on this PC, locked to your Windows account',fix:use(true)};
  const said=linked(id)&&linkWords(),more=said?'Manage':'Set up';
  if(id==='apps')return {name:'Another app',icon:'link',line:said||'Any app that can connect to Studio',more};
  const name=programs?.find(p=>p.id===id)?.name||provider(id)?.name||'Codex';
  if(id==='ollama')return {name,icon:'pc',line:!ollama?'On this PC':!ollama.running?'Not running. Open it to use its models':ollama.models?byName(ollama.models,'model')+' on this PC':'Running, without a model yet',
   fix:{text:'Use',label:'Use Ollama in the chat',main:true,run:useOllama}};
  if(id==='codex'&&!v.connected&&v.can_import&&v.has_current_codex)return {name,icon:'pc',line:said||'Signed in to ChatGPT',fix:use(false),more};
  if(id==='claude')return {name,icon:'pc',line:said||(claude?.signed_in==null?'On this PC':claude.signed_in?'Signed in':'Not signed in'),more,
   fix:mayAnswer()?{text:'Use',label:'Use Claude Code in the chat',main:true,run:useClaude}:null};
  return {name,icon:'pc',line:said||'On this PC',more};
 }

 // ---- The steps. Each says what it is doing in its own row, and what went wrong in the same place.
 async function act(r,doing,fn){
  if(r.busy)return;
  const held=r.box.contains(document.activeElement);
  r.busy=doing;r.bad='';r.paint();
  let bad='';try{bad=await fn()||'';}catch(e){bad=plain(e,WORDS.failed);}
  r.busy='';r.bad=bad;r.seen=exists(r.id)?facts(r.id).line:'';ui?.sync();
  // Settings was closed meanwhile.
  if(!ui||!r.box.isConnected)return void(bad&&toast(bad));
  r.paint();if(held&&nowhere())r.focus();
 }
 // The browser drops the focus when its button rests or goes. Whoever went on to something else keeps it there.
 const nowhere=()=>!document.activeElement||document.activeElement===document.body;
 const exists=id=>!id.startsWith('own:')||!!provider(id.slice(4));
 // Goes to a new account, unless the person is busy with something else by now.
 function arrive(r,id,note=''){
  const free=(nowhere()||r.box.contains(document.activeElement))&&![...ui?.rows.values()||[]].some(x=>x!==r&&x.open);
  shut(r);ui?.sync();
  if(free)ui?.show(id,note);else if(note)toast(note);
 }
 async function refresh(){
  try{subscription(await api('subscription_probe'));}catch(e){subscription(await api('subscription'));throw e;}
 }
 const signIn=r=>act(r,'Opening your browser',async()=>{await api('auth',{action:'login'});r.since=account();r.wait='Finish signing in in your browser';});
 const use=previous=>({text:'Use',id:previous?'importPreviousSession':'importCodexSession',main:true,label:previous?'Use the sign-in of an earlier Studio':'Use the sign-in Codex has on this PC',
  run:r=>act(r,'Making Studio’s own copy',async()=>{subscription(await native('studio_use_codex_sign_in',{previous}));await modelDesk.read();arrive(r,'chatgpt');})});
 const useOllama=r=>act(r,'Reading its models',async()=>{
  const was=usual(),bad=await run('key_set',{provider:'ollama',secret:''});
  if(!bad)arrive(r,'own:ollama',moved(was));
  else ollama=await native('studio_accounts',{op:'check',args:{id:'ollama'}}).catch(()=>ollama);
  return bad;
 });

 // Not when it was installed in a way that the chat cannot start.
 const mayAnswer=()=>!!provider('claude')&&programs?.find(p=>p.id==='claude')?.chat!==false;
 const useClaude=r=>act(r,'Asking Claude Code',async()=>{
  const was=usual(),bad=await run('key_set',{provider:'claude',secret:''});
  // Its row says who pays, so the news about new chats has another place.
  if(!bad){arrive(r,'own:claude');const text=moved(was);if(text)toast(text);}
  return bad;
 });
 const turnOn=(id,r)=>(id==='claude'?useClaude:useOllama)(r);

 // ---- One row
 function press(text,fn,klass='',label=text){const b=button(text,label,fn);b.className=('set-button '+klass).trim();return b;}
 const say=(n,text)=>{if(n.textContent!==text)n.textContent=text;};
 let ids=0;
 function makeRow(id){
  const r={id,open:false,mode:'',busy:'',bad:'',wait:'',note:''},box=node('div','acc-row'),head=node('div','set-row person acc-head'),face=node('i','set-badge'),text=node('div','set-text');
  const name=node('b'),state=node('small'),acts=node('div','set-acts'),more=node('div','acc-more');
  state.setAttribute('role','status');head.dataset.row=id;more.id='acc-more-'+(++ids);more.hidden=true;
  text.append(name,state);head.append(face,text,acts);box.append(head,more);
  const fix=press('',()=>r.now.fix.run(r)),flip=press('',()=>toggle(r));
  flip.classList.add('acc-flip');flip.setAttribute('aria-controls',more.id);acts.append(fix,flip);
  let drawn='';
  r.paint=()=>{
   // Its account is gone, and the row goes in a moment.
   if(!exists(id))return;
   const f=r.now=facts(id),v=account();
   if(v.connected)r.wait='';
   else if(r.wait&&v!==r.since&&v.issue){r.wait='';r.bad='The sign-in did not finish. Try again.';r.seen=f.line;}
   // What went wrong is over once the row has something else to say.
   if(r.bad&&!r.open&&!r.busy&&r.seen!==f.line)r.bad='';
   say(name,f.name);say(state,r.busy?r.busy+'…':r.bad&&!r.open?r.bad:r.wait||f.line);
   state.classList.toggle('set-bad',!r.busy&&!!(r.bad&&!r.open||f.bad));
   const face1=JSON.stringify([f.icon,f.initial]);
   if(face1!==drawn){drawn=face1;face.replaceChildren(f.initial||roomTools.icon(art[f.icon]));}
   fix.hidden=!f.fix;fix.disabled=!!r.busy;
   if(f.fix){say(fix,f.fix.text);fix.id=f.fix.id||'';fix.setAttribute('aria-label',(f.fix.label||f.fix.text+', '+f.name));fix.classList.toggle('set-main',!!f.fix.main);}else fix.id='';
   flip.hidden=!f.more;flip.disabled=!!r.busy&&!r.open;
   say(flip,r.open?'Close':f.more||'');flip.setAttribute('aria-label',(r.open?'Close':f.more)+', '+f.name);flip.setAttribute('aria-expanded',String(r.open));
   r.inside?.paint?.();
  };
  // The next step, or the button that opens the row.
  r.focus=()=>(!fix.hidden&&!fix.disabled&&!r.open?fix:flip).focus({preventScroll:true});
  return Object.assign(r,{box,head,more,fix,flip});
 }
 // What was pressed stays under the pointer, also when a row above it closes.
 function steady(el,fn){
  const page=el.closest('#settingsPage'),y=el.getBoundingClientRect().top;fn();
  if(page&&el.isConnected)page.scrollTop+=el.getBoundingClientRect().top-y;
 }
 // What a press opened is in sight as far as it fits, below its own name.
 function reveal(r){
  const page=r.box.closest('#settingsPage');if(!page)return;
  const p=page.getBoundingClientRect(),b=r.box.getBoundingClientRect(),under=b.bottom+EDGE-p.bottom;
  if(under>0)page.scrollTop+=Math.max(0,Math.min(under,b.top-p.top-8));
 }
 function shut(r){if(!r.open)return;r.open=false;r.mode=r.note=r.bad='';r.inside?.leave?.();r.inside=null;r.more.replaceChildren();r.more.hidden=true;r.paint();}
 function toggle(r,mode=''){
  if(r.open&&!mode)return shut(r);
  steady(r.head,()=>{
   for(const other of ui.rows.values())if(other!==r)shut(other);
   r.bad='';open(r,mode);
  });
  reveal(r);
  if(mode)r.more.querySelector('input,button')?.focus({preventScroll:true});
 }
 function open(r,mode='',company=''){
  r.open=true;r.mode=mode;r.note='';r.company=company;fill(r);r.more.hidden=false;r.paint();
 }
 // Draws the inside again, after a press in it.
 function fill(r){
  r.inside?.leave?.();r.more.replaceChildren();
  const make=r.id==='chatgpt'?plan:r.id==='key'?newKey:r.id.startsWith('own:')?ownKey:program;
  r.inside=make(r,r.more);
 }
 // One place in each open row for help, for what is happening and for what went wrong. It keeps two lines free.
 function talk(r,usual){
  const p=node('p','set-about acc-say');p.setAttribute('role','status');
  p.put=()=>{say(p,r.busy?r.busy+'…':r.bad||r.note||(typeof usual==='function'?usual():usual));p.classList.toggle('set-bad',!r.busy&&!!r.bad);};
  return p;
 }
 function strip(words,...buttons){
  const box=node('div','acc-strip'),acts=node('div','set-acts');acts.append(...buttons);box.append(node('span','',words),acts);return box;
 }

 // ---- Inside ChatGPT
 function plan(r,host){
  const v=account(),bad=talk(r,WORDS.signedOut),codexBox=node('div'),list=models(r,'chatgpt');let had='';
  const again=press('Check again',()=>act(r,'Checking your sign-in',refresh),'quiet');
  const out=press('Sign out',()=>act(r,'Signing out',async()=>{subscription(await api('auth',{action:'logout'}));ui?.sync();}));
  host.append(strip(v.account_label?'Signed in as '+v.account_label:'Signed in',again,out),bad,codexBox,list.box);
  return {paint(){
   if(!account().connected)return shut(r);
   again.disabled=out.disabled=!!r.busy;bad.put();list.paint();
   const codex=snapshot()?.chatgpt.codex||{},key=JSON.stringify([codex.status,codex.message,codex.command]);
   if(key===had)return;
   had=key;codexBox.replaceChildren(...(['update','missing'].includes(codex.status)?[codexHelp(codex)]:[]));
  }};
 }
 function codexHelp(codex){
  const lines=String(codex.message||'').split('\n').map(s=>s.trim()).filter(Boolean),command=codex.command||(lines.length>1?lines.at(-1):''),box=node('div','acc-codex');
  box.append(node('p','',lines.filter(s=>s!==command).join(' ')||'Studio needs a newer Codex.'));
  if(command){
   const row=node('div','acc-strip'),copy=press('Copy',async()=>{await navigator.clipboard.writeText(command);toast('Copied.');},'','Copy the command');
   row.append(node('code','',command),copy);box.append(row);
  }
  return box;
 }

 // ---- Inside a key or an address
 function ownKey(r,host){
  const id=r.id.slice(4),own=id==='custom',here=HERE.includes(id),mate=id==='claude',p=()=>provider(id);
  const lost=()=>here&&p().state==='locked';
  const usualWords=()=>lost()&&!r.mode?'Nothing in '+p().name+' is lost. Turn it on again to go on.':mate?r.mode==='remove'?'This changes nothing in Claude Code itself. Chats that use it will ask you to choose another model.':WORDS[p().state]||(p().plan?WORDS.plan:WORDS.theirs)
   :r.mode==='remove'?own?'Chats that use it will ask you to choose another model.':here?'Ollama and its models stay on this PC. Chats that use them will ask you to choose another model.':'Chats that use '+p().name+' will ask you to choose another model.'
   :here?'No company gets your messages.':id==='openrouter'?WORDS.passes
   :own?snapshot().models.some(m=>m.provider===id&&m.abilities?.format!=='guaranteed')?'These models may sometimes answer in a form Studio cannot use.':'':WORDS.bill;
  const words=talk(r,usualWords),back=()=>{r.mode='';r.bad='';steady(r.head,()=>{fill(r);r.paint();});r.focus();},mode=m=>{r.mode=m;r.bad=r.note='';steady(r.head,()=>{fill(r);r.paint();});reveal(r);r.more.querySelector('input,button')?.focus({preventScroll:true});};
  if(r.mode==='key'){const form=keyForm(r,p,back);host.append(form.box);return {paint:form.paint,leave:form.leave};}
  let buttons;
  if(r.mode==='remove'){
   buttons=[press('Keep',back,'quiet'),press('Remove',()=>act(r,'Removing',async()=>{
    const was=usual(),bad=await run('key_remove',{provider:id});
    if(!bad){const text=moved(was);if(text)toast(text);if(mate){claude=null;asked.claude=0;}shut(r);ui?.sync();ui?.focus();if(mate)ask();}
    return bad;
   }),'danger')];
   host.append(strip(own?'Remove this address?':here?'Stop using '+p().name+' in Studio?':'Remove this key?',...buttons),words);
   return {paint(){for(const b of buttons)b.disabled=!!r.busy;words.put();}};
  }
  const v=p(),key=!v.has_key?own?'No key':'':(own?'Key':v.name+' key')+(v.last4?' ending '+String(v.last4).slice(-4):' saved'),list=models(r,id);
  buttons=[press('Check',()=>lost()?turnOn(id,r):act(r,v.has_key?'Checking the key':'Checking',()=>run('key_check',{provider:id},{known:spoken(v)})),'quiet'),
   ...(here?[]:[press(own?'Change':'Replace',()=>mode('key'),'quiet')]),press('Remove',()=>mode('remove'))];
  const top=strip(here?'Its models run on this PC':key,...buttons);let door=null;
  host.append(top,words,list.box);
  return {paint(){
   if(!p()||p().state==='empty')return;
   for(const b of buttons)b.disabled=!!r.busy;buttons[0].disabled||=p().state==='locked'&&!here;say(buttons[0],lost()?'Turn on again':'Check');buttons[0].setAttribute('aria-label',buttons[0].textContent);words.put();list.paint();
   if(!mate)return;
   say(top.firstChild,p().state==='missing'?'':p().state==='works'&&p().plan?'Answers with its own sign-in':'Runs on this PC');
   // It can come or go while the row is open. A connection that is on can always be turned off here.
   const may=linked(id)||programs?.some(x=>x.id===id);
   if(may&&!door)door=ownWindow(r,host,id);else if(!may&&door){door.leave();door.remove();door=null;}
   door?.paint();
  },leave(){door?.leave();}};
 }
 // Choose the company, paste the key, save.
 function newKey(r,host){
  const chips=node('div','set-services acc-companies'),place=node('div'),left=without();let form=null;
  chips.setAttribute('role','group');chips.setAttribute('aria-label','Whose key');
  const choose=id=>{
   r.company=id;r.bad=r.note='';form?.leave();
   for(const c of chips.children)c.setAttribute('aria-pressed',String(c.dataset.id===id));
   form=keyForm(r,()=>provider(id),()=>{shut(r);r.focus();});place.replaceChildren(form.box);r.paint();
  };
  for(const p of left){const c=button(families[p.id],p.id==='custom'?'Another address':families[p.id]+', from '+p.name,()=>{choose(p.id);reveal(r);form.box.querySelector('input').focus({preventScroll:true});},false);c.dataset.id=p.id;chips.append(c);}
  host.append(chips,place);
  if(left.some(p=>p.id===r.company))choose(r.company);
  return {paint(){for(const c of chips.children)c.disabled=!!r.busy;form?.paint();},leave(){form?.leave();}};
 }
 function keyForm(r,p,cancel){
  const id=p().id,own=id==='custom',saved=own&&p().host?(p().local?'http://':'https://')+p().host:'',box=node('form','set-form acc-form');
  const field=(label,input)=>{const row=node('label','set-field');input.setAttribute('aria-label',label);row.append(node('span','',label),input);return row;};
  const fresh=()=>{
   const f=node('input');Object.assign(f,{type:'password',autocomplete:'off',spellcheck:false,maxLength:4096,placeholder:own?'Only if it asks for one':p().has_key?'Paste the new key':'Paste it here'});
   f.setAttribute('aria-label',own?'Key, optional':p().name+' key');return f;
  };
  let secret=fresh(),address=null,wrong=false;
  const where=()=>address?.value.trim()||'';
  // Studio keeps a key only for the address it was typed for.
  const help=()=>own?p().has_key&&where()!==saved&&!secret.value?'Changing the address removes the saved key.':WORDS.address:(id==='openrouter'?WORDS.passes:WORDS.bill)+WORDS.kept;
  const words=talk(r,help);words.tabIndex=-1;const save=press('Save',()=>{},'set-main'),stop=press('Cancel',cancel,'quiet'),acts=node('div','set-acts');
  save.type='submit';save.onclick=null;acts.append(stop,save);
  const paint=()=>{
   const key=!!secret.value.trim(),to=where();
   for(const i of [secret,address])if(i)i.disabled=!!r.busy;
   stop.disabled=!!r.busy;save.disabled=!!r.busy||(own?!to||to===saved&&!key&&p().state!=='locked':!key);words.put();words.classList.toggle('set-bad',!r.busy&&(wrong||!!r.bad));
  };
  const typed=()=>{wrong=false;r.bad='';paint();};
  secret.oninput=typed;
  const secretRow=field('Key',secret);secret.setAttribute('aria-label',own?'Key, optional':p().name+' key');
  if(own){
   address=node('input');Object.assign(address,{type:'text',inputMode:'url',autocomplete:'off',spellcheck:false,maxLength:512,value:saved,placeholder:'http://127.0.0.1:1234/v1'});
   address.oninput=typed;box.append(field('Address',address));
  }
  box.append(secretRow,words,acts);
  // The field is emptied and thrown away before anything else happens, with its undo history.
  const empty=()=>{const old=secret;old.value='';secret=fresh();secret.oninput=typed;old.replaceWith(secret);};
  box.onsubmit=e=>{
   e.preventDefault();if(r.busy||save.disabled)return;
   if(own&&!allowed(where())){wrong=true;paint();address.focus();return;}
   const args={provider:id,secret:secret.value.trim()};if(own)args.address=where();
   const known=hostOf(args.address),was=usual(),held=box.contains(document.activeElement);empty();
   // So that Escape still leaves this form, and the next key goes into the field.
   if(held)words.focus({preventScroll:true});
   act(r,own?'Checking the address':'Checking the key with '+p().name,async()=>{
    const bad=await run('key_set',args,{instead:WORDS.unsaved,known,secret:true});args.secret='';
    if(bad)return bad;
    arrive(r,'own:'+id,moved(was));
   }).then(()=>{if(held&&box.isConnected&&(nowhere()||document.activeElement===words))secret.focus({preventScroll:true});});
  };
  return {box,paint,leave(){secret.value='';}};
 }
 function allowed(text){
  let u;try{u=new URL(text);}catch{return false;}
  return !/[?#@\\\s]/.test(text)&&(u.protocol==='https:'||u.protocol==='http:'&&(u.hostname==='127.0.0.1'||u.hostname==='[::1]'));
 }

 // ---- Inside a program: it may work in Studio from its own window
 function program(r,host){
  const id=r.id,key=keyOf[id],about=node('div','acc-strip'),text=node('span'),toKey=press('Use a key',()=>{const p=provider(key);if(p&&p.state!=='empty')ui.show('own:'+key);else ui.show('key','',key);},'','Use a key for '+(families[key]||''));
  const words=talk(r,'');
  if(id!=='apps'){about.append(text,...(key?[toKey]:[]));host.append(about,words);}
  const door=ownWindow(r,host,id);
  const sentence=()=>{
   if(id==='codex')return 'The chat reaches ChatGPT through Codex.';
   // Without the list of accounts nobody knows.
   if(id==='claude'&&!snapshot()?.providers.length)return '';
   if(id==='claude'&&mayAnswer())return 'It can answer in the chat with the sign-in it has. A key works too.';
   if(id==='claude'&&provider(id))return 'The chat cannot use it the way it is installed here. A key works.';
   return key?r.now.name+' does not answer in the chat. A key does.':r.now.name+' keeps its own sign-in and does not answer in the chat.';
  };
  return {leave:door.leave,paint(){door.paint();words.put();words.hidden=!r.bad;const s=sentence();say(text,s);about.hidden=!s;}};
 }
 // The switch has its own line for what went wrong with it.
 function ownWindow(r,host,id){
  let wrong='';
  const flag=roomTools.flag(false,async on=>{
   wrong='';if(on)holder=id;
   try{await studioMcp.turn(on);}catch(e){wrong=plain(e,WORDS.failed);}finally{r.paint();}
  });
  const row=node('label','acc-strip acc-switch'),words=node('div','set-text'),note=node('small'),view=node('div','acc-view');
  flag.setAttribute('aria-label','May work in Studio from its own window');words.append(node('b','','May work in Studio from its own window'),note);row.append(words,flag);
  host.append(row,view);
  let made=null,left=false;
  studioMcp.mount(view,()=>ui?.paint()).then(v=>{made=v;if(left)v.unmount();r.paint();}).catch(e=>{wrong=plain(e,WORDS.failed);r.paint();});
  return {
   paint(){
    const now=session(),other=!!now.status&&holder!==id;
    flag.checked=!!now.status&&!other;flag.disabled=other;
    say(note,wrong||(other?(holder==='apps'?'Another app':facts(holder).name)+' is using this now. Only one app can at a time.':'You see a code first, and you can turn this off at any time.'));note.classList.toggle('set-bad',!!wrong);
   },
   leave(){left=true;made?.unmount();},
   remove(){const held=[row,view].some(n=>n.contains(document.activeElement));row.remove();view.remove();if(held)r.focus();}
  };
 }

 // ---- The models of one account
 function models(r,from){
  const mine=from==='chatgpt',unread=()=>mine&&snapshot()?.chatgpt.models_from==='starting';
  let reading=unread();if(reading)modelDesk.probe().then(()=>{reading=false;if(!box.isConnected)return;r.paint();if(unread())shown();});
  const box=node('div','acc-models'),list=node('div','acc-list'),wanted=new Map();
  const all=()=>(snapshot()?.models||[]).filter(m=>mine?m.source==='plan':m.provider===from);
  const flagOf=(m,name)=>wanted.get(name+m.id)?.value??(name==='on'?m.on!==false:!!m.favorite);
  const title=node('b'),head=node('div','acc-strip'),find=node('input','acc-find'),rest=press('',()=>{every=!every;find.value='';shown();if(every&&!find.hidden)find.focus({preventScroll:true});},'quiet acc-all');
  let order=null,every=false,rows=new Map();
  Object.assign(find,{type:'search',placeholder:'Find a model',autocomplete:'off',spellcheck:false});find.setAttribute('aria-label','Find a model');find.oninput=()=>shown();
  head.append(title,find);box.append(head,list,rest);
  // Shown at once, and put back if the program refuses.
  async function mark(m,name,value){
   const key=name+m.id,own={value},was=usual();wanted.set(key,own);r.bad=r.note='';r.paint();
   const bad=await prefs({[name]:{[m.id]:value}});
   if(wanted.get(key)===own)wanted.delete(key);
   r.bad=bad;if(!bad)r.note=moved(was);if(r.box.isConnected)r.paint();
  }
  function make(m){
   const line=node('div','acc-model'),text=node('div','set-text'),name=node('b','',m.name),small=node('small'),star=button('','Favorite: '+m.name,()=>mark(m,'favorite',!flagOf(m,'favorite')),false);
   name.title=m.name;star.className='acc-star';star.append(roomTools.icon(art.star));text.append(name,small);line.append(text,star);
   let on=null;if(!mine){on=roomTools.flag(true,v=>mark(m,'on',v));on.setAttribute('aria-label','Use '+m.name+' in the chat');line.append(on);}
   return {line,small,star,on};
  }
  function shown(){
   const now=all(),by=new Map(now.map(m=>[m.id,m])),q=find.value.trim().toLowerCase(),few=order.length<=FEW+SPARE;
   const visible=(every||few?order:order.slice(0,FEW)).filter(id=>by.has(id)&&(by.get(id).name+' '+id).toLowerCase().includes(q));
   rows=new Map(visible.map(id=>[id,make(by.get(id))]));list.replaceChildren(...[...rows.values()].map(x=>x.line));
   if(!visible.length)list.append(node('p','set-about',q?'No model with that name.':unread()?reading?'':'Studio could not read them. Press Check again.':'No models found.'));
   rest.hidden=few;say(rest,every?'Show fewer':'Show all '+order.length+' models');rest.setAttribute('aria-label',rest.textContent);
   find.hidden=!every||order.length<SEARCH_FROM;list.classList.toggle('long',every&&order.length>FEW*2);states();
  }
  function states(){
   const now=all(),on=now.filter(m=>flagOf(m,'on')).length;
   box.hidden=mine?snapshot()?.chatgpt.codex?.status==='missing'&&!now.length:!now.length&&provider(from)?.state!=='works';
   say(title,reading&&unread()?'Reading the models in your plan':mine||!now.length?'Models':on+' of '+now.length+' in the chat');
   for(const m of now){
    const x=rows.get(m.id);if(!x)continue;
    const used=flagOf(m,'on'),star=flagOf(m,'favorite'),off=m.available===false;
    if(x.on)x.on.checked=used;
    say(x.small,off?plain(m.notice,'Not available now').split(/[:\n]/)[0]:mine?m.description||'':'');
    x.line.classList.toggle('off',off);x.star.disabled=!mine&&!used;x.star.setAttribute('aria-pressed',String(star));x.star.title=star?'Remove from favorites':'Add to favorites';
   }
  }
  return {box,paint(){
   // Used ones first, then the company's order. It stays as it is while the row is open.
   const now=all();
   if(order&&order.length===now.length&&now.every(m=>order.includes(m.id)))return states();
   const lead=m=>!mine&&flagOf(m,'on')||flagOf(m,'favorite');order=[...now.filter(lead),...now.filter(m=>!lead(m))].map(m=>m.id);shown();
  }};
 }

 // ---- The page
 const titles={yours:'Your accounts',found:'Found on this PC',add:'Add'};
 function mount(host,want){
  const rows=new Map(),groups={},root=node('div','acc'),none=node('p','set-about','No account yet. Editing, recording and live work without one.');
  // Nothing on the page may move when the list of programs comes late, so then it stands last and only grows.
  const late=native&&!programs;
  for(const name of !late?['yours','found','add']:['yours','add','found']){
   const box=node('section','set-group'),card=node('div','set-card');box.append(node('h3','',titles[name]),card);
   if(name==='yours')box.append(none);
   groups[name]={box,card};root.append(box);
  }
  if(!native)root.append(node('p','set-about','Keys and the programs on this PC can be used in the Studio app.'));
  let laid='',seen=[],came=null;
  const row=id=>{if(!rows.has(id))rows.set(id,makeRow(id));return rows.get(id);};
  function arrange(){
   const next=layout();
   // Its row is gone and the connection is not: it can be turned off at “Another app”.
   if(!Object.values(next).flat().some(id=>id===holder||id==='own:'+holder))holder='apps';
   if(late){const had=[...groups.found.card.children].map(n=>n.firstChild.dataset.row).filter(id=>next.found.includes(id));next.found=[...had,...next.found.filter(id=>!had.includes(id))];}
   const key=JSON.stringify(next);if(key===laid)return;
   laid=key;
   const at=[...rows.values()].find(r=>r.open)||[...rows.values()].find(r=>r.box.contains(document.activeElement)),put=()=>{
    for(const [name,ids] of Object.entries(next)){
     const {box,card}=groups[name],wanted=ids.map(id=>row(id).box);
     for(const n of [...card.children])if(!wanted.includes(n))n.remove();
     wanted.forEach((n,i)=>{if(card.children[i]!==n)card.insertBefore(n,card.children[i]||null);});
     card.hidden=!ids.length;box.hidden=!ids.length&&name!=='yours';
    }
    none.hidden=!!next.yours.length;
    const all=Object.values(next).flat();
    for(const [id,r] of rows)if(!all.includes(id)){shut(r);rows.delete(id);}
   };
   if(at?.box.isConnected)steady(at.head,put);else put();
  }
  const paint=()=>{for(const r of rows.values())if(r.box.isConnected)r.paint();};
  // Settings asks a few times a second. Only something new is drawn.
  function sync(){
   if(!root.isConnected)return;
   const now=[state.subscription,snapshot(),programs,claude,ollama,session().status];
   if(now.every((v,i)=>v===seen[i]))return;
   seen=now;arrange();paint();
  }
  // Goes to one row and opens it, if there is anything to open.
  function show(id,note='',company=''){
   const r=rows.get(id);if(!r)return;
   for(const other of rows.values())if(other!==r)shut(other);
   if(r.now.more&&!r.open)open(r,'',company);
   if(note){r.note=note;r.paint();}
   r.head.scrollIntoView({block:'center'});if(r.open)reveal(r);r.head.classList.add('found');setTimeout(()=>r.head.classList.remove('found'),1600);
   if(company)r.more.querySelector('input')?.focus({preventScroll:true});else r.focus();
  }
  // Escape leaves the innermost thing first. A row that a link opened does not hold the person here, until they
  // press or type something in it.
  for(const kind of ['click','input'])root.addEventListener(kind,()=>{came=null;},true);
  function back(){
   const r=[...rows.values()].find(r=>r.open);if(!r||r===came)return false;
   const find=r.more.querySelector('.acc-find');
   if(find?.value){find.value='';find.oninput();}
   else if(r.mode&&!r.busy){r.mode=r.bad='';fill(r);r.paint();r.focus();}
   else{shut(r);r.focus();}
   return true;
  }
  const me=ui={rows,sync,paint,show,focus:()=>(rows.get('chatgpt')?.fix.hidden===false?rows.get('chatgpt'):[...rows.values()][0])?.focus()};
  host.append(root);sync();
  const first=rows.get(want);if(first?.now.more)came=first;
  // Settings scrolls to the row in this same step. The rest of it is brought into view right after.
  if(first?.now.more){open(first);queueMicrotask(()=>first.open&&reveal(first));}
  Promise.all([programs||look(),snapshot()||modelDesk.read().then(()=>me===ui&&sync())]).then(()=>me===ui&&ask());
  return {sync,back,unmount(){for(const r of rows.values())shut(r);if(ui===me)ui=null;}};
 }
 // What the search of Settings finds here. "Connected apps" is what this used to be called.
 const finds=()=>{
  const all=Object.values(layout()).flat(),name=id=>facts(id).name;
  return [...all.filter(id=>id!=='apps').map(id=>({id,title:name(id),words:id==='chatgpt'?'sign in out login account openai plan subscription codex':id==='key'?'own api key claude anthropic gemini google openai grok xai openrouter models provider address':id==='claude'||id==='own:claude'?'claude anthropic plan subscription models program connected apps':'models program connected apps'})),
   ...(all.includes('apps')?[{id:'apps',title:'Connected apps',words:'another app mcp codex agents external control permission'}]:[])];
 };
 return {mount,look,finds};
})();
