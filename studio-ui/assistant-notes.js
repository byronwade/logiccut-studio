'use strict';
// What the assistant should always know: the person's own instructions, how it answers, and the lines it remembers.
// The program keeps them, locked for this Windows account, and adds them to a message by itself. Here they are only
// shown and changed. With a program that has no notes yet, nothing of this appears.
const assistantNotes=(()=>{
 const NS='assistant_notes',places=['everywhere','project'],most=4000;
 let notes=null,problem='',missing=false,project=null,stamp=0,reading=null,lifted='';
 const on=()=>!!notes||!!problem;
 const here=()=>projectDesk.summary?.()?.id||null;
 const visit=()=>projectDesk.windowTicket?.()??null;
 const key=()=>JSON.stringify([here(),visit()]);
 const changed='The project changed. Open Memory again.';
 let turn=null,serial=0,loaded=0;
 const clean=text=>String(text||'').toLowerCase().replace(/[’']/g,'').replace(/[^\p{L}\p{N}]+/gu,' ').trim();
 const known=where=>notes?.[where]?.lines||[];
 const all=()=>places.flatMap(where=>known(where).map(l=>({...l,where})));
 const mark='M6 4h12v17l-6-4-6 4z';
 const quoted=text=>'“'+text+'”';

 // ---- The program
 async function call(op,args={}){
  const bound=key(),id=++serial;
  if(op!=='read'&&(project!==bound||projectDesk.loading()))throw Error(changed);
  const v=await api(NS,{op,...args,notes_context:{project:here(),open:visit()}});
  if(bound!==key())throw Error(changed);
  if(v?.everywhere&&id>loaded){loaded=id;notes=v;problem='';project=bound;stamp++;}
  return v;
 }
 function read(){
  const bound=key();
  if(reading?.bound===bound)return reading.task;
  if(project!==bound){notes=null;problem='';stamp++;}
  const task=call('read').catch(e=>{
   if(bound!==key())return;
   const text=e.message||String(e);
   if(/Unknown Studio operation/i.test(text))missing=true;else{notes=null;problem=text;project=bound;stamp++;}
  }).finally(()=>{if(reading?.task===task)reading=null;});
  reading={task,bound};
  return task;
 }
 // A late reply cannot repopulate the panel for a different project.
 const stale=()=>!missing&&(!on()||project!==key());
 function fresh(){if(stale()&&!projectDesk.loading())read();}
 async function current(){
  const bound=key();
  if(stale())await read();
  if(key()!==bound)throw Error(changed);
 }

 // ---- Chat page of Settings: how it behaves
 // One answer in every tone and length. It is written here, no model is asked for it.
 const samples={
  neutral:['The logo is hidden.','The logo is hidden in Main camera. Your viewers don’t see it anymore.','I hid it and didn’t delete it, so its place, size and animation stay as they were. Say “show the logo” to bring it back.'],
  friendly:['Done, the logo is hidden!','All set! The logo is hidden in Main camera, so your viewers don’t see it anymore.','I only hid it, so its place, size and animation are still there. Just say “show the logo” when you want it back.'],
  direct:['Logo hidden.','Logo hidden in Main camera. Viewers don’t see it.','Hidden, not deleted: place, size and animation stay. “Show the logo” brings it back.']
 };
 function sample(){
  const [a,b,c]=samples[notes?.tone]||samples.neutral;
  return notes?.length==='detailed'?b+' '+c:notes?.length==='normal'?b:a;
 }
 function sampleBox(){
  const el=node('div','notes-sample');el.append(node('small','','For example, after “Hide the logo”'),node('p',''));
  el.put=text=>{el.lastChild.textContent=text;};return el;
 }
 function instructions(where){
  const id='notes-'+where,el=node('div','notes-box'),head=node('div','notes-head'),name=node('label','',where==='everywhere'?'Everywhere':'This project'),said=node('small','notes-said'),field=node('textarea');
  name.htmlFor=field.id=id;said.setAttribute('role','status');
  field.rows=3;field.spellcheck=true;
  field.placeholder=where==='everywhere'?'For example: Answer in German. Use my brand colors, navy and orange. Never cover faces.':'For example: This is a cooking show for beginners. Titles are always white.';
  head.append(name,said);el.append(head,field);
  let saved='',timer=0,queue=Promise.resolve(),owner=project,saving=0;
  const grow=()=>{field.style.height='auto';field.style.height=Math.min(260,Math.max(72,field.scrollHeight+2))+'px';};
  const say=(text,bad=false)=>{said.textContent=text;said.classList.toggle('set-bad',bad);};
  const save=()=>{
   clearTimeout(timer);
   const text=field.value,mine=owner;if(!saving&&text.trim()===saved.trim()){say('');return queue;}
   if(text.length>most){say('Keep it under '+most.toLocaleString('en-US')+' letters. Now: '+text.length.toLocaleString('en-US')+'.',true);return queue;}
   saving++;
   return queue=queue.then(async()=>{
    // The text belongs to the project it was written in.
    if(mine!==key()||mine!==owner)return;
    try{
     if(text.trim()!==saved.trim())await call('save',{where,instructions:text});
     if(mine!==owner)return;
     saved=notes[where]?.instructions||'';if(field.value===text)say(text.trim()?'Saved':'Removed');
    }catch(e){if(mine===owner&&field.value===text)say(e.message||String(e),true);}
   }).finally(()=>{saving--;});
  };
  field.oninput=()=>{clearTimeout(timer);if(owner!==key()){say(changed,true);return;}grow();say(field.value.length>most*.9?field.value.length.toLocaleString('en-US')+' of '+most.toLocaleString('en-US')+' letters':'');timer=setTimeout(save,900);};
  field.onchange=save;
  // Escape in a text ends the typing. It does not close Settings.
  field.dataset.notesEditor='';
  field.leaveNotes=()=>{field.blur();return save();};
  el.put=()=>{
   const shut=where==='project'&&!notes?.project,next=notes?.[where]?.instructions||'';
   if(owner!==project){clearTimeout(timer);owner=project;field.value=saved=next;say('');}
   field.disabled=shut;if(shut)say('Save this project first. Then it can have its own.');
   if(!saving&&next!==saved&&(document.activeElement!==field||field.value.trim()===saved.trim())){saved=next;field.value=next;if(!shut)say('');}
   requestAnimationFrame(grow);
  };
  return el;
 }
 const set=(key,value)=>call('save',{where:'everywhere',[key]:value});
 function behaves(){
  if(!notes)return [];
  return [{title:'How it behaves',note:'When you ask AI for help, Studio sends these instructions to the company whose model you use. Studio still asks for approval before sensitive changes.',rows:[
   {id:'notes-everywhere',title:'Your instructions, everywhere',words:'custom instructions system prompt rules always how it behaves',kind:'own',quiet:true,make:()=>instructions('everywhere'),value:()=>stamp},
   {id:'notes-project',title:'Your instructions for this project',words:'custom instructions system prompt rules',kind:'own',quiet:true,make:()=>instructions('project'),value:()=>stamp},
   {id:'notes-tone',title:'Tone',words:'friendly direct neutral style voice personality',kind:'pick',choices:[['neutral','Neutral'],['friendly','Friendly'],['direct','Direct']],value:()=>notes?.tone,change:v=>set('tone',v)},
   {id:'notes-length',title:'Length of answers',words:'short long detailed brief',kind:'pick',choices:[['short','Short'],['normal','Normal'],['detailed','Detailed']],value:()=>notes?.length,change:v=>set('length',v)},
   {id:'notes-sample',title:'Example',kind:'own',quiet:true,make:sampleBox,value:sample}]}];
 }
 // "Reset" of the page puts tone and length back. What the person wrote stays.
 async function standard(){
  if(!notes)return ()=>{};
  const {tone,length}=notes;await call('save',{where:'everywhere',tone:'neutral',length:'short'});
  return ()=>call('save',{where:'everywhere',tone,length});
 }

 // ---- Memory page of Settings
 const groups={me:'About you',project:'About this project',like:'How you like things'};
 const day=at=>{const d=new Date(at);return isNaN(d)?'':d.toLocaleDateString('en-US',{month:'short',day:'numeric',...(d.getFullYear()===new Date().getFullYear()?{}:{year:'numeric'})});};
 const placeName=where=>where==='everywhere'?'Everywhere':'This project';
 function press(text,label,run,klass='quiet'){const b=button(text,label,run);b.className=('set-button '+klass).trim();return b;}
 function lines(){
  const root=node('div','notes');
  let edit=null,ask=false,find='',seen='',shown='';
  const again=()=>{shown='';draw();};
  function form(where,l){
   const el=node('form','set-form'),field=node('label','set-field notes-field'),input=node('input'),counts=node('div','notes-counts'),pick=node('div','set-pick'),bad=node('small','set-bad'),acts=node('div','set-acts');
   Object.assign(input,{value:edit.text,maxLength:300,autocomplete:'off',placeholder:'For example: Titles always fade in, never slide.'});
   input.setAttribute('aria-label','What to remember');input.oninput=()=>{edit.text=input.value;bad.textContent='';};
   field.append(input);
   pick.setAttribute('role','radiogroup');pick.setAttribute('aria-label','Where it counts');
   for(const to of notes.project?places:['everywhere']){
    const item=node('label'),radio=node('input');Object.assign(radio,{type:'radio',name:'notes-where',value:to,checked:edit.to===to});
    radio.onchange=()=>{edit.to=to;};item.append(radio,node('span','',placeName(to)));pick.append(item);
   }
   const save=node('button','set-button set-main','Save');save.type='submit';
   const editing=edit;
   const leave=()=>{if(edit!==editing)return;const back=editing.id;edit=null;again();(root.querySelector('[data-line="'+(back||'')+'"] button')||root.querySelector('[data-add="'+where+'"]'))?.focus({preventScroll:true});};
   acts.append(press('Cancel','Cancel',leave),save);counts.append(pick,acts);el.append(field,bad,counts);
   el.dataset.notesEditor='';el.leaveNotes=leave;
   el.onsubmit=async e=>{
    e.preventDefault();save.disabled=true;
    try{
     const text=input.value.trim(),to=edit.to;
     if(!l){const v=await call('add',{where:to,text,group:to==='project'?'project':'like'});if(!v.added.new){bad.textContent='This is remembered already.';return;}}
     else{
      if(text!==l.text)await call('edit',{where,id:l.id,text});
      if(to!==where)await call('move',{where,id:l.id});
     }
     leave();
    }catch(e){bad.textContent=e.message||String(e);}finally{
     save.disabled=false;
     // Disabling Save during the request can leave keyboard focus on the document.
     if(edit===editing&&el.isConnected&&bad.textContent&&document.activeElement===document.body)input.focus();
    }
   };
   return el;
  }
  function row(where,l){
   if(edit&&edit.id===l.id)return form(where,l);
   const el=node('div','set-row notes-line'),text=node('div','set-text'),acts=node('div','set-acts');el.dataset.line=l.id;
   text.append(node('b','',l.text),node('small','',[groups[l.group],day(l.at)].filter(Boolean).join(' · ')));
   acts.append(press('Edit','Edit '+quoted(l.text),()=>{edit={id:l.id,where,to:where,text:l.text};again();root.querySelector('.set-form input')?.focus();}),
    press('Delete','Delete '+quoted(l.text),guarded(async()=>{
     await call('remove',{where,id:l.id});draw();
     studioSidebar.undo('Deleted from memory',guarded(async()=>{await call('back',{where,id:l.id});}),{stays:true});
    })));
   el.append(text,acts);return el;
  }
  function section(where){
   const el=node('section','set-group'),card=node('div','set-card'),list=known(where).slice().reverse().filter(l=>!find||clean(l.text).includes(clean(find)));
   el.append(node('h3','',placeName(where)));
   if(where==='project'&&!notes.project){el.append(node('p','set-about','Save this project first. Then the assistant can remember things only for it.'));return el;}
   card.append(...list.map(l=>row(where,l)));
   if(!list.length&&(find||!edit||edit.id||edit.where!==where))card.append(node('p','notes-none',find?'Nothing found.':where==='everywhere'?'Nothing yet. Write “remember that …” in the chat, or add it here.':'Nothing yet.'));
   if(edit&&!edit.id&&edit.where===where)card.append(form(where,null));
   else if(!find){const add=press('Add','Add a line, '+placeName(where).toLowerCase(),()=>{edit={id:'',where,to:where,text:''};again();root.querySelector('.set-form input')?.focus();});add.dataset.add=where;add.classList.add('notes-add');card.append(add);}
   el.append(card);return el;
  }
  function removed(){
   const list=places.flatMap(where=>(notes[where]?.removed||[]).map(l=>({...l,where}))).sort((a,b)=>a.removed<b.removed?1:-1);
   if(!list.length)return '';
   const el=node('details','set-group'),card=node('div','set-card');el.dataset.fold='removed';
   el.append(node('summary','','Removed'),node('p','set-about','Not used anymore. Each line is erased 30 days after you removed it.'));
   for(const l of list){
    const one=node('div','set-row notes-line'),text=node('div','set-text'),acts=node('div','set-acts');
    text.append(node('b','',l.text),node('small','',placeName(l.where)+' · removed '+day(l.removed)));
    acts.append(press('Put back','Put back '+quoted(l.text),guarded(async()=>{await call('back',{where:l.where,id:l.id});draw();})),
     press('Erase now','Erase '+quoted(l.text)+' now',guarded(async()=>{await call('erase',{where:l.where,id:l.id});draw();})));
    one.append(text,acts);card.append(one);
   }
   el.append(card);return el;
  }
  // Word for word what the program puts before a message.
  function along(){
   const el=node('details','set-group'),text=node('pre','notes-along');el.dataset.fold='along';
   el.append(node('summary','','What goes along with your next message'),node('p','set-about','Your instructions and these lines, word for word. The message itself and what it needs from your project come on top.'),text);
   el.ontoggle=()=>{if(el.open)call('preview',{memory:activeChat.remember!==false}).then(v=>{text.textContent=v.preview||'Nothing of yours goes along.';},e=>{text.textContent=e.message||String(e);});};
   return el;
  }
  function foot(){
   const el=node('div','notes-foot'),count=all().length+places.reduce((n,w)=>n+(notes[w]?.removed?.length||0),0);
   if(!count)return '';
   if(!ask){
    el.append(press('Copy as text','Copy what the assistant remembers as text',guarded(async()=>{
     const part=where=>known(where).length?[placeName(where),...known(where).map(l=>'- '+l.text),'']:[];
     await navigator.clipboard.writeText(places.flatMap(part).join('\n').trim()+'\n');toast('Copied');
    })),press('Delete all…','Delete all it remembers',()=>{ask=true;again();root.querySelector('.notes-foot .danger')?.focus();}));
    return el;
   }
   const words=node('span','','Erase everything it remembers, also what was removed? This can’t be taken back.'),wipe=async list=>{for(const where of list)await call('clear',{where});ask=false;again();};
   el.classList.add('asks');el.append(words,press('Cancel','Cancel',()=>{ask=false;again();}));
   if(notes.project&&(known('project').length||notes.project.removed.length))el.append(press('Only this project','Erase only what it remembers for this project',guarded(()=>wipe(['project']))));
   el.append(press('Erase all','Erase everything it remembers',guarded(()=>wipe(notes.project?places:['everywhere'])),'danger'));
   return el;
  }
  function draw(){
   const key=JSON.stringify([notes,problem,find]);if(key===shown)return;shown=key;
   const open=[...root.querySelectorAll('details[open]')].map(d=>d.dataset.fold),field=document.activeElement?.closest?.('.notes-find')?document.activeElement:null;
   if(!notes){root.replaceChildren(node('p','set-about',problem));return;}
   const parts=[];
   if(all().length>8||find){
    let box=root.querySelector('.notes-find');
    if(!box){box=node('label','notes-find');const input=node('input');Object.assign(input,{type:'search',placeholder:'Search memory',autocomplete:'off',spellcheck:false});input.setAttribute('aria-label','Search memory');input.oninput=()=>{find=input.value;draw();};
     input.dataset.notesEditor='';
     input.leaveNotes=()=>{if(!input.value)return input.blur();input.value=find='';draw();};
     box.append(input);}
    parts.push(box);
   }
   root.replaceChildren(...[...parts,...places.map(section),removed(),along(),foot()].filter(Boolean));
   for(const fold of open){const d=root.querySelector('[data-fold="'+fold+'"]');if(d)d.open=true;}
   field?.focus({preventScroll:true});
  }
  root.put=()=>{if(seen!==stamp){seen=stamp;draw();}};
  return root;
 }
 const memory=()=>[
  {rows:[
   {id:'notes-use',title:'Use memory',note:'For chats with memory on, Studio sends the notes below to the company whose model you use.',kind:'flag',words:'remember memory off',value:()=>!!notes?.use_memory,change:v=>set('use_memory',v),when:()=>!!notes},
   {id:'notes-learn',title:'Learn by itself',note:'Studio can save preferences you type, such as “Always fade in titles.” Each new note appears below the reply with an Undo button.',kind:'flag',words:'learn remember automatically',
    value:()=>!!notes?.learn,change:v=>set('learn',v),lock:()=>notes?.use_memory?'':'Turn on “Use memory” first.',when:()=>!!notes}]},
  {bare:true,rows:[{id:'notes-lines',title:'What it remembers',words:'facts about me forget delete edit',kind:'own',quiet:true,make:lines,value:()=>stamp+problem}]}];

 // ---- The chat
 // Text that was pasted is somebody's text. Nothing is learned from it by itself.
 const lift=text=>{lifted=(lifted+'\n'+text).slice(-20000);};
 const pasted=text=>{const v=clean(text);return !!lifted&&lifted.split('\n').some(l=>clean(l).length>7&&v.includes(clean(l)));};
 const entry=(kind,l,more={})=>({key:chatUI.id(),kind,id:l.id,text:l.text,where:l.where,...more});
 // What was kept from a message, as entries for the line under the answer.
 function kept(heard){
  return heard.lines.map(l=>{
   const old=(l.before||[]).map(id=>notes[l.where]?.removed.find(r=>r.id===id)?.text).filter(Boolean).join(', ');
   return entry(l.new?'kept':'known',l,{before:l.before||[],old});
  });
 }
 async function hear(prompt,again=false){
  const owner=turn,same=()=>owner&&owner===turn&&owner.key===key()&&owner.chat===activeChat;
  if(!same())return [];
  try{await current();}catch{return [];}
  if(!same()||again||!notes||activeChat.remember===false)return [];
  // The first save can assign an id while the reply is on its way. Never
  // attach another turn's learned note or failure to the current answer.
  try{
   const v=await call('heard',{text:prompt,pasted:owner.pasted});
   return same()?kept(v.heard).filter(k=>k.kind==='kept'):[];
  }catch(e){return same()?[{key:chatUI.id(),kind:'failed',text:e.message||String(e)}]:[];}
 }
 // For the answer that is about to be shown.
 async function meta(m,prompt,again=false){
  if(m?.kept)return m;
  const list=await hear(prompt,again);
  return list.length?{...m,kept:list}:m;
 }
 // The answer failed or was stopped. What was kept is said all the same.
 async function late(prompt,again=false){
  const list=(await hear(prompt,again)).filter(k=>k.kind==='kept');
  if(list.length)chatMessage('assistant',list.length===1?'I kept one thing from this message.':'I kept two things from this message.','Local',{kept:list});
 }
 const sentence=k=>k.undone?'Taken back: '+(k.text||'the change')
  :k.kind==='kept'?(k.old?'Updated':'Remembered')+(k.where==='project'?' for this project: ':': ')+k.text
  :k.kind==='known'?'Remembered already: '+k.text
  :k.kind==='forgot'?'Forgotten: '+k.text
  :k.kind==='failed'?k.text:'';
 function row(list){
  const el=node('div','notes-kept');
  for(const k of list){
   const one=node('p'),text=node('span','',sentence(k));if(k.old&&!k.undone)text.append(node('small','','Before: '+k.old));
   if(text.textContent)one.append(roomTools.icon(mark),text);
   if(!k.undone&&['kept','forgot','setting','chat'].includes(k.kind))one.append(press('Undo','Undo'+(k.text?': '+sentence(k):''),()=>chatUI.act('notes',{undo:k.key}),''));
   if(k.kind!=='chat')one.append(press(k.kind==='setting'?'Settings':'View',k.kind==='setting'?'Open how it behaves':'Open Memory',()=>settingsPage.open(...(k.kind==='setting'?['chat','notes-length']:['memory'])),''));
   el.append(one);
  }
  return el;
 }
 // Undo from the chat. In the floating chat it is asked of the main window, so only this one changes anything.
 async function run({undo}){
  const all=[...$('chatThread').children],m=all.find(m=>m._entry?.meta?.kept?.some(k=>k.key===undo)),k=m?._entry.meta.kept.find(k=>k.key===undo);
  if(!k||k.undone)return;
  if(k.kind==='setting')await call('save',{where:'everywhere',length:k.before});
  else if(k.kind==='chat'){activeChat.remember=k.before;touch();}
  else if(k.kind==='forgot')await call('back',{where:k.where,id:k.id});
  else{await call('erase',{where:k.where,id:k.id});for(const id of k.before)await call('back',{where:k.where,id});}
  k.undone=true;m.querySelector('.notes-kept')?.replaceWith(row(m._entry.meta.kept));panels.syncChat(true);
 }
 const touch=()=>{if(typeof chatStore!=='undefined')chatStore.touch(activeChat);};
 const name=()=>all().map(l=>l.text.match(/^(?:my name is|call me|i am called|i’m called|i'm called)\s+(.{1,60}?)[.!]?$/i)?.[1]).filter(Boolean).at(-1)||'';
 const small=new Set('i me my mine the a an is are am be to of in for that this it and or about you your'.split(' '));
 const parts=text=>clean(text).split(' ').filter(w=>w&&!small.has(w));

 // What the chat answers by itself, without sending anything. null means: not for the memory.
 async function prompt(text){
  turn={key:key(),chat:activeChat,pasted:pasted(text)};lifted='';
  await current();
  if(!notes){
   if(problem&&/^(?:please )?(?:remember|keep in mind|forget|what do you remember)\b/i.test(text.trim()))return {reply:'Open Memory in Settings before trying again.',meta:{kept:[]}};
   return null;
  }
  const line=text.trim(),q=line.replace(/[.!\s]+$/,'');
  if(/\n/.test(line)||line.length>340)return null;
  if(/^(?:please )?(?:remember|keep in mind)\b/i.test(q)&&!/\?$/.test(q)){
   if(/^(?:please )?remember (?:this|the) (?:chat|conversation)(?: again)?$/i.test(q))return changeMemory(true);
   if(turn.pasted)return {reply:'I didn’t save pasted text. To keep it, add a line in Settings under Memory.',meta:{kept:[]}};
   const v=await call('heard',{text:line}),{refused}=v.heard,list=kept(v.heard);
   if(refused)return {reply:refused};
   return list.length?{reply:list.some(k=>k.kind==='kept')?'I’ll remember that.':'I remember that already.',meta:{kept:list}}:null;
  }
  if(/^(?:please )?(?:don[’']?t|do not) (?:remember (?:this|the) (?:chat|conversation)|use (?:your |my )?memory (?:in|for) this (?:chat|conversation))$/i.test(q))return changeMemory(false);
  if(/^(?:please )?use (?:your |my )?memory (?:in|for) this (?:chat|conversation)(?: again)?$/i.test(q))return changeMemory(true);
  if(/^(?:(?:so )?what (?:do you (?:remember|know)(?: about (?:me|this project))?|have you remembered)|(?:show|open|list)(?: me)? (?:your |my |the )?memory(?: page)?)\??$/i.test(q)){
   const said=where=>known(where).length?['**'+placeName(where)+'**',...known(where).map(l=>'- '+l.text)]:[],list=places.flatMap(said);
   return {reply:list.length?list.join('\n'):'Nothing yet. Write “remember that …”, or add it in Settings, Memory.',meta:{kept:[{key:chatUI.id(),kind:'look',text:''}]}};
  }
  const gone=q.match(/^(?:please )?forget (.+)$/i)?.[1];
  if(gone)return forget(gone);
  const long=q.match(/^(?:please )?(?:from now on,? )?(?:please )?(?:keep|make) (?:your |the |all (?:your )?)?(?:answers|replies) (?:to be )?(short|shorter|brief|normal|longer|long|detailed|more detailed)(?: from now on| always)?$/i)?.[1]
   ||q.match(/^(?:please )?(?:from now on,? )?(?:give me )?(short|shorter|brief|normal|longer|long|detailed|more detailed) (?:answers|replies)(?: from now on| always)?(?:,? please)?$/i)?.[1];
  if(long){
   const before=notes.length,to=/short|brief/i.test(long)?'short':/detailed/i.test(long)?'detailed':/^normal$/i.test(long)?'normal':before==='short'?'normal':'detailed';
   if(to===before)return {reply:'Answers are '+({short:'short',normal:'a few sentences long',detailed:'detailed'})[to]+' already.',meta:{kept:[]}};
   await call('save',{where:'everywhere',length:to});
   return {reply:'Answers are '+({short:'short',normal:'a few sentences long',detailed:'detailed'})[to]+' from now on.',meta:{kept:[{key:chatUI.id(),kind:'setting',before,text:''}]}};
  }
  // "Add a box with my name": the name is known here, so it is put in before anybody reads the sentence.
  if(/^(?:please )?(?:add|make|create|put|insert|place|show)\b.*\b(?:with|saying|for) my name\b(?: (?:on|in) it)?$/i.test(q)){
   if(activeChat.remember===false||!notes.use_memory)return {reply:'Memory is off. Tell me what name to put in the box.'};
   const who=name();
   if(!who)return {reply:'I don’t know your name yet. Write “my name is …” and I’ll keep it.'};
   return studioCopilot.prompt(q.replace(/\bmy name\b/i,who),studioCopilot.context());
  }
  return null;
 }
 function changeMemory(remember){
  const before=activeChat.remember!==false;
  if(before===remember)return {reply:remember?'This chat uses the memory already.':'This chat doesn’t use the memory already.',meta:{kept:[]}};
  activeChat.remember=remember;touch();
  return {reply:remember?'This chat uses the memory again.':'This chat doesn’t use the memory, and nothing is learned from it. Your own instructions still go along.',meta:{kept:[{key:chatUI.id(),kind:'chat',before,text:''}]}};
 }
 async function forget(what){
  const plain=what.replace(/^(?:that|about|the line|what (?:i|you) (?:said|know|remember) about|everything about)\s+/i,'').replace(/^["“']|["”']$/g,'');
  if(/^(?:everything|all(?: of it| that)?|all (?:your|my) memory|your memory)$/i.test(what))return {reply:'You can delete everything at once in Memory.',meta:{kept:[{key:chatUI.id(),kind:'look',text:''}]}};
  if(/^(?:that|this|it|the last (?:one|line|thing))$/i.test(what)){
   // An open question is answered first. Then it is the last line that this chat kept. Without one, "forget it" is not about the memory.
   if(activeChat.pending)return null;
   const last=[...$('chatThread').children].flatMap(m=>m._entry?.meta?.kept||[]).filter(k=>k.kind==='kept'&&!k.undone).at(-1),l=last&&all().find(l=>l.id===last.id);
   return l?drop(l):null;
  }
  const words=parts(plain),exact=all().filter(l=>clean(l.text)===clean(plain)),found=exact.length?exact:words.length?all().filter(l=>{const has=new Set(clean(l.text).split(' '));return words.every(w=>has.has(w));}):[];
  if(found.length===1)return drop(found[0]);
  if(found.length)return {reply:'Which one should I forget?\n'+found.slice(0,6).map(l=>'- '+l.text).join('\n'),meta:{kept:[],options:found.slice(0,6).map(l=>({title:l.text.length>44?l.text.slice(0,43).trim()+'…':l.text,value:'Forget “'+l.text+'”'}))}};
  // "Forget my phone number" gets an honest answer. "Forget the last scene" is for the assistant.
  return /\b(?:my|me|i|name)\b/i.test(what)||/^(?:that|about) /i.test(what)?{reply:'I don’t remember anything about that.',meta:{kept:[]}}:null;
 }
 async function drop(l){
  await call('remove',{where:l.where,id:l.id});
  return {reply:'I forgot it.',meta:{kept:[entry('forgot',l)]}};
 }

 function args(){
  if(turn&&(turn.key!==key()||turn.chat!==activeChat))throw Error(changed);
  const memory=activeChat.remember===false?{memory:false}:{};
  return notes?{notes_context:{project:here(),open:visit()},...memory}:memory;
 }
 function install(){
  $('chatPrompt').addEventListener('paste',e=>{const text=e.clipboardData?.getData('text/plain');if(text)lift(text);});
 }
 return {install,on:()=>{fresh();return on();},read,behaves,standard,memory,meta,late,prompt,row,run,args,pasted,lift,now:()=>project===key()?notes:null};
})();
