'use strict';
// The selected scene keeps its editable surface. Other visible frames share
// a single video-only compositor. Panning does not create a view per source.
const sceneBoard=(()=>{
 const $=id=>document.getElementById(id),clamp=(x,a,b)=>Math.max(a,Math.min(b,x));
 const MAX_TILES=16,MAX_CACHED_PIXELS=8000000;
 const enabled=i=>sceneOutline.sourceOn(i)&&i.source.settings?.activated!==false;
 let viewport,content,strip,hint,activeCaption,ops;
 let mode='',scope='all',scale=1,dx=0,dy=0,lens=null,pan=null,layoutFrame=0,revision=0;
 let visible=[],signature='',batch=0,preview=null,paintTimer,flipTimer,requestTimer,heartbeat,scheduled=false;
 let busy=false,lastKey='',lastBeat=0,renderedAt=0,paintCount=0,issue='',currentVisible=true;
 const plates=new Map();
 const on=()=>!!mode;
 const wantsStream=()=>!on()||mode==='scenes'&&currentVisible;
 const available=()=>on()&&state.room==='design'&&!document.hidden&&!document.documentElement.classList.contains('cinema');
 const caption=g=>{const now=sceneOutline.doing(g);return g.name+(now?' · '+now:'');};
 function sources(){
  const all=state.studio.scenes,registry=new Map(all.map(g=>[g.id,g]));
  const result=new Map(),visited=new Set();
  function collect(g){
   if(!g||visited.has(g.id))return;
   visited.add(g.id);
   for(const i of g.items){
    if(!enabled(i))continue;
    if(sourceType(i.source)==='scene'){collect(registry.get(i.source.id));continue;}
    const src=i.source;
    if(!result.has(src.id)){
     const audio=sourceType(src)==='audio'||src.kind==='media'&&/\.(?:wav|mp3|m4a|aac|ogg|flac)$/i.test(src.settings?.local_file||'');
     result.set(src.id,{key:'input-'+src.id,scene:g,item:i,audio,name:src.name,request:audio?null:{scene:g.id,item:i.id}});
    }
   }
  }
  if(scope==='program')collect(current());
  else{collect(sceneDesk.scene());collect(current());for(const g of all)collect(g);}
  return [...result.values()];
 }
 function scenes(){
  const id=sceneDesk.scene()?.id;
  return state.studio.scenes.map(g=>({key:'scene-'+g.id,scene:g,selected:g.id===id,name:g.name,request:{scene:g.id}}));
 }
 function cancelLoad(){
  clearTimeout(requestTimer);clearTimeout(flipTimer);clearTimeout(heartbeat);clearInterval(paintTimer);
  if(preview){preview.onload=preview.onerror=null;preview.removeAttribute('src');preview=null;}
  lastKey='';lastBeat=0;revision++;scheduled=false;
 }
 async function send(entries,token){
  if(busy){scheduled=true;return;}
  busy=true;
  try{
   const meta=await api('design_board',{entries:entries.map(p=>p.req)});
   if(token!==revision||!available()||!entries.length)return;
   if(!/^http:\/\/127\.0\.0\.1:\d+\/preview\.mjpg\?token=[a-f0-9-]{36}$/.test(meta?.preview_url||''))throw Error('The shared preview is not ready.');
   lastBeat=performance.now();
   clearTimeout(heartbeat);heartbeat=setTimeout(()=>request(true),3400);
   if(preview?.getAttribute('src')===meta.preview_url)return;
   clearInterval(paintTimer);preview?.removeAttribute('src');
   const stream=preview=new Image();
   const {columns,rows}=meta;
   const paint=()=>{
    if(!available()||token!==revision||!stream.naturalWidth||!stream.naturalHeight||preview!==stream)return;
    const sw=stream.naturalWidth/columns,sh=stream.naturalHeight/rows;
    let done=0;
    for(const [i,p]of entries.entries()){
     if(!p.el.isConnected||!p.canvas)continue;
     const c=p.canvas,cap=Math.min(sw,Math.floor(Math.sqrt(MAX_CACHED_PIXELS/Math.max(1,visible.length)*16/9)));
     const w=Math.max(16,Math.min(cap,Math.ceil(p.w*devicePixelRatio))),h=Math.round(w*sh/sw);
     if(c.width!==w||c.height!==h){c.width=w;c.height=h;}
     const ctx=c.getContext('2d',{alpha:false});if(!ctx)continue;
     ctx.drawImage(stream,(i%columns)*sw,Math.floor(i/columns)*sh,sw,sh,0,0,w,h);
     c.hidden=false;p.el.classList.add('ready');
     p.el.classList.toggle('no-input',!!meta.slots?.[i]?.error);done++;
    }
    if(done){
     issue='';renderedAt=performance.now();paintCount++;
     if(visible.length>MAX_TILES&&!flipTimer)flipTimer=setTimeout(()=>{
      flipTimer=0;batch=(batch+1)%Math.ceil(visible.length/MAX_TILES);request();
     },1300);
    }
   };
   stream.onerror=()=>{if(token===revision){
    issue='Preview disconnected';status();clearInterval(paintTimer);preview=null;
    clearTimeout(heartbeat);heartbeat=setTimeout(()=>request(true),1400);
   }};
   stream.src=meta.preview_url;
   paintTimer=setInterval(paint,84);paint();status();
  }catch(err){
   if(token!==revision)return;
   issue=String(err.message||err);status();clearTimeout(heartbeat);heartbeat=setTimeout(()=>request(true),2000);
  }finally{
   busy=false;
   if(scheduled){scheduled=false;request(true);}
  }
 }
 function request(force=false){
  const start=batch*MAX_TILES;
  const group=available()&&state.studio?.obs_mode==='native'?visible.slice(start,start+MAX_TILES):[];
  const key=JSON.stringify(group.map(p=>p.req));
  if(!force&&key===lastKey)return;
  if(key!==lastKey){
   const prior=lastKey;
   cancelLoad();flipTimer=0;lastKey=key;
   if(!group.length&&!prior&&!busy&&!force)return;
  }
  if(busy){scheduled=true;return;}
  send(group,revision);
 }
 function updateVisible(next){
  const key=next.map(p=>p.key+'/'+p.req.scene+'/'+(p.req.item||'')).join(',');
  if(key===signature&&visible.every((p,n)=>p===next[n]))return;
  signature=key;visible=next;batch=0;
  // Only rebuild the native grid after panning settles.
  clearTimeout(requestTimer);requestTimer=setTimeout(()=>request(),88);
  status();
 }
 function status(){
  if(!strip)return;
  const pace=visible.length>MAX_TILES?' · Pictures take turns':'';
  const value=issue||((mode==='sources'?'All sources that are on':'All scenes')+pace);
  if(hint.textContent!==value)hint.textContent=value;
  hint.title=value;
  strip.querySelector('.program-filter').hidden=mode!=='sources';
  strip.querySelector('.program-filter').setAttribute('aria-pressed',String(scope==='program'));
 }
 function simulate(record,p){
  const s=record.item?.source;
  if(s&&webGraphics.is(s)){p.el.append(webGraphics.imageFor(s));return;}
  const c=p.canvas;if(!c)return;
  const sample=$('landscape');c.width=480;c.height=270;
  const ctx=c.getContext('2d');
  if(sample?.width)ctx.drawImage(sample,0,0,c.width,c.height);
  if(s?.kind==='color'){ctx.fillStyle=layerHex(s.settings.color);ctx.fillRect(0,0,c.width,c.height);}
  c.hidden=false;p.el.classList.add('ready');
 }
 function make(r){
  const el=button('',r.item?'Edit '+r.name+' in '+r.scene.name:'Edit '+r.name+' on canvas',async ev=>{
   const row=plates.get(r.key)?.record;if(!row||pan||ev.detail>1)return;
   if(row.item)return focus(row.scene.id,row.item.id);
   if(ev.ctrlKey||ev.metaKey)return focus(row.scene.id);
   await sceneDesk.open(row.scene.id,undefined,{board:true});
   viewport.focus({preventScroll:true});
  });
  el.className='board-plate';
  const header=node('span','board-caption'),name=node('span','row-name',r.name),meta=node('small','',r.item?r.scene.name:'');
  header.append(name,meta);el.append(header);
  const p={key:r.key,el,header,name,meta,req:r.request,record:r};
  if(r.item)el.dataset.boardSource=r.item.source.id;
  else el.dataset.boardScene=r.scene.id;
  el.oncontextmenu=guarded(async e=>{
   e.stopPropagation();e.preventDefault();const row=p.record;
   if(!row.item)return ops.sceneMenu(e,row.scene);
   await focus(row.scene.id,row.item.id);
   ops.layerMenu(e,sceneDesk.selected()[0]);
  });
  el.ondblclick=guarded(async e=>{e.preventDefault();e.stopPropagation();if(!r.item)await focus(r.scene.id);});
  if(r.audio){
   const wrap=node('div','board-audio'),meter=node('meter');
   meter.min=-72;meter.max=0;meter.value=-72;meter.dataset.boardMeter=r.item.source.id;
   meter.setAttribute('aria-label',r.name+' level');
   const said=node('small','','Audio');said.dataset.liveNumber='';
   wrap.append(roomTools.icon('mic'),meter,said);el.append(wrap);p.el.classList.add('ready');
  }else{
   const canvas=p.canvas=node('canvas');canvas.hidden=true;
   el.append(canvas);
   if(state.studio.obs_mode!=='native')simulate(r,p);
  }
  return p;
 }
 function place(p,r,x,y,w,h){
  p.record=r;p.req=r.request;p.w=w;
  const key=[x,y,w,h].join(':');
  if(p.rect!==key){
   p.rect=key;
   Object.assign(p.el.style,{width:w+'px',height:h+'px',transform:'translate('+x+'px,'+y+'px)'});
  }
  const label=r.item?r.name:caption(r.scene);
  if(p.name.textContent!==label)p.name.textContent=label;
  if(r.item&&p.meta.textContent!==r.scene.name)p.meta.textContent=r.scene.name;
  const accessible=r.item?'Edit '+r.name+' in '+r.scene.name:'Edit '+r.scene.name+' on canvas';
  if(p.el.getAttribute('aria-label')!==accessible)p.el.setAttribute('aria-label',accessible);
  p.el.title=r.item?r.name+' · '+r.scene.name:label+' · Click to edit, double-click to open';
  p.el.toggleAttribute('data-program',!r.item&&r.scene.id===current()?.id);
 }
 function arrangement(count,vw,vh,aspect){
  const n=Math.max(count,1);
  const gap=n>40?12:24,top=n>90?18:41;
  let best=0,cols=1,rows=1;
  const max=Math.min(n,Math.max(5,Math.ceil(Math.sqrt(n*vw/vh/aspect)*2.3)));
  for(let c=1;c<=max;c++){
   const r=Math.ceil(n/c);
   const w=Math.min((vw-(c-1)*gap)/c,(vh-r*top-(r-1)*9)*aspect/r);
   const preference=n===2&&c===2&&vw>vh*1.3?1.18:1;
   if(w*preference>best){best=w*preference;cols=c;rows=r;}
  }
  if(best<=0){
   cols=Math.max(1,Math.ceil(Math.sqrt(n*vw/vh/aspect)));rows=Math.ceil(n/cols);
   const cell=Math.min(vw/cols,vh/rows*aspect);
   return {cols,rows,width:Math.max(2,cell*.91),gap:cell*.09,top:cell*.05,spaceY:cell*.075};
  }
  const width=Math.min((vw-(cols-1)*gap)/cols,(vh-rows*top-(rows-1)*9)*aspect/rows);
  return {cols,rows,width:Math.max(3,width),gap,top,spaceY:9};
 }
 function layout(){
  if(!available())return;
  const rows=mode==='scenes'?scenes():sources();
  const vW=viewport.clientWidth,vH=viewport.clientHeight;
  if(!vW||!vH)return;
  const [fw,fh]=roomTools.frame(),aspect=fw/fh;
  const border=Math.max(16,Math.min(34,vW*.03)),vw=Math.max(64,vW-border*2),vh=Math.max(64,vH-126);
  const a=arrangement(rows.length,vw,vh,aspect);
  const width=a.width*scale,height=width/aspect,gap=a.gap*scale,top=a.top*scale;
  const stepY=height+(a.spaceY+a.top)*scale,stepX=width+gap;
  const totalW=stepX*a.cols-gap,totalH=stepY*a.rows-a.spaceY*scale;
  const cx=vW/2,cy=vh/2+50;
  dx=clamp(dx,-(totalW+vw)*.49,(totalW+vw)*.49);
  dy=clamp(dy,-(totalH+vh)*.49,(totalH+vh)*.49);
  const left=cx-totalW/2+dx,up=cy-totalH/2+dy+top;
  lens={cx,cy,totalW,totalH,width,aspect};
  const live=new Set(),next=[],frag=document.createDocumentFragment();
  let shown=false;
  const w=Math.max(3,Math.round(width)),h=Math.max(2,Math.round(height));
  content.toggleAttribute('data-small',w<135||top<23);
  content.toggleAttribute('data-tiny',w<68||top<11);
  for(let n=0;n<rows.length;n++){
   const row=rows[n];
   const x=Math.round(left+(n%a.cols)*stepX),y=Math.round(up+Math.floor(n/a.cols)*stepY);
   const inView=x+w>0&&x<vW&&y+h>0&&y<vH+26;
   if(row.selected){
    const surface=$('designSurface');
    Object.assign(surface.style,{width:w+'px',height:h+'px',left:x+'px',top:y+'px'});
    surface.toggleAttribute('data-small',w<180||top<23);
    surface.toggleAttribute('data-tiny',w<68||top<11);
    activeCaption.textContent=caption(row.scene);
    activeCaption.title=caption(row.scene)+' · Back to this scene';
    shown=inView;continue;
   }
   if(!inView)continue;
   let plate=plates.get(row.key);
   if(!plate){
    plate=make(row);plates.set(row.key,plate);frag.append(plate.el);
   }
   place(plate,row,x,y,w,h);
   live.add(row.key);
   if(row.request)next.push(plate);
  }
  for(const [key,p]of plates)if(!live.has(key)){p.el.remove();plates.delete(key);}
  content.append(frag);
  content.classList.toggle('no-active',!rows.length);
  if(currentVisible!==shown){currentVisible=shown;ops.stream();}
  $('designSurface').hidden=!shown;
  $('canvasZoom').textContent=Math.round(w/fw*100)+'%';
  $('canvasZoom').title='Focus selected scene · Ctrl 0';
  updateVisible(next);
 }
 function schedule(){
  if(layoutFrame||!available())return;
  layoutFrame=requestAnimationFrame(()=>{layoutFrame=0;layout();});
 }
 function magnify(factor,pt){
  if(!on()||!lens)return;
  const before=scale,r=viewport.getBoundingClientRect();
  scale=clamp(scale*factor,.35,Math.max(8,3600*before/lens.width));
  const k=scale/before;
  dx=dx*k+(pt?pt.x-r.left-lens.cx:0)*(1-k);
  dy=dy*k+(pt?pt.y-r.top-lens.cy:0)*(1-k);
  schedule();
 }
 function controls(){
  if(on()&&lens){
   $('canvasZoom').textContent=Math.round(lens.width/roomTools.frame()[0]*100)+'%';
   $('canvasZoom').title='Focus selected scene · Ctrl 0';
  }
 }
 function stateButtons(){
  $('allScenes')?.setAttribute('aria-pressed',String(mode==='scenes'));
  $('activeSources')?.setAttribute('aria-pressed',String(mode==='sources'));
  viewport.dataset.board=mode;
  strip.hidden=content.hidden=!mode;
  activeCaption.hidden=!mode;
 }
 function end(){
  if(!viewport)return;
  const had=on()||!!lastKey;mode='';pan=null;
  if(layoutFrame)cancelAnimationFrame(layoutFrame);layoutFrame=0;
  content.replaceChildren();plates.clear();visible=[];signature='';batch=0;issue='';lens=null;
  if(had){cancelLoad();flipTimer=0;request(true);}
  currentVisible=true;$('designSurface').hidden=false;$('designSurface').removeAttribute('data-small');$('designSurface').removeAttribute('data-tiny');stateButtons();
  if(had&&state.room==='design')ops.stream();
 }
 async function focus(id,item){
  end();
  if(id&&(id!==sceneDesk.scene()?.id||item))await sceneDesk.open(id,item);
  sceneDesk.fit(true);
  viewport.focus({preventScroll:true});
 }
 async function show(next){
  if(panels.mode||!state.studio)return;
  if(mode===next)return focus();
  if(state.room!=='design'){showRoom('design');await sceneDesk.open(sceneDesk.scene()?.id||current()?.id);}
  if(!sceneDesk.scene())return;
  if(document.documentElement.classList.contains('cinema'))toggleCinema(false);
  if(sceneDesk.busy())return;
  await sceneDesk.drain();sceneDesk.drawing();
  if(on())end();
  mode=next;scale=1;dx=dy=0;scope='all';renderedAt=0;paintCount=0;
  stateButtons();status();layout();viewport.focus({preventScroll:true});
 }
 function pointer(e){
  if(!available()||!lens||e.target.closest('#boardTools,#designControls'))return;
  const over=e.target.closest('#designSurface');
  if(over&&e.button===0&&!viewport.classList.contains('hand'))return;
  const mayPan=viewport.classList.contains('hand')||e.button===1;
  if(mayPan||!e.target.closest('.board-plate')){
   if(e.button!==0&&e.button!==1)return;
   e.stopPropagation();pan={id:e.pointerId,x:e.clientX,y:e.clientY,dx,dy};viewport.setPointerCapture(e.pointerId);
   viewport.focus({preventScroll:true});viewport.classList.add('dragging');
  }
 }
 function install(hooks){
  ops=hooks;viewport=$('designViewport');
  content=node('div','scene-board');content.id='sceneBoard';viewport.prepend(content);
  strip=node('div','board-tools');strip.id='boardTools';
  hint=node('span','board-hint');
  const filter=roomTools.action('Only what is showing','Only sources in the scene that is showing','scene',()=>{
   scope=scope==='all'?'program':'all';scale=1;dx=dy=0;layout();status();
  },'program-filter');
  strip.append(hint,filter,node('span','spacer'),
   roomTools.action('Fit all','Fit all visible frames','grid',()=>{scale=1;dx=dy=0;layout();}),
   roomTools.action('Back to the scene','Back to the scene · Esc','fit',()=>focus()));
  viewport.append(strip);
  activeCaption=roomTools.action('','Back to this scene',null,()=>focus(),'board-focus');$('canvasCaption').prepend(activeCaption);
  stateButtons();
  viewport.addEventListener('pointerdown',pointer,true);
  viewport.addEventListener('pointermove',e=>{
   if(!pan||pan.id!==e.pointerId)return;
   dx=pan.dx+e.clientX-pan.x;dy=pan.dy+e.clientY-pan.y;
   schedule();
  },true);
  for(const event of ['lostpointercapture','pointerup','pointercancel'])viewport.addEventListener(event,e=>{
   if(pan&&pan.id===e.pointerId){pan=null;viewport.classList.remove('dragging');}
  },true);
  document.addEventListener('visibilitychange',()=>{
   if(!on())return;
   if(document.hidden){cancelLoad();flipTimer=0;signature='';visible=[];request(true);ops.stream();}
   else{layout();ops.stream();}
  });
 }
 function meters(levels){
  if(mode!=='sources'||soundIsLive())return;
  for(const [id,r] of levels){
   const node=plates.get('input-'+id)?.el.querySelector('meter');
   if(!node)continue;
   node.value=r.available?r.smooth_db??r.db:-72;
   node.parentElement.querySelector('small').textContent=r.available?Math.round(r.db)+' dBFS':'No signal';
  }
 }
 return {install,on,layout,controls,magnify,end,focus,meters,schedule,wantsStream,overview:()=>show('scenes'),active:()=>show('sources'),
  sourceMode:()=>mode==='sources',stats:()=>({mode,scope,scale,dx,dy,visible:visible.length,tiles:plates.size,batch,feeds:preview?1:0,paintCount,renderedAt,issue})};
})();
