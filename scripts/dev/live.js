// Added to the pages of LogicCut Studio Dev by scripts/dev/server.py.
// Never part of a release: it lives outside studio-ui.
(()=>{'use strict';
 const native=window.__TAURI_INTERNALS__?.invoke,panel=new URLSearchParams(location.search).has('panel');
 const el=(tag,text='')=>{const n=document.createElement(tag);n.textContent=text;return n;};
 let wanted=false,build='',fault='',crash='',note='',pages=null,looking=false,going=false,typed=0,down=false,line=null;
 let renews=false,skipped='',touched=performance.now();
 const edited=new Set();

 // ---- What must not be interrupted
 // These names belong to the app's own scripts. A broken page may not have them.
 const from=read=>{try{return read();}catch{return undefined;}};
 const editable=n=>n instanceof HTMLElement&&(n.isContentEditable||n.matches('textarea,input:not([type=button],[type=submit],[type=checkbox],[type=radio],[type=range],[type=color])'));
 addEventListener('input',e=>{if(e.isTrusted&&editable(e.target)){typed=performance.now();edited.add(e.target);}},true);
 addEventListener('keydown',e=>{if(e.isTrusted&&editable(e.target))typed=performance.now();},true);
 addEventListener('pointerdown',()=>{down=true;},true);
 for(const name of ['pointerup','pointercancel','dragend','blur'])addEventListener(name,e=>{if(name!=='blur'||e.target===window)down=false;},true);
 for(const name of ['pointerdown','pointermove','keydown','wheel'])addEventListener(name,e=>{if(e.isTrusted)touched=performance.now();},{capture:true,passive:true});
 function writing(){
  if(typed&&performance.now()-typed<4000)return true;
  const now=document.activeElement;
  for(const n of edited){
   const text=n.isContentEditable?n.textContent:n.value;
   if(!n.isConnected||!text){edited.delete(n);continue;}
   // A chat message comes back by itself. Other words in the field in use or in an open form would be lost.
   if(n.id!=='chatPrompt'&&(n===now||n.closest('dialog[open]')))return true;
  }
  return false;
 }
 const soon=(work,ms=4000)=>Promise.race([work,new Promise((_,no)=>setTimeout(()=>no(Error('slow')),ms))]);
 const running=j=>['queued','running'].includes(j?.status);
 const TYPING='you finish typing',DIALOG='you close this window',PLAYING='the clip stops';
 const light=[TYPING,DIALOG,PLAYING]; // Nothing is lost on air when the person wants it now.
 // Returns what the page is waiting for, or ''. Ask the program itself too,
 // because the page may be a moment behind.
 async function busy(){
  if(down)return 'you let go of the mouse';
  if(from(()=>state.streaming||liveDesk.starting()||liveDesk.countdownState()))return 'the stream ends';
  if(from(()=>state.studio.recording.active||state.studio.recording.finalize_pending))return 'recording stops';
  if(from(()=>state.replay||state.studio.studio.status.virtual_cam.active))return 'the output stops';
  if(from(()=>toolDesk.jobs().some(running)))return 'the running job ends';
  if(from(()=>$('sendChat').disabled&&!$('stopChat').hidden))return 'the reply ends';
  if(from(()=>projectDesk.loading()||projectDesk.switching()||projectDesk.leaving()))return 'the project is open';
  if(native&&!panel){
   try{
    const now=await soon(native('studio_phase6',{op:'preview',args:{}})),out=now?.studio?.status||{};
    if(now?.recording?.active||now?.recording?.finalize_pending)return 'recording stops';
    if(out.stream?.active)return 'the stream ends';
    if(out.virtual_cam?.active||out.replay_buffer?.active)return 'the output stops';
    if((await soon(native('studio_movie',{action:'watch',args:{}})))?.jobs?.some(running))return 'the export ends';
   }catch{return 'Studio answers';}
  }
  if(document.querySelector('dialog[open]')||from(()=>!$('modalBackdrop').hidden))return DIALOG;
  if([...document.querySelectorAll('video,audio')].some(m=>!m.paused&&!m.ended&&!m.loop&&m.currentTime>0))return PLAYING;
  return writing()?TYPING:'';
 }

 // ---- What a reload would forget
 // The chats, the words being typed, the open Settings section and how far lists were scrolled.
 // The place in Studio and the project are kept by Studio itself.
 const KEEP='logiccut.dev.keep';
 function keep(){
  if(panel)return;
  const data=from(()=>{
   const prompt=$('chatPrompt');
   return {
    at:Date.now(),open:conversations.indexOf(activeChat),
    chats:conversations.map(c=>{
     const now=c===activeChat,rows=[...(now?$('chatThread'):c.messages).children].map(r=>r._entry).filter(Boolean);
     return {title:c.title,include:c.include,recent:c.recent,draft:now?prompt.value:c.draft,context:now?state.context:c.context,
      model:now?from(()=>$('aiModel').value):c.model,choice:now?from(()=>modelDesk.choice())??c.choice:c.choice,
      // The way back of a change lives in this page only, so its button can't come along.
      lines:rows.map(r=>r.meta?.record?{...r,meta:{...r.meta,record:undefined}}:r)};
    }),
    full:!!from(()=>studioSidebar.isFull()),
    settings:from(()=>settingsPage.isOpen())&&document.querySelector('[data-section][aria-current=page]')?.dataset.section||'',
    scrolled:[...document.querySelectorAll('[id]')].filter(n=>n.scrollTop>0).map(n=>[n.id,n.scrollTop]),
    caret:document.activeElement===prompt?[prompt.selectionStart,prompt.selectionEnd]:null
   };
  });
  if(data)try{localStorage.setItem(KEEP,JSON.stringify(data));}catch{}
 }
 function draw(l){
  if(l.steps)chatUI.steps(l.key,l.steps);
  else if(l.notice!==undefined)$('chatThread').append(chatUI.noticeCard(l.notice,l.boxed));
  else if(l.role)chatUI.message(l.role,l.text,l.context,l.meta);
 }
 function chatsBack(data){
  const prompt=$('chatPrompt'),first=activeChat;
  // Somebody was faster. What they wrote stays.
  if(!data.chats?.length||conversations.length>1||$('chatThread').childElementCount||prompt.value||$('sendChat').disabled)return;
  const made=data.chats.map(k=>{
   const c=conversation();
   for(const name of ['title','draft','include','recent','model','choice','context'])if(k[name]!=null)c[name]=k[name];
   return c;
  });
  conversations.push(...made);
  made.forEach((c,i)=>{switchConversation(c);for(const l of data.chats[i].lines)from(()=>draw(l));});
  conversations.splice(conversations.indexOf(first),1);
  switchConversation(made[data.open]||made[0]);
  from(()=>panels.syncChat(true));from(()=>studioSidebar.chats());
  if(data.caret){prompt.focus();prompt.setSelectionRange(...data.caret);}else document.activeElement?.blur?.();
 }
 async function bringBack(){
  const data=from(()=>JSON.parse(localStorage.getItem(KEEP)));
  if(panel||!data)return;
  if(Date.now()-data.at>15*60000)return localStorage.removeItem(KEEP);
  const until=performance.now()+90000,rest=ms=>new Promise(done=>setTimeout(done,ms));
  while(!(window.studio&&from(()=>state.settings&&!projectDesk.loading()))){
   if(crash||performance.now()>until)return;
   await rest(30);
  }
  from(()=>chatsBack(data));
  localStorage.removeItem(KEEP);
  if(data.settings)from(()=>settingsPage.open(data.settings));
  else if(data.full&&!from(()=>$('aiPanel').hidden))from(()=>studioSidebar.fullScreen(true));
  await rest(120);
  for(const [id,top] of data.scrolled||[]){const n=document.getElementById(id);if(n&&!n.scrollTop)n.scrollTop=top;}
 }

 // ---- The one line on screen
 function show(text,...buttons){
  if(!text){line?.remove();line=null;return;}
  if(!line){
   line=el('div');line.id='devLine';line.setAttribute('role','status');
   Object.assign(line.style,{position:'fixed',right:'12px',bottom:'36px',zIndex:2147483647,display:'flex',alignItems:'center',gap:'8px',maxWidth:'min(560px,calc(100vw - 24px))',
    padding:'6px 8px 6px 10px',font:'12px/18px Inter,system-ui,sans-serif',color:'#ececec',background:'#262626',border:'1px solid #444',borderRadius:'8px'});
  }
  // An open dialog covers everything outside it.
  const home=[...document.querySelectorAll('dialog[open]')].at(-1)||document.body||document.documentElement;
  if(line.parentNode!==home)home.append(line);
  const key=[text,...buttons.map(b=>b[0])].join('|');
  if(line.dataset.key===key)return;
  line.dataset.key=key;line.replaceChildren(el('span',text));
  for(const [name,act] of buttons){
   const b=el('button',name);b.type='button';b.onclick=act;
   Object.assign(b.style,{font:'inherit',color:'inherit',background:'#383838',border:'0',borderRadius:'6px',padding:'2px 8px',height:'24px',flex:'none'});
   line.append(b);
  }
 }
 const quit=()=>native('studio_window_close',{discard:true}).catch(()=>{});
 async function reload(){
  if(going)return;going=true;
  try{if(!panel&&from(()=>projectDesk.summary()))await soon(projectDesk.flush(),8000);}
  catch{going=false;show('Update ready. Your project could not be saved yet.',['Try again',look]);return;}
  keep();location.reload();
 }
 // The new build goes in while Studio is closed. It closes the way the person would close it, so the project is saved.
 const ask=name=>soon(fetch('/__dev/'+name,{method:'POST',headers:{'X-Studio-Dev':'1'}})).then(r=>{if(!r.ok)throw Error('refused');});
 async function renew(){
  if(going)return;going=true;keep();show('Opening the new version…');
  try{
   await ask('again');
   if(from(()=>projectDesk.close))await projectDesk.close();else await quit();
  }catch{}
  // Still here a moment later: Studio did not close, and it has said why.
  setTimeout(()=>{going=false;skipped=build;ask('stay').catch(()=>{});look();},8000);
 }
 async function look(){
  if(looking||going)return;looking=true;
  try{
   if(fault)return show('Waiting for a repair. '+fault);
   if(wanted){
    // A page that never finished opening holds nothing to lose.
    const why=crash&&!window.studio?'':await busy();
    if(!why)return await reload();
    return show('Update ready. It loads when '+why+'.',...(light.includes(why)?[['Load now',reload]]:[]));
   }
   if(crash)return show('This page has an error. '+crash,...(native&&!panel?[['Close Studio Dev',quit]]:[]));
   if(note)return show(note,['OK',()=>{note='';look();}]);
   if(build&&build!==skipped&&native&&!panel){
    const later=['Not now',()=>{skipped=build;look();}];
    if(!renews)return show('A new version is ready. Close Studio Dev and open it once to use it.',later);
    const why=await busy();
    if(!why&&performance.now()-touched>10000)return await renew();
    return show('New version ready. It opens '+(why?'when '+why:'by itself when you pause for a moment')+'.',...(!why||light.includes(why)?[['Open now',renew]]:[]),later);
   }
   show('');
  }finally{looking=false;}
 }

 // ---- Changes
 // The new sheet goes in beside the old one, so the page never blinks and the
 // order of the styles stays the same.
 function style(files){
  for(const name of files){
   const old=[...document.querySelectorAll('link[rel=stylesheet]')].filter(n=>new URL(n.href).pathname==='/'+name);
   if(!old.length)continue;
   const next=old[0].cloneNode();next.href='/'+name+'?'+Date.now();
   next.onload=()=>{for(const n of old)n.remove();window.dispatchEvent(new Event('resize'));};
   next.onerror=()=>next.remove();
   old.at(-1).after(next);
  }
 }
 function heard(event){
  // A page that waits for its reload keeps its own styles. The new ones come with the new scripts.
  if(event.type==='style')return wanted?undefined:style(event.files);
  if(event.type==='hello'){
   // After a lost connection, a different number means changes were missed.
   if(pages!==null&&pages!==event.pages)wanted=true;
   pages=event.pages;build=event.build||'';fault=event.fault||'';renews=!!event.renews;note=event.note||note;
  }
  if(event.type==='pages'){pages=event.pages;wanted=true;fault='';}
  if(event.type==='fault')fault=event.text;
  if(event.type==='build')build=event.build;
  look();
 }
 addEventListener('error',e=>{
  if(window.studio||!e.filename)return;
  crash=`${e.filename.split('/').pop().split('?')[0]}, line ${e.lineno}: ${e.message}`;look();
 });
 const changes=new EventSource('/__dev/changes');
 changes.onmessage=e=>heard(JSON.parse(e.data));
 addEventListener('pagehide',()=>changes.close());
 setInterval(()=>{if(wanted||line||build&&build!==skipped)look();},1000);
 addEventListener('DOMContentLoaded',()=>{bringBack();});
})();
