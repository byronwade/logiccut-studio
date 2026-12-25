'use strict';
// HTML and CSS live inside an inert SVG image. The editor supplies the clock,
// variables, animation and frame scheduler. Pasted markup never runs as app code.
const webGraphics=(()=>{
 const graphics=new Map(),updating=new Set(),drafts=new Set();
 async function drain(){
  for(const fn of drafts)await fn();
  for(let n=0;n<600&&updating.size;n++)await new Promise(resolve=>setTimeout(resolve,10));
  if(updating.size)throw Error('A graphic is still saving. Try again in a moment.');
 }
 const is=s=>s?.kind?.custom==='logiccut_graphic'||s?.kind==='graphic';
 const presets=[
  ['plain','Text','Edit directly on canvas','M4 8V5h16v3M12 5v14M8 19h8'],
  ['shape','Shape','Fill, stroke and corners','M4 4h16v16H4z'],
  ['voice','Talking character','Moves when you speak','M4 7q8-5 16 0v4q-2 10-8 10T4 11zM7 10l2 1m8-1-2 1m-5 4q2 2 4 0'],
  ['meter','Goal','Live progress','M3 8h18v8H3zM12 8v8'],
  ['lower','Name tag','Name and role','M3 6h18v12H3zM6 12h8m-8 3h5'],
  ['title','Big title','Large words','M5 7V4h14v3M12 4v16m-4 0h8'],
  ['timer','Timer','Movable countdown','M4 6h16v13H4zM8 3h8m-4 6v4l3 2'],
  ['countdown','Starting soon','Full screen with a countdown','M3 13a9 9 0 1 0 18 0 9 9 0 1 0-18 0M12 9v5l3 1M9 2h6'],
  ['break','Be right back','Full screen for a pause','pause'],
  ['clock','Clock','Local time','M3 12a9 9 0 1 0 18 0 9 9 0 1 0-18 0M12 7v5l4 2'],
  ['badge','Badge','Small label or logo','M3 7h18v10H3zM7 12h.5m3.5 0h6'],
  ['score','Scoreboard','Two teams','M3 6h18v12H3zM12 6v12M6 10h3m6 0h3'],
  ['chat','Live chat','Messages from viewers','M4 4h16v13H8l-4 4zM8 9h8m-8 3h5'],
  ['quote','Viewer comment','One message, large','ai'],
  ['end','Ending screen','Thanks and credits','M5 5h14v14H5zM9 9h6v6H9z'],
  ['custom','HTML graphic','HTML and CSS','M8 7l-5 5 5 5m8-10 5 5-5 5M14 4l-4 16']
 ];
 const defaults={
  voice:['Orbit','',380,356],plain:['Your text','',1120,215],shape:['','',560,320],meter:['Channel goal','Community progress',900,212],
  lower:['Your name','Host',860,174],title:['A new story','',1580,244],
  timer:['','',260,108],countdown:['Starting soon','',1920,1080],break:['Be right back','The show will resume shortly',1920,1080],
  end:['Thanks for watching','See you next time',1920,1080],clock:['','',330,90],
  badge:['LIVE','',246,78],score:['Home','Away',930,98],
  chat:['Live chat','',464,560],quote:['Featured comment','Viewer',920,220],custom:['Now playing','Studio session',860,160]
 };
 const colors=['#f4b675','#a7c1ff','#8bdaba','#ed8880','#c7b1ef','#f4f2ec'];
 const getTitle=p=>presets.find(i=>i[0]===p)?.[1]||'Graphic';
 const markup='<div class="tag"><b>{{title}}</b><span>{{subtitle}}</span></div>';
 const sheet='.tag { display:flex; align-items:center; gap:25px; height:100%; background:#202021; border-left:9px solid var(--accent); padding:30px; border-radius:16px; font-size:40px } .tag span {font-size:29px; opacity:.7}';
 const esc=s=>String(s??'').replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&apos;'}[c]));
 const validColor=(s,fallback)=>/^#[a-fA-F0-9]{6}$/.test(s)?s:fallback;
 const clock=()=>new Date().toLocaleTimeString([],{hour:'2-digit',minute:'2-digit',second:'2-digit',hour12:false});
 const countdown=s=>{
  const d=Math.max(0,Math.min(86400,Math.ceil((s.until-Date.now())/1000)||0));
  return (s.template==='timer'&&s.seconds>=3600?[Math.floor(d/3600),Math.floor(d/60)%60,d%60]:[Math.floor(d/60),d%60]).map(x=>String(x).padStart(2,'0')).join(':');
 };
 function initial(t='lower'){
  const [title,subtitle,width,height]=defaults[t];
  return {...graphicStyle.defaults,template:t,title,subtitle,width,height,accent:colors[0],ink:'#faf9f6',base:'#101113',opacity:100,size:100,
   ...(t==='chat'?{network:'auto',messageLimit:5,opacity:83,accent:'#99e1cd',size:100,radius:22,displayHeader:true,chatMode:'review'}:{}),
   ...(t==='custom'?{markup,css:sheet}:{}),...(t==='score'?{home:0,away:0}:{}),
   ...(t==='countdown'||t==='timer'?{seconds:300,restartOnTake:false,until:Date.now()+300000}:{})};
 }
 // Only basic HTML elements, class names and inert layout CSS can enter a graphic.
 // No URL, source, event, style attribute, script, SVG or external dependency.
 function custom(s,vars){
  const input=String(s.markup||''),css=String(s.css||'');
  if(input.length+css.length>14000||/<!|<\?/i.test(input)||/[<>\\@]|url\s*\(|image-set\s*\(|expression\s*\(/i.test(css))throw Error('Use simple HTML and CSS without embedded scripts or external resources.');
  const doc=new DOMParser().parseFromString('<div>'+input+'</div>','application/xml');
  if(doc.querySelector('parsererror'))throw Error('Check the HTML. Close every tag and use &amp; for an ampersand.');
  let count=0;
  function safe(el,depth){
   if(depth>16||++count>240)throw Error('Simplify this graphic. It has too many nested elements.');
   if(el.nodeType===3)return esc(el.textContent).replace(/\{\{(title|subtitle|clock|countdown)\}\}/g,(_,k)=>vars[k]);
   if(el.nodeType!==1||!/^(div|span|small|p|b|strong|i|em|br|h[1-6]|section|article|header|footer)$/.test(el.localName)
    ||[...el.attributes].some(a=>a.name!=='class'||!/^[\w -]{0,100}$/.test(a.value)))throw Error('Use text and layout elements with class names only.');
   const c=el.getAttribute('class');
   return '<'+el.localName+(c?' class="'+esc(c)+'"':'')+'>'+[...el.childNodes].map(n=>safe(n,depth+1)).join('')+'</'+el.localName+'>';
  }
  return '<style>'+esc(css)+'</style>'+[...doc.documentElement.childNodes].map(n=>safe(n,0)).join('');
 }
 function raster(s){
  s=feedDesk.resolve(s);
  const {width:w,height:h}=s;
  if(!Number.isInteger(w)||!Number.isInteger(h)||w<32||h<24||w>4096||h>4096||w*h>8294400)throw Error('Use a graphic up to 3840 × 2160.');
  const a=validColor(s.accent,colors[0]),ink=validColor(s.ink,'#ffffff'),base=validColor(s.base,'#111111');
  const bg=base+Math.round(Math.max(0,Math.min(100,s.opacity??100))*2.55).toString(16).padStart(2,'0');
  const vars={title:esc(s.title),subtitle:esc(s.subtitle),clock:esc(clock()),countdown:countdown(s)};
  const p=Math.min(1.7,Math.max(.35,Number(s.size||100)/100));
  const t=vars.title,u=vars.subtitle;
  const font=(size,text,cap=w-90)=>Math.round(Math.max(16,Math.min(size*p,cap/Math.max(1,String(text).length*.59))))+'px';
  let body='';
  const chat=s.template==='quote';
  if(s.showCard)body=streamSetup.poster(s,{a,t,u,countdown:vars.countdown});
  else switch(s.template){
   case 'timer':{
    const digits=typeof s.timerTile==='number'?['0123456789: '[s.timerTile]||' ']:vars.countdown.split('');
    const size=Math.round(83*Math.max(.45,Math.min(1.05,p)));
    body='<div style="display:flex;width:100%;height:100%;align-items:center;font-size:'+size+'px">'+digits.map(v=>'<span style="width:52px;display:flex;justify-content:center">'+v+'</span>').join('')+'</div>';
   }break;
   case 'chat':body=chatOverlay.markup(s,{t,a,ink,bg,esc});break;
   case 'voice':body=streamer.voiceMarkup(s,{a,bg,ink});break;
   case 'custom':body=custom(s,vars);break;
   case 'plain':case 'shape':case 'meter':body=graphicStyle.body(s,{t,u,a,ink,base,bg});break;
   case 'lower':case 'quote':
    body='<div style="display:flex;flex-direction:column;justify-content:center;height:100%;padding:14px 36px;border-left:9px solid '+a+';background:'+bg+';border-radius:10px">'+
     (chat?'<b style="font-size:30px;color:'+a+'">'+u+'</b>':'')+
     '<b style="font-size:'+font(chat?45:58,chat?s.title.slice(0,32):s.title)+';line-height:1.15;letter-spacing:-.03em">'+t+'</b>'+
     (chat?'':'<span style="font-size:'+font(32,s.subtitle)+';opacity:.78;margin-top:7px">'+u+'</span>')+'</div>';break;
   case 'title':body='<div style="display:grid;place-items:center;align-content:center;height:100%;text-shadow:0 3px 15px #0007;text-align:center"><b style="font-size:'+font(114,s.title)+';letter-spacing:-.05em">'+t+'</b><span style="font-size:'+font(48,s.subtitle)+'">'+u+'</span></div>';break;
   case 'countdown':case 'end':case 'break':
    body='<div style="display:flex;flex-direction:column;align-items:center;justify-content:center;height:100%;background:radial-gradient(ellipse at 84% 145%,'+a+'8a,transparent 58%),radial-gradient(ellipse at 4% -70%,'+a+'73,transparent 62%),'+bg+'">'+
     '<span style="display:block;width:92px;height:7px;border-radius:5px;background:'+a+';margin-bottom:48px"></span>'+
     '<b style="letter-spacing:-.06em;line-height:1.04;font-size:'+font(148,s.title,w-200)+'">'+t+'</b>'+
     (s.template==='countdown'?'<span style="font:80px Consolas;letter-spacing:-.035em;color:'+a+';margin-top:56px">'+vars.countdown+'</span>':'')+
     '<span style="font-size:'+font(45,s.subtitle)+';opacity:.75;margin-top:22px">'+u+'</span></div>';break;
   case 'score':
    body='<div style="font-size:'+font(39,s.title.length>s.subtitle.length?s.title:s.subtitle,310)+';height:100%;display:flex;justify-content:space-around;align-items:center;background:'+bg+';border-radius:16px"><b style="width:38%;text-align:center">'+t+'</b><b style="color:'+a+';font-size:46px">'+esc(s.home)+' – '+esc(s.away)+'</b><b style="width:38%;text-align:center">'+u+'</b></div>';break;
   case 'clock':case 'badge':
    body='<div style="height:100%;display:flex;align-items:center;justify-content:center;background:'+bg+';border-radius:50px;font-size:'+font(s.template==='clock'?49:36,s.template==='clock'?'00:00:00':s.title,w-52)+';font-weight:600;letter-spacing:-.025em">'+(s.template==='badge'?'<span style="width:16px;height:16px;border-radius:50%;background:'+a+';margin-right:18px"></span>'+t:vars.clock)+'</div>';break;
   default:throw Error('This type of graphic is unavailable.');
  }
  const appearance=graphicStyle.family(s);
  const extra=s.template==='custom'||s.template==='shape'?'':('div,b,span,small,p{'+appearance+'} b{font-weight:'+Math.min(900,Math.max(100,Number(s.weight)||650))+'}');
  const xml='<svg width="'+w+'" height="'+h+'" xmlns="http://www.w3.org/2000/svg"><foreignObject x="0" y="0" width="100%" height="100%"><div xmlns="http://www.w3.org/1999/xhtml" style="opacity:'+Math.max(0,Math.min(1,(s.layerOpacity??100)/100))+';--accent:'+a+';color:'+ink+';width:'+w+'px;height:'+h+'px;overflow:hidden;font-family:Segoe UI,Arial,sans-serif;font-variant-numeric:tabular-nums"><style>*{box-sizing:border-box;margin:0;overflow-wrap:anywhere}'+extra+'</style>'+body+'</div></foreignObject></svg>';
  return 'data:image/svg+xml;charset=utf-8,'+encodeURIComponent(xml);
 }
 function scheduled(s){return s.template==='clock'||s.template==='countdown'&&s.until>=Date.now()-2000||s.template==='custom'&&/\{\{(clock|countdown)\}\}/.test(s.markup);}
 // A 4K image can be 33 MB of RGBA. Sending the compressed pixels
 // avoids holding up pointer events for the duration of a full copy.
 async function transfer(data){
  if(data.byteLength>=128*1024&&typeof CompressionStream==='function'){
   const stream=new Blob([data.subarray(104)]).stream().pipeThrough(new CompressionStream('deflate'));
   const zipped=await new Response(stream).arrayBuffer();
   if(zipped.byteLength+104<data.byteLength){
    const out=new Uint8Array(zipped.byteLength+104);
    out.set(data.subarray(0,104));out[7]|=128;out.set(new Uint8Array(zipped),104);
    return native('studio_graphic_frame',out.buffer);
   }
  }
  return native('studio_graphic_frame',data.buffer);
 }
 async function paint(source,force=false){
  if(!is(source)||panels.mode)return;
  const id=source.id,voice=source.settings.template==='voice',timer=source.settings.template==='timer',atlas=(voice||timer)&&native&&state.preview?.obs_live;
  const s=feedDesk.resolve(voice&&!atlas?{...source.settings,...streamer.reaction(id)}:source.settings);
  const key=JSON.stringify(s)+(s.template==='chat'?chatOverlay.version():'')+(atlas&&voice?'@'+streamer.voiceBinding(source):'');
  let g=graphics.get(id);
  if(!g){g={key:'',frame:null};graphics.set(id,g);}
  if(g.busy){g.pending=source;return;}
  if(!force&&g.key===key&&(!(scheduled(s)||timer&&!atlas)||g.tick===Math.floor(Date.now()/1000)))return;
  g.busy=true;
  try{
   const url=raster(s);
   g.tick=Math.floor(Date.now()/1000);
   if(!force&&url===g.frame&&g.key===key)return;
   const w=timer?52:s.width,h=timer?108:s.height;
   const img=new Image(w,h);
   if(!atlas){img.src=url;await img.decode();}
   if(native&&state.preview?.obs_live){
    const c=g.canvas||(g.canvas=node('canvas'));
    if(c.width!==w||c.height!==h){c.width=w;c.height=h;}
    const ctx=c.getContext('2d',{willReadFrequently:true});
    const stride=c.width*c.height*4,count=atlas?12:1;
    if(stride*count>3840*2160*4)throw Error('Choose a smaller voice graphic.');
    const data=new Uint8Array(stride*count+104),view=new DataView(data.buffer);
    view.setUint32(0,c.width+(atlas?0x80000000:0),true);view.setUint32(4,c.height,true);
    const ident=new TextEncoder().encode(id);if(ident.length>96)throw Error('Layer ID is too long.');
    data.set(ident,8);
    // One upload per style or source change. libobs picks a pre-rendered
    // mouth shape at frame rate, even with the operator window minimized.
    for(let i=0;i<count;i++){
     if(atlas){
      img.src=raster(timer?{...s,width:w,height:h,timerTile:i}:{...s,pulse:i%6,blink:i>=6});await img.decode();
     }
     ctx.clearRect(0,0,c.width,c.height);ctx.drawImage(img,0,0);
     data.set(ctx.getImageData(0,0,c.width,c.height).data,104+stride*i);
    }
    await transfer(data);
   }
   g.frame=url;g.key=key;
   for(const img of document.querySelectorAll('[data-web-layer]'))if(img.dataset.webLayer===id)img.src=url;
  }finally{
   g.busy=false;
   if(g.pending){const next=g.pending;g.pending=null;guarded(()=>paint(next))();}
  }
 }
 function synchronize(refill=false){
  if(!state.studio||panels.mode)return;
  const ids=new Set();
  for(const scene of state.studio.scenes)for(const item of scene.items){
   const s=item.source;
   if(!is(s)||ids.has(s.id))continue;
   ids.add(s.id);
   if(!updating.has(s.id))guarded(()=>paint(s,refill))();
  }
  for(const id of graphics.keys())if(!ids.has(id))graphics.delete(id);
 }
 function imageFor(s){
  const img=node('img','web-layer');img.dataset.webLayer=s.id;img.alt=s.name;img.draggable=false;
  try{img.src=graphics.get(s.id)?.frame||raster(s.settings);}catch{img.hidden=true;}
  return img;
 }
 function placement(item,at){
  const s=item.source.settings,[w,h]=roomTools.frame();
  const size=Math.min(w/1920,h/1080);
  const width=s.width*size,height=s.height*size;
  const point=s.template==='chat'?[w-width-w*.042,h*.925-height]:['clock','badge'].includes(s.template)?[w-width-w*.04,h*.06]:
   ['lower','quote','custom'].includes(s.template)?[w*.055,h*.92-height]:
   s.template==='score'?[(w-width)*.5,h*.055]:[(w-width)*.5,(h-height)*.5];
  return {...structuredClone(item.transform),bounds:[width,height],bounds_type:'scale_inner',pos:at?[at.x-width/2,at.y-height/2]:point};
 }
 async function add(template,scene=current(),overrides={},at=null,show=true){
  if(!scene)throw Error('Create a scene first.');
  const name=workspaceUI.distinct(getTitle(template));
  const settings={...initial(template),...overrides};
  if(template==='chat')settings.overlayId=crypto.randomUUID();
  if(template==='timer'){settings.width=settings.seconds>=3600?416:260;settings.height=108;}
  raster(settings);
  const same=projectDesk.stay(),item=await api('graphic_add',{scene:scene.id,name,settings});
  same();
  const transform=placement(item,at);
  await api('design_move',{scene:scene.id,changes:[{id:item.id,transform}]});
  item.transform=transform;
  await fullRefresh();panels.refresh();
  await paint(item.source,true);
  const fresh=state.studio.scenes.find(g=>g.id===scene.id);
  if(show){
   closeModal();
   if(state.room==='design')await sceneDesk.open(scene.id,item.id);
   edit(item.source,fresh);
  }
  return item;
 }
 const unsavedKey=source=>'graphic:'+source.id;
 const latest=source=>unsavedEdits.source(source.id)?.settings||source.settings;
 function fit(settings){
  if(settings.template==='timer'){settings.width=settings.seconds>=3600?416:260;settings.height=108;}
  return settings;
 }
 async function save(source,scene,settings,owner,retry){
  if(!is(source))throw Error('Choose a graphic.');
  fit(settings);
  raster(settings);
  const candidate={...source,settings};
  updating.add(source.id);
  try{
   if(retry)await api('retry_edit',{kind:'graphic',scene:scene.id,source:source.id,...retry},owner);
   else await api('tool',{tool:'obs_update_source_settings',arguments:{scene:scene.id,source:source.id,settings_patch:settings,refresh_browser:false}},owner);
   for(const s of state.studio.scenes)for(const item of s.items)if(item.source.id===source.id)item.source.settings={...settings};
   await paint(candidate);
   if(state.room==='design')sceneDesk.reconcile();panels.refresh();
  }finally{updating.delete(source.id);}
 }
 // Text typed on the canvas has no footer. Keep a failed title for review.
 async function saveTitle(source,scene,title,owner){
  const key=unsavedKey(source),old=unsavedEdits.get(key),live=latest(source);
  const {title:_,...values}=old?.values||{},{title:first,...base}=old?.base||{};
  try{
   await save(source,scene,{...live,title},owner);
   if(old)Object.keys(values).length?unsavedEdits.put({...old,values,base}):unsavedEdits.drop(key);
  }catch(e){
   unsavedEdits.put({...old,key,kind:'graphic',scene:scene.id,source:source.id,name:source.name,owner,draft:false,
    base:{...base,title:first??live.title},values:{...values,title},error:String(e.message||e)});
   throw e;
  }
 }
 function edit(source,scene=current()){
  if(!scene||!source||!is(source))return;
  if(panels.mode)return panels.post('graphic',{scene:scene.id,id:source.id});
  const {action,field}=roomTools;
  const wrap=node('div','graphic-editor source-settings'),preview=node('div','graphic-review');
  const owner=projectDesk.windowTicket(),key=unsavedKey(source),kept=unsavedEdits.get(key);
  const original=structuredClone({...latest(source),...kept?.values});
  let s={...original},committed={...s,...kept?.base},timer,queue,writing=false;
  let failed=kept?.error||'',sent=kept?.sent;
  const past=[],future=[];
  const message=node('small','muted','Saves as you type'),footer=node('div','control-footer');
  const undo=action('','Undo graphic change','undo',()=>historyMove(false)),redo=action('','Redo graphic change','redo',()=>historyMove(true));
  const warning=state.studio.scenes.filter(g=>g.items.some(i=>i.source.id===source.id)).length>1?
   node('p','shared-note','This graphic is shared. Changes appear in every scene using it.'):null;
  const thumb=imageFor(source);preview.append(thumb);
  const fields=new Map();
  const unsaved=unsavedEdits.actions(()=>key);
  footer.append(message,unsaved,undo,redo);wrap.append(preview);
  if(warning)wrap.append(warning);
  let editKey='',editTime=0,closed=false;
  const notes=()=>{undo.disabled=!past.length;redo.disabled=!future.length;};
  async function flush(){
   if(writing||!queue)return;
   const next=fit(queue);queue=null;writing=true;
   // Only send what changed here. Another scene may have edited the rest.
   const values={},base={};
   for(const k of new Set([...Object.keys(next),...Object.keys(sent||{})]))if(sent&&k in sent||JSON.stringify(next[k])!==JSON.stringify(committed[k])){
    values[k]=next[k];base[k]=committed[k];
   }
   try{
    if(Object.keys(values).length)await save(source,scene,{...latest(source),...values},owner,failed?{base,sent,values}:null);
    committed=next;failed='';sent=undefined;unsavedEdits.drop(key);say('Saved');
   }catch(e){
    failed=String(e.message||e);sent={...sent,...values};
    unsavedEdits.put({key,kind:'graphic',scene:scene.id,source:source.id,name:source.name,owner,base,sent,values,error:failed});
    say();if(closed)toast(source.name+' wasn’t saved. '+failed);
   }finally{writing=false;if(queue)flush();}
  }
  function say(text){
   message.textContent=failed?'Not saved. '+failed:text;message.className=failed?'source-error':'muted';unsaved.update();
  }
  function settled(how,e){
   if(how==='failed'){failed=e.error;say();return;}
   if(writing||queue||how==='refreshed'&&failed)return;
   failed='';sent=undefined;s=structuredClone(latest(source));committed={...s};
   if(how==='discarded')past.length=future.length=0;
   thumb.src=raster(s);updateFields();notes();say(how==='saved'?'Saved':'Change discarded');
  }
  function schedule(){
   notes();
   try{thumb.src=raster(s);}
   catch(e){message.className='source-error';message.textContent=e.message;}
   if(message.className==='muted')message.textContent='Saving…';
   queue={...s};clearTimeout(timer);timer=setTimeout(flush,150);
  }
  function change(patch,key){
   if(key!==editKey||performance.now()-editTime>600||!key){
    past.push({...s});if(past.length>60)past.shift();
   }
   editTime=performance.now();editKey=key;future.length=0;
   Object.assign(s,patch);
   schedule();
  }
  function updateFields(){
   for(const [key,el] of fields){
    if(el.type==='checkbox')el.checked=!!s[key];else el.value=s[key]??graphicStyle.defaults[key]??'';
    if(el._numeric)el._numeric.value=el.value;
   }
   refreshData?.(true);
  }
  function historyMove(forward){
   const stack=forward?future:past;if(!stack.length)return;
   (forward?past:future).push({...s});s=stack.pop();editKey='';updateFields();schedule();
  }
  function input(key,label,type='text',max=120){
   const control=node(type==='area'?'textarea':'input');
   if(type!=='area')control.type=type;else control.rows=4;
   control.value=s[key]??'';control.maxLength=max;
   control.oninput=()=>change({[key]:control.value},key);
   fields.set(key,control);
   const line=field(label,control);if(type==='area')line.classList.add('multiline');wrap.append(line);
  }
  function numeric(key,label,min,max){
   const control=roomTools.number(s[key],min,max,v=>change({[key]:v},key));
   fields.set(key,control);wrap.append(field(label,control));
  }
  if(s.template==='plain')input('title','Text','area',1024);
  else if(s.template==='chat'){
   input('title','Heading');
   chatOverlay.fields(wrap,fields,s,change);
  }else if(s.template==='shape'&&!['Freehand','Line'].includes(s.shape)){
   input('title','Label','text',200);input('ink','Text color','color');
  }
  else if(!['clock','shape','timer'].includes(s.template)){
   input('title',s.template==='score'?'Home':s.template==='quote'?'Comment':'Title');
   if(!['badge','voice','chat'].includes(s.template))input('subtitle',s.template==='score'?'Away':s.template==='quote'?'Name':'Subtitle');
  }
  if(s.template==='voice')streamer.voiceFields(wrap,fields,s,change);
  if(s.template==='meter')numeric('progress','Progress · %',0,100);
  if(s.template==='score'){
   for(const [k,name]of [['home','Home score'],['away','Away score']])numeric(k,name,0,999);
  }
  if(s.template==='countdown'||s.template==='timer'){
   numeric('seconds','Duration · seconds',1,86400);
   const restart=roomTools.flag(s.restartOnTake,v=>change({restartOnTake:v}));fields.set('restartOnTake',restart);
   wrap.append(roomTools.field('Restart on Program',restart));
   wrap.append(action('Restart countdown','Restart countdown','undo',()=>change({until:Date.now()+s.seconds*1000})));
  }
  if(s.template==='custom'){
   input('markup','HTML','area',6400);input('css','CSS','area',7000);
   wrap.append(node('small','muted','Use classes, text and layout tags. Insert {{title}}, {{subtitle}} or {{clock}}. Linked files and scripts stay off.'));
   numeric('width','Width',32,3840);numeric('height','Height',24,2160);
  }else if(!['shape','plain','meter'].includes(s.template))numeric('size','Type size · %',s.template==='timer'?45:35,s.template==='timer'?105:170);
  if(!['custom'].includes(s.template))graphicStyle.tools(wrap,fields,()=>s,change);
  let refreshData=(!['shape','clock','timer','chat'].includes(s.template))?feedDesk.binding(wrap,()=>s,change):null;
  const swatches=node('div','graphic-swatches');
  for(const value of colors){
   const swatch=button('','Accent '+value,()=>{change({[['plain','timer'].includes(s.template)?'ink':'accent']:value});updateFields();});
   swatch.style.setProperty('--swatch',value);swatches.append(swatch);
  }
  wrap.append(swatches);
  if(!['plain','timer'].includes(s.template))input('accent',s.template==='shape'?'Fill':'Accent','color');
  if(s.template!=='shape')input('ink','Text color','color');
  if(s.template!=='timer')input('base',s.template==='shape'?'Second color':'Background color','color');
  if(!['plain','shape','title','timer'].includes(s.template))numeric('opacity','Background · %',0,100);
  const dims=node('details','control-group');dims.append(node('summary','','Pixel size'));
  if(!['custom','timer'].includes(s.template)){
   numeric('width','Width',32,3840);dims.append(wrap.lastChild);
   numeric('height','Height',24,2160);dims.append(wrap.lastChild);
   wrap.append(dims);
  }
  wrap.append(action('Save to Plugins','Save this overlay to Plugins','layers',()=>feedDesk.save(s,source.name)));
  const place=action('Move on canvas','Move graphic on canvas','corner',async()=>{
   await flush();if(!rightColumn.following())panels.hide();await sceneDesk.open(scene.id,scene.items.find(i=>i.source.id===source.id)?.id);
  });
  const actions=node('div','control-row');actions.append(place,action('Ask','Ask about this graphic','ai',()=>roomTools.ask({kind:'graphic',name:source.name,id:source.id})));
  notes();wrap.append(actions,footer);
  drafts.add(flush);panels.utility('graphic',source.name,wrap,{id:source.id,scene:scene.id},()=>{drafts.delete(flush);closed=true;clearTimeout(timer);unsavedEdits.unwatch(key);flush();});
  unsavedEdits.watch(key,{visible:()=>!closed,sync:settled});if(failed)say();unsavedEdits.paint();
 }
 function library(scene,at){
  if(!panels.mode)return sourceLibrary.show(scene,'titles',at,true);
  const wrap=node('div','graphic-library');
  for(const [id,name,sub,icon] of presets){
   const b=roomTools.action('','Add '+name,icon,async()=>{
    b.disabled=true;try{await add(id,scene,{},at);}finally{b.disabled=false;}
   });
   const text=node('span','');text.append(node('b','',name),node('small','muted',sub));b.append(text);b.dataset.template=id;
   wrap.append(b);
  }
  for(const p of feedDesk.templates())wrap.append(roomTools.action(p.name,'Insert '+p.name,'layers',()=>feedDesk.apply(p,scene,at)));
  modal('Add graphic',wrap);
 }
 function install(){
  if(panels.mode)return;
  setInterval(()=>synchronize(false),500);
  chatOverlay.install();
 }
 return {install,drain,is,initial,presets,library,placement,imageFor,paint,add,edit,save,saveTitle,synchronize,raster};
})();
