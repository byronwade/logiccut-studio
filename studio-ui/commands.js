'use strict';

// The command menu searches the live workspace. No query leaves the app.
const commandDesk = (() => {
 const recent=[];
 let scope='All',returnTo=null;
 const shapes={
  Room:'M3 4h18v16H3zM10 4v16m0-10h11',
  Scene:'M3 5h18v14H3zM9 12h6m-3-3v6',
  Source:'M3 8l9-5 9 5-9 5-9-5zm0 4 9 5 9-5M3 16l9 5 9-5',
  Assistant:'M21 11c0 4.4-4 8-9 8-1.2 0-2.2-.1-3.2-.5L4 20l1.2-4C3.8 14.7 3 13 3 11c0-4.4 4-8 9-8s9 3.6 9 8zM8 11h.1m4 0h.1m4 0h.1',
  Settings:'M3 7h6m6 0h6M3 17h10m6 0h2M9 7a3 3 0 1 0 6 0 3 3 0 1 0-6 0m4 10a3 3 0 1 0 6 0 3 3 0 1 0-6 0',
  Edit:'M5 3l15 16M19 3 9 14M8 17a3 3 0 1 1-6 0 3 3 0 1 1 6 0',
  Audio:'M3 10v4m4-7v10m5-14v18m5-15v12m4-8v4',
  Inputs:'M3 5h12v14H3zM15 10l6-3v10l-6-3',
  Deliver:'M12 14V3M7 8l5-5 5 5M4 12v8h16v-8',
  Live:'M4 9a9 9 0 0 0 0 6M8 7a6 6 0 0 0 0 10m8-10a6 6 0 0 1 0 10m4-8a9 9 0 0 1 0 6M12 12h.1',
  Workspace:'M4 10V4h6m4 0h6v6M4 14v6h6m4 0h6v-6',
  Tool:'M4 6h16v12H4zM7 10l2 2-2 2m4 0h5'
 };
 const clean=s=>String(s).normalize('NFKD').toLocaleLowerCase().replace(/[\u0300-\u036f]/g,'').replace(/[^\p{Letter}\p{Number}]+/gu,' ').trim();
 const capital=s=>s[0].toUpperCase()+s.slice(1);
 // What people call it: a few everyday words for each thing that is already in the list, in small letters.
 const everyday={
  'Start recording':'record now|begin recording|start filming',
  'Stop recording':'end recording|finish recording|stop filming',
  'Recording controls':'rec|film|tape',
  'Mute microphone':'mute|mute me|mute mic|silence me',
  'Turn on microphone':'unmute|unmute me|unmute mic|microphone on',
  'Mixer':'volume|loud|quiet|louder|quieter|too quiet|music quieter',
  'Undo':'mistake|take back|go back|restore',
  'Stream controls':'broadcast|on air|end stream|go online',
  'Streaming destinations':'where to stream|stream to youtube|stream to twitch|stream key',
  'Show break screen and mute':'step away|hide me|pause stream',
  'Return from break':'return|back|end break|i am back',
  'Next scene':'change scene|cut to|switch',
  'Save replay':'instant replay|last seconds|clip it',
  'Set up a show':'getting started|first steps|tutorial|beginner',
  'Design a scene':'crop|resize|rotate|arrange',
  'Animate layers':'moving|fly in|slide in|zoom in',
  'Color room':'brighter|darker|warm|cold|exposure',
  'Edit room':'cut|crop|fade|speed|slow motion',
  'Open media':'cut a video|shorten',
  'Outputs room':'my recordings|last recording|saved recordings|my videos',
  'Export video':'save video|finished video|make a file',
  'Shorts export':'tiktok|reels|upright|vertical video',
  'Make versions':'tiktok|instagram|resize|other sizes',
  'Make captions from speech':'words on screen|closed captions|spoken words',
  'Upload a video to YouTube':'publish|post a video|share a video',
  'Projects':'my projects|old version|load',
  'Save version':'save|back up|save my work',
  'Test microphones':'no sound|can t hear|hear myself|sound check',
  'Cinema mode':'bigger|big picture|hide everything',
  'Keyboard shortcuts':'hotkeys|shortcuts|key list',
  'Feature list':'what can it do|new features|what s new',
  'Ask LogicCut':'question|help me|how do i|support'
 };
 const keycap=b=>b?.replaceAll('+',' ')||'';
 const scopes=['All','Actions','Scenes','Sources'];
 function bindings(){
  const shortcuts=state.settings.shortcuts;
  setText('commandBinding',keycap(shortcuts.palette));
  for(const [id,label,key]of [['headerInsert','Add to this scene','scene_insert']]){
   const b=$(id);if(b)b.title=label+(shortcuts[key]?' · '+shortcuts[key]:'');
  }
  for(const [sel,action,label] of [
   ['#cinemaToggle','cinema','Cinema mode'],['#deckToggle','left_drawer','Collapse panel'],
   ['#sideNewChat','new_chat','New chat'],['#sideToggle','sidebar',$('sideToggle').ariaLabel],['#aiToggle','ai',$('aiToggle').ariaLabel],['#helpButton','help','Keyboard shortcuts']
  ]){
   const el=document.querySelector(sel);
   el.title=label+(shortcuts[action]?' · '+shortcuts[action]:'');
  }
  for(const [sel,action] of [['#cinemaExit kbd','cinema'],['#cinemaCommand kbd','palette']]){
   const el=document.querySelector(sel);if(el)el.textContent=keycap(shortcuts[action]);
  }
  for(const room of document.querySelectorAll('#rooms [data-room]')){
   const key=shortcuts['room_'+room.dataset.room];
   room.title=room.ariaLabel+(key?' · '+key:'');
  }
 }
 function inspect(id){
  const item=liveSources().find(s=>s.id===id);
  if(!item){toast('This source is no longer in the current scene.');return;}
  showRoom('inputs');studioSidebar.openRoom();
  $('sourceSearch').value='';
  document.querySelector('[data-kind=""]').click();
  selectSource(item);
  const i=liveSources().findIndex(s=>s.id===id);
  $('sourceList').scrollTop=Math.max(0,i*sources.height-sources.height);
  roomTools.properties(item);
 }
 function catalog(){
  const list=[];
  const add=(name,group,run,tags='',key='',id=group+':'+name)=>{
   list.push({label:name,group,run,key,id,normal:clean(name),tags:tags.split('|').map(clean).filter(Boolean)});
  };
  const roomActions={
   inputs:['Add to scene','Connect microphone','Add camera','Find a scene'],
   edit:['Open media','Export selection','Export video','LogicCut processing'],
   live:['Find a scene','Streaming destinations','Connect microphone','Preview first'],
   audio:['Connect microphone','Filter microphones','LogicCut processing'],
   color:['Cycle composition guides','Cinema mode','Settings'],
   deliver:['Choose video for export','Shorts export','Streaming destinations']
  };
  const openChat=()=>{toggleAI(true);$('chatPrompt').focus();};
  add('Add to scene','Scenes',()=>sourcePicker(state.room==='design'?sceneDesk.scene():current()),'add source|insert|new input|add layer|media|image|color|browser|text|capture');
  add('Connect microphone','Audio',microphones,'mic|add microphone|audio input|sound|microphone');
  add('Phone camera','Inputs',droidcam,'droidcam|mobile camera');
  add('Filter microphones','Audio',()=>{
   showRoom('audio');
   if(state.settings.appearance.mixerStyle==='fold')$('foldMix').click();
   if($('mixerSearch').getClientRects().length)$('mixerSearch').focus();else microphones();
  },'mixer|audio tracks|microphones|routing');
  add('Find a scene','Inputs',()=>{open();changeScope('Scenes');},'scenes|list scenes|switch scenes');
  add('Find a source','Inputs',()=>{open();changeScope('Sources');},'sources|list sources|layers');
  add('Preview first','Live',actions.studio,'studio mode|toggle studio|preview program|check the next scene','studio');
  // Its name or an everyday word starts it. A partial match stays below the controls and never starts or stops anything.
  const taped=()=>!!(state.studio?.recording?.active||state.studio?.recording?.finalize_pending),taping=taped();
  add(taping?'Stop recording':'Start recording','Live',()=>taped()===taping?pressRecord():toast(taping?'The recording has already stopped.':'It is already recording.'));
  const heard=()=>studioSidebar.micsHere().some(appAudio.audible),hearing=heard();
  if(studioSidebar.micsHere().length&&!streamer.breakActive())
   add(hearing?'Mute microphone':'Turn on microphone','Live',()=>heard()===hearing&&!streamer.breakActive()?studioSidebar.pressMic():toast(studioSidebar.micSays()),'','mute');
  add('Mixer','Live',()=>{showRoom('live');if(!streamer.mixerOpen())streamer.toggleMixer();});
  if(state.room==='design')add('Undo','Scenes',()=>sceneDesk.undo(),'','','undo');
  else if(state.room==='edit'&&typeof editorDesk!=='undefined'&&editorDesk.active())add('Undo','Edit',()=>editorDesk.action({op:'undo'}),'','','undo');
  add('Recording controls','Live',()=>{showRoom('live');$('recordQuick').focus();},'record|start recording|stop recording');
  add('Stream controls','Live',()=>{showRoom('live');$('goLive').focus();},'go live|start stream|stop stream');
  add('Streaming destinations','Live',()=>showTab('streaming'),'rtmp|vault|platforms');
  add('Open media','Edit',()=>chooseMedia('logiccutFile','edit'),'choose media for editing|open file|import|load video|edit video|trim|in and out');
  add('LogicCut processing','Edit',()=>{showRoom('edit');showTab('logiccut');$('logiccutPreset').focus();},'crispvoice|silence|silence trim|speaker|processing preset');
  add('Export video','Deliver',()=>{showRoom('deliver');$('exportPreset').focus();},'export|render|queue|master');
  add('Choose video for export','Deliver',()=>chooseMedia('exportFile','deliver'),'file to export');
  add('Shorts export','Deliver',()=>{showRoom('deliver');$('exportPreset').value='shorts';$('exportPreset').dispatchEvent(new Event('change'));$('exportPreset').focus();},'shorts|vertical|portrait|9 16');
  timeline.commands(add);
  add('Ask LogicCut','Assistant',openChat,'chat|open chat|assistant|ai','ai');
  add('Close chat','Assistant',()=>toggleAI(false),'hide chat|close assistant');
  add('New chat','Assistant',studioChats.create,'new conversation','new_chat');
  add('Session conversations','Assistant',()=>{toggleAI(true);showChatList(true);},'chat history|previous chat|messages');
  add('View all scenes','Scenes',()=>sceneBoard.overview(),'show all scenes|overview|canvas');
  add('View active sources','Scenes',()=>sceneBoard.active(),'active inputs|enabled|multiview|wall');
  add('Design a scene','Room',()=>sceneDesk.open(current()?.id),'design|scenes|canvas|layers');
  sourceLibrary.commands(add);
  add('Titles and overlays','Tool',()=>webGraphics.library(state.room==='design'?sceneDesk.scene():current()),'insert graphic|title|graphic|overlay|template|html|lower third|countdown|clock');
  add('Show or hide sidebar','Workspace',actions.sidebar,'sidebar|navigation|menu','sidebar');
  add('Settings','Settings',appearanceSettings,'preferences|options');
  settingsPage.commands(add);
  add('Light / dark theme','Settings',toggleTheme,'toggle theme|brightness','theme');
  add('Cinema mode','Workspace',()=>toggleCinema(),'fullscreen|focus|full screen|theater','cinema');
  add('Cycle composition guides','Workspace',()=>$('guides').click(),'thirds|safe areas');
  if(native&&!panels.mode){
   add('Animation','Scenes',()=>motionSequence.open(),'motion|blender|cgi|3d character|pose|keyframe|model');
   const s=state.room==='design'?sceneDesk.scene():current();
   if(s&&motionSequence.recentFor(s,null))add('Resume animation draft','Scenes',()=>motionSequence.resume(s),'performance|model');
   if(s)add('Animate layers','Scenes',()=>layerMotion.open(s),'keyframe|layer motion|movement');
  }
  if(native)add('Feature list','Settings',()=>settingsPage.open('about'),'roadmap|feature tracker|build status|what works|checklist|release');
  add('Keyboard shortcuts','Settings',actions.help,'help|keys|shortcut list','help');
  add('Customize shortcuts','Settings',()=>shortcutSettings(true),'remap|keybindings|change shortcuts');
  add('Camera multiview','Inputs',()=>deviceDesk.view(true),'multiview|test camera|compare cameras|all cameras');
  add('Test microphones','Inputs',()=>deviceDesk.mics(),'test mic|mic level|check audio');
  add('New scene','Scenes',roomTools.createScene,'create scene|add scene');
  add('New workflow','Workspace',()=>pluginsPage.create(),'create plugin|macro|extension|automation');
  if(native)add('Scene lighting','Scenes',()=>lightsDesk.open(),'lights|lamps|panels|keylight');
  add('Live controls','Live',()=>liveDesk.controls(),'more|replay|marker|broadcast|streamer|virtual camera|separate feeds|guides');
  pluginsPage.commands(add);projectDesk.commands(add);director.commands(add);crewDesk.commands(add);appAudio.commands(add);streamer.commands(add);liveBoard.commands(add);soundboard.commands(add);streamSetup.commands(add);toolDesk.commands(add);channelDesk.commands(add);

  for(const room of roomNames){
   const name=room==='deliver'?'Outputs':room==='design'?'Scenes':room==='edit'?'Edit':room[0].toUpperCase()+room.slice(1);
   add(room==='plugins'?name:name+' room','Room',()=>showRoom(room),room==='plugins'?'connect apps|extensions|workflows|twitch|youtube|kick|discord':room,'room_'+room);
  }
  for(const key of ['A','B','C']){
   const slot=state.settings.workspaceSlots?.[key];
   if(slot)add('Use '+(slot.name||'layout '+key),'Workspace',()=>recallSlot(key),'recall workspace '+key+'|restore layout '+key);
  }
  for(const name of Object.keys(presets))add(name+' layout','Workspace',()=>applyPreset(name),'preset');
  for(const scene of state.studio.scenes)add(scene.name,'Scene',()=>state.room==='design'?sceneDesk.open(scene.id):switchScene(scene.name),'scene');
  if(!state.scale)for(const item of liveSources()){
   add(item.name,'Source',()=>inspect(item.id),sourceType(item)+'|inspect '+item.name,'','source:'+item.id);
  }
  for(const c of list){
   c.priority=(roomActions[state.room]||[]).indexOf(c.label);
   if(c.group!=='Source'&&c.group!=='Scene'&&everyday[c.label])c.tags.push(...everyday[c.label].split('|'));
  }
  return list;
 }
 // Exact names come first. Reserve loose letter matching for intentional abbreviations.
 // A word counts from its beginning, so "crop" is no microphone. Names that somebody typed are searched inside, too.
 function score(c,q){
  const own=c.group==='Scene'||c.group==='Source';
  let rank=c.normal===q?1100:c.tags.includes(q)?1000:
   c.normal.startsWith(q)?900:c.normal.includes(' '+q)?820:
   c.tags.some(t=>t.startsWith(q))?760:own&&c.normal.includes(q)?670:
   c.tags.some(t=>t.includes(' '+q))?600:0;
  if(!rank&&q.includes(' ')&&q.split(' ').every(w=>(' '+c.normal+' '+c.tags.join(' ')).includes((own?'':' ')+w)))rank=550;
  if(!rank&&q.length>=4&&!q.includes(' ')&&!/[aeiou]/.test(q)&&fuzzy(q,c.normal))rank=310;
  if(!rank)return 0;
  // Things to do come before settings, unless somebody typed the name of the setting.
  if(c.id.startsWith('set:')&&rank<1100)rank=100+rank/10;
  if(starts(c)&&rank<1000)rank=Math.min(rank,750);
  // In a hurry nothing may stand before the break, and during it nothing before the way back. "mute" alone does not ask for one.
  const rest=c.tags.includes('brb')&&(rank>=900||c.tags.some(t=>t.startsWith(q)))||c.label==='Return from break'&&rank>=900;
  return rank+(rest?200:0)+(c.priority>=0?14:0)+(c.group==='Tool'?-180:0)+(recent.includes(c.id)?6:0);
 }
 const starts=c=>c.label==='Start recording'||c.label==='Stop recording';
 function matches(c){
  if(scope==='All')return true;
  if(scope==='Actions')return c.group!=='Source'&&c.group!=='Scene';
  return scope===c.group+'s';
 }
 function active(index,scroll=true){
  const rows=$('commandList').children;
  const count=state.filtered.length;
  state.paletteIndex=count?(index+count)%count:0;
  for(let i=0;i<count;i++)rows[i].setAttribute('aria-selected',String(i===state.paletteIndex));
  const current=count?rows[state.paletteIndex]:null;
  if(current){
   $('commandSearch').setAttribute('aria-activedescendant',current.id);
   if(scroll)current.scrollIntoView({block:'nearest'});
  }else $('commandSearch').removeAttribute('aria-activedescendant');
 }
 function filter(){
  const q=clean($('commandSearch').value);
  let items=state.commands.filter(matches);
  const all=scope==='All'&&!q;
  if(q)items=items.map(c=>[score(c,q),c]).filter(([v])=>v>0).sort((a,b)=>b[0]-a[0]).map(([,c])=>c);
  else if(all){
   const suggestions=items.filter(c=>c.priority>=0).sort((a,b)=>a.priority-b.priority);
   const last=recent.map(id=>items.find(c=>c.id===id)).filter(Boolean);
   items=[...new Set([...last,...suggestions,...items.filter(c=>['Settings','Ask LogicCut','Keyboard shortcuts','Cinema mode'].includes(c.label)),...items.filter(c=>c.group==='Room')])];
  }
  const title=all?(recent.length?'Recent and suggested':'Suggested for '+(state.room==='design'?'Scenes':capital(state.room))):
   (items.length===1?'1 result':items.length+' results');
  setText('commandHeading',title);
  state.filtered=items.slice(0,120);
  const list=$('commandList');
  list.replaceChildren(...state.filtered.map((c,i)=>{
   const row=button('','Run '+c.label,()=>run(i));
   row.tabIndex=-1;row.className='command-row';row.id='command-option-'+i;
   row.setAttribute('role','option');
   const title=node('span','command-title',c.label);title.title=c.label;
   row.append(deskGlyph(shapes[c.group]||shapes.Tool),title,node('small','',c.group));
   const key=state.settings.shortcuts[c.key];
   if(key)row.append(node('kbd','',keycap(key)));
   row.onpointermove=()=>{if(state.paletteIndex!==i)active(i,false);};
   return row;
  }));
  if(!items.length){
   const text=!q&&scope==='Sources'?'No sources in this scene.':!q?'No items here.':'No matches. Try a different name or draft a question.';
   list.append(node('p','command-empty',text));
  }
  $('askMenu').classList.toggle('no-results',!items.length);
  list.scrollTop=0;active(0,false);
 }
 function changeScope(next){
  scope=next;
  for(const b of $('commandScopes').children)b.setAttribute('aria-pressed',String(b.textContent===scope));
  filter();$('commandSearch').focus();
 }
 function open(){
  if(!state.studio||!$('modalBackdrop').hidden)return;
  if(state.settings.appearance?.cinema)toggleCinema(false);
  studioHeader.close();
  const input=$('commandSearch');
  if($('askMenu').hidden){
   const prior=document.activeElement;
   if(!input.contains(prior)&&prior!==document.body)returnTo=prior;
   state.commands=catalog();
   $('askMenu').hidden=false;
   input.setAttribute('aria-expanded','true');
   changeScope('All');
  }else if(document.activeElement!==input)input.focus();
 }
 function close(restore=false){
  if($('askMenu').hidden)return;
  $('askMenu').hidden=true;
  const field=$('commandSearch');
  field.setAttribute('aria-expanded','false');field.removeAttribute('aria-activedescendant');
  const previous=returnTo;returnTo=null;
  if(restore){
   field.value='';
   const target=previous?.isConnected&&previous.getClientRects().length&&!previous.disabled?previous:$('main');
   target.focus({preventScroll:true});
  }
 }
 async function run(index){
  const c=state.filtered[index];if(!c)return;
  close(true);
  if(c.group!=='Source'&&c.group!=='Scene'&&c.group!=='Tool'&&!starts(c)){
   const prev=recent.indexOf(c.id);if(prev!==-1)recent.splice(prev,1);
   recent.unshift(c.id);recent.length=Math.min(3,recent.length);
  }
  await c.run();
 }
 function draft(){
  const text=$('commandSearch').value.trim();
  close(true);toggleAI(true);
  const input=$('chatPrompt');
  if(text){input.value+=(input.value?'\n':'')+text;input.oninput();}
  input.focus();
 }
 function install(){
  const input=$('commandSearch');
  // The field keeps the keyboard while a result is pressed. Without it the list was gone before the click arrived.
  $('askMenu').onpointerdown=e=>e.preventDefault();
  for(const name of scopes)$('commandScopes').append(button(name,'Search '+name.toLowerCase(),()=>changeScope(name),name===scope));
  input.onfocus=open;input.onclick=open;
  input.oninput=()=>{if($('askMenu').hidden)open();else filter();};
  input.onkeydown=guarded(async e=>{
   if(e.isComposing)return;
   const step={ArrowDown:1,ArrowUp:-1,PageDown:6,PageUp:-6}[e.key];
   if(step){
    e.preventDefault();open();
    const index=state.paletteIndex+step;
    active(Math.abs(step)===1?index:Math.max(0,Math.min(state.filtered.length-1,index)));
   }else if(e.key==='Enter'){
    e.preventDefault();open();
    if(e.shiftKey||!state.filtered.length)draft();else await run(state.paletteIndex);
   }
  });
  $('ask').addEventListener('focusout',()=>queueMicrotask(()=>{
   if(!$('ask').contains(document.activeElement))close();
  }));
 }
 function shortcuts(){
  const wrap=node('div','key-guide'),head=node('div','key-header');
  const filter=node('input');filter.type='search';filter.placeholder='Find an action or key';
  filter.setAttribute('aria-label','Search shortcuts');
  const message=node('p','key-message muted');
  const list=node('div','key-list'),entries=[];
  const footer=node('div','key-footer');
  function section(label,items){
   const group=node('section'),title=node('h3','',label);
   group.append(title);list.append(group);
   for(const [name,binding] of items){
    const row=node('div','shortcut-row');
    row.append(node('span','',name));
    row.append(node('kbd','',binding||'None'));
    group.append(row);entries.push({row,key:clean(label+' '+name+' '+binding)});
   }
  }
  function subset(keys){return keys.map(id=>[settingsPage.keyName(id),state.settings.shortcuts[id]||'']);}
  section('Workspace',subset(['projects','save_version','palette','ai','new_chat','sidebar','cinema','theme','left_drawer','right_drawer','ai_alt','help']));
  section('Scenes',subset(['scene_insert','scene_text','scene_shape','scene_all','scene_active']));
  section('Rooms',subset(roomNames.map(room=>'room_'+room)));
  section('Production',subset(['record','stream','mute','studio','transition']));
  section('Edit · With media open',[
   ['Play or pause','Space'],['Seek five seconds in the monitor','←   →'],
   ['Mark the start or end','I   O'],['Play selection','Shift+Space'],
   ['Clear selection','Alt+X'],['Add a marker','M']
  ]);
  section('Chat',[
   ['Search this chat','Ctrl+F'],['Choose context','@'],
   ['Recall a prompt in an empty draft','↑   ↓'],['Start a new line','Shift+Enter']
  ]);
  const empty=node('p','key-empty muted','No matching shortcuts.');empty.hidden=true;list.append(empty);
  filter.oninput=()=>{
   const q=clean(filter.value);
   for(const {row,key} of entries)row.hidden=q?!key.includes(q):!filter.value.trim()?false:!row.innerText.includes(filter.value.trim());
   for(const section of list.querySelectorAll('section'))section.hidden=!section.querySelector('.shortcut-row:not([hidden])');
   empty.hidden=entries.some(({row})=>!row.hidden);list.scrollTop=0;
  };
  head.append(deskGlyph('M16 16l5 5M10 17a7 7 0 1 1 0-14 7 7 0 1 1 0 14'),filter);
  message.textContent='Keys without Ctrl or Alt work outside text fields.';
  footer.append(button('Change shortcuts','Change shortcuts',()=>{closeModal();settingsPage.open('shortcuts');}));
  wrap.append(head,list,message,footer);modal('Keyboard shortcuts',wrap);
  filter.focus();
 }
 return {install,catalog,bindings,open,close,draft,cancel:()=>close(true),shortcuts};
})();

