'use strict';
// Shareable declarative workflows. Plugin files are untrusted data.
// They cannot contain script, make requests, publish or start outputs.
const pluginsPage=(()=>{
 const storeKey='logiccut.workflows.v1',schema='logiccut/studio-workflow/v1';
 let list=[],running=false,chooser;
 const operations={
  scene:['Switch scene','layers','scene'],
  camera:['Set up a camera','camera'],
  fit:['Fit layer to frame','fit','video'],
  pip:['Move layer to corner','corner','video'],
  show:['Show a layer','eye','video'],
  hide:['Hide a layer','layers','video'],
  mute:['Mute microphone','mic','mic'],
  voice:['Clean up speech','mic','mic'],
  mark:['Mark recording','mark','label'],
  studio:['Enable Studio mode','cut'],
  color:['Adjust lighting','color','video'],
  effects:['Open effects','props'],
  create:['Create a shot','add'],
  trim:['Review pause cuts','cut'],
  splice:['Join my takes','layers'],
  compose:['Draft a prompt','ai','prompt'],
  room:['Open a workspace','scene','room']
 };
 const rooms={design:'Scenes',inputs:'Inputs',edit:'Edit',color:'Color',audio:'Audio',deliver:'Outputs',live:'Live switcher'};
 const samples=[
  {name:'Talk to the camera',line:'Fit your picture, clean up your voice, open effects',steps:[{op:'room',arg:'inputs'},{op:'fit'},{op:'voice'},{op:'effects'}]},
  {name:'Light the shot',line:'Open color and ask for a second opinion',steps:[{op:'color'},{op:'compose',arg:'Review my lighting and color settings. Suggest changes for natural skin tones.'}]},
  {name:'Mark a highlight',line:'Mark the recording and draft a title',steps:[{op:'mark',arg:'Highlight'},{op:'compose',arg:'Draft a short title for this highlight. Ask me what happened first.'}]},
  {name:'Rough cut',line:'Open Edit and join your takes',steps:[{op:'room',arg:'edit'},{op:'splice'}]}
 ];
 const fields=Object.keys(operations).map(id=>[id,operations[id][0]]);
 function validate(plugin){
  if(!plugin||typeof plugin!=='object'||plugin.schema!==schema||!Array.isArray(plugin.steps)||
   plugin.steps.length<1||plugin.steps.length>32||typeof plugin.name!=='string'||!plugin.name.trim()||plugin.name.length>70)
   throw Error('Choose a LogicCut workflow with a name and 1–32 actions.');
  const steps=plugin.steps.map(step=>{
   if(!step||typeof step.op!=='string'||!Object.hasOwn(operations,step.op)||typeof(step.arg??'')!=='string')throw Error('This workflow has an action Studio does not know.');
   const kind=operations[step.op][2],arg=kind?(step.arg||'').trim():'';
   if(arg.length>(kind==='prompt'?2000:120)||kind==='room'&&!Object.hasOwn(rooms,arg)||['prompt','label','scene'].includes(kind)&&!arg)
    throw Error('Check the value for “'+operations[step.op][0]+'”.');
   return {op:step.op,arg};
  });
  return {schema,name:plugin.name.trim(),steps};
 }
 function store(next){
  if(next.length>100)throw Error('Export older workflows first. Studio keeps 100 of them.');
  try{localStorage.setItem(storeKey,JSON.stringify(next));}
  catch{throw Error('Unable to save. Nothing has changed.');}
  list=next;changed();
 }
 function read(){
  try{
   const data=JSON.parse(localStorage.getItem(storeKey)||'[]');
   if(Array.isArray(data))list=data.slice(0,100).map(p=>({...validate(p),enabled:p.enabled===true}));
  }catch{toast('Some saved plugins could not be loaded.');}
 }
 function describe(s){
  const [label,,kind]=operations[s.op];
  const target=kind==='room'?rooms[s.arg]:s.arg||(kind==='video'?'Selected camera or layer':kind==='mic'?'Selected microphone':'');
  return label+(target?' · '+target:'');
 }
 function editor(data={name:'',steps:[{op:'room',arg:'inputs'}]},own=null){
  const draft=structuredClone(data),wrap=node('div','plugin-editor simple-form'),name=node('input');
  name.value=draft.name;name.placeholder='Name this workflow';name.maxLength=70;name.required=true;
  const flow=node('div','plugin-flow'),add=roomTools.action('Add action','Add action','add',()=>{draft.steps.push({op:'room',arg:'edit'});paint();flow.lastElementChild?.querySelector('select')?.focus();});
  function paint(){
   flow.replaceChildren();add.disabled=draft.steps.length>=32;
   draft.steps.forEach((s,i)=>{
    const row=node('div','plugin-step'),line=node('div','control-row');
    const op=roomTools.select('Action '+(i+1),fields,s.op,next=>{
     s.op=next;s.arg=next==='room'?'inputs':next==='scene'?current()?.name||'':next==='mark'?'Highlight':'';
     paint();flow.children[i].querySelector('select').focus();
    });
    const up=roomTools.action('','Move action up','front',()=>{[draft.steps[i],draft.steps[i-1]]=[draft.steps[i-1],s];paint();});
    const remove=roomTools.action('','Remove action','remove',()=>{draft.steps.splice(i,1);paint();});
    remove.disabled=draft.steps.length===1;up.disabled=i===0;
    line.append(node('span','mono',String(i+1)),op,up,remove);row.append(line);
    const type=operations[s.op][2];
    if(type==='prompt'||type==='label'){
     const field=node(type==='prompt'?'textarea':'input');field.rows=3;
     field.value=s.arg||'';field.maxLength=type==='prompt'?2000:120;
     field.placeholder=type==='prompt'?'Write a draft for the assistant':'Marker name';
     field.setAttribute('aria-label',field.placeholder);
     field.oninput=()=>s.arg=field.value;row.append(field);
    }else if(type){
     const items=type==='room'?Object.entries(rooms):type==='scene'?state.studio.scenes.map(x=>[x.name,x.name]):
      [['',type==='mic'?'Selected microphone':'Selected camera or layer'],...(type==='mic'?liveMics():liveSources().filter(s=>sourceType(s)!=='audio')).map(x=>[x.name,x.name])];
     if(s.arg&&!items.some(pair=>pair[0]===s.arg))items.push([s.arg,s.arg+' · unavailable']);
     row.append(roomTools.select('Target '+(i+1),items,s.arg||'',value=>s.arg=value));
    }
    flow.append(row);
   });
  }
  const save=button('Save workflow','Save workflow',()=>{
   const result=validate({...draft,schema,name:name.value});
   const at=list.indexOf(own);
   if(list.some((entry,i)=>i!==at&&entry.name.toLowerCase()===result.name.toLowerCase()))throw Error('Another workflow has this name. Choose a different one.');
   const next=[...list];next[at<0?next.length:at]={...result,enabled:true};store(next);
   closeModal();toast('Saved to Plugins');reach(result.name);
  });
  save.className='commit';
  const footer=node('div','dialog-actions');footer.append(add,save);
  paint();
  wrap.append(roomTools.field('Name',name),flow,node('small','muted','You review each run. Drafts open in chat and wait for you to send them.'),footer);
  modal(own?'Edit workflow':'New workflow',wrap,{width:480,home:'#createPlugin',form:true});name.focus();
 }
 function review(p){
  const panel=node('div','simple-form plugin-review'),steps=node('ol');
  for(const s of p.steps)steps.append(node('li','',describe(s)));
  const execute=button('Run','Run '+p.name,async()=>{
   if(running)return;
   running=true;execute.disabled=true;closeModal();
   let count=0;
   try{
    for(const s of p.steps){
     await run(s);count++;
    }
    toast(p.name+' · '+count+' completed');
   }catch(e){toast('Stopped at action '+(count+1)+'. '+(e.message||e));}
   finally{running=false;}
  });
  execute.className='commit';
  panel.append(steps,node('p','muted','Actions run in order on the selected scene. Completed changes remain if a later action stops.'),execute);
  modal(p.name,panel);
 }
 async function run({op,arg}){
  const type=operations[op][2];
  const item=type==='video'?(arg?liveSources().find(s=>s.name===arg&&sourceType(s)!=='audio'):gradeTarget()):type==='mic'?(arg?liveMics().find(m=>m.name===arg):audioTarget()):null;
  if((type==='video'||type==='mic')&&!item)throw Error('Select '+(arg||'an available '+(type==='mic'?'microphone':'video layer'))+' first.');
  if(type==='video'&&item.locked&&op!=='color')throw Error('Unlock '+item.name+' first.');
  switch(op){
   case 'room':showRoom(arg);break;
   case 'scene':if(!state.studio.scenes.some(s=>s.name===arg))throw Error('Scene not found.');await switchScene(arg);break;
   case 'studio':if(!state.studio.studio.transitions.studio_mode)await toggleStudio();break;
   case 'camera':showRoom('inputs');deviceDesk.view(true);break;
   case 'show':case 'hide':await tool('obs_set_scene_item_state',{scene:current().id,source:item.item.id,state:{visible:op==='show'}});break;
   case 'fit':case 'pip':await roomTools.position(item,current(),op);break;
   case 'mute':await patchMic(item,{muted:true});break;
   case 'voice':state.selected=item;await compareAudio(true);break;
   case 'mark':await api('recording_marker',{label:arg});break;
   case 'compose':roomTools.ask({kind:'studio',name:'Studio'},arg);break;
   case 'color':showRoom('color');grading.target(item);break;
   case 'effects':captureDesk.effects();break;
   case 'create':editorDesk.create();break;
   case 'trim':await editorDesk.reviewPauses();break;
   case 'splice':editorDesk.join();break;
   default:throw Error('Unknown action.');
  }
 }
 function exportFile(plugin){
  const data=JSON.stringify(validate(plugin),null,2),link=node('a');
  link.href=URL.createObjectURL(new Blob([data],{type:'application/json'}));link.download=plugin.name.replace(/[^\p{L}\p{N}-]+/gu,'-')+'.logiccut.json';
  document.body.append(link);link.click();link.remove();
  setTimeout(()=>URL.revokeObjectURL(link.href),5000);
 }
 // ---- The page: one list of everything that can be connected or added.
 const signs={
  person:'M8 8a4 4 0 1 0 8 0 4 4 0 1 0-8 0M4 21a8 7 0 0 1 16 0',
  link:'M9 14a4 4 0 0 0 6 0l5-5a4 4 0 0 0-6-6l-3 3M15 10a4 4 0 0 0-6 0l-5 5a4 4 0 0 0 6 6l3-3',
  phone:'M7 3h10v18H7zM11 18h2',data:'M5 20v-7M12 20V4M19 20v-11',
  flow:'M4 4h6v6H4zM14 14h6v6h-6zM10 7h4a3 3 0 0 1 3 3v4',search:'M4 10.5a6.5 6.5 0 1 0 13 0 6.5 6.5 0 1 0-13 0M15.5 15.5 21 21',
  overlay:'M4 5h16v14H4zM7 13h8M7 16h5',more:'M5 12h.01M12 12h.01M19 12h.01'
 };
 const kinds=[['','All'],['stream','Streaming'],['ai','Assistant'],['devices','Devices and data'],['flow','Workflows'],['overlay','Overlays']];
 let kind='',mine=false,from='design',animated=false,shown='',links=null,round=0,waiting=false,silent=false;
 const same=(a,b)=>a.trim().toLowerCase()===b.trim().toLowerCase();
 // What a workflow does, in one line: "Open Edit, join my takes".
 const wordsOf=p=>p.steps.map((s,i)=>{const t=s.op==='room'?'Open '+rooms[s.arg]:s.op==='scene'?'Show '+s.arg:operations[s.op][0];return i?t[0].toLowerCase()+t.slice(1):t;}).join(', ');
 function entries(){
  const v=state.subscription||{},rows=[];
  const service=(id,name,line,run=()=>channelDesk.open(id))=>rows.push({id,kind:'stream',name,line,icon:channelDesk.marks[id],on:!!links?.[id]?.connected,who:links?.[id]?.name,wait:!links&&waiting,run});
  service('twitch','Twitch','Your title, chat and viewers in Studio');
  service('youtube','YouTube','Live chat, broadcasts and uploads');
  service('kick','Kick','Your title and chat in Studio');
  service('discord','Discord','Tell your server when you go live');
  rows.push({id:'calls',kind:'stream',name:'Discord calls',line:'Bring the people in a call into your show',icon:appAudio.levelIcon,verb:'Set up',run:()=>appAudio.setup()});
  // The same words as at the bottom left.
  const me=studioSidebar.signIn(),trouble=me.tone==='bad';
  rows.push({id:'chatgpt',kind:'ai',name:'ChatGPT',line:trouble?me.text:'Plans, writes and edits with you',icon:signs.person,on:!!v.connected,who:v.account_label,verb:trouble?me.step:'Connect',run:()=>v.connected||!me.run?settingsPage.open('accounts','chatgpt'):me.run()});
  if(native&&studioMcp.mount)rows.push({id:'apps',kind:'ai',name:'Connected apps',line:'Let other AI apps work in your studio',icon:signs.link,verb:'Set up',run:()=>settingsPage.open('accounts','apps')});
  rows.push({id:'phone',kind:'devices',name:'Phone camera',line:'Use your phone as a camera, with DroidCam',icon:signs.phone,verb:'Set up',run:()=>droidcam()});
  const feeds=feedDesk.connected();
  rows.push({id:'data',kind:'devices',name:'Live data',line:'Scores, stats or a file in your overlays',icon:signs.data,on:feeds.length>0,who:feeds.join(', '),verb:'Set up',run:()=>feedDesk.settings()});
  for(const sample of samples)if(!list.some(p=>same(p.name,sample.name)))
   rows.push({id:'sample '+sample.name,kind:'flow',name:sample.name,line:sample.line,icon:signs.flow,verb:'Add',run:()=>editor(sample)});
  list.forEach(p=>rows.push({id:'own '+p.name,kind:'flow',own:true,name:p.name,line:p.enabled?wordsOf(p):'Turned off',icon:signs.flow,verb:p.enabled?'Run':'Turn on',
   run:()=>p.enabled?review(p):turn(p),menu:()=>[{text:'Edit',run:()=>editor(p,p)},{text:'Export',run:()=>exportFile(p)},{text:p.enabled?'Turn off':'Turn on',run:()=>turn(p)},null,{text:'Remove',danger:true,run:()=>remove(p)}]}));
  return [...rows,...feedDesk.saved().map(r=>({...r,kind:'overlay',own:true,icon:signs.overlay}))];
 }
 const turn=p=>store(list.map(x=>x===p?{...x,enabled:!x.enabled}:x));
 function remove(p){
  const at=list.indexOf(p);store(list.filter(x=>x!==p));
  studioSidebar.undo('Removed '+p.name,()=>{const next=[...list];next.splice(Math.min(at,next.length),0,{...p,name:freeName(p.name,list)});store(next);},{stays:true});
 }
 // Something with the same name may have been added in the meantime.
 function freeName(name,all){
  let out=name;for(let i=2;all.some(x=>same(x.name,out));i++)out=name.slice(0,64)+' '+i;
  return out;
 }
 // What is stored has changed, so every button gets the stored one, even when the words are the same.
 function changed(){shown='';draw();}
 function line(r){
  const el=node('div','plug-row'),art=node('i','plug-art'),text=node('div','plug-text');el.dataset.id=r.id;
  art.append(roomTools.icon(r.icon));
  const small=node('small','',r.on&&r.who?r.who:r.line);small.title=small.textContent;
  text.append(node('b','',r.name),small);
  const verb=r.on?'Connected':r.verb||'Connect',press=button(verb,verb+(r.on?', manage ':' ')+r.name,()=>r.run());
  press.className='plug-press'+(r.on?' on':'');if(r.wait){press.textContent='Checking…';press.disabled=true;press.classList.add('on');}
  el.append(art,text,press);
  if(r.menu){const more=button('','More for '+r.name,()=>appMenu.open(more,r.menu(),r.name));more.className='plug-more';more.append(roomTools.icon(signs.more));el.append(more);}
  return el;
 }
 // Draws only what has changed, and the keyboard stays where it was.
 function draw(){
  if(state.room!=='plugins'||panels.mode)return;
  const find=$('pluginFind').value.trim().toLowerCase(),all=entries(),count=all.filter(r=>r.on).length;
  if(!count)mine=false;
  if(kind&&!all.some(r=>r.kind===kind))kind='';
  const fits=r=>find?(r.name+' '+r.line+' '+(r.who||'')).toLowerCase().includes(find):mine?r.on:!kind||r.kind===kind;
  const rows=all.filter(fits),unsure=silent&&!links&&rows.some(r=>r.id==='twitch'),key=JSON.stringify([rows,kind,mine,find,count,unsure,all.some(r=>r.kind==='overlay')]);
  if(key===shown)return;shown=key;
  const at=document.activeElement,held=$('pluginHome').contains(at)&&[at.closest('.plug-row')?.dataset.id,at.classList[0],at.dataset.kind,[...$('pluginList').querySelectorAll('.plug-row')].indexOf(at.closest('.plug-row'))];
  const some=$('pluginsMine');some.hidden=!count;some.textContent=count+' connected';some.setAttribute('aria-pressed',String(mine&&!find));
  $('pluginKinds').replaceChildren(...kinds.filter(([id])=>!id||all.some(r=>r.kind===id)).map(([id,name])=>{
   const b=button(name,name,()=>{kind=id;mine=false;$('pluginFind').value='';draw();});
   b.dataset.kind=id;b.setAttribute('aria-pressed',String(!find&&!mine&&kind===id));return b;
  }));
  // What somebody made comes first, under its own name. A chosen kind or a search is one list.
  const own=rows.filter(r=>r.own),rest=rows.filter(r=>!r.own),block=(name,part)=>{
   const el=node('section','plug-block'),grid=node('div','plug-grid');if(name)el.append(node('h2','',name));grid.append(...part.map(line));el.append(grid);return el;
  };
  const split=!find&&!mine&&own.length&&rest.length;
  $('pluginList').replaceChildren(...(!rows.length?[node('p','plug-none','Nothing found. Try another word.')]:split?[block('Yours',own),block('Connect and add',rest)]:[block('',rows)]));
  if(unsure){
   const note=node('p','plug-note','Your stream accounts did not answer.');note.append(button('Try again','Try again to read your stream accounts',()=>render()));$('pluginList').prepend(note);
  }
  if(held){
   // When its row is gone, the keys go to the one that took its place.
   const [id,cls,chip,place]=held,all=[...$('pluginList').querySelectorAll('.plug-row')],row=id&&(all.find(r=>r.dataset.id===id)||all[Math.min(place,all.length-1)]);
   (chip!=null?[...$('pluginKinds').children].find(b=>b.dataset.kind===chip):row&&(row.querySelector('.'+cls)||row.querySelector('.plug-press')))?.focus({preventScroll:true});
  }
 }
 // The stream accounts are asked for when the page opens and told by channels.js when one changes.
 async function render(){
  if(state.room!=='plugins')return;
  if(native&&!panels.mode){
   const mine=++round,end=quiet=>{if(mine===round){waiting=false;silent=quiet;draw();}},late=setTimeout(()=>end(true),8000);
   waiting=true;silent=false;draw();
   try{await channelDesk.states();end(false);}catch{end(true);}finally{clearTimeout(late);}
  }
  draw();
 }
 function linked(v){links=v;draw();}
 function enter(previous,animation){if(previous!=='plugins'){from=previous;animated=animation;}render();}
 function back(){if(animated)return animationDesk.open();showRoom(from);$('main').focus({preventScroll:true});}
 // The button at the bottom left: there, and back again.
 function toggle(){if(state.room==='plugins')return back();showRoom('plugins');$('main').focus({preventScroll:true});}
 const reach=name=>[...$('pluginList').querySelectorAll('.plug-row')].find(r=>r.dataset.id==='own '+name)?.querySelector('.plug-press').focus();
 // Escape empties the search first, then goes back to the work.
 function escape(target){
  if(state.room!=='plugins'||target?.closest?.('#utility,#aiPanel,#appMenu,#undoBar'))return false;
  if($('pluginFind').value){$('pluginFind').value='';draw();}else back();
  return true;
 }
 const create=()=>{if(state.room!=='plugins')showRoom('plugins');editor();};
 function commands(add){
  feedDesk.commands(add);
  for(const p of list)if(p.enabled)add('Run '+p.name,'Plugins',()=>review(p),'plugin|workflow');
 }
 function install(){
  read();
  if(!panels.mode){
   $('pluginFind').before(roomTools.icon(signs.search));$('pluginFind').oninput=draw;
   $('pluginsMine').onclick=()=>{mine=!mine;kind='';$('pluginFind').value='';draw();};
   $('createPlugin').onclick=guarded(()=>appMenu.open($('createPlugin'),[{text:'Workflow',run:()=>editor()},{text:'Overlay',run:async()=>{await feedDesk.design();if(state.room!=='plugins')toast('Make it here. “Save to Plugins” in its settings keeps it.');}},null,{text:'From a file…',run:()=>chooser.click()}],'New','below'));
  }
  chooser=node('input');chooser.type='file';chooser.hidden=true;chooser.accept='.json,.logiccut';
  document.body.append(chooser);
  chooser.onchange=guarded(async()=>{
   const file=chooser.files?.[0];chooser.value='';if(!file)return;
   if(file.size>100000)throw Error('This file is too large for a workflow or an overlay.');
   let data;
   try{data=JSON.parse(await file.text());}catch{throw Error('Choose a file that was exported from Plugins.');}
   if(data?.schema===feedDesk.schema)return feedDesk.importFile(data);
   editor(validate(data));
  });
 }
 return {install,commands,render,enter,toggle,freeName,changed,sync:draw,linked,escape,create};
})();
