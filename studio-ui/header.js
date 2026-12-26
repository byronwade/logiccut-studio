'use strict';
// The bar beside the sidebar: the project, what is open in it, and the tools
// of this place. Record and Go live keep their place and width at the right.
const studioHeader=(()=>{
 const route=r=>['edit','color','audio'].includes(r)?'edit':r==='inputs'?'design':r;
 let room='',label='',waiting=false,beside='';
 const close=()=>appMenu.close();
 // The choice of another place for the room list has no effect any more.
 function layout(){
  document.documentElement.dataset.rail='side';
  const key=state.settings?.shortcuts?.palette;
  $('headerFind').querySelector('kbd').textContent=key?.replaceAll('+',' ')||'';
  $('headerFind').title='Search'+(key?' · '+key:'');
  fit();
 }
 function edited(){return state.room==='design'?sceneDesk.scene():current();}
 function title(){
  if(!state.studio||panels.mode)return;
  const r=state.room,s=edited();
  studioSidebar.paint();studioTabs.sync();
  const animating=animationDesk.active();
  const name=animating?animationDesk.draftTitle():r==='deliver'?'Outputs':r==='plugins'?'Plugins':
   ['audio','edit','color'].includes(r)?(typeof editorDesk!=='undefined'&&editorDesk.name?.()||baseName($('logiccutFile').value)||'Untitled edit'):s?.name||'Choose a scene';
  const tag=r==='design'?(s?.id===current()?.id?(state.streaming?'Live':state.studio.recording?.active?'Recording':''):'Draft'):'';
  const key=[name,tag,r,animating].join('|');
  if(label===key)return;
  label=key;
  const b=$('documentButton');
  setText('documentName',name);setText('documentState',tag);
  $('documentState').hidden=!tag;$('documentState').classList.toggle('on-air',tag==='Live'||tag==='Recording');
  b.disabled=animating||r==='deliver'||r==='plugins';
  b.title=b.disabled?name:route(r)==='edit'?'Choose project or media':'Choose a scene';
  b.setAttribute('aria-label',b.disabled?name:b.title+' · '+name);
  fit();
 }
 // What else in the bar can change its width.
 const besides=()=>['drawerOpen'].map($),near=()=>besides().map(el=>el.outerHTML).join();
 // The project's name and whether it is saved. projects.js calls this.
 function project(name,value,why){
  const b=$('projectButton'),s=$('saveState');
  setText('projectName',name);b.title='Project · '+name;b.setAttribute('aria-label',b.title);
  const bad=['Save failed','Saving paused'].includes(value);
  const text=value==='Save failed'?'Not saved · Try again':value==='Saving paused'?'Not saved · Review':value==='Unsaved'?'Saving…':value==='Local'?'Not saved yet':value;
  setText('saveState',text);s.hidden=!text;s.classList.toggle('bad',bad);s.tabIndex=bad?0:-1;s.title=why||text;
  fit();
 }
 function projectMenu(){
  const keys=state.settings.shortcuts,items=projectDesk.available()?[
   {text:'New project',run:()=>projectDesk.namePrompt('new')},
   {text:'Open project',key:keys.projects,run:()=>projectDesk.library()},
   {text:'Save version',key:keys.save_version,run:()=>projectDesk.checkpoint()},
   {text:'Versions',run:()=>projectDesk.library(true)},
   {text:'Save a copy',run:()=>projectDesk.namePrompt('copy')},
   {text:'Rename',run:()=>projectDesk.namePrompt('rename')},null]:[];
  items.push({text:'Open media',run:()=>chooseMedia('logiccutFile','edit')},
   {text:'Collaborate on this network',run:()=>crewDesk.open()},null,{heading:'More places'},
   {text:'Inputs',key:keys.room_inputs,run:()=>showRoom('inputs')},{text:'Color',key:keys.room_color,run:()=>showRoom('color')},
   {text:'Audio',key:keys.room_audio,run:()=>showRoom('audio')},{text:'Outputs',key:keys.room_deliver,run:()=>showRoom('deliver')});
  appMenu.open($('projectButton'),items,'Project');
 }
 // Several changes in one go need one fit. It runs before the window is drawn.
 function fit(){
  if(waiting||panels.mode)return;
  waiting=true;queueMicrotask(()=>{waiting=false;share();beside=near();});
 }
 // A tool keeps its word or moves into More, the last one first. Nothing here
 // may push Record or Go live. All widths are read together, because a look
 // after each change makes the page lay itself out again.
 function share(){
  const bar=$('docbar'),more=$('headerMore'),all=[...$('workspaceTools').querySelectorAll('.head-tool')];
  const tools=all.filter(b=>!b.dataset.more),names=[$('projectButton'),$('documentButton')],gap=2;
  for(const b of all)b.classList.toggle('overflowed',!!b.dataset.more);
  if(more)more.hidden=tools.length===all.length;
  for(const n of names)n.style.minWidth='max-content';
  const over=()=>bar.scrollWidth-bar.clientWidth,wide=tools.map(b=>b.getBoundingClientRect().width+gap);
  // The two names may shorten to these widths before a tool moves.
  const least=names.map((n,i)=>Math.min(n.offsetWidth,[140,210][i]));
  let left=over()-names.reduce((sum,n,i)=>sum+n.offsetWidth-least[i],0);
  names.forEach((n,i)=>{n.style.minWidth=least[i]+'px';});
  const move=()=>{
   if(more.hidden){more.hidden=false;left+=32+gap;}
   tools.pop().classList.add('overflowed');left-=wide.pop();
  };
  while(left>=1&&tools.length)move();
  // The sum is right to a pixel. This look is the proof.
  while(over()>0&&tools.length)move();
  if(over()>0)for(const n of names)n.style.minWidth='0';
 }
 function addTool(id,name,shape,fn,text,rare=false){
  const b=roomTools.action(text,name,shape,fn,'head-tool');b.id=id;if(rare)b.dataset.more='1';$('workspaceTools').append(b);return b;
 }
 function outputs(stream=false){
  closeModal();showRoom('deliver');liveDesk.tab(stream);
 }
 function enter(r){
  close();room=r;label='';
  const tools=$('workspaceTools');tools.replaceChildren();
  if(['design','inputs','live'].includes(r)){
   addTool('headerInsert','Add to this scene','add',()=>sourcePicker(edited()),'Add');
   if(r==='design'){
    addTool('headerInputs','Inputs · cameras and microphones','camera',()=>showRoom('inputs'),'Devices');
    addTool('headerGraphic','Titles and overlays','M3 4h18v16H3zM7 11h10M7 15h6',()=>webGraphics.library(edited()),'Titles and overlays',true);
    addTool('headerText','Draw a text box','M5 7V4h14v3M12 4v16m-4 0h8',()=>sceneDesk.drawing('plain'),'Draw a text box',true);
    addTool('headerShape','Draw a shape','M4 4h16v16H4z',()=>sceneDesk.drawing('shape'),'Draw a shape',true);
    addTool('headerPen','Freehand','M4 20l1-5 12-12 4 4-12 12zM14 6l4 4',()=>sceneDesk.drawing('pen'),'Draw freehand',true);
    addTool('headerMulti','Multiview · test cameras and microphones','grid',()=>deviceDesk.view(true),'Multiview',true);
   }else{
    addTool('headerDesign','Edit this scene','layers',()=>sceneDesk.open(current()?.id),'Edit scene');
    if(r==='live'){
     addTool('headerSetup','Set up a show','M5 6h14v13H5zM8 3h8M10 10l5 3-5 3z',streamSetup.open,'Set up a show',true);
     addTool('headerAudience','Live chat and channels',channelDesk.icon,()=>channelDesk.open(),'Live chat');
     addTool('streamOutput','Where to stream','props',()=>liveDesk.outputs(),'Where to stream');
     addTool('discordSetup','Discord',appAudio.callIcon,appAudio.setup,'Discord',true);
    }
   }
  }else if(route(r)==='edit'){
   addTool('headerTimeline','Edit timeline','M3 5h18v14H3zM3 12h18M10 5v7m6 0v7',animationDesk.timeline,'Timeline');
   addTool('headerClip','Edit source clip','M4 5h16v14H4zM10 9l5 3-5 3z',animationDesk.clip,'Clip');
   addTool('headerAnimate','Edit animation','M12 2 3 12l9 10 9-10zM18 3l3 3M3 4l2 2',animationDesk.open,'Animate',true);
   addTool('headerMedia','Import media','add',()=>{if(animationDesk.active())animationDesk.timeline();return editorDesk.importMedia();},'Add media');
   addTool('headerGrade','Adjust color','color',()=>showRoom('color'),'Color');
   addTool('headerSound','Mix audio','M3 10v4m4-8v12m5-15v18m5-14v10m4-7v4',()=>showRoom('audio'),'Sound');
   if(togetherDesk.available()){addTool('headerTogether','Work together','M3 20v-1a5 5 0 0 1 5-5h2a5 5 0 0 1 5 5v1M6 7a3.5 3.5 0 1 0 7 0 3.5 3.5 0 1 0-7 0M16 4q5 3 0 6m2 4q4 1 4 6',()=>togetherDesk.open(),'Work together');togetherDesk.paint();}
   addTool('headerExport','Export movie','M12 3v12m-5-5 5-5 5 5M4 14v6h16v-6',()=>typeof editorDesk==='undefined'?outputs(false):editorDesk.exportMovie(),'Export');
  }
  // Outputs and Plugins have their own buttons, and Settings is in the sidebar.
  if(!tools.childElementCount){title();return;}
  const more=roomTools.action('','More tools','M5 12h.01M12 12h.01M19 12h.01',()=>appMenu.open(more,
   [...tools.querySelectorAll('.overflowed')].map(b=>({text:b.textContent||b.title,run:()=>b.click()})),'More tools'));
  more.id='headerMore';more.hidden=true;tools.append(more);
  title();animationDesk.toolbar();
 }
 function install(){
  $('appearanceSettings').onclick=()=>{close();appearanceSettings();};
  $('projectButton').append(roomTools.icon('M6 9l6 6 6-6'));$('projectButton').onclick=guarded(projectMenu);
  $('saveState').onclick=guarded(()=>{if($('saveState').classList.contains('bad'))return projectDesk.paused()?projectDesk.library():projectDesk.save();});
  new ResizeObserver(fit).observe($('docbar'));
  // Every pulse of the numbers sets some of these again. Only a real change needs another fit.
  for(const el of besides())new MutationObserver(()=>{if(near()!==beside)fit();}).observe(el,{childList:true,subtree:true,attributes:true,attributeFilter:['hidden','class']});
  $('documentButton').onclick=guarded(()=>{
   if(route(room)==='edit'){
    if(typeof editorDesk!=='undefined')return editorDesk.library();
    if(room!=='edit')showRoom('edit');
    studioSidebar.openRoom();return;
   }
   sceneDesk.jump(room!=='design');
  });
  $('documentButton').append(roomTools.icon('M6 9l6 6 6-6'));
 }
 return {layout,install,enter,title,project,close,outputs,fit};
})();
