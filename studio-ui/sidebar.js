'use strict';
// The app's frame: the sidebar, the menus it opens, this session's chats and
// how the widths are shared. Rooms keep their own tools in header.js.

// One menu at a time, outside every scrolling panel so nothing cuts it off.
const appMenu=(()=>{
 let box=null,from=null;
 function close(focus=false){
  if(!box)return;
  const back=from;clearTimeout(wait);openAt.drop(box);box.remove();box=from=sub=null;
  back?.setAttribute('aria-expanded','false');
  if(focus&&back?.isConnected)back.focus({preventScroll:true});
 }
 // A list that opens beside its row: when the pointer rests there, with a press, or with the right arrow key.
 let sub=null,wait=0;
 function shut(focus=false){
  clearTimeout(wait);if(!sub)return;
  const {by}=sub,inside=sub.contains(document.activeElement);
  sub.remove();sub=null;by.setAttribute('aria-expanded','false');
  if((focus||inside)&&by.isConnected)by.focus({preventScroll:true});
 }
 function beside(b,focus=false){
  clearTimeout(wait);
  if(sub?.by!==b){
   shut();box.classList.remove('opens');
   sub=node('div','app-sub');sub.by=b;sub.setAttribute('role','menu');sub.setAttribute('aria-label',b.title);
   sub.append(...b.more().map(row));box.append(sub);b.setAttribute('aria-expanded','true');
   // The first row stands level with the row it belongs to. In a narrow window it lies over the menu.
   const r=b.getBoundingClientRect(),edge=8+(document.documentElement.hasAttribute('data-air')?6:0),at={left:box.getBoundingClientRect().left,right:box.getBoundingClientRect().right,top:r.top-5,bottom:r.bottom+5};
   const p=openAt.spot(at,{w:sub.offsetWidth,h:sub.offsetHeight},{w:innerWidth,h:innerHeight,bar:edge},{sides:['right','left'],gap:4,edge});
   Object.assign(sub.style,{left:Math.round(p.x)+'px',top:Math.round(p.y)+'px',maxHeight:Math.round(innerHeight-edge-p.y)+'px'});
  }
  if(focus)rows(sub)[0]?.focus({preventScroll:true});
 }
 // Going across other rows on the way into the list must not close it.
 function hover(e){
  const b=e.target.closest('button');
  if(sub?.contains(e.target)||!b)return clearTimeout(wait);
  if(sub?.by===b)return clearTimeout(wait);
  clearTimeout(wait);wait=setTimeout(()=>b.more?beside(b):shut(),sub?220:80);
 }
 const rows=(list=box)=>[...list.children].filter(n=>n.matches('button:not(:disabled)'));
 function row(item){
  if(!item)return node('div','menu-rule');
  if(item.heading){
   const h=node('div','menu-heading',item.heading);h.title=item.heading;
   if(item.detail)h.append(node('small','',item.detail));return h;
  }
  const b=button('',item.text,item.more?()=>beside(b,true):()=>{close(true);return item.run();});
  if(item.more){b.more=item.more;b.setAttribute('aria-haspopup','menu');b.setAttribute('aria-expanded','false');}
  if(item.icon)b.append(item.icon);
  b.setAttribute('role','menuitem');b.tabIndex=-1;b.title=item.text;
  if(item.current)b.setAttribute('aria-current','true');
  if(typeof item.checked==='boolean'){b.setAttribute('role','menuitemcheckbox');b.setAttribute('aria-checked',String(item.checked));}
  b.classList.toggle('danger',!!item.danger);
  b.append(node('span','',item.text));if(item.key)b.append(node('kbd','',item.key));
  return b;
 }
 function open(anchor,items,label,side='below'){
  if(from===anchor)return close(true);
  close();closeContext();closePalette();
  from=anchor;box=node('div');box.id='appMenu';box.setAttribute('role','menu');box.setAttribute('aria-label',label);
  box.classList.toggle('with-checks',items.some(item=>typeof item?.checked==='boolean'));
  box.classList.toggle('with-signs',items.some(item=>item?.icon));box.onpointerover=hover;
  box.append(...items.map(row));document.body.append(box);
  anchor.setAttribute('aria-haspopup','menu');anchor.setAttribute('aria-expanded','true');
  openAt.place(box,{at:anchor,menu:true,close,end:side==='end',sides:{above:['above','below','right','left'],right:['right','left','below','above']}[side]});
  box.onkeydown=e=>{
   // A key pressed here belongs to the menu, never to the picture behind it.
   e.stopPropagation();
   const inside=!!sub?.contains(document.activeElement),row=document.activeElement;
   if(inside&&['Escape','ArrowLeft'].includes(e.key)){e.preventDefault();return shut(true);}
   if(e.key==='Escape'||e.key==='Tab'){e.preventDefault();return close(true);}
   if(e.key==='ArrowRight'&&row.more){e.preventDefault();return beside(row,true);}
   const all=rows(inside?sub:box),at=all.indexOf(row);
   const next={ArrowDown:(at+1)%all.length,ArrowUp:(at-1+all.length)%all.length,Home:0,End:all.length-1}[e.key];
   if(next!=null){e.preventDefault();all[next]?.focus();}
   else if(e.key.length===1&&e.key!==' '&&!e.ctrlKey&&!e.altKey&&!e.metaKey){
    const hit=[...all.slice(at+1),...all.slice(0,at+1)].find(b=>b.ariaLabel.toLowerCase().startsWith(e.key.toLowerCase()));
    if(hit){e.preventDefault();hit.focus();}
   }
  };
  rows()[0]?.focus({preventScroll:true});
 }
 addEventListener('blur',()=>close());addEventListener('resize',()=>close());
 return {open,close,isOpen:()=>!!box};
})();

