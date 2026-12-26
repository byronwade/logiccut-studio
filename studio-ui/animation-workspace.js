'use strict';
// A shot is an Edit surface. It can be suspended while inspecting a source
// or its surrounding cut. Per-project data is owned by projectDesk.
const animationDesk=(()=>{
 let view=null,visible=false,revision=0,root;
 const left='M20 12H5m6-6-6 6 6 6',panel='M4 4h16v16H4zM15 4v16';
 const active=()=>visible&&!!view&&state.room==='edit';
 const scene=id=>state.studio?.scenes?.find(s=>s.id===id);
 const dimmed=()=>!$('modalBackdrop').hidden||!$('countdown').hidden||!$('contextPop').hidden||!$('askMenu').hidden;
 const draftTitle=()=>active()?view.title?.()||'Animation':null;
 const toolbar=()=>{
  if(!state.studio)return;
  for(const [key,match] of Object.entries({headerAnimate:active(),headerTimeline:!active()&&editorDesk.active(),
   headerClip:!active()&&!editorDesk.active()&&state.room==='edit',headerGrade:state.room==='color',headerSound:state.room==='audio'})){
   $(key)?.setAttribute('aria-pressed',String(match));
  }
 };
 function install(){
  if(panels.mode||root)return;
  root=node('section','edit-shot');
  root.id='animationWorkspace';root.hidden=true;root.setAttribute('aria-label','Animation workspace');
  document.querySelector('#main [data-view=edit]').append(root);
  editorDesk.animationBridge?.(fromClip);
  document.addEventListener('keydown',e=>{
   if(!active()||e.defaultPrevented||e.isComposing||dimmed()||
    e.target.closest('input,select,textarea,video,[contenteditable=true],#aiPanel,#utility,#side,#appMenu,#ask,.motion-options'))return;
   if(e.key==='Escape'&&!studioSidebar.isFull()&&!panels.front()&&!state.settings.appearance.cinema&&!e.target.closest('.motion-rail')){
    e.preventDefault();guarded(back)();return;
   }
   if(e.key===' '&&!e.altKey&&!e.ctrlKey&&!e.metaKey&&!pressesControl(e)&&!e.repeat){
    e.preventDefault();view.transport();
   }
  });
 }
 function room(name,target){
  if(!root)return;
  const next=!!view&&name==='edit'&&target==='animation';
  if(visible&&!next)view?.suspend();
  visible=next;
  root.hidden=!next;document.documentElement.classList.toggle('animation-mode',next);
  if(next){
   $('clipPlayer').pause();
   for(const id of ['livePreviewImg','scenePreviewImg'])$(id).removeAttribute('src');
  }
  toolbar();
 }
 function leave(){
  if(!visible)return;
  room(state.room);
  studioHeader.title();
 }
 function dispose(){
  leave();
  const current=view;view=null;revision++;
  current?.size?.disconnect();current?.close();root?.replaceChildren();
 }
 function show(){
  if(!view)return;
  if(!scene(view.scene))throw Error('This scene is no longer available. Choose a layer in Scenes.');
  panels.hide(false);
  editorDesk.suspend?.();
  showRoom('edit',true,'animation');toolbar();
  const ref=view;
  requestAnimationFrame(()=>{
   if(active()&&ref===view){view.restore?.();view.pane.focus({preventScroll:true});}
  });
 }
 function mount(o){
  if(!root)throw Error('Open Animation in the main Studio workspace.');
  const fromCut=!!o.cut||state.room==='edit'&&editorDesk.active()&&!visible;
  const source=visible&&view?.returnTo;
  dispose();
  const current=++revision;
  view={...o,returnTo:o.cut?'timeline':source||(fromCut?'timeline':state.room==='edit'?'clip':'scene')};
  const label=view.returnTo==='timeline'?'Back to timeline':view.returnTo==='clip'?'Back to clip':'Back to scene';
  const go=roomTools.action(label.replace('Back to ','').replace(/^./,c=>c.toUpperCase()),label,left,back,'shot-back');
  go.title=label+' · Esc';
  const hide=roomTools.action('','Hide animation controls',panel,()=>setTools(!o.pane.classList.contains('compact-controls')),'shot-drawer');
  const setTools=hidden=>{
   o.pane.classList.toggle('compact-controls',hidden);
   const label=hidden?'Show animation controls':'Hide animation controls';
   hide.setAttribute('aria-expanded',String(!hidden));hide.setAttribute('aria-label',label);hide.title=label;
   hide.setAttribute('aria-controls','shotProperties');o.right.id='shotProperties';o.right.inert=hidden;
  };
  const size=new ResizeObserver(rows=>{
   const width=rows[0]?.contentRect.width;if(!width||current!==revision)return;
   const next=width<=715;
   if(next!==o.small){o.small=next;setTools(o.small);}
  });
  setTools(root.clientWidth?root.clientWidth<=715:innerWidth<=715);size.observe(root);view.size=size;
  o.top.prepend(go);o.top.append(hide);o.pane.tabIndex=-1;
  view.openTools=()=>setTools(false);
  root.append(o.pane);show();
  return {current:()=>revision===current,active:()=>active()&&revision===current,
   showTools:()=>{if(revision===current)view.openTools();},
   update:()=>{if(active()&&revision===current)studioHeader.title();}};
 }
 async function back(){
  if(!view)return;
  const o=view;
  const s=scene(o.scene);
  const i=s?.items.find(i=>i.id===o.item());
  leave();
  if(o.returnTo==='timeline')return timeline();
  if(o.returnTo==='clip')return clip();
  await sceneDesk.open(s?.id||current()?.id,i?.id);
  if(!s)toast('The original scene is unavailable.');
 }
 function timeline(){leave();editorDesk.open();toolbar();studioHeader.title();}
 function clip(){leave();editorDesk.source();toolbar();}
 async function open(){
  if(active()){view.pane.focus({preventScroll:true});return;}
  if(view&&scene(view.scene)){show();return;}
  const s=sceneDesk.scene()||current();
  if(!s)throw Error('Choose a scene first.');
  const last=motionSequence.recentFor(s,null);
  return motionSequence.open(s,null,last);
 }
 async function fromClip(link={}){
  const s=sceneDesk.scene()||current();if(!s)throw Error('Create a scene for this shot.');
  if(link.id&&!/^[a-zA-Z0-9_-]{1,96}$/.test(link.id))throw Error('That animation reference is invalid.');
  return motionSequence.open(s,null,null,{prior:link.id||null,cut:{...link}});
 }
 async function sendToEdit(job,cut){
  if(!editorDesk.importAnimation||!job?.file||job.state!=='ready')throw Error('Finish rendering this take first.');
  if(projectDesk.loading())throw Error('Wait until the project has opened.');
  const opening=view;
  try{
   const link=await editorDesk.importAnimation({...cut,previous:cut?.id||null,id:job.id,path:job.file,name:job.recipe.name});
   timeline();
   return link;
  }catch(e){
   // A stale or shorter revision should leave the reviewed render in focus.
   if(view===opening&&state.room==='edit'&&!projectDesk.loading())show();
   throw e;
  }
 }
 return {active,install,open,mount,back,room,leave,dispose,toolbar,clip,timeline,fromClip,sendToEdit,draftTitle};
})();
