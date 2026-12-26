'use strict';

// The main window owns the edit. Layer previews are local to this workspace.
// Nothing here switches Program or changes the live mixer.
const editorDesk=(()=>{
 const M=movieModel;
 const icons={
  film:'M3 5h18v14H3zM7 5v14M17 5v14M3 10h4M3 14h4M17 10h4M17 14h4',
  media:'M3 5h8l2 2h8v12H3zM9 13h6M12 10v6',new:'M12 5v14M5 12h14',
  video:'M4 4h16v16H4zM10 8l6 4-6 4z',audio:'M4 11v2m4-6v10m4-14v18m4-15v12m4-8v4',
  play:'M7 4l12 8-12 8z',back:'M5 5v14M19 5l-10 7 10 7z',next:'M19 5v14M5 5l10 7L5 19z',
  in:'M15 4H8v16h7m-4-8h9',out:'M9 4h7v16H9m4-8H4',photo:'M3 5h18v14H3zM3 16l5-5 4 4 3-3 6 6M16 8h.01',
  text:'M5 7V4h14v3M12 4v16m-4 0h8',caption:'M3 5h18v14H3zM10 10H7v4h3m7-4h-3v4h3',
  split:'M12 2v20M8 6H3v12h5M16 6h5v12h-5',music:'M8 18V6l12-3v12M8 18a3 3 0 1 1-3-3h3m12 0a3 3 0 1 1-3-3h3',
  fade:'M4 6h16v12H4zM9 6l6 12M13 6l6 12',hide:'M3 3l18 18M8 5a11 11 0 0 1 13 7l-3 4m-4 2A11 11 0 0 1 3 12l3-4',
  sound:'M3 9h4l5-4v14l-5-4H3zM16 9a4 4 0 0 1 0 6M19 5a9 9 0 0 1 0 14',
  mute:'M3 9h4l5-4v14l-5-4H3zM16 9l6 6M22 9l-6 6',lock:'M5 10h14v10H5zM8 10V7a4 4 0 0 1 8 0v3',
  unlock:'M5 10h14v10H5zM8 10V7a4 4 0 0 1 8 0',loop:'M4 11V8a3 3 0 0 1 3-3h12m-3-3 3 3-3 3m4 5v3a3 3 0 0 1-3 3H5m3 3-3-3 3-3',
  controls:'M4 7h4m4 0h8M4 17h9m4 0h3M8 4h4v6H8zM13 14h4v6h-4z',
  export:'M12 15V3M7 8l5-5 5 5M4 13v7h16v-7',fetch:'M12 3v12M7 10l5 5 5-5M4 13v7h16v-7',close:'M6 6l12 12M18 6 6 18',minus:'M5 12h14',
  search:'M17 17l4 4M4 10.5a6.5 6.5 0 1 0 13 0 6.5 6.5 0 1 0-13 0',
  library:'M3 4h18v16H3zM10 4v16M6 8h1m-1 4h1',
  link:'M8 13a4 4 0 0 1 0-6l3-3a4 4 0 1 1 6 6l-1 1M16 11a4 4 0 0 1 0 6l-3 3a4 4 0 0 1-6-6l1-1',
  source:'M10 7h10v13H4V7h2M9 10l3-3-3-3M4 7h8',
  snap:'M5 4v10a7 7 0 0 0 14 0V4h-5v10a2 2 0 0 1-4 0V4zM5 8h5m4 0h5',
  reveal:'M5 15l7-7 7 7',chev:'M6 9l6 6 6-6',diamond:'M12 3l9 9-9 9-9-9zM12 9v6M9 12h6',
  speed:'M4 17a9 9 0 1 1 16 0M12 14l5-6M10 15h4',large:'M4 9V4h5m6 0h5v5M4 15v5h5m6 0h5v-5',
  guide:'M3 8h18M3 16h18M8 3v18M16 3v18',trim:'M7 4H4v16h3m10-16h3v16h-3M8 12h8',
  pointer:'M6 4l13 8-6 1-3 6z',start:'M5 4v16M9 12l10-7v14z',
  list:'M4 6h2m4 0h10M4 12h2m4 0h10M4 18h2m4 0h10',check:'M4 12.5l5 5L20 6.5',alert:'M12 4v10M12 18.5v1',cuts:'M3 6h18v12H3zM9 3v18M15 3v18',clock:'M3 12a9 9 0 1 0 18 0 9 9 0 1 0-18 0M12 7v6l4 2',
 };
 const names={audio:'Sound',image:'Still',video:'Video',title:'Title',caption:'Caption',solid:'Background'};
 const keyFor=c=>({image:'photo',title:'text',solid:'scene'}[c.kind]||c.kind);
 const visual=c=>M.visKinds.includes(c?.kind),sourceKind=c=>['audio','image','video'].includes(c?.kind);
 const pathName=p=>String(p||'').split(/[\\/]/).pop();
 const unique=()=>M.uid();
 const schema='logiccut.edits/1';
 const call=(action,args={})=>{if(!native)throw Error('Open the desktop app to use local media.');return native('studio_movie',{action,args});};
 const icon=name=>roomTools.icon(icons[name]||name);
 const btn=(hint,art,fn,label='',cls='')=>roomTools.action(label,hint,art?icons[art]||art:null,fn,cls);
 const el=(tag,cls='',txt)=>node(tag,cls,txt);
 const attr=(elem,name,value)=>{elem.setAttribute(name,String(value));return elem;};
 const toggle=(b,x)=>attr(b,'aria-pressed',!!x);
 const identify=(elem,id)=>{elem.id='movie'+id;return elem;};
 const field=(label,control,note)=>roomTools.field(label,control,note);
 const select=(label,choices,value,fn)=>roomTools.select(label,choices,value,fn);
 const check=(label,yes,fn,note)=>field(label,roomTools.flag(yes,fn),note);
 const group=name=>roomTools.section(name);
 const val=(v,min,max,fn,step=1)=>roomTools.number(v,min,max,fn,step);
 const safe=(fn)=>guarded(fn);
 const empty=()=>({id:unique(),seq:M.sequence(),first:null,last:null,zoom:0});
 const page=(movie,id=unique())=>({...empty(),id,seq:M.sequence(movie)});
 const libraryFilters=[['all','Everything'],['used','In this edit'],['offline','Offline'],['video','Video'],['audio','Sound'],['image','Stills']];
 const label=msg=>M.clean(msg,200);
 const shorten=(v,n=2)=>Number(Number(v||0).toFixed(n));
 const size=bytes=>bytes>=1e9?shorten(bytes/1e9)+' GB':bytes>=1e6?shorten(bytes/1e6,1)+' MB':shorten(bytes/1000,1)+' KB';
 const fileSource=path=>window.__TAURI__.core.convertFileSrc(path);
 let doc=empty(),seq=doc.seq,all=[doc],mode=false,installed=false,loading=null,epoch=0,pending=0,loadingProgress=0;
 let root,viewer,plane,canvas,browser,binList,binSearch,binMode='all',binOpen=true,binOver=false,cramped=false,toldFrame='',assets=new Map(),rows=[],ordered=[],rail,ruler,clips,playhead,transport,menuBox;
 let timelineHeight=264,scale=1,frameRequest=0,scheduled=null,helpText,binFilter,barStatus,timelineResize,playState,sourceToggle,barMenu;
 let snap=true,loop=false,guide=false,blade=false,audible=true,rangeHover=null,focusKey='',selection=new Set(),clipboard=null,drag=null;
 let preview=null,heading,layerDrag=null,monitorError='',panelContext='',lastError='',linked=false;
 let clickAsset=null,footnote,footSettings,footTake,filmstrip=true,unreadable=null,noticeTimer=0;
 let playing=false,wallTime=0,wallFrame=0,ratePlay=1,raf=0;
 let jobs=new Map(),profileCache,profileRead=null,allFormats=false;
 let dropQueue=Promise.resolve(),lastRevision='',zooming=false,filterList='',binScroll=0,workingHeight=false;
 const controls={},pool=new Map(),extras=M.mediaCache(),activeChecks=new Set();
 const body=()=>el('div','movie-sheet control-sections');
 const getClip=id=>M.get(seq.data.clips,id),getTrack=id=>M.get(seq.data.tracks,id);
 const media=c=>assets.get(c?.asset);
 const active=()=>installed&&!panels.mode&&mode&&state.room==='edit';
 const primary=()=>seq.clip||seq.data.clips.find(c=>c.at<=seq.at&&M.end(c)>seq.at);
 const title=c=>label(c?.text||c?.name||media(c)?.name||names[c?.kind]||'Clip');
 // A short window cuts the end of a title, so the program is named first.
 const name=()=>!mode?'':inProgram()?seq.data.title.replace(/^(.*) · Program( \d+)?$/,'Program · $1$2'):seq.data.title;
 const clock=f=>M.timecode(f,seq.fps);
 const sec=f=>M.toSeconds(f,seq.fps);
 const position=value=>M.frames(value,seq.fps);
 const duration=()=>seq.duration;
 const hasRange=()=>doc.first!=null&&doc.last!=null&&doc.first<doc.last&&doc.first>=0&&doc.last<=duration();
 const commandMode=()=>active()&&$('modalBackdrop').hidden&&$('askMenu').hidden&&$('contextPop').hidden;
 const sequenceName=base=>{let name=base;for(let i=2;all.some(d=>d.seq.data.title===name);i++)name=base+' '+i;return name;};
 function info(text){if(helpText){helpText.textContent=text;helpText.hidden=!text;}}
 function signal(value){
  const msg=typeof value==='string'?value:value?.message||String(value);
  if(active()&&helpText&&msg.length<55&&!panelContext&&!preview){
   clearTimeout(noticeTimer);info(msg);
   noticeTimer=setTimeout(()=>{if(helpText.textContent===msg)info('');},1800);
  }else toast(msg);
 }
 // A message with one next step. It stays long enough to reach the button.
 function offer(msg,cta,fn){
  const b=btn(cta,null,()=>{$('toast').hidden=true;return fn();},cta);
  toast(msg);$('toast').append(b);
  clearTimeout(toastTimer);toastTimer=setTimeout(()=>$('toast').hidden=true,9000);
  return b;
 }
 function row(...nodes){const div=el('div','movie-row');div.append(...nodes);return div;}
 // What the right column shows, so it can be made again when somebody else changes it. `into` takes the new one.
 let sheet=null,into=null,exporting=null;
 function panel(key,name,contents,done){
  if(into)return into(contents);
  menuClose();sheet=exporting=null;
  panels.utility('movie-'+key,name,contents,{},()=>{panelContext='';done?.();});panelContext=key;
 }
 function closeTool(){if(panelContext)panels.hide(false);}
 function togglePanel(key,fn){if(panelContext!==key)fn();else closeTool();}
 // One field, at the button or the mark it belongs to. The right column keeps what it shows.
 function question(from,name,contents,changed=false){
  menuClose();const movie=doc.id;
  roomTools.question(from.checkVisibility()?from:playhead,name,contents,{changed,again:()=>{
   // Its answer goes into the movie that is open, so it only comes back over its own.
   if(doc.id===movie&&state.room!=='edit')showRoom('edit');
   if(doc.id!==movie||!active())return toast('“'+name+'” belongs to a movie that is not open now.');
   question(from,name,contents,true);
  }});
  if(!changed)contents.querySelector('input').select();
 }
 function answered(){roomTools.close();rail.focus({preventScroll:true});}
 function input(label,value,onchange,type='text',limit=120){
  const n=el('input');n.type=type;n.value=value;n.maxLength=limit;attr(n,'aria-label',label);
  n.onchange=safe(()=>onchange(n.value));n.onkeydown=e=>{if(e.key==='Enter'){n.blur();e.preventDefault();}};
  return n;
 }
 function slider(label,value,min,max,step,fn,unit='',format=x=>shorten(x,2)){
  const r=el('label','movie-slider'),i=el('input'),o=el('output');
  i.type='range';i.min=min;i.max=max;i.step=step;i.value=value;
  attr(i,'aria-label',label);
  const show=()=>{o.textContent=format(i.valueAsNumber)+unit;attr(i,'aria-valuetext',o.textContent);};
  i.oninput=safe(()=>{show();fn(i.valueAsNumber);});show();
  i.ondblclick=safe(()=>{i.value=M.clamp(0,min,max);show();fn(i.valueAsNumber);});
  r.append(el('span','',label),i,o);return r;
 }
 function tabGroup(labels,current,onChange){
  const group=el('div','movie-segments');
  for(const [key,name] of labels)group.append(toggle(btn(name,null,()=>onChange(key),name),current===key));
  return group;
 }
 function blank(message,cta,fn){
  const div=el('div','movie-empty');div.append(el('p','muted',message));if(cta)div.append(btn(cta,'new',fn,cta));return div;
 }
 function ask(c=seq.clip,draft=''){
  menuClose();roomTools.ask({kind:'movie',id:c?.id||doc.id,name:c?title(c):seq.data.title},draft);
 }
 let animationHost=null;
 function animationBridge(fn){animationHost=typeof fn==='function'?fn:null;}
 // Tool panels use the edit through these few calls and nothing else.
 let toolHost=null,menuKey=-1e9;
 // The locked program has no camera clips. What a tool found is shown on the layers of the same take.
 const toolPage=()=>inProgram()&&M.isoMatch(all,captureInfo().id)||doc;
 // The tools see a file that cannot be read now as it was. What was found in it stays true, and Rust says why
 // nothing new can start. Of a file that changed, nothing older is true any more.
 function toolFile(a){
  if(!a||!a.offline&&!a.earlier)return a;
  const now=String(a.modified),times=a.earlier?.at===now?[now,...a.earlier.times]:[];
  // The take proved that only the time of this file is new. A job that was cut short still needs the time it began with.
  const same=j=>j.subject!==a.id||j.source?.size!==a.size||String(j.source.modified)===now||!j.resumable&&times.includes(String(j.source.modified));
  return {...a,offline:false,...(a.changed?{size:0}:{}),get modified(){return times.length&&toolDesk.jobs().every(same)?null:a.modified;}};
 }
 // Captions of a clip whose words are not here stay when the others are made again. New ones end where those begin.
 function keepCaptions(d,before){
  const old=new Set(before.map(c=>c.id)),left=new Set(d.clips.map(c=>c.id)),gone=before.filter(c=>c.kind==='caption'&&!left.has(c.id));
  if(!gone.length)return;
  const heard=c=>{
   const a=toolFile(media(c));
   return toolDesk.jobs().some(j=>j.tool==='words'&&(j.status==='done'||j.unreadable&&/no sound/.test(j.error||''))&&j.subject===a.id&&(j.asked?.track||0)===(c.audioTrack||0)&&
    j.source?.size===a.size&&(!a.modified||String(j.source.modified)===String(a.modified)));
  };
  const speech=captionDesk.model.heard(d,c=>toolFile(media(c))).filter(c=>c.speed!==0&&!c.reverse),here=speech.filter(heard),other=speech.filter(c=>!here.includes(c));
  const over=(c,list)=>list.some(s=>c.at<M.end(s)&&M.end(c)>s.at),fresh=d.clips.filter(c=>c.kind==='caption'&&!old.has(c.id));
  const stay=gone.filter(c=>over(c,other)&&!(over(c,here)&&over(c,fresh)));
  for(const c of d.clips)if(c.kind==='caption'&&!old.has(c.id))c.n=Math.min(c.n,...stay.filter(s=>s.at>=c.at).map(s=>s.at-c.at));
  d.clips=[...d.clips.filter(c=>c.n>0),...stay];
 }
 function toolBridge(fn){
  let words=false;
  toolHost=fn({data:()=>seq.data,now:()=>seq.at,playing:()=>playing,play:()=>play(),body,row,el,btn,attr,field,size,panel,showAt,choice:(name,list,v,f)=>attr(select(name,list,v,f),'aria-label',name),
   edit:(name,fn,...rest)=>edit(name,d=>{const before=[...d.clips],made=fn(d);keepCaptions(d,before);return made;},...rest),
   icon,select:id=>{if(!active())activate();const page=toolPage();if(page!==doc&&page.seq.data.clips.some(c=>c.id===id))pageSwitch(page);unlocked();return selectClip(id);},
   clip:getClip,media:c=>toolFile(media(c)),asset:id=>toolFile(assets.get(id)),movie:()=>epoch+doc.id,fps:()=>seq.fps,
   pictures:async(id,positions)=>(await call('strip',{entry:{...entry(assets.get(id)),positions}})).samples,
   reach:fits=>{
    for(const p of new Set([toolPage(),doc,...all]))if(M.isoMeta(p.seq.data)?.role!=='program'){
     const known=new Map(p.seq.data.assets.map(a=>[a.id,a])),c=p.seq.data.clips.find(c=>fits(c,toolFile(known.get(c.asset))));
     if(c){if(!active())activate();if(p!==doc)pageSwitch(p);return c;}
    }
   },
   selected:()=>seq.clip,under:()=>seq.data.clips.filter(c=>c.at<=seq.at&&M.end(c)>seq.at),clips:()=>toolPage().seq.data.clips,revision:()=>seq.revision,mine:()=>seq.mine,undo,
   focusClip:id=>{(clips?.querySelector('[data-item="'+id+'"]')||rail)?.focus({preventScroll:true});},redraw:()=>drawTracks(),
   dock:bar=>{root.querySelector('.tool-bar')?.remove();root.classList.toggle('with-bar',!!bar);if(bar)root.insertBefore(bar,rail);if(active()){layout();showPicture();}},
   // The captions panel has steps of its own, so it handles its keys itself.
   beside:(side,done)=>{
    if(side){unlocked();menuClose();words=true;panels.utility('movie-captions','Captions',side,{ownKeys:true},()=>{words=false;done();});}
    else if(words)panels.hide(false);
   },
   listen:(from,stop,back)=>{showAt(from,true);audition={lo:1/0,hi:1/0,stop,back};play();},frames:position,watch:watchFile,source:fileSource,
   unedited:made=>made.movie===doc.id&&made.edit===editStamp(),exportOf:id=>jobs.get(id),exports:()=>[...jobs.values()].reverse(),readExports:readQueue,
   queue:queuePanel,exportMovie,close:closeTool,queueChanged:()=>{if(panelContext==='queue')drawQueue();}});
 }
 function leaveAnimation(){
  if(typeof animationDesk!=='undefined'&&animationDesk.active?.())animationDesk.leave();
 }
 // Several people in one project. together.js keeps the connection and shows who does what. It reaches the
 // movies through these calls and nothing else.
 let team=null,behind=false,late=false,pressed=null,rested=0;
 function shareBridge(fn){
  team=fn({el,btn,row,field,signal,offer,remember,refresh,active,open:activate,pages:()=>all,page:()=>doc,data:()=>seq.data,find:nestedPage,
   root:()=>root,rail:()=>rail,plane:()=>plane,content:()=>clips,x:frameToX,frame:xToFrame,pad:leftPad,picture:c=>M.geometry(seq.data,c,Math.min(seq.at,Math.max(0,duration()-1))),
   named:(id,page=doc)=>{const c=M.get(page.seq.data.clips,id);return c?label(c.text||c.name||M.get(page.seq.data.assets,c.asset)?.name||names[c.kind]||'Clip'):M.get(page.seq.data.tracks,id)?.name||'';},
   // What the others may see of this person: where they are, and what they hold.
   at:()=>({movie:doc.id,head:seq.at,play:playing?ratePlay:0,pick:[...selection].slice(0,40),typing:inlineDraft?.key,
    hold:drag?.active&&drag.type!=='nest'&&seq.busy?(({id,at,n,track})=>({id,at,n,track}))(getClip(drag.c.id)||drag.c):undefined}),
   idle(){checkGestures();finishTitle();M.require(!pending&&!loading,'Finish the current import first.');},
   show(page,frame){if(!active())activate();if(page!==doc)pageSwitch(page);showAt(frame,true);},
   dropText:()=>inlineDraft?.finish(true),
   add(id,data,link){const p=page(data,id);p.seq.share(link);all.push(p);projectDesk.touch();follow();return p;},
   settleNests,received,filesMoved,inspect:paths=>inspect(paths,true,true),busy:()=>!!loading||pending>0,put:movies=>restore({format:schema,current:movies[0]?.id,movie:true,items:movies}),
   apart(p){const at=nestedRevision(p);p.seq.unshare();p.initial=p.seq.revision;p.saved=at;}});
 }
 // Every PC must agree on which version of a movie sits inside another one.
 function settleNests(){
  const now=new Map(all.map(p=>[p.id,nestedRevision(p)])),done=new Set();
  const settle=p=>{
   if(done.has(p))return;done.add(p);
   const own=(p.seq.data.nests||[]).filter(n=>nestedPage(n.source));
   for(const n of own)settle(nestedPage(n.source));
   const fresh=new Map(own.filter(n=>n.version===now.get(n.source)).map(n=>[n.source,liveEdit.stamp(nestedPage(n.source).seq.data)]));
   if(fresh.size)p.seq.unrecorded(d=>{if(d.nests)d.nests=d.nests.map(n=>fresh.has(n.source)&&n.version===now.get(n.source)?{...n,version:fresh.get(n.source)}:n);});
  };
  all.forEach(settle);
 }
 // Somebody else changed a movie, or the server put a change of mine another way. What this person is doing goes on.
 function received(p,next,ops=[]){
  const shifts=ops.filter(o=>o.o==='shift'),move=at=>shifts.reduce((at,s)=>liveEdit.slide(at,s),at),was=p.seq.at;
  p.seq.receive(next,shifts.length?move:null);
  for(const k of ['first','last'])if(p[k]!=null)p[k]=move(p[k]);
  projectDesk.touch();
  if(p!==doc){if(seq.data.nests?.some(n=>n.source===p.id))follow();return;}
  if(playing)wallFrame+=p.seq.at-was;
  if(audition&&shifts.length)for(const k of ['lo','hi','stop','back'])if(Number.isFinite(audition[k]))audition[k]=move(audition[k]);
  if(inlineDraft&&!getClip(inlineDraft.key))inlineDraft.finish(true);
  if(layerDrag){
   if(!getClip(layerDrag.id)||layerDrag.started&&!seq.busy)finishPicture(false);
   else layerDrag.c=getClip(layerDrag.id);
  }
  if(drag?.c){
   const c=drag.type==='nest'?next.nests?.find(n=>n.id===drag.c.id):M.get(next.clips,drag.c.id);
   if(!c||drag.active&&!seq.busy)timeEnd(false);
   else{drag.c=c;if(drag.type!=='nest')drag.snaps=snapsFor(c,next);}
  }
  follow();
 }
 // Files travel in the background. Only the words change, so nobody loses a click or their place in a list.
 function filesMoved(){
  if(!active())return;
  if(binList&&!angleMode)for(const item of binList.querySelectorAll('.movie-asset')){
   const a=assets.get(item.dataset.asset),facts=item.querySelector('.movie-asset-info small');
   if(a&&facts)assetFacts(a,facts);
  }
  for(const [id,layer] of pool)if(layer.offline){
   const a=media(getClip(id)),text=layer.box.querySelector('span');
   if(a?.offline){layer.issue=missingNote(a);if(text&&text.textContent!==a.name+' · '+missingWord(a))text.textContent=a.name+' · '+missingWord(a);}
  }
  if(sheet?.asset&&JSON.stringify(abroad(assets.get(sheet.asset)))!==sheet.said)renew();
  exporting?.tell();
 }
 // Many changes can come at once. The page is drawn once for all of them, and never between a press and its click.
 function follow(){
  if(behind)return;behind=true;
  // A big movie takes a while to draw. At least two thirds of the time stays free for this person.
  const draw=()=>requestAnimationFrame(()=>{
   const began=performance.now();behind=false;
   if(!installed)return;
   if(pressed&&root.contains(pressed)&&!drag&&!layerDrag){late=true;return;}
   late=false;reindex();
   if(!active())return;
   const d=drag;
   if(d?.active){d.active=false;refresh();d.active=true;}else refresh();
   if(d?.item){
    d.item=clips.querySelector(d.type==='nest'?'[data-nest="'+d.c.id+'"]':'[data-item="'+d.c.id+'"]')||d.item;
    if(d.active){d.item.classList.add('being-dragged');if(d.last)timeMove(d.last);}
   }
   renew();rested=performance.now()+(performance.now()-began)*2;
  }),wait=rested-performance.now();
  if(wait>20)setTimeout(draw,wait);else draw();
 }
 // The right column follows too, except for a field somebody is typing in or a slider they hold.
 function renew(){
  const old=$('utility').querySelector('.movie-sheet'),on=document.activeElement;
  exporting?.tell();
  if(!sheet||sheet.key!==panelContext||!old||!seq.shared)return;
  const inside=old.contains(on);
  if(pressed&&old.contains(pressed)||inside&&on.matches('textarea,select,input:not([type=range],[type=checkbox])')){late=true;return;}
  const name=inside&&on.getAttribute('aria-label'),box=$('panelContent'),top=box.scrollTop;
  into=next=>old.replaceWith(next);
  try{sheet.draw();}finally{into=null;}
  box.scrollTop=top;
  if(name)[...box.querySelectorAll('[aria-label]')].find(n=>n.getAttribute('aria-label')===name)?.focus({preventScroll:true});
 }
 // Animate covers the Edit room and puts the movie aside. Edit brings it back.
 let aside=false;
 function suspend(){
  aside=aside||mode;mode=false;pause();releasePreview();clearPool();closeTool();menuClose();
  if(installed){root.hidden=true;document.documentElement.classList.remove('movie-mode');}
 }
 function animate(c=null){
  M.require(animationHost,'Open the animation workspace from the Edit menu.');
  pause();closeTool();menuClose();
  const linked=c?.animation&&M.safe(c.animation);
  const at=c&&!linked?c.at:seq.at;
  return animationHost({id:linked?c.animation:null,edit:doc.id,clip:linked?c.id:null,at:sec(at)});
 }
 function clipDouble(id){
  const c=getClip(id);
  if(!c)return;
  if(getTrack(c.track)?.nest)return nestOptions(getTrack(c.track).nest);
  if(animationHost&&c.animation)return animate(c);
  properties(id);
 }
 async function importAnimation(opts){
  M.require(opts&&M.safe(opts.id)&&typeof opts.path==='string'&&opts.path,'Choose a completed animation render.');
  M.require(!seq.busy&&!pending,'Finish the open timeline edit first.');
  if(opts.edit&&opts.edit!==doc.id){
   const target=nestedPage(opts.edit);
   M.require(target,'Return to the production that contains this animation.');
   pageSwitch(target,true);
  }else if(!active())activate();
  const project=doc.id,at=opts.at==null?seq.at:position(opts.at);
  return queueDrop(async()=>{
   if(loading)await loading;
   M.require(doc.id===project,'Return to the original edit before placing this animation.');
   const serial=epoch,rev=seq.mine;
   pending++;info('Opening animation…');
   try{
    const [asset]=await inspect([opts.path]);
    M.require(asset&&!asset.error,asset?.error||'Open a readable animation render.');
    M.require(serial===epoch&&project===doc.id&&rev===seq.mine,'The movie changed. Review it before adding the animation.');
    const id=edit(opts.clip?'Update animation':'Add animation',d=>M.placeAnimation(d,asset,{...opts,at}));
    const c=getClip(id);
    selectClip(id);showAt(c.at,true);fitTimeline();
    return {edit:doc.id,clip:id,id:opts.id};
   }finally{pending--;info('');schedule();}
  });
 }
 function activate(){
  leaveAnimation();mode=true;linked=true;
  if(state.room!=='edit')showRoom('edit');else room();
 }
 function snapshot(){
  return {format:schema,current:doc.id,movie:mode||aside,bin:binOpen,angles:angleMode,guide,snap,filmstrip,height:timelineHeight,
   ...(unreadable?{preserved:unreadable}:{}),...(team?.save()||{}),
   items:all.map(d=>({id:d.id,version:nestedRevision(d),position:d.seq.at,selected:d.seq.selected,first:d.first,last:d.last,zoom:d.zoom,
                      data:d.seq.serialize()}))};
 }
 function serialize(){
  if(unreadable&&!linked)return unreadable;
  if(!installed||(!mode&&all.length===1&&!seq.data.assets.length&&!seq.data.clips.length&&!linked))return null;
  return snapshot();
 }
 function reset(){
  team?.reset();toolHost?.reset();sheet=null;jobs=new Map([...jobs].filter(([,j])=>['queued','running'].includes(j.status)));
  epoch++;pause();releasePreview();clearPool();closeTool();menuClose();selection.clear();
  stills.clear();clearTimeout(stillTimer);tiles.clear();stripRequests.clear();clearTimeout(stripTimer);clearTimeout(fetchDelay);fetchDelay=0;
  extras.clear();assets.clear();known=new Set();binMode='all';filterList='';clipboard=null;linked=false;mode=aside=false;lastError='';unreadable=null;
  filmstrip=true;filterList='';clickAsset=null;angleMode=false;angleKey='';
  if(binSearch)binSearch.value='';
 }
 function remember(){
  linked=true;team?.pages();projectDesk.touch();studioHeader.title();
 }
 async function restore(data){
  if(!installed||panels.mode)return;
  finishTitle();reset();
  all=[empty()];doc=all[0];seq=doc.seq;
  if(data){
   try{
    const items=data.format===schema?data.items:[{data}];
    M.require(Array.isArray(items)&&items.length>0&&items.length<=64,'Open a production with up to 64 movie edits.');
    const imported=items.map(d=>{
     const item=page(d.data,M.safe(d.id)?d.id:unique());
     item.initial=item.seq.revision;item.saved=M.safe(d.version)?d.version:null;
     item.seq.selected=d.selected;item.seq.at=Number.isFinite(d.position)?d.position:0;
     item.first=d.first;item.last=d.last;item.zoom=d.zoom||0;return item;
    });
    M.require(new Set(imported.map(p=>p.id)).size===imported.length,'Every movie needs a unique reference.');
    const graph=imported.map(p=>({id:p.id,data:p.seq.data}));
    for(const page of graph)for(const n of page.data.nests||[])if(graph.some(p=>p.id===n.source))M.assertNest(graph,page.id,n.source);
    all=imported;doc=all.find(d=>d.id===data.current)||all[0];seq=doc.seq;
    mode=data.movie!==false;linked=true;angleMode=!!seq.data.angles&&data.angles!==false;guide=!!data.guide;snap=data.snap!==false;binOpen=data.bin!==false;
    unreadable=data.preserved||null;filmstrip=data.filmstrip!==false;
    timelineHeight=M.clamp(Number(data.height)||264,145,800);
    team?.restore(data.live);
    await relinkSaved(doc);
   }catch(e){
    if(!linked)unreadable=data;
    lastError='This movie needs attention. The original decisions are preserved. Open an earlier version. '+(e.message||e);signal(lastError);
   }
  }
  reindex();room();
 }
 // Hold asynchronous file decisions on the production that started them.
 // Explicit checkpoint and close drain pending document changes. Background
 // playback, thumbnails and parameter-only analysis never prevent a save.
 let choosing=0,submitting=0,savingCopy=0,inlineDraft=null;
 function finishTitle(){
  if(inlineDraft)inlineDraft.finish();
 }
 function checkGestures(){
  if(seq.busy||layerDrag||drag)throw Error('Finish positioning the clip before saving or switching projects.');
  if(choosing)throw Error('Finish choosing media first.');
  if(typeof timeline!=='undefined')timeline.drain?.();
 }
 async function drain(){
  checkGestures();finishTitle();
  const input=document.activeElement;
  if(input?.closest?.('.movie-sheet')&&input.onchange&&input.matches('input,textarea,select'))input.blur();
  const queue=dropQueue;
  await queue;
  if(loading)await loading;
  checkGestures();finishTitle();
  if(queue!==dropQueue||pending||loading)throw Error('A new edit is still opening. Wait for it before continuing.');
 }
 async function beforeClose(){
  await drain();
  if(submitting||savingCopy)throw Error('Finish saving the movie before closing Studio.');
  releasePreview();
  if(native){
   const queue=await call('watch');
   if(queue.jobs?.some(item=>['queued','running'].includes(item.status)))
    throw Object.assign(Error('An export is running. Finish or cancel it in Edit before closing Studio.'),{exporting:true});
  }
 }
 function validPath(a){return a&&!a.offline&&typeof a.path==='string'&&!!a.path;}
 function entry(a){return {id:a.id,path:a.path,grant:a.grant||null};}
 const takeId=path=>/[\\/]recordings[\\/](?:isolated[\\/])?([0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12})(?:[\\/]feed-\d\d)?\.\w+$/i.exec(path)?.[1].toLowerCase();
 // The saved layout of a take knows its own files, even when a copy has the
 // same size and time. Ask once for each open edit, and again after a problem
 // or when a file is no longer the one that was checked.
 async function takeFiles(item,list){
  const ids=new Set(),kept=new Map();
  kept.unsure=new Set();kept.ids=ids;
  for(const a of list){const id=takeId(a.path);if(id)ids.add(id);}
  if(item.kept&&[...ids].every(id=>item.kept.ids.has(id)))return item.kept;
  if(!ids.size||typeof isolatedDesk==='undefined')return kept;
  const order=[...ids],answers=await Promise.all(order.map(isolatedDesk.check));
  answers.forEach((rows,i)=>{
   if(rows==='unchecked')return kept.unsure.add(order[i]);
   for(const file of rows||[])kept.set(fileTag(file.path.replace(/^\\\\\?\\/,'')),file.state);
  });
  if(kept.size&&!kept.unsure.size&&[...kept.values()].every(state=>state==='same'))item.kept=kept;
  return kept;
 }
 // Files this production has already opened. They stay in view while they are checked again.
 let known=new Set();
 async function relinkSaved(item){
  if(!native)return;
  const version=nestedRevision(item),seen=known,files=new Map(),key=a=>a.path+'|'+(a.grant||'');
  // A production never receives the previous movie's permission just by
  // presenting the same filename. Scope is re-checked before any preview.
  // Undo can bring a file back, so the files of every step are checked.
  item.seq.unrecorded(d=>{d.assets=d.assets.map(a=>{
   if(!a.path)return a;
   if(!files.has(key(a)))files.set(key(a),a);
   return seen.has(fileTag(a.path))?a:{...a,offline:true};
  });});
  const old=[...files.values()].slice(0,4096);
  if(!old.length){item.initial=item.seq.revision;item.saved=version;return;}
  const current=item.seq.revision,out=await call('link',{entries:old.map((a,i)=>({...entry(a),id:String(i)}))});
  const lookup=new Map(out.entries.map(e=>[key(old[e.id]),e]));
  if(old.some(a=>{const r=lookup.get(key(a));return !r||r.error||a.changed||a.size!==r.size||String(a.modified)!==String(r.modified);}))item.kept=null;
  const kept=await takeFiles(item,old);
  const stable=item.seq.revision===current;
  item.seq.unrecorded(d=>{d.assets=d.assets.map(a=>{
   const record=a.path&&lookup.get(key(a));
   if(!record)return a;
   if(record.error){seen.delete(fileTag(a.path));const {held:_,...rest}=a;return {...rest,offline:true};}
   seen.add(fileTag(record.path));
   // A take kept a sample of each file, which outranks a rounded file time.
   const state=kept.get(fileTag(record.path)),same=state==='same';
   // This file cannot be read now, so nothing can be said about it yet.
   const held=state==='busy'||state==='unread',unchecked=!state&&!!kept.unsure?.has(takeId(record.path));
   const changed=!same&&!held&&(state==='changed'&&!a.replaced||(a.size&&a.size!==record.size)||(a.modified&&String(a.modified)!==String(record.modified)));
   const name=!changed&&a.name===pathName(a.path)?M.takeName(a.name,record.captured??record.modified):a.name;
   const row={...a,name,path:record.path,grant:record.grant||a.grant,offline:held||!!changed,changed:!!changed};
   if(held)row.held=state==='unread'?'unread':true;else delete row.held;
   if(unchecked)row.unchecked=true;else delete row.unchecked;
   if(same){
    // What was found in it before belongs to the same recording.
    const at=String(record.modified),was=String(a.modified||'');
    if(was&&was!==at&&!a.replaced&&!a.unchecked)row.earlier={at,times:[...(a.earlier?.at===was?a.earlier.times:[]),was].slice(-8)};
    Object.assign(row,{size:record.size,modified:record.modified});delete row.replaced;
   }
   return row;
  });});
  if(stable){item.initial=item.seq.revision;item.saved=version;}
 }
 // Why a file that is still in its place cannot be used right now.
 const heldNote=a=>a.held==='unread'?'Windows could not read this file. Check that it opens elsewhere, then try again.':'This file is in use by another program. Close it there, then try again.';
 const heldWord=a=>a.held==='unread'?'Not readable':'In use';
 // Somebody else added it. This PC does not have it, or does not know where.
 const awayNote='This file is not on this PC. Choose your copy of it in Media.';
 // Where a file of a shared project is now, when it is not simply here: a small copy, on its way, or on somebody's PC.
 const abroad=a=>a&&!a.held?team?.file(a)||null:null;
 const missingWord=a=>a.held?heldWord(a):abroad(a)?.word||(a.away?'Not on this PC':'Offline');
 const missingNote=a=>a.held?heldNote(a):abroad(a)?.note||(a.away?awayNote:'Choose the missing original in Media.');
 const offlineAdvice=(list,text)=>{const a=list.find(a=>a?.offline);return a?.held||a?.away||abroad(a)?missingNote(a):text;};
 // A file another program was using may be free again.
 function recheck(){
  if(loading)return;
  const serial=epoch,target=doc;
  target.kept=null;
  const task=relinkSaved(target).then(()=>{
   if(epoch!==serial)return;
   reindex();refresh();
   const left=target.seq.data.assets,held=left.find(a=>a.held);
   if(held)toast(held.held==='unread'?heldNote(held):'Another program is still using this file. Close it, then try again.');
   else if(left.some(a=>a.unchecked))toast('Still not compared. The take is in use or damaged.');
  }).catch(signal).finally(()=>{if(loading===task)loading=null;});
  loading=task;
 }
 function pageSwitch(next,restoreLinks=true){
  finishTitle();
  M.require(!seq.busy&&!pending,'Finish the current import or drag first.');
  pause();releasePreview();clearPool();closeTool();menuClose();
  epoch++;doc=next;seq=doc.seq;selection.clear();angleMode=!!seq.data.angles;angleKey='';if(angleMode)binOpen=true;
  if(seq.selected)selection.add(seq.selected);
  if(binSearch)binSearch.value='';
  filterList='';binMode='all';mode=true;lastRevision='';
  if($('toast').textContent===lockedNote())$('toast').hidden=true;
  if(restoreLinks&&native){
   const serial=epoch;
   const task=relinkSaved(doc).then(()=>{if(epoch===serial){reindex();refresh();}}).catch(signal).finally(()=>{if(loading===task)loading=null;});
   loading=task;
  }
  activate();remember();fitTimeline();
 }
 function addPage(movie){
  checkGestures();finishTitle();
  M.require(!pending,'Finish opening media before creating another edit.');
  M.require(all.length<64,'Use a new production for more edits.');
  const next=page(movie);
  if(all.length===1&&!all[0].seq.data.clips.length&&!all[0].seq.data.assets.length&&!linked)all=[next];else all.push(next);
  pageSwitch(next,false);
  return next;
 }
 // A sequence appears as one timeline row, while picture and sound retain
 // their own source IDs. Refresh replaces only this placement, never the child.
 const nestedPage=id=>all.find(p=>p.id===id);
 const nestedGroup=id=>seq.data.nests?.find(n=>n.id===id);
 const nestedRevision=p=>p.seq.shared?liveEdit.stamp(p.seq.data):p.seq.revision===p.initial&&p.saved?p.saved:p.seq.revision;
 const nestedPages=()=>all.map(p=>({id:p.id,data:p.seq.data,version:nestedRevision(p)}));
 function nestedSource(n){
  const page=nestedPage(n.source);
  if(!page)throw Error('Open the original production to edit this movie. The current snapshot is still available.');
  const at=M.clamp(seq.at-n.at,0,n.n-1)+n.src;
  pageSwitch(page);showAt(Math.min(page.seq.duration,at),true);
 }
 function nestFromHere(){
  M.require(duration(),'Add picture or sound to this timeline first.');
  const d=seq.data,parent=M.fresh(sequenceName(d.title+' · Master'),d.width,d.height,d.rate);
  M.attach(parent,nestedPages(),unique(),doc.id);
  closeTool();addPage(parent);
 }
 async function attachNest(source,opts){
  // Inactive pages are only authorized on demand. Never trust a file reference
  // just because it appeared in a different page of this production.
  M.require(!pending&&!seq.busy,'Finish the current edit first.');
  const serial=epoch,revision=seq.mine,parent=doc.id;
  pending++;
  try{
   await relinkSaved(source);
   M.require(serial===epoch&&revision===seq.mine,'The movie changed. Review its timing before adding the nested movie.');
   const pages=nestedPages();
   edit(opts.id?'Update nested movie':'Add nested movie',d=>M.attach(d,pages,parent,source.id,opts));
   closeTool();showAt(opts.at,true);fitTimeline();
  }finally{pending--;schedule();}
 }
 function changeNest(n,keep){
  closeTool();
  edit(keep?'Detach nested movie':'Remove nested movie',d=>M.unlinkNest(d,n.id,keep));
 }
 function nestedMenu(e,n){
  const parent=nestedPage(n.source);
  menu(e,[
   ['Nested movie settings','controls',()=>nestOptions(n.id)],
   parent&&['Open original movie','film',()=>nestedSource(n)],
   parent&&['Refresh in this edit','link',()=>attachNest(parent,n)],
   ['Move to playhead','move',()=>edit('Move nested movie',d=>M.moveNest(d,n.id,seq.at))],
   '-',['Detach as editable layers','cut',()=>changeNest(n,true)],
   ['Remove from this edit','remove',()=>changeNest(n,false)]
  ],n.name);
 }
 function nestOptions(id=null,sourceId=null){
  const n=nestedGroup(id),source=nestedPage(n?.source||sourceId),wrap=body();
  pause();
  if(!n&&!source){
   const others=all.filter(p=>p!==doc&&p.seq.duration);
   wrap.append(el('p','muted','Reuse a scene or chapter as one clip. Keep editing its source, then refresh it here.'));
   if(others.length){
    const items=group('Movies in this production');
    for(const p of others){
     const button=btn('Choose '+p.seq.data.title,'film',()=>nestOptions(null,p.id),p.seq.data.title,'movie-library-line');
     button.append(el('small','muted',M.timecode(p.seq.duration,p.seq.fps)));
     items.append(button);
    }
    wrap.append(items);
   }
   if(duration())wrap.append(btn('Create a parent movie with this edit inside','new',nestFromHere,'Start a master with this edit'));
   else if(!others.length)wrap.append(btn('Open media','media',()=>importMedia(),'Open media'));
   return panel('nest','Nested movie',wrap);
  }
  if(source){
   const d=source.seq.data,changed=n&&n.version!==nestedRevision(source);
   const card=group(d.title);
   card.append(el('p','muted',d.width+' × '+d.height+' · '+shorten(source.seq.fps,3)+' fps · '+M.timecode(source.seq.duration,source.seq.fps)));
   if(changed)card.append(el('p','movie-update','The original changed. Refresh to bring the new version into this edit.'));
   if(n)card.append(btn('Open original','film',()=>nestedSource(n),'Open original'));
   const tf=f=>M.timecode(f,source.seq.fps),src=n?.src??0,len=n?.n??source.seq.duration;
   const at=input('Start in parent',clock(n?.at??seq.at),()=>{}),
         first=input('First source frame',tf(src),()=>{}),end=input('End before',tf(src+len),()=>{});
   const stage=group('Timing');
   const set=btn(n?'Update from original':'Insert nested movie',n?'link':'new',()=>{
    const from=M.parse(first.value,source.seq.fps),until=M.parse(end.value,source.seq.fps);
    return attachNest(source,{id:n?.id,at:M.parse(at.value,seq.fps),src:from,n:until-from});
   },n?'Refresh and trim':'Insert movie','commit');
   stage.append(field('Position',at),field('Source in',first),field('Source out',end),
    el('p','muted','Use timecode or frame counts such as 90f. The end frame is excluded.'),
    row(btn('Use playhead','mark',()=>{at.value=clock(seq.at);},'At playhead'),
        btn('Restore full source duration','undo',()=>{first.value=tf(0);end.value=tf(source.seq.duration);},'Full length')));
   wrap.append(card,stage,set,el('p','muted','Picture and sound use the parent canvas, limiter and music ducking. Trimming does not move later clips.'));
  }else wrap.append(el('p','muted','The original lives in another production. This saved version remains playable and can be detached for editing.'));
  if(n)wrap.append(btn('Detach into editable tracks','cut',()=>changeNest(n,true),'Detach layers'),
   btn('Remove from this movie only','remove',()=>changeNest(n,false),'Remove from movie'));
  panel('nest',n?'Nested movie':'Add nested movie',wrap);
 }
 function condensedRows(tracks){
  if(!seq.data.nests?.length)return tracks;
  const shown=new Set(),out=[];
  for(const row of tracks){
   if(!row.nest){out.push(row);continue;}
   if(shown.has(row.nest))continue;
   shown.add(row.nest);
   const n=nestedGroup(row.nest);
   if(n)out.push({id:n.id,name:n.name,role:'picture',compound:n,clips:[]});
  }
  return out;
 }
 function drawNest(lane,n,first,last){
  const header=el('div','movie-track-heading');
  const source=nestedPage(n.source),changed=source&&nestedRevision(source)!==n.version;
  const label=btn('Nested movie settings',null,()=>nestOptions(n.id),n.name,'movie-track-name');
  header.append(label,btn('Move and trim this edit','controls',()=>nestOptions(n.id)));
  if(source)header.append(btn('Open '+n.name,'film',()=>nestedSource(n)));
  const menu=e=>{e.preventDefault();e.stopPropagation();nestedMenu(e,n);};
  header.oncontextmenu=menu;lane.append(header);
  if(M.end(n)<first||n.at>last)return;
  const block=el('button','movie-block movie-nest');
  block.type='button';block.dataset.kind='nest';block.dataset.nest=n.id;
  block.style.left=px(frameToX(n.at));block.style.width=px(Math.max(3,n.n*scale));
  block.title=n.name+' · '+clock(n.n)+(changed?' · Source changed':'');
  attr(block,'aria-label','Nested movie · '+block.title);
  const heading=el('span','movie-block-name');heading.append(icon('film'),el('span','',n.name));
  block.append(heading,el('small','',changed?'Update available':source?'Linked movie':'Saved copy'));
  block.oncontextmenu=menu;
  block.onclick=e=>{if(!e.detail)nestOptions(n.id);};
  lane.append(block);
 }
 function startNest(e,item){
  const c=nestedGroup(item.dataset.nest);
  if(!c)return;
  const other=new Set(seq.data.tracks.filter(t=>t.nest===c.id).map(t=>t.id));
  const snaps=[0,seq.at,...seq.data.clips.filter(v=>!other.has(v.track)).flatMap(v=>[v.at,M.end(v)]),...(seq.data.markers||[]).map(m=>m.at)];
  drag={type:'nest',pointer:e.pointerId,c,first:xToFrame(e.clientX),screen:e.clientX,snaps,active:false,item};
  rail.setPointerCapture(e.pointerId);e.preventDefault();
 }
 function reindex(){
  assets=new Map(seq.data.assets.map(a=>[a.id,a]));
  rows=M.trackList(seq.data);choices=M.angleTracks(seq.data);
  for(const t of rows){let final=0;t.latest=t.clips.map(c=>final=Math.max(final,M.end(c)));}
  ordered=condensedRows([...rows.filter(t=>['picture','title'].includes(t.role)).reverse(),...rows.filter(t=>!['picture','title'].includes(t.role))]);
  lastRevision=seq.revision;
 }
 function revision(){
  if(lastRevision!==seq.revision){reindex();releasePreview();}
 }
 function selectClip(id,many=false){
  if(many){
   if(selection.has(id))selection.delete(id);else selection.add(id);
   seq.selected=selection.has(id)?id:[...selection].at(-1);
  }else{
   seq.selected=id;selection.clear();if(seq.selected)selection.add(seq.selected);
  }
  if(panelContext==='clip'&&seq.selected)properties(seq.selected);
  else if(panelContext==='clip')closeTool();
  for(const b of clips?.querySelectorAll('[data-item]')||[]){
   toggle(b,selection.has(b.dataset.item));b.tabIndex=b.dataset.item===seq.selected?0:-1;
  }
  for(const item of binList?.querySelectorAll('[data-asset]')||[])item.classList.toggle('selected',seq.clip?.asset===item.dataset.asset);
  controlsState();showPicture();
 }
 function refresh(shelf=true){
  if(!installed)return;
  revision();
  for(const id of selection)if(!getClip(id))selection.delete(id);
  if(seq.selected&&!selection.has(seq.selected)){selection.clear();selection.add(seq.selected);}
  if(doc.first!=null&&doc.first>=duration())doc.first=null;
  if(doc.last!=null&&doc.last>duration())doc.last=duration();
  if(!active())return;
  toolHost?.edited();
  root.classList.toggle('has-movie',!!duration());
  if(shelf)drawBin();
  layout();drawTracks();showPicture();controlsState();
 }
 const lockedNote=()=>{const key=hintFor('compare');return 'The program is locked. '+(key?'Press '+key+' to return to the layers.':'Return to the layers to make changes.');};
 function unlocked(){if(inProgram())throw Error(lockedNote());if(team?.looking())throw Error('You can look at this project, not change it.');}
 function edit(name,fn,key='',shelf=true,keepPlaying=false){
  unlocked();
  if((!key&&!keepPlaying)||audition||preview)pause();
  const result=seq.mutate(name,fn,key);
  remember();refresh(shelf);
  return result;
 }
 function undo(forward=false,quiet=false){
  pause();
  let done;
  // Somebody changed the same thing after it. The step is gone then, and the button must know.
  try{done=seq.history(forward);}catch(e){refresh(false);throw e;}
  if(!done)return;
  selection.clear();remember();closeTool();refresh();
  if(!quiet)signal((forward?'Restored ':'Undid ')+done.toLowerCase());
  return done;
 }
 function newText(kind='title'){
  activate();
  const at=seq.at;
  const key=edit(kind==='caption'?'Add caption':kind==='solid'?'Add color':'Add title',d=>{
   const t=M.titleClip(d,null,at,kind==='caption'?'Caption':kind==='title'?'Title':'',kind,kind==='caption'?2.5:4);
   t.track=M.placementTrack(d,kind==='solid'?'picture':'title',at,t.n);
   return M.insert(d,t);
  });
  if(kind==='solid')properties(key);else inlineText(key);
  showAt(at,true);
 }
 function askNew(){
  const wrap=body(),proposed=sequenceName('Untitled movie');
  const name=input('Movie name',proposed,()=>{});
  const size=select('Canvas',formatsForCanvas(),'1920x1080',()=>{});
  const speed=rateSelect('30',()=>{});
  const make=btn('Create timeline','new',()=>{
   const [w,h]=size.value.split('x').map(Number);
   closeTool();addPage(M.fresh(name.value.trim()||proposed,w,h,speed.value));
  },'Create timeline','commit');
  wrap.append(field('Name',name),field('Frame',size),field('Frame rate',speed),make);
  panel('new','New movie',wrap);name.select();
 }
 function create(){askNew();}
 function formatsForCanvas(){return [['1920x1080','HD · 1920 × 1080'],['3840x2160','4K · 3840 × 2160'],['1080x1920','Vertical · 1080 × 1920'],['1080x1080','Square · 1080 × 1080'],['1280x720','720p · 1280 × 720']];}
 function rateSelect(value,fn){return select('Frame rate',M.rates.map(r=>[r,shorten(M.rate(r),3)+' fps']),value,fn);}

 function fileTag(path){const text=String(path).replaceAll('\\','/');return /^[a-z]:\//i.test(text)?text.toLowerCase():text;}
 const projectPath=p=>/\.(?:xml|fcpxml|prproj|lcmovie|srt|vtt)$/i.test(p);
 const linkedAssets=()=>seq.data.assets.filter(validPath);
 function cache(a){return extras.get(a);}
 async function inspect(paths,thumbnails=true,quiet=false){
  const listed=[...new Set(paths.filter(p=>typeof p==='string'&&p))].map(path=>({id:unique(),path}));
  if(!listed.length)return [];
  const seen=known,linked=await call('link',{entries:listed});
  const ok=linked.entries.filter(x=>x.path&&!x.error);
  for(const a of ok)seen.add(fileTag(a.path));
  const result=linked.entries.filter(x=>x.error);
  for(let i=0;i<ok.length;i+=8){
   const part=ok.slice(i,i+8);
   const probe=await call('inspect',{entries:part.map(a=>({...entry(a),thumb:thumbnails}))});
   for(const v of probe.entries){
    const info=part.find(a=>a.id===v.id);
    const {thumb,...props}=v;
    const row={...info,...props,name:M.takeName(pathName(info.path),info.captured??props.modified,result.length+1)};
    if(thumb)extras.put(row,'thumb',thumb);
    result.push(row);
   }
   if(quiet)continue;
   loadingProgress=Math.min(1,(i+part.length)/ok.length);
   if(active())info('Opening media · '+Math.round(loadingProgress*100)+'%');
  }
  return result;
 }
 function offlineNote(errors){
  if(!errors.length)return;
  const text=errors[0].error||'Choose a supported media file.';
  signal((errors.length>1?errors.length+' items need attention. ':'')+text);
 }
 async function addFiles(paths,opts={}){
  M.require(Array.isArray(paths)&&paths.length>0&&paths.length<=256,'Choose up to 256 media files.');
  if(!active())activate();
  if(!opts.relink)unlocked();
  const serial=epoch,revision=seq.mine;
  const existing=new Map(linkedAssets().map(a=>[fileTag(a.path),a]));
  const incoming=paths.filter(p=>!existing.has(fileTag(p)));
  pending++;info('Opening media…');
  try{
   const scanned=await inspect(incoming);
   if(serial!==epoch)return;
   const errors=scanned.filter(x=>x.error);
   const news=scanned.filter(x=>x.path&&!x.error);
   // A file from a take is compared with it here too, so a swapped one is named.
   const kept=await takeFiles({},news);
   if(serial!==epoch)return;
   for(const a of news){
    const state=kept.get(fileTag(a.path));
    if(state==='changed')a.replaced=true;
    else if(state?state!=='same':kept.unsure?.has(takeId(a.path)))a.unchecked=true;
    existing.set(fileTag(a.path),a);
   }
   const use=paths.map(p=>existing.get(fileTag(p))).filter(Boolean);
   if(!use.length){offlineNote(errors);return;}
   const emptyMovie=!duration(),mode=opts.mode||'add';
   const replacements=new Map();
   if(opts.relink){
    M.require(revision===seq.mine,'The movie changed. Choose the replacement again.');
    const missing=seq.data.assets.filter(a=>a.offline||a.id===opts.relink||opts.relink==='all'&&a.small);
    // A media alias should never change a batch relink's file identity.
    const key=a=>String(!a.small&&pathName(a.path)||a.name||'').toLowerCase();
    for(const a of missing){
     const matches=use.filter(f=>key(f)===key(a));
     const uniqueName=missing.filter(v=>key(v)===key(a)).length===1;
     const match=use.length===1&&opts.relink===a.id?use[0]:uniqueName&&matches.length===1?matches[0]:null;
     if(match)replacements.set(a.id,match);
    }
    M.require(replacements.size,'Choose the matching originals, or relink one file at a time.');
   }
   // The program stays as it was recorded. Only its own missing file can be found again.
   const found=!!opts.relink&&inProgram();
   if(found)for(const [id,next] of replacements){
    const a=assets.get(id);if(!a?.offline)unlocked();
    M.require(!a.size||a.size===next.size,'Choose the original file of this program.');
   }
   // While others work on it too, which file this PC uses is nobody else's business.
   const change=found||opts.relink&&seq.shared?(_,fn)=>{seq.unrecorded(fn);remember();refresh();}:edit;
   const added=change(opts.relink?'Relink media':'Add media',d=>{
    if(opts.relink){
     for(const [old,next] of replacements){
      const i=d.assets.findIndex(a=>a.id===old);
      if(i<0)continue;
      const current=d.assets[i],alias=M.ownName(current);
      d.assets[i]={...current,...next,id:old,name:alias?current.name:next.name,offline:false,changed:false};
      delete d.assets[i].held;delete d.assets[i].small;delete d.assets[i].away;if(next.size!==current.size||String(next.modified)!==String(current.modified))delete d.assets[i].earlier;if(!next.unchecked)delete d.assets[i].unchecked;
      // The same place now holds another recording. Keep saying so.
      if(next.replaced||current.changed&&takeId(next.path)&&fileTag(next.path)===fileTag(current.path))d.assets[i].replaced=true;
      else delete d.assets[i].replaced;
      for(const c of d.clips.filter(c=>c.asset===old)){
       if(next.kind!=='image')M.require(M.fitsMedia(c,next,seq.fps),'This replacement is shorter than the edit. Choose the full take.');
      }
     }
     return;
    }
    d.assets.push(...news);
    if(opts.binOnly)return;
    const first=use.find(x=>x.kind==='video');
    if(emptyMovie&&first&&!seq.data.assets.length&&seq.data.title==='Untitled movie'&&first.width&&first.height){
     const w=first.width+(first.width%2),h=first.height+(first.height%2);
     if(w>=16&&h>=16&&w*h<=8192*4320&&Math.max(w,h)<=8192){d.width=w;d.height=h;}
     if(first.fps)d.rate=M.nearest(first.fps);
     if(d.title==='Untitled movie')d.title=label(first.name===pathName(first.path)?first.name.replace(/\.[^.]+$/,''):first.name);
    }
    if(opts.angles)return M.addCameras(d,use);
    let key=null,start=opts.at;
    for(const item of use){
     // Dropped at a time: on that track if it takes this file and is free there, else on the next one that does.
     if(opts.near)try{key=M.place(d,item.id,start,opts.track);}catch{key=M.place(d,item.id,start);}
     else key=M.placement(d,item,start,opts.role,mode,opts.track);
     if(start!=null)start=M.end(M.get(d.clips,key));
    }
    return key;
   });
   if(opts.relink)signal('Linked '+replacements.size+(replacements.size===1?' source':' sources'));
   if(added){
    if(opts.angles){angleMode=true;binOpen=true;}
    seq.at=M.get(seq.data.clips,added).at;
    if(emptyMovie||use.length>1)fitTimeline();else showAt(seq.at,true);
    selectClip(added);
   }
   offlineNote(errors);drawBin();
  }finally{pending--;info('');}
 }
 function queueDrop(fn){
  const session=epoch;
  const task=dropQueue.then(()=>{if(session===epoch)return fn();});
  dropQueue=task.catch(signal);
  return task;
 }
 async function handle(paths,opts={}){
  const exchanges=paths.filter(projectPath);
  if(exchanges.length){
   M.require(paths.length===1,'Open one project or subtitle file at a time.');
   return importProject(exchanges[0]);
  }
  return addFiles(paths,opts);
 }
 // Where a file from Windows would land. Nothing open yet, or an empty movie: anywhere.
 let landing=null;
 function dropAt(x,y,mark=true){
  landing?.classList.remove('drop-here','drop-time');landing=null;
  const hit=document.elementFromPoint(x,y),view=hit?.closest('[data-view=edit]'),lane=hit?.closest('.movie-lane[data-track]'),desk=hit?.closest('#movieDesk');
  const to=!active()?view&&{on:view,opts:{}}:!desk?null:hit.closest('#movieBrowser')?{on:browser,opts:{binOnly:true}}:!duration()?{on:canvas,opts:{}}:
   lane?{on:lane,opts:{near:true,at:Math.max(0,xToFrame(x)),track:lane.dataset.track},x}:
   hit.closest('#movieCanvas')?{on:canvas,opts:{near:true,at:seq.at}}:null;
  if(!to||!mark)return to&&to.opts;
  landing=to.on;landing.classList.add('drop-here');
  if(to.x!=null){landing.classList.add('drop-time');landing.style.setProperty('--drop-x',Math.max(frameToX(0),x-landing.getBoundingClientRect().left)+'px');}
  return to.opts;
 }
 function dropLeave(){landing?.classList.remove('drop-here','drop-time');landing=null;}
 function drop(paths,opts={}){queueDrop(()=>handle(paths,opts)).catch(()=>{});}
 async function importMedia(opts={}){
  const serial=epoch;
  choosing++;
  let answer;
  try{answer=await call('choose');}finally{choosing--;}
  M.require(serial===epoch,'The destination changed. Choose this media again.');
  if(answer.paths?.length)return queueDrop(()=>handle(answer.paths,opts));
 }
 async function take(record){
  // Recording completion should stay responsive. Probe only when selected.
  if(record?.path&&active()&&mediaShown())drawBin();
 }
 const captureInfo=()=>M.isoMeta(seq.data);
 const inProgram=()=>captureInfo()?.role==='program';
 async function editTake(record){
  if(!record?.path)throw Error('Choose a saved recording.');
  return queueDrop(async()=>{
   const serial=epoch;
   const desk=typeof isolatedDesk!=='undefined'?isolatedDesk:null;
   let session=null,problem=null;
   try{session=await desk?.session(record);}catch(e){problem=e;}
   M.require(serial===epoch,'Return to the same production to open this recording.');
   if(session)return openIsolated(session);
   // The choice waits outside the queue, so other imports carry on.
   const asked=await desk?.recover(record,problem,{open:found=>{
    M.require(serial===epoch,'Return to the same production to open this recording.');
    return openRecovered(found);
   },again:()=>editTake(record)});
   if(asked)return;
   if(problem)throw problem;
   return addFiles([record.path]);
  });
 }
 // What is left of a damaged take gets an edit of its own, as a whole one does.
 async function openRecovered({title:heading,program,feeds,names,replaced}){
  if(loading)await loading;
  M.require(!seq.busy&&!pending,'Finish the current import or drag first.');
  if(program===true){
   const from=epoch;
   choosing++;
   let answer;
   try{answer=await call('choose');}finally{choosing--;}
   M.require(from===epoch,'The destination changed. Choose this file again.');
   program=answer.paths?.[0];
   if(!program)return false;
  }
  const serial=epoch,revision=seq.mine,date=M.takeLabel(heading);
  pending++;info('Opening media…');
  let files;
  try{
   files=await inspect([program,...feeds].filter(Boolean));
   M.require(serial===epoch&&revision===seq.mine,'The movie changed. Open the recording again when ready.');
  }finally{pending--;info('');}
  const file=path=>files.find(a=>!a.error&&fileTag(a.path)===fileTag(path));
  const main=program&&file(program);
  M.require(!program||main,files.find(a=>a.error)?.error||'The program could not be opened.');
  if(main&&replaced)Object.assign(main,{name:'Replaced program · '+date,replaced:true});
  // Without its details, the file alone would give a later time than the take.
  else if(main&&feeds.some(path=>takeId(path)===takeId(main.path)))main.name=heading;
  const extra=feeds.flatMap((path,i)=>{
   const a=file(path);if(!a)return [];
   a.name=names?.[i]||'File '+Number(/feed-(\d+)\.\w+$/i.exec(path)?.[1]||i+1)+' · '+date;
   return [a];
  });
  M.require(main||extra.length,files.find(a=>a.error)?.error||'These files could not be opened.');
  const size=main?.width?main:extra.find(a=>a.width)||{},even=v=>v+v%2;
  addPage(M.fresh(sequenceName(label(heading)),even(size.width||1920),even(size.height||1080),M.nearest(size.fps||30)));
  // The question is still open in the column, so the list may have to lie over the work.
  binOpen=true;if(cramped&&extra.length)binOver=true;
  const key=edit('Open recording',d=>{
   d.assets.push(...(main?[main]:[]),...extra);
   if(main)return M.placement(d,main,0,'picture','add');
  });
  if(key)selectClip(key);
  fitTimeline();
  const text=extra.length+(extra.length===1?' separate file':' separate files')+' to Media';
  const here=doc,step=seq.mine;
  if(!extra.length)rail.focus({preventScroll:true});
  else offer('Added '+text,'Undo',()=>{
   M.require(doc===here&&seq.mine===step,'This edit changed since then. Press Ctrl+Z to undo one step at a time.');
   return undo();
  });
  if(extra.length)binList.querySelector('[data-asset="'+extra[0].id+'"] .movie-source')?.focus();
  offlineNote(files.filter(a=>a.error));
  return true;
 }
 async function importIsolated(value){
  M.require(value?.format===M.ISO,'Choose a Studio take with separate sources.');
  return importSession(value);
 }
 async function openIsolated(value){
  if(loading)await loading;
  const answer=(item,program,reused=false)=>{
   const data=item.seq.data;
   return {id:item.id,program:program?.id||null,clips:data.clips.length,tracks:data.tracks.length,
    missing:M.isoMeta(data)?.missing||0,reused};
  };
  const existing=M.isoMatch(all,value.id),original=M.isoMatch(all,value.id,'program');
  if(existing){
   if(doc!==existing)pageSwitch(existing);else if(!active())activate();
   return answer(existing,original,true);
  }
  M.require(!seq.busy&&!pending,'Finish the current import or drag first.');
  M.require(!original,'This program is already in the production. Duplicate the movie to make a separate edit.');
  const empty=all.length===1&&!all[0].seq.data.clips.length&&!all[0].seq.data.assets.length&&!linked;
  M.require(empty||all.length<=62,'Make room in the production for the layers and program.');
  const paths=M.isolatedPaths(value),serial=epoch,initial=seq.mine;
  pending++;info('Opening recorded layers…');
  let result;
  try{
   const scanned=await inspect(paths,false),kept=await takeFiles({},scanned);
   M.require(serial===epoch&&initial===seq.mine&&!seq.busy,'The movie changed. Open the recording again when ready.');
   for(const a of scanned)if(kept.unsure.has(takeId(a.path)))a.unchecked=true;
   result=M.isolatedPlan(value,scanned);
  }finally{pending--;info('');}
  // The saved take is named in UTC. Show the person's own clock instead.
  const local=/^Take [-\d]+ [.\d]+ UTC$/.test(value.name)?M.takeName(value.id+'.mkv',Date.parse(value.startedUtc)):value.name;
  for(const item of [result.movie,result.original])
   item.title=sequenceName(label(item.title.startsWith(value.name)?local+item.title.slice(value.name.length):item.title));
  const cut=page(result.movie),program=page(result.original);
  all=empty?[cut,program]:[...all,cut,program];
  binOpen=true;
  pageSwitch(cut,false);
  if(result.missing)announce();
  return answer(cut,program);
 }
 // Say what actually happened, and lead to it.
 let issueList=null,issueKey='',said=null;
 function issues(){
  const beside=inProgram()?M.isoMatch(all,captureInfo().id):null,key=[doc.id,seq.revision,beside?.seq.revision].join('/');
  if(issueKey!==key){issueKey=key;issueList=M.isoIssues(seq.data,inProgram()?beside?.seq.data||null:seq.data);}
  return issueList;
 }
 const unseen=list=>{const c=captureInfo(),left=list.filter(o=>!o.reviewed).length;return left?left+Math.max(0,c.missing-c.omissions.length):0;};
 function moment(frame){
  const t=Math.round(sec(frame)*10)/10,m=Math.floor(t/60),s=shorten(t%60,1);
  if(!m)return s+' s';
  const tail=(s<10?'0':'')+s;
  return m<60?m+':'+tail:Math.floor(m/60)+':'+String(m%60).padStart(2,'0')+':'+tail;
 }
 function announce(){
  const list=issues(),total=unseen(list),only=list[0],place=only?.places[0];
  if(!total)return;
  if(total>1||!only){said=offer(total+' things to check in this take','Show',()=>capturePanel());return;}
  const show=()=>only.gap&&place?showAt(place.at,true):capturePanel();
  const late=only.gap&&place&&!place.at&&place.until<duration(),early=only.gap&&place?.at&&place.until>=duration();
  said=offer(late||early?label(only.name)+(early?' stopped at '+moment(place.at):' started at '+moment(place.until))+'. The rest of the take is complete.':
   label(only.name)+': '+label(only.reason),'Show',show);
 }
 async function session(value){
  if(value?.format===M.ISO)return openIsolated(value);
  const layers=value.layers||[];
  const paths=[...new Set(layers.flatMap(t=>(t.clips||[]).map(c=>c.path)).filter(Boolean))];
  const serial=epoch;
  const scanned=await inspect(paths,false);
  if(epoch!==serial)return;
  const failed=scanned.filter(a=>a.error);
  M.require(!failed.length&&scanned.length===paths.length,failed[0]?.error||'One of the original recordings is missing.');
  const w=value.width||1920,h=value.height||1080,r=M.nearest(value.fps||30),fps=M.rate(r);
  const movie=M.fresh(sequenceName(label(value.name||'Recorded show')),w,h,r);
  movie.tracks=[];movie.assets=scanned;
  const map=new Map(scanned.map(a=>[fileTag(a.path),a]));
  const toF=s=>M.frames(Number(s||0),fps);
  let shortened=0;
  for(const source of layers){
   const role=Object.hasOwn(M.roles,source.role)?source.role:'picture';
   const t=M.track(role,source.name||M.roles[role]);movie.tracks.push(t);
   for(const c of source.clips||[]){
    const at=toF(c.start),asset=c.path?map.get(fileTag(c.path)):null;
    const dur=Number(c.duration??value.duration??asset?.duration??4);
    const first=Number(c.in??c.src??0);
    let n=Math.max(1,toF(Number(c.start||0)+dur)-at);
    let item;
    if(asset){
     item=M.assetClip(movie,asset,t.id,at,first,dur);
     if(role!=='picture'&&role!=='title'&&asset.audio?.length)item.kind='audio';
     if(asset.kind!=='image'){
      const available=Math.max(0,Math.round((asset.duration-first)*fps));
      if(n>available){n=available;shortened++;}
      if(!n)continue;
     }
    }else{
     const kind=['caption','title','solid'].includes(c.kind)?c.kind:c.text?'title':'solid';
     item=M.titleClip(movie,t.id,at,String(c.text||''),kind,dur);
    }
    item.n=n;
    for(const k of ['audioTrack','gain','pan','mute','hidden','color','opacity','x','y','w','h','rotation','crop',
      'size','font','fit','background','backgroundOpacity','name','align','keys','grade','outline','mirror','flip','group']){
     if(c[k]!=null)item[k]=c[k];
    }
    movie.clips.push(item);
   }
  }
  movie.markers=(value.markers||[]).map(m=>({id:unique(),name:label(m.name||'Marker'),at:toF(m.start??m.at)}));
  M.sessionAngles(movie,layers,value.multicam);
  M.validate(movie,true);addPage(movie);
  if(shortened)signal('Adjusted '+shortened+' placements to the available media length.');
  return {id:doc.id,clips:movie.clips.length,tracks:movie.tracks.length,shortened};
 }
 async function importSession(value){
  return queueDrop(async()=>{info('Opening the clean recordings…');try{return await session(value);}finally{info('');}});
 }
 function importNotes(notes){
  const group=el('div','movie-notes');
  for(const item of notes.slice(0,16)){
   const text=typeof item==='string'?item:item.message+(item.count>1?' × '+item.count:'');
   group.append(el('p','muted',text));
  }
  return group;
 }
 // Extraction verifies each member in an isolated folder. Explicitly
 // scope only those verified outputs before attempting any picture or audio.
 async function restoreLinks(movie){
  M.validate(movie,true);
  if(!movie.assets.length)return movie;
  const response=await call('link',{entries:movie.assets.map(entry)});
  const links=new Map(response.entries.map(item=>[item.id,item]));
  const sources=movie.assets.map(asset=>{
   const allowed=links.get(asset.id);
   M.require(allowed?.path&&!allowed.error&&fileTag(allowed.path)===fileTag(asset.path)&&
    asset.size===allowed.size&&String(asset.modified)===String(allowed.modified),
    'One of the restored files changed. Open the verified copy again.');
   return {...asset,path:allowed.path,grant:allowed.grant||null,offline:false};
  });
  return {...movie,assets:sources};
 }
 async function importProject(path){
  const serial=epoch;
  info('Reading project…');
  let report;
  try{report=await call('read',{path});}finally{info('');}
  if(epoch!==serial)return;
  if(report.captions){
   activate();
   edit('Import captions',d=>{
    const lane=M.addTrack(d,'title','Captions');
    for(const cue of report.captions){
     const at=position(cue.start),n=position(cue.end)-at;
     if(n<=0)continue;
     d.clips.push({...M.titleClip(d,lane,at,cue.text,'caption'),n});
    }
   });
   fitTimeline();signal('Added '+report.captions.length+' text cues to a caption track.');return;
  }
  const wrap=body();
  if(report.package){
   const v=report.package;
   wrap.append(el('h3','',v.title),el('p','muted',v.files+' files · '+size(v.size)+' · '+v.clips+' clips'),
    btn('Verify media and open copy','media',()=>queueDrop(async()=>{
     closeTool();const saved=epoch;
     const job=await submit('restore',{path});
     const result=await completed(job.id);
     if(saved!==epoch)return;
     const verified=await restoreLinks(result.movie);
     if(saved!==epoch)return;
     addPage(verified);signal('Opened a verified copy of '+result.count+' media files.');
    }),'Verify and open','commit'));
   panel('exchange','Portable movie',wrap);return;
  }
  const inspect=el('div','movie-notes');
  const choose=select('Sequence',report.sequences.map((v,i)=>[i,v.movie.title]),0,draw);
  const add=btn('Open as a new edit','new',()=>{
   const selected=report.sequences[Number(choose.value)];
   addPage(selected.movie);binOpen=true;refresh();libraryPanel(true);
  },'Open as new edit','commit');
  function draw(){
   const selected=report.sequences[Number(choose.value)],d=selected.movie;
   inspect.replaceChildren(el('p','',d.width+' × '+d.height+' · '+shorten(M.rate(d.rate),3)+' fps'),
    el('p','muted',d.clips.length+' clips · '+d.tracks.length+' tracks · '+d.assets.length+' sources'),
    importNotes(selected.notices||[]));
  }
  wrap.append(field('Sequence',choose),inspect,importNotes(report.warnings||[]),add);draw();
  panel('exchange',report.format,wrap);
 }
 function elapsed(secs){
  if(secs<1)return shorten(secs,2)+' s';
  return clock(Math.round(secs*Math.round(seq.fps))).replace(/:\d+$/,'').replace(/^00:/,'');
 }
 function audioDescription(audio){
  if(!audio?.rate)return 'Audio';
  return shorten(audio.rate/1000,1)+' kHz';
 }
 // The angle viewer edits the movie only. Each cut changes one decision
 // on the record clock. Source trims and the audio bus stay intact.
 let angleMode=false,angleToggle,angleList,angleStatus,angleKey='',angleMedia,angleOptions,angleBack,angleNext,angleRemove;
 let choices=[],angleTick=-1,angleCue=-1;
 const angleTrack=id=>rows.find(t=>t.id===id);
 const angleFrame=()=>Math.min(seq.at,Math.max(0,duration()-1));
 function switchTo(track,at=angleFrame()){
  const lane=getTrack(track);
  if(!lane)return;
  // Each discrete camera decision gets its own undo entry, even on the same frame.
  edit('Cut to '+lane.name,d=>M.switchCamera(d,track,at),'',false,true);
  updateAngles(true);drawCursor();
 }
 function cuePosition(dir){
  const shots=seq.data.angles,at=angleFrame();
  if(!shots)return;
  const x=M.cameraIndex(shots,at),i=dir<0?(shots.cuts[x].at===at?x-1:x):x+1;
  if(shots.cuts[i])showAt(shots.cuts[i].at,true);
 }
 function openAngles(){
  if(!seq.data.angles)return configureCameras();
  angleMode=!angleMode;showMedia();drawBin();schedule();
 }
 function configureCameras(){
  const wrap=body(),data=seq.data,existing=data.angles,eligible=M.angleTracks(data);
  const selected=new Set(existing?.tracks||eligible.map(t=>t.id));
  const head=group('Picture tracks');
  let source=existing?.master||'';
  const sound=field('Camera sound',select('Camera sound',[['','Original mix']],source,v=>source=v));
  const button=btn('Show chosen camera angles','video',()=>{
   const ids=eligible.filter(t=>selected.has(t.id)).map(t=>t.id);
   const retained=existing?.cuts.filter(c=>ids.includes(c.track))||[];
   edit('Choose camera angles',d=>M.cameras(d,ids,source||null,retained));
   angleMode=true;showMedia();closeTool();refresh();
  },'Show angles','commit');
  const sync=()=>{
   const tracks=eligible.filter(t=>selected.has(t.id)&&angleTrack(t.id)?.clips.some(c=>media(c)?.audio?.length&&!c.mute));
   if(source&&!tracks.some(t=>t.id===source))source='';
   button.disabled=eligible.filter(t=>selected.has(t.id)).length<2;
   sound.querySelector('select').replaceWith(select('Camera sound',[['','Original mix'],...tracks.map(t=>[t.id,t.name])],source,v=>source=v));
  };
  wrap.append(el('p','muted','Cut between synchronized picture tracks at the playhead. Keep the original sound mix or choose one camera microphone.'));
  for(const t of eligible)head.append(check(t.name,selected.has(t.id),yes=>{if(yes)selected.add(t.id);else selected.delete(t.id);sync();}));
  if(eligible.length<2)head.append(el('p','muted','Open two or more videos on separate picture tracks.'));
  const add=btn('Open camera recordings on separate tracks','media',()=>{closeTool();return importMedia({angles:true});},'Open camera recordings');
  if(eligible.length)wrap.append(head);
  if(eligible.length>1)wrap.append(sound,button);
  wrap.append(add,el('p','muted','New recordings start together. Drag or slip individual clips to line them up. Dialogue and music tracks always keep their own settings.'));
  if(existing)wrap.append(btn('Remove camera changes and keep the source layers','undo',()=>{
   closeTool();angleMode=false;edit('Return to source tracks',d=>M.cameras(d,null));
  },'Return to source tracks'));
  sync();panel('angles','Camera angles',wrap);
 }
 function makeAngleDeck(){
  const grid=el('div','movie-angle-deck');
  const top=el('div','movie-angle-heading');
  angleStatus=el('span');
  angleOptions=btn('Choose cameras and sound','controls',configureCameras);
  top.append(angleStatus,angleOptions);
  angleList=identify(el('div','movie-angle-list'),'Angles');
  angleList.onscroll=()=>{if(!playing)updateAngles(true);};
  angleBack=btn('Previous camera cut','back',()=>cuePosition(-1));
  angleNext=btn('Next camera cut','next',()=>cuePosition(1));
  angleRemove=btn('Delete the current camera change','undo',()=>{
   const a=seq.data.angles,cut=a.cuts[M.cameraIndex(a,angleFrame())];
   if(cut.at)edit('Remove angle cut',d=>M.removeSwitch(d,cut.at));
   updateAngles(true);
  },'Remove cut');
  const controls=row(angleBack,angleRemove,angleNext);controls.classList.add('movie-camera-nav');
  grid.append(top,angleList,controls);
  return grid;
 }
 function drawAngles(){
  const group=seq.data.angles;
  if(!group)angleMode=false;
  angleToggle.hidden=!group&&choices.length<2;
  toggle(angleToggle,angleMode);browser.classList.toggle('angle-mode',angleMode);
  angleMedia.hidden=angleMode;
  if(!angleMode){angleKey='';return;}
  const key=group.tracks.map(id=>id+getTrack(id).name).join('|');
  if(angleKey!==key){
   const frag=document.createDocumentFragment();angleKey=key;
   for(const [i,track] of group.tracks.entries()){
    const t=getTrack(track);
    const choose=btn('Cut to '+t.name,null,()=>switchTo(track),'','movie-angle-card');
    choose.dataset.camera=track;
    const poster=el('span','movie-angle-thumb'),line=el('span','movie-angle-label');
    line.append(el('strong','',t.name),el('small'));
    choose.append(poster,line);
    if(i<9)choose.append(el('kbd','',String(i+1)));
    choose.oncontextmenu=e=>{e.preventDefault();e.stopPropagation();trackMenu(e,track);};
    frag.append(choose);
   }
   angleList.replaceChildren(frag);
  }
  updateAngles(true);
 }
 function updateAngles(force=false){
  const group=seq.data.angles;
  if(!angleMode||!group||!mediaShown()||!active())return;
  const frame=angleFrame();
  const index=M.cameraIndex(group,frame),choice=group.cuts[index],count=group.cuts.length;
  if(!force&&playing&&Math.abs(frame-angleTick)<4&&index===angleCue)return;
  angleTick=frame;angleCue=index;
  const summary='Shot '+(index+1)+' of '+count;
  if(angleStatus.textContent!==summary)angleStatus.textContent=summary;
  angleBack.disabled=!frame;angleNext.disabled=index===count-1;angleRemove.disabled=index===0;
  const top=angleList.scrollTop,bottom=top+angleList.clientHeight;
  for(const item of angleList.children){
   const track=item.dataset.camera,t=angleTrack(track);
   if(!t)continue;
   const chosen=track===choice.track;
   if(item.getAttribute('aria-pressed')!==String(chosen))toggle(item,chosen);
   if(item.offsetTop>bottom+90||item.offsetTop+item.offsetHeight<top-90)continue;
   const current=trackWindow(t,frame,frame+1).find(c=>c.kind==='video'&&!c.hidden&&!t.hidden),a=media(current);
   const ready=!!validPath(a),detail=ready?(track===group.master?'Master sound':chosen?'In picture':'Cut here'):a?.offline?missingWord(a):'No picture';
   const text=item.querySelector('small');if(text.textContent!==detail)text.textContent=detail;
   if(item.disabled===ready)item.disabled=!ready;
   const poster=item.firstElementChild;
   const token=ready?String(extras.ticket(a)):null;
   if(playing&&ready&&poster.dataset.media===token)continue;
   if(!ready){if(poster.dataset.media!=='missing'){poster.replaceChildren(icon('video'));poster.dataset.media='missing';}continue;}
   const at=M.sourceAt(current,frame,seq.fps),tag=sampleTag(a,at);
   let src=tiles.get(tag);
   if(src==null&&!playing&&!drag&&!layerDrag&&stripRequests.size<160)stripRequests.set(tag,{a,at,tag});
   const frameId=src?tag:'poster';src=src||cache(a).thumb;
   if(poster.dataset.media!==token||poster.dataset.frame!==frameId||(poster.firstChild?.tagName!=='IMG'&&src)){
    if(src){const img=el('img');img.alt='';img.draggable=false;img.src=src;poster.replaceChildren(img);}
    else poster.replaceChildren(icon('video'));
    poster.dataset.media=token;poster.dataset.frame=frameId;
   }
  }
  if(!playing)requestStrip();
 }
 function angleMenu(e,at){
  const a=seq.data.angles;if(!a)return;
  showAt(at,true);
  const menuItems=a.tracks.map(id=>['Cut to '+getTrack(id).name,'video',()=>switchTo(id,at)]);
  if(at>0)menuItems.push('-',['Remove camera change','undo',()=>edit('Remove angle cut',data=>M.removeSwitch(data,at))]);
  menu(e,menuItems,'Replace camera');
 }
 function angleMask(c,first,last,item){
  const a=seq.data.angles;
  if(!a?.tracks.includes(c.track)||c.kind!=='video')return;
  const sections=M.cameraRegions(a,Math.max(first,c.at),Math.min(last,M.end(c)));
  for(const s of sections){
   if(s.track===c.track)continue;
   const mask=el('span','movie-angle-cut');mask.style.left=px((s.start-c.at)*scale);
   mask.style.width=px((s.end-s.start)*scale);item.append(mask);
  }
 }
 // Beside the picture the list is a saved choice. With no space for it there it
 // opens over the work, from its button in the top bar, and nothing is saved.
 const mediaShown=()=>cramped?binOver:binOpen;
 function showMedia(){if(cramped)binOver=true;else binOpen=true;}
 function toggleMedia(open=!mediaShown()){
  if(open===mediaShown())return;
  if(cramped)binOver=open;else{binOpen=open;remember();}
  refresh();
  if(binOver)browser.querySelector('button')?.focus({preventScroll:true});
 }
 function drawBin(){
  if(!binList||!active())return;
  const shown=mediaShown(),frame=[cramped,binOpen,shown].join();
  browser.hidden=!shown;controls.Library.hidden=cramped;toggle(controls.Library,shown);
  root.classList.toggle('hide-media',cramped||!binOpen);root.classList.toggle('media-over',cramped&&binOver);
  if(toldFrame!==frame){toldFrame=frame;applyLayout();}
  if(!shown)return;
  drawAngles();if(angleMode)return;
  const match=(binSearch.value||'').trim().toLowerCase();
  const usage=new Map();
  for(const c of seq.data.clips)if(c.asset)usage.set(c.asset,(usage.get(c.asset)||0)+1);
  const list=seq.data.assets.filter(a=>
   (binMode==='all'||binMode==='offline'&&a.offline||binMode==='used'&&usage.has(a.id)||binMode===a.kind)
   &&(!match||[a.name,a.tags,a.bin,a.codec,pathName(a.path)].join(' ').toLowerCase().includes(match)));
  const search=binMode+'|'+match;
  if(filterList!==search){binScroll=0;filterList=search;}
  const old=binList.scrollTop;
  const fragment=document.createDocumentFragment(),virtual=list.length>100,height=54;
  const i=virtual?Math.max(0,Math.floor(binScroll/height)-4):0,last=virtual?Math.min(list.length,i+24):list.length;
  const spacer=h=>{if(h<=0)return;const z=el('div');z.style.height=h+'px';fragment.append(z);};
  spacer(i*height);
  for(const a of list.slice(i,last)){
   const x=cache(a),item=el('div','movie-asset');
   item.dataset.asset=a.id;item.classList.toggle('offline',!!a.offline);
   item.classList.toggle('selected',seq.clip?.asset===a.id);
   const film=btn((a.held?'Try again: ':a.offline&&abroad(a)?'Details of ':a.away?'Choose the file for ':a.offline?'Relink ':'Add ')+a.name,null,e=>{
    if(a.held)return recheck();
    if(a.offline&&abroad(a))return mediaDetails(a.id);
    if(a.offline)return importMedia({relink:a.id});
    const stamp=performance.now();
    if(e.detail&&clickAsset?.id===a.id&&stamp-clickAsset.time<290)return;
    clickAsset={id:a.id,time:stamp};placeAsset(a);if(binOver)toggleMedia(false);
   },'','movie-source');
   const art=el('div','movie-thumb');
   if(x.thumb){const img=el('img');img.src=x.thumb;img.alt='';img.draggable=false;art.append(img);}
   else art.append(icon(keyFor(a)));
   const meta=el('span','movie-asset-info');
   const facts=el('small');
   meta.append(el('strong','',M.takeLabel(a.name)),facts);assetFacts(a,facts);
   film.append(art,meta);
   if(!a.offline){
    film.onpointerdown=e=>startAssetDrag(e,a);
    film.ondblclick=e=>e.preventDefault();
   }
   const more=btn('Options for '+a.name,'more',()=>mediaDetails(a.id),'','movie-extra');
   item.oncontextmenu=e=>{e.preventDefault();e.stopPropagation();assetMenu(e,a);};
   item.append(film,more);fragment.append(item);
  }
  spacer((list.length-last)*height);
  if(!list.length){
   if(seq.data.assets.length)fragment.append(blank('No matching media','Show all',()=>{binSearch.value='';binMode='all';binFilter.value='all';drawBin();}));
   else{
    const note=el('div','movie-empty');
    note.append(icon('media'),el('p','muted','Drop files here to keep them ready for the edit.'));
    fragment.append(note);
   }
  }
  // Thumbnails arrive later. Redrawing for one keeps the person's place.
  const focused=binList.contains(document.activeElement)&&document.activeElement,file=focused&&focused.closest('.movie-asset')?.dataset.asset;
  binList.replaceChildren(fragment);binList.scrollTop=search===filterList?binScroll:old;
  if(file)binList.querySelector('[data-asset="'+file+'"] '+(focused.matches('.movie-extra')?'.movie-extra':'.movie-source'))?.focus({preventScroll:true});
  binFilter.value=binMode;
  const count=list.length,capture=captureInfo();
  footnote.hidden=footSettings.hidden=!!capture;
  footTake.hidden=!capture;
  angleMedia.hidden=inProgram();
  if(capture){
   const left=unseen(issues());
   footTake.classList.toggle('needs-review',!!left);
   footTake.title=left?'Take details · '+left+' to review':'Take details';
  }
  footnote.textContent=count?(count+(count===1?' file':' files')):'No files';
  if(!list.length)return;
  for(const a of list.slice(i,i+12))loadExtra(a,false);
 }
 function assetFacts(a,facts){
  const far=abroad(a),what=a.bin||(a.kind==='audio'?audioDescription(a.audio?.[0]):a.kind==='video'?a.width+' × '+a.height:a.codec.toUpperCase());
  const details=a.offline?(a.held?heldWord(a)+' · try again':far?far.word:a.changed?(a.unchecked?'Date or size differs · review':'File changed · review'):a.away?'Not on this PC · choose it':'Relink source'):
   far&&!far.small?far.word+' · review':a.unchecked?'Not compared · the take is in use or damaged':a.replaced?'Replaced after recording':
   [(a.kind==='image'?a.width+' × '+a.height:elapsed(a.duration)),far?.word||what].filter(Boolean).join(' · ');
  if(facts.dataset.now===details)return;
  facts.dataset.now=details;
  // With no room for both facts, the second one goes rather than being cut.
  const [lead,...rest]=details.split(' · ');
  facts.replaceChildren(el('span','',lead),el('span','',rest.length?'\u00a0· '+rest.join(' · '):''));
  facts.className=!a.offline&&(far||!a.bin)?'movie-facts':'';
  facts.parentNode.title=a.name+' · '+details;
 }
 let loadTasks=Promise.resolve();
 function deferExtras(){
  if(fetchDelay||!active())return;
  fetchDelay=setTimeout(()=>{
   fetchDelay=0;
   if(!active()||playing||document.hidden)return;
   if(!available()||readingStill||waitingStill()||buildingStrip){deferExtras();return;}
   drawBin();drawTracks();
  },900);
 }
 function loadExtra(a,wave=false,stream=0){
  if(!validPath(a))return;
  const kind=wave?'peaks'+stream:'thumb',seen=cache(a),stamp=epoch;
  if(seen[kind]!=null||wave&&!a.audio?.length||!wave&&a.kind==='audio')return;
  const ticket=extras.ticket(a),tag=stamp+'/'+ticket+'/'+kind;
  if(activeChecks.has(tag))return;
  const canRead=()=>available()&&!waitingStill()&&!readingStill&&!buildingStrip;
  if(activeChecks.size>=12||!canRead()){deferExtras();return;}
  activeChecks.add(tag);
  loadTasks=loadTasks.then(async()=>{
   const current=()=>stamp===epoch&&extras.ticket(assets.get(a.id))===ticket;
   if(!active()||!current())return;
   if(!canRead()){deferExtras();return;}
   let result=wave?[]:'';
   try{
    if(wave)result=(await call('wave',{entry:{...entry(a),duration:a.duration,stream}})).peaks;
    else result=(await call('inspect',{entries:[entry(a)]})).entries[0].thumb||'';
   }catch{/* The offline badge and source details remain usable. */}
   if(!current())return;
   extras.put(a,kind,result);
   if(canRead())wave?drawTracks():drawBin();
   else deferExtras();
  }).finally(()=>activeChecks.delete(tag));
 }
 function placeAsset(a,mode='append',targetFrame,targetTrack){
  if(!a||a.offline)throw Error(offlineAdvice([a],'Relink the original first.'));
  const at=targetFrame??(mode==='append'?undefined:seq.at);
  const key=edit('Place '+names[a.kind].toLowerCase(),d=>M.placement(d,a,at,null,mode,targetTrack));
  selectClip(key);showAt(seq.clip.at,true);
 }
 function mediaDetails(id){
  const a=assets.get(id);if(!a)return;
  const wrap=body(),meta=group('Details');
  // What it says here is about the original, also while this PC has a small copy of it.
  const far=abroad(a),of=a.small?{...a,...a.small.of}:a;
  const details=[
   [a.width&&a.width+' × '+a.height,of.codec,a.fps&&shorten(M.rate(a.fps),3)+' fps'].filter(Boolean).join(' · '),
   [a.duration&&shorten(a.duration)+' s',of.audio?.length&&of.audio.length+' audio streams',of.size&&size(of.size)].filter(Boolean).join(' · ')
  ];
  if(a.replaced)details.unshift('Replaced after recording. This is not the original file.');
  if(a.unchecked)details.unshift('This file was not compared with its take, because the take is in use or damaged.');
  if(a.small&&validPath(a)&&a.small.width)details.push('Small copy on this PC: '+a.small.width+' × '+a.small.height+', '+size(a.size)+'.');
  for(const line of details.filter(Boolean))meta.append(el('p','muted',line));
  if(far){
   meta.append(el('p',far.asked?'':'muted',far.note));
   if(far.get)meta.append(btn('Get the original of '+a.name,'fetch',()=>team.want([a]),'Get the original'+(of.size?' ('+size(of.size)+')':'')));
   if(far.asked)meta.append(btn('Stop getting the original of '+a.name,'close',()=>team.want([a],false),'Stop getting it'));
  }
  const update=(key,value)=>edit('Edit media details',d=>{
   d.assets=d.assets.map(x=>x.id===id?{...x,[key]:M.clean(value,320)}:x);
  });
  const location=el('details','movie-file-path');
  location.append(el('summary','','Location'),el('p','muted',a.path||(a.away?'Not on this PC':'Not linked')));
  // The program stays as it was recorded. Only its own missing file can be found again.
  const fixed=inProgram();
  if(!fixed)wrap.append(field('Name',input('Media name',a.name,v=>update('name',v.trim()||a.name))),
    field('Bin',input('Bin',a.bin||'',v=>update('bin',v))),field('Keywords',input('Keywords',a.tags||'',v=>update('tags',v), 'text',320)),
    field('Credit',input('Credit',a.credit||'',v=>update('credit',v))),field('Rights note',input('Rights note',a.rightsNote||'',v=>update('rightsNote',v))));
  else wrap.append(el('strong','',a.name));
  wrap.append(meta,location);
  if(a.unchecked)wrap.append(btn('Compare this file again','redo',async()=>{recheck();await loading;if(panelContext==='media')mediaDetails(id);},'Compare again'));
  if(!fixed||a.offline&&!a.held)wrap.append(btn(fixed?'Find the original file of this program':'Replace all uses from a new file','link',()=>importMedia({relink:id}),fixed?'Relink source':a.small||a.away?'Choose the file on this PC':'Relink or replace'));
  const count=seq.data.clips.filter(c=>c.asset===a.id).length;
  if(!count&&!fixed)wrap.append(btn('Remove unused source from library','remove',()=>{
   edit('Remove unused media',d=>{d.assets=d.assets.filter(x=>x.id!==id);});closeTool();
  },'Remove from library'));
  else wrap.append(el('p','muted','Used by '+count+(count===1?' clip.':' clips.')));
  panel('media','Source details',wrap);sheet={key:'media',asset:id,said:JSON.stringify(far),draw:()=>assets.get(id)?mediaDetails(id):closeTool()};
 }

 function clearPool(){
  clearTimeout(stillTimer);
  for(const [id] of pool)release(id);
  monitorError='';
 }
 function release(id){
  const item=pool.get(id);if(!item)return;
  if(item.player){
   item.player.onerror=item.player.onloadedmetadata=null;
   item.player.pause();item.player.removeAttribute('src');item.player.load();
  }
  item.blurFilter?.remove();item.wrap.remove();pool.delete(id);
 }
 function warning(msg){
  monitorError=msg;
  if(controls.Warning){controls.Warning.hidden=!msg;controls.Warning.title=msg;}
 }
 const stills=new Map();
 const stillClock=(a,c,frame)=>a.kind==='image'?0:M.sourceAt(c,frame,seq.fps);
 let stillTimer=0,readingStill=false;
 function stillLayer(item){
  if(item.still)return;
  item.still=true;
  const m=item.content;
  if(m){m.onerror=m.onloadedmetadata=null;m.pause?.();m.removeAttribute('src');m.load?.();m.remove();}
  item.player=null;item.gradeKey=null;
  item.content=el('img','movie-paused-frame');
  item.content.alt='';item.content.draggable=false;item.content.hidden=true;
  item.hint=el('span','movie-paused-hint');
  item.box.append(item.content);item.wrap.append(item.hint);
  item.issue='Paused frame · Render a preview to check playback and audio.';
 }
 function needStill(item,a,c,frame){
  const at=stillClock(a,c,frame),tag=sampleTag(a,at);
  if(item.shown===tag){item.request=null;return;}
  const src=stills.get(tag);
  if(src){
   item.content.src=src;item.content.hidden=false;item.hint.hidden=true;
   item.shown=tag;item.request=null;
   return;
  }
  if(item.shown){item.shown='';item.content.hidden=true;item.content.removeAttribute('src');}
  item.hint.hidden=false;
  const message=playing?'Render preview for motion':src===''?'Frame unavailable':state.streaming||state.studio?.recording?.active||state.studio?.replay_buffer?.active?'Paused during capture':'Reading frame…';
  if(item.hint.textContent!==message)item.hint.textContent=message;
  if(playing||src===''){item.request=null;return;}
  if(item.request?.tag!==tag){
   item.request={tag,a,at};
   requestStill(100);
  }
 }
 function waitingStill(){
  for(const view of pool.values())if(view.request&&!view.wrap.hidden)return view.request;
  return null;
 }
 function requestStill(delay=0){
  clearTimeout(stillTimer);
  if(!active()||readingStill||playing||!waitingStill())return;
  stillTimer=setTimeout(fetchStill,delay);
 }
 async function fetchStill(){
  const wanted=waitingStill();
  if(!wanted||!active()||readingStill||playing)return;
  if(!available()||buildingStrip||activeChecks.size){requestStill(350);return;}
  const {a,tag,at}=wanted,serial=epoch;
  readingStill=true;
  let src='';
  try{
   const result=await call('strip',{entry:{...entry(a),frame:true,positions:[at]}});
   src=result.samples?.[0]||'';
  }catch{/* Leave final render and media relinking available. */}
  finally{
   readingStill=false;
   if(epoch===serial&&assets.get(a.id)?.path===a.path&&available()&&
      [...pool.values()].some(v=>!v.wrap.hidden&&v.request?.tag===tag)){
    stills.set(tag,src);
    if(stills.size>4)stills.delete(stills.keys().next().value);
    showPicture();
   }
   if(waitingStill())requestStill(40);else requestStrip();
  }
 }
 function layer(c){
  const a=media(c);
  const wrap=el('div','movie-layer'),box=el('div','movie-picture');
  wrap.dataset.layer=c.id;wrap.append(box);plane.append(wrap);
  const info={wrap,box,path:a?.path,size:a?.size,modified:a?.modified,kind:c.kind,offline:!!a?.offline,seen:performance.now()};
  pool.set(c.id,info);
  if(a?.offline){
   if(visual(c)){box.classList.add('movie-offline');box.append(icon('link'),el('span','',a.name+' · '+missingWord(a)));}
   info.issue=missingNote(a);return info;
  }
  if(sourceKind(c)){
   if(visual(c)&&['prores','ffv1','dnxhd','qtrle','exr','dpx','tiff'].includes(a?.codec)){
    stillLayer(info);return info;
   }
   const m=el(c.kind==='image'?'img':c.kind==='audio'?'audio':'video');
   m.draggable=false;m.setAttribute('aria-hidden','true');
   m.onerror=()=>{
    if(pool.get(c.id)!==info)return;
    if(visual(c)){stillLayer(info);showPicture();}
    else{info.issue='Preview unavailable in this player. Render a preview for the full mix.';warning(info.issue);}
   };
   if(c.kind==='image')m.alt='';
   else{
    info.player=m;m.preload='auto';m.muted=true;m.playsInline=true;
    m.onloadedmetadata=()=>{if(pool.get(c.id)===info&&active()&&!playing)showPicture();};
   }
   m.src=fileSource(a.path);
   info.content=m;box.append(m);
  }else{
   info.content=el('div','movie-text');box.append(info.content);
  }
  return info;
 }
 function drawGrade(item,c,percent){
  const color=c.grade||{},key=JSON.stringify([color,c.blur,percent]);
  if(item.gradeKey===key)return;
  item.gradeKey=key;
  const effects=[];
  if(Object.keys(color).length){
   const info={exposure:0,contrast:0,saturation:0,temperature:0,tint:0,look:'neutral',...color};
   if(!item.matrix){
    const ns='http://www.w3.org/2000/svg';
    const svg=document.createElementNS(ns,'svg'),filter=document.createElementNS(ns,'filter');
    const matrix=document.createElementNS(ns,'feColorMatrix');
    svg.setAttribute('width',0);svg.setAttribute('height',0);svg.style.position='absolute';
    filter.id='movieGrade'+unique();filter.setAttribute('color-interpolation-filters','sRGB');
    matrix.setAttribute('type','matrix');filter.append(matrix);svg.append(filter);
    document.body.append(svg);item.blurFilter=svg;item.matrix=matrix;item.filter=filter.id;
   }
   item.matrix.setAttribute('values',grading.matrix(info).join(' '));
   effects.push('url(#'+item.filter+')');
  }
  if(c.blur)effects.push('blur('+shorten(c.blur*percent)+'px)');
  item.content.style.filter=effects.join(' ');
 }
 const px=v=>shorten(v,3)+'px';
 function placeLayer(item,c,frame,z){
  const data=seq.data,g=M.geometry(data,c,frame),a=media(c);
  const size=plane.clientWidth/data.width;
  item.wrap.hidden=false;
  Object.assign(item.wrap.style,{left:g.x/data.width*100+'%',top:g.y/data.height*100+'%',
   width:g.w/data.width*100+'%',height:g.h/data.height*100+'%',transform:'rotate('+g.rotation+'deg)',zIndex:z});
  item.box.style.opacity=String(g.opacity);
  if(!item.content)return;
  if(sourceKind(c)){
   if(item.still)needStill(item,a,c,frame);
   const player=item.content;
   let transform=(c.mirror?'scaleX(-1) ':'')+(c.flip?'scaleY(-1)':'');
   item.box.style.transform=transform;
   const fit=M.fit({...c,w:g.w,h:g.h,x:g.x,y:g.y},a);
   const crop=c.crop||{},sx=fit.w/(a.width-(crop.left||0)-(crop.right||0)||1),sy=fit.h/(a.height-(crop.top||0)-(crop.bottom||0)||1);
   if(c.crop&&a.width>0){
    const dx=fit.x-g.x-sx*(crop.left||0),dy=fit.y-g.y-sy*(crop.top||0);
    Object.assign(player.style,{left:px(dx*size),top:px(dy*size),width:px(a.width*sx*size),height:px(a.height*sy*size),objectFit:'fill',
     clipPath:'inset('+[sy*(crop.top||0),sx*(crop.right||0),sy*(crop.bottom||0),sx*(crop.left||0)].map(v=>px(v*size)).join(' ')+')'});
   }else{
    Object.assign(player.style,{left:'0',top:'0',width:'100%',height:'100%',objectFit:c.fit==='stretch'?'fill':c.fit==='fill'?'cover':'contain',clipPath:''});
   }
   drawGrade(item,c,size);
  }else{
   const text=item.content;
   if(!text.isContentEditable&&text.textContent!==(c.text||''))text.textContent=c.text||'';
   const family={Sans:'"Segoe UI", Arial, sans-serif',Bold:'"Segoe UI", Arial, sans-serif',Serif:'Georgia, serif',Mono:'Consolas, monospace'};
   const opacity=M.clamp(c.backgroundOpacity||0,0,1),alpha=Math.round(opacity*255).toString(16).padStart(2,'0');
   Object.assign(text.style,{color:c.color||'#fff',backgroundColor:c.kind==='solid'?c.color:(c.background||'#000000')+alpha,
     fontSize:px((c.size||52)*size),fontFamily:family[c.font]||family.Sans,fontWeight:c.font==='Bold'?'700':'400',
     textAlign:c.align||'center',webkitTextStroke:c.outline?px(c.outline*2*size)+' black':''});
  }
 }
 function showSelection(c,frame){
  let box=plane.querySelector('.movie-bounds');
  if(!c||!visual(c)||c.hidden||getTrack(c.track)?.nest||getTrack(c.track)?.hidden||!M.cameraPicture(seq.data.angles,c.track,frame)||frame<c.at||frame>=M.end(c)||playing||preview||document.documentElement.classList.contains('cinema')){
   if(box)box.hidden=true;return;
  }
  if(!box){
   box=el('div','movie-bounds');
   for(const side of ['nw','ne','sw','se']){
    const handle=el('span');handle.dataset.side=side;box.append(handle);
   }
   plane.append(box);
  }
  box.hidden=false;box.dataset.owner=c.id;
  const g=M.geometry(seq.data,c,frame);
  const w=seq.data.width,h=seq.data.height;
  Object.assign(box.style,{left:g.x/w*100+'%',top:g.y/h*100+'%',width:g.w/w*100+'%',height:g.h/h*100+'%',transform:'rotate('+g.rotation+'deg)'});
 }
 let duck=1,lastDuck=-1;
 function sidechain(frame,solo){
  if(!seq.data.duck||!playing){duck=1;lastDuck=-1;return;}
  let voice=0;
  for(const t of rows){
   if(!['picture','dialogue'].includes(t.role)||!M.cameraSound(seq.data.angles,t.id)||t.mute||solo&&!t.solo)continue;
   for(const c of trackWindow(t,frame,frame+1)){
    const a=media(c);
    if(c.mute||c.reverse||c.speed===0||!a?.audio?.length)continue;
    const peaks=cache(a)['peaks'+(c.audioTrack||0)];
    if(!peaks?.length)continue;
    const index=M.clamp(Math.floor(M.sourceAt(c,frame,seq.fps)*peaks.length/a.duration),0,peaks.length-1);
    const peak=M.voicePeak(peaks[index],a.audio[c.audioTrack||0]?.channels);
    voice+=peak*M.previewGain(c,t,frame-c.at);
   }
  }
  const step=lastDuck<0?1/seq.fps:Math.abs(lastDuck-frame)/seq.fps;
  duck=M.duckGain(duck,voice,step);lastDuck=frame;
 }
 function volume(c,t,local){
  const master=Math.pow(10,(seq.data.master||0)/20);
  return M.clamp(M.previewGain(c,t,local)*(t.role==='music'?duck:1)*master,0,1);
 }
 function syncLayer(info,c,t,frame,sound){
  const p=info.player;
  if(!p)return;
  const speed=c.speed??1,moving=playing&&speed>0&&!c.reverse&&ratePlay>0&&!preview;
  const sourceTime=M.sourceAt(c,frame,seq.fps);
  const when=c.kind==='video'&&!moving?M.previewTime(media(c),sourceTime):sourceTime;
  p.muted=!(audible&&sound&&moving&&p.readyState>=2&&(!c.audioTrack||p.audioTracks));
  if(!p.muted)p.volume=volume(c,t,frame-c.at);
  if(c.audioTrack&&p.audioTracks){
   for(let i=0;i<p.audioTracks.length;i++)p.audioTracks[i].enabled=i===c.audioTrack;
  }
  if(!moving&&!p.paused)p.pause();
  if(p.readyState<1)return;
  const target=Math.max(0,Math.min(when,Number.isFinite(p.duration)?Math.max(0,p.duration-.0001):when));
  if(Math.abs(p.currentTime-target)>(moving&&!p.paused?.088:.0005)&&(!p.seeking||!moving))p.currentTime=target;
  if(moving){
   const pitch=M.clamp(speed*ratePlay,.25,4);
   if(p.playbackRate!==pitch)p.playbackRate=pitch;
   if(p.paused&&!info.starting){
    info.starting=true;
    p.play().catch(e=>{if(e.name!=='AbortError')info.issue='Choose Play to resume the clip.';}).finally(()=>info.starting=false);
   }
  }
 }
 // During a gesture the committed interval index is intentionally stable.
 // Scan the transient placements once and group only the current frame.
 // This also follows a drag between tracks before pointer release.
 function gestureFrame(clips,frame){
  const active=new Map();
  for(const c of clips){
   if(c.at>frame||c.at+c.n<=frame)continue;
   if(!active.has(c.track))active.set(c.track,[]);
   active.get(c.track).push(c);
  }
  for(const items of active.values())if(items.length>1)items.sort((a,b)=>a.at-b.at);
  return active;
 }
 function showPicture(){
  if(!active()||!plane||preview)return;
  const frame=Math.min(seq.at,Math.max(0,duration()-1));
  const solo=rows.some(t=>t.solo),seen=new Set();
  const width=plane.clientWidth;
  if(!width)return;
  sidechain(frame,solo);
  let z=0,notice='';
  const draft=seq.busy?gestureFrame(seq.data.clips,frame):null;
  for(const t of rows){
   for(const c of (draft?draft.get(t.id)||[]:trackWindow(t,frame,frame+1))){
    if(c.at>frame||M.end(c)<=frame)continue;
    const picture=visual(c)&&!c.hidden&&!t.hidden&&M.cameraPicture(seq.data.angles,t.id,frame);
    const a=media(c);
    // A frame can be drawn while another project opens and its media replaces this one.
    if(!a&&sourceKind(c))continue;
    const sound=!!a?.audio?.length&&!c.mute&&!t.mute&&(!solo||t.solo)&&c.speed!==0&&M.cameraSound(seq.data.angles,t.id);
    if(!picture&&!sound)continue;
    if(seen.size>=16){notice='More than 16 layers are active. Hide unused media for preview.';break;}
    seen.add(c.id);
    const item=pool.get(c.id);
    if(item&&(item.path!==a?.path||item.size!==a?.size||item.modified!==a?.modified||item.kind!==c.kind||item.offline!==!!a?.offline))release(c.id);
    const view=pool.get(c.id)||layer(c);
    view.seen=performance.now();
    if(picture)placeLayer(view,c,frame,++z);else view.wrap.hidden=true;
    syncLayer(view,c,t,frame,sound);
    if(view.issue)notice=view.issue;
    else if(c.key||c.sharpen||c.speech||c.gate||c.pan||t.pan||c.reverse||c.audioTrack||c.speed>4||seq.data.duck||
       sound&&M.previewGain(c,t,frame-c.at)*Math.pow(10,(seq.data.master||0)/20)>1)
     notice=notice||'Render a preview to check keying, audio effects and the final mix.';
   }
  }
  for(const [key,info] of pool)if(!seen.has(key)){
   info.wrap.hidden=true;
   if(info.player&&!info.player.paused)info.player.pause();
   if(pool.size>12||performance.now()-info.seen>4000)release(key);
  }
  warning(notice);showSelection(seq.clip,frame);updateAngles();team?.pictured(frame);
 }
 function inlineText(key){
  finishTitle();
  const c=getClip(key);
  if(!c||!['title','caption'].includes(c.kind))return;
  if(getTrack(c.track)?.locked)return properties(key);
  const busy=team?.typist(key);
  if(busy)return signal(busy+' is typing in this text.');
  if(seq.at<c.at||seq.at>=M.end(c))showAt(c.at,true);
  selectClip(key);
  const text=pool.get(key)?.content;
  if(!text)return properties(key);
  const owner=seq;
  pause();
  text.contentEditable='plaintext-only';
  text.setAttribute('spellcheck','true');text.tabIndex=0;text.focus({preventScroll:true});
  const selection=window.getSelection(),range=document.createRange();range.selectNodeContents(text);
  selection.removeAllRanges();selection.addRange(range);
  const current={finish,key};
  inlineDraft=current;team?.moved(true);
  function finish(cancel=false){
   if(current!==inlineDraft)return;
   const value=M.clean(text.innerText,4096).trim();
   if(!cancel&&value&&value!==c.text){
    const selected=getClip(key);
    M.require(seq===owner&&selected&&selected.text===c.text,'The title changed. Press Escape to keep the other edit.');
    M.require(!getTrack(selected.track)?.locked,'Unlock this track before saving the title.');
    edit('Edit title',d=>M.patchClip(d,key,{text:value,...toolHost?.resized(c,value)}));
   }
   inlineDraft=null;team?.moved(true);
   text.onblur=text.onkeydown=null;text.contentEditable='false';text.removeAttribute('tabindex');
   text.textContent=getClip(key)?.text||c.text;
   showPicture();
  }
  text.onkeydown=safe(e=>{
   e.stopPropagation();
   if(e.isComposing)return;
   if(e.key==='Escape'||e.key==='Enter'&&!e.shiftKey){e.preventDefault();finish(e.key==='Escape');text.blur();}
  });
  text.onblur=safe(()=>finish());
 }
 function pictureStart(e){
  if(e.button!==0||preview||e.target.closest('[contenteditable="plaintext-only"]'))return;
  const layer=e.target.closest('[data-layer]'),edge=e.target.closest('.movie-bounds [data-side]');
  const id=layer?.dataset.layer||edge?.parentElement.dataset.owner;
  if(!id){selectClip(null);return;}
  const c=getClip(id);if(!c)return;
  e.preventDefault();pause();selectClip(id);
  if(getTrack(c.track)?.locked||team?.looking())return;
  const bounds=plane.getBoundingClientRect(),g=M.geometry(seq.data,c,seq.at);
  layerDrag={id,c,g,x:e.clientX,y:e.clientY,scale:seq.data.width/bounds.width,side:edge?.dataset.side,started:false,pointer:e.pointerId};
 }
 function pictureMove(e){
  if(!layerDrag||e.pointerId!==layerDrag.pointer)return;
  const {c,g,x,y,scale,side}=layerDrag,dx=Math.round((e.clientX-x)*scale),dy=Math.round((e.clientY-y)*scale);
  if(!layerDrag.started){
   if(Math.hypot(e.clientX-x,e.clientY-y)<3)return;
   plane.setPointerCapture(e.pointerId);
   seq.begin(side?'Resize layer':'Move layer');layerDrag.started=true;
  }
  const pos={x:g.x,y:g.y,w:g.w,h:g.h};
  if(side){
   const left=side.includes('w'),top=side.includes('n');
   pos.w=M.clamp(g.w+dx*(left?-1:1),8,16384);
   pos.h=M.clamp(g.h+dy*(top?-1:1),8,16384);
   if(e.shiftKey)pos.h=Math.round(pos.w*g.h/g.w);
   if(left)pos.x=g.x+g.w-pos.w;
   if(top)pos.y=g.y+g.h-pos.h;
  }else{
   pos.x+=dx;pos.y+=dy;
   if(snap&&!e.altKey)for(const [key,size,total] of [['x',g.w,seq.data.width],['y',g.h,seq.data.height]]){
    const target=[0,(total-size)/2,total-size].find(v=>Math.abs(pos[key]-v)<7*scale);
    if(target!=null)pos[key]=target;
   }
  }
  try{
   seq.drag(d=>{
    M.patchClip(d,c.id,pos);
    for(const key of ['x','y'])if(c.keys?.[key]?.length)M.addKey(d,c.id,key,seq.at,pos[key]);
   });
   showPicture();
  }catch(e){finishPicture(false);signal(e);}
 }
 function finishPicture(keep=true){
  const pending=layerDrag;layerDrag=null;
  if(pending&&plane.hasPointerCapture(pending.pointer))plane.releasePointerCapture(pending.pointer);
  if(pending?.started){
   try{if(seq.finish(keep))remember();}catch(e){signal(e);}refresh(false);
  }
 }
 function currentRange(){return hasRange()?[doc.first,doc.last]:[0,duration()];}
 function mark(which){
  if(!duration())return;
  if(which==='first'){doc.first=Math.min(duration()-1,seq.at);if(!doc.last||doc.last<=doc.first)doc.last=duration();}
  else if(which==='last'){doc.last=Math.min(duration(),Math.max(1,seq.at));if(!doc.first||doc.first>=doc.last)doc.first=0;}
  else doc.first=doc.last=null;
  remember();drawTracks();controlsState();
 }
 function pause(){
  if(playing&&active())schedule();
  playing=false;audition=null;cancelAnimationFrame(raf);raf=0;duck=1;lastDuck=-1;
  for(const item of pool.values())item.player?.pause();
  if(controls.Play)playIcon();
 }
 function playIcon(){
  const text=playing?'Pause':'Play';
  if(controls.Play.dataset.label===text)return;
  controls.Play.dataset.label=text;
  keyTitles();
  controls.Play.replaceChildren(icon(playing?'pause':'play'));
 }
 function tick(now){
  if(!playing)return;
  if(!active()||document.hidden){pause();return;}
  const [a,b]=loop&&!audition?currentRange():[0,duration()];
  let next=wallFrame+Math.trunc((now-wallTime)*seq.fps/1000*ratePlay);
  if(audition&&next>=audition.stop){next=audition.back??audition.stop;pause();}
  if(audition&&next>=audition.lo&&next<audition.hi&&!audition.overlap){wallFrame=next=audition.hi;wallTime=now;}
  if(next>=b||next<a){
   if(loop){wallFrame=next=ratePlay>0?a:b-1;wallTime=now;}
   else{pause();next=M.clamp(next,a,b);}
  }
  if(next!==seq.at){seq.at=next;drawCursor(true);showPicture();}
  if(playing)raf=requestAnimationFrame(tick);
 }
 function play(speed=1){
  if(preview){const p=preview.player;if(!p||preview.still)return;if(p.paused)p.play().catch(signal);else p.pause();return;}
  if(playing&&ratePlay===speed){pause();return;}
  if(!duration())return;
  const [a,b]=loop&&!audition?currentRange():[0,duration()];
  if(seq.at<a||seq.at>=b||speed<0&&seq.at<=a)seq.at=speed<0?b-1:a;
  ratePlay=speed;wallTime=performance.now();wallFrame=seq.at;playing=true;
  playIcon();showPicture();drawCursor(true);cancelAnimationFrame(raf);raf=requestAnimationFrame(tick);
 }
 function showAt(frame,reveal=false){
  if(!Number.isFinite(frame))return;
  pause();releasePreview();seq.at=M.clamp(frame,0,Math.max(duration(),0));
  drawCursor(reveal);showPicture();controlsState();
 }

 // The Media list always keeps room for one file.
 const tallest=()=>Math.max(143,Math.min(root.clientHeight*.66,root.clientHeight-43-(binOpen&&!cramped?188:0)));
 function layout(){
  if(!active()||!root.clientWidth)return;
  root.style.setProperty('--movie-height',px(M.clamp(timelineHeight,143,tallest())));
  const ratio=seq.data.width/seq.data.height;
  const height=Math.max(1,Math.min(canvas.clientHeight,canvas.clientWidth/ratio));
  plane.style.width=px(height*ratio);plane.style.height=px(height);
  plane.style.backgroundColor=seq.data.background||'#000';
  plane.classList.toggle('movie-grid',guide&&!playing);
  const room=Math.max(96,rail.clientWidth-leftPad()-44);
  scale=doc.zoom||room/Math.max(1,duration()||seq.fps*10);
 }
 function leftPad(){return rail.clientWidth<780?126:174;}
 function fitTimeline(){doc.zoom=0;if(rail)rail.scrollLeft=0;layout();drawTracks();showPicture();}
 function frameToX(frame){return leftPad()+frame*scale;}
 function xToFrame(x){
  const r=rail.getBoundingClientRect();
  return Math.round((x-r.x-leftPad()+rail.scrollLeft)/scale);
 }
 function zoom(factor,localX){
  const base=localX??M.clamp(seq.at*scale-rail.scrollLeft,0,rail.clientWidth-leftPad());
  const before=(base+rail.scrollLeft)/scale;
  doc.zoom=M.clamp(scale*factor,Math.max(.0001,(rail.clientWidth-leftPad()-90)/Math.max(1,duration()||900)),Math.max(60,scale===doc.zoom?60:scale));
  layout();drawTracks();rail.scrollLeft=Math.max(0,before*scale-base);drawCursor();
 }
 function schedule(){
  if(frameRequest)return;
  frameRequest=requestAnimationFrame(()=>{frameRequest=0;if(active()){layout();drawTracks();showPicture();}});
 }
 function viewRange(){
  return [Math.max(0,Math.floor((rail.scrollLeft-240)/scale)),Math.ceil((rail.scrollLeft+rail.clientWidth+240)/scale)];
 }
 function trackWindow(t,first,last){
  const list=t.clips;
  let lo=0,hi=list.length;
  while(lo<hi){const m=(lo+hi)>>1;if(list[m].at<last)lo=m+1;else hi=m;}
  const result=[];
  for(let i=lo-1;i>=0&&(t.latest?.[i]??Infinity)>first;i--)if(M.end(list[i])>first)result.push(list[i]);
  return result.reverse();
 }
 function rulerStep(){
  const min=78/scale;
  if(min<seq.fps*.8)return [1,2,5,10,15,20,30,60,120].find(x=>x>=min)||60;
  return Math.round(seq.fps*([1,2,5,10,15,30,60,120,300,600,1200,1800,3600,7200,14400,21600,43200].find(s=>s*seq.fps>=min)||43200));
 }
 function drawRuler(first,last){
  const frag=document.createDocumentFragment();
  const step=rulerStep(),start=Math.max(0,Math.floor(first/step)*step),width=parseFloat(clips.style.width);
  const visible=(seq.data.markers||[]).filter(m=>m.at>=first&&m.at<=last&&frameToX(m.at)<width-10);
  const cuts=(seq.data.angles?.cuts||[]).filter(m=>m.at>0&&m.at>=first&&m.at<=last&&frameToX(m.at)<width-10);
  const marks=visible.concat(cuts).map(m=>frameToX(m.at));
  for(let i=start;i<last+step;i+=step){
   const x=frameToX(i);
   const text=(step<seq.fps?clock(i):clock(i).replace(/:\d+$/,'')).replace(/^00:/,'');
   const needed=7*text.length+7;
   if(x+needed>=width||marks.some(pos=>x-12<=pos&&x+needed+7>=pos))continue;
   const elabel=el('span','movie-tick',text);
   elabel.style.left=px(x);frag.append(elabel);
  }
  for(const marker of visible){
   const mark=btn(marker.name+' · '+clock(marker.at),'mark',e=>{const from=e.currentTarget;showAt(marker.at,true);markerPanel(marker,from);},'','movie-mark');
   mark.style.left=px(frameToX(marker.at));frag.append(mark);
  }
  for(const cut of cuts){
   const mark=btn(getTrack(cut.track).name+' · '+clock(cut.at),'video',e=>angleMenu(e,cut.at),'','movie-mark movie-camera-mark');
   mark.style.left=px(frameToX(cut.at));frag.append(mark);
  }
  const head=el('div','movie-track-heading movie-ruler-cap');
  if(!inProgram())head.append(btn('Add track','new',e=>trackMenu(e), 'Track'));
  head.append(btn('Set timeline options','controls',documentOptions));
  ruler.style.setProperty('--tick',px(step*scale/5));
  ruler.style.backgroundPositionX=px(leftPad());ruler.replaceChildren(...[frag,head]);
 }
 function trackHeading(t){
  const header=el('div','movie-track-heading');header.dataset.track=t.id;
  const name=btn(t.name+' settings',null,()=>trackOptions(t.id),t.name,'movie-track-name');
  const sound=['dialogue','sound','music'].includes(t.role);
  const flag=sound?btn((t.mute?'Enable ':'Mute ')+t.name,t.mute?'mute':'sound',()=>patchTrack(t.id,{mute:!t.mute})):
                    btn((t.hidden?'Show ':'Hide ')+t.name,t.hidden?'hide':'eye',()=>patchTrack(t.id,{hidden:!t.hidden}));
  const lock=btn((t.locked?'Unlock ':'Lock ')+t.name,t.locked?'lock':'unlock',()=>patchTrack(t.id,{locked:!t.locked}));
  if(inProgram()){flag.hidden=true;lock.disabled=true;lock.title='Locked reference';attr(lock,'aria-label',lock.title);}
  header.append(name,toggle(flag,sound?!!t.mute:!!t.hidden),toggle(lock,t.locked));
  header.oncontextmenu=e=>{e.preventDefault();e.stopPropagation();trackMenu(e,t.id);};return header;
 }
 // Small previews are disposable, never serialized in the production. Requests
 // are assembled from the current viewport after a period without scrolling.
 const tiles=new Map(),stripRequests=new Map();
 let stripTimer=0,buildingStrip=false,fetchDelay=0;
 const available=()=>active()&&!document.hidden&&!playing&&!seq.busy&&!pending&&!drag&&!layerDrag&&!preview&&
    !state.streaming&&!state.studio?.recording?.active&&!state.studio?.replay_buffer?.active;
 const sampleTag=(a,at)=>extras.ticket(a)+'/'+at.toFixed(6);
 function sampleRow(c,a,width,first,last,item){
  if(!filmstrip||!validPath(a)||c.kind!=='video'||width<165||c.n===1)return false;
  const count=Math.max(2,Math.ceil(width/86)),stride=width/count;
  const firstTile=Math.max(0,Math.floor((first-c.at)*scale/stride));
  const lastTile=Math.min(count,Math.ceil((last-c.at)*scale/stride));
  if(lastTile<=firstTile)return false;
  const strip=el('span','movie-filmstrip');
  let loaded=false;
  for(let i=firstTile;i<lastTile&&i<firstTile+96;i++){
   const local=Math.max(0,Math.min(c.n-1,Math.floor(i*c.n/count)));
   const at=M.sourceAt(c,c.at+local,seq.fps);
   const tag=sampleTag(a,at);
   const src=tiles.get(tag);
   if(src){
    const img=el('img');img.alt='';img.draggable=false;img.src=src;
    img.style.left=px(i*stride);img.style.width=px(stride+.25);
    strip.append(img);loaded=true;
   }else if(src==null&&!stripRequests.has(tag)&&stripRequests.size<160){
    stripRequests.set(tag,{a,at,tag});
   }
  }
  if(!loaded)return false;
  item.append(strip);item.classList.add('with-strip');
  return true;
 }
 function requestStrip(){
  clearTimeout(stripTimer);
  if((!filmstrip&&!angleMode)||buildingStrip||!stripRequests.size||!active())return;
  stripTimer=setTimeout(buildStrip,210);
 }
 async function buildStrip(){
  if(buildingStrip||(!filmstrip&&!angleMode)||!stripRequests.size||!active())return;
  if(!available()||readingStill||waitingStill()||activeChecks.size){stripTimer=setTimeout(buildStrip,900);return;}
  const asset=stripRequests.values().next().value.a,serial=epoch;
  const budget=asset.width*asset.height<=1280*720?16:8;
  const list=[...stripRequests.values()].filter(s=>s.a.id===asset.id).slice(0,budget);
  if(asset.path!==assets.get(asset.id)?.path)return;
  buildingStrip=true;
  try{
   const result=await call('strip',{entry:{...entry(asset),positions:list.map(s=>s.at)}});
   if(epoch!==serial||assets.get(asset.id)?.path!==asset.path)return;
   for(const [index,part] of list.entries()){
    tiles.set(part.tag,result.samples?.[index]||'');
    if(tiles.size>320)tiles.delete(tiles.keys().next().value);
   }
  }catch{
   if(epoch===serial)for(const part of list)tiles.set(part.tag,'');
  }finally{
   buildingStrip=false;
   if(epoch===serial&&available())drawTracks();
   else requestStrip();
  }
 }
 function waveform(c,a,first,last,totalPx,container){
  if(!a?.audio?.length||!validPath(a)||totalPx<25||c.mute)return;
  const index=c.audioTrack||0,peaks=cache(a)['peaks'+index];if(!peaks){loadExtra(a,true,index);return;}
  if(!peaks.length)return;
  const x=Math.max(first,c.at),n=Math.min(last,M.end(c))-x;
  const width=Math.ceil(n*scale),height=c.kind==='audio'?22:10;
  if(width<2)return;
  const track=getTrack(c.track)||{};
  const plot=el('canvas','movie-wave');
  const factor=Math.min(2,devicePixelRatio||1);
  plot.width=Math.min(8192,Math.ceil(width*factor));plot.height=height*factor;
  plot.style.left=px((x-c.at)*scale);plot.style.width=px(width);plot.style.height=px(height);
  const ctx=plot.getContext('2d');
  ctx.fillStyle='rgba(255,255,255,.65)';
  const center=plot.height/2;
  for(let col=0;col<plot.width;col+=2){
   const f=x+col/plot.width*n;
   const pos=Math.floor(M.sourceAt(c,f,seq.fps)/a.duration*peaks.length);
   const gain=M.previewGain(c,track,f-c.at);
   const peak=M.clamp(((peaks[M.clamp(pos,0,peaks.length-1)]||0)/255)**2*gain,0,1);
   const h=Math.max(1,Math.round(peak*center));ctx.fillRect(col,center-h,1,2*h);
  }
  container.append(plot);
 }
 function block(c,t,first,last){
  const a=media(c),width=Math.max(3,c.n*scale);
  const item=el('button','movie-block');
  item.dataset.item=c.id;item.dataset.kind=c.kind;item.dataset.role=t.role;
  item.style.left=px(frameToX(c.at));item.style.width=px(width);
  const name=title(c);
  item.type='button';attr(item,'aria-label',name+' · '+clock(c.at)+' – '+clock(M.end(c)));item.title=name+' · '+clock(c.n);
  item.tabIndex=seq.selected===c.id?0:-1;toggle(item,selection.has(c.id));
  item.classList.toggle('faint',!!(a?.offline||t.hidden||c.hidden||(c.kind==='audio'&&(t.mute||c.mute))));
  item.classList.toggle('locked',!!t.locked);
  item.classList.toggle('offline',!!a?.offline);
  if(width>16){
   const header=el('div','movie-block-name');
   if(c.group||c.animation)header.append(icon('link'));
   if(a?.offline)header.append(icon('hide'));
   if(c.kind!=='audio'&&c.mute&&a?.audio?.length)header.append(icon('mute'));
   if(c.speed!=null&&c.speed!==1)header.append(el('span','',c.speed?c.speed+'×':'Hold'));
   header.append(el('span','',name));
   const art=a&&cache(a).thumb;
   const strip=sampleRow(c,a,width,first,last,item);
   if(!strip&&art&&width>80){
    const img=el('img','movie-film');img.alt='';img.draggable=false;img.src=art;
    item.append(img);item.classList.add('with-poster');
   }
   item.append(header);waveform(c,a,first,last,width,item);
   for(const k of ['fadeIn','fadeOut']){
    if(c[k]){
     const flag=el('span','movie-fade '+k);flag.style.width=px(scale*c[k]);item.append(flag);
    }
   }
   const marks=new Set(Object.values(c.keys||{}).flatMap(keys=>keys.map(k=>k.frame)));
   for(const f of marks)if(f*scale<width){
    const mark=el('span','movie-key');mark.style.left=px(f*scale);item.append(mark);
   }
   for(const m of toolHost?.marks(c)||[]){
    const x=frameToX(m.at+c.at)-frameToX(c.at),mark=el('span','tool-mark'+(m.sure?'':' maybe')+(m.on?' on':''));
    if(c.at+m.at<first||c.at+m.at>last)continue;
    mark.dataset.cut=m.index;mark.style.left=px(x);item.append(mark);
   }
   angleMask(c,first,last,item);
   if(!t.locked&&width>=11)for(const edge of ['left','right']){
    const handle=el('span','movie-edge');handle.dataset.edge=edge;item.append(handle);
   }
  }
  item.onkeydown=e=>{if(e.key==='Enter'){e.preventDefault();properties(c.id);}};
  return item;
 }
 // The stretch a camera missed. It opens the same detail as Take details.
 function drawGaps(lane,t,first,last){
  if(!t.captureSource||ordered.find(row=>row.captureSource===t.captureSource)!==t)return;
  for(const item of issues())if(item.gap&&item.source===t.captureSource)for(const p of item.places){
   if(p.until<first||p.at>last)continue;
   const gap=btn(item.name+' · '+item.reason+' '+stretch(p),null,()=>capturePanel(0,item.index),'','movie-gap');
   gap.tabIndex=-1;gap.style.left=px(frameToX(p.at));gap.style.width=px(Math.max(3,(p.until-p.at)*scale));
   lane.append(gap);
  }
 }
 function drawTracks(){
  if(!active()||!rail.clientWidth||drag?.active)return;
  stripRequests.clear();updateAngles(true);
  const [first,last]=viewRange(),pad=leftPad();
  const w=Math.max(rail.clientWidth-1,frameToX(duration())+35);
  rail.style.setProperty('--label-col',px(pad));
  clips.style.width=px(w);
  drawRuler(first,last);
  const existing=clips.querySelector('.movie-lanes');
  const lanes=el('div','movie-lanes');
  const top=rail.scrollTop,bottom=rail.scrollTop+rail.clientHeight;
  for(const [index,t] of ordered.entries()){
   const lane=el('div','movie-lane');
   if(t.compound){drawNest(lane,t.compound,first,last);lanes.append(lane);continue;}
   lane.dataset.track=t.id;lane.dataset.role=t.role;
   lane.classList.toggle('track-muted',!!(t.hidden||t.mute));
   if(index*46+100>top&&index*46<bottom+60){
    lane.append(trackHeading(t));
    drawGaps(lane,t,first,last);
    for(const c of trackWindow(t,first,last))lane.append(block(c,t,first,last));
   }
   lanes.append(lane);
  }
  // Redrawing must not drop the keyboard from the clip a person is on.
  const was=existing?.contains(document.activeElement)?document.activeElement:null,held=was?.dataset.item,lane=was?.closest('.movie-lane')?.dataset.track;
  const others=n=>[...n?.querySelectorAll('button:not([data-item])')||[]],nth=lane&&!held?others(was.closest('.movie-lane')).indexOf(was):-1;
  if(existing)existing.replaceWith(lanes);else clips.append(lanes);
  if(was)(held&&lanes.querySelector('[data-item="'+held+'"]')||nth>=0&&others(lanes.querySelector('[data-track="'+lane+'"]'))[nth]||rail).focus({preventScroll:true});
  rangeHover.hidden=!hasRange();
  if(hasRange()){rangeHover.style.left=px(frameToX(doc.first));rangeHover.style.width=px((doc.last-doc.first)*scale);}
  drawCursor();requestStrip();team?.drawn();
 }
 function drawCursor(follow=false){
  if(!active()||!rail)return;
  if(follow){
   const x=seq.at*scale,left=rail.scrollLeft,w=rail.clientWidth-leftPad();
   if(x<left||x>left+w-2)rail.scrollLeft=Math.max(0,x-w*.25);
  }
  const pos=frameToX(seq.at);
  playhead.style.left=px(pos);playhead.hidden=pos-rail.scrollLeft<leftPad()-1;
  controls.Time.querySelector('span').textContent=clock(seq.at);
  controls.Time.title='Go to time · '+clock(seq.at);
  controls.Total.textContent=clock(duration());
  team?.moved();
 }
 function controlsState(){
  if(!active())return;
  const c=seq.clip,t=c&&getTrack(c.track);
  const enable=!!c&&!t?.locked;
  controls.Remove.disabled=!enable;controls.Split.disabled=!duration();controls.Play.disabled=!duration();
  controls.Undo.disabled=!seq.undoLabel;controls.Redo.disabled=!seq.redoLabel;
  controls.Undo.title=seq.undoLabel?'Undo '+seq.undoLabel:'Undo';
  controls.Redo.title=seq.redoLabel?'Redo '+seq.redoLabel:'Redo';
  controls.Props.disabled=!c;controls.Proof.disabled=!duration();controls.Marker.disabled=!duration();
  const ref=inProgram();
  controls.Transfer.disabled=!duration();controls.Cuts.hidden=controls.Captions.hidden=!toolHost||ref;
  controls.Cuts.disabled=!toolHost?.canCut();controls.Captions.disabled=!toolHost?.canCaption();
  root.classList.toggle('movie-reference',ref);
  const pair=captureInfo()&&M.isoMatch(all,captureInfo().id,ref?'layers':'program');
  controls.View.hidden=!pair;controls.Insert.hidden=ref;
  toggle(controls.Layers,!ref);toggle(controls.Program,ref);
  if(ref){controls.Split.disabled=true;controls.Marker.disabled=true;}
  toggle(controls.Snap,snap);toggle(controls.Loop,loop);toggle(controls.Blade,blade);
  toggle(controls.Guide,guide);toggle(controls.In,doc.first!=null);toggle(controls.Out,doc.last!=null);
  controls.Sound.replaceChildren(icon(audible?'sound':'mute'));toggle(controls.Sound,!audible);
  controls.Sound.title=audible?'Mute movie preview':'Hear movie preview';
  controls.Sound.setAttribute('aria-label',controls.Sound.title);
  root.classList.toggle('movie-blade',blade);playIcon();team?.moved();
 }
 function snapPoint(at,e,d,adjustEnd=false){
  if(!snap||e.altKey)return at;
  const threshold=7/scale;
  let best=at,nearest=threshold;
  for(const f of d.snaps){
   if(Math.abs(f-at)<nearest){best=f;nearest=Math.abs(f-at);}
   if(adjustEnd&&Math.abs(f-at-d.c.n)<nearest){best=f-d.c.n;nearest=Math.abs(f-at-d.c.n);}
  }
  return best;
 }
 const snapsFor=(c,d=seq.data)=>[0,seq.at,...d.clips.filter(v=>v.id!==c.id).flatMap(v=>[v.at,M.end(v)]),...(d.markers||[]).map(m=>m.at)];
 function timeStart(e){
  if(e.button!==0||e.target.closest('.movie-track-heading,.movie-mark,.movie-gap'))return;
  pause();menuClose();rail.focus({preventScroll:true});
  const nest=e.target.closest('[data-nest]');if(nest)return startNest(e,nest);
  const item=e.target.closest('[data-item]'),first=M.clamp(xToFrame(e.clientX),0,duration());
  if(e.target.closest('#movieRuler')||!item){
   showAt(first);if(!item&&!e.target.closest('#movieRuler'))selectClip(null);
   drag={type:'scrub',pointer:e.pointerId};rail.setPointerCapture(e.pointerId);
   e.preventDefault();return;
  }
  const c=getClip(item.dataset.item);if(!c)return;
  if(e.target.dataset.cut){e.preventDefault();toolHost.mark(Number(e.target.dataset.cut));return;}
  if(blade&&!e.shiftKey){selectClip(c.id);showAt(first);return safe(split)();}
  const many=!e.target.dataset.edge&&(e.shiftKey||e.ctrlKey||e.metaKey);
  selectClip(c.id,many);
  if(many||getTrack(c.track).locked||team?.looking())return;
  const edge=e.target.dataset.edge;
  const snaps=snapsFor(c);
  const intent=e.altKey&&edge?'roll':e.shiftKey&&edge?'ripple':edge?'trim':'move';
  drag={type:intent,pointer:e.pointerId,c,first:xToFrame(e.clientX),screen:e.clientX,edge,snaps,active:false,item};
  // Defer pointer capture until a drag starts. A tap or double-click must
  // finish on the clip itself, so the native click target stays intact.
  e.preventDefault();
 }
 function timeMove(e){
  const d=drag;if(!d||e.pointerId!==d.pointer)return;
  d.last=e;
  if(d.type==='scrub'){showAt(xToFrame(e.clientX));return;}
  if(!d.active){
   if(Math.abs(e.clientX-d.screen)<3)return;
   if(!rail.hasPointerCapture(e.pointerId))rail.setPointerCapture(e.pointerId);
   seq.begin(d.type==='nest'?'Move nested movie':d.edge?'Trim clip':'Move clip');d.active=true;
   d.item.classList.add('being-dragged');
  }
  const c=d.c,delta=xToFrame(e.clientX)-d.first;
  const dest=document.elementFromPoint(e.clientX,e.clientY)?.closest('.movie-lane')?.dataset.track;
  const target=dest&&getTrack(dest)&&!getTrack(dest).locked?dest:c.track;
  let begin=c.at,finish=M.end(c);
  if(d.edge==='left')begin=M.clamp(snapPoint(c.at+delta,e,d),0,finish-1);
  else if(d.edge==='right')finish=Math.max(begin+1,snapPoint(finish+delta,e,d));
  else {begin=Math.max(0,snapPoint(c.at+delta,e,d,true));finish=begin+c.n;}
  try{
   seq.drag(data=>{
    if(d.type==='nest')M.moveNest(data,c.id,begin);
    else if(d.edge)M.trim(data,c.id,begin,finish,d.type);
    else M.move(data,c.id,begin,target);
   });
   const actual=d.type==='nest'?nestedGroup(c.id):getClip(c.id);
   d.invalid='';d.item.style.left=px(frameToX(actual.at));d.item.style.width=px(Math.max(3,actual.n*scale));
   if(!d.edge&&d.type!=='nest'&&actual.track!==d.item.parentElement.dataset.track)clips.querySelector('.movie-lane[data-track="'+actual.track+'"]')?.append(d.item);
   const focus=M.clamp(d.edge==='right'?M.end(actual)-1:actual.at,0,Math.max(0,duration()-1));
   seq.at=focus;drawCursor();showPicture();info(clock(actual.at)+' – '+clock(M.end(actual)));team?.moved();
  }catch(error){d.invalid=error.message||String(error);info(d.invalid);}
 }
 function timeEnd(keep=true){
  if(!drag)return;
  const d=drag;drag=null;
  if(rail.hasPointerCapture(d.pointer))rail.releasePointerCapture(d.pointer);
  info('');
  if(!d.active&&d.type==='nest'&&keep){nestOptions(d.c.id);return;}
  if(d.active){
   try{if(seq.finish(keep&&!d.invalid))remember();if(d.invalid&&keep)signal(d.invalid);}catch(e){signal(e);}
   refresh();
  }
 }
 function startAssetDrag(e,a){
  if(e.button!==0)return;
  const b=e.currentTarget,startX=e.clientX,startY=e.clientY;
  let floating;
  function move(event){
   if(!floating&&Math.hypot(event.clientX-startX,event.clientY-startY)>5){
    floating=el('div','movie-carry',a.name);document.body.append(floating);
   }
   if(!floating)return;
   floating.style.transform='translate('+px(event.clientX+12)+','+px(event.clientY+12)+')';
   const dest=document.elementFromPoint(event.clientX,event.clientY)?.closest('.movie-lane');
   for(const lane of clips.querySelectorAll('.movie-lane'))lane.classList.toggle('drop-here',lane===dest);
  }
  function up(event){
   window.removeEventListener('pointermove',move,true);window.removeEventListener('pointerup',up,true);
   window.removeEventListener('pointercancel',up,true);
   if(!floating)return;
   floating.remove();for(const lane of clips.querySelectorAll('.drop-here'))lane.classList.remove('drop-here');
   const ignore=e=>{e.stopImmediatePropagation();e.preventDefault();};
   b.addEventListener('click',ignore,{capture:true,once:true});setTimeout(()=>b.removeEventListener('click',ignore,true),0);
   if(event.type==='pointercancel')return;
   const hit=document.elementFromPoint(event.clientX,event.clientY);
   const dest=hit?.closest('.movie-lane')?.dataset.track;
   if(dest)safe(()=>placeAsset(a,'add',Math.max(0,xToFrame(event.clientX)),dest))();
   else if(hit?.closest('#movieCanvas'))safe(()=>placeAsset(a,'add',seq.at))();
  }
  window.addEventListener('pointermove',move,true);window.addEventListener('pointerup',up,true);window.addEventListener('pointercancel',up,true);
 }

 function menuClose(){
  if(menuBox){openAt.drop(menuBox);menuBox.remove();menuBox=null;}
 }
 function menu(event,choices,label='Movie tools'){
  menuClose();closeContext();
  const origin=event?.currentTarget||document.activeElement;
  const menu=el('section','movie-menu');menuBox=menu;
  attr(menu,'aria-label',label);attr(menu,'role','menu');
  for(const item of choices.filter(x=>x!==false&&x!=null)){
   if(item==='-'){menu.append(el('hr'));continue;}
   const [title,art,fn,kbd]=item;
   const control=btn(title,art,()=>{menuClose();return fn();},title,'movie-command');
   if(kbd)control.append(el('kbd','',kbd));
   attr(control,'role','menuitem');control.tabIndex=-1;menu.append(control);
  }
  document.body.append(menu);
  const shut=back=>{menuClose();if(back)origin?.focus?.({preventScroll:true});};
  openAt.place(menu,{at:event&&!event.type?origin:undefined,home:origin,menu:true,close:shut});
  const buttons=[...menu.querySelectorAll('button')];buttons[0]?.focus({preventScroll:true});
  menu.onkeydown=e=>{
   const i=buttons.indexOf(document.activeElement);
   const index={ArrowDown:(i+1)%buttons.length,ArrowUp:(i-1+buttons.length)%buttons.length,Home:0,End:buttons.length-1}[e.key];
   if(index!=null){buttons[index]?.focus();e.preventDefault();e.stopPropagation();}
   if(e.key==='Escape'||e.key==='Tab'){e.preventDefault();e.stopPropagation();shut(true);}
  };
 }
 function markerPanel(marker,from=controls.Marker){
  const wrap=body();
  const at=marker?.at??seq.at;
  const name=input('Marker name',marker?.name||'Marker '+((seq.data.markers?.length||0)+1),()=>{});
  const save=()=>{
   edit(marker?'Rename marker':'Add marker',d=>{
    const next={id:marker?.id||unique(),at,name:label(name.value.trim()||'Marker')};
    d.markers=[...(d.markers||[]).filter(m=>m.id!==next.id),next].sort((a,b)=>a.at-b.at);
   });answered();
  };
  name.onkeydown=e=>{if(e.key==='Enter'){e.preventDefault();safe(save)();}};
  const actions=row();
  if(marker)actions.append(btn('Remove marker','remove',()=>{edit('Remove marker',d=>{d.markers=d.markers.filter(m=>m.id!==marker.id);});answered();},'Remove'));
  actions.append(btn('Save marker','mark',save,marker?'Rename':'Add marker','commit'));
  wrap.append(name,actions);question(from,(marker?'Marker at ':'New marker at ')+clock(at),wrap);
 }
 function goto(){
  const wrap=body(),time=input('Jump to time',clock(seq.at),()=>{});
  const move=()=>{
   const frame=M.parse(time.value,seq.fps);
   M.require(Number.isFinite(frame)&&frame<=duration(),'Enter a time within the movie.');
   answered();showAt(frame,true);
  };
  time.onkeydown=e=>{if(e.key==='Enter')safe(move)();};
  wrap.append(row(time,btn('Move playhead',null,move,'Go','commit')),el('p','muted','Timecode, seconds or 25f'));
  const marks=el('div','movie-question-marks');
  for(const mark of (seq.data.markers||[]).slice(0,120))marks.append(btn(mark.name,'mark',()=>{answered();showAt(mark.at,true);},clock(mark.at)+'  '+mark.name));
  if(marks.childElementCount)wrap.append(marks);
  question(controls.Time,'Go to time',wrap);
 }
 function split(){
  unlocked();
  const c=seq.clip&&seq.clip.at<seq.at&&M.end(seq.clip)>seq.at?seq.clip:
    seq.data.clips.filter(x=>x.at<seq.at&&M.end(x)>seq.at&&!getTrack(x.track).locked).sort((a,b)=>(b.kind==='video')-(a.kind==='video'))[0];
  M.require(c,'Move the playhead inside a clip to split it.');
  const key=edit('Split clip',d=>M.splitGroup(d,c.id,seq.at));selectClip(key);
 }
 function remove(ripple=false){
  const keys=new Set(selection);
  if(!keys.size&&seq.selected)keys.add(seq.selected);
  if(!keys.size)return;
  closeTool();
  edit(ripple?'Ripple delete':'Remove clip',d=>{
   for(const key of keys)if(M.get(d.clips,key))M.remove(d,key,ripple);
  });
  selectClip(null);showAt(Math.min(seq.at,duration()),true);
 }
 function captureSelection(c=seq.clip){
  M.require(c,'Select the clips to copy.');
  const ids=selection.has(c.id)?selection:[c.id];
  return {from:doc.id,primary:c.id,snapshot:M.captureClips(seq.data,ids)};
 }
 function copySelection(c=seq.clip){
  clipboard=captureSelection(c);
  const count=clipboard.snapshot.clips.length;
  signal(count===1?'Clip copied':count+' clips copied');
 }
 function pasteSelection(bundle=clipboard,at=seq.at,duplicate=false){
  if(!bundle)return;
  const {snapshot,from,primary}=bundle;
  const origin=nestedPage(from),target=doc,serial=epoch;
  M.require(origin,'Return to the production where you copied these clips.');
  const commit=source=>{
   const ids=edit(duplicate?'Duplicate clips':'Paste clips',d=>M.pasteClips(d,snapshot,at,source||d));
   selection.clear();for(const id of ids)selection.add(id);
   seq.selected=ids[snapshot.clips.findIndex(c=>c.id===primary)]||ids[0];
   refresh(false);showAt(seq.clip?.at??at,true);
   return ids;
  };
  if(origin===target)return commit();
  return queueDrop(async()=>{
   if(loading)await loading;
   M.require(target===doc&&!seq.busy,'Return to the destination edit before pasting.');
   const before=seq.mine,source=origin.seq.data,files=new Map(source.assets.map(a=>[a.id,a]));
   const originals=snapshot.refs.map(ref=>files.get(ref.id));
   M.require(originals.every(a=>validPath(a)||a?.away),offlineAdvice(originals,'Relink the copied originals first.'));
   if(!originals.some(validPath))return commit(source);
   pending++;info('Checking copied originals…');
   try{
    const results=await call('link',{entries:originals.filter(validPath).map(entry)});
    M.require(target===doc&&epoch===serial&&before===seq.mine&&(origin.seq.shared||origin.seq.data===source),'The edit changed. Copy and paste the clips again.');
    const checked=new Map(results.entries.map(a=>[a.id,a]));
    const assets=originals.map(a=>{
     if(a.away)return a;
     const record=checked.get(a.id);
     M.require(record?.path&&!record.error&&record.path===a.path&&(!a.size||a.size===record.size)&&
      (!a.modified||Number(a.modified)===Number(record.modified)),'An original changed. Relink it before pasting.');
     return {...a,grant:record.grant||a.grant};
    });
    return commit({assets});
   }finally{pending--;info('');schedule();}
  });
 }
 function duplicate(c=seq.clip){
  if(!c)return;
  const bundle=captureSelection(c);
  return pasteSelection(bundle,bundle.snapshot.last,true);
 }
 function patchTrack(id,p,name='Update track'){return edit(name,d=>M.updateTrack(d,id,p),id+'-'+Object.keys(p)[0],false);}
 function patch(id,p,name='Update clip',merge=true){
  return edit(name,d=>M.patchClip(d,id,p),merge?id+'-'+Object.keys(p)[0]:'',false);
 }
 function assetMenu(e,a){
  if(inProgram())return captureMenu(e);
  menu(e,[['Source details','props',()=>mediaDetails(a.id)],
   !a.offline&&['Append','new',()=>placeAsset(a)],
   !a.offline&&['Place at playhead','mark',()=>placeAsset(a,'add',seq.at)],
   !a.offline&&['Insert and shift later clips','trim',()=>placeAsset(a,'insert',seq.at)],
   !a.offline&&['Overwrite this range and linked clips','cut',()=>placeAsset(a,'overwrite',seq.at)],
   '-',abroad(a)?.get&&['Get the original','fetch',()=>team.want([a])],['Relink or replace','link',()=>importMedia({relink:a.id})]],a.name);
 }
 function duplicateMovie(){
  const title=sequenceName(label(seq.data.title+' copy'));
  const next=M.isoCopy(seq.data,title);
  addPage(next);
 }
 async function jumpCapture(e){
  const capture=captureInfo();
  if(!capture)return;
  const target=M.isoMatch(all,capture.id,inProgram()?'layers':'program');
  M.require(target,'The matching edit is missing from this production.');
  const at=M.isoCompare(seq.data,seq.at,target.seq.data,inProgram()?target.seq.at:seq.selected,target.seq.selected);
  const speed=playing&&!audition&&ratePlay;
  pageSwitch(target);
  showAt(at,true);
  // After a click, Space plays. After a key press, the button keeps its focus.
  if(e?.detail)rail.focus({preventScroll:true});
  if(!speed)return;
  const serial=epoch;
  await loading;
  if(serial===epoch&&!playing&&seq.at===at)play(speed);
 }
 const captureLines=()=>[...document.querySelectorAll('#utility .movie-captured')];
 const captureRow=()=>Math.max(0,captureLines().findIndex(line=>line.contains(document.activeElement)));
 function removeSource(key,inside=false){
  const at=inside?captureRow():0;
  const count=edit('Remove recorded layer',d=>M.isoRemove(d,key));
  if(inside)capturePanel(at);
  signal((count===1?'Layer removed':count+' placements removed')+' · Ctrl+Z to undo');
 }
 function sourceRows(){
  const entries=new Map(),tracks=new Map(seq.data.tracks.map((t,i)=>[t.id,i]));
  for(const c of seq.data.clips){
   if(!M.safe(c.captureSource))continue;
   const existing=entries.get(c.captureSource);
   const priority=tracks.get(c.track);
   if(existing){
    existing.n++;existing.priority=Math.max(existing.priority,priority);
    if(c.at<existing.clip.at)existing.clip=c;
   }else entries.set(c.captureSource,{clip:c,n:1,priority});
  }
  return [...entries.values()].sort((a,b)=>b.priority-a.priority);
 }
 const stretch=p=>moment(p.at)+' to '+moment(p.until);
 // Reviewed is a note about the take, not an edit, so undo leaves it alone.
 function markReviewed(list){
  const seen=new Set(list.map(o=>o.index)),id=captureInfo().id;
  for(const role of ['layers','program']){
   const target=inProgram()===(role==='program')?doc:M.isoMatch(all,id,role);
   target?.seq.unrecorded(d=>{d.capture={...d.capture,omissions:d.capture.omissions.map((o,i)=>seen.has(i)?{...o,reviewed:true}:o)};});
  }
  remember();refresh();capturePanel();
 }
 function issueGroup(focus){
  const list=issues(),c=captureInfo(),left=unseen(list);
  if(!list.length)return null;
  const review=group(left?'Review '+left+(left===1?' issue':' issues'):'Reviewed');
  review.classList.add('movie-stack');
  for(const item of list){
   const [place]=item.places,more=item.places.length-1;
   const when=!place?'Not in this edit':!item.gap?'':stretch(place)+(more>0?' and '+more+(more===1?' more place':' more places'):'');
   const line=place?btn('Review '+item.name+(when?', '+when:''),null,()=>showAt(place.at,true),'','movie-issue'):el('div','movie-issue');
   const text=el('div','movie-issue-text');
   text.append(el('strong','',label(item.name)),el('span','',label(item.reason)));
   if(when)text.append(el('time','',when));
   line.append(text);
   if(item.index===focus)line.dataset.focus='';
   review.append(line);
  }
  if(c.missing>c.omissions.length)review.append(el('p','muted','Showing the first '+c.omissions.length+' issues.'));
  if(left)review.append(btn('Mark these issues as reviewed',null,()=>markReviewed(list),'Mark as reviewed'));
  return review;
 }
 function capturePanel(at=null,issue=null){
  const c=captureInfo();
  if(!c)return;
  // What the message offers to show is now open. Other messages stay.
  if(said?.isConnected)$('toast').hidden=true;
  const wrap=body(),panelTitle=inProgram()?'Original program':'Take details';
  const intro=group(inProgram()?'Locked reference':seq.data.title);
  intro.classList.add('movie-stack');
  intro.append(el('p','muted',inProgram()?'This is the combined picture and sound. Open the layers to make changes.':
   c.fallback?'Only a combined picture was recorded. Its original layers cannot be separated.':
   'Each layer can be changed or removed. The original recording stays intact.'));
  intro.append(btn('Duplicate as a new edit','copy',duplicateMovie,'Duplicate edit'));
  wrap.append(intro);
  const review=issueGroup(issue);
  if(review)wrap.append(review);
  if(!inProgram()){
   const mixes=seq.data.tracks.filter(t=>M.integer(t.captureBus,1,6));
   if(mixes.length){
    const audio=group('Recorded mixes'),choices=el('div','movie-segments');
    for(const t of mixes){
     const b=btn('Use only recorded mix '+t.captureBus,'sound',()=>{
      edit('Choose recorded mix',data=>M.isoListen(data,t.id));capturePanel();
     },'Mix '+t.captureBus);
     choices.append(toggle(b,!t.mute));
    }
    audio.append(choices,el('p','muted','Choose one mix here, or use the track controls to combine them.'));
    wrap.append(audio);
   }
   const items=sourceRows(),gaps=new Set(issues().filter(o=>o.gap).map(o=>o.source));
   if(items.length){
    const layers=group('Recorded layers');
    layers.classList.add('movie-stack');
    for(const {clip,n} of items){
     const name=clip.name||title(clip);
     const jump=btn('Go to '+name,clip.asset?'video':clip.kind==='solid'?'color':'text',()=>{
      closeTool();selectClip(clip.id);showAt(clip.at,true);
     },name,'movie-library-line');
     jump.append(el('small','muted',n+(n===1?' clip':' clips')+(gaps.has(clip.captureSource)?' · Has a gap':'')));
     const line=el('div','movie-captured');
     line.append(jump,btn('Remove '+name+' throughout this edit','remove',()=>removeSource(clip.captureSource,true)));
     layers.append(line);
    }
    wrap.append(layers);
   }
  }
  panel('capture',panelTitle,wrap);
  const line=issue!=null?wrap.querySelector('[data-focus]'):at!=null?captureLines()[Math.min(at,captureLines().length-1)]?.firstElementChild:null;
  line?.focus();
 }
 function captureMenu(e){
  menu(e,[['Return to layers','film',()=>jumpCapture(),hintFor('compare')],['Take details','props',()=>capturePanel()],
   ['Duplicate edit','copy',duplicateMovie],'-',['Movie library','library',library],
   ['Export movie','export',exportMovie,hintFor('export')]],'Original program');
 }
 function trackMenu(e,id){
  if(inProgram())return captureMenu(e);
  const owner=getTrack(id)?.captureSource;
  menu(e,[id&&['Track settings','props',()=>trackOptions(id)],
   owner&&captureInfo()&&['Remove recorded layer throughout','remove',()=>removeSource(owner)],id&&'-',
   ...Object.entries(M.roles).map(([role,label])=>['Add '+label.toLowerCase()+' track',role==='picture'?'film':role==='music'?'music':role==='title'?'text':'audio',
    ()=>edit('Add track',d=>{M.addTrack(d,role,label+' '+(d.tracks.filter(t=>t.role===role).length+1));})])]);
 }
 function clipMenu(e,id){
  if(inProgram())return captureMenu(e);
  const c=getClip(id);if(!c)return generalMenu(e);
  if(getTrack(c.track)?.nest)return nestedMenu(e,nestedGroup(getTrack(c.track).nest));
  if(!selection.has(id))selectClip(id);
  const asset=media(c),locked=getTrack(c.track).locked;
  if(locked)return menu(e,[['Unlock track','unlock',()=>patchTrack(c.track,{locked:false})],['Track settings','controls',()=>trackOptions(c.track)]]);
  const options=[
   ['Clip settings','props',()=>properties(id),'Enter'],
   !!animationHost&&visual(c)&&[c.animation?'Edit animation':'Add an animated layer','film',()=>animate(c)],
   ['title','caption'].includes(c.kind)&&['Edit text','text',()=>inlineText(id)],
   sourceKind(c)&&['Source clip','source',()=>source(id)],
   ['Split at playhead','split',split,hintFor('split')],...(toolHost?.clip(c,asset)||[]),['Trim or slip','trim',()=>properties(id,'trim')],
   ['Transition','fade',()=>properties(id,'transition')],
   c.kind==='video'&&asset?.audio?.length&&!c.detached?['Detach sound','audio',()=>edit('Detach sound',d=>M.detach(d,id,M.target(d,'dialogue')))]:false,
   selection.size>1&&['Link clips','link',()=>edit('Link clips',d=>M.groupSelection(d,[...selection])),hintFor('link')],
   c.group&&['Unlink clips','link',()=>edit('Unlink clips',d=>M.groupSelection(d,[id],true))],
   '-',
   visual(c)&&[c.hidden?'Show picture':'Hide picture',c.hidden?'eye':'hide',()=>patch(id,{hidden:!c.hidden},'Toggle picture',false)],
   !!asset?.audio?.length&&[c.mute?'Restore sound':'Mute clip',c.mute?'sound':'mute',()=>patch(id,{mute:!c.mute},'Toggle sound',false)],
   ['Copy','copy',()=>copySelection(c),'Ctrl+C'],!!clipboard&&['Paste at playhead','new',()=>pasteSelection(),'Ctrl+V'],
   ['Duplicate','copy',()=>duplicate(c),hintFor('duplicate')],
   ['Remove from edit','remove',()=>remove(),'Del'],
   c.captureSource&&captureInfo()&&['Remove recorded layer throughout','remove',()=>removeSource(c.captureSource)],
   ['Ripple delete','cut',()=>remove(true),'Shift Del'],
   '-', ['Ask LogicCut','ai',()=>ask(c)]];
  menu(e,options,'Clip actions');
 }
 function generalMenu(e){
  if(inProgram())return captureMenu(e);
  menu(e,[['Movie library','library',library],captureInfo()&&['Take details','film',capturePanel],['Canvas and timing','props',documentOptions],
    ['New movie','new',askNew],['Nested movie','film',()=>nestOptions()],['Camera angles','video',configureCameras,hintFor('angles')],['Source clip view','source',()=>source()],
    '-',!!clipboard&&['Paste at playhead','new',()=>pasteSelection(),'Ctrl+V'],['Add media or project','media',()=>importMedia(),hintFor('media')],['New title','text',()=>newText(),hintFor('title')],
    ['New caption','caption',()=>newText('caption')],!!toolHost&&['Make captions from speech','caption',()=>toolHost.captions()],['Solid color','color',()=>newText('solid')],
    ['Add marker','mark',()=>markerPanel(),hintFor('marker')],
    '-',['Edit audio mix','audio',mix,hintFor('mix')],['Render preview','play',renderPreview,hintFor('preview')],
    ['Export queue','list',queuePanel],['Export movie','export',exportMovie,hintFor('export')],
    ['Shortcuts','controls',keysPanel],['Ask LogicCut','ai',()=>ask()]]);
 }
 function trimPanel(c){
  const wrap=group('Timing');
  let method='trim';
  const choose=select('Trim method',[['trim','Trim'],['ripple','Ripple · move later clips'],['roll','Roll · move the cut'],['slip','Slip · shift source only'],['slide','Slide · adjust neighbors']],method,v=>{method=v;draw();});
  wrap.append(field('Method',choose));
  const options=el('div','movie-option-stack');
  function draw(){
   const t=getClip(c.id);if(!t)return;
   const inputs=[];
   const perform=(left,right)=>{
    try{
     edit('Trim clip',d=>M.trim(d,c.id,left,right,method));
     showAt(getClip(c.id).at,true);
    }finally{draw();}
   };
   if(method==='slide'||method==='slip'){
    inputs.push(field('Offset',val(0,-duration(),duration(),f=>perform(t.at+f,M.end(t)+f)),'Frames'));
   }else{
    const start=val(t.at,0,M.end(t)-1,f=>perform(f,M.end(t)));
    const finish=val(M.end(t),t.at+1,Math.floor(seq.fps*86400),f=>perform(t.at,f));
    inputs.push(field('First frame',start,clock(t.at)),field('End frame',finish,clock(M.end(t))+' · exclusive'),
     row(btn('Trim beginning to playhead','in',()=>perform(seq.at,M.end(t)),'Start here'),
         btn('Trim ending to playhead','out',()=>perform(t.at,seq.at),'End here')));
   }
   if(['video','audio'].includes(t.kind)){
    inputs.push(field('Source in',val(shorten(t.src||0,5),0,media(t)?.duration||86400,v=>patch(c.id,{src:v},'Source trim'),.00001),'Seconds'),
     field('Speed',val(Math.round((t.speed??1)*100),10,800,v=>{edit('Change speed',d=>M.retime(d,c.id,v/100));draw();}), 'Percent'),
     check('Play in reverse',t.reverse,v=>patch(c.id,{reverse:v},'Reverse clip')));
    if(t.kind==='video')inputs.push(btn('Hold current video frame','pause',()=>{
     const time=M.sourceAt(t,M.clamp(seq.at,t.at,M.end(t)-1),seq.fps);patch(c.id,{speed:0,src:time},'Freeze frame');draw();
    },'Hold this frame'));
   }
   options.replaceChildren(...inputs);
  }
  draw();wrap.append(options);
  return wrap;
 }
 function transitionPanel(c){
  const wrap=group('Transition'),n=val(Math.max(1,Math.min(c.n,position(.5))),1,c.n,()=>{});
  wrap.append(field('Length',n,'Frames'));
  const effects=[['dissolve','Dissolve from previous'],['slide','Slide over previous'],['dip','Fade through background'],['fade','Fade in and out'],['clear','Clear fades']];
  let fine=true;wrap.addEventListener('pointerdown',()=>{fine=n.validity.valid;},true);
  for(const [type,name] of effects)wrap.append(btn(name,'fade',()=>{
   if(!fine){fine=true;n.focus();return n.select();}
   edit(name,d=>M.transition(d,c.id,type,Math.round(n.valueAsNumber)));
   showAt(getClip(c.id).at,true);
  },name));
  wrap.append(el('p','muted','Dissolve and slide overlap the preceding clip. The start moves earlier to keep every source frame.'));
  return wrap;
 }
 function colorPanel(c){
  const wrap=group('Color'),initial={exposure:0,contrast:0,temperature:0,tint:0,saturation:0,look:'neutral',...c.grade};
  const grade=(k,v)=>edit('Change '+k,d=>M.grade(d,c.id,{...getClip(c.id).grade,[k]:v}),c.id+'-grade-'+k,false);
  wrap.append(field('Look',select('Color look',[['neutral','Neutral'],['warm','Warm'],['cool','Cool']],initial.look,v=>grade('look',v))));
  for(const k of ['exposure','contrast','saturation','temperature','tint']){
   wrap.append(slider(k[0].toUpperCase()+k.slice(1),initial[k],k==='exposure'?-2:-1,['exposure','saturation'].includes(k)?2:1,.01,v=>grade(k,v)));
  }
  const fx=group('Finish');
  fx.append(slider('Blur',c.blur||0,0,64,.25,v=>patch(c.id,{blur:v},'Soft focus'),' px'),
   slider('Sharpen',c.sharpen||0,0,2,.05,v=>patch(c.id,{sharpen:v},'Sharpen')),
   check('Remove a color',!!c.key,v=>{patch(c.id,{key:v?'#00ff00':null},'Chroma key');properties(c.id,'color');}));
  if(c.key)fx.append(field('Key color',input('Key color',c.key,v=>patch(c.id,{key:v},'Key color'),'color')),
    slider('Tolerance',c.similarity??.22,.01,1,.01,v=>patch(c.id,{similarity:v},'Key tolerance')),
    slider('Soft edge',c.softness??.08,0,1,.01,v=>patch(c.id,{softness:v},'Edge softness')));
  fx.append(btn('Render a preview with all effects','play',renderPreview,'Preview effects'));
  const box=body();box.append(wrap,fx);return box;
 }
 function soundPanel(c){
  const wrap=group('Clip sound'),a=media(c);
  wrap.append(check('Mute',c.mute,v=>patch(c.id,{mute:v},'Mute clip',false)),
    slider('Gain',c.gain||0,-60,18,.25,v=>patch(c.id,{gain:v},'Clip gain'),' dB'),
    slider('Pan',c.pan||0,-1,1,.01,v=>patch(c.id,{pan:v},'Pan'),'',v=>v===0?'Center':Math.abs(Math.round(v*100))+(v<0?' L':' R')),
    slider('Fade in',c.audioIn??c.fadeIn??0,0,c.n,1,v=>patch(c.id,{audioIn:v},'Audio fade in'),' f'),
    slider('Fade out',c.audioOut??c.fadeOut??0,0,c.n,1,v=>patch(c.id,{audioOut:v},'Audio fade out'),' f'),
    check('Clean speech',c.speech,v=>patch(c.id,{speech:v},'Clean speech'),'Low cut, noise reduction and compression'),
    check('Noise gate',c.gate,v=>patch(c.id,{gate:v},'Noise gate')));
  if(a?.audio?.length>1)wrap.append(field('Audio stream',select('Audio stream',a.audio.map((v,i)=>[i,'Stream '+(i+1)+' · '+v.channels+' ch']),c.audioTrack||0,v=>patch(c.id,{audioTrack:Number(v)},'Choose sound stream'))));
  if(c.kind==='video'&&!c.detached)wrap.append(btn('Detach sound to a linked track','audio',()=>{
   const id=edit('Detach sound',d=>M.detach(d,c.id,M.target(d,'dialogue')));properties(id,'sound');
  },'Detach sound'));
  wrap.append(btn('Render a preview with final audio','play',renderPreview,'Preview final mix'));
  return wrap;
 }
 function transformPanel(c){
  const box=body(),wrap=group('Placement'),data=seq.data;
  if(visual(c)){
   const keys=[['X','x',-32768,32768],['Y','y',-32768,32768],['Width','w',1,16384],['Height','h',1,16384]];
   const grid=el('div','movie-pair');
   for(const [name,k,min,max] of keys)grid.append(field(name,val(Math.round(c[k]??0),min,max,v=>patch(c.id,{[k]:v},'Set '+name))));
   wrap.append(grid,
    slider('Rotation',c.rotation||0,-180,180,.25,v=>patch(c.id,{rotation:v},'Rotate layer'),'°'),
    slider('Opacity',Math.round((c.opacity??1)*100),0,100,1,v=>patch(c.id,{opacity:v/100},'Opacity'),'%'));
   if(sourceKind(c)){
    wrap.append(field('Frame',select('Frame style',[['contain','Fit'],['fill','Fill'],['stretch','Stretch']],c.fit||'contain',v=>patch(c.id,{fit:v},'Frame style'))),
     check('Mirror',c.mirror,v=>patch(c.id,{mirror:v},'Mirror')),
     check('Flip vertically',c.flip,v=>patch(c.id,{flip:v},'Flip vertical')));
    const a=media(c);
    if(a?.width&&a?.height){
     const crop=el('details','control-group');crop.append(el('summary','','Crop'));
     for(const k of ['left','top','right','bottom']){
      const width=k==='left'||k==='right',max=width?a.width:a.height;
      const opposite={left:'right',right:'left',top:'bottom',bottom:'top'}[k];
      crop.append(field(k[0].toUpperCase()+k.slice(1),val(c.crop?.[k]||0,0,max-2,v=>{
       const before=getClip(c.id)?.crop||{};M.require(v+(before[opposite]||0)<=max-2,'Keep at least two pixels in the crop.');
       patch(c.id,{crop:{...before,[k]:v}},'Crop picture');
      })));
     }
     wrap.append(crop);
    }
   }
   wrap.append(row(btn('Center layer','guides',()=>{
    const v=getClip(c.id);patch(c.id,{x:Math.round((data.width-v.w)/2),y:Math.round((data.height-v.h)/2)},'Center layer');properties(c.id);
   },'Center'),btn('Match the canvas','fit',()=>{
    patch(c.id,{x:0,y:0,w:data.width,h:data.height},'Match canvas');properties(c.id);
   },'Match canvas')));
  }
  if(['caption','title'].includes(c.kind)){
   const text=group('Type');
   const area=el('textarea');area.rows=3;area.value=c.text;area.maxLength=4096;
   attr(area,'aria-label','Title text');
   area.oninput=safe(()=>{if(area.value.trim())patch(c.id,{text:area.value,...toolHost?.resized(getClip(c.id),area.value)},'Edit text');});
   text.append(area,
    field('Typeface',select('Typeface',[['Sans','Sans'],['Bold','Sans bold'],['Serif','Serif'],['Mono','Mono']],c.font||'Sans',v=>patch(c.id,{font:v},'Change font'))),
    field('Size',val(c.size||52,4,1600,v=>patch(c.id,{size:v},'Text size'))),
    field('Alignment',select('Alignment',[['left','Left'],['center','Center'],['right','Right']],c.align||'center',v=>patch(c.id,{align:v},'Text alignment'))),
    field('Text color',input('Text color',c.color||'#ffffff',v=>patch(c.id,{color:v},'Text color'),'color')),
    field('Background',input('Background color',c.background||'#000000',v=>patch(c.id,{background:v},'Text background'),'color')),
    slider('Background',Math.round((c.backgroundOpacity??0)*100),0,100,1,v=>patch(c.id,{backgroundOpacity:v/100},'Background opacity'),'%'),
    slider('Outline',c.outline||0,0,25,1,v=>patch(c.id,{outline:v},'Text outline'),' px'));
   box.append(text);
  }else if(c.kind==='solid')wrap.prepend(field('Color',input('Solid color',c.color,v=>patch(c.id,{color:v},'Solid color'),'color')));
  box.append(wrap);return box;
 }
 function motionPanel(c){
  const content=body(),fields=[];
  if(visual(c))fields.push(['x','Horizontal position'],['y','Vertical position']);
  if(media(c)?.audio?.length)fields.push(['gain','Sound level']);
  for(const [k,label] of fields){
   const wrap=group(label),local=M.clamp(seq.at-c.at,0,c.n-1),key=c.keys?.[k]?.find(f=>f.frame===local);
   const knot=val(shorten(M.sample(c,k,local),2),k==='gain'?-60:-32768,k==='gain'?18:32768,()=>{},.01);
   const shape=select('Interpolation',[['linear','Linear'],['smooth','Ease in and out'],['hold','Hold'],['custom','Custom slope']],key?.ease||'linear',()=>{});
   const slope=val(key?.out??0,0,3,()=>{},.05);
   wrap.append(field('Value',knot,clock(c.at+local)),field('Curve',shape),field('Slope',slope,'Custom curve only'),
    btn(key?'Update keyframe':'Add keyframe','diamond',()=>{
     edit('Set keyframe',d=>M.addKey(d,c.id,k,c.at+local,knot.valueAsNumber,shape.value,shape.value==='custom'?slope.valueAsNumber:0));
     properties(c.id,'motion');
    },key?'Update keyframe':'Add keyframe'));
   for(const p of c.keys?.[k]||[]){
    wrap.append(row(btn('Move to keyframe','diamond',()=>{showAt(c.at+p.frame,true);properties(c.id,'motion');},clock(c.at+p.frame)+'   '+shorten(p.value)),
     btn('Remove keyframe','close',()=>{edit('Remove keyframe',d=>M.clearKey(d,c.id,k,c.at+p.frame));properties(c.id,'motion');})));
   }
   content.append(wrap);
  }
  return content;
 }
 function properties(id=seq.selected,current){
  if(inProgram())return capturePanel();
  const c=getClip(id);if(!c)return into?closeTool():undefined;
  if(!into)pause();
  if(getTrack(c.track)?.nest)return nestOptions(getTrack(c.track).nest);
  if(seq.selected!==id){seq.selected=id;selection.clear();selection.add(id);drawTracks();}
  const panes=[];
  if(visual(c))panes.push(['picture','Layer',transformPanel]);
  panes.push(['trim','Timing',trimPanel]);
  if(visual(c)&&sourceKind(c))panes.push(['color','Color',colorPanel]);
  if(media(c)?.audio?.length)panes.push(['sound','Sound',soundPanel]);
  panes.push(['transition','Fade',transitionPanel],['motion','Keys',motionPanel]);
  const view=panes.find(p=>p[0]===current)||panes[0],wrap=body();
  const tabs=tabGroup(panes,view[0],v=>properties(id,v));
  wrap.append(tabs,view[2](c));
  if(getTrack(c.track)?.locked){wrap.replaceChildren(blank('Unlock this track before changing the clip.','Unlock',()=>{patchTrack(c.track,{locked:false});properties(id);}));}
  panel('clip',title(c),wrap);sheet={key:'clip',draw:()=>properties(id,view[0])};
 }

 function trackOptions(id){
  if(inProgram())return capturePanel();
  const t=getTrack(id);if(!t)return;
  if(t.nest)return nestOptions(t.nest);
  const wrap=body(),index=seq.data.tracks.findIndex(v=>v.id===id);
  const shift=dir=>{
   const j=index+dir;
   if(j<0||j>=seq.data.tracks.length)return;
   edit('Reorder track',d=>{[d.tracks[index],d.tracks[j]]=[d.tracks[j],d.tracks[index]];});
   trackOptions(id);
  };
  const up=btn('Move forward one layer','front',()=>shift(1),'Forward'),down=btn('Move back one layer','back',()=>shift(-1),'Back');
  up.disabled=index>=seq.data.tracks.length-1||t.locked;down.disabled=index===0||t.locked;
  wrap.append(field('Name',input('Track name',t.name,v=>patchTrack(id,{name:label(v.trim()||t.name)}))),
   field('Role',select('Track role',Object.entries(M.roles),t.role,v=>patchTrack(id,{role:v}))),
   check('Lock edits',t.locked,v=>{patchTrack(id,{locked:v});trackOptions(id);}),
   check('Hide picture',t.hidden,v=>patchTrack(id,{hidden:v})),
   check('Mute sound',t.mute,v=>patchTrack(id,{mute:v})),
   check('Solo sound',t.solo,v=>patchTrack(id,{solo:v})),
   slider('Gain',t.gain||0,-60,18,.25,v=>patchTrack(id,{gain:v}),' dB'),
   slider('Pan',t.pan||0,-1,1,.01,v=>patchTrack(id,{pan:v})),row(down,up));
  if(seq.data.tracks.length>1&&!seq.data.clips.some(c=>c.track===id)&&!t.locked)
   wrap.append(btn('Remove empty track','remove',()=>{edit('Remove track',d=>{d.tracks=d.tracks.filter(t=>t.id!==id);});closeTool();},'Remove empty track'));
  panel('track','Track settings',wrap);sheet={key:'track',draw:()=>getTrack(id)?trackOptions(id):closeTool()};
 }
 function mix(){
  const wrap=body(),bus=group('Main mix');
  bus.append(slider('Level',seq.data.master||0,-60,18,.25,v=>edit('Master level',d=>{d.master=v;},'master',false),' dB'),
   check('Lower music under speech',seq.data.duck,v=>edit('Music ducking',d=>{d.duck=v;},'duck',false),'Playback estimates the level from the waveforms. Preview mix uses the actual dialogue and camera sound.'),
   check('Protect peaks',seq.data.limiter!==false,v=>edit('Mix limiter',d=>{d.limiter=v;},'',false)),
   btn('Render a preview with the final mix','play',renderPreview,'Preview mix'));
  wrap.append(bus);
  for(const n of seq.data.nests||[])wrap.append(btn('Edit '+n.name,'film',()=>nestOptions(n.id),n.name,'movie-library-line'));
  for(const t of rows.filter(t=>!t.nest&&t.clips.some(c=>media(c)?.audio?.length))){
   const line=group(t.name),mute=toggle(btn('Mute '+t.name,'mute',()=>{patchTrack(t.id,{mute:!t.mute});mix();},'Mute'),t.mute),
     solo=toggle(btn('Solo '+t.name,'solo',()=>{patchTrack(t.id,{solo:!t.solo});mix();},'Solo'),t.solo);
   line.append(slider('Gain',t.gain||0,-60,18,.25,v=>patchTrack(t.id,{gain:v}),' dB'),row(mute,solo,btn('Edit '+t.name,'props',()=>trackOptions(t.id))));
   wrap.append(line);
  }
  panel('mix','Movie sound',wrap);sheet={key:'mix',draw:mix};
 }
 function documentOptions(){
  if(inProgram())return capturePanel();
  const wrap=body(),d=seq.data;
  const sizes=formatsForCanvas(),key=d.width+'x'+d.height;
  if(!sizes.some(x=>x[0]===key))sizes.unshift([key,d.width+' × '+d.height]);
  const resize=(w,h,speed)=>{
   const time=sec(seq.at);
   edit('Sequence settings',m=>M.sceneSize(m,w,h,speed));
   doc.first=doc.last=null;fitTimeline();showAt(position(time),true);documentOptions();
  };
  const canvas=select('Frame size',sizes,key,v=>resize(...v.split('x').map(Number),d.rate));
  const fps=rateSelect(d.rate,v=>resize(d.width,d.height,v));
  wrap.append(field('Name',input('Movie name',d.title,v=>edit('Rename movie',m=>{m.title=label(v.trim()||m.title);}))),
   field('Canvas',canvas),field('Frame rate',fps),
   field('Background',input('Canvas color',d.background||'#000000',v=>edit('Backdrop color',m=>{m.background=v;}),'color')),
   check('Thirds',guide,v=>{guide=v;remember();refresh(false);}),
   check('Show filmstrips',filmstrip,v=>{filmstrip=v;remember();refresh(false);},'Load picture samples while playback is stopped'),
   check('Snap to edges',snap,v=>{snap=v;remember();controlsState();},'Hold Alt while moving for a temporary override'),
   btn('Save production version','mark',()=>projectDesk.checkpoint(),'Save version'),
   btn('Duplicate as a new edit','copy',duplicateMovie,'Duplicate edit'));
  panel('document','Movie settings',wrap);sheet={key:'document',draw:documentOptions};
 }
 async function libraryPanel(missing=false){
  const wrap=body(),start=group('Editing'),edits=group('Movies in this production');
  start.classList.add('movie-stack');
  if(unreadable)start.append(el('p','muted','Another movie in this production needs an earlier version of Studio. Its decisions are preserved.'));
  start.append(row(btn('New movie','new',askNew,'New movie'),btn('Import media or project','media',()=>importMedia(),'Open files')));
  if(missing||seq.data.assets.some(a=>a.offline)){
   const count=seq.data.assets.filter(a=>a.offline&&!a.held&&!abroad(a)).length;
   if(count)start.append(btn('Choose matching originals','link',()=>importMedia({relink:'all'}),'Relink '+count+' offline '+(count===1?'file':'files')),
    el('p','muted','Select originals together. Matching file names reconnect automatically. Use Source details for other names.'));
  }
  for(const item of all){
   const count=item.seq.data.clips.length;
   const line=toggle(btn(item.seq.data.title,'film',()=>pageSwitch(item),item.seq.data.title,'movie-library-line'),item===doc);
   line.append(el('small','muted',count+(count===1?' clip':' clips')));
   edits.append(line);
  }
  if(duration()||all.length>1)start.append(btn('Add a nested movie','link',()=>nestOptions(),'Nested movie'));
  for(const p of all)for(const n of p.seq.data.nests||[])if(n.source===doc.id)
   edits.append(btn('Return to '+p.seq.data.title,'link',()=>{pageSwitch(p);nestOptions(n.id);},'Refresh in '+p.seq.data.title,'movie-library-line'));
  wrap.append(start,edits);panel('library','Movie library',wrap);sheet={key:'library',draw:()=>libraryPanel(missing)};
  const saved=epoch;
  if(!native)return;
  const recent=el('div');wrap.append(recent);
  async function recordings(){
   recent.replaceChildren(recordingsNotice('Opening recordings…'));
   let takes;
   try{takes=await api('recordings');}
   catch(e){
    if(epoch===saved&&wrap.isConnected)recent.replaceChildren(recordingsNotice('Recordings could not be opened',plainError(e),recordings));
    return;
   }
   if(epoch!==saved||!wrap.isConnected)return;
   recent.replaceChildren();
   if(!takes.length)return;
   const list=group('Recent recordings');
   for(const [index,take] of takes.slice(0,20).entries()){
    const known=seq.data.assets.find(a=>a.path===take.path);
    const title=known?.name||M.takeName(take.name||pathName(take.path),take.captured??take.modified,index+1);
    list.append(btn('Edit '+title,'video',()=>{closeTool();return editTake(take);},title,'movie-library-line'));
   }
   recent.append(list);
  }
  await recordings();
 }
 function library(){
  if(state.room!=='edit')activate();
  return libraryPanel();
 }
 function source(id=seq.selected){
  leaveAnimation();
  const c=getClip(id)||primary();
  const a=media(c),path=a?.path;
  if(path&&a?.offline)throw Error(offlineAdvice([a],'Relink this clip before opening the original.'));
  if(path&&/\.(?:mp4|mov|webm|mkv|avi|mp3|m4a|aac|wav|ogg|flac)$/i.test(path)){
   setMediaField('logiccutFile',path);
   if(c.grade)grading.restore(path,c.grade);
  }
  mode=aside=false;pause();releasePreview();closeTool();
  if(state.room!=='edit')showRoom('edit');else room();
  state.clipDisabled=false;syncClip(true);studioHeader.title();remember();
 }
 function rememberGrade(file,values){
  if(typeof timeline!=='undefined')timeline.rememberGrade?.(file,values);
  if(!seq.data.assets.length)return;
  const clips=seq.data.clips.filter(c=>visual(c)&&media(c)?.path===file);
  const c=clips.find(c=>c.id===seq.selected)||(clips.length===1?clips[0]:null);
  if(c&&!getTrack(c.track).locked)patch(c.id,{grade:{...values}},'Color adjustment');
 }
 function renderArgs(profile,options={},choice={video:true,audio:true},captions=true){
  checkGestures();finishTitle();
  let data=choice.action==='archive'?seq.serialize():M.projected(seq.serialize());
  // A copy, because this can be the open edit itself.
  if(!captions)data={...data,clips:data.clips.filter(c=>c.kind!=='caption')};
  const range=[options.start??0,options.end??duration()];
  const plan=M.delivery(data,choice,range,options.bus);
  M.require(!plan.issue,plan.issue);
  M.require(!plan.missing.length||choice.action==='write',plan.missing.every(a=>a.held)?offlineAdvice(plan.missing,''):'Relink the missing originals before rendering.');
  const entries=data.assets.filter(a=>plan.sources.has(a.id)&&validPath(a)).map(entry);
  return {profile,options,entries,about:{movie:doc.id,edit:editStamp(),fps:seq.fps,silent:!plan.sound},
   movie:{...data,assets:data.assets.map(a=>{const {path,thumb,grant,peaks,small,...metadata}=a;return small?{...metadata,small:{width:small.width,height:small.height}}:metadata;})}};
 }
 // Tells an export of this exact edit from one of an earlier or later edit.
 function editStamp(){
  const text=JSON.stringify([seq.fps,seq.data.width,seq.data.height,seq.data.clips,seq.data.tracks]);
  let a=0x9e3779b9,b=0x243f6a88;
  for(let i=0;i<text.length;i++){const c=text.charCodeAt(i);a=Math.imul(a^c,0x9e3779b1);b=Math.imul(b^c,0x5f356495);a^=b>>>15;b^=a>>>13;}
  return (a>>>0).toString(36)+'-'+(b>>>0).toString(36)+'-'+text.length;
 }
 function refreshJobs(){
  const running=[...jobs.values()].filter(x=>['queued','running'].includes(x.status));
  if(barStatus){
   barStatus.hidden=!running.length;
   if(running.length)barStatus.textContent=(running[0].phase||'Exporting')+' '+Math.round((running[0].progress||0)*100)+'%';
  }
 }
 function updateJob(job){
  jobs.set(job.id,{...jobs.get(job.id),...job});
  if(jobs.size>80)for(const [id,j] of jobs)if(!['queued','running'].includes(j.status)){jobs.delete(id);break;}
  refreshJobs();
  if(panelContext==='queue')drawQueue();
 }
 async function submit(action,args){
  const title=args?.movie?.title||seq.data.title;
  submitting++;
  let response;
  try{response=await call(action,args);}finally{submitting--;}
  const job={id:response.id,action,profile:args.profile,title,progress:0,status:'queued'};
  if(action!=='preview')updateJob(job);
  return job;
 }
 async function completed(id,ephemeral=false){
  let tick=0;
  for(;;){
   const result=await call('watch',{id});
   // The list knows which project a finished export belongs to.
   if(!ephemeral){if(['queued','running'].includes(result.status))updateJob(result);else await readQueue().catch(()=>updateJob(result));}
   if(result.status==='done')return result.result;
   if(['cancelled','error'].includes(result.status))throw Error(result.error||'Studio could not complete this job.');
   if(ephemeral&&preview?.id===id)controls.PreviewLabel.textContent=(result.phase||'Rendering')+' '+Math.round((result.progress||0)*100)+'%';
   await new Promise(resolve=>setTimeout(resolve,tick++<10?175:550));
  }
 }
 async function saveJob(id){
  savingCopy++;
  let saved;
  try{saved=await call('save',{id});}finally{savingCopy--;}
  if(saved.saved)signal('Saved '+pathName(saved.path));
 }
 function drawQueue(){
  const list=$('movieQueueList');if(!list)return;
  const old=list.scrollTop,was=list.contains(document.activeElement)?document.activeElement?.dataset.task:'';
  list.replaceChildren();
  const visible=[...jobs.values()].reverse().filter(j=>j.action!=='restore'||!['done','cancelled'].includes(j.status)).slice(0,35);
  if(!visible.length)list.append(blank('Finished movies and current exports appear here.','Export movie',exportMovie));
  const newest=visible.find(j=>j.status==='done');
  for(const j of visible){
   const item=el('div','movie-job');
   const ext=j.result?.name?.split('.').at(-1)||j.profile||'file';
   item.append(el('strong','',j.result?.name||j.title||'Movie'));
   const state=el('span','muted');item.append(state);
   if(j.status==='done'){
    state.textContent=[j.result.duration&&shorten(j.result.duration)+' s',j.result.bytes?size(j.result.bytes):ext.toUpperCase(),
     j.made?.created&&new Date(j.made.created).toLocaleString([],{day:'numeric',month:'short',hour:'2-digit',minute:'2-digit'})].filter(Boolean).join(' · ');
    const save=btn('Save a copy of '+j.result.name,'export',()=>saveJob(j.id),'Save a copy',j===newest?'commit':'');
    save.dataset.task=j.id;
    const tools=toolHost?.exported(j),actions=row(save,...(tools?[tools.versions]:[])),place=el('p','muted movie-place',j.result.path);place.hidden=true;
    const more=btn('More for '+j.result.name,'more',e=>menu(e,[
     /\.(?:mp4|mkv|mov|webm|avi|wav|mp3|flac|aac|m4a|ogg|png|jpg)$/i.test(j.result.name)&&['Add to media','new',()=>queueDrop(()=>addFiles([j.result.path],{binOnly:true}))],
     ...(tools?.more||[]),['Show location','media',()=>{place.hidden=false;}]],'Export actions'));
    more.dataset.task='more-'+j.id;actions.append(more);
    if(tools)item.append(tools.check);
    item.append(actions,place);
    if(j.result.warnings?.length)item.append(importNotes(j.result.warnings));
   }else if(j.status==='error'||j.status==='cancelled'){
    state.textContent=j.error||'Cancelled';
    const retry=btn('Review current edit and retry','redo',exportMovie,'Review and retry');retry.dataset.task=j.id;item.append(retry);
   }else{
    const progress=el('progress');progress.max=1;progress.value=j.progress||0;
    state.textContent=(j.elsewhere?'Another project · ':'')+(j.status==='queued'?'Queued':j.phase||'Rendering')+' · '+Math.round(progress.value*100)+'%';
    const stop=btn('Cancel this export','close',async()=>{updateJob(await call('cancel',{id:j.id}));},'Cancel');stop.dataset.task=j.id;
    item.append(progress,stop);
   }
   list.append(item);
  }
  const earlier=toolHost?.earlier(new Set(jobs.keys()));if(earlier)list.append(earlier);
  list.scrollTop=old;
  if(was)list.querySelector('[data-task="'+was+'"]')?.focus({preventScroll:true});
 }
 async function readQueue(){
  if(!native)return;
  const snap=await call('watch'),running=[...jobs].filter(([,j])=>j.action==='restore'&&['queued','running'].includes(j.status));
  jobs=new Map([...running,...(snap.jobs||[]).reverse().map(j=>[j.id,j])]);
  if(panelContext==='queue')drawQueue();
  refreshJobs();
  M.require(!snap.problem,snap.problem);
 }
 async function queuePanel(){
  const wrap=body(),list=identify(el('div','movie-jobs'),'QueueList');
  wrap.append(list);
  panel('queue','Exports',wrap);drawQueue();
  if(native){
   // Finished versions have a folder of their own.
   try{await readQueue();}finally{await toolHost?.opened();}
  }
 }
 // Which originals an export would miss, and how to get them.
 function originalsPart(copies,coming,strict){
  const part=el('div','movie-originals'),all=[...copies,...coming],status=el('p','movie-about');attr(status,'role','status');
  const named=list=>{const n=list.slice(0,3).map(a=>'“'+M.takeLabel(a.name)+'”');if(list.length>3)n.push((list.length-3)+' more');return n.length>1?n.slice(0,-1).join(', ')+' and '+n.at(-1):n[0];};
  const total=list=>{const n=list.reduce((n,a)=>n+(a.small?.of?.size||a.size||0),0);return n?' ('+size(n)+')':'';};
  const asked=()=>all.filter(a=>team?.wanted(assets.get(a.id)||a)).length,was=asked();
  const open=all.filter(a=>team?.wantable(a)&&!team.wanted(a));
  if(copies.length)part.append(el('p','',named(copies)+(copies.length===1?' is a small copy':' are small copies')+' on this PC. '+(strict?'A portable movie needs the original'+(copies.length===1?'.':'s.'):'For full quality, get the original'+(copies.length===1?'':'s')+' first.')));
  if(coming.length)part.append(el('p','',named(coming)+(coming.length===1?' is':' are')+' not on this PC yet.'));
  const tell=()=>{
   if(!was)return;
   const list=all.map(a=>assets.get(a.id)).filter(a=>a&&team?.wanted(a)),states=list.map(abroad).filter(Boolean);
   const done=states.reduce((n,s)=>n+(s.part||0),0)/Math.max(1,states.length),stuck=states.find(s=>s.part===undefined);
   const text='Getting '+(list.length===1?'the original':list.length+' originals')+': '+Math.round(done*100)+'%.'+(stuck?' '+stuck.note:list.length===1&&!done&&states[0]?' '+states[0].note:'');
   if(status.textContent!==text)status.textContent=text;
  };
  part.append(status);status.hidden=!was;tell();
  if(open.length)part.append(btn('Get the originals this export needs','fetch',()=>team.want(open),(open.length===1?'Get the original':'Get the originals')+total(open),'commit'));
  if(was)part.append(btn('Stop getting the originals','close',()=>team.want(all,false),'Stop getting them'));
  if(!open.length&&!was)part.append(btn('Choose the originals on this PC','link',()=>importMedia({relink:'all'}),'Choose the originals'));
  return {part,tell,asked,was};
 }
 async function exportMovie(first){
  if(!duration()){
   if(!mode&&$('logiccutFile').value){showRoom('deliver');return;}
   return signal('Place a clip or title on the timeline to export.');
  }
  if(!active())activate();pause();
  const wrap=body(),serial=epoch,view=el('div','movie-option-stack');
  wrap.append(view);panel('export','Export movie',wrap);
  const groupIds={watch:'Video',finish:'Master',sound:'Audio',still:'Still',edit:'Project'};
  const moreOf={watch:'Adds website, broadcast and older formats',finish:'Adds more ProRes and DNxHR, CineForm and uncompressed',
    sound:'Adds studio, broadcast and Apple formats',still:'Adds film, compositing and web formats'};
  const interchange='Exports an edit list with original media paths. Review effects, audio channels and transitions after import.';
  const captionsOnly='Visible captions from the whole movie. Timed text only.';
  const projectFiles=[
    {id:'archiveMovie',name:'Portable movie · .lcmovie',action:'archive',ext:'lcmovie',about:'Creates a new copy of this movie with every linked original and verifies media hashes on restore. It does not contain the live show.'},
    {id:'xml',name:'Premiere · Final Cut XML',action:'write',ext:'xml',about:interchange},
    {id:'fcpxml',name:'Final Cut Pro · FCPXML',action:'write',ext:'fcpxml',about:interchange},
    {id:'srt',name:'Captions · SubRip',action:'write',ext:'srt',about:captionsOnly},
    {id:'vtt',name:'Captions · WebVTT',action:'write',ext:'vtt',about:captionsOnly}].map(p=>({...p,group:'edit',common:true,available:true}));
  let report=profileCache,problem='',late=false;
  let tab=groupIds[first?.tab]?first.tab:'watch',profile=first?.tab&&first.profile||'web',burn=true,range=hasRange(),alpha=false,width=seq.data.width,height=seq.data.height,bus='mix';
  // Choosing anything redraws the panel. Keep the keyboard where it was.
  function draw(){
   const held=view.contains(document.activeElement)?document.activeElement.getAttribute('aria-label'):'';
   render();
   if(held)([...view.querySelectorAll('[aria-label]')].find(n=>n.getAttribute('aria-label')===held)||view.querySelector('[aria-pressed=true]'))?.focus({preventScroll:true});
  }
  async function load(){
   problem='';late=false;draw();
   // One check is shared, so opening this panel again never starts a second.
   const slow=setTimeout(()=>{if(epoch===serial&&wrap.isConnected&&!report){late=true;draw();}},8000);
   profileRead||=call('formats').then(r=>{profileCache=r;}).finally(()=>{profileRead=null;});
   try{await profileRead;report=profileCache;}catch(e){problem=plainError(e);}
   finally{clearTimeout(slow);late=false;}
   if(epoch===serial&&wrap.isConnected)draw();
  }
  function render(){
   const tabs=tabGroup(Object.entries(groupIds),tab,next=>{tab=next;profile='';bus='mix';draw();});
   if(!report&&tab!=='edit'){
    const wait=el('p','muted',problem?'Studio could not check which formats this PC can make. '+problem:'Checking which formats this PC can make…');
    attr(wait,'role','status');
    view.replaceChildren(tabs,wait,problem?'':attr(el('progress'),'aria-label','Checking formats'),
      late?el('p','muted','This is taking longer than usual. Studio is still checking.'):'',
      problem||late?btn('Check the formats again','redo',()=>{if(late)profileRead=null;return load();},'Try again'):'',
      el('p','muted movie-about','Project files can be exported now.'));
    return;
   }
   const every=tab==='edit'?projectFiles:report.profiles.filter(p=>p.group===tab);
   const list=every.filter(p=>p.common||allFormats),choice=list.find(p=>p.id===profile)||list.find(p=>p.available)||list[0];
   profile=choice.id;
   const span=choice.still?[Math.min(seq.at,duration()-1),Math.min(seq.at,duration()-1)+1]:
     range&&hasRange()&&!choice.action?[doc.first,doc.last]:[0,duration()];
   const plan=M.delivery(choice.action==='archive'?seq.data:M.projected(seq.data),choice,span,bus);
   const missing=choice.action==='write'?[]:plan.missing;
   // A teammate's file can be here as a small copy, or not at all yet.
   const copies=seq.data.assets.filter(a=>plan.sources.has(a.id)&&a.small&&validPath(a)),coming=missing.filter(a=>abroad(a));
   const generation=seq.data.clips,origin=doc.id;
   const opts=select('Export format',list.map(v=>[v.id,v.name+(v.available?'':' · unavailable')]),choice.id,id=>{profile=id;draw();});
   const extra=list.filter(p=>!p.common);
   if(extra.length){
    const more=el('optgroup');more.label='Professional';
    more.append(...[...opts.options].filter(o=>extra.some(p=>p.id===o.value)));opts.append(more);opts.value=choice.id;
   }
   const purpose=identify(el('p','muted',choice.about),'FormatAbout');attr(opts,'aria-describedby',purpose.id);
   view.replaceChildren(tabs,field('Format',opts),purpose);
   if(every.some(p=>!p.common))view.append(check('Professional formats',allFormats,v=>{allFormats=v;draw();},moreOf[tab]));
   let sizeIssue='';
   if(!choice.action){
    if(choice.video){
     const sizes=[[seq.data.width,seq.data.height]];
     for(const target of [4320,2160,1080,720,540,360]){
      const small=Math.min(seq.data.width,seq.data.height);
      if(target>=small)continue;
      const x=Math.round(seq.data.width*target/small/2)*2,y=Math.round(seq.data.height*target/small/2)*2;sizes.push([x,y]);
     }
     view.append(field('Dimensions',select('Dimensions',sizes.map(([w,h],i)=>[w+'x'+h,w+' × '+h+(i?'':' · original')]),width+'x'+height,v=>{
      [width,height]=v.split('x').map(Number);draw();
     })));
     const [w,h]=choice.minimum,step=choice.widthStep;
     if(width<w||height<h)sizeIssue='This format needs at least '+w+' × '+h+' pixels. Choose a larger size or another format.';
     else if(width%step)sizeIssue='This format needs a width that divides by '+step+', and this one is '+width+'. Choose another size or ProRes.';
    }
    if(choice.alpha)view.append(check('Transparent background',alpha,v=>{alpha=v;}));
    if(choice.video&&seq.data.clips.some(c=>c.kind==='caption'&&!c.hidden&&!getTrack(c.track)?.hidden))view.append(check('Draw captions in the picture',burn,v=>{burn=v;draw();},burn?'':'Export the captions as an SRT or VTT file under Project.'));
    if(choice.audio&&!choice.video)view.append(field('Sound',select('Sound source',plan.routes,bus,v=>{bus=v;draw();})));
    if(!choice.still&&hasRange())view.append(field('Range',select('Export range',[['all','Entire movie'],['range','In to out']],range?'range':'all',v=>{range=v==='range';draw();})));
    const frames=choice.still?1:range&&hasRange()?doc.last-doc.first:duration();
    // Loops above this rate play too slowly in browsers, so the export uses fewer frames.
    const fast=choice.maxRate&&seq.fps>choice.maxRate,shown=fast?Math.max(1,Math.round(frames*choice.maxRate/seq.fps)):frames;
    const summary=choice.still?'Frame '+clock(Math.min(seq.at,duration()-1)):shorten(sec(frames),3)+' s'+(choice.video?' · '+shown+' frames · '+shorten(fast?choice.maxRate:seq.fps,3)+' fps':'');
    view.append(el('p','movie-spec',summary));
    if(!choice.available)view.append(el('p','muted','This PC cannot make this format. FFmpeg is missing '+choice.missing.join(', ')+'.'));
   }
   const issue=sizeIssue||plan.issue;
   if(issue)view.append(el('p','muted movie-about',issue));
   const held=missing.filter(a=>a.held),gone=missing.length-held.length-coming.length;
   const originals=copies.length+coming.length?originalsPart(copies,coming,choice.action==='archive'):null;
   if(originals)view.append(originals.part);
   exporting={tell(){
    if(!view.isConnected||epoch!==serial)return;
    const here=id=>{const a=assets.get(id);return !a?'gone':validPath(a)?a.small?'small':'whole':abroad(a)?'far':'no';};
    if(origin===doc.id&&originals&&(originals.asked()!==originals.was||[...copies,...coming].some(a=>here(a.id)!==(copies.includes(a)?'small':'far')))){
     if(pressed&&view.contains(pressed)){late=true;return;}
     return draw();
    }
    originals?.tell();
   }};
   if(gone)view.append(btn('Relink unavailable originals','link',()=>libraryPanel(true),'Relink '+gone+' missing source'+(gone===1?'':'s')));
   if(held.length)view.append(el('p','muted movie-about',label(held[0].name)+(held.length>1?' and '+(held.length-1)+' more':'')+': '+heldNote(held[0])),
    btn('Check the files that are in use again','redo',async()=>{recheck();await loading;if(wrap.isConnected&&epoch===serial)draw();},'Try again'));
   const save=btn('Start local export','export',async()=>{
    if(loading)await loading;
    if(serial!==epoch||origin!==doc.id||generation!==seq.data.clips){
     signal('The movie changed. Review this export before starting.');return exportMovie();
    }
    save.disabled=true;
    try{
     const opts={start:span[0],end:span[1],width,height,bus,alpha:!!(choice.alpha&&alpha)};
     const args=renderArgs(profile,opts,choice,burn||!choice.video||!!choice.action);
     const job=await submit(choice.action||'render',args);
     if(serial===epoch&&origin===doc.id)queuePanel().catch(signal);
     completed(job.id).then(result=>{
      if(panelContext!=='queue')signal(result.name+' is ready in Exports.');
     }).catch(signal);
    }finally{save.disabled=false;}
   },choice.action==='archive'?'Build portable copy':copies.length?'Export '+choice.ext.toUpperCase()+' with small copies':'Export '+choice.ext.toUpperCase(),originals?'':'commit');
   save.disabled=!choice.available||missing.length>0||!!issue||choice.action==='archive'&&copies.length>0;
   view.append(save,btn('See all export jobs','list',queuePanel,'Exports'));
   view.append(el('p','muted movie-about',(report?report.version+' · ':'')+'Local encoding'));
  }
  if(report)draw();else await load();
 }
 function releasePreview(){
  const was=preview;
  if(!was)return;
  preview=null;
  if(was.player){was.player.pause?.();was.player.removeAttribute('src');was.player.load?.();}
  was.cover?.remove();controls.PreviewRow.hidden=true;
  if(was.id)call(was.ready?'release':'cancel',{id:was.id}).catch(()=>{});
  if(!was.ready&&was.id)completed(was.id,true).catch(()=>{}).finally(()=>call('release',{id:was.id}).catch(()=>{}));
  plane?.classList.remove('movie-proof');
 }
 // Play a finished file in the viewer. Done goes back to where it was opened.
 function watchFile(path,name,at=0,back=null){
  if(!active())activate();
  closeTool();pause();releasePreview();
  const player=el('video'),cover=el('div','movie-proof-content'),current=preview={id:null,ready:true,still:false,player,cover,back};
  controls.PreviewRow.hidden=false;controls.Compare.hidden=true;controls.PreviewLabel.textContent=name;
  player.controls=true;player.muted=!audible;player.playsInline=true;
  player.onloadedmetadata=()=>{if(at)player.currentTime=at;};
  player.onerror=()=>{if(preview===current){donePreview();signal('Studio cannot play this file here. Save a copy and open it in a video player.');}};
  cover.append(player);plane.append(cover);plane.classList.add('movie-proof');
  player.src=fileSource(path);player.play().catch(()=>{});player.focus({preventScroll:true});
 }
 function donePreview(){const back=preview?.back;releasePreview();showPicture();if(back)safe(back)();}
 async function renderPreview(still=false){
  still=still===true;
  if(loading)await loading;
  if(!duration())throw Error('Place a clip or title first.');
  closeTool();pause();releasePreview();
  const source=seq.data,ratio=source.width/source.height;
  const factor=still?1:Math.min(1,1280/source.width,720/source.height);
  const width=Math.max(16,Math.round(source.width*factor/2)*2),height=Math.max(16,Math.round(source.height*factor/2)*2);
  const start=still?Math.min(seq.at,duration()-1):hasRange()?doc.first:seq.at>=duration()-1?0:seq.at;
  const end=still?start+1:Math.min(hasRange()?doc.last:duration(),start+position(60));
  const current={id:null,ready:false,still},span={start,end,width,height};
  preview=current;
  controls.PreviewRow.hidden=false;controls.PreviewLabel.textContent='Preparing preview…';
  controls.Compare.hidden=true;
  try{
   const job=await submit('preview',{...renderArgs('web',span,{video:true,audio:!still}),still});
   current.id=job.id;
   if(preview!==current){await call('cancel',{id:job.id});return;}
   const result=await completed(job.id,true);
   if(preview!==current)return;
   current.ready=true;
   const cover=el('div','movie-proof-content'),player=el(still?'img':'video');
   current.cover=cover;current.player=player;
   if(!still){player.controls=true;player.muted=!audible;player.playsInline=true;}
   else player.alt='Final composited frame';
   player.onerror=()=>signal('The local player could not open this preview.');
   player.src=fileSource(result.path);
   cover.append(player);plane.append(cover);plane.classList.add('movie-proof');
   controls.PreviewLabel.textContent=still?'Output frame · '+clock(start):'Rendered preview · '+clock(start)+' – '+clock(end);
   if(still){
    const clip=seq.clip,a=media(clip);
    const sourcePlate=pool.get(clip?.id),paused=sourcePlate?.still;
    const plate=paused&&a&&sourcePlate.shown===sampleTag(a,stillClock(a,clip,start))?sourcePlate.content.src:'';
    if(clip&&a&&visual(clip)&&validPath(a)&&clip.at<=start&&M.end(clip)>start&&(!paused||plate)){
     const original=el(a.kind==='image'||plate?'img':'video','movie-compare');
     if(a.kind!=='image'&&!plate){original.muted=true;original.onloadedmetadata=()=>{original.currentTime=clip.kind==='video'?M.previewTime(a,M.sourceAt(clip,start,seq.fps)):M.sourceAt(clip,start,seq.fps);};}
     original.src=plate||fileSource(a.path);original.hidden=true;cover.append(original);
     const line=el('span','movie-compare-line');line.hidden=true;cover.append(line);
     controls.Compare.hidden=false;controls.Compare.value=0;
     controls.Compare.oninput=()=>{
      const amount=controls.Compare.valueAsNumber;original.hidden=line.hidden=amount<=0;
      original.style.clipPath='inset(0 '+(100-amount)+'% 0 0)';line.style.left=amount+'%';
      controls.PreviewLabel.textContent=amount>0?'Source   /   Output':'Output frame · '+clock(start);
     };
    }
   }
   if(!still)player.play().catch(()=>{});
  }catch(e){if(preview===current){releasePreview();signal(e);}}
 }

 const bindings=()=>M.keyMap(state.settings?.movieShortcuts,state.settings?.shortcuts);
 function hintFor(id){
  const row=bindings().byAction.get(id);
  return row&&!row.conflict?row.binding:'';
 }
 function keyTitles(){
  const map=bindings();
  for(const [key,id,name] of [['Play','play',playing?'Pause':'Play'],['Back','previous','Back one frame'],['Next','next','Forward one frame'],
    ['Split','split','Split at playhead'],['Blade','blade','Blade tool'],['Fit','fit','Fit timeline'],['In','in','Mark range start'],
    ['Out','out','Mark range end'],['Marker','marker','Add marker'],['Transfer','export','Review local export'],
    ['Guide','guide','Toggle thirds grid'],['Snap','snap','Snap to cuts and markers'],['Proof','proof','Compare the current output frame'],
    ['Layers','compare','Return to layers'],['Program','compare','Compare with program']]){
   const button=controls[key],item=map.byAction.get(id);if(!button)continue;
   button.title=item.conflict?name:name+' · '+item.binding;
   attr(button,'aria-label',key==='Play'?name+' movie':name);
   if(item.conflict)button.removeAttribute('aria-keyshortcuts');
   else attr(button,'aria-keyshortcuts',item.binding.replace('Ctrl+','Control+'));
  }
 }
 function occupiedBy(owner){
  return owner?.global?(typeof shortcutLabels!=='undefined'?shortcutLabels[owner.global]:null)||'a Studio shortcut':owner?.name||'another command';
 }
 function keysPanel(){
  const wrap=body(),filter=input('Find a movie shortcut','',()=>{},'search'),message=el('p','muted movie-key-message');
  filter.placeholder='Find an action or key';attr(message,'role','status');
  const list=el('div','movie-key-list'),fields=new Map();
  const reset=btn('Restore all movie shortcuts','undo',()=>save({}),'Use defaults');
  const history=[];
  const back=btn('Undo shortcut change','undo',()=>save(history.pop(),false),'Undo');
  back.disabled=true;
  wrap.append(filter,message,list,row(reset,back));
  message.textContent='Choose a field, then press a key combination.';
  function save(next,remember=true){
   if(!next)return;
   if(remember)history.push(state.settings.movieShortcuts||{});
   state.settings.movieShortcuts=next;
   back.disabled=!history.length;
   saveSettings();keyTitles();refreshKeys();
   message.textContent='Timeline shortcuts updated.';
  }
  function refreshKeys(){
   let shown=0;
   const q=filter.value.trim().toLowerCase();
   const map=bindings();
   for(const [id,{line,field,restore}] of fields){
    const {name,base,binding,conflict}=map.byAction.get(id);
    field.value=binding;
    attr(field,'aria-invalid',String(!!conflict));
    field.title=conflict?'Reserved for '+occupiedBy(conflict):'Press a new combination';
    restore.hidden=binding===base;
    line.hidden=!!q&&!(name+' '+binding).toLowerCase().includes(q);
    if(!line.hidden)shown++;
   }
   for(const section of list.querySelectorAll('section'))section.hidden=!section.querySelector('.movie-shortcut:not([hidden])');
   list.querySelector('.movie-no-keys').hidden=shown>0;
   reset.disabled=!Object.keys(state.settings.movieShortcuts||{}).length;
  }
  function change(id,key){
   try{
    const {next,taken}=M.keyOverride(state.settings.movieShortcuts,state.settings.shortcuts,id,key);
    if(taken){message.textContent=key+' is already used by '+occupiedBy(taken)+'.';return;}
    save(next);
   }catch(e){message.textContent=e.message;}
  }
  let section;
  for(const {id,name,base,group:heading} of bindings().byAction.values()){
   if(heading){section=el('section');section.append(el('h4','',heading));list.append(section);}
   const line=el('div','movie-shortcut');
   const field=input(name+' shortcut','',()=>{});field.readOnly=true;
   const restore=btn('Restore '+name+' to '+base,'undo',()=>change(id,base));
   field.onkeydown=e=>{
    if(e.key==='Escape'||e.key==='Tab')return;
    e.preventDefault();e.stopImmediatePropagation();
    if(e.repeat||e.isComposing||['Shift','Control','Meta','Alt','Dead'].includes(e.key))return;
    change(id,shortcutText(e));
   };
   field.onfocus=()=>{if(field.getAttribute('aria-invalid')==='true')message.textContent=field.title;};
   line.append(el('span','',name),field,restore);
   section.append(line);fields.set(id,{line,field,restore});
  }
  list.append(el('p','muted movie-no-keys','No matching actions.'));
  const more=el('details','movie-key-more');
  more.append(el('summary','','Standard shortcuts and gestures'));
  for(const [binding,name] of [['1–9','Switch cameras in Angles'],['Ctrl+Z / Y','Undo or redo'],['Ctrl+C / V','Copy or paste a clip'],
    ['Shift+Delete','Remove time across tracks'],['Shift + edge','Ripple the cut'],['Alt + edge','Roll the cut'],['Alt + drag','Bypass snapping']]){
   more.append(row(el('span','',name),el('kbd','',binding)));
  }
  wrap.append(more);
  filter.oninput=refreshKeys;refreshKeys();
  panel('keys','Movie shortcuts',wrap);filter.focus();
 }
 const changes=new Set(['blade','split','title','remove','ripple','duplicate','link','unlink','marker','paste','media','angles','mix','undo','redo']);
 // The list of layers is where one was just removed, so undo works there too.
 function panelUndo(e){
  if(panelContext!=='capture'||!e.target.closest?.('#utility')||e.target.closest('input,select,textarea')||!commandMode()||menuBox||e.defaultPrevented||e.repeat)return;
  const action=bindings().bindings.get(M.chord(shortcutText(e)));
  if(action!=='undo'&&action!=='redo')return;
  e.stopImmediatePropagation();e.preventDefault();
  safe(()=>{const at=captureRow();if(undo(action==='redo'))capturePanel(at);})();
 }
 function keyboard(e){
  panelUndo(e);
  if(!commandMode()||!$('countdown').hidden||menuBox||e.defaultPrevented||e.isComposing||!e.key||
     e.target.closest('input,select,textarea,[contenteditable]:not([contenteditable="false"]),#aiPanel,#utility:not([data-panel=movie-captions]),#side,#appMenu,#askMenu'))return;
  if(e.code==='Escape'){
   if(layerDrag){finishPicture(false);}
   else if(drag)timeEnd(false);
   else if(preview)donePreview();
   else if(panelContext&&panels.front())closeTool();
   else if(toolHost?.keys(e)){}
   else if(blade){blade=false;controlsState();}
   else if(seq.selected)selectClip(null);else return;
   e.stopImmediatePropagation();e.preventDefault();return;
  }
  if(toolHost?.keys(e)){e.stopImmediatePropagation();e.preventDefault();return;}
  if(e.key==='ContextMenu'||e.key==='F10'&&e.shiftKey){
   const at=seq.clip&&clips.querySelector('[data-item="'+seq.selected+'"]');
   if(!at||e.target!==document.body&&!rail.contains(e.target)&&!canvas.contains(e.target)||e.target.closest('.movie-track-heading'))return;
   e.stopImmediatePropagation();e.preventDefault();menuKey=performance.now();clipMenu({currentTarget:at},seq.selected);return;
  }
  if(e.target.closest('button:not(.movie-block)')&&['Space','Enter'].includes(e.code)||!e.target.closest('.movie-block')&&pressesControl(e))return;
  const key=M.chord(shortcutText(e)),map=bindings(),global=map.occupied.get(key)?.global;
  if(angleMode&&mediaShown()&&/^[1-9]$/.test(key)&&(!global||global.startsWith('room_'))){
   const id=seq.data.angles?.tracks[Number(key)-1];
   if(id){e.stopImmediatePropagation();e.preventDefault();if(!e.repeat)safe(()=>switchTo(id))();return;}
  }
  const action=map.bindings.get(key);
  if(!action)return;
  const actions={
   play:()=>play(),pause,forward:()=>play(1),reverse:()=>play(-1),
   blade:()=>{blade=true;controlsState();},pointer:()=>{blade=false;controlsState();},
   previous:()=>showAt(seq.at-1,true),next:()=>showAt(seq.at+1,true),
   back:()=>showAt(seq.at-Math.round(seq.fps),true),ahead:()=>showAt(seq.at+Math.round(seq.fps),true),
   start:()=>showAt(0,true),end:()=>showAt(duration(),true),
   marker:()=>markerPanel(),title:()=>newText(),in:()=>mark('first'),out:()=>mark('last'),
   clear:()=>mark('both'),split,fit:fitTimeline,remove:()=>remove(false),ripple:()=>remove(true),
   larger:()=>zoom(1.35),smaller:()=>zoom(.74),properties:()=>seq.clip&&properties(seq.selected),
   undo:()=>undo(false),redo:()=>undo(true),duplicate:()=>duplicate(),
   link:()=>edit('Link clips',d=>M.groupSelection(d,[...selection],false)),
   unlink:()=>edit('Unlink clips',d=>M.groupSelection(d,[...selection],true)),
   media:()=>importMedia(),angles:()=>configureCameras(),mix,proof:()=>renderPreview(true),preview:()=>renderPreview(),
   compare:()=>jumpCapture(),guide:()=>controls.Guide.click(),snap:()=>controls.Snap.click(),
   export:exportMovie,copy:()=>copySelection(),paste:()=>pasteSelection()
  };
  const run=actions[action];
  if(!run)return;
  e.stopImmediatePropagation();e.preventDefault();
  if(inProgram()&&changes.has(action)){if(!e.repeat)safe(unlocked)();return;}
  if(!e.repeat||['previous','next','back','ahead'].includes(action))safe(run)();
 }
 function editMenu(e){
  if(inProgram())return captureMenu(e);
  menu(e,[['Title','text',()=>newText(),hintFor('title')],['Caption','caption',()=>newText('caption')],!!toolHost&&['Make captions from speech','caption',()=>toolHost.captions()],['Solid color','scene',()=>newText('solid')],
    ['Media or project','media',()=>importMedia(),hintFor('media')],!!animationHost&&['Animate','film',()=>animate()],['Nested movie','film',()=>nestOptions()],['Camera angles','video',configureCameras,hintFor('angles')],['Marker','mark',()=>markerPanel(),hintFor('marker')],
    ['Track settings','controls',()=>trackOptions(seq.clip?.track||seq.data.tracks[0].id)],'-',
    ['Review quiet sections','audio',reviewPauses],['Music mix','music',mix],['Clip settings','props',()=>properties()],
    ['Ask LogicCut','ai',()=>ask()]]);
 }
 function handleInput(wrapper){
  const search=el('div','movie-filter');
  binSearch=identify(el('input'),'Search');binSearch.type='search';binSearch.placeholder='Find media';attr(binSearch,'aria-label','Find media by name, bin or keyword');
  binSearch.oninput=()=>{binScroll=0;drawBin();};
  binFilter=select('Filter media',libraryFilters,binMode,v=>{binScroll=0;binMode=v;drawBin();});
  const filter=el('label','movie-filter-type');filter.append(icon('controls'),binFilter);
  search.append(icon('search'),binSearch,filter);
  binList=identify(el('div','movie-bin-list'),'Bin');
  binList.onscroll=()=>{const moved=Math.abs(binList.scrollTop-binScroll);binScroll=binList.scrollTop;if(seq.data.assets.length>100&&moved>0)drawBin();};
  const header=el('header','movie-bin-title');
  angleToggle=btn('Switch camera angles','video',openAngles,'Angles');
  angleMedia=btn('Add files to media library','new',()=>importMedia({binOnly:true}));
  header.append(btn('Movie library','chev',()=>angleMode?openAngles():library(),'Media','movie-bin-open'),angleToggle,angleMedia);
  const footer=el('div','movie-bin-foot');
  footnote=el('span','movie-bin-count');
  footSettings=btn('Open movie settings','controls',documentOptions,'Settings');
  footTake=btn('Take details','film',()=>capturePanel(),'Take details');
  footer.append(footnote,footSettings,footTake);
  browser.append(header,search,binList,footer,makeAngleDeck());
 }
 function addControl(host,id,hint,name,fn,caption='',cls=''){
  const b=identify(btn(hint,name,fn,caption,cls),id);
  controls[id]=b;host.append(b);return b;
 }
 function buildViewer(){
  viewer=identify(el('div','movie-viewer'),'Viewer');
  browser=identify(el('aside','movie-browser'),'Browser');attr(browser,'aria-label','Movie media');handleInput(browser);
  canvas=identify(el('div','movie-canvas'),'Canvas');
  plane=identify(el('div','movie-plane'),'Plane');attr(plane,'aria-label','Composited picture');
  plane.onpointerdown=pictureStart;
  plane.onpointermove=pictureMove;
  plane.onpointerup=()=>finishPicture();plane.onpointercancel=()=>finishPicture(false);plane.onlostpointercapture=()=>finishPicture(false);
  plane.ondblclick=safe(e=>{
   const id=e.target.closest('[data-layer]')?.dataset.layer,c=getClip(id);
   if(c){if(getTrack(c.track)?.nest)return nestOptions(getTrack(c.track).nest);if(['title','caption'].includes(c.kind))inlineText(id);else clipDouble(id);}
  });
  plane.oncontextmenu=e=>{e.preventDefault();e.stopPropagation();clipMenu(e,e.target.closest('[data-layer]')?.dataset.layer);};
  const intro=el('div','movie-intro');
  intro.append(el('h2','','Make the first cut'),
    el('p','','Start with a recording, a title or an existing project.'),
    row(btn('Open Scenes to record a take','camera',()=>showRoom('design'),'Scenes'),
        btn('Add a title','text',()=>newText(),'Title'),btn('Choose files','media',()=>importMedia(),'Open media','commit')));
  const top=el('div','movie-compare-bar');
  controls.PreviewRow=top;top.hidden=true;
  controls.PreviewLabel=el('span');
  controls.Compare=el('input');Object.assign(controls.Compare,{type:'range',min:0,max:100,step:1,value:0});
  attr(controls.Compare,'aria-label','Compare original source and export');controls.Compare.hidden=true;
  top.append(controls.PreviewLabel,controls.Compare,btn('Close preview','close',donePreview,'Done'));
  helpText=el('output','movie-hint');helpText.hidden=true;
  canvas.append(plane,intro,helpText,top);viewer.append(browser,canvas);root.append(viewer);
 }
 function buildTools(){
  transport=identify(el('div','movie-toolbar'),'Toolbar');
  const left=el('div','movie-tools movie-main-tools'),mid=el('div','movie-tools movie-player-tools'),right=el('div','movie-tools movie-extra-tools');
  const divider=host=>host.append(el('i','movie-divider'));
  addControl(left,'Library','Toggle media','library',()=>toggleMedia());
  addControl(left,'Insert','Insert into timeline','new',editMenu,'Add');
  const view=controls.View=el('div','movie-segments movie-view');
  attr(view,'role','group');attr(view,'aria-label','Take view');view.hidden=true;
  addControl(view,'Layers','Return to layers',null,e=>{if(inProgram())return jumpCapture(e);},'Layers');
  addControl(view,'Program','Compare with program',null,e=>{if(!inProgram())return jumpCapture(e);},'Program');
  left.append(view);
  divider(left);
  addControl(left,'Undo','Undo movie edit · Ctrl Z','undo',()=>undo());
  addControl(left,'Redo','Redo movie edit · Ctrl Y','redo',()=>undo(true));
  divider(left);
  addControl(left,'Split','Split at playhead · S','split',split);
  addControl(left,'Blade','Blade tool · B','cut',()=>{blade=!blade;controlsState();});
  addControl(left,'Cuts','Find cuts in this clip','cuts',()=>toolHost.cutsHere());
  addControl(left,'Captions','Make captions from speech','caption',()=>toolHost.captions());
  addControl(left,'Remove','Remove clip · Delete','remove',()=>remove());
  addControl(left,'Props','Clip settings · Enter','controls',()=>properties());
  addControl(left,'Snap','Snap to cuts and markers','snap',()=>{snap=!snap;remember();controlsState();});
  addControl(mid,'Time','Go to time',null,goto,'00:00:00:00','movie-time');
  addControl(mid,'Back','Back one frame · Left','back',()=>showAt(seq.at-1,true));
  addControl(mid,'Play','Play movie','play',()=>play());
  addControl(mid,'Next','Forward one frame · Right','next',()=>showAt(seq.at+1,true));
  controls.Total=el('span','movie-time movie-total');mid.append(controls.Total);
  addControl(mid,'Sound','Mute movie preview','sound',()=>{audible=!audible;if(preview?.player)preview.player.muted=!audible;controlsState();showPicture();});
  addControl(mid,'Loop','Loop the marked range or movie','loop',()=>{loop=!loop;controlsState();});
  addControl(right,'In','Mark range start · I','in',()=>mark('first'));
  addControl(right,'Out','Mark range end · O','out',()=>mark('last'));
  addControl(right,'Marker','Add marker · M','mark',()=>markerPanel());
  addControl(right,'Guide','Toggle thirds grid','guide',()=>{guide=!guide;remember();refresh(false);});
  addControl(right,'Warning','Check the rendered mix','audio',()=>{signal(monitorError);return renderPreview();});
  controls.Warning.hidden=true;
  addControl(right,'Proof','Compare the current output frame','photo',()=>renderPreview(true));
  divider(right);
  addControl(right,'Smaller','Zoom out · −','minus',()=>zoom(.7));
  addControl(right,'Fit','Fit timeline · Shift F','fit',fitTimeline);
  addControl(right,'Larger','Zoom in · +','new',()=>zoom(1.4));
  divider(right);
  addControl(right,'Transfer','Review local export · Ctrl+Shift+E','export',exportMovie);
  addControl(right,'Menu','More movie actions','more',generalMenu);
  transport.append(left,mid,right);root.append(transport);
  barStatus=btn('View export progress',null,queuePanel,'Rendering','movie-progress');
  barStatus.hidden=true;viewer.append(barStatus);
 }
 function buildTimeline(){
  timelineResize=el('div','movie-height');
  attr(timelineResize,'role','separator');attr(timelineResize,'aria-orientation','horizontal');attr(timelineResize,'aria-label','Resize timeline');
  timelineResize.tabIndex=0;
  timelineResize.onkeydown=e=>{
   if(!['ArrowUp','ArrowDown'].includes(e.key))return;
   e.preventDefault();timelineHeight+=e.key==='ArrowUp'?16:-16;timelineHeight=M.clamp(timelineHeight,143,tallest());remember();schedule();
  };
  timelineResize.onpointerdown=e=>{
   if(e.button!==0)return;
   const y=e.clientY,before=timelineHeight;
   timelineResize.setPointerCapture(e.pointerId);
   timelineResize.onpointermove=m=>{timelineHeight=M.clamp(before+y-m.clientY,143,tallest());schedule();};
   timelineResize.onlostpointercapture=()=>{timelineResize.onpointermove=null;remember();};
  };
  rail=identify(el('div','movie-rail'),'Rail');rail.tabIndex=0;
  attr(rail,'aria-label','Movie tracks');
  ruler=identify(el('div','movie-ruler'),'Ruler');
  clips=identify(el('div','movie-content'),'Content');
  rangeHover=el('div','movie-range');rangeHover.hidden=true;
  playhead=el('div','movie-playhead');
  clips.append(ruler,rangeHover,playhead);rail.append(clips);
  rail.addEventListener('wheel',e=>{
   if(e.ctrlKey||e.metaKey){e.preventDefault();zoom(e.deltaY>0?.82:1.22,e.clientX-rail.getBoundingClientRect().left-leftPad());}
   else if(e.shiftKey&&e.deltaY){e.preventDefault();rail.scrollLeft+=e.deltaY;}
  },{passive:false});
  rail.onscroll=()=>{if(!drag?.active)schedule();};
  rail.onpointerdown=timeStart;rail.onpointermove=timeMove;
  rail.onpointerup=()=>timeEnd();rail.onpointercancel=rail.onlostpointercapture=()=>timeEnd(false);
  rail.ondblclick=safe(e=>{
   const btn=e.target.closest('[data-item]')||document.elementFromPoint(e.clientX,e.clientY)?.closest('[data-item]');
   if(btn&&rail.contains(btn))clipDouble(btn.dataset.item);
  });
  rail.oncontextmenu=e=>{e.preventDefault();e.stopPropagation();clipMenu(e,e.target.closest('[data-item]')?.dataset.item);};
  root.insertBefore(timelineResize,transport);root.append(rail);
 }
 function install(){
  if(installed||panels.mode)return;
  installed=true;
  const room=document.querySelector('[data-view="edit"]');
  heading=room.querySelector('.room-heading');
  sourceToggle=identify(btn('Open the multitrack editor','film',()=>{
   const file=$('logiccutFile').value;
   if(file&&!seq.data.clips.length)return queueDrop(()=>addFiles([file]));
   activate();fitTimeline();
  },'New movie'),'Start');
  heading.insertBefore(sourceToggle,$('editMediaToggle'));
  root=identify(el('section','movie-workbench'),'Desk');
  attr(root,'aria-label','Movie editor');root.hidden=true;room.append(root);
  buildViewer();buildTools();buildTimeline();reindex();
  const observer=new ResizeObserver(()=>{
   if(!active())return;
   // 264 for the list and at least 560 for the picture, as in the other places.
   const narrow=root.clientWidth<820;
   if(narrow!==cramped){cramped=narrow;binOver=false;drawBin();}
   schedule();
  });
  observer.observe(root);observer.observe(canvas);
  // A pointer may cross the window edge before reaching the drag threshold.
  const endOutside=e=>{
   if(drag?.pointer===e.pointerId&&!drag.active&&!rail.contains(e.target))timeEnd(false);
   if(layerDrag?.pointer===e.pointerId&&!layerDrag.started&&!plane.contains(e.target))finishPicture(false);
  };
  for(const name of ['pointerup','pointercancel'])document.addEventListener(name,endOutside,true);
  window.addEventListener('blur',()=>{if(drag)timeEnd(false);if(layerDrag)finishPicture(false);});
  // What others changed meanwhile is drawn once the press or the typing is over.
  const free=()=>{pressed=null;if(late)setTimeout(follow,0);};
  document.addEventListener('pointerdown',e=>{pressed=e.target;},true);
  document.addEventListener('pointerup',free,true);document.addEventListener('pointercancel',free,true);
  $('utility').addEventListener('focusout',()=>{if(late)setTimeout(follow,0);});
  document.addEventListener('keydown',keyboard,true);
  // Windows also sends its own menu event for the menu key.
  document.addEventListener('contextmenu',e=>{if(performance.now()-menuKey<700){e.preventDefault();e.stopImmediatePropagation();}},true);
  document.addEventListener('visibilitychange',()=>{if(document.hidden){pause();preview?.player?.pause?.();}else if(active())schedule();});
  document.addEventListener('click',e=>{
   const b=e.target.closest('button');if(!b||!mode)return;
   if(active()&&b.id==='headerGrade'){
    e.preventDefault();e.stopImmediatePropagation();
    const visible=c=>c&&['image','video'].includes(c.kind)&&!c.hidden&&!getTrack(c.track).hidden;
    const c=visible(seq.clip)?seq.clip:ordered.flatMap(t=>trackWindow(t,seq.at,seq.at+1).reverse()).find(visible);
    if(c)properties(c.id,'color');else signal('Select a video or image to adjust its color.');
   }else if(active()&&b.id==='headerSound'){e.preventDefault();e.stopImmediatePropagation();mix();}
  },true);
  root.oncontextmenu=e=>{if(!e.target.closest('input,textarea,select,[contenteditable]')){e.preventDefault();e.stopPropagation();generalMenu(e);}};
  root.addEventListener('pointerdown',e=>{if(!e.target.closest('button,textarea,input,select,[contenteditable="plaintext-only"]'))rail.focus({preventScroll:true});});
 }
 let here=false;
 function room(){
  if(!installed||panels.mode)return;
  if(aside&&state.room==='edit'&&!(typeof animationDesk!=='undefined'&&animationDesk.active())){aside=false;mode=true;}
  document.documentElement.classList.toggle('movie-mode',active());
  root.hidden=!active();
  if(typeof animationDesk!=='undefined')animationDesk.toolbar();
  keyTitles();
  sourceToggle.querySelector('span').textContent=duration()?'Movie timeline':$('logiccutFile').value?'Edit in movie':'New movie';
  menuClose();
  if(active()){
   $('clipPlayer').pause();$('livePreviewImg').removeAttribute('src');$('scenePreviewImg').removeAttribute('src');
   if(lastRevision!==seq.revision)reindex();
   refresh();schedule();studioHeader.title();
  }else{
   // What the right column shows belongs to this movie.
   if(here&&String(panels.current()).startsWith('movie-'))panels.hide(false);
   binOver=false;toldFrame='';
   pause();releasePreview();clearPool();
  }
  here=active();
 }

 let audition=null;
 async function reviewPauses(){
  if(!active())activate();
  unlocked();
  const c=[seq.clip,...seq.data.clips].find(c=>c&&media(c)?.audio?.length&&validPath(media(c))&&!c.mute&&
   !getTrack(c.track).mute&&!c.reverse&&c.speed!==0&&getTrack(c.track).role!=='music');
  M.require(c,'Select a forward-playing dialogue clip with sound.');
  const a=media(c),reference=seq.revision,speed=c.speed??1;
  // While others edit too, the pauses stay right as long as this clip is as it was.
  const still=()=>seq.shared?liveEdit.same(getClip(c.id),c):reference===seq.revision;
  const lo=hasRange()?Math.max(c.at,doc.first):c.at,hi=hasRange()?Math.min(M.end(c),doc.last):M.end(c);
  const startAt=(c.src||0)+(lo-c.at)*speed/seq.fps;
  const span=Math.min(a.duration-startAt,(hi-lo)*speed/seq.fps);
  M.require(span>.01&&span<=7200,'Mark up to two hours of sound inside this clip.');
  const wrap=body(),result=el('div','movie-option-stack'),start=el('p','muted','Checking this clip…');
  wrap.append(start,result);
  panel('pauses','Review pauses',wrap,()=>{if(audition){audition=null;pause();}});
  const scan=await call('wave',{entry:{...entry(a),duration:a.duration,stream:c.audioTrack||0,window:{start:startAt,duration:span}}});
  if(!still()||!wrap.isConnected)return;
  const choices=new Set();
  const threshold=val(-42,-65,-12,draw),minimum=val(.8,.2,30,draw,.05),hold=val(.2,0,3,draw,.05);
  const startBox=group(title(c));
  startBox.append(field('Quiet below',threshold,'dBFS'),field('Minimum pause',minimum,'Seconds'),
   field('Keep each edge',hold,'Seconds'));
  start.replaceWith(startBox);
  function draw(){
   const list=M.pauseRegions(c,scan,seq.fps,threshold.valueAsNumber,minimum.valueAsNumber,hold.valueAsNumber,(getTrack(c.track).gain||0)+(seq.data.master||0));
   for(const p of list)p.overlap=seq.data.clips.some(v=>v.id!==c.id&&v.at<p.hi&&M.end(v)>p.lo&&!getTrack(v.track).mute&&!v.mute&&
     ['dialogue','picture'].includes(getTrack(v.track).role)&&media(v)?.audio?.length);
   choices.clear();result.replaceChildren();
   if(!list.length){result.append(el('p','muted','No internal pauses match these settings.'));return;}
   const lines=el('div','movie-pause-list');
   const apply=btn('Ripple selected pauses across tracks','cut',()=>{
    M.require(still(),'The movie changed. Review the current pauses first.');
    const selected=list.filter(p=>choices.has(p)&&!p.overlap);
    M.require(selected.length,'Select a pause first.');
    closeTool();
    edit('Remove reviewed pauses',d=>{for(const p of selected.reverse())M.splice(d,p.lo,p.hi,p.lo-p.hi);});
    showAt(selected.at(-1).lo,true);
   },'Remove selected time','commit');apply.disabled=true;
   const sum=el('p','muted','Listen to each cut. The change removes time from all tracks, including music.'+(list.length===300?' Showing the first 300 pauses.':''));
   for(const p of list){
    const choose=el('input');choose.type='checkbox';attr(choose,'aria-label','Mark pause at '+clock(p.lo));choose.disabled=p.overlap;
    choose.onchange=()=>{if(choose.checked)choices.add(p);else choices.delete(p);apply.disabled=!choices.size;};
    const listen=btn('Audition pause at '+clock(p.lo),'play',()=>{
     pause();loop=false;showAt(Math.max(lo,p.lo-position(.85)),true);
     audition={...p,stop:Math.min(hi,p.hi+position(.85))};play();
    });
    const labels=el('span','movie-pause-name');labels.append(el('span','',clock(p.lo)),el('small','muted',p.overlap?'Another voice may overlap':shorten(sec(p.hi-p.lo))+' s'));
    lines.append(row(choose,labels,listen));
   }
   result.append(sum,lines,apply);
  }
  draw();
 }
 function join(){
  if(!active())activate();
  unlocked();
  const list=linkedAssets();if(!list.length)return importMedia();
  const wrap=body(),chosen=[];
  wrap.append(el('p','muted','Select the sources in playback order.'));
  const make=btn('Append selected media','new',()=>{closeTool();return queueDrop(()=>addFiles(chosen));},'Append selected','commit');
  make.disabled=true;
  for(const a of list)wrap.append(check(a.name,false,yes=>{if(yes)chosen.push(a.path);else chosen.splice(chosen.indexOf(a.path),1);make.disabled=!chosen.length;}));
  wrap.append(make);panel('join','Join clips',wrap);
 }
 function assetLabel(rawId){
  if(!active()||loading||projectDesk.loading())return '';
  const a=M.get(seq.data.assets,rawId);
  if(!validPath(a))return '';
  const name=pathName(a.name||a.path).replace(/[\u0000-\u001f\u007f\u202a-\u202e\u2066-\u2069]/g,' ').trim();
  return name.length<=96?name:name.slice(0,76)+'…'+name.slice(-19);
 }
 function context(){return active()?M.context(seq):null;}
 async function action(a,s,run){
  if(!active())throw Error('Open the movie timeline first.');
  if(seq.busy||pending||loading||projectDesk.loading())throw Error('Finish the current movie change first.');
  run?.check?.();
  if(a.op==='export'){await exportMovie();return 'Review the format and destination in Export movie.';}
  const previous=seq.mine,id=doc.id;
  pause();
  const answer=M.execute(seq,a),next=seq.mine;
  if(previous!==next||a.op==='select')selection.clear();
  if(previous!==next)remember();
  if(seq.selected)selection.add(seq.selected);
  refresh();drawCursor(true);
  if(run?.steps){
   const step={label:'Movie · '+a.op,detail:answer};
   if(previous!==next&&!['undo','redo'].includes(a.op)){
    step.undo=async back=>{
     if(doc.id!==id||seq.mine!==(back?next:previous))throw Error('The movie changed. Use timeline history to review later edits.');
     if(!undo(!back,true))throw Error('This movie edit is no longer in history.');
    };
   }
   run.steps.push(step);
  }
  return answer;
 }
 async function prompt(input){
  if(!active())return null;
  const q=String(input).trim().replace(/[.?!]+$/,'');
  let command;
  let m;
  const message=reply=>({reply,engine:'Studio local tools',cards:[]});
  const color=s=>({red:'#DE4137',black:'#000000',white:'#FFFFFF',blue:'#3478F6',orange:'#F0873C',yellow:'#F4C649',green:'#28B66F',pink:'#EE5788',purple:'#8154D6',gray:'#808080',grey:'#808080'})[s.toLowerCase()]||(/^#[\da-f]{6}$/i.test(s)?s:null);
  const quoted=s=>s.trim().replace(/^["“]|["”]$/g,'');
  if((m=q.match(/^(?:cut|switch|change) (?:the )?(?:timeline |movie )?(?:to )?(?:camera|cam|angle)\s*#?\s*(\d{1,3})(?: at (?:the )?(playhead|cursor|\d+(?:\.\d+)?)(?: ?s(?:ec(?:onds?)?)?)?)?$/i))){
   const id=seq.data.angles?.tracks[Number(m[1])-1];
   if(!id)return message(seq.data.angles?'Choose one of the '+seq.data.angles.tracks.length+' camera numbers in Angles.':'Open Add → Camera angles and choose two or more recordings first.');
   command={op:'camera',track:id};
   if(m[2]&&/^\d/.test(m[2]))command.at=Number(m[2]);
  }else if((m=q.match(/^(?:place|insert) (?:the )?(?:movie |media |file )?(.+?) (?:on (?:the )?timeline )?at (?:the )?(playhead|cursor|\d+(?:\.\d+)?)(?: ?s(?:ec(?:onds?)?)?)?$/i))||
     (m=q.match(/^replace (?:the |this |selected )?clip (?:with|using) (.+)$/i))){
   const norm=s=>String(s).trim().toLowerCase().normalize('NFKC');
   const target=m[2]?m[1].match(/^(.+?) (?:on|onto) (?:the )?(.+?)(?: track)?$/i):null;
   const key=norm(quoted(target?.[1]||m[1]));
   const list=linkedAssets(),exact=list.filter(a=>norm(a.name)===key||norm(pathName(a.path))===key);
   const matches=exact.length?exact:list.filter(a=>norm(a.name).replace(/\.[^.]+$/,'')===key);
   if(matches.length!==1)return message(matches.length?'Several files have that name. Choose a source in Media.':'Open that file in this movie’s Media library first.');
   command={op:/^replace/i.test(q)?'swap':'place',asset:matches[0].id};
   if(m[2]&&/^\d/.test(m[2]))command.at=Number(m[2]);
   if(target){
    const track=seq.data.tracks.filter(t=>norm(t.name)===norm(quoted(target[2])));
    if(track.length!==1)return message('Choose a unique track name for the destination.');
    command.track=track[0].id;
   }
  }else if((m=q.match(/^(?:make|set|change|turn) (?:the |this |selected )?(?:movie )?(title|caption|text)(?: color)? (?:to )?(#[a-f\d]{6}|black|white|red|yellow|orange|blue|green|pink|purple|gr[ae]y)$/i))){
   const kind=m[1].toLowerCase();
   const match=c=>(kind==='text'?['title','caption'].includes(c.kind):c.kind===kind);
   const list=seq.clip&&match(seq.clip)?[seq.clip]:seq.data.clips.filter(c=>match(c)&&!getTrack(c.track).hidden&&!c.hidden&&c.at<=seq.at&&M.end(c)>seq.at);
   if(list.length!==1)return message('Select the title or caption you want to recolor.');
   command={op:'content',clip:list[0].id,color:color(m[2])};
  }else if((m=q.match(/^(?:set|change|rename) (?:the |selected |this )?(?:caption|title|text)(?: text)? (?:to|to read) ["“](.+?)["”]$/i)))command={op:'content',text:m[1]};
  else if((m=q.match(/^slip (?:the |selected |this )?clip (?:by )?([+-]?\d+(?:\.\d+)?) ?s(?:ec(?:onds?)?)?$/i)))command={op:'slip',value:Number(m[1])};
  else if(/^ripple (?:delete|remove) (?:the |selected |this )?clip$/i.test(q))command={op:'ripple'};
  else if(/^split (?:the |this |selected )?(?:clip|movie)(?: at (?:the )?(?:playhead|cursor|here))?$/i.test(q))command={op:'split'};
  else if((m=q.match(/^(?:split (?:the |this )?clip at|seek to|move (?:the )?playhead to) (\d+(?:\.\d+)?)(?: ?s(?:ec(?:onds?)?)?)?$/i)))
   command={op:/^split/i.test(q)?'split':'seek',at:Number(m[1])};
  else if((m=q.match(/^trim (?:the |this |selected )?clip (?:to|from) (\d+(?:\.\d+)?)s? (?:-|to|through) (\d+(?:\.\d+)?)s?$/i)))command={op:'trim',start:+m[1],end:+m[2]};
  else if((m=q.match(/^(mute|unmute|hide|show|remove) (?:the |this |selected )?(?:movie |timeline )?clip$/i))){
   const what=m[1].toLowerCase();command={op:what==='remove'?'remove':/mute/.test(what)?'mute':'hide',enabled:!['unmute','show'].includes(what)};
  }else if((m=q.match(/^(?:add|insert|create) (?:a )?(?:movie |timeline )?(title|caption)(?: saying| that says| reading)? ["“]?(.+?)["”]?$/i)))
   command={op:m[1].toLowerCase(),text:m[2]};
  else if((m=q.match(/^(?:set |change )?(?:the |this )?clip (?:volume|gain) (?:to )?([+-]?\d+(?:\.\d+)?) ?db$/i)))command={op:'gain',value:+m[1]};
  else if((m=q.match(/^(?:set |change )?(?:the |this )?clip speed (?:to )?(\d+(?:\.\d+)?)(%|x|×)$/i)))command={op:'speed',value:+m[1]/(m[2]==='%'?100:1)};
  else if(/^(?:duck (?:the )?music|lower (?:the )?music under (?:the )?(?:speech|voice|dialogue))$/i.test(q))command={op:'duck',enabled:true};
  else if(/^(?:review|remove|trim|cut) (?:the )?(?:pauses|silence|quiet sections)$/i.test(q)){
   await reviewPauses();return {reply:'Listen to each suggested cut, then choose which pauses to remove.',engine:'Studio local tools',cards:[]};
  }else if(/^export (?:the |this )?movie$/i.test(q))command={op:'export'};
  if(!command)return null;
  return studioCopilot.execute([{...command,tool:'movie'}],studioCopilot.context(),'Studio local tools');
 }
 return {install,keyTitles,active,room,name,serialize,restore,drain,beforeClose,importMedia,drop,dropAt,dropLeave,take,editTake,importSession,importIsolated,create,library,reviewPauses,join,source,
  suspend,animationBridge,toolBridge,shareBridge,importAnimation,rememberGrade,exportMovie,context,assetLabel,action,prompt,renderPreview,queue:queuePanel,shortcuts:keysPanel,open:activate,
  mediaList:()=>active()?{wanted:binOpen,over:cramped,open:mediaShown()}:null,toggleMedia};
})();
