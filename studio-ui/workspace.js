'use strict';
const workspaceUI=(()=>{
 const groups=[
  ['graphic','Graphic','Titles, timers and HTML','custom web graphics countdown css'],
  ['scene','Scene','Nest another scene','composite reuse layers'],
  ['camera','Camera','Webcam or capture card','webcam capture video'],
  ['audio','Microphone','Audio input','sound mic voice'],
  ['application_audio','App audio','Discord, games or music','windows application spotify audio chat call voice'],
  ['phone','DroidCam','Phone over Wi-Fi or USB','iphone android mobile camera'],
  ['display_capture','Screen','Share a display','screen capture monitor desktop'],
  ['window_capture','Window','Share one app','game capture application'],
  ['media','Media file','Video or audio','clip movie music mp4 mov wav'],
  ['image','Image','PNG or JPEG','photo picture jpg logo'],
  ['text','Text','Title or lower third','type caption label'],
  ['color','Solid color','Backdrop or fill','background colour'],
  ['browser','Browser','Link or stream overlay','web url website chat alerts widget']
 ];
 async function pickWindow(scene){
  const list=node('div','device-list'),body=node('div','device-dialog'),search=node('input');
  search.type='search';search.placeholder='Find a window';search.setAttribute('aria-label','Find a window');
  let windows=[];
  function draw(){
   list.replaceChildren();
   for(const d of windows.filter(d=>d.name.toLowerCase().includes(search.value.trim().toLowerCase()))){
    const b=button(d.name,'Share '+d.name,async()=>{
     const existing=scene.items.find(i=>i.source.kind==='window_capture'&&i.source.settings.window===d.device_id);
     if(existing){closeModal();roomTools.reveal(existing.source,scene);return;}
     const name=distinct(d.name);
     const added=await tool('obs_add_source',{kind:'window_capture',name,scene_id:scene.id,settings:{window:d.device_id,cursor:true}});
     closeModal();
     if(added?.source){await roomTools.position({...added.source,item:added},scene,'fit');roomTools.reveal(added.source,scene);}
     panels.refresh();
    });
    b.prepend(sourceGlyph({kind:'window_capture'}));list.append(b);
   }
   if(!list.children.length)list.append(node('p','muted',state.preview?.obs_live?'No matching windows. Open the app and refresh.':'Window capture needs a live session.'));
  }
  async function scan(){
   windows=(await api('window_list'))?.windows||[];draw();
  }
  const tools=node('div','device-heading');tools.append(search,button('Refresh','Refresh windows',scan));
  body.append(tools,list,button('Back','Back to sources',()=>add(scene)));
  modal('Share a window',body);search.focus();await scan();
 }
 function distinct(name){
  const taken=state.studio.scenes.flatMap(s=>[s.name,...s.items.map(i=>i.source.name)]);
  let n=2,key=name.slice(0,108);
  while(taken.includes(key))key=name.slice(0,108)+' '+n++;
  return key;
 }
 async function choose(kind,title,scene){
  if(kind==='text'&&state.room==='design')return webGraphics.add('plain',scene);
  if(kind==='graphic')return webGraphics.library(scene);
  if(kind==='scene')return sceneDesk.nest(scene);
  if(kind==='camera')return cameraPicker(scene);
  if(kind==='display_capture')return deviceDesk.choose(scene,true);
  if(kind==='window_capture')return pickWindow(scene);
  if(kind==='audio')return microphones(scene);
  if(kind==='application_audio')return appAudio.catalog(scene);
  if(kind==='phone')return deviceDesk.phone();
  if(native&&(kind==='image'||kind==='media')){
   const same=projectDesk.stay(),file=await native('studio_choose_media',{videoOnly:false,imageOnly:kind==='image'});
   same();
   if(file)sourceForm(kind,title,scene,{file});return;
  }
  sourceForm(kind,title,scene);
 }
 function add(scene,tab='new'){
  if(!scene?.items)scene=current();
  if(state.scale){toast('Return to a capture session to add sources.');return;}
  if(!scene)return roomTools.createScene();
  const wrap=node('div','source-picker'),filter=node('input'),choices=node('div','source-choices');
  const head=node('div','add-target'),tabs=node('div','tab-pair'),footer=node('div','source-footer');
  const dest=roomTools.select('Add to scene',state.studio.scenes.map(s=>[s.id,s.name]),scene.id,id=>{
   scene=state.studio.scenes.find(g=>g.id===id);paint();
  });
  head.append(node('span','muted','Add to'),dest);
  filter.type='search';filter.placeholder='Search sources and devices';filter.setAttribute('aria-label','Search input types');
  const devices=node('div','suggested-devices'),none=node('p','no-source-type','Nothing matches your search.');
  const empty=node('p','muted','Select a device to add it to this scene.');
  function paint(){
   const query=filter.value.trim().toLowerCase();
   choices.replaceChildren();devices.replaceChildren();
   choices.dataset.scope=tab;empty.hidden=true;
   const match=(...words)=>query.split(/\s+/).every(q=>words.join(' ').toLowerCase().includes(q));
   for(const el of tabs.children)el.setAttribute('aria-pressed',String(el.dataset.scope===tab));
   if(tab==='new'){
    for(const [kind,title,description,search] of groups){
     if(!match(title,description,search))continue;
     const b=button('',title,()=>choose(kind,title,scene));b.dataset.sourceKind=kind;
     const label=node('span','source-option-text');
     label.append(node('strong','',title),node('small','',description));
     b.append(sourceGlyph({kind}),label);choices.append(b);
    }
   }
   if(tab==='existing'){
    const seen=new Set(scene.items.map(i=>i.source.id));
    for(const from of state.studio.scenes){
     for(const item of from.items){
      const s=item.source;if(seen.has(s.id)||item.children?.length||typeof s.kind!=='string'&&!webGraphics.is(s))continue;
      seen.add(s.id);
      if(!match(s.name,from.name,roomTools.nameOf(s)))continue;
      const b=button('','Use '+s.name,()=>roomTools.link(s,scene)),label=node('span','source-option-text');
      label.append(node('strong','',s.name),node('small','',from.name));b.append(sourceGlyph(s),label);choices.append(b);
     }
    }
    none.textContent=query?'No matching sources.':'No other sources to add. Create a new one first.';
   }else if(tab==='devices'||query){
    for(const [list,type] of [[deviceDesk.cameras(),'camera'],[deviceDesk.microphones(),'microphone']]){
     for(const d of list)if(match(d.name,type))devices.append(deviceDesk.deviceOption(d,type,scene));
    }
    none.textContent=query?'No matches.':'No devices detected. Check the connection or choose DroidCam.';
   }else none.textContent='No matches.';
   none.hidden=!!choices.childElementCount||!!devices.childElementCount;
   footer.hidden=tab==='new';
   footer.replaceChildren(node('span','muted',tab==='existing'?'Settings are shared. Each scene keeps its own placement.':'Test before switching. A plus adds another layer.'));
  }
  for(const [id,title] of [['new','New'],['devices','Devices'],['existing','Use existing']]){
   const b=button(title,title,()=>{tab=id;filter.value='';paint();filter.focus();});
   b.dataset.scope=id;tabs.append(b);
  }
  filter.oninput=paint;
  filter.onkeydown=e=>{
   if(!['Enter','ArrowDown'].includes(e.key)||e.isComposing)return;
   const first=choices.querySelector('button')||devices.querySelector('button.add-device')||devices.querySelector('button');
   if(!first)return;e.preventDefault();if(e.key==='Enter')first.click();else first.focus();
  };
  choices.onkeydown=e=>{
   if(!['ArrowDown','ArrowUp','ArrowLeft','ArrowRight'].includes(e.key))return;
   const items=[...choices.children],cols=new Set(items.map(b=>b.offsetLeft)).size;
   const next=items.indexOf(e.target)+({ArrowDown:cols,ArrowUp:-cols,ArrowLeft:-1,ArrowRight:1})[e.key];
   e.preventDefault();if(next<0)filter.focus();else items[next]?.focus();
  };
  wrap.append(head,tabs,filter,choices,devices,none,footer);
  modal('Add source',wrap);paint();filter.focus();
  deviceDesk.refresh().then(()=>{if(wrap.isConnected&&document.activeElement===filter)paint();});
 }
 function room(name){
  const edit=['edit','audio','color'].includes(name);
  // The header row names the open tool. This older row stays out of sight.
  if(edit)document.querySelector('[data-view="'+name+'"] .room-heading').prepend($('editTabs'));
  for(const b of $('editTabs').children)b.setAttribute('aria-pressed',String(b.dataset.editor===name));
  document.documentElement.classList.toggle('full-sheet',name==='plugins');
  if(!['inputs','color','live'].includes(name))panels.hide(false);
  if(name==='live')liveDesk.mountLive();
 }
 function addPair(){
  const group=node('div','pair-row');
  for(const [name,type]of [['Camera','camera'],['Microphone','mic']]){
   const row=node('div','media-input'),input=node('input');
   input.dataset.file=type;input.placeholder=name+' file';input.setAttribute('aria-label',name+' file');
   row.append(input);
   if(native)row.append(roomTools.action('','Choose '+name.toLowerCase()+' file',mediaFolder,async()=>{
    const path=await native('studio_choose_media',{videoOnly:type==='camera',imageOnly:false});
    if(path){input.value=path;input.title=path;input.scrollLeft=input.scrollWidth;}
   }));
   group.append(row);
  }
  const seconds=roomTools.number(0,-3600,3600,()=>{},.001);seconds.dataset.file='offset';
  const align=roomTools.field('Offset · s',seconds);
  const remove=button('×','Remove pair',()=>group.remove());align.append(remove);group.append(align);
  $('pairList').append(group);
 }
 function mapping(){
  if($('logiccutPreset').value!=='speaker-switch')return [];
  const pairs=[...$('pairList').children].map(row=>Object.fromEntries([...row.querySelectorAll('[data-file]')].map(input=>[input.dataset.file,input.type==='number'?input.valueAsNumber:input.value.trim()])));
  if(pairs.length<2||pairs.some(p=>!p.camera||!p.mic||!Number.isFinite(p.offset)))throw Error('Choose the camera and mic files for at least two angles.');
  return pairs;
 }
 // A file from Windows lands where the pointer is, and nowhere else. The place is marked while the file is held over it.
 const picture=/\.(jpe?g|png)$/i,sound=/\.(wav|flac|mp3|m4a|aac|ogg)$/i,film=/\.(mp4|mkv|mov|webm|avi)$/i;
 let marked=null;
 function mark(el,name){
  if(marked&&(marked.el!==el||marked.name!==name))marked.el.classList.remove(marked.name);
  marked=el?{el,name}:null;el?.classList.add(name);
 }
 function under(v){
  const x=v.position?.x/devicePixelRatio,y=v.position?.y/devicePixelRatio;
  if(!Number.isFinite(x)||!Number.isFinite(y))return {};
  const hit=document.elementFromPoint(x,y),scan=hit?.closest('.photo-scan');
  if(scan)return {x,y,scan,el:scan,name:'drag-in'};
  if(!$('modalBackdrop').hidden)return {x,y};
  const sounds=state.room==='live'&&hit&&soundboard.place(hit);if(sounds)return {x,y,sounds,el:sounds,name:'drop-sounds'};
  if(state.room==='edit')return {x,y,edit:!animationDesk.active()};
  if(state.room!=='design'||!hit)return {x,y};
  const id=hit.closest('[data-board-scene]')?.dataset.boardScene||hit.closest('#designTree [data-owner]')?.dataset.owner;
  const plate=hit.closest('[data-board-scene]'),r=$('designSurface').getBoundingClientRect();
  if(id)return {x,y,scene:id,plate,el:plate||[...$('designTree').querySelectorAll('[data-scene]')].find(e=>e.dataset.scene===id),name:'drop-scene'};
  // Handles and the offer of an empty scene lie over the picture, but they are not inside it.
  const inside=hit.closest('#designViewport')&&!sceneBoard.on()&&x>=r.left&&x<=r.right&&y>=r.top&&y<=r.bottom;
  return inside?{x,y,scene:sceneDesk.scene()?.id,plate:$('designSurface'),el:$('designSurface'),name:'can-drop'}:{x,y};
 }
 function dropped(v){
  if(v.type==='leave'){mark(null);return editorDesk.dropLeave();}
  const to=under(v);
  if(v.type!=='drop'){mark(to.el,to.name);if(to.edit)editorDesk.dropAt(to.x,to.y);else editorDesk.dropLeave();return;}
  mark(null);editorDesk.dropLeave();
  if(!v.paths?.length)return;
  if(to.scan)return to.scan.takePaths(v.paths);
  if(to.sounds)return guarded(soundboard.take)(v.paths);
  if(!$('modalBackdrop').hidden)return toast('Close this window first, then drop the files again.');
  if(state.room==='edit'){
   const opts=to.edit?editorDesk.dropAt(to.x,to.y,false):null;
   return opts?editorDesk.drop(v.paths,opts):toast(to.edit?'Drop files on the picture or on a track.':'Drop files on the picture or on a track in Edit.');
  }
  if(!to.scene&&state.room!=='inputs')return toast(state.room==='design'?'Drop files on the picture or on a scene in the list.':'Drop files on a picture or on a scene in Scenes, or on a track in Edit.');
  const files=v.paths.filter(p=>picture.test(p)||sound.test(p)||film.test(p)),left=v.paths.length-files.length;
  if(!files.length)return toast('Drop a video, audio file, PNG or JPEG.');
  if(state.room==='inputs')return sourceForm(picture.test(files[0])?'image':'media',picture.test(files[0])?'Image':'Media file',current(),{file:files[0]});
  const scene=state.studio.scenes.find(g=>g.id===to.scene);
  if(!scene)return toast('Choose a scene again.');
  const r=to.plate?.getBoundingClientRect(),[w,h]=roomTools.frame(),all=files.slice(0,64),same=projectDesk.stay();
  const at=r?{x:w*(to.x-r.left)/r.width,y:h*(to.y-r.top)/r.height}:all.length>1?{x:w/2,y:h/2}:null;
  // Several files lie like a fan of cards, so each one can be seen and taken.
  const place=n=>at&&{x:Math.min(w,at.x+n%8*w*.03),y:Math.min(h,at.y+n%8*h*.03)};
  const what=all.length>1?all.length+' files':'“'+baseName(all[0])+'”';
  return guarded(sourceLibrary.sure)({text:'Add '+what+' to “'+scene.name+'”?',scene,sound:all.every(p=>sound.test(p))},guarded(async()=>{
   for(const [n,path] of all.entries())await sourceLibrary.file(path,scene,place(n),same);
   if(files.length>64)toast('Added the first 64 files.');
   else if(left)toast(left>1?left+' files are no video, sound or picture. They were left out.':'One file is no video, sound or picture. It was left out.');
  }));
 }
 function install(){
  for(const b of $('editTabs').children)b.onclick=()=>showRoom(b.dataset.editor);
  $('addPair').onclick=addPair;addPair();addPair();
  $('editSetup').title='Processing settings';
  $('appearanceSettings').onclick=appearanceSettings;
  $('appearanceSettings').classList.remove('icon-button');
  if(!panels.mode&&native&&window.__TAURI__.webview){
   window.__TAURI__.webview.getCurrentWebview().onDragDropEvent(({payload:v})=>dropped(v)).catch(()=>{});
  }
 }
 return {add,install,room,mapping,distinct,choose,groups};
})();
