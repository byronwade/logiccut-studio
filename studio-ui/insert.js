'use strict';
// One menu adds everything to a scene. It opens beside whatever was pressed,
// shows what people add most, and finds the rest by the words people use.
// The scene it adds to stays the same until the menu closes.
const sourceLibrary=(()=>{
 const $=id=>document.getElementById(id),getScene=id=>state.studio?.scenes.find(g=>g.id===id);
 const shapes={back:'M15 5l-7 7 7 7',next:'M9 6l6 6-6 6',pin:'M9 3h6l-1 6 4 5H6l4-5zM12 14v7',find:'M3 10a7 7 0 1 0 14 0 7 7 0 1 0-14 0M15 15l6 6',
  levels:'M4 10v4m4-8v12m4-15v18m4-14v10m4-7v4',cube:'M3 7l9-5 9 5v10l-9 5-9-5zM3 7l9 5 9-5m-9 5v10',titles:'M3 5h18v14H3zM6 15h7m-7-3h4'};
 // Its key, its name here, one line about it, the other words people look for, and what Search calls it.
 const things=[
  ['new:display_capture','Screen','Everything on one of your displays','monitor|desktop|display|game|share|presentation|screen capture|screen share'],
  ['new:window_capture','Window','One open program','app|application|program|game|slides|powerpoint|presentation|pdf|share|window capture'],
  ['new:camera','Camera','A webcam or a capture card','webcam|facecam|face cam|face|me|capture card|console|video input|camera picker'],
  ['new:audio','Microphone','Your voice','mic|voice|headset|talk|speak|sound|audio input|connect microphone'],
  ['new:application_audio','App sound','The sound of one program','app audio|application audio|discord|game sound|music|spotify|call|desktop sound'],
  ['graphic:plain','Text','Type on the picture','words|headline|caption|subtitle|label|note|emoji|type|title'],
  ['graphic:shape','Shape','A box, a circle, a line or an arrow','box|rectangle|circle|frame|border|line|arrow|star|triangle'],
  ['new:image','Picture','A photo, a logo or a drawing','image|photo|logo|drawing|watermark|sticker|png|jpg|jpeg'],
  ['new:media','Video or sound','A file from this PC','media|media file|clip|movie|song|music|sound effect|intro|outro|mp4|mov|mp3|wav|audio file'],
  ['new:browser','Web page','A website, your alerts or a widget','browser|website|url|link|overlay|alerts|widget|youtube|follower|donation|web address'],
  ['new:animation','Animation','A 3D character or a moving model','3d|character|robot|model|rig|motion|blender|cgi'],
  ['new:phone','Phone camera','Your phone as a camera','iphone|android|mobile|droidcam|webcam'],
  ['new:color','Background color','One flat color behind everything','solid color|colour|fill|backdrop|background'],
  ['graphic:lower','Name tag','A name and a role','lower third|name bar|banner|guest|title|caption'],
  ['graphic:title','Big title','Large words','headline|chapter|intro|title'],
  ['graphic:badge','Badge','A small label in the corner','logo|corner|live|channel bug|label|sticker'],
  ['graphic:countdown','Starting soon','A full screen with a countdown','countdown|opening|intro|waiting|soon','“Starting soon” screen'],
  ['graphic:break','Be right back','A full screen for a pause','brb|pause|break|break screen|away','“Be right back” screen'],
  ['graphic:end','Ending screen','A full screen for the end','end|end screen|outro|thanks|credits|bye|goodbye'],
  ['graphic:chat','Live chat','Messages from your viewers','stream chat|chat box|comments|viewers|messages'],
  ['graphic:quote','Viewer comment','One message, large','highlight|chat highlight|question|comment|quote'],
  ['graphic:meter','Goal','Progress toward a number','follower|donation|sub|subscriber|progress|progress bar'],
  ['graphic:score','Scoreboard','Two teams and their points','score|sports|match|game|points'],
  ['graphic:timer','Timer','Counts down on the picture','countdown|stopwatch|time'],
  ['graphic:clock','Clock','The time now','time|date|hour'],
  ['graphic:voice','Talking character','Moves when you speak','avatar|vtuber|voice character|puppet|character'],
  ['graphic:custom','HTML graphic','Your own HTML and CSS','html|css|code|web graphic|widget']
 ];
 const icons={'new:camera':'camera','new:audio':'mic','new:application_audio':shapes.levels,'new:animation':shapes.cube,'new:phone':'phone'};
 // What the menu shows first, in the order people build a scene.
 const front=[['new:display_capture','new:window_capture','new:camera','new:audio','new:application_audio'],
  ['graphic:plain','graphic:shape','new:image','new:media','page:titles','new:browser','new:animation'],['page:reuse','page:more']];
 const shelves=[['Titles',['graphic:lower','graphic:title','graphic:badge']],['Full screens',['graphic:countdown','graphic:break','graphic:end']],
  ['For viewers',['graphic:chat','graphic:quote','graphic:meter','graphic:score']],['Extras',['graphic:timer','graphic:clock','graphic:voice','graphic:custom']]];
 const pages={
  titles:{type:'page',id:'titles',name:'Titles and overlays',detail:'Name tags, full screens, chat and timers',icon:shapes.titles},
  reuse:{type:'page',id:'reuse',name:'From your scenes',detail:'Something you already made',icon:'copy'},
  more:{type:'page',id:'more',name:'More',detail:'Phone camera and background color',icon:'more'}
 };
 // The row on the first page that leads to each page.
 const door={titles:'page:titles',reuse:'page:reuse',more:'page:more',camera:'new:camera',microphone:'new:audio',display:'new:display_capture',window:'new:window_capture',web:'new:browser'};
 const kinds={
  camera:{title:'Camera',word:'camera',words:'webcam face',list:()=>deviceDesk.cameras(),key:'video_device_id',is:s=>sourceType(s)==='camera',icon:'camera',
   wait:'Looking for cameras…',none:'No camera found. Plug one in, or use your phone.',foot:['new:phone','do:cameras']},
  microphone:{title:'Microphone',word:'microphone',words:'mic voice sound',list:()=>deviceDesk.microphones(),key:'device_id',is:s=>s.kind==='audio_input',icon:'mic',
   wait:'Looking for microphones…',none:'No microphone found. Plug one in, then look again.',foot:['do:mics']},
  display:{title:'Screen',word:'display',words:'monitor desktop display',list:()=>deviceDesk.displays(),key:'monitor_id',is:s=>s.kind==='display_capture',icon:{kind:'display_capture'},
   wait:'Looking for displays…',none:'No display found.',foot:[]}
 };
 const ofThing={camera:'camera',audio:'microphone',display_capture:'display'};
 const doing={
  'do:cameras':{type:'do',id:'cameras',name:'Compare all cameras',icon:'grid',run:()=>deviceDesk.view(true)},
  'do:mics':{type:'do',id:'mics',name:'Test microphones',icon:shapes.levels,run:s=>deviceDesk.mics(s)},
  'do:again':{type:'do',id:'again',name:'Look again',icon:'undo',stay:true,run:()=>look(true)}
 };
 const quickKeys=['new:camera','new:audio','new:media','graphic:plain','graphic:shape'],quickNames={'new:media':'Media','new:audio':'Mic'};
 const icon=v=>typeof v==='string'?roomTools.icon(v):sourceGlyph(v);
 const keyOf=e=>e.type+':'+(e.type==='device'?e.kind+' '+e.name:e.type==='plugin'?e.plugin.name:e.type==='source'||e.type==='scene'?e.name:e.id);
 const clean=t=>String(t||'').normalize('NFKD').toLocaleLowerCase().replace(/[\u0300-\u036f]/g,'');
 const target=()=>state.room==='design'&&!panels.mode?sceneDesk.scene():current();
 // The scene viewers see, and every scene that is used inside it.
 const shows=(s,id,seen=new Set())=>!!s&&!seen.has(s.id)&&(s.id===id||s.items.some(i=>i.transform.visible&&sourceType(i.source)==='scene'&&shows(getScene(i.source.id),id,seen.add(s.id))));
 const onAir=s=>!s||!shows(current(),s.id)?'':state.streaming?'live':state.studio.recording?.active?'recording':'';

 let menu=null,head,query,list,opener=null,returnTo=null,destination=null,anchor=null,loose=false,page='',active=-1,items=[],byKeys=false,spotted=null;
 let windows=null,looking=false,trouble='',watch=0,pins=[],pending=Promise.resolve(),press=null;

 // ---- What can be added
 function basics(){
  return things.filter(([key])=>key!=='new:animation'||native&&!panels.mode).map(([key,name,detail,words,said])=>{
   const [type,id]=key.split(':');
   return {type,id,name,detail,words,said,keywords:words.replaceAll('|',' '),icon:icons[key]||(type==='graphic'?webGraphics.presets.find(p=>p[0]===id)[3]:{kind:id})};
  });
 }
 const present=(e,s)=>s?.items.find(i=>e.type==='device'?kinds[e.kind].is(i.source)&&i.source.settings?.[kinds[e.kind].key]===e.id&&i.transform.visible:
  e.type==='window'?i.source.kind==='window_capture'&&i.source.settings?.window===e.id&&i.transform.visible:
  ['source','scene'].includes(e.type)&&i.source.id===e.id);
 function deviceEntry(kind,d,s){
  const k=kinds[kind],e={type:'device',kind,id:d.device_id,device:d,name:d.name,icon:k.icon,detail:k.title,keywords:k.word+' '+k.words};
  e.added=!!present(e,s);return e;
 }
 function windowEntry(w,s){
  const exe=String(w.device_id).split(':').at(-1),e={type:'window',id:w.device_id,name:w.name,icon:{kind:'window_capture'},detail:/\.exe$/i.test(exe)?exe.slice(0,-4):'',keywords:'window'};
  e.added=!!present(e,s);return e;
 }
 function catalog(s,expanded=false){
  const base=basics(),used=new Set(s.items.map(i=>i.source.id)),seen=new Set(),other=[];
  for(const g of state.studio.scenes)for(const i of g.items){
   const src=i.source;
   if(seen.has(src.id)||i.children?.length||sourceType(src)==='scene')continue;
   seen.add(src.id);
   const typed=webGraphics.is(src)&&src.settings.template==='plain'&&String(src.settings.title||'').split(/\r?\n/)[0].trim();
   other.push({type:'source',id:src.id,name:src.name,label:typed||src.name,icon:src,added:used.has(src.id),detail:g.name,keywords:(src.settings?.title||'')+' '+roomTools.nameOf(src)+' '+g.name});
  }
  const devices=Object.keys(kinds).flatMap(kind=>kinds[kind].list().map(d=>deviceEntry(kind,d,s)));
  const overlays=feedDesk.templates().map(plugin=>({type:'plugin',name:plugin.name,plugin,icon:'layers',detail:'Saved',keywords:'overlay graphic template'}));
  const nested=expanded?sceneDesk.nested(s).map(g=>({type:'scene',name:g.name,id:g.id,detail:'Scene',icon:'layers',keywords:'scene'})):[];
  const all=[...base,...devices,...other,...nested,...overlays],byKey=new Map(all.map(e=>[keyOf(e),e])),get=k=>byKey.get(k);
  const basic=['graphic:plain','graphic:shape','new:image','new:media','new:color','new:animation'].map(get).filter(Boolean);
  return {all,byKey,pinned:pins.map(get).filter(Boolean),quick:quickKeys.map(get),groups:[['Essentials',basic],['Inputs',base.filter(e=>e.type==='new'&&!basic.includes(e))],
   ['Devices',devices],['Graphics',base.filter(e=>e.type==='graphic'&&!basic.includes(e))],['Scenes',nested],['Reuse',other.filter(e=>!e.added)],['Plugins',overlays]]};
 }
 // Lower is better. Every word has to be found somewhere.
 function score(e,words){
  const name=clean(e.label||e.name),parts=name.split(/[^\p{L}\p{N}]+/u),more=' '+clean((e.keywords||'')+' '+(e.detail||''));
  let sum=e.added?3:0;
  for(const w of words){
   const rank=w=>name===w?0:name.startsWith(w)?1:parts.some(p=>p.startsWith(w))?2:more.includes(' '+w)?4:w.length>2&&name.includes(w)?5:-1;
   let n=rank(w);
   if(n<0&&w.length>4&&w.endsWith('s')&&(n=rank(w.slice(0,-1)))>=0)n++;
   if(n<0)return -1;
   sum+=n;
  }
  return sum;
 }
 // A typed or pasted web address. One with a name and password in it is refused.
 function address(text){
  let raw=text.trim().replace(/^"(.*)"$/,'$1');
  if(!raw||/\s/.test(raw))return null;
  if(!/^[a-z][a-z0-9+.-]*:\/\//i.test(raw)){
   if(!/^(localhost|(\d{1,3}\.){3}\d{1,3}|([\w-]+\.)+[a-z]{2,})(:\d+)?([/?#]|$)/i.test(raw))return null;
   raw=(/^(localhost|[\d.]+)([:/]|$)/i.test(raw)?'http://':'https://')+raw;
  }
  let url;try{url=new URL(raw);}catch{return null;}
  if(!['http:','https:'].includes(url.protocol)||!url.hostname||url.username||url.password)return null;
  return {type:'web',id:url.href,name:url.hostname.replace(/^www\./,''),detail:'Web page',icon:{kind:'browser'}};
 }

 // ---- Things kept at the top
 function reconcile(){
  const names=new Set(state.studio.scenes.flatMap(g=>g.items.map(i=>i.source.name)));
  const valid=pins.filter(k=>!k.startsWith('source:')||names.has(k.slice(7)));
  if(valid.length!==pins.length){pins=valid;projectDesk.touch();}
 }
 function togglePin(key){
  if(pins.includes(key))pins=pins.filter(k=>k!==key);
  else pins.push(key);
  projectDesk.touch();sceneDesk.refreshOutline();
  if(menu){render();query.focus({preventScroll:true});}
 }
 function pinButton(e){
  const k=keyOf(e),saved=pins.includes(k);
  const b=roomTools.action('',(saved?'Unpin ':'Pin ')+(e.label||e.name),shapes.pin,()=>togglePin(k),'pin-source');
  b.setAttribute('aria-pressed',String(saved));return b;
 }
 function pinLayer(i){
  const s=i.source,k=keyOf({type:sourceType(s)==='scene'?'scene':'source',name:s.name});
  return [pins.includes(k)?'Unpin from the Add menu':'Pin to the Add menu',shapes.pin,()=>togglePin(k)];
 }
 function quick(s,entries){
  const bar=node('div','quick-sources');
  for(const e of entries){
   const b=button('','Add '+e.name,()=>add(e,s));
   b.append(icon(e.icon),node('span','',quickNames[keyOf(e)]||e.name));
   b.className='quick-source';
   b.title=e.name+' · Click or drag';
   b.oncontextmenu=ev=>{ev.preventDefault();ev.stopPropagation();togglePin(keyOf(e));};
   sceneDesk.drag(b,e);bar.append(b);
  }
  return bar;
 }

 // ---- Where the menu stands
 // What was pressed to get here. A row that has gone since counts as the point where it was.
 function origin(){
  const p=press&&performance.now()-press.time<3000?press:null;
  const box=el=>{const r=el?.isConnected&&el.getClientRects().length&&el.getBoundingClientRect();return r&&r.width&&r.height&&r.right>0&&r.left<innerWidth?r:null;};
  if(p&&!p.search){
   const r=box(p.el);if(r)return {el:p.el,at:r,pressed:true,keys:!!p.keys};
   if(p.x!=null)return {el:null,at:{left:p.x,right:p.x,top:p.y,bottom:p.y},pressed:true};
  }
  for(const id of ['headerInsert','headerMore']){const el=$(id),r=box(el);if(r)return {el,at:r};}
  return {el:null,at:null};
 }
 // The first side with room for all of it. Else the side that shows the most, and the list scrolls.
 function spot(at,w,h,from=opener){
  const top=Math.max(8,($('titlebar')?.getBoundingClientRect().bottom||0)+4),low=innerHeight-8,right=innerWidth-8;
  const fit=(v,lo,hi)=>Math.max(lo,Math.min(v,hi));
  if(!at)return {x:(innerWidth-w)/2,y:fit((innerHeight-h)/3,top,low-h),h:Math.min(h,low-top),side:'below'};
  const beside=from?.closest?.('#deck,#side');
  const sides=(beside?['right','below','above','left']:['below','above','right','left']).map((side,n)=>{
   const room=side==='below'?low-at.bottom-4:side==='above'?at.top-4-top:low-top,wide=side==='right'?right-at.right-6:side==='left'?at.left-14:right-8;
   return wide<w?null:{side,n,h:Math.min(h,room),cut:Math.max(0,h-room)};
  }).filter(Boolean).sort((p,q)=>(p.cut>0)-(q.cut>0)||(p.cut>0?q.h-p.h:0)||p.n-q.n);
  const best=sides[0]||{side:'below',h:Math.min(h,low-top)};
  const x=best.side==='right'?at.right+6:best.side==='left'?at.left-6-w:fit(at.left,8,right-w);
  const y=best.side==='below'?fit(at.bottom+4,top,low-best.h):best.side==='above'?at.top-4-best.h:fit(at.top,top,low-best.h);
  return {...best,x,y};
 }
 // The edge at the button stays where it is while pages change.
 function place(fresh=false){
  if(!menu)return;
  menu.style.maxHeight='none';
  const h=menu.offsetHeight,w=menu.offsetWidth,low=innerHeight-8,top=Math.max(8,($('titlebar')?.getBoundingClientRect().bottom||0)+4);
  let room=spotted?.x==null?0:spotted.side==='above'?spotted.edge-top:low-spotted.y;
  if(fresh||spotted?.x==null||room<Math.min(h,300)){
   const at=opener?.isConnected&&opener.getClientRects().length?opener.getBoundingClientRect():spotted?.at||null;
   spotted={...spot(at,w,h),at};spotted.edge=spotted.y+spotted.h;
   room=spotted.side==='above'?spotted.edge-top:low-spotted.y;
  }
  const px=v=>Math.round(v)+'px',above=spotted.side==='above';
  menu.style.left=px(spotted.x);menu.style.maxHeight=px(Math.min(h,room));
  menu.style.top=above?'auto':px(spotted.y);menu.style.bottom=above?px(innerHeight-spotted.edge):'auto';
  below();
  menu.style.transformOrigin=spotted.side==='right'?'left top':spotted.side==='left'?'right top':above?'left bottom':'left top';
 }

 const below=()=>menu?.classList.toggle('more-below',list.scrollHeight-list.scrollTop-list.clientHeight>6);

 // ---- What it shows
 function view(s,all){
  const row=k=>k.startsWith('page:')?pages[k.slice(5)]:all.byKey.get(k)||doing[k],rows=keys=>keys.map(row).filter(Boolean);
  if(kinds[page]){
   const k=kinds[page],found=k.list().map(d=>deviceEntry(page,d,s));
   return {title:k.title,find:'Find a '+k.word,note:found.length?'':looking?k.wait:k.none,blocks:[{rows:found},{rows:rows([...found.length||looking?[]:['do:again'],...k.foot])}]};
  }
  if(page==='window'){
   const found=(windows||[]).map(w=>windowEntry(w,s));
   return {title:'Window',find:'Find a window',note:found.length?'':looking||!windows&&!trouble?'Looking for open windows…':trouble||'No open windows found. Open the program first, then look again.',
    blocks:[{rows:found},{rows:looking?[]:rows(['do:again'])}]};
  }
  if(page==='web')return {title:'Web page',find:'Paste a web address',note:'A website, your alerts or a chat widget. It fills the picture, and you can resize it.',blocks:[]};
  if(page==='titles'){
   const saved=all.all.filter(e=>e.type==='plugin');
   return {title:'Titles and overlays',find:'Find a title or overlay',blocks:[{name:'Saved by you',rows:saved},...shelves.map(([name,keys])=>({name,rows:rows(keys)}))]};
  }
  if(page==='reuse'){
   const scenes=all.all.filter(e=>e.type==='scene'),made=all.all.filter(e=>e.type==='source'&&!e.added);
   return {title:'From your scenes',find:'Find something you made',note:scenes.length||made.length?'':'Nothing to use here yet.',blocks:[{name:'Whole scenes',rows:scenes},{name:'In other scenes',rows:made}]};
  }
  if(page==='more')return {title:'More',find:'What do you want to add?',blocks:[{rows:rows(['new:phone','new:color'])}]};
  const reuse=all.all.some(e=>e.type==='scene'||e.type==='source'&&!e.added);
  return {title:'',find:'What do you want to add?',blocks:[{name:'Pinned',rows:all.pinned},...front.map(keys=>({rows:rows(keys.filter(k=>k!=='page:reuse'||reuse))}))]};
 }
 function search(v,all,text){
  const said=clean(text).split(/[^\p{L}\p{N}]+/u).filter(Boolean),words=said.length?said:[clean(text)],site=address(text);
  if(page==='web'){
   const secret=/^https?:\/\/[^/]*@/i.test(text.trim());
   return site?{blocks:[{rows:[site]}],note:''}:{blocks:[],note:secret?'Leave the name and password out of the address.':'That is not a web address yet. It looks like example.com.'};
  }
  const rank=entries=>entries.map((e,n)=>[score(e,words),n,e]).filter(r=>r[0]>=0).sort((a,b)=>a[0]-b[0]||a[1]-b[1]).map(r=>r[2]);
  const inside=page?rank(v.blocks.flatMap(b=>b.rows).filter(e=>e.type!=='do')):[],keys=new Set(inside.map(keyOf));
  const rest=rank([...all.all,pages.titles].filter(e=>!keys.has(keyOf(e)))).slice(0,30),sure=site&&/^(https?:\/\/|www\.)/i.test(text.trim());
  if(!site&&!inside.length&&!rest.length)return {note:'Nothing here is called “'+text+'”.',blocks:[{rows:[{type:'ask',id:'ask',name:'Ask AI to add “'+text+'”',text,icon:'ai'}]}]};
  return {note:'',blocks:[{rows:sure?[site]:[]},{rows:inside},{rows:rest},{rows:site&&!sure?[site]:[]}]};
 }
 // Say where it goes when that is out of sight, and always when viewers see it at once.
 function heading(v,s){
  const parts=[],air=onAir(s),away=state.room!=='design'||s.id!==sceneDesk.scene()?.id;
  if(page){
   const bar=node('div','insert-title');
   bar.append(roomTools.action('','Back',shapes.back,()=>back(),'insert-back'),node('strong','',v.title));parts.push(bar);
  }
  if(!page&&(away||air)){
   const line=node('div','insert-target'),where=node('span','','Add to ');where.append(node('b','',s.name));line.append(where);
   if(air)line.append(node('small',air==='live'?'on-air':'',air==='live'?'Viewers see it right away':'It is recorded right away'));
   parts.push(line);
  }
  head.replaceChildren(...parts);head.hidden=!parts.length;
 }
 function option(e,n,seen){
  const k=keyOf(e),wrap=node('div','insert-option'),open=e.type==='page'||e.type==='new'&&(e.id==='window_capture'||e.id==='browser');
  const b=button('',(open||['do','ask'].includes(e.type)?'':'Add ')+(e.label||e.name),()=>pick(e));
  b.className='insert-choice';b.id='insertChoice'+n;b.dataset.key=k;b.setAttribute('role','option');b.setAttribute('aria-selected','false');b.tabIndex=-1;
  b.append(icon(e.icon),node('span','row-name',e.label||e.name));
  if(['new','graphic','page'].includes(e.type)&&e.detail)b.title=e.detail;else b.title=e.name;
  const small=e.type==='window'||e.type==='web'||e.type==='source'||e.type==='plugin'&&page!=='titles'||e.type==='scene'&&page!=='reuse'||e.type==='device'&&page!==e.kind?e.detail:'';
  const typed={plain:'scene_text',shape:'scene_shape'}[e.type==='graphic'&&e.id],binding=typed&&state.room==='design'&&state.settings.shortcuts[typed];
  if(small)b.append(node('small','',small));
  if(e.added){const mark=roomTools.icon('ok');mark.classList.add('insert-there');b.append(mark);b.title='Already in this scene';}
  else if(binding)b.append(node('kbd','',binding));
  else if(open){b.dataset.more='1';b.append(roomTools.icon(shapes.next));}
  b.onpointermove=()=>{if(active!==n)select(n,false);};
  if(!['page','do','ask'].includes(e.type)&&state.room==='design')sceneDesk.drag(b,e);
  wrap.append(b);
  if(!['page','do','ask','window','web'].includes(e.type)){const pin=pinButton(e);pin.tabIndex=-1;wrap.append(pin);}
  seen.add(k);return [wrap,b];
 }
 function select(n,scroll=true){
  const old=list.querySelector('[aria-selected=true]'),pin=row=>row?.parentElement.querySelector('.pin-source');
  old?.setAttribute('aria-selected','false');if(pin(old))pin(old).tabIndex=-1;
  if(!menu||!items.length||n<0){active=-1;query.removeAttribute('aria-activedescendant');return;}
  active=n%items.length;
  const row=items[active];row.setAttribute('aria-selected','true');if(pin(row))pin(row).tabIndex=0;query.setAttribute('aria-activedescendant',row.id);
  if(scroll)row.scrollIntoView({block:'nearest'});
 }
 function render(to){
  const s=getScene(destination);if(!menu||!s)return close();
  const text=query.value.trim(),all=catalog(s,true),v=view(s,all),shown=text?{...v,...search(v,all,text)}:v;
  const held=to??items[active]?.dataset.key,scroll=list.scrollTop,seen=new Set(),body=document.createDocumentFragment();
  heading(v,s);query.placeholder=v.find;query.setAttribute('aria-label',v.find);
  items=[];
  if(shown.note)body.append(node('p','insert-note',shown.note));
  for(const block of shown.blocks){
   const rows=block.rows.filter(e=>!seen.has(keyOf(e)));if(!rows.length)continue;
   const group=node('div','insert-group');group.setAttribute('role','group');group.setAttribute('aria-label',block.name||(text?'Results':'Add'));
   if(block.name){const h=node('h4','',block.name);h.setAttribute('aria-hidden','true');group.append(h);}
   else if(body.childNodes.length&&!text){const line=node('div','insert-rule');line.setAttribute('aria-hidden','true');group.append(line);}
   for(const e of rows){const [wrap,b]=option(e,items.length,seen);items.push(b);group.append(wrap);}
   body.append(group);
  }
  list.replaceChildren(body);list.scrollTop=held&&!text?scroll:0;
  const at=held?items.findIndex(b=>b.dataset.key===held):-1;
  select(text?0:at>=0?at:byKeys?0:-1,to!=null);
  place();
 }
 function turn(id,from){
  page=id;query.value='';trouble='';looking=false;items=[];clearInterval(watch);
  if(id==='window')windows=null;
  list.scrollTop=0;render(from);query.focus({preventScroll:true});
  if(!kinds[id]&&id!=='window')return;
  look();
  // Something plugged in or opened while this list is on screen appears by itself.
  watch=setInterval(()=>{if(!looking&&!document.hidden&&!onAir(current()))look(true,true);},4000);
 }
 function back(){if(page)turn('',door[page]);}
 async function look(again=false,quiet=false){
  const mine=menu,at=page,seen=()=>JSON.stringify(at==='window'?windows:kinds[at].list()),before=seen();
  if(!mine||looking)return;
  looking=true;if(!quiet){trouble='';render();}
  try{
   if(at==='window'){const now=(await api('window_list'))?.windows||[];if(menu===mine&&page===at)windows=now;}
   else await deviceDesk.refresh(again);
  }catch(e){if(menu===mine&&page===at&&!quiet)trouble=e.message||String(e);}
  if(menu!==mine||page!==at)return;
  // Rows stay as they are while nothing changed, so a press never lands on a new one.
  looking=false;if(!quiet||seen()!==before)render();
 }
 // One camera needs no list.
 async function devices(kind){
  const mine=menu;let shown=false;
  const slow=setTimeout(()=>{if(menu===mine){shown=true;turn(kind);}},180);
  await deviceDesk.refresh();clearTimeout(slow);
  if(menu!==mine||shown)return;
  const s=getScene(destination),found=kinds[kind].list(),only=found.length===1&&deviceEntry(kind,found[0],s);
  if(!only||only.added)return turn(kind);
  return add(only,s,loose&&kind!=='camera'?null:anchor);
 }
 // A right click only says where to look. Things that fill the picture still fill it.
 const small=e=>e.type==='graphic'&&!full.includes(e.id)||e.type==='plugin'||e.type==='new'&&e.id==='image'||e.type==='device'&&e.kind==='camera';
 function pick(e){
  const s=getScene(destination);if(!s)return close();
  if(e.type==='page')return turn(e.id);
  if(e.type==='do'){if(!e.stay)close();return e.run(s);}
  if(e.type==='ask'){close();return roomTools.ask({kind:'scene',name:s.name,id:s.id},'Add '+e.text+' to '+s.name+'.');}
  if(e.type==='new'&&ofThing[e.id])return devices(ofThing[e.id]);
  if(e.type==='new'&&e.id==='window_capture')return turn('window');
  if(e.type==='new'&&e.id==='browser')return turn('web');
  return add(e,s,loose&&!small(e)?null:anchor);
 }
 function close(focus=false){
  if(!menu)return;
  const back=returnTo;
  openAt.drop(menu);menu.remove();menu=null;clearInterval(watch);items=[];active=-1;destination=opener=returnTo=spotted=null;page='';looking=false;
  $('headerInsert')?.setAttribute('aria-expanded','false');
  if(focus&&back?.isConnected)back.focus({preventScroll:true});
 }
 // at: where on the picture. soft: that point came from a right click, not from a drop.
 function show(scene,first='',at=null,soft=false){
  if(!scene?.items)scene=target();
  if(!scene)return roomTools.createScene();
  const from=origin();
  if(menu&&!first&&from.el&&from.el===opener)return close(true);
  if(!$('modalBackdrop').hidden){setAside();closeModal();}
  close();closeContext();closePalette();appMenu.close();
  opener=from.el;spotted=from.at&&!from.el?{at:from.at}:null;anchor=at;loose=soft;destination=scene.id;byKeys=!!press?.keys;
  returnTo=document.activeElement;
  menu=node('section','insert-menu');menu.id='insertMenu';menu.setAttribute('role','dialog');menu.setAttribute('aria-label','Add to '+scene.name);
  menu.classList.toggle('moves',!byKeys&&!state.streaming&&!state.studio.recording?.active);
  head=node('div','insert-head');
  const field=node('div','insert-search');
  query=node('input');query.id='insertQuery';query.type='search';query.autocomplete='off';query.spellcheck=false;
  for(const [k,v] of [['role','combobox'],['aria-expanded','true'],['aria-controls','insertChoices'],['aria-autocomplete','list']])query.setAttribute(k,v);
  field.append(roomTools.icon(shapes.find),query);
  list=node('div','insert-list');list.id='insertChoices';list.setAttribute('role','listbox');list.setAttribute('aria-label','Things to add');
  menu.append(head,field,list);document.body.append(menu);openAt.watch(menu,{close,from:{el:opener}});
  query.oninput=()=>render();list.onscroll=below;
  menu.onkeydown=e=>{
   if(e.isComposing)return;
   if(e.key==='Escape'){e.stopPropagation();e.preventDefault();return close(true);}
   if(e.target!==query||e.ctrlKey||e.altKey||e.metaKey)return;
   const step={ArrowDown:1,ArrowUp:-1,PageDown:8,PageUp:-8}[e.key],end=query.selectionStart===query.value.length;
   if(step){
    e.preventDefault();byKeys=true;if(!items.length)return;
    const n=active<0?(step>0?0:items.length-1):active+step;
    select(Math.abs(step)===1?(n+items.length)%items.length:Math.max(0,Math.min(items.length-1,n)));
   }else if(e.key==='Enter'){e.preventDefault();byKeys=true;items[active]?.click();}
   else if(e.key==='ArrowRight'&&end&&items[active]?.dataset.more){e.preventDefault();byKeys=true;items[active].click();}
   else if((e.key==='ArrowLeft'||e.key==='Backspace')&&!query.value&&page){e.preventDefault();byKeys=true;back();}
  };
  $('headerInsert')?.setAttribute('aria-expanded',String(opener?.id==='headerInsert'));
  if(pages[first]||kinds[first]||['window','web'].includes(first))turn(first);
  else{query.value=first;render();query.focus({preventScroll:true});if(first)query.select();}
  const mine=menu;
  deviceDesk.refresh().then(()=>{if(menu===mine&&query.value&&!sceneDesk.busy())render();}).catch(()=>{});
 }

 // ---- How it goes into the scene
 const full=['countdown','break','end'];
 const sizeOf=i=>{
  const t=i.transform,s=i.source.settings||{},[w,h]=roomTools.frame();
  return t.bounds_type!=='none'&&t.bounds.every(n=>n>0)?t.bounds:[(Number(s.width)||w)*Math.abs(t.scale[0]),(Number(s.height)||h)*Math.abs(t.scale[1])];
 };
 const share=i=>{const [w,h]=roomTools.frame(),size=sizeOf(i);return size[0]*size[1]/(w*h);};
 const centered=id=>state.studio.studio.status.scene_items?.[id]?.alignment===0;
 // The first corner where a small picture covers nothing, else the one where it covers least.
 function corner(others,size){
  const [w,h]=roomTools.frame(),cw=w*size,ch=h*size,edge=Math.round(w*.025);
  const taken=others.filter(i=>i.transform.visible&&sourceType(i.source)!=='audio'&&share(i)<.6).map(i=>{
   const [iw,ih]=sizeOf(i),c=centered(i.id);return {x:i.transform.pos[0]-(c?iw/2:0),y:i.transform.pos[1]-(c?ih/2:0),w:iw,h:ih};
  });
  const over=([x,y])=>taken.reduce((sum,r)=>sum+Math.max(0,Math.min(x+cw,r.x+r.w)-Math.max(x,r.x))*Math.max(0,Math.min(y+ch,r.y+r.h)-Math.max(y,r.y)),0);
  const [x,y]=[[w-cw-edge,h-ch-edge],[edge,h-ch-edge],[w-cw-edge,edge],[edge,edge]].map(at=>[over(at),at]).sort((a,b)=>a[0]-b[0])[0][1];
  return [x+cw/2,y+ch/2];
 }
 // A new camera beside another picture starts in a free corner, a new picture in the middle, everything else fills
 // the frame. Titles and small pictures stay in front of what fills it.
 async function settle(s,id,at=null){
  const item=s?.items.find(i=>i.id===id),type=item&&sourceType(item.source);
  if(!item||type==='audio')return;
  const others=s.items.filter(i=>i.id!==id).sort((a,b)=>a.transform.order-b.transform.order);
  const kind=i=>sourceType(i.source),words=i=>['graphic','text'].includes(kind(i))&&share(i)<.6;
  const busy=others.some(i=>i.transform.visible&&!['audio','color','text'].includes(kind(i))&&(!['graphic','image'].includes(kind(i))||share(i)>=.3));
  const small=!at&&busy&&type==='camera',middle=!at&&busy&&type==='image',[w,h]=roomTools.frame();
  const box=(size,cx,cy)=>t=>{
   t.bounds=[w*size,h*size].map(Math.round);t.bounds_type='scale_inner';t.scale=[1,1];t.rot=0;
   t.pos=[cx,cy].map((n,j)=>Math.round(n-(centered(id)?0:t.bounds[j]/2)));
  };
  await roomTools.position({...item.source,item},s,at?box(.38,at.x,at.y):middle?box(.4,w/2,h/2):small?box(.285,...corner(others,.285)):'fit');
  if(at||middle||type==='browser')return;
  let n=others.length;
  const over=i=>kind(i)==='audio'||words(i)||!small&&(!i.transform.visible||kind(i)!=='color'&&share(i)<.6);
  while(n&&over(others[n-1]))n--;
  if(others.slice(n).some(i=>kind(i)!=='audio'))await tool('obs_set_scene_item_state',{scene:s.id,source:id,state:{order_position:n}});
 }
 // While viewers watch, something that could show or say the wrong thing is asked about once.
 function sure({text,yes='Add now',scene,always=false,sound=false},run){
  const live=state.streaming,out=live||state.studio.recording?.active,showing=shows(current(),scene.id);
  if(!out||!showing&&!always)return run();
  const body=node('div','simple-form'),row=node('div','dialog-actions');
  const go=button(yes,yes,async()=>{closeModal();await run();});go.className='commit';
  row.append(button('Cancel','Cancel',closeModal),go);
  body.append(node('p','',text+' '+(!showing?'This scene is not showing now.':live?(sound?'Viewers hear it right away.':'Viewers see it right away.'):'It is recorded right away.')),row);
  modal(live?'You are live':'You are recording',body);
 }
 // Outside the scene editor the result can be out of sight. Say what was added, with one press to take it back.
 function landed(owner,before){
  if(panels.mode||state.room==='design')return;
  const s=getScene(owner),item=s?.items.find(i=>!before.has(i.id));
  if(!item)return;
  const id=item.id,source=item.source.id,name=item.source.name;
  studioSidebar.undo('Added '+name+(owner===current()?.id?'':' to '+s.name),guarded(async()=>{
   if(!getScene(owner)?.items.some(i=>i.id===id&&i.source.id===source))throw Error(name+' is no longer in '+s.name+'.');
   await api('source_remove',{scene:owner,item_id:id});
   panels.hide(false);await fullRefresh();await mixer.draw(true);await sources.draw(true);panels.refresh();
  }));
 }
 async function graphic(entry,to,at){
  const same=projectDesk.stay(),added=await webGraphics.add(entry.id,to,{},full.includes(entry.id)?null:at,false);
  same();
  if(state.room!=='design')return;
  await sceneDesk.open(to.id,added.id);
  const layer=sceneDesk.scene()?.items.find(i=>i.id===added.id);
  if(!layer)return;
  sceneDesk.added(to,layer);
  if(entry.id==='plain')sceneDesk.inlineEdit(layer);
  else if(entry.id!=='shape')webGraphics.edit(layer.source,sceneDesk.scene());
 }
 async function file(path,scene,at=null,same=projectDesk.stay()){
  same();
  if(!path)return;
  const image=/\.(jpe?g|png)$/i.test(path);
  if(!image&&!/\.(mp4|mkv|mov|webm|avi|wav|flac|mp3|m4a|aac|ogg)$/i.test(path))throw Error('Choose a video, a sound, or a picture (PNG or JPEG).');
  const kind=image?'image':'media';
  const name=workspaceUI.distinct(baseName(path).replace(/\.[^.]+$/,'')||(image?'Picture':'Video'));
  const settings=image?{file:path}:{local_file:path,is_local_file:true,looping:false};
  return create({scene,name,kind,settings,at,visual:!/\.(wav|mp3|m4a|aac|ogg|flac)$/i.test(path)});
 }
 async function create({scene,name,kind,settings,at,visual=true,back=false}){
  const same=projectDesk.stay();
  if(!getScene(scene.id))throw Error('Choose a scene again.');
  await tool('obs_add_source',{scene_id:scene.id,name,kind,settings});
  same();
  const s=getScene(scene.id),item=s?.items.find(i=>i.source.name===name);
  if(!item)throw Error('Studio could not confirm that the layer was added.');
  try{
   if(back){
    await tool('obs_set_scene_item_state',{scene:s.id,source:item.id,state:{order_position:0}});same();
    await roomTools.position({...item.source,item},s,'fit');
   }else if(visual)await settle(s,item.id,at);
  }catch{same();toast('Added '+name+'. Check its placement.');}
  if(state.room!=='design'){await fullRefresh();panels.refresh();return getScene(s.id)?.items.find(i=>i.id===item.id);}
  await sceneDesk.open(s.id,item.id);
  const layer=sceneDesk.scene()?.items.find(i=>i.id===item.id);
  if(layer)sceneDesk.added(s,layer);
  return layer;
 }
 async function newItem(e,to,at){
  const same=projectDesk.stay();
  if(e.type==='window')return sure({text:'Add “'+e.name+'” to “'+to.name+'”?',scene:to},()=>layer(to,()=>
   create({scene:to,name:workspaceUI.distinct(e.name),kind:'window_capture',settings:{window:e.id,cursor:true},at})));
  if(e.type==='web')return sure({text:'Add this web page to “'+to.name+'”?',scene:to},()=>layer(to,()=>create({scene:to,name:workspaceUI.distinct(e.name),kind:'browser',settings:{url:e.id,width:1920,height:1080},at})));
  if(e.id==='animation')return motionSequence.open(to,null,null,{at});
  if(e.id==='application_audio')return appAudio.catalog(to);
  if(e.id==='phone')return deviceDesk.phone();
  if(e.id==='window_capture')return show(to,'window',at);
  if(e.id==='browser')return show(to,'web',at);
  if(e.id==='media'||e.id==='image'){
   if(!native)return sourceForm(e.id,e.name,to);
   const path=await native('studio_choose_media',{videoOnly:false,imageOnly:e.id==='image'});
   return path?sure({text:'Add “'+baseName(path)+'” to “'+to.name+'”?',scene:to},()=>layer(to,()=>file(path,to,at,same))):undefined;
  }
  if(e.id==='color'){
   const [width,height]=roomTools.frame();
   const item=await create({scene:to,name:workspaceUI.distinct(e.name),kind:'color',settings:{width,height,color:layerColor('#262b35')},at,back:!at});
   if(item)roomTools.properties({...item.source,item},getScene(to.id));return;
  }
  const kind=ofThing[e.id];
  if(kind){
   await deviceDesk.refresh();same();
   const found=kinds[kind].list(),only=found.length===1&&deviceEntry(kind,found[0],to);
   return only&&!only.added?sceneDesk.insert(only,at,to):show(to,kind,at);
  }
  return workspaceUI.choose(e.id,e.name,to);
 }
 // Runs one addition and says so outside the scene editor, also when it waited for an answer first.
 async function layer(to,run){
  const before=new Set(getScene(to.id)?.items.map(i=>i.id)),result=await run();
  landed(to.id,before);return result;
 }
 function add(e,s,at=null){
  close();
  const owner=s.id,same=projectDesk.stay();
  const run=async()=>{
   same();
   const to=getScene(owner);
   if(!to)throw Error('The destination scene changed.');
   const there=present(e,to);
   if(there)return state.room==='design'?sceneDesk.open(to.id,there.id):toast((e.label||e.name)+' is already in '+to.name+'.');
   if(e.type==='source'&&!e.placement){
    // The same place as in the scene it comes from.
    const from=state.studio.scenes.flatMap(g=>g.items).find(i=>i.source.id===e.id);
    if(from)e={...e,placement:{...structuredClone(from.transform),visible:true}};
   }
   return e.type==='device'?sceneDesk.insert(e,at,to):layer(to,()=>sceneDesk.insert(e,at,to));
  };
  const next=pending.then(run);
  pending=next.catch(()=>{});
  return next;
 }
 // The same thing from Search, a key or an empty scene. It asks only when there is a choice to make.
 function begin(key,scene){
  const s=scene?.items?scene:target();
  if(!s)return roomTools.createScene();
  const e=catalog(s,true).byKey.get(key);
  if(e)return add(e,s);
 }
 // Nobody who types in Search has read "Viewers see it right away" in the Add menu.
 // Cameras, screens and microphones ask by themselves when the device is chosen.
 const atOnce=e=>e.type==='graphic'||e.id==='color';
 function commands(add){
  for(const e of basics())if(!['phone','animation'].includes(e.id))
   add('Add '+(e.said||e.name.replace(/^[A-Z](?=[a-z])/,c=>c.toLowerCase())),'Scenes',()=>{
    const s=target();
    return s&&atOnce(e)?sure({text:'Add '+(e.said||'“'+e.name+'”')+' to “'+s.name+'”?',scene:s},()=>begin(keyOf(e),s)):begin(keyOf(e));
   },e.id==='break'?'brb screen|break screen|pause screen':e.words);
 }
 function install(){
  const pressed=e=>e.target.closest?.('button,[role=button],[role=option],[role=menuitem]')||null,inSearch=e=>!!e.target.closest?.('#ask');
  addEventListener('pointerdown',e=>{press={el:pressed(e),x:e.clientX,y:e.clientY,time:performance.now(),search:inSearch(e)};},true);
  addEventListener('pointerup',e=>{
   if(!press||press.x==null)return;
   const moved=Math.hypot(e.clientX-press.x,e.clientY-press.y)>6;
   press={...press,...(moved?{el:null,x:e.clientX,y:e.clientY}:{}),time:performance.now()};
  },true);
  addEventListener('keydown',e=>{
   if(['Shift','Control','Alt','Meta'].includes(e.key))return;
   const el=e.key==='Enter'||e.key===' '?pressed(e):e.key==='Insert'?e.target.closest?.('#designTree [data-outline]'):null;
   press={el,x:null,y:null,time:performance.now(),search:inSearch(e),keys:true};
  },true);
  document.addEventListener('keydown',e=>{
   if(menu&&e.key==='Escape'){e.stopPropagation();e.preventDefault();close(true);}
  },true);
  document.addEventListener('focusin',e=>{if(menu&&!menu.contains(e.target)&&!opener?.contains(e.target))close();});
  window.addEventListener('resize',()=>place(true));
 }
 return {catalog,reconcile,quick,pinButton,pinLayer,togglePin,show,close,install,graphic,file,newItem,add,begin,commands,settle,sure,shows,landed,address,keyOf,origin,spot,isOpen:()=>!!menu,
  reset(){close();pins=[];},serialize:()=>pins.slice(),restore(data){pins=Array.isArray(data)?data.filter(n=>typeof n==='string'&&n.length<=200).slice(0,128):[];}};
})();
