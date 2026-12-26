'use strict';
// Local tool windows share the capture owner. The main window owns workspace
// preferences and chat, including any requests already in flight.
const panels=(()=>{
 const mode=new URLSearchParams(location.search).get('panel')||'';
 const detached=new Map(),bus=mode||window.__TAURI_INTERNALS__?new BroadcastChannel('logiccut-panel-v1'):null;
 const popPath='M14 4h6v6m0-6L10 14M11 5H4v15h15v-7';
 let host,content,title,release,kind,info,back,origin,restoring=false,started=false,docked=false,quiet=false;
 // These two stay in front of the work. The rest open in the right column.
 const loose=['mcp','devices'];
 let chatStamp='',lastPreferences='',lastKeys='',payload={},reopen,chatWait=false;
 if(mode)document.documentElement.dataset.window=mode;
 // Wait for edits in other windows before a project closes. Each window also
 // sends the project it was opened for, so a late edit can't reach the next one.
 let pending=null,held=false,holdSerial=0,childHold=null;
 function settle(name,error){
  const job=pending;
  if(!job||!job.waiting.delete(name))return;
  if(!error&&job.waiting.size)return;
  clearTimeout(job.timer);pending=null;
  if(error)job.reject(Error(error));else job.resolve();
 }
 function hold(){
  if(mode||!native)return;
  if(held)throw Error('Wait for Studio to finish saving.');
  held=true;
  if(!detached.size)return;
  return new Promise((resolve,reject)=>{
   const id=++holdSerial,waiting=new Set(detached.keys());
   const timer=setTimeout(()=>{
    if(pending?.id!==id)return;
    pending=null;reject(Error('The '+[...waiting].join(', ')+' window is still saving. Check it and try again.'));
   },12000);
   pending={id,timer,waiting,resolve,reject};
   post('hold',{id},'*');
  });
 }
 function resume(changed=false){
  if(mode||!native)return;
  if(pending){clearTimeout(pending.timer);pending.reject(Error('The project save was cancelled.'));pending=null;}
  held=false;
  const id=holdSerial;
  if(changed){
   // Another project can reuse a source ID, so these two never carry over.
   for(const name of ['source','color']){
    if(detached.has(name))native('studio_panel',{panel:name,action:'close'}).catch(()=>toast('Close the previous '+name+' panel to use the new project.'));
   }
  }
  if(detached.size)post('release',{id,changed},'*');
 }
 async function pauseChild(id){
  if(!mode||childHold)return;
  const active=document.activeElement;
  const guard=childHold={id,active,inert:document.body.inert};
  if(active?.matches?.('input,textarea,select,[contenteditable=true]'))active.blur();
  document.body.inert=true;
  try{
   if(!$('countdown').hidden)throw Error('Finish or cancel the countdown in the other window.');
   await projectDesk.drainWindow();
   if(childHold===guard)post('held',{id});
  }catch(e){
   if(childHold===guard)post('held',{id,error:String(e.message||e)});
  }
 }
 function releaseChild(data){
  if(data.changed){
   if(mode==='source'||mode==='color')return;
   // Start again in the same place, with controls for the new project.
   location.reload();return;
  }
  const guard=childHold;
  if(!guard||guard.id!==data.id)return;
  childHold=null;document.body.inert=guard.inert;
  if(guard.active?.isConnected)guard.active.focus({preventScroll:true});
 }
 function post(type,data={},to='main'){
  bus?.postMessage({type,data,from:mode||'main',to,project:projectDesk.windowTicket()});
 }
 function broadcast(){
  post('studio',{},'*');
 }
 function popButton(name,label,data=()=>({})){
  const b=button('',label,()=>detach(name,data()));
  b.title=label;b.className='pop-button';b.append(deskGlyph(popPath));
  b.hidden=!native||!!mode;return b;
 }
 function constrain(){
  if(!host||host.hidden||mode||docked)return;
  const r=host.getBoundingClientRect();
  host.style.left=Math.max(6,Math.min(innerWidth-r.width-6,r.x))+'px';
  host.style.top=Math.max(6,Math.min(innerHeight-r.height-6,r.y))+'px';
 }
 // Fills the column for a choice that was made somewhere else. The keyboard stays where it is.
 function quietly(fn){quiet=true;try{fn();}finally{quiet=false;}}
 function dock(on){
  if(docked===on)return;
  docked=on;host.classList.toggle('in-column',on);
  if(state.settings)applyLayout();
 }
 function clear(){
  release?.();release=null;content.replaceChildren();host.hidden=true;kind='';info={};
 }
 function hide(focus=true){
  if(!host||host.hidden)return;
  // It can close by itself, for example when an app has gone. Then the keys stay where somebody is typing.
  const inside=host.contains(document.activeElement)||document.activeElement===document.body;
  clear();dock(false);
  // The focus never lands on Record or Go live.
  if(focus&&inside)returnFocus(back?.closest?.('.session-tools')?$('main'):back);
 }
 function dismiss(){
  if(mode)native('studio_panel',{panel:mode,action:'close'}).catch(toast);else hide();
 }
 function utility(name,text,body,data={},onClose){
  if(!mode&&detached.has(name))return void guarded(()=>detach(name,data))();
  if(!quiet)settingsPage.leave();
  const was=kind,keep=was===name,inside=!!was&&host.contains(document.activeElement);
  if(!was)back=openedBy();
  if(was)clear();
  const beside=!mode&&!loose.includes(name);
  if(beside&&studioSidebar.isFull())studioSidebar.fullScreen(false);
  release=onClose;kind=name;info=data;host.dataset.panel=name;
  title.textContent=text;title.title=text;
  content.append(body);content.scrollTop=0;host.hidden=false;
  $('panelDetach').hidden=!native||!!mode||!['source','outputs','live','audience'].includes(name);
  if(beside)host.removeAttribute('style');
  dock(beside);
  if(!keep&&!mode&&!beside){
   host.removeAttribute('style');
   const wide=name==='devices';
   host.style.left=(wide?(innerWidth-host.offsetWidth)/2:innerWidth-host.offsetWidth-22)+'px';
   host.style.top=(wide?Math.max(55,(innerHeight-host.offsetHeight)/2):84)+'px';
  }
  constrain();if(!quiet||inside)host.focus({preventScroll:true});
  rightColumn.paint();
 }
 async function detach(name,data={}){
  if(!native||mode)return;
  if(held||projectDesk.switching())throw Error('Wait for Studio to finish saving.');
  const already=detached.has(name);
  detached.set(name,data);
  try{
   await native('studio_panel',{panel:name,action:'open'});
   if(kind===name)hide(false);
   if(name==='devices')deviceDesk.view(false);
   if(name==='chat'){
    applyLayout();
   }
   if(name==='color')grading.detached(true);
   if(already)deliver(name);
  }catch(e){detached.delete(name);throw e;}
 }
 function returned(name){
  if(!detached.has(name))return;
  unsavedEdits.adopt(name);settle(name);
  const data=detached.get(name);detached.delete(name);
  if(!held&&!projectDesk.switching())guarded(async()=>{await fullRefresh();if(name==='color')grading.recheck();})();
  if(name==='chat'){toggleAI(true);$('chatPrompt').focus();}
  if(name==='color')grading.detached(false);
  if(name==='source')rightColumn.refill();
  if(name==='source'&&state.room==='inputs'&&data?.id){
   const item=liveSources().find(s=>s.id===data.id);
   if(item&&reopen===name)roomTools.properties(item);
  }
  if(name==='devices'&&reopen===name)deviceDesk.view(true);
  if(name==='outputs'&&reopen===name)liveDesk.outputs();
  if(name==='audience'&&reopen===name)guarded(()=>channelDesk.open(data.p))();
  if(name==='live'&&reopen===name)showRoom('live');
  reopen=null;
 }
 function deliver(name){
  post('init',{info:detached.get(name)||{},appearance:state.settings.appearance,edits:unsavedEdits.give(name),countdown:liveDesk.countdownState()},name);
  if(name==='chat'){modelDesk.tell();syncChat(true);}
 }
 function preferences(){
  if(mode||!detached.size||!state.settings)return;
  const appearance=state.settings.appearance;
  const key=JSON.stringify(appearance);
  if(lastPreferences!==key){lastPreferences=key;post('appearance',appearance,'*');}
  const keys=JSON.stringify(state.settings.shortcuts);
  if(lastKeys!==keys){lastKeys=keys;post('shortcuts',state.settings.shortcuts,'*');}
 }
 function useLook(a){
  state.settings.appearance={...a,cinema:false};
  state.settings.layout={...state.settings.layout,left_open:false,right_open:mode==='chat'};
  applyLayout();
 }
 function chatSnapshot(){
  return {title:$('sessionName').textContent,choice:activeChat.choice,context:state.context,
   draft:$('chatPrompt').value,include:activeChat.include,recent:activeChat.recent,
   items:conversations.map(c=>({title:c.title,active:c===activeChat})),
   lines:Array.from($('chatThread').children).map(m=>m._entry||{pending:m.textContent}),
   busy:$('sendChat').disabled,stop:$('stopChat').disabled,says:says.chat()};
 }
 function syncChat(force=false){
  if(mode||!detached.has('chat'))return;
  const value=chatSnapshot(),stamp=JSON.stringify(value);
  if(force||stamp!==chatStamp){post('messages',value,'chat');chatStamp=stamp;}
 }
 let lastLines=[],remoteList=[];
 function remoteChats(){
  const list=$('chatList');list.replaceChildren(node('h3','','Conversations'));
  const next=button('New chat','New chat',()=>post('chat-action',{action:'new'}));
  list.append(next);
  remoteList.forEach((c,i)=>list.append(button(c.title||'New chat','Open '+(c.title||'new chat'),()=>{
   post('chat-action',{action:'switch',index:i});list.hidden=true;
  },c.active)));
  const memory=button('Use conversation context','Use conversation context',()=>post('chat-action',{action:'recent',value:!activeChat.include}),activeChat.include);
  list.append(memory);
 }
 function readChat(data){
  const thread=$('chatThread'),input=$('chatPrompt');
  restoring=true;
  try{
   if(input.value!==data.draft&&(!input.matches(':focus')||chatWait||data.draft!==payload.draft)){
    input.value=data.draft;input.oninput();
   }
   chatWait=false;
   modelDesk.heard(data.choice);
   const {kind,name,id,region}=data.context;selectContext(kind,name,id,region);
   activeChat.include=data.include;activeChat.recent=data.recent;syncRecent();
   setText('sessionName',data.title);remoteList=data.items;
   if(!$('chatList').hidden)remoteChats();
   const next=data.lines;
   if(lastLines.length>next.length||lastLines.some((line,i)=>JSON.stringify(line)!==JSON.stringify(next[i]))){
    const first=lastLines.findIndex((line,i)=>JSON.stringify(line)!==JSON.stringify(next[i]));
    const start=Math.max(0,first);
    for(const [id,card]of state.cards)if(Array.prototype.indexOf.call(thread.children,card)>=start)state.cards.delete(id);
    while(thread.children.length>start)thread.lastChild.remove();
    lastLines=lastLines.slice(0,start);
   }
   for(const line of next.slice(lastLines.length)){
    if(line.steps)chatUI.steps(line.key,line.steps);
    else if(line.notice!==undefined)thread.append(chatUI.noticeCard(line.notice,line.boxed));
    else if(line.role)chatMessage(line.role,line.text,line.context,line.meta);
    else thread.append(node('div','chat-message muted chat-pending',line.pending));
   }
   lastLines=next;
   $('sendChat').hidden=$('sendChat').disabled=data.busy;$('stopChat').hidden=!data.busy;
   $('stopChat').disabled=data.stop;$('chatListToggle').disabled=data.busy;says.tell(data.says);
   payload=data;
  }finally{restoring=false;}
 }
 function mirrorChat(){
  $('chatPrompt').addEventListener('input',()=>{if(!restoring)post('draft',{text:$('chatPrompt').value});});
  const send=e=>{e?.preventDefault();request($('chatPrompt').value);};
  $('chatForm').onsubmit=send;
  $('stopChat').onclick=()=>post('chat-action',{action:'stop'});
  $('chatListToggle').onclick=()=>{const list=$('chatList');list.hidden=!list.hidden;if(!list.hidden)remoteChats();};
  $('clearTarget').onclick=()=>post('chat-action',{action:'clear'});
  $('includeRecent').onchange=e=>post('chat-action',{action:'recent',value:e.target.checked});
  $('recentScope').onclick=()=>post('chat-action',{action:'recent',value:!activeChat.include});
  $('aiClose').onclick=dismiss;
  $('chatMode').onclick=bringBack;
  $('chatMode').title='Return chat to Studio';
  const area=$('chatPrompt');
  new MutationObserver(()=>{
   if(!restoring&&JSON.stringify(payload.context)!==JSON.stringify(state.context))post('chat-context',state.context);
  }).observe($('chatTarget'),{childList:true,subtree:true});
  area.focus();
 }
 function request(prompt){
  if(!prompt?.trim()||chatWait||$('sendChat').disabled)return;
  chatWait=true;post('chat-action',{action:'send',value:prompt});
 }
 function bringBack(){post('bring-back');}
 function onMain({from,type,data,project}){
  if(type==='held'){if(pending?.id===data.id)settle(from,data.error);return;}
  if(type==='ready'){
   if(detached.has(from)){
    if(!held&&!projectDesk.switching())deliver(from);
    else if(pending?.waiting.has(from))post('hold',{id:pending.id},from);
   }
   return;
  }
  if(project!==projectDesk.windowTicket())return;
  if(type==='unsaved'){unsavedEdits.receive(from,data,!detached.has(from));if(!detached.has(from))unsavedEdits.adopt(from);return;}
  if(type==='capture-ended')return guarded(async()=>{await fullRefresh();await captureComplete(state.studio.recording?.config?.output_path);})();
  if(type==='project-dirty')return projectDesk.touch();
  if(type==='studio')return guarded(fullRefresh)();
  if(!detached.has(from))return;
  if(type==='panel-info'&&from==='audience'){detached.set(from,{p:data.p});return;}
  if(type==='bring-back'){
   reopen=from;
   native('studio_panel',{panel:from,action:'close'}).catch(toast);return;
  }
  if(type==='channels')return guarded(()=>channelDesk.open(data.provider))();
  if(from==='audience'&&type==='channel-output')return channelDesk.openOutput(data.p);
  if(from==='audience'&&type==='feature-comment')return channelDesk.feature(data.p,data.i);
  if(from==='audience'&&type==='hide-comment')return guarded(channelDesk.hideMessage)();
  if(from==='audience'&&type==='channel-data')return channelDesk.broadcastMetrics(data.p,data.m);
  if(type==='assistant'){roomTools.ask(data.context,data.draft);return;}
  if(type==='devices'){showRoom('inputs');deviceDesk.view(true);return;}
  if(type==='graphic'){
   const scene=state.studio.scenes.find(g=>g.id===data.scene);
   const item=scene?.items.find(i=>i.source.id===data.id);if(item)webGraphics.edit(item.source,scene);return;
  }
  if(type==='source'){
   const scene=state.studio.scenes.find(s=>s.id===data.scene);
   const item=scene?.items.find(i=>i.source.id===data.id);
   if(item)roomTools.properties({...item.source,item},scene);
   return;
  }
  if(type==='go-to'){showRoom(data.room);if(data.stream)liveDesk.tab(true);return;}
  if(type==='settings')return settingsPage.open(data.section,data.row);
  if(type==='live-review')return guarded(liveDesk.press)();
  if(type==='keep-live')return liveDesk.keep();
  if(type==='end-now')return guarded(liveDesk.endNow)();
  if(type==='toggle-record')return guarded(()=>pressRecord())();
  if(type==='cancel-live')return liveDesk.cancel();
  if(type==='board-key')return liveBoard.fromWindow(data.key);
  if(type==='mic-key')return guarded(async()=>{
   try{await(liveDesk.countdownState()?liveDesk.countMic():studioSidebar.pressMic(!streamer.breakActive()));}
   catch(e){post('mic-said',{text:String(e.message||e)},from);throw e;}
   post('mic-said',{text:studioSidebar.micSays()},from);
  })();
  if(from!=='chat')return;
  if(type==='draft'){
   $('chatPrompt').value=data.text;$('chatPrompt').oninput();return;
  }
  if(type==='chat-context'){
   const {kind,name,id,region}=data;selectContext(kind,name,id,region);return;
  }
  if(type!=='chat-action')return;
  switch(data.action){
   case 'send':guarded(()=>sendChat(data.value))();break;
   case 'stop':$('stopChat').click();break;
   case 'new':newConversation();break;
   case 'switch':if(conversations[data.index])switchConversation(conversations[data.index]);break;
   case 'clear':$('clearTarget').click();break;
   case 'recent':chatUI.memory(!!data.value);break;
   case 'turn':guarded(()=>chatUI.act(data.kind,data.value))();break;
   case 'model':modelDesk.choose(data.value);break;
   case 'models':modelDesk.read();break;
   case 'favorite':modelDesk.favorite(data.id,data.on);break;
  }
  syncChat(true);
 }
 function openChild(data){
  useLook(data.appearance);
  unsavedEdits.take(data.edits);
  $('panelRestore').hidden=mode==='chat';
  const info=data.info;
  if(mode==='devices')deviceDesk.view(true);
  if(mode==='source'){
   const scene=state.studio.scenes.find(s=>s.id===info.scene);
   const item=scene?.items.find(i=>i.source.id===info.id);
   if(item)roomTools.properties({...item.source,item},scene);
   else toast('This layer is unavailable. Reopen it from its scene.');
  }
  if(mode==='live')liveDesk.controls();
  if(mode==='audience')guarded(()=>channelDesk.open(info?.p||''))();
  if(mode==='outputs')liveDesk.outputs();
  if(mode==='color')grading.window(info);
  if(mode==='chat'&&!started)mirrorChat();
  started=true;
 }
 // What lies over the work now: a panel in front, or the sidebar or room panel opened over it.
 function covers(){
  const root=document.documentElement,media=root.matches('.movie-mode')&&document.querySelector('#movieDesk.media-over .movie-browser');
  return [!host.hidden&&!docked&&host,root.classList.contains('chat-over')&&$('aiPanel'),root.dataset.side==='over'&&$('side'),root.classList.contains('room-over')&&$('deck'),media].filter(Boolean);
 }
 // Tab passes over a control that lies under one of these, so the focus is never where nobody can see it.
 function passCovered(over){
  const back=[];
  for(const n of document.querySelectorAll('button,input,select,textarea,summary,a[href],[tabindex],[contenteditable]')){
   if(n.tabIndex<0||n===document.activeElement||over.some(el=>el.contains(n)))continue;
   const r=n.getBoundingClientRect(),y=(r.top+r.bottom)/2;
   if(!r.width)continue;
   const under=over.some(el=>{
    const edge=el.getBoundingClientRect();
    if(r.right<edge.left||r.left>edge.right||y<edge.top||y>edge.bottom)return false;
    return [1,2,3].filter(i=>{const all=document.elementsFromPoint(r.left+r.width*i/4,y);return el.contains(all[0])&&all.some(h=>n.contains(h));}).length>1;
   });
   if(!under)continue;
   const was=n.getAttribute('tabindex');n.tabIndex=-1;
   back.push(()=>was==null?n.removeAttribute('tabindex'):n.setAttribute('tabindex',was));
  }
  setTimeout(()=>{for(const fn of back)fn();});
 }
 function install(){
  host=$('utility');content=$('panelContent');title=$('panelTitle');
  $('panelClose').replaceChildren(deskGlyph('M6 6l12 12M18 6L6 18'));$('panelClose').onclick=dismiss;
  $('panelDetach').append(deskGlyph(popPath));
  $('panelDetach').onclick=guarded(()=>detach(kind,info));
  $('panelRestore').onclick=bringBack;
  $('chatMode').before(popButton('chat','Open in its own window'));
  const drag=$('panelHeader');
  drag.onpointerdown=e=>{
   if(e.button||e.target.closest('button')||mode||docked)return;
   drag.setPointerCapture(e.pointerId);const r=host.getBoundingClientRect();
   origin={x:e.clientX-r.left,y:e.clientY-r.top};
  };
  drag.onpointermove=e=>{
   if(!drag.hasPointerCapture(e.pointerId))return;
   host.style.left=e.clientX-origin.x+'px';host.style.top=e.clientY-origin.y+'px';constrain();
  };
  drag.ondblclick=e=>{if(!mode&&!docked&&!e.target.closest('button')){host.removeAttribute('style');constrain();}};
  addEventListener('resize',constrain);new ResizeObserver(constrain).observe(host);
  document.addEventListener('keydown',e=>{
   // A panel with steps of its own takes Escape itself.
   if(e.key==='Escape'&&!e.defaultPrevented&&!host.hidden&&!(docked&&studioSidebar.isFull())&&!mode&&!rightColumn.first(e)&&!(info.ownKeys&&e.target!==host)&&$('modalBackdrop').hidden&&$('askMenu').hidden&&!openAt.isOpen()){
    e.preventDefault();hide(host.contains(document.activeElement));
   }
   if(e.key==='Tab'&&!mode&&$('modalBackdrop').hidden){const over=covers();if(over.length)passCovered(over);}
  },true);
  if(!native)return;
  bus.onmessage=({data:m})=>{
   if(!state.studio||m.from===(mode||'main')||!['*',mode||'main'].includes(m.to))return;
   if(!mode)return onMain(m);
   if(m.from==='main'){
    if(m.type==='hold')return void pauseChild(m.data.id);
    if(m.type==='release')return releaseChild(m.data);
    if(m.type==='init')projectDesk.bindWindow(m.project);
   }
   if(childHold||m.project!==projectDesk.windowTicket())return;
   if(m.type==='appearance')useLook(m.data);
   if(m.type==='shortcuts')state.settings.shortcuts=m.data;
   if(m.type==='mic-said')toast(m.data.text);
   if(m.type==='unsaved-done')unsavedEdits.done(m.data);
   if(m.type==='studio')guarded(fullRefresh)();
   if(m.type==='countdown')liveDesk.mirror(m.data.state);
   if(m.type==='ending')liveDesk.mirrorEnd(m.data.state);
   if(m.type==='init'){openChild(m.data);liveDesk.mirror(m.data.countdown);}
   if(m.type==='models'&&mode==='chat')modelDesk.got(m.data);
   if(m.type==='messages'&&mode==='chat')readChat(m.data);
  };
  if(!mode){
   window.__TAURI__.event.listen('studio-panel-closed',e=>returned(e.payload)).catch(toast);
   setInterval(()=>{if(detached.has('chat'))syncChat();},160);
  }
 }
 function ready(){
  if(!mode)return;
  document.title='LogicCut Studio · '+mode;
  if(mode==='chat')document.body.append($('aiPanel'));
  if(mode==='devices')document.body.append($('multiStage'));
  post('ready');
  const t=setInterval(()=>{if(started)clearInterval(t);else post('ready');},1200);
 }
 function patch(name,data){
  if(kind!==name)return;
  info={...info,...data};if(mode)post('panel-info',info);
 }
 return {hold,resume,patch,mode,install,ready,utility,popButton,hide,dismiss,detach,post,request,preferences,broadcast,syncChat,
  has:name=>detached.has(name),// A sentence that says what to do is no open panel for others. kind() tells the column itself.
  current:()=>kind==='nothing'?'':kind,kind:()=>kind,about:()=>info||{},title:()=>title?.textContent||'',focus:()=>host.focus({preventScroll:true}),
  docked:()=>docked,front:()=>!!host&&!host.hidden,name:text=>{if(title.textContent!==text)title.textContent=title.title=text;},
  bring:()=>{settingsPage.leave();if(studioSidebar.isFull())studioSidebar.fullScreen(false);host.focus({preventScroll:true});},quietly,refresh:()=>{if(mode)post('studio',{},'*');else if(detached.size)broadcast();}};
})();
