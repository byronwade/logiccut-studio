'use strict';
// One place to change Program. All inputs, including remote crew, send a
// checked intent to the capture owner. Never cache a later "take" behind one.
const director=(()=>{
 let turns=0,running=null,freed=Promise.resolve(),wanted=null,order=[],notes={},previous='',last='',active='',switching=false,deck,rowKey='',transition='cut',duration=300;
 const names=()=>state.studio?.scenes||[];
 const scene=n=>names().find(g=>g.name===n);
 const modes=()=>state.studio?.studio.transitions||{};
 const orderNow=()=>{
  const remaining=new Set(names().map(s=>s.name)),items=[];
  for(const name of order)if(remaining.delete(name))items.push(name);
  return items.concat([...remaining]);
 };
 function ordered(){return orderNow().map(scene).filter(Boolean);}
 function restore(data){
  order=Array.isArray(data?.order)?data.order.filter(n=>typeof n==='string'):[];
  notes=data?.notes||{};previous=last=active=rowKey='';transition=data?.transition==='fade'?'fade':'cut';
  duration=[300,500,1000].includes(data?.duration)?data.duration:300;
  $('transitionDuration').value=String(duration);
  update();
 }
 function summary(){return {order:orderNow(),notes,transition,duration};}
 function setting(){
  transition=$('quickTransition').value;duration=Number($('transitionDuration').value);
  projectDesk.touch();update();
 }
 function jump(delta){
  const queue=ordered();if(!queue.length)return;
  const base=modes().studio_mode?modes().preview:current()?.name;
  const n=queue.findIndex(s=>s.name===base);
  const target=queue[(n+delta+queue.length)%queue.length];
  return go(target.name);
 }
 async function go(name,opts={}){
  streamer.check(opts);
  if(switching){
   // The newest plain press waits for the running change. An order that was meant for what was on air when it was given
   // (take, cue, a break, another window) never waits: it could send another shot than the one the person saw.
   if(modes().studio_mode||opts.remote||opts.safe||opts.safeReturn||opts.expected||opts.action&&opts.action!=='switch')throw Error('A scene change is in progress.');
   const mine=wanted={};await freed;
   // Everything is checked again: a break may have begun meanwhile.
   return mine===wanted?go(name,opts):{program:current()?.name,replaced:true};
  }
  wanted=null;
  if(projectDesk.loading())throw Error('Wait until the project opens.');
  const to=scene(name),now=current(),studio=!!modes().studio_mode;
  if(!to||!now)throw Error('Choose an available scene.');
  if(!opts.action&&studio&&opts.remote)throw Error('Choose Preview or Take.');
  const action=opts.action||(studio?'cue':'switch');
  if(action==='cue'&&!studio)throw Error('Turn on Preview first.');
  const style=opts.transition||transition;
  if(action==='take'&&(!studio||name!==modes().preview))throw Error('Choose the next scene first.');
  if(action!=='cue'&&name===now.name)return {program:name};
  switching=true;let open,turn=-1;freed=new Promise(done=>open=done);
  const run=running={},free=()=>{if(running===run){running=null;switching=false;}open();},newer=()=>!!running&&running!==run||turn!==turns;
  try{
   const result=await api('direct',{action,scene:to.id,safety_only:!!opts.safe,expected_program:opts.expected||now.id,
    expected_studio:studio,transition:style,duration:Number($('transitionDuration').value)});
   turns++;turn=turns;
   const st=state.studio;
   st.active_scene=result.program;st.active_scene_index=result.active_index;
   Object.assign(st.studio.transitions,{preview:result.preview,studio_mode:result.studio_mode,program:result.program});
   if(action!=='cue'){
    state.selected=null;state.sourceSoloSaved=state.sourceSoloId=null;
    if(!opts.remote&&state.room!=='design')selectContext('scene',name,to.id);
   }
   // The next press may come now. The rest only brings the page up to date, and leaves it to a newer change if there is one.
   free();renderStudio();
   if(action!=='cue'&&state.room==='design')await sceneDesk.reconcile();
   if(newer())return result;
   await refreshStudio();if(newer())return result;
   renderStudio();await sources.reset();if(newer())return result;
   panels.refresh();return result;
  }catch(e){free();await refreshStudio().catch(()=>{});throw e;}
  finally{free();}
 }
 // Waits until a running scene change is done.
 async function still(){for(let n=0;switching&&n<150;n++)await new Promise(done=>setTimeout(done,20));}
 function take(type=transition){
  const preview=modes().preview;
  if(!preview||preview===current()?.name)return toast('Choose the next scene first.');
  return go(preview,{action:'take',transition:type});
 }
 function back(){
  if(!scene(previous)||previous===current()?.name)return toast('No scene was showing before this one.');
  return go(previous);
 }
 function reorder(name,to){
  const next=orderNow(),at=next.indexOf(name);if(at===-1||to===at||to<0||to>=next.length)return;
  next.splice(at,1);next.splice(to,0,name);order=next;
  projectDesk.touch();update();
 }
 function cueNote(n){
  const wrap=node('div','cue-edit'),field=node('textarea'),row=node('div','project-line');
  field.value=Object.hasOwn(notes,n)?notes[n]:'';
  field.rows=5;field.maxLength=900;field.placeholder='Add a line, direction or reminder…';field.setAttribute('aria-label','Note');
  field.oninput=()=>{
   notes={...notes,[n]:field.value};
   if(!field.value.trim())delete notes[n];
   projectDesk.touch();update();
  };
  const move=step=>{reorder(n,orderNow().indexOf(n)+step);draw();};
  const down=roomTools.action('Later','Move later','M12 4v16m-6-6 6 6 6-6',()=>move(1));
  const up=roomTools.action('Earlier','Move earlier','M12 20V4m-6 6 6-6 6 6',()=>move(-1));
  const position=node('span','muted');
  const draw=()=>{
   const list=orderNow(),i=list.indexOf(n);
   position.textContent='Scene '+(i+1)+' of '+list.length;up.disabled=!i;down.disabled=i>=list.length-1;
  };
  draw();row.append(position,node('span','spacer'),up,down);
  wrap.append(row,field,node('p','muted','Only visible in Studio. This note never appears on the stream.'));
  modal(n,wrap,{width:340,saved:true,home:`.cue-card[data-scene="${state.studio.scenes.find(g=>g.name===n)?.id}"]`});field.focus();
 }
 // The window keeps the browser's own dragging for files. This one works with a mouse and a pen, and never switches the picture.
 let moving=null;
 function dragOrder(item,name){
  item.addEventListener('pointerdown',e=>{
   if(e.button!==0||moving||e.pointerType==='touch'||e.target.closest('.cue-edit-button'))return;
   const start={x:e.clientX,y:e.clientY},id=e.pointerId;
   const clear=()=>{for(const el of deck.querySelectorAll('.drop-before,.drop-after'))el.classList.remove('drop-before','drop-after');};
   const move=e=>{
    if(e.pointerId!==id)return;if(!(e.buttons&1))return end();
    if(!moving){
     if(Math.hypot(e.clientX-start.x,e.clientY-start.y)<6)return;
     moving={to:-1,ghost:node('span','layer-drag',name)};document.body.append(moving.ghost);item.classList.add('dragging');deck.setPointerCapture(id);
    }
    clear();Object.assign(moving.ghost.style,{left:e.clientX+10+'px',top:e.clientY+9+'px'});
    const cards=[...deck.children],now=cards.indexOf(item),box=deck.getBoundingClientRect(),inside=e.clientX>box.left-24&&e.clientX<box.right+24;
    const next=cards.findIndex(c=>{const r=c.getBoundingClientRect();return e.clientY<r.top+r.height/2;}),at=next<0?cards.length:next;
    moving.to=!inside||at===now||at===now+1?-1:at>now?at-1:at;
    if(moving.to>=0)(cards[at]||cards.at(-1)).classList.add(cards[at]?'drop-before':'drop-after');
   };
   const end=e=>{
    if(e?.pointerId!==undefined&&e.pointerId!==id)return;
    for(const [on,fn] of [['pointermove',move],['pointerup',end],['pointercancel',end],['blur',end]])window.removeEventListener(on,fn);
    window.removeEventListener('keydown',stop,true);
    if(!moving)return;
    const {to,ghost}=moving;moving=null;clear();ghost.remove();item.classList.remove('dragging');
    // The press that moved a scene is not a press on that scene.
    const swallow=e=>{e.preventDefault();e.stopImmediatePropagation();};
    window.addEventListener('click',swallow,true);setTimeout(()=>window.removeEventListener('click',swallow,true),0);
    if(e?.type==='pointerup'&&to>=0)reorder(name,to);else update();
   };
   const stop=e=>{if(e.key==='Escape'&&moving){e.preventDefault();e.stopImmediatePropagation();end();}};
   for(const [on,fn] of [['pointermove',move],['pointerup',end],['pointercancel',end],['blur',end]])window.addEventListener(on,fn);
   window.addEventListener('keydown',stop,true);
  });
 }
 function renderDeck(queue){
  if(!deck||moving)return;
  const m=modes(),key=JSON.stringify([queue.map(g=>g.name),current()?.id,m.preview,m.studio_mode,notes,!!state.streaming,!!state.studio.recording?.active]);
  if(rowKey===key)return;rowKey=key;
  const hadFocus=deck.contains(document.activeElement)?document.activeElement.getAttribute('aria-label'):'';
  const fragment=document.createDocumentFragment();
  queue.forEach((s,i)=>{
   const live=current()?.id===s.id,cued=m.studio_mode&&m.preview===s.name;
   const item=node('div','cue-card'),buttonName=m.studio_mode?'Show '+s.name+' next':'Switch to '+s.name;
   const b=button('',buttonName,()=>go(s.name));b.className='cue-switch';b.title=buttonName+(i<9?' · Alt+'+(i+1):'');
   b.setAttribute('aria-pressed',String(m.studio_mode?cued:live));
   const info=node('div','cue-name');info.append(node('strong','',s.name));
   const word=live?state.streaming?'Live':state.studio.recording?.active?'Recording':'Showing':cued?'Next':'';
   if(word){const say=node('small','',word);say.dataset.say=word.toLowerCase();info.append(say);}
   if(Object.hasOwn(notes,s.name))info.append(node('span','muted',notes[s.name]));
   const number=node('kbd','',i<9?String(i+1):'');
   b.append(number,info);decorate(b,'scene',s.name,s.id);
   const edit=roomTools.action('','Note and order for '+s.name,'M4 4h16v12l-4 4H4zM8 9h8M8 13h5M15 20v-5h5',()=>cueNote(s.name),'cue-edit-button');
   item.append(b,edit);item.classList.toggle('on',live);item.classList.toggle('cued',!!cued);
   item.dataset.scene=s.id;dragOrder(item,s.name);
   b.onkeydown=e=>{if(e.key==='ArrowUp'||e.key==='ArrowDown'){
    e.preventDefault();e.stopPropagation();const to=i+(e.key==='ArrowUp'?-1:1);
    if(e.altKey)reorder(s.name,to);else deck.children[to]?.firstElementChild.focus();
   }};
   fragment.append(item);
  });
  deck.replaceChildren(fragment);
  if(hadFocus)[...deck.querySelectorAll('button')].find(b=>b.getAttribute('aria-label')===hadFocus)?.focus({preventScroll:true});
 }
 function update(){
  if(!state.studio||panels.mode)return;
  const now=current()?.name||'',m=modes(),dual=m.studio_mode===true;
  if(now!==last){
   if(last)previous=last;
   last=now;
   streamSetup.startIntro(now);
   if(typeof lightsDesk!=='undefined')lightsDesk.program(now);
   if(typeof crewDesk!=='undefined')crewDesk.changed();
  }
  if(state.room==='design')sceneDesk.follow();
  if(state.room!=='live')return;
  streamer.update();
  const queue=ordered(),canTake=dual&&!!m.preview&&m.preview!==now;
  const key=JSON.stringify([queue.map(s=>s.name),now,m.preview,dual,previous,transition]);
  $('studioMode').hidden=!dual;$('studioMode').textContent='Preview first';
  $('studioMode').title='You see the next scene before viewers do. Press to turn it off';
  $('quickTransition').hidden=dual;$('quickTransition').value=transition;
  $('transitionDuration').hidden=!dual&&transition==='cut';
  $('cutButton').hidden=$('fadeButton').hidden=!dual;
  $('cutButton').disabled=$('fadeButton').disabled=!canTake;
  $('backShot').disabled=!scene(previous)||previous===now;
  $('backShot').title='Previous scene · Alt+0';
  $('liveScenes').hidden=state.settings?.layout.left_open!==false;
  setText('liveHeading',dual?'Preview and Program':'Direct switching');
  setText('cueAction',dual?'Take':'Transition');
  renderDeck(queue);
  if(key!==active){
   active=key;
   $('liveScenes').replaceChildren(...queue.map((s,i)=>{
    const b=button(s.name,'Quick switch to '+s.name,()=>go(s.name),now===s.name);
    if(i<9)b.prepend(node('kbd','','Alt '+(i+1)));
    b.classList.toggle('next',dual&&m.preview===s.name);return b;
   }));
  }
 }
 function install(){
  const group=node('section','show-order');
  group.id='showOrder';group.dataset.left='live';
  const title=node('div','order-heading');title.append(node('strong','','Scenes'),roomTools.action('','New scene','add',roomTools.createScene));
  deck=node('div','cue-list');deck.id='cueList';
  group.append(title,deck);$('library').append(group);
  $('sceneList').closest('[data-left]').dataset.left='inputs color';
  const head=document.querySelector('[data-view="live"] .room-heading');
  const h=head.querySelector('h1');h.id='liveHeading';head.querySelector('p').hidden=true;
  const trans=$('cutButton').parentElement;
  trans.querySelector('.muted').id='cueAction';
  const quick=roomTools.select('Switch transition',[['cut','Cut'],['fade','Fade']],transition,setting);
  quick.id='quickTransition';$('cutButton').before(quick);
  $('transitionDuration').onchange=setting;
  $('cutButton').onclick=guarded(()=>take('cut'));$('fadeButton').onclick=guarded(()=>take('fade'));
  $('cutButton').title='Show the next scene now';$('fadeButton').title='Fade to the next scene';
  const previous=roomTools.action('','Previous scene','M5 5v14M19 5L8 12l11 7z',back);previous.id='backShot';previous.hidden=true;
  const next=roomTools.action('Next','Next scene','M19 5v14M5 5l11 7-11 7z',()=>jump(1));next.id='nextShot';
  trans.prepend(previous,next);$('saveReplay').classList.add('save-replay');$('replayButton').after($('saveReplay'));
  const info=document.querySelector('[data-view=live] .live-stats');info.hidden=true;
  if(panels.mode)return;
  document.addEventListener('keydown',e=>{
   if(e.target.dataset?.editing)return;
   if(!e.altKey||e.shiftKey||e.metaKey||e.ctrlKey||e.repeat||e.defaultPrevented||!state.studio||!/^Digit[0-9]$/.test(e.code))return;
   if(!$('modalBackdrop').hidden&&!$('modalBackdrop').hasAttribute('data-at')||!$('countdown').hidden||e.target.closest('input,select,textarea,[contenteditable=true]'))return;
   const n=Number(e.code.at(-1));const name=n?orderNow()[n-1]:null;
   if(n&&!name)return;e.preventDefault();e.stopImmediatePropagation();
   guarded(()=>n?go(name):back())();
  },true);
 }
 function commands(add){
  add('Previous scene','Live',back,'previous shot|back|return|last scene');
  add('Next scene','Live',()=>jump(1),'next shot|next|switch scene');
  add('Order of scenes','Live',()=>{showRoom('live');studioSidebar.openRoom();deck.querySelector('button')?.focus();},'edit run order|run order|cue list|sequence|scene order');
  add('Save replay','Live',()=>state.replay?saveReplay():toast('Turn on Instant replay first. It is under the picture in Record & live.'),'save instant replay|clip that|replay buffer|save clip');
 }
 const simple=s=>String(s||'').toLowerCase().replace(/^["“']|["”'.!]$/g,'').trim();
 function findScene(text){
  const key=simple(text).replace(/^(?:scene|shot)\s+(?=#?\d+$)/,'');
  if(/^(?:next|next scene|next shot)$/.test(key))return ordered()[(orderNow().indexOf(current().name)+1)%names().length];
  if(/^(?:previous|last shot|previous scene)$/.test(key))return scene(previous);
  return names().find(s=>simple(s.name)===key)||(/^#?\d+$/.test(key)?ordered()[Number(key.replace('#',''))-1]:undefined);
 }
 function findLayer(s,text){
  const key=simple(text).replace(/^(?:the |layer )/,'');
  const selected=state.room==='design'?sceneDesk.selected():[];
  const aliases=sceneDesk.meta().aliases;
  const one=s.items.find(i=>simple(i.source.name)===key);
  if(one)return one;
  let candidates=s.items.filter(i=>simple(aliases[i.id])===key);
  if(!candidates.length&&['this','it','selected','selection','this layer','selected layer'].includes(key)){
   candidates=s.items.filter(i=>selected.length?selected.some(v=>v.id===i.id):i.source.id===state.context.id);
  }
  if(!candidates.length)candidates=s.items.filter(i=>[sourceType(i.source),simple(roomTools.nameOf(i.source)),{display_capture:'display',droid_cam:'droidcam',media:'media file',color:'solid color'}[i.source.kind]].includes(key));
  if(candidates.length!==1)throw Error(candidates.length?'Several layers match. Use a full layer name.':'I couldn’t find “'+text+'” in '+s.name+'. Select the layer or use its full name.');
  return candidates[0];
 }
 async function transform(s,i,edit,key=''){
  if(sceneDesk.busy())throw Error('Finish dragging the layer first.');
  if(i.children?.length||state.studio.studio.status.scene_items?.[i.id]?.locked)throw Error('Unlock '+i.source.name+' to edit it.');
  if(sourceType(i.source)==='audio')throw Error('Choose a visual layer to move.');
  const g=sceneDesk.scene();
  if(state.room==='design'&&g?.id===s.id){
   const local=g.items.find(v=>v.id===i.id);
   if(!local)throw Error('This scene has changed. Select the layer again.');
   await sceneDesk.change((t,item)=>edit(t,sceneDesk.box(item,t)),key,[local]);return;
  }
  const dims=(await api('design_geometry',{scene:s.id})).dimensions?.[i.id]||{};
  const transform=structuredClone(i.transform);
  edit(transform,sceneDesk.box(i,transform,dims));
  await api('design_move',{scene:s.id,changes:[{id:i.id,expected:i.transform,transform}]});
  if(s.id===current()?.id)await refreshStudio();else await fullRefresh();
  panels.refresh();if(typeof crewDesk!=='undefined')crewDesk.changed(s.id);
 }
 async function prompt(text){
  const clean=String(text).trim().replace(/^please\s+/i,'').replace(/[.!]$/,'').trim();
  if(!clean||clean.length>600||/[\r\n]/.test(clean))return null;
  const local=reply=>({reply,engine:'Studio local tools',cards:[]});
  let m;
  if((m=clean.match(/^(cue|preview|cut to|fade to|switch to|switch scene(?: to)?|take)\s+(.+)$/i))){
   const command=simple(m[1]),target=findScene(m[2]);
   if(!target)return local('Which scene? Use the exact name or its number in Live.');
   const cue=['cue','preview'].includes(command);
   if(cue&&!modes().studio_mode)await toggleStudio();
   const action=cue?'cue':'switch';
   await go(target.name,{action,transition:command==='fade to'?'fade':command==='cut to'?'cut':transition});
   return local(cue?'Next: “'+target.name+'”. “'+current().name+'” is still showing.':'“'+target.name+'” is showing.');
  }
  if(/^take(?: preview)?$/i.test(clean)){
   if(!modes().studio_mode||modes().preview===current()?.name)return local('Choose another scene as the next one first.');
   await take();return local('“'+current().name+'” is showing.');
  }
  if(/^(next shot|next scene|previous scene|previous shot)$/i.test(clean)){
   if(/^next/i.test(clean))await jump(1);else await back();
   return local(modes().studio_mode?'Next: “'+modes().preview+'”.':'“'+current()?.name+'” is showing.');
  }
  if(/^(?:go live|start streaming|end stream|stop streaming)$/i.test(clean)){
   if(!!state.streaming!==/^(?:end|stop)/i.test(clean))return local(state.streaming?'Already live.':'No active destinations.');
   await liveDesk.preflight();return local('Review the destinations and confirm in the broadcast controls.');
  }
  if(/^(?:clip that|save replay|save instant replay)$/i.test(clean)){
   if(!state.replay)return local('Turn on Instant replay first. It is under the picture in Record & live.');
   await saveReplay();return local('Check Recordings for the new replay.');
  }
  const s=state.room==='design'?sceneDesk.scene():current();
  if(!s)return null;
  if((m=clean.match(/^(?:add text|add title|new title|lower third)\s+["“]([^"”]{1,300})["”]$/i))){
   await webGraphics.add(/^lower/i.test(clean)?'lower':'plain',s,{title:m[1],subtitle:''},null,false);
   await sceneDesk.reconcile();return local('Added “'+m[1]+'” to '+s.name+'.');
  }
  if((m=clean.match(/^(?:change|set|update) (?:text (?:on|of) )?(.{1,128}?) to ["“]([^"”]{1,360})["”]$/i))){
   const i=findLayer(s,m[1]);if(!webGraphics.is(i.source)||!i.source.settings.title)return null;
   await webGraphics.save(i.source,s,{...i.source.settings,title:m[2]});return local('Changed '+i.source.name+' to “'+m[2]+'”.');
  }
  if((m=clean.match(/^(mute|unmute)\s+(?:the )?(.{1,96})$/i))){
   const key=simple(m[2]),mics=liveMics().filter(v=>simple(v.name)===key||['mic','microphone'].includes(key));
   if(mics.length!==1)return null;
   const muted=simple(m[1])==='mute';await patchMic(mics[0],{muted});return local((muted?'Muted ':'Unmuted ')+mics[0].name+'.');
  }
  if((m=clean.match(/^(hide|show)\s+(?:layer )?(.{1,96})$/i))&&!/^(show scenes|show cameras|show inputs|show devices|show settings|show me|show live|show chat)/i.test(clean)){
   let i;try{i=findLayer(s,m[2]);}catch{return null;}
   const visible=simple(m[1])==='show';
   await tool('obs_set_scene_item_state',{scene:s.id,source:i.id,state:{visible}});
   await sceneDesk.reconcile();return local((visible?'Showing ':'Hid ')+i.source.name+' in '+s.name+'.');
  }
  let adjust,name;
  const [w,h]=roomTools.frame();
  if((m=clean.match(/^(?:move|put|place|send)\s+(.+?)\s+(?:to|in|at)\s+(?:the )?((?:(?:top|bottom)[ -])?(?:left|center|right)|top|bottom|centre|full screen|pip|picture in picture)(?: corner)?$/i))){
   name=m[1];const where=simple(m[2]);
   adjust=(t,b)=>{
    const gap=w*.035;
    let size=b.size;
    if(where==='full screen'){size=[w,h];t.rot=0;}
    else if(where==='pip'||where==='picture in picture'||size[0]>w*.65&&where!=='center'&&where!=='centre'){
     const scale=Math.min(w*.28/b.natural[0],h*.42/b.natural[1]);
     size=b.natural.map(n=>n*scale);
    }
    if(size!==b.size){t.bounds=size;t.bounds_type='scale_inner';}
    const right=/right|pip|picture/.test(where),bottom=/bottom|pip|picture/.test(where);
    const x=right?w-gap-size[0]:where.includes('left')?gap:(w-size[0])/2;
    const y=bottom?h-gap-size[1]:where.startsWith('top')?gap:(h-size[1])/2;
    t.pos=[x+b.origin[0]*size[0],y+b.origin[1]*size[1]];
   };
  }else if((m=clean.match(/^(?:move|nudge) (.+?) (left|right|up|down)(?: by)? (\d{1,4})(?: ?px| pixels?)?$/i))){
   name=m[1];const v={left:[-1,0],right:[1,0],up:[0,-1],down:[0,1]}[simple(m[2])];
   adjust=t=>{t.pos=t.pos.map((x,n)=>x+v[n]*Number(m[3]));};
  }else if((m=clean.match(/^(?:make|resize|scale) (.+?) (?:to |by )?(\d{1,3})% ?(smaller|larger|bigger|wider|of the screen)?$/i))){
   name=m[1];const dir=simple(m[3]),value=Number(m[2])/100;
   adjust=(t,b)=>{
    const factor=dir==='of the screen'?w*value/b.w:dir==='smaller'?1-value:!dir?value:1+value;
    if(factor<=0||factor>16)throw Error('Choose a smaller change.');
    t.bounds=b.size.map(v=>Math.max(1,v*factor));t.bounds_type='scale_inner';
    t.pos=t.pos.map((v,n)=>v+(b.origin[n]-.5)*(t.bounds[n]-b.size[n]));
   };
  }else if((m=clean.match(/^rotate (.+?) (?:by )?(-?\d{1,3}) ?(?:°|degrees?)?$/i))){
   name=m[1];adjust=t=>{t.rot=(t.rot+Number(m[2]))%360;};
  }else return null;
  const item=findLayer(s,name);
  await transform(s,item,adjust);
  return local('Adjusted '+item.source.name+' in '+s.name+'.');
 }
 return {before:()=>scene(previous)&&previous!==current()?.name?previous:'',install,update,go,still,turns:()=>turns,ordered,reorder,restore,serialize:summary,take,prompt,commands,transform,findLayer,findScene,jump};
})();