// The sidebar knows chats only through this. Today it holds the chats of this
// session, which are gone when Studio quits. Saved chats can take its place.
const studioChats=(()=>{
 const busy=()=>$('sendChat').disabled;
 const wait=()=>toast('Wait for this reply or stop it first.');
 const words=s=>String(s||'').trim().replace(/\s+/g,' ').slice(0,80);
 const count=c=>c===activeChat?$('chatThread').childElementCount:c.messages.childNodes.length;
 const draft=c=>c===activeChat?$('chatPrompt').value:c.draft;
 const empty=c=>!c.title&&!count(c)&&!words(draft(c));
 const title=c=>c.title||words(draft(c))||'New chat';
 // An empty chat is not listed until something is written in it.
 const list=()=>conversations.filter(c=>!empty(c));
 function reveal(){
  if(panels.has('chat')){panels.syncChat(true);return toggleAI(true);}
  if($('aiPanel').hidden)toggleAI(true);
  $('chatPrompt').focus();
 }
 function open(chat){
  if(chat!==activeChat){
   if(busy())return wait();
   switchConversation(chat);
  }
  reveal();
 }
 function create(){
  if(busy())return wait();
  const spare=empty(activeChat)?activeChat:conversations.find(empty);
  if(spare)return open(spare);
  reveal();newConversation();
  if(panels.has('chat'))panels.syncChat(true);
 }
 function rename(chat,name){
  if(!words(name))return;
  chat.title=words(name);
  if(chat===activeChat)setText('sessionName',chat.title);
  panels.syncChat(true);studioSidebar.chats();
 }
 // No question first. The chat can be brought back for ten seconds.
 function remove(chat){
  const at=conversations.indexOf(chat),current=chat===activeChat;
  if(at<0)return;
  if(current&&busy())return wait();
  if(current){
   let next=conversations.slice(at+1).find(c=>!empty(c))||conversations.find(c=>c!==chat);
   if(!next){next=conversation();conversations.push(next);}
   switchConversation(next);
  }
  conversations.splice(conversations.indexOf(chat),1);
  setText('sessionName',title(activeChat));
  panels.syncChat(true);studioSidebar.chats();
  studioSidebar.undo('Chat deleted',()=>{
   conversations.splice(Math.min(at,conversations.length),0,chat);
   if(current&&!busy())switchConversation(chat);
   panels.syncChat(true);studioSidebar.chats();
  },{stays:true});
 }
 // What was said last. Only messages count, not the steps of a change.
 function last(chat){
  if(chat===activeChat&&busy())return 'Replying…';
  const rows=(chat===activeChat?$('chatThread'):chat.messages).children;
  for(let i=rows.length;i--;){
   const m=rows[i]._entry;
   if(m?.text)return (m.role==='user'?'You: ':'')+String(m.text).slice(0,300).replace(/^[#>\s-]+/gm,'').replace(/[*`]+/g,'').trim().replace(/\s+/g,' ').slice(0,90);
  }
  return words(draft(chat))?'Not sent yet':'No messages yet';
 }
 return {list,title,last,open,create,rename,remove,busy,active:()=>activeChat};
})();

// Which widths fit. With the chat open the picture keeps 640 px: first the list beside it folds, then a wide chat gets
// smaller, then the sidebar becomes icons. When even that is too little, the chat gives its place away and opens over the work.
// Without the chat a place that has no list counts with the usual one, so the sidebar does not move from place to place.
function shareWidth(width,want){
 const room=want.room||0,panel=want.panel||0,side=want.side?240:56,free=width-panel;
 if(want.chat){
  const least=Math.min(want.chat,360),small=(s,space)=>Math.min(want.chat,free-s-space);
  if(free-side-room-want.chat>=640)return {side,room,chat:want.chat,panel};
  if(small(side,640)>=least)return {side,room:0,chat:small(side,640),panel};
  if(small(56,640)>=320)return {side:56,room:0,chat:small(56,640),panel};
  if(small(56,560)>=320)return {side:56,room:0,chat:320,panel};
 }
 const usual=Math.max(room,want.usual||0);
 let s=side,p=panel;
 if(want.picture&&p&&width-s-usual-p<700)s=56;
 const fits=part=>width-s-part-p>=560;
 if(p&&!fits(usual))p=Math.max(320,Math.min(p,width-s-usual-560));
 if(!fits(usual))s=56;
 return {side:s,room:fits(room)?room:0,chat:0,panel:p};
}

const studioSidebar=(()=>{
 const paths={
  toggle:'M3 4h18v16H3zM9 4v16',write:'M12 4H5v15h15v-7M9.5 14.5l1-4L18 3l3 3-7.5 7.5z',
  search:'M4 10.5a6.5 6.5 0 1 0 13 0 6.5 6.5 0 1 0-13 0M15.5 15.5 21 21',
  animate:'M12 3 4 12l8 9 8-9z',more:'M5 12h.01M12 12h.01M19 12h.01',list:'M8 6h12M8 12h12M8 18h12M4 6h.01M4 12h.01M4 18h.01',
  full:'M14 4h6v6M20 4l-7 7M10 20H4v-6M4 20l7-7',back:'M14 4v6h6M20 4l-6 6M10 20v-6H4M4 20l6-6',
  person:'M8 8a4 4 0 1 0 8 0 4 4 0 1 0-8 0M4 21a8 7 0 0 1 16 0',
  mic:'M9 6a3 3 0 1 1 6 0v6a3 3 0 0 1-6 0zM5 11a7 7 0 0 0 14 0M12 18v3',
  muted:'M9 6a3 3 0 1 1 6 0v6a3 3 0 0 1-6 0zM5 11a7 7 0 0 0 14 0M12 18v3M4 3l16 18'
 };
 const root=document.documentElement,main=()=>!panels.mode;
 let sideOver=false,roomOver=false,chatOver=false,wasPaged=false,full=false,now={side:240,room:264,chat:0,panel:0,want:{}};
 let checking=false,undoTimer=0,used=true,shape='',renaming=false;
 const icon=k=>roomTools.icon(paths[k]||k);
 // These places have no room panel of their own.
 const usesRoom=()=>!root.matches('.animation-mode,.movie-mode,.full-sheet,.stream-page');
 // The movie editor brings its own list of media. It follows the same rules.
 const mediaList=()=>typeof editorDesk!=='undefined'&&editorDesk.mediaList?.()||null;
 const place=()=>mediaList()?'media':usesRoom()?'room':'none';
 const covered=()=>{const media=mediaList();return sideOver||roomOver||chatOver||!!media&&media.over&&media.open;};
 // Half of the window at most, so that it stays a chat beside the work.
 const widest=()=>Math.max(320,Math.min(720,Math.round(innerWidth/2)));

 function arrange(l,chatOpen,panelOpen){
  // Sizes from before the sidebar were made for another frame. Start from the
  // new ones once. Nothing is written until the person changes something.
  if(!l.frame){
   if([undefined,230,232,240,250].includes(l.left))l.left=264;
   if([undefined,300,320].includes(l.right))l.right=360;
   l.frame=1;
  }
  used=usesRoom();shape=place();
  const media=mediaList(),usual=l.left_open!==false?Math.max(220,Math.min(360,l.left||264)):0;
  const want={picture:['design','edit'].includes(state.room),side:l.side_open!==false,room:media?media.wanted?264:0:used?usual:0,usual,
   chat:chatOpen&&!full?Math.max(320,Math.min(widest(),l.right||360)):0,panel:panelOpen?Math.max(320,Math.min(480,l.panel||320)):0};
  now={...shareWidth(innerWidth,want),want};
  if(now.side===240||!want.side)sideOver=false;
  if(now.room||!want.room)roomOver=false;
  // Settings brings its own list, always at full width. Record, Go live and the window buttons need the rest.
  const paged=root.classList.contains('settings-open');
  if(paged&&innerWidth-240-now.chat<520)now.chat=0;
  if(paged&&!wasPaged)chatOver=false;
  wasPaged=paged;
  if(now.chat||!want.chat)chatOver=false;
  // It does not go away under somebody who is typing in it.
  else if(!paged&&$('aiPanel').contains(document.activeElement))chatOver=true;
  const shown=chatOpen&&(full||!!now.chat||chatOver||!!panels.mode);
  root.style.setProperty('--side',now.side+'px');
  root.dataset.side=sideOver?'over':now.side===240?'open':'mini';
  root.classList.toggle('chat-full',full&&chatOpen);
  root.classList.toggle('room-over',roomOver);root.classList.toggle('chat-over',chatOver);
  root.classList.toggle('narrow-bar',innerWidth-now.side-now.chat<960);
  const toggle=$('sideToggle'),open=root.dataset.side!=='mini',label=open?'Hide sidebar':'Show sidebar';
  toggle.setAttribute('aria-expanded',String(open));toggle.setAttribute('aria-label',label);toggle.title=label+(state.settings.shortcuts.sidebar?' · '+state.settings.shortcuts.sidebar:'');
  // Folded there is no space beside the sign, so Search and New chat stand under the places. They really move:
  // the keys go through the sidebar in the order the eye sees.
  const tools=$('sideTools'),before=open?$('sideSign'):$('rooms');
  if(tools.previousElementSibling!==before){
   const held=tools.contains(document.activeElement)&&document.activeElement;
   before.after(tools);if(held)held.focus({preventScroll:true});
  }
  // The button of the chat panel says what it does now, and that it is open.
  const chat=$('aiToggle'),say=(shown?'Hide':'Show')+' chat',key=state.settings.shortcuts.ai;
  chat.setAttribute('aria-label',say);chat.title=say+(key?' · '+key:'');
  door();
  return {left:now.room||want.room||264,right:now.panel||320,chat:now.chat,shown,room:!!now.room||roomOver,docked:!!now.room||!used&&l.left_open!==false,used};
 }
 // The button of the room panel, for as long as the panel is not beside the work.
 function door(){
  const b=$('drawerOpen'),media=mediaList(),open=media?media.open:roomOver,key=state.settings.shortcuts.left_drawer;
  const name={design:'Scenes',live:'Scenes',inputs:'Library',color:'Sources',deliver:'Recordings'}[state.room]||'Media';
  const hidden=media?!media.over:!used||!!now.room,title=(open?'Hide ':'Show ')+name.toLowerCase()+(key?' · '+key:'');
  if(b.hidden!==hidden)b.hidden=hidden;
  if(b.title!==title)b.title=title;
  set(b,'aria-expanded',String(open));
  if(b.ariaLabel!==name){b.setAttribute('aria-label',name);b.replaceChildren(icon('toggle'),node('span','',name));}
 }
 function toggleSide(){
  const l=state.settings.layout;
  // There is no space for it now. Open it over the work, and save nothing.
  if(now.side===56&&now.want.side){sideOver=!sideOver;applyLayout();return;}
  l.side_open=l.side_open===false;applyLayout();
  if(l.side_open&&now.side===56){sideOver=true;applyLayout();}
  saveSettings();
 }
 function shut(){
  if(!covered())return false;
  const back=sideOver?'sideToggle':chatOver?'aiToggle':'drawerOpen';
  if(!sideOver&&!roomOver&&!chatOver)editorDesk.toggleMedia(false);
  sideOver=roomOver=chatOver=false;applyLayout();$(back).focus({preventScroll:true});return true;
 }
 // The room panel is wanted but does not fit. It opens over the work instead,
 // and that is not saved as a choice.
 function toggleRoom(open){
  if(mediaList()){editorDesk.toggleMedia(open);return true;}
  if(!now.want.room||now.room)return false;
  roomOver=open??!roomOver;applyLayout();
  if(roomOver)$('deck').querySelector('button:not([hidden]),input')?.focus({preventScroll:true});
  return true;
 }
 // For a command that leads to something in the room panel.
 function openRoom(){
  if(place()!==shape)applyLayout();
  if(!toggleRoom(true)&&state.settings.layout.left_open===false)toggleDock('left');
 }
 // Opened by hand it shows in any case: beside the work, or over it when there is no space.
 function showChat(open){chatOver=open;applyLayout();}
 function fullScreen(on=!full){
  if(on)settingsPage.leave();
  full=on;chatOver=false;if(state.settings)applyLayout();
  const covering=full&&!$('aiPanel').hidden,label=full?'Back to work':'Full screen',b=$('chatFull');
  $('main').inert=$('deck').inert=$('docbar').inert=covering;
  b.title=label;b.setAttribute('aria-label',label);
  b.replaceChildren(icon(full?'back':'full'),...(full?[node('span','',label)]:[]));
  if(main())studioTabs.sync();
  requestAnimationFrame(fitPicture);
 }

 function chats(){
  if(!main()||renaming)return;
  const box=$('sideChats'),rows=studioChats.list(),busy=studioChats.busy(),shown=!$('aiPanel').hidden||panels.has('chat');
  const key=JSON.stringify([rows.map(c=>[studioChats.title(c),studioChats.last(c)]),rows.indexOf(studioChats.active()),busy,shown]);
  if(box.dataset.key===key&&box._rows.every((c,i)=>c===rows[i]))return;
  const held=document.activeElement?.closest?.('.side-chat'),keep=held&&box._rows?.[[...box.children].indexOf(held)];
  box.dataset.key=key;box._rows=rows;
  box.replaceChildren(...rows.map(chat=>{
   const name=studioChats.title(chat),active=chat===studioChats.active();
   const row=node('div','side-chat'),open=button('',name,quick(()=>studioChats.open(chat)));
   open.className='side-row';open.title=name;const words=node('span');words.append(node('b','',name),node('small','',studioChats.last(chat)));open.append(words);
   if(active&&shown)open.setAttribute('aria-current','true');
   if(active&&busy){const dot=node('i','side-dot');dot.title='Replying';open.append(dot);open.setAttribute('aria-label',name+' · Replying');}
   const more=button('','More for '+name,()=>appMenu.open(more,[
    {text:'Rename',run:()=>rename(chat,row)},{text:'Delete',danger:true,run:()=>studioChats.remove(chat)}],'Chat · '+name,'right'));
   more.className='side-more';more.title='More';more.append(icon('more'));row.append(open,more);
   // One Tab stop for the whole list. The arrow keys reach the rest.
   more.tabIndex=-1;open.tabIndex=-1;
   open.onkeydown=e=>{
    if(e.ctrlKey||e.altKey||e.shiftKey||e.metaKey||e.repeat)return;
    if(e.key==='F2')rename(chat,row);else if(e.key==='Delete')erase(chat);else if(e.key==='ArrowRight')more.focus();else return;
    e.preventDefault();e.stopPropagation();
   };
   more.onkeydown=e=>{if(e.key==='ArrowLeft'){e.preventDefault();e.stopPropagation();open.focus();}};
   row.oncontextmenu=e=>{e.preventDefault();e.stopPropagation();more.click();};
   return row;
  }));
  const stop=box.querySelector('[aria-current=true]')||box.querySelector('.side-row');if(stop)stop.tabIndex=0;
  if(keep)box.children[rows.indexOf(keep)]?.querySelector('.side-row').focus({preventScroll:true});
  $('sideChatNote').hidden=!!rows.length;roomy();
 }
 // The last words show under the names while all chats fit with them. A long list is names only.
 function roomy(){
  const box=$('sideChats'),scroll=$('sideScroll'),line=parseInt(getComputedStyle(box).getPropertyValue('--row'))||32;
  box.classList.toggle('two',box.childElementCount*(line+16)<=scroll.clientHeight-24);
 }
 function erase(chat){
  const at=studioChats.list().indexOf(chat);studioChats.remove(chat);
  const rows=$('sideChats').querySelectorAll('.side-row');(rows[Math.min(at,rows.length-1)]||$('sideNewChat')).focus({preventScroll:true});
 }
 // The arrow keys go through the rows of the sidebar.
 function walk(e){
  const step={ArrowDown:1,ArrowUp:-1}[e.key];
  if(!step&&!['Home','End'].includes(e.key)||e.ctrlKey||e.altKey||e.metaKey||e.target.matches('input'))return;
  const rows=[...$('side').querySelectorAll('button:not(.side-more)')].filter(b=>b.checkVisibility()&&!b.disabled);
  const from=e.target.closest('.side-chat')?.querySelector('.side-row')||e.target,at=rows.indexOf(from);
  if(at<0&&step)return;
  e.preventDefault();e.stopPropagation();
  rows[step?Math.max(0,Math.min(rows.length-1,at+step)):e.key==='Home'?0:rows.length-1].focus();
 }
 // F6 goes around the parts of the window, back to where the focus was in each.
 const places=new WeakMap();
 const parts=()=>[$('side'),$('aiPanel'),$('titlebar'),$('docbar'),$('deck'),$('main'),$('utility')].filter(el=>el.checkVisibility()&&!el.inert);
 function nextPart(back){
  const list=parts(),at=list.findIndex(el=>el.contains(document.activeElement));
  for(let i=1;i<=list.length;i++){
   const part=list[((at<0&&back?0:at)+(back?-i:i)+list.length*2)%list.length],held=places.get(part);
   const usable=el=>el?.isConnected&&!el.disabled&&el.checkVisibility()&&part.contains(el);
   const first=part.id==='aiPanel'?$('chatPrompt'):part.id==='side'?$('rooms').querySelector('[aria-current=page]'):null;
   const to=usable(held)?held:usable(first)?first:[...part.querySelectorAll('button,input,select,textarea,[tabindex="0"]')].find(el=>el.tabIndex>=0&&usable(el));
   to?.focus({preventScroll:true});if(part.contains(document.activeElement))return;
  }
 }
 function nameField(chat,done){
  const input=node('input','side-rename');input.value=studioChats.title(chat);input.maxLength=80;input.setAttribute('aria-label','Chat name');
  let over=false;
  const finish=(save,focus)=>{if(over)return;over=true;done(save?input.value:'',focus);};
  input.onkeydown=e=>{e.stopPropagation();if(!e.isComposing&&['Enter','Escape'].includes(e.key)){e.preventDefault();finish(e.key==='Enter',true);}};
  input.onblur=()=>finish(true,false);
  return input;
 }
 function rename(chat,row){
  renaming=true;
  const input=nameField(chat,(name,focus)=>{
   renaming=false;$('sideChats').dataset.key='';studioChats.rename(chat,name);chats();
   if(focus)$('sideChats').querySelectorAll('.side-row')[studioChats.list().indexOf(chat)]?.focus();
  });
  row.replaceChildren(input);input.focus();input.select();
 }
 function renameActive(){
  const chat=studioChats.active(),title=$('chatListToggle');
  const input=nameField(chat,(name,focus)=>{studioChats.rename(chat,name);input.remove();title.hidden=false;if(focus)$('chatPrompt').focus();});
  title.hidden=true;title.after(input);input.focus();input.select();
 }
 // What can be taken back or brought back. The newest one shows, and the one before it returns for the rest of its time.
 // Typed words exist nowhere else, so they wait longer. stays: it doesn't belong to the project that is open.
 let offers=[];
 function undo(text,fn,{word='Undo',seconds=10,stays=false}={}){
  offers=[{text,fn,word,stays,left:seconds*1000},...offers].slice(0,12);showOffer();
 }
 function clearOffers(){offers=offers.filter(o=>o.stays);showOffer();}
 function showOffer(){
  const bar=$('undoBar'),top=offers[0],gone=()=>{offers=offers.filter(o=>o!==top);showOffer();};
  clearInterval(undoTimer);bar.hidden=!top;if(!top)return;
  // The second half of a double press must not take the next one, too.
  bar.replaceChildren(node('span','',top.text),button(top.word,top.word+' · '+top.text,async e=>{if(e?.detail>1)return;gone();try{await top.fn();}catch(error){top.left=Math.max(top.left,10000);offers=[top,...offers];showOffer();throw error;}}));
  let last=performance.now();
  undoTimer=setInterval(()=>{
   const now=performance.now(),asked=!$('modalBackdrop').hidden&&!$('modalBackdrop').hasAttribute('data-at');
   // It waits while nobody can reach it: under a question, in the countdown, in a hidden window, and with the mouse on it.
   if(!asked&&!document.hidden&&$('countdown').hidden&&!bar.matches(':hover'))top.left-=now-last;
   last=now;if(top.left<=0)gone();
  },250);
 }

 function person(v){
  const label=String(v.account_label||'').trim();
  return label.includes('@')?label.split('@')[0]:label||says.name;
 }
 function accountState(){
  const v=state.subscription,face=v?.connected?person(v):'';
  if(!v||checking)return {name:face||'Checking…',text:'Checking your sign-in',face};
  // The same words as in the chat, shorter.
  const now=says.now();
  if(!now)return {name:face,text:'Signed in with '+says.name,face};
  return {name:now.short,text:now.text,tone:now.tone,step:now.label==='Sign in'?'Sign in with '+says.name:now.label,act:now.act,trouble:true,face};
 }
 function account(){
  if(!main())return;
  const v=accountState(),b=$('sideAccount'),key=JSON.stringify(v);
  if(b.dataset.key===key)return;
  b.dataset.key=key;b.dataset.tone=v.tone||'';
  const face=node('i','side-initial',v.face?[...new Intl.Segmenter().segment(v.face)][0].segment.toUpperCase():'');if(!v.face)face.append(icon('person'));
  const lines=v.name.split('\n'),words=node('span','side-person'+(lines[1]?' two':''),lines[1]?'':v.name);
  if(lines[1])words.append(...lines.map(l=>node('span','',l)));
  b.replaceChildren(face,words);
  b.title=v.trouble?v.text:v.name+' · '+v.text;b.setAttribute('aria-label',b.title);b.setAttribute('aria-haspopup','menu');
 }
 async function refresh(){
  checking=true;account();
  try{await says.ask();}
  finally{checking=false;account();}
 }
 // What is said about the sign-in, and what its button does.
 function signIn(){
  const now=accountState();
  return {...now,run:now.step&&(state.subscription.storage==='unavailable'?refresh:now.act==='sign_in'?()=>settingsPage.open('account'):()=>says.run(now.act))};
 }
 function openAccount(){
  const v=state.subscription||{},now=signIn(),manage=()=>settingsPage.open('account');
  appMenu.open($('sideAccount'),[
   v.connected?{heading:v.account_label||says.name,detail:now.trouble?now.text:says.plan()||says.name+' account'}:{heading:now.text,detail:now.act==='sign_in'?'You can record, edit and go live without it':''},
   ...(now.step&&now.act!=='usage'?[{text:now.step,run:now.run}]:[]),null,
   {text:'Settings',run:()=>settingsPage.open()},{text:'Keyboard shortcuts',run:()=>commandDesk.shortcuts()},
   ...(v.connected?[{text:'Account',run:manage},null,{text:'Sign out',run:async()=>{subscription(await api('auth',{action:'logout'}));toast('Signed out of Studio');}}]:[])],'Account','above');
 }

 const set=(el,name,value)=>{if(el.getAttribute(name)!==value)el.setAttribute(name,value);};
 // Runs on every refresh, so it writes only what changed.
 function paint(){
  if(!main())return;
  const animating=animationDesk.active(),rooms=$('rooms');
  set($('animateRow'),'aria-current',animating?'page':'false');
  if(['edit','color','audio'].includes(state.room))set(rooms.querySelector('[data-room=edit]'),'aria-current',animating?'false':'page');
  const live=rooms.querySelector('[data-room=live]'),taping=!!state.studio?.recording?.active;
  live.classList.toggle('on-air',!!(taping||state.streaming));
  // The red dot in words, for people who hear the page.
  set(live,'aria-description',[state.streaming&&'Live now',taping&&'Recording now'].filter(Boolean).join(', '));
  door();chats();account();microphone();
 }
 // The microphones people can hear now: in the scene that is showing, in a scene or a group inside it, and those that
 // belong to no scene, such as Mic/Aux from OBS. Those are heard in every scene. A hidden one is silent.
 let quieted=[];
 function micsHere(){
  if(state.scale||!state.studio)return [];
  const here=new Set(),used=new Set(),seen=new Set(),scenes=state.studio.scenes,now=current();
  const walk=(items,into,every)=>{
   for(const i of items||[]){
    if(!every&&i.transform?.visible===false)continue;
    into.add(i.source.id);walk(i.children,into,every);
    const inner=!every&&!seen.has(i.source.id)&&scenes.find(g=>g.id===i.source.id);
    if(inner){seen.add(inner.id);walk(inner.items,into);}
   }
  };
  if(now){seen.add(now.id);walk(now.items,here);}
  for(const g of scenes)walk(g.items,used,true);
  return appAudio.sources().filter(m=>m.kind==='audio_input'&&(here.has(m.id)||!used.has(m.id)));
 }
 // The scene to change it in: the one that is showing, when it is there.
 const homeOf=id=>[current(),...state.studio.scenes].find(g=>g?.items.some(i=>i.source.id===id));
 // What one press turns on again: those that the last press turned off, or the only one there is.
 function micsBack(all){const again=all.filter(m=>m.audio.muted&&quieted.includes(m.id));return again.length?again:all.length===1&&all[0].audio.muted?all:[];}
 function microphone(){
  const b=$('micQuick'),all=micsHere(),on=all.filter(appAudio.audible),back=micsBack(all),resting=streamer.breakActive();
  const say=list=>list.length>1?list.length+' microphones':list[0].name,key=state.settings?.shortcuts?.mute;
  const value=on.length?'on':all.length||resting?'muted':'none';
  const label=on.length?'Mute '+say(on):resting?'Everything is muted during the break':!all.length?'No microphone in this scene. Add one':
   back.length?'Unmute '+say(back):all.length>1?'The microphones are off. Choose one':all[0].name+' is not in the mix';
  if(b.dataset.state!==value){b.dataset.state=value;b.replaceChildren(icon(value==='on'?'mic':'muted'));}
  const title=label+(key&&(on.length||back.length)?' · '+key:'');
  if(b.title!==title){b.title=title;b.setAttribute('aria-label',label);}
  liveDesk.micChanged();roomTools.micPaint();
 }
 // Over an open window the key only turns microphones on and off. It opens nothing in its place.
 function micKey(e,act=()=>pressMic(!$('modalBackdrop').hidden||openAt.isOpen())){
  const key=state.settings?.shortcuts?.mute;
  if(!key||e.repeat||e.isComposing||settingsPage.ownsKeys()||shortcutText(e).toLowerCase()!==key.toLowerCase())return false;
  if(!e.ctrlKey&&!e.altKey&&!e.metaKey&&!/^F\d/.test(e.key)&&e.target.closest?.('input,textarea,select,[contenteditable=true]'))return false;
  e.preventDefault();e.stopImmediatePropagation();guarded(act)();return true;
 }
 // counting: in the countdown it only turns microphones off and on. No window opens over it.
 let micQueue=Promise.resolve(),micWaits=0;
 function pressMic(counting){micWaits++;const next=micQueue.then(()=>turnMic(counting));micQueue=next.catch(()=>{}).then(()=>{micWaits--;});return next;}
 // One sentence about who is heard now. changed: the microphone that somebody has just turned on or off.
 function micSays(changed){
  const all=micsHere(),on=all.filter(appAudio.audible),name=m=>'“'+m.name+'”',m=changed&&appAudio.sources().find(x=>x.id===changed);
  const rest=streamer.breakActive()?'Everything is muted during the break':'';
  if(m&&!all.includes(m))return appAudio.audible(m)?name(m)+' is on, but not in the scene that is showing':name(m)+' is off';
  if(!all.length)return rest||'No microphone in this scene';
  if(!on.length)return rest||(m||micsBack(all).length?all.length>1?'Microphones muted':'Microphone muted':'The microphones are off. Turn one on in Studio.');
  const only=on.some(x=>x.audio.tracks.includes(1))?'':', only for the recording',others=on.filter(x=>x!==m);
  if(all.length===1)return 'Microphone on'+only;
  if(m)return appAudio.audible(m)?name(m)+' is on'+only:name(m)+' is off. '+(others.length>1?others.length+' others are':name(others[0])+' is')+' still on';
  return (on.length===all.length?'Microphones on':on.length>1?on.length+' microphones on':name(on[0])+' is on')+only;
 }
 // Whatever mutes says so first. Then the key brings back exactly those, and no older choice.
 // Several at once: the list is taken before the first one, and set again after the last one.
 function remember(list=micsHere().filter(appAudio.audible).map(m=>m.id)){if(list.length)quieted=[...list];return [...quieted];}
 const forget=id=>{quieted=quieted.filter(x=>x!==id);};
 async function turnMic(counting){
  const all=micsHere(),on=all.filter(appAudio.audible),back=micsBack(all);
  if(on.length)await appAudio.mute('mic');
  else if(streamer.breakActive())return counting===true?toast(micSays()):void guarded(streamer.resume)();
  else if(back.length){
   const n=appAudio.hushes();
   for(const m of back)if(appAudio.hushes()===n)await patchMic(m,{muted:false});
   // Somebody muted while they were turned on: silence wins.
   if(appAudio.hushes()!==n){await appAudio.mute('mic');quieted=back.map(m=>m.id);}else{await fullRefresh();toast(micSays());}
  }
  else if(counting===true)return toast(micSays());
  // A window opens. The next press must not wait for it.
  else{const home=all.length===1&&homeOf(all[0].id);return void guarded(()=>home?roomTools.properties(all[0],home):deviceDesk.mics(current()))();}
  microphone();
 }
 // Pressed again at once: somebody turned it on by mistake and wants silence. It wins, also when the first press still works.
 async function hushMic(){
  const loud=()=>micsHere().some(appAudio.audible),first=micQueue;
  if(!micWaits&&!loud())return;
  try{await appAudio.mute('mic');}finally{await first;if(loud())await appAudio.mute('mic');}
  toast(micSays());
 }
 async function animate(){
  if(!animationDesk.active()&&!sceneDesk.scene()&&!current()){
   const body=node('div','side-notice'),make=button('New scene','New scene',()=>{closeModal();return roomTools.createScene();});
   make.className='commit';body.append(node('p','','Animate works on a scene.'),make);
   return modal('Animate',body,{width:300,home:'#animateRow'});
  }
  await animationDesk.open();
 }
 // A choice in a sidebar that lies over the work closes it again.
 function quick(fn){
  return guarded(async()=>{
   const over=sideOver;
   if(over){sideOver=false;applyLayout();}
   await fn();
  });
 }
 function install(){
  if(!main()){addEventListener('keydown',e=>micKey(e,()=>panels.post('mic-key')),true);return;}
  $('sideToggle').append(icon('toggle'));$('sideToggle').onclick=toggleSide;
  for(const [id,key,fn] of [['sideNewChat','write',studioChats.create],['headerFind','search',()=>openPalette()],['animateRow','animate',animate]]){
   const b=$(id);b.querySelector('.glyph')?.remove();b.prepend(icon(key));b.onclick=quick(fn);
  }
  $('sidePlugins').onclick=quick(()=>pluginsPage.toggle());
  for(const b of $('rooms').querySelectorAll('[data-room]'))b.onclick=quick(()=>{showRoom(b.dataset.room);$('main').focus({preventScroll:true});});
  $('sideChatList').append(icon('list'));
  $('sideChatList').onclick=()=>{
   const rows=studioChats.list();
   appMenu.open($('sideChatList'),[...(rows.length?rows.map(c=>({text:studioChats.title(c),current:c===studioChats.active(),run:()=>studioChats.open(c)})):[{heading:'No chats yet'}])],'Chats','right');
  };
  $('sideAccount').onclick=guarded(openAccount);account();
  $('side').addEventListener('keydown',walk);new ResizeObserver(roomy).observe($('sideScroll'));
  addEventListener('focusin',e=>{const part=parts().find(el=>el.contains(e.target));if(part&&e.target!==part&&!e.target.closest('.session-tools'))places.set(part,e.target);});
  $('micQuick').onclick=guarded(e=>e?.detail>1?hushMic():pressMic());
  // Full screen and Close stay in the chat's header. The rest is in More.
  const tools=$('chatToolsMenu'),more=$('aiPanel').querySelector('.chat-more');
  const fullButton=button('','Full screen',()=>fullScreen());fullButton.id='chatFull';more.before(fullButton);fullScreen(false);
  const item=(id,text,shape,fn)=>{
   const b=button('',text,()=>{more.click();return fn();});b.id=id;b.append(roomTools.icon(shape),node('span','',text));return b;
  };
  const find=$('findChat');find.append(node('span','','Find in chat'));find.addEventListener('click',()=>{if(!tools.hidden)more.click();});
  const memory=item('chatMemory','Use earlier messages','M4 5h16v11H9l-5 4zM8 9h8m-8 3h5',()=>chatUI.memory(!activeChat.include));
  const gone=item('chatDelete','Delete chat','M5 7h14M9 7V4h6v3M7 7l1 13h8l1-13',()=>studioChats.remove(studioChats.active()));
  tools.prepend(find,item('chatRename','Rename','M4 16l11-11 4 4L8 20H4zM13 7l4 4',renameActive),memory);tools.append(gone);
  more.addEventListener('click',()=>{memory.setAttribute('aria-pressed',String(activeChat.include));gone.disabled=studioChats.busy();});
  for(const b of document.querySelectorAll('#chatWelcome button'))b.onclick=guarded(()=>sendChat(b.textContent));
  // A reply starts and ends in sendChat. Watch what it changes on screen.
  new MutationObserver(chats).observe($('sendChat'),{attributes:true,attributeFilter:['disabled']});
  new MutationObserver(chats).observe($('chatThread'),{childList:true});
  new MutationObserver(chats).observe($('sessionName'),{childList:true,characterData:true,subtree:true});
  new MutationObserver(()=>{if($('aiPanel').hidden&&full)fullScreen(false);chats();}).observe($('aiPanel'),{attributes:true,attributeFilter:['hidden']});
  new MutationObserver(()=>{if(state.settings&&place()!==shape)applyLayout();}).observe(root,{attributes:true,attributeFilter:['class']});
  document.addEventListener('pointerdown',e=>{
   if(sideOver&&!e.target.closest('#side,#appMenu')){sideOver=false;applyLayout();}
   if(chatOver&&!e.target.closest('#aiPanel,#side,#appMenu,.mp-panel,#ask,#modalBackdrop,#contextPop,#undoBar,#toast')){chatOver=false;applyLayout();}
   if(e.target.closest('#deck,#movieBrowser,#drawerOpen,#appMenu,.movie-menu,#contextPop,#modalBackdrop,#utility'))return;
   if(roomOver){roomOver=false;applyLayout();}
   const media=mediaList();if(media?.over&&media.open)editorDesk.toggleMedia(false);
  },true);
  // A choice in a room panel over the work closes it. The wait leaves time for a double click.
  let choice=0;
  $('deck').addEventListener('click',e=>{
   if(!roomOver||e.ctrlKey||e.shiftKey||e.metaKey||!e.target.closest('.scene-label,.resource,.scene-row,.source-row,.cue-switch,.recording-row'))return;
   clearTimeout(choice);
   choice=setTimeout(()=>{
    if(!roomOver)return;
    const inside=$('deck').contains(document.activeElement);
    roomOver=false;applyLayout();if(inside)$('main').focus({preventScroll:true});
   },260);
  });
  // Silence must always be one key away: in a menu, in a question, in the countdown and in Studio's other windows.
  // While a plain letter is typed it stays a letter, and Settings decides for itself.
  addEventListener('keydown',micKey,true);
  addEventListener('keydown',e=>{
   if(e.key==='F6'&&!e.ctrlKey&&!e.altKey&&state.settings&&$('modalBackdrop').hidden&&$('countdown').hidden){
    e.preventDefault();e.stopImmediatePropagation();if(!e.repeat)nextPart(e.shiftKey);return;
   }
   if(e.key!=='Escape'||!covered()||!$('modalBackdrop').hidden||!$('askMenu').hidden||openAt.isOpen()||!$('countdown').hidden||e.target.closest?.('input,textarea'))return;
   if(shut()){e.preventDefault();e.stopImmediatePropagation();}
  },true);
 }
 return {install,arrange,paint,chats,account,signIn,undo,clearOffers,pressMic,hushMic,micKey,micSays,remember,forget,homeOf,micsHere:()=>micsHere(),micSettled:()=>micQueue,toggleSide,toggleRoom,openRoom,showChat,widest,animate,fullScreen,isFull:()=>full&&!$('aiPanel').hidden,widths:()=>({...now})};
})();
