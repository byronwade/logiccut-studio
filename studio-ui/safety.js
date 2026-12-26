'use strict';
// Recovery and consent live outside the Program picture. Errors never
// require closing the editor or interrupting an active broadcast.
const studioSafety=(()=>{
 let lastFailure='',health={},warningKey='',queue=Promise.resolve();
 const folderIcon='M3 6h7l2 2h9v11H3zM3 6V4h7l2 2h7v2';
 const warningIcon='M12 3 2 20h20L12 3zm0 6v5m0 2v1';
 const personIcon='M8 8a4 4 0 1 0 8 0 4 4 0 1 0-8 0M4 21a8 7 0 0 1 16 0';
 const btn=(text,fn,icon=null,style='')=>roomTools.action(text,text,icon,fn,style);
 const folder=(place='library')=>native('studio_show_storage',{place});
 function actionFlag(id,text,run,mark=warningIcon){
  if(panels.mode||!$('backendStatus'))return;
  let b=$(id);
  if(!text){b?.remove();return;}
  if(!b){
   b=btn(text,run,mark,'safety-flag');
   b.id=id;$('backendStatus').after(b);
  }
  b.querySelector('.action-label').textContent=text;
  b.setAttribute('aria-label',text);b.title=text;
 }
 function card(id,title,message,buttons){
  $(id)?.remove();
  let stack=$('safetyNotices');
  if(!stack){
   stack=node('div');stack.id='safetyNotices';document.body.append(stack);
  }
  const panel=node('section','safety-card'),head=node('div','safety-heading'),actions=node('div','safety-actions');
  panel.id=id;panel.setAttribute('role','alert');
  const dismiss=roomTools.action('','Dismiss '+title,'M6 6l12 12m0-12L6 18',()=>panel.remove(),'safety-dismiss');
  head.append(roomTools.icon(warningIcon),node('strong','',title),dismiss);
  actions.append(...buttons);
  panel.append(head,node('p','',message),actions);stack.prepend(panel);
 }
 function recording(rec){
  if(panels.mode)return;
  if(!rec?.error){
   if(lastFailure){
    $('recordingNotice')?.remove();actionFlag('recordingIssue');
    lastFailure='';
   }
   return;
  }
  const key=JSON.stringify([rec.started_utc,rec.finalize_pending,rec.error]);
  if(lastFailure===key)return;
  lastFailure=key;
  const pending=!!rec.finalize_pending;
  const title=pending?'Finish recording':'Recording interrupted';
  const file=baseName(rec.config?.output_path||'');
  const details=String(rec.error)+(file?' · '+file:'');
  const show=()=>{
   const buttons=[];
   if(native)buttons.push(btn('Open recordings',()=>folder('recordings'),folderIcon));
   if(pending)buttons.push(btn('Retry Stop',toggleRecord,null,'commit'));
   card('recordingNotice',title,details,buttons);
  };
  actionFlag('recordingIssue',title,()=>{if(lastFailure){lastFailure='';recording(state.studio?.recording);}});
  show();
 }
 // Notes describe files that stayed in an earlier version. Once read, they
 // wait under Local files instead of asking for attention again.
 const notesKey='logiccut.library.notes';
 const seen=notes=>{try{return localStorage.getItem(notesKey)===JSON.stringify(notes);}catch{return false;}};
 function storage(value,announce=false){
  if(!value)return;
  health=value;
  const settings=!!health.settings,targets=!!health.destinations,migration=health.migration||{};
  const noted=migration.notes?.length&&!seen(migration.notes);
  const problems=settings||targets||!!migration.warnings?.length||noted;
  const key=JSON.stringify([health.settings,health.destinations,migration.warnings,migration.notes]);
  if(!problems){actionFlag('storageIssue');$('storageNotice')?.remove();return;}
  actionFlag('storageIssue',settings&&targets?'Settings and keys protected':settings?'Settings read-only':targets?'Destinations unavailable':'Check library',files);
  if(announce&&!panels.mode&&warningKey!==key){
   warningKey=key;
   const which=settings&&targets?'settings and stream destinations':settings?'settings':targets?'stream destinations':'previous library';
   card('storageNotice','Check your '+which,
    settings&&targets?'Studio left both files untouched. Preferences are temporary and stream settings are locked.':
    settings?'Preferences apply for this session only. Studio left the original file untouched.':
    targets?'Studio can’t read your destinations. Streaming changes are paused to protect the saved keys.':
    migration.warnings?.length?'Some files need attention. They remain in the original folder.':'Studio has a note about files from an earlier version.',[btn('See files',files,null,'commit')]);
  }
 }
 async function refreshHealth(){
  const value=await api('storage_status');
  storage(value,true);
  if(value?.destinations)renderDestinations(await api('destinations'));
 }
 const files=()=>settingsPage.open('files');
 // Notes about an earlier version ask for attention only until they were on screen.
 function noted(value){
  const notes=value?.migration?.notes||[];
  if(notes.length)try{localStorage.setItem(notesKey,JSON.stringify(notes));}catch{}
  $('storageNotice')?.remove();storage(value);
 }
 // Serialize preference writes so the last layout before Quit wins. Failed
 // writes never prevent saving projects or force an invalid file replacement.
 function preferences(){
  if(panels.mode||health.settings||!state.settings)return queue;
  const next=structuredClone(state.settings);
  queue=queue.then(async()=>{
   if(health.settings)return;
   try{await api('settings',next);}
   catch(e){
    try{await refreshHealth();}catch{}
    if(!health.settings)throw e;
   }
  },()=>{}); // A rejected write is handled by the caller, never a stuck queue.
  const result=queue;
  queue=result.catch(()=>{});
  return result;
 }
 // Say plainly what leaves this computer, before the first message does.
 const noticeText='Read what the assistant sends before your first message.';
 const noticeDue=e=>(e?.message||String(e))===noticeText;
 // Says who gets the message, for the model it is sent with.
 function noticeBody(model){
  const box=node('div','assistant-notice'),to=modelDesk.receiver(model),why=', so the chat can find what you mean:';
  const first=to.kind==='plan'?'Studio sends this to OpenAI through your ChatGPT account'
   :to.kind==='here'?'Studio gives this to '+(to.id==='custom'?'the program at '+to.name:to.name)+' on this PC'
   :to.kind==='program'?'Studio gives this to '+to.name+' on this PC, which sends it to '+(to.plan?'Anthropic':'the service it is set up for')
   :to.kind==='key'?'Studio sends this to '+to.name+' with your own key':'Studio sends this to '+to.name;
  const list=node('ul');
  for(const line of ['Your message, and recent messages of this chat while “Remember this conversation” is on',
   'The names, positions and styles of your scenes and layers, and the text on them',
   'Your audio channels, and details of the clip, movie, animation or 3D set you have open'])list.append(node('li','',line));
  box.append(node('p','',first+why),list,
   // Whoever uses it has to know that its facts can be wrong. Its maker asks for that too.
   ...(to.kind==='program'?[node('p','',(to.plan?'Messages count toward your '+to.plan+' plan. If you turned on usage credits there, messages over the limit are charged.':'Studio cannot see which plan or key '+to.name+' uses here. Look there to see who pays for each message.')+' Answers can be wrong, so check facts before you use them.')]:[]),
   ...(to.kind==='key'?[node('p','',to.id==='openrouter'?'OpenRouter passes it to the company that runs the model, and bills you for it.':to.name+' bills you for each message.')]:[]),
   node('p','muted','Camera and microphone names go along only when your message is about them or sound. Video, recordings, folder names and stream keys stay on this PC.'));
  return box;
 }
 // The chat can have a window of its own, which shows a text that is sent to it under this name.
 const everywhere=text=>{toast(text);if(panels.has('chat'))panels.post('mic-said',{text},'chat');};
 async function acknowledge(model,to=modelDesk.receiver(model),tell=everywhere){
  if(to.id){
   let bad='';
   // With what was read about who pays. When that has changed meanwhile, the program asks again.
   try{const v=await native('studio_models',{op:'notice_read',args:{provider:to.id,...(to.kind==='program'&&{plan:to.plan})}});modelDesk.got(v);bad=v.problem;}catch(e){bad=e?.message||String(e);} // As below.
   // A program gets nothing before this is saved. A new payer is named when the words come again, anything else here.
   if(bad&&to.kind==='program'&&modelDesk.receiver(model).key===to.key)tell(bad);
   return;
  }
  state.settings.assistantNotice=1;
  try{await preferences();}catch{} // This message still goes. Studio asks again next time.
 }
 // The Enter that sent the message can still be down, or pressed twice. It
 // must not also approve a notice that nobody has had time to read.
 function readFirst(box,send){
  send.disabled=true;
  let timer=0;
  const wait=()=>{clearTimeout(timer);timer=setTimeout(()=>{
   if(!enterHeld)send.disabled=false;else wait();
  },700);};
  box.addEventListener('keydown',e=>{if(e.key==='Enter'&&(e.repeat||send.disabled))e.preventDefault();});
  wait();
 }
 let enterHeld=false;
 addEventListener('keydown',e=>{if(e.key==='Enter')enterHeld=true;},true);
 addEventListener('keyup',e=>{if(e.key==='Enter')enterHeld=false;},true);
 addEventListener('blur',()=>{enterHeld=false;});
 // A native dialog keeps focus inside and leaves an open editor untouched.
 function notice(ask=false,model=undefined){
  return new Promise(done=>{
   const box=node('dialog','modal notice-dialog'),row=node('div','safety-actions');
   const title=node('h2','','What the chat sends');title.id='noticeTitle';title.tabIndex=-1;
   box.setAttribute('aria-labelledby','noticeTitle');
   let to=modelDesk.receiver(model),words=noticeBody(model);const wrong=node('p','danger');wrong.setAttribute('role','alert');
   const finish=async yes=>{
    wrong.textContent='';
    if(yes){
     await acknowledge(model,to,text=>{wrong.textContent=text;});
     const now=modelDesk.receiver(model);
     // Somebody else pays by now. That has to be read first.
     if(to.kind==='program'&&now.key!==to.key){to=now;const next=noticeBody(model);words.replaceWith(next);words=next;readFirst(box,row.lastChild);title.focus();return;}
     if(wrong.textContent)return;
    }
    box.close();box.remove();done(yes);
   };
   if(ask)row.append(btn('Not now',()=>finish(false)),btn('Send',()=>finish(true),null,'commit'));
   else row.append(btn('Done',()=>finish(false)));
   box.append(title,words,wrong,row);document.body.append(box);
   box.oncancel=e=>{e.preventDefault();finish(false);};
   box.onkeydown=e=>e.stopPropagation();
   if(ask)readFirst(box,row.lastChild);
   box.showModal();(ask?title:row.lastChild).focus();
  });
 }
 async function chooseProcessing(){
  const v=await native('studio_choose_processing');
  if(!v)return null;
  state.settings.processingFolder=v.path;logiccutHealth(v);
  toast(v.available?'Processing tools ready':'Folder saved. Studio can’t start its tools yet.');
  return v;
 }
 return {noticeDue,noticeBody,readFirst,notice,acknowledge,chooseProcessing,flag:actionFlag,recording,storage,noted,preferences,refreshHealth,settingsReadOnly:()=>!!health.settings};
})();
// A change that couldn't be saved stays here with the value it was made from
// until it is retried or discarded. Detached windows report theirs, so closing
// one never loses a change. Studio refuses a retry over a newer value.
const unsavedEdits=(()=>{
 const list=new Map(),editors=new Map(),adopting=new Set();
 let sheet=null;
 const names={local_file:'Media file',file:'Image file',url:'Web address',hw_decode:'Hardware decoding',ink:'Text color',base:'Background color',markup:'HTML',css:'CSS',fps:'Frames per second'};
 const label=k=>names[k]||k.replace(/_/g,' ').replace(/([a-z])([A-Z])/g,(_,a,b)=>a+' '+b.toLowerCase()).replace(/^./,c=>c.toUpperCase());
 const text=(k,v)=>typeof v==='boolean'?(v?'On':'Off'):k==='color'&&typeof v==='number'?layerHex(v).toUpperCase():
  typeof v==='number'?String(Math.round(v*100)/100):typeof v==='string'?v||'Empty':'Changed';
 const waiting=()=>[...list.values()].filter(e=>!e.draft);
 const stuck=e=>/changed after this edit|was removed/.test(e.error||'');
 function source(id,items=(state.studio?.scenes||[]).flatMap(s=>s.items)){
  for(const i of items){
   const found=i.source.id===id?i.source:i.children?.length&&source(id,i.children);
   if(found)return found;
  }
 }
 function summary(e){
  return Object.entries(e.values).filter(([k,v])=>JSON.stringify(v)!==JSON.stringify(e.base[k])).map(([k,v])=>label(k)+': '+text(k,v)).join(' · ')||'Same as before';
 }
 function paint(){
  if(panels.mode)return;
  const n=waiting().filter(e=>!editors.get(e.key)?.visible()).length;
  studioSafety.flag('unsavedEdits',n?n===1?'1 change not saved':n+' changes not saved':'',review);
  if(sheet?.isConnected&&!$('modalBackdrop').hidden)draw();
 }
 function put(edit){
  // A write in progress only matters to the main window if this one closes.
  if(edit.draft&&!panels.mode)return drop(edit.key);
  list.set(edit.key,edit);
  if(panels.mode)panels.post('unsaved',edit);
  paint();
 }
 function drop(key){
  if(!list.delete(key))return;
  if(panels.mode)panels.post('unsaved',{key});
  paint();
 }
 function receive(from,edit,late=false){
  const key=from+'|'+edit.key;
  // A last message can arrive after the window closed and its edit moved here.
  if(late)for(const e of [...list.values()])if(!e.from&&e.origin===from&&e.remote===edit.key)list.delete(e.key);
  if(edit.values)list.set(key,{...edit,key,from,remote:edit.key});else list.delete(key);
  paint();
 }
 // A window closed. Finish what it was still saving, or keep it here under a
 // key of its own, so the same window opening again can't replace it.
 let kept=0;
 function adopt(from){
  for(const e of [...list.values()])if(e.from===from){
   list.delete(e.key);
   Object.assign(e,{from:'',origin:from,given:false,key:'kept|'+(++kept)+'|'+e.remote});
   list.set(e.key,e);
   if(!e.draft)continue;
   const job=send(e).catch(()=>{}).finally(()=>adopting.delete(job));
   adopting.add(job);
  }
  paint();
 }
 // The window that failed to save opened again. Its changes go back to it.
 function give(to){
  for(const e of [...list.values()]){
   const key=to+'|'+e.remote;
   if(e.from||!e.remote||e.draft||e.busy||e.origin!==to||list.has(key))continue;
   list.delete(e.key);Object.assign(e,{from:to,key,given:true});list.set(key,e);
  }
  paint();
  return [...list.values()].filter(e=>e.from===to&&e.given).map(e=>({...e,key:e.remote,from:'',remote:undefined,given:undefined}));
 }
 function take(edits=[]){
  for(const e of edits)if(!list.has(e.key))list.set(e.key,e);
 }
 // An editor opened for this change. It shows the value with Retry and Discard.
 function claim(key){
  const own=list.get(key);
  if(own)return own.draft||own.busy?null:own;
  const e=[...list.values()].find(v=>!v.from&&v.remote===key&&!v.draft&&!v.busy);
  if(!e)return null;
  list.delete(e.key);Object.assign(e,{key,remote:undefined,origin:undefined});list.set(key,e);
  queueMicrotask(paint);
  return e;
 }
 async function refresh(e){
  await fullRefresh();
  if(e.kind==='graphic'){
   const item=source(e.source);
   if(item)await webGraphics.paint(item,true);
   if(state.room==='design')sceneDesk.reconcile();
  }
  panels.refresh();
 }
 async function send(e){
  if(e.busy)return;
  e.busy=true;paint();
  try{
   if(e.kind==='graphic')webGraphics.raster({...source(e.source)?.settings,...e.values});
   await api('retry_edit',{kind:e.kind,scene:e.scene,source:e.source,base:e.base,sent:e.sent,values:e.values},e.owner);
  }catch(err){
   e.busy=false;e.draft=false;e.error=String(err.message||err);
   if(list.get(e.key)===e)put(e);
   editors.get(e.key)?.sync('failed',e);
   throw err;
  }
  e.busy=false;
  if(list.get(e.key)===e)drop(e.key);
  if(e.from)panels.post('unsaved-done',{key:e.remote,how:'saved'},e.from);
  await refresh(e);
  editors.get(e.key)?.sync('saved',e);
 }
 // Discarding never waits for the device that refused the change.
 function discard(e){
  if(e.busy)return;
  drop(e.key);
  if(e.from)panels.post('unsaved-done',{key:e.remote,how:'discarded'},e.from);
  editors.get(e.key)?.sync('discarded',e);
  refresh(e).then(()=>editors.get(e.key)?.sync('refreshed',e)).catch(()=>{});
 }
 function done({key,how}){
  const e=list.get(key);if(!e)return;
  list.delete(key);
  if(how==='discarded')editors.get(key)?.sync(how,e);
  refresh(e).then(()=>editors.get(key)?.sync(how==='saved'?how:'refreshed',e)).catch(toast);
 }
 const retryButton=get=>roomTools.action('Retry','Retry saving this change',null,async()=>{const e=get();if(e)await send(e).catch(()=>{});});
 const discardButton=get=>roomTools.action('Discard','Discard this change',null,()=>{const e=get();if(e)discard(e);});
 // The pair an editor keeps in its own footer.
 function actions(key){
  const box=node('div','unsaved-actions'),get=()=>list.get(key());
  box.append(retryButton(get),discardButton(get));box.hidden=true;
  box.update=()=>{const e=get();box.hidden=!e||!!e.draft;box.firstChild.hidden=!!e&&stuck(e);};
  return box;
 }
 function draw(){
  const all=waiting();
  if(!all.length){sheet.remove();sheet=null;closeModal();return;}
  sheet.replaceChildren(...all.map(e=>{
   const row=node('div','unsaved-row'),info=node('div','project-label'),get=()=>list.get(e.key);
   const value=node('span','',summary(e));value.title=value.textContent;
   info.append(node('strong','',e.name),value,node('small','muted',e.busy?'Saving…':e.error||'Couldn’t save.'));
   row.append(info);
   if(!stuck(e))row.append(retryButton(get));
   row.append(discardButton(get));
   for(const b of row.querySelectorAll('button'))b.disabled=!!e.busy;
   return row;
  }));
 }
 function review(){
  if(!waiting().length)return;
  sheet=node('div','unsaved-list');modal('Changes not saved',sheet);draw();
  sheet?.querySelector('button')?.focus();
 }
 async function check(){
  while(adopting.size)await Promise.allSettled([...adopting]);
  if(!state.scale)for(const e of waiting())if(!source(e.source))drop(e.key);
  if(waiting().length)throw Object.assign(Error('Retry or discard the change that wasn’t saved first.'),{unsaved:true});
 }
 return {put,drop,get:key=>list.get(key),receive,adopt,give,take,claim,done,actions,review,check,paint,source,
  watch:(key,editor)=>{editors.set(key,editor);},unwatch:key=>{editors.delete(key);paint();},
  reset:()=>{list.clear();editors.clear();paint();}};
})();
