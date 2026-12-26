'use strict';
// The scenes and their layers. One list owns the order, what is open and the
// keys. Each action carries the target scene and layer IDs, even if the
// operator changes selection.
const sceneOutline=(()=>{
 const $=id=>document.getElementById(id),LONG=120;
 const down='M5 9l7 7 7-7',right='M8 5l7 7-7 7',hideEye='M3 3l18 18M3 9l-1 3q4 7 11 6m-5-12q8-3 14 6l-2 3';
 const openLock='M5 10h14v11H5zM8 10V7a4 4 0 0 1 8 0',lens='M3 10a7 7 0 1 0 14 0 7 7 0 1 0-14 0M15 15l6 6',cross='M6 6l12 12M18 6L6 18';
 const parts=['visibility','lock-layer','scene-toggle','scene-add','scene-more','disclose'];
 const sourceOn=i=>!!i.transform.visible&&i.source?.settings?.enabled!==false&&i.source?.settings?.activated!==false&&
   (sourceType(i.source)!=='audio'||!i.source.audio?.muted);
 const templateName=i=>i.source.settings?.template||'';
 const kindText=s=>sourceType(s)==='audio'&&appAudio.app(s)?'App sound':roomTools.nameOf(s);
 // What a scene is doing now, in the words of Record & live.
 function doing(g){
  const m=state.studio.studio.transitions;
  if(g.id===current()?.id)return state.streaming?'Live':state.studio.recording?.active?'Recording':'Showing';
  return m.studio_mode&&m.preview===g.name?'Next':'';
 }
 function create(d){
  const {action,byId,scene,locks,label,makeRow,layerMenu,sceneMenu,drag,choose,open}=d;
  const root=$('designTree'),query=$('findLayer'),search=query.parentElement,notes=$('designNotes'),head=$('designHead');
  const openScenes=new Set(),branches=new Set(),index=new Map();
  let lastScene=null,onlyOn=false,autoOpen=true,cache='',rows=[],windowKey='',frame=0,rowH=32,first='',used='',said='',back=null;
  const textOf=i=>[label(i),i.source.name,kindText(i.source),templateName(i),sourceType(i.source)==='graphic'?String(i.source.settings.title||'').slice(0,120):''].join(' ');
  const rowAt=n=>[...root.querySelectorAll('[data-outline]')].find(x=>Number(x.dataset.outline)===n);
  const mainOf=row=>row?.matches('button')?row:row?.querySelector('[data-pick],.scene-label');
  function reveal(owner,id,focus=false){
   const n=index.get(id||owner);if(n===undefined)return;
   if(rows.length>LONG){
    const y=n*rowH;
    if(y<root.scrollTop||y+rowH>root.scrollTop+root.clientHeight)root.scrollTop=Math.max(0,y-Math.floor(root.clientHeight*.38));
    paint();
   }
   const row=rowAt(n);
   row?.scrollIntoView({block:'nearest'});
   if(focus)mainOf(row)?.focus({preventScroll:true});
  }
  async function target(owner,id,extend=false){
   if(scene()?.id!==owner)await open(owner,id,{outline:true});
   const active=scene(),i=active?.id===owner&&active.items.find(v=>v.id===id);
   if(!i)throw Error('This layer has changed. Select it again.');
   if(!d.has(i.id)||extend||d.count()>1)choose(i,extend);
   return i;
  }
  // A menu or shortcut keeps a selection that already holds the row.
  const held=async(owner,id)=>scene()?.id===owner&&d.has(id)&&scene().items.find(n=>n.id===id)||target(owner,id);

  // ---- Rows
  function unfold(i,on){
   if(on)branches.add(i.id);else branches.delete(i.id);
   draw(true);
  }
  function layer(g,i){
   const s=i.source,child=sourceType(s)==='scene'?byId(s.id):null,group=!!i.children?.length;
   const kids=!!(child?.items||i.children)?.length,kind=kindText(s),shut=!group&&locks(i);
   const row=node('div','layer-row');row.dataset.owner=g.id;row.dataset.layer=i.id;row.setAttribute('role','listitem');
   row.classList.toggle('is-off',!sourceOn(i));row.classList.toggle('is-hidden',!i.transform.visible);row.classList.toggle('is-locked',shut);
   if(kids){
    const b=action('',(branches.has(i.id)?'Hide':'Show')+' layers in '+s.name,branches.has(i.id)?down:right,()=>unfold(i,!branches.has(i.id)),'disclose');
    b.setAttribute('aria-expanded',String(branches.has(i.id)));row.append(b);
   }
   const main=makeRow(label(i),'Select '+label(i),s,e=>target(g.id,i.id,e.shiftKey||e.ctrlKey||e.metaKey));
   main.dataset.pick=i.id;
   main.title=label(i)+(kind===label(i)?'':' · '+kind);
   main.ondblclick=guarded(async()=>d.properties(await target(g.id,i.id)));
   if(d.grouped(i.id))main.prepend(roomTools.icon('layers'));
   if(sourceType(s)==='audio'&&s.audio?.muted)main.append(roomTools.icon('M4 4l16 16M8 11V8m8 2V7a4 4 0 0 0-7-2M5 12a7 7 0 0 0 11 5M12 19v3'));
   row.append(main);
   const ops=node('div','layer-tools');
   if(!group){
    const lock=action('',(shut?'Unlock ':'Lock ')+label(i),shut?'lock':openLock,()=>d.patch(i,{locked:!shut},g.id),'lock-layer');
    lock.setAttribute('aria-pressed',String(shut));ops.append(lock);
   }
   ops.append(action('',(i.transform.visible?'Hide ':'Show ')+label(i),i.transform.visible?'eye':hideEye,
    ()=>d.patch(i,{visible:!i.transform.visible},g.id),'visibility'));
   row.append(ops);
   row.oncontextmenu=guarded(async e=>{
    e.preventDefault();e.stopPropagation();
    const selected=await held(g.id,i.id);
    if(selected&&scene()?.id===g.id)layerMenu(e,selected);
   });
   main.onkeydown=guarded(async e=>{
    if(e.key==='Enter'){e.preventDefault();d.properties(await target(g.id,i.id));}
    if(e.key==='ArrowRight'&&kids){e.preventDefault();unfold(i,true);}
    if(e.key==='ArrowLeft'){e.preventDefault();if(kids&&branches.has(i.id))unfold(i,false);else reveal(g.id,null,true);}
   });
   if(!group)drag(row,{type:'layer',owner:g.id,id:i.id,source:s.id,name:label(i),nested:!!child});
   return row;
  }
  function part(g,i,child,p){
   const b=makeRow(label(p),'Open '+label(p),p.source,async()=>child?open(child.id,p.id):d.properties(await target(g.id,i.id)));
   b.classList.add('sub-layer');
   b.onkeydown=e=>{if(e.key==='ArrowLeft'){e.preventDefault();reveal(i.id,null,true);}};
   return b;
  }
  function expand(g,on){
   if(on)openScenes.add(g.id);else openScenes.delete(g.id);
   draw(true);projectDesk.touch();
  }
  function sceneRow(g,on,count){
   const row=node('div','outline-scene'),word=doing(g),chosen=scene()?.id===g.id;
   row.dataset.owner=g.id;row.dataset.scene=g.id;row.setAttribute('role','listitem');row.toggleAttribute('data-selected',chosen);
   const toggle=action('',(on?'Collapse ':'Expand ')+g.name,on?down:right,()=>expand(g,!on),'scene-toggle');
   toggle.setAttribute('aria-expanded',String(on));
   const name=button('','Edit scene '+g.name,async()=>{
    openScenes.add(g.id);
    if(g.id!==scene()?.id)await open(g.id,undefined,{outline:true});
    else{choose();draw(true);}
    if(!sceneBoard.on())sceneBoard.focus(g.id);
   });
   name.className='resource scene-label';name.setAttribute('aria-current',String(chosen));
   name.title=g.name+' · '+count+(count===1?' layer':' layers');
   name.append(node('span','row-name',g.name));
   if(word){
    const say=node('small','scene-say',word);say.dataset.say=word.toLowerCase();
    name.append(say);name.setAttribute('aria-description',word);
   }
   const ops=node('div','scene-tools');
   ops.append(action('','Add to '+g.name,'add',()=>sourcePicker(g),'scene-add'),action('','Actions for '+g.name,'more',e=>sceneMenu(e,g),'scene-more'));
   row.append(toggle,name,ops);
   row.oncontextmenu=e=>sceneMenu(e,g);
   name.onkeydown=e=>{
    if(e.altKey&&(e.key==='ArrowUp'||e.key==='ArrowDown')){
     e.preventDefault();e.stopPropagation();
     director.reorder(g.name,director.ordered().findIndex(s=>s.id===g.id)+(e.key==='ArrowUp'?-1:1));draw();
    }else if(e.key==='ArrowLeft'||e.key==='ArrowRight'){
     e.preventDefault();expand(g,e.key==='ArrowRight');reveal(g.id,null,true);
    }
   };
   drag(name,{type:'scene',id:g.id,name:g.name});return row;
  }
  // The last line of the scene that is open for editing.
  const addRow=g=>action('Add','Add something to '+g.name,'add',()=>sourcePicker(g),'resource outline-add');
  function nothing(){
   const box=node('div','outline-none'),text=query.value.trim(),short=text.length>32?text.slice(0,31)+'…':text;
   if(!text)box.append(node('p','',onlyOn?'Everything is switched off.':'No scenes yet.'));
   else box.append(node('p','','Nothing in your scenes is called “'+short+'”.'),action('Add “'+short+'”…','Add '+short,'add',()=>{leave();return sourceLibrary.show(scene(),text);}));
   return box;
  }

  // ---- The first row, and what is looked for
  const finding=()=>!!query.value||document.activeElement===query;
  function top(){
   search.hidden=!finding();$('outlineFind').setAttribute('aria-expanded',String(!search.hidden));
   if(notes.hidden===onlyOn){
    notes.hidden=!onlyOn;
    if(onlyOn){
     const b=action('Only what is on','Show everything again',cross,()=>filter(false));
     b.append(b.querySelector('.glyph'));notes.replaceChildren(b);
    }else notes.replaceChildren();
   }
  }
  function find(){
   if(!search.hidden)return query.focus();
   studioSidebar.openRoom();
   back=document.activeElement;search.hidden=false;query.focus();query.select();top();
  }
  function leave(focus=false){
   const to=back;back=null;query.value='';
   if(focus)(to?.isConnected&&to!==document.body&&to!==query?to:$('outlineFind')).focus({preventScroll:true});
   else if(document.activeElement===query)query.blur();
   root.scrollTop=0;draw(true);
  }
  function filter(on){onlyOn=on;root.scrollTop=0;draw(true);}
  function openAll(on){
   openScenes.clear();if(on)for(const g of state.studio.scenes)openScenes.add(g.id);
   query.value='';draw(true);projectDesk.touch();
  }
  function more(from){
   const keys=state.settings.shortcuts,key=k=>(keys[k]||'').replaceAll('+',' '),on=sceneBoard.on(),all=state.studio.scenes.every(g=>openScenes.has(g.id));
   appMenu.open(from,[
    {text:'See all scenes',key:key('scene_all'),checked:on&&!sceneBoard.sourceMode(),run:()=>sceneBoard.overview()},
    {text:'See all sources',key:key('scene_active'),checked:sceneBoard.sourceMode(),run:()=>sceneBoard.active()},
    null,
    {text:'Only what is on',checked:onlyOn,run:()=>filter(!onlyOn)},
    {text:all?'Close all scenes':'Open all scenes',run:()=>openAll(!all)},
    ...(sceneDesk.removedCount()?[null,{text:'Recently removed…',run:()=>sceneDesk.showRemoved()}]:[])
   ],'More for scenes');
  }

  // ---- Drawing
  // Tab stops once in the list, at the row used last. The arrow keys go through it.
  function stops(){
   const list=[...root.querySelectorAll('[data-outline]')],here=index.get(used)??index.get(scene()?.id);
   const one=list.find(row=>Number(row.dataset.outline)===here)||list[0];
   for(const row of list)for(const b of row.matches('button')?[row]:row.querySelectorAll('button'))b.tabIndex=row===one?0:-1;
  }
  function paint(force=false){
   const long=rows.length>LONG;
   const from=long?Math.max(0,Math.floor(root.scrollTop/rowH)-12):0;
   const to=long?Math.min(rows.length,from+Math.ceil(root.clientHeight/rowH)+25):rows.length;
   const sig=from+'/'+to;
   if(!force&&(windowKey===sig||d.dragging()))return;
   windowKey=sig;
   const list=document.createDocumentFragment();
   const pad=n=>{if(n>0){const b=node('div','outline-space');b.style.height=n*rowH+'px';b.setAttribute('aria-hidden','true');list.append(b);}};
   pad(from);
   for(let n=from;n<to;n++){
    const row=rows[n].make();row.dataset.outline=n;
    row.classList.toggle('is-first',!!first&&rows[n].id===first);list.append(row);
   }
   pad(rows.length-to);root.replaceChildren(list);
   stops();d.highlight();
  }
  function draw(force=false){
   if(!state.studio||d.dragging())return;
   top();
   if(!d.ready())return;
   const s=scene(),scenes=director.ordered();
   if(lastScene!==s.id){
    if(autoOpen)openScenes.add(s.id);
    autoOpen=true;lastScene=s.id;
   }
   const term=query.value.trim().toLocaleLowerCase(),words=term.split(/\s+/);
   const has=(...v)=>words.every(w=>v.join(' ').toLocaleLowerCase().includes(w));
   const key=JSON.stringify([s.id,term,onlyOn,scenes.map(g=>[g.id,g.name,doing(g),g.items.map(i=>[i.id,label(i),i.source.id,templateName(i),i.transform.order,i.transform.visible,sourceOn(i),locks(i),term?textOf(i):null])])]);
   if(!force&&cache===key)return;
   cache=key;
   // Focus stays on the same row and on the same button of it, or goes to the row that took its place.
   const active=root.contains(document.activeElement)?document.activeElement:null,line=active?.closest('[data-outline]');
   const kept=line&&{n:Number(line.dataset.outline),id:rows[Number(line.dataset.outline)]?.id,part:parts.find(c=>active.classList.contains(c))};
   const scroll=root.scrollTop;index.clear();rows=[];first='';
   const add=(id,make)=>{index.set(id,rows.length);rows.push({id,make});};
   for(const g of scenes){
    const named=!term||has(g.name),on=!!term||openScenes.has(g.id);
    const layers=g.items.filter(i=>(!onlyOn||sourceOn(i))&&(named||has(g.name,textOf(i)))).sort((a,b)=>b.transform.order-a.transform.order);
    if(!named&&!layers.length||onlyOn&&!layers.length)continue;
    add(g.id,()=>sceneRow(g,on,g.items.length));
    if(term&&!first)first=named?g.id:layers.find(i=>has(textOf(i)))?.id||g.id;
    if(!on)continue;
    for(const i of layers){
     add(i.id,()=>layer(g,i));
     if(!branches.has(i.id))continue;
     const child=sourceType(i.source)==='scene'?byId(i.source.id):null;
     for(const p of [...(child?.items||i.children||[])].reverse())if(!onlyOn||sourceOn(p))add(i.id+'/'+p.id,()=>part(g,i,child,p));
    }
    if(!term&&!onlyOn&&(g.id===s.id||!layers.length))add('add/'+g.id,()=>addRow(g));
   }
   if(!rows.length)add('none',nothing);
   rowH=parseFloat(getComputedStyle(root).getPropertyValue('--row'))||32;
   paint(true);root.scrollTop=scroll;
   if(rows.length>LONG)paint();
   if(kept){
    const same=index.get(kept.id),row=rowAt(same??Math.min(kept.n,rows.length-1));
    (same!==undefined&&kept.part&&row?.querySelector('.'+kept.part)||mainOf(row))?.focus({preventScroll:true});
   }
  }
  // The words follow at once, not with the next look at the layers.
  function follow(){
   const now=state.studio.scenes.map(doing).join();
   if(now===said)return false;
   said=now;draw();return true;
  }
  function reset(){
   lastScene=null;autoOpen=true;cache='';used='';openScenes.clear();branches.clear();query.value='';onlyOn=false;root.scrollTop=0;
  }
  function install(){
   const seek=action('','Find a scene or layer',lens,()=>search.hidden?find():leave(true)),dots=action('','More for scenes','more',()=>more(dots));
   const hide=action('','Hide scenes','M3 4h18v16H3zM9 4v16',()=>toggleDock('left'));
   seek.id='outlineFind';dots.id='outlineMore';hide.id='collapseLayers';
   // A press on Find closes the field as well. It must not lose its focus first.
   seek.onpointerdown=e=>e.preventDefault();
   head.append(seek,dots,action('','New scene','add',roomTools.createScene),hide);
   const clear=action('','Close Find',cross,()=>leave(true));clear.onpointerdown=e=>e.preventDefault();
   search.prepend(roomTools.icon(lens));search.append(clear);
   root.setAttribute('role','list');root.setAttribute('aria-label','Scenes and layers');
   query.oninput=()=>{root.scrollTop=0;draw(true);};
   query.onblur=()=>top();
   query.onkeydown=e=>{
    if(e.isComposing)return;
    if(e.key==='Escape'){e.preventDefault();e.stopPropagation();leave(true);}
    if(e.key==='ArrowDown'){e.preventDefault();mainOf(rowAt(0))?.focus();}
    if(e.key==='Enter'){e.preventDefault();(first?mainOf(rowAt(index.get(first))):root.querySelector('.outline-none button'))?.click();}
   };
   root.onkeydown=guarded(async e=>{
    const row=e.target.closest('[data-outline]'),n=Number(row?.dataset.outline),step={ArrowDown:1,ArrowUp:-1}[e.key];
    if(!row||e.ctrlKey||e.altKey||e.metaKey||!step&&!['Home','End'].includes(e.key))return;
    e.preventDefault();e.stopPropagation();
    if(step<0&&!n){if(!search.hidden)query.focus();return;}
    const id=rows[step?n+step:e.key==='Home'?0:rows.length-1]?.id;if(!id)return;
    reveal(id,null,true);
    const item=rowAt(index.get(id));
    if(item?.dataset.layer&&item.dataset.owner===scene().id)await target(scene().id,id,e.shiftKey);
   });
   root.addEventListener('focusin',e=>{
    const id=rows[Number(e.target.closest('[data-outline]')?.dataset.outline)]?.id;
    if(id&&id!==used){used=id;stops();}
   });
   root.onscroll=()=>{if(rows.length>LONG&&!frame)frame=requestAnimationFrame(()=>{frame=0;paint();});};
   new ResizeObserver(()=>{if(rows.length>LONG)paint();}).observe(root);
  }
  install();
  return {draw,follow,reset,reveal,held,find,openScenes,
   restore(names){if(Array.isArray(names)){autoOpen=false;for(const s of state.studio.scenes)if(names.includes(s.name))openScenes.add(s.id);}},
   serialize:()=>state.studio.scenes.filter(g=>openScenes.has(g.id)).map(g=>g.name)};
 }
 return {create,sourceOn,doing};
})();