// Search by name inside the composer. Only the selected label and identifier become context.
function installComposerTools(){
 const input=$('chatPrompt'),options=$('contextMatches'),wrap=$('contextPicker');
 let hits=[],cursor=0,token=null,history=null;
 function dismiss(){
  if(!wrap.hidden){wrap.hidden=true;input.removeAttribute('aria-activedescendant');}
  token=null;hits=[];
 }
 function contextList(){
  const items=[];
  const clip=timeline.context();
  if(clip)items.push(clip);
  if(!state.scale){
   for(const s of liveSources())items.push({kind:sourceType(s),id:s.id,name:s.name});
   for(const m of liveMics())if(!items.some(x=>x.id===m.id))items.push({kind:'microphone',id:m.id,name:m.name});
  }
  for(const s of state.studio.scenes)items.push({kind:'scene',id:null,name:s.name});
  return items;
 }
 function pick(i){
  const match=hits[i];if(!match||!token)return;
  input.setRangeText('',token.start,token.end,'end');
  selectContext(match.kind,match.name,match.id);
  dismiss();input.oninput();input.focus();
 }
 function highlight(){
  for(let i=0;i<options.children.length;i++)options.children[i].setAttribute('aria-selected',String(i===cursor));
  const el=options.children[cursor];
  if(el){
   input.setAttribute('aria-activedescendant',el.id);el.scrollIntoView({block:'nearest'});
  }else input.removeAttribute('aria-activedescendant');
 }
 function refresh(){
  if(document.activeElement!==input||input.selectionStart!==input.selectionEnd||!state.studio)return dismiss();
  const before=input.value.slice(0,input.selectionStart);
  const match=before.match(/(?:^|\s)@([^@\n]{0,48})$/);
  if(!match)return dismiss();
  const query=match[1].trim().toLocaleLowerCase();
  const start=before.lastIndexOf('@');
  hits=contextList().filter(c=>(c.name+' '+c.kind.replaceAll('_',' ')).toLocaleLowerCase().includes(query)).slice(0,30);
  if(!hits.length)return dismiss();
  token={start,end:before.length};
  setChatIdeas(false);
  cursor=0;
  wrap.hidden=false;
  options.replaceChildren(...hits.map((hit,index)=>{
   const b=button('',hit.name,()=>pick(index));
   b.id='context-match-'+index;b.tabIndex=-1;b.setAttribute('role','option');
   const name=node('span','',hit.name);name.title=hit.name;
   b.append(sign(hit),name,node('small','',hit.kind.replaceAll('_',' ')));
   b.onpointerdown=e=>e.preventDefault();return b;
  }));
  highlight();
 }
 function recall(e){
  if(e.ctrlKey||e.metaKey||e.altKey||e.shiftKey||!['ArrowUp','ArrowDown'].includes(e.key))return;
  if(history&&(history.chat!==activeChat||history.last!==input.value))history=null;
  if(!history&&e.key==='ArrowUp'&&input.value===''){
   const prompts=[...$('chatThread').querySelectorAll('.chat-message.user')].map(m=>m._entry?.text||m.childNodes[1].textContent);
   if(prompts.length)history={prompts,index:prompts.length,chat:activeChat};
  }
  if(!history)return;
  e.preventDefault();
  history.index=Math.max(0,Math.min(history.prompts.length,history.index+(e.key==='ArrowDown'?1:-1)));
  input.value=history.last=history.prompts[history.index]||'';
  input.oninput();input.setSelectionRange(input.value.length,input.value.length);
  if(!input.value)history=null;
 }
 // Everything that can go along with a message, in one menu. Only what works is in it.
 const sign=item=>item.kind==='scene'?roomTools.icon('M12 3 3 8l9 5 9-5zM3 12.5l9 5 9-5'):item.kind==='clip'?roomTools.icon('M6 6l12 12M6 18 18 6M4 6a2 2 0 1 0 4 0 2 2 0 1 0-4 0M4 18a2 2 0 1 0 4 0 2 2 0 1 0-4 0'):sourceGlyph(item).firstChild;
 const about=c=>({text:c.name,icon:sign(c),run:()=>{selectContext(c.kind,c.name,c.id);input.focus();}});
 function things(){
  const all=contextList(),group=(name,list)=>list.length?[{heading:name},...list.map(about)]:[],mics=new Set(liveMics().map(m=>m.id)),kind=c=>mics.has(c.id)?'mic':['clip','scene'].includes(c.kind)?c.kind:'source',is=k=>all.filter(c=>kind(c)===k);
  const rows=[...is('clip').map(about),...group('Scenes',is('scene')),...group('In this scene',is('source')),...group('Microphones',is('mic'))];
  return rows.length?rows:[{text:'New scene',run:()=>roomTools.createScene()}];
 }
 function ideas(){
  const own=$('roomIdea'),put=text=>()=>{input.value=text;input.oninput();input.focus();input.setSelectionRange(text.length,text.length);};
  return [[own.textContent.trim(),own.dataset.draft],['List my scenes','List my scenes'],['Add a name tag','Add a name tag for '],['Add a stream chat box','Add a stream chat box']].map(([text,draft])=>({text,run:put(draft)}));
 }
 function plus(){
  dismiss();
  const here=!panels.mode;
  appMenu.open($('suggestChat'),[
   {text:'Scene or source',key:'@',icon:roomTools.icon('M12 3 3 8l9 5 9-5zM3 12.5l9 5 9-5'),more:things},
   {text:'Ideas',icon:roomTools.icon('M9 18h6M10 21h4M8.5 14.5a6 6 0 1 1 7 0c-.7.6-1 1.200-1 2h-5c0-.8-.3-1.400-1-2z'),more:ideas},
   null,
   ...(here?[{text:'Plugins',icon:roomTools.icon('M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM17 14v6M14 17h6'),run:()=>showRoom('plugins')}]:[]),
   {text:'Connected apps',icon:roomTools.icon('M9 14a4 4 0 0 0 6 0l5-5a4 4 0 0 0-6-6l-3 3M15 10a4 4 0 0 0-6 0l-5 5a4 4 0 0 0 6 6l3-3'),run:()=>settingsPage.open('apps')},
   null,
   {text:'Remember this conversation',icon:roomTools.icon('M4 5h16v11H9l-5 4zM8 9h8m-8 3h5'),checked:$('includeRecent').checked,run:()=>{$('includeRecent').click();input.focus();}}
  ],'Add to the message','above');
 }
 $('suggestChat').onclick=plus;
 input.addEventListener('input',e=>{history=null;if(!e.isComposing)refresh();});
 input.addEventListener('compositionend',refresh);
 input.addEventListener('blur',()=>{history=null;dismiss();});
 input.addEventListener('click',()=>{history=null;refresh();});
 input.onkeydown=e=>{
  if(e.isComposing)return;
  if(!wrap.hidden){
   if(e.key==='Escape'){e.preventDefault();dismiss();return;}
   if(['ArrowUp','ArrowDown'].includes(e.key)){
    e.preventDefault();cursor=(cursor+(e.key==='ArrowUp'?-1:1)+hits.length)%hits.length;highlight();return;
   }
   if(e.key==='Enter'||e.key==='Tab'&&!e.shiftKey){e.preventDefault();pick(cursor);return;}
   if(['ArrowLeft','ArrowRight','Home','End'].includes(e.key))dismiss();
  }else recall(e);
  if(e.key==='Enter'&&!e.shiftKey&&!e.altKey&&(state.settings?.appearance?.sendMode!=='modified'||e.ctrlKey||e.metaKey)){
   e.preventDefault();
   if(!$('sendChat').disabled)sendChat(input.value);
  }
 };
}
