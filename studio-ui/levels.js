'use strict';
// Sound as it is heard. The program writes every packet of sound the moment the engine gets it, and everything that shows a
// level is drawn on the next picture of the screen. Nothing here asks for a level.
//
//   <meter data-stream-meter="id">, <meter data-board-meter="id">, <meter data-live-sound="id">   a small live wave
//   .meter-fill[data-meter="id"] with [data-peak] in its row                                      a bar, drawn in its place
//   <canvas id="audioHistory" data-live-sound="id">                                               the large wave, drawn in its place
//
// This file runs twice. The page finds what shows a sound and whether it is seen. A thread of its own holds the connection and
// draws, so the page has no work for a picture and a busy page does not hold one up.
// The meters stay in the page for screen readers. A program without this connection shows them as before.
const levels=typeof document==='undefined'?levelsThread():levelsPage();

function levelsPage(){
 const SHOWN='meter[data-stream-meter],meter[data-board-meter],meter[data-live-sound],[data-meter],canvas[data-live-sound]';
 const calm=matchMedia('(prefers-reduced-motion: reduce)');
 const views=new Map(),keys=new Map(),near=new Set(),seen=new Set(),values=new Map(),asked=[];
 let url='',thread=null,on=false,scan=true,colors=null,count=0,planned=false;
 const tell=(m,give)=>thread?.postMessage(m,give||[]);

 function start(){
  if(thread)return;
  thread=new Worker(document.querySelector('script[src*="levels.js"]')?.src||'levels.js');
  thread.onmessage=({data:m})=>{
   if(m.kind==='on')show(m.on);
   else if(m.kind==='values')for(const v of m.list)said(v);
   else if(m.kind==='stats')asked.shift()?.(m.stats);
  };
  // Without the thread nothing is lost but the picture of the sound: the slower values show again.
  thread.onerror=e=>{console.info('Sound levels: '+(e.message||'could not start'));show(false);};
 }
 function show(yes){if(on===yes)return;on=yes;document.documentElement.classList.toggle('live-levels',yes);if(yes)measure();else values.clear();}
 // Numbers and the mark for "too loud" come only when they change.
 function said(v){
  values.set(v.id,v);
  for(const view of views.values())if(view.id===v.id)number(view);
 }
 const write=(el,text)=>{if(!el||el.textContent===text)return;if(el.childNodes.length===1&&el.firstChild.nodeType===3)el.firstChild.data=text;else el.textContent=text;};
 function number(view){
  if(!on)return;
  const v=values.get(view.id),none=!v||v.peak<=-90,text=none?'—':v.peak.toFixed(1);
  if(view.kind==='bar'){write(view.number,text+' dBFS');view.at.classList.toggle('clipping',!!v?.clip);}
  else if(view.large)write($('audioPeak'),text);
  else write(view.number,none?'—':Math.round(v.peak)+' dB');
 }

 // ---- What is shown
 const observer=new IntersectionObserver(list=>{for(const e of list)if(e.isIntersecting)near.add(e.target);else near.delete(e.target);sight();});
 // Settings covers the page without moving it away, and what is behind it counts as inside the window.
 function sight(){
  for(const [at,v] of views){
   const yes=near.has(at)&&!!v.id&&at.checkVisibility({visibilityProperty:true});
   if(yes)seen.add(at);else seen.delete(at);
   if(v.shown!==yes){v.shown=yes;tell({kind:'seen',key:v.key,seen:yes});}
  }
 }
 const sizes=new ResizeObserver(list=>{for(const e of list){const v=keys.get(e.target);if(v)fit(v);}});
 function fit(v){
  const box=v.canvas.getBoundingClientRect(),scale=devicePixelRatio||1,w=Math.round(box.width*scale),h=Math.round(box.height*scale);
  if(!w||!h||v.w===w&&v.h===h&&v.scale===scale)return;
  Object.assign(v,{w,h,scale});tell({kind:'size',key:v.key,w,h,scale});
 }
 const measure=()=>{for(const v of views.values())fit(v);};
 const name=el=>el.dataset.liveSound||el.dataset.streamMeter||el.dataset.boardMeter||el.dataset.meter||'';
 function look(){
  scan=false;start();
  for(const [at,v] of views)if(!v.of.isConnected||!v.canvas.isConnected){observer.unobserve(at);sizes.unobserve(v.canvas);near.delete(at);seen.delete(at);views.delete(at);keys.delete(v.canvas);v.canvas.remove();v.of.liveView=null;tell({kind:'gone',key:v.key});}
  if(!colors){
   const style=getComputedStyle(document.documentElement),c=n=>style.getPropertyValue(n).trim();
   colors={calm:c('--green'),loud:c('--wave-loud'),clip:c('--danger'),quiet:c('--muted'),line:c('--border'),text:c('--muted'),fg:c('--fg')};
   tell({kind:'look',colors,calm:calm.matches});
  }
  for(const el of document.querySelectorAll(SHOWN)){
   let v=el.liveView;
   if(!v||!views.has(v.at)){
    const canvas=node('canvas',''),row=el.closest('.mixer-row');canvas.setAttribute('aria-hidden','true');
    if(el.matches('meter')){canvas.className='live-wave';el.after(canvas);v={kind:'wave',at:el.parentElement,number:el.parentElement.querySelector('[data-live-number]')};}
    else if(el.matches('canvas')){canvas.className='live-large';el.after(canvas);v={kind:'wave',large:true,at:el.parentElement};}
    else{canvas.className='live-bar';el.parentElement.append(canvas);v={kind:'bar',at:el.parentElement,number:row?.querySelector('[data-peak]')};}
    Object.assign(v,{of:el,canvas,key:++count,id:null});el.liveView=v;views.set(v.at,v);keys.set(canvas,v);
    const sheet=canvas.transferControlToOffscreen();
    tell({kind:'view',key:v.key,canvas:sheet,shape:v.kind,large:!!v.large,steps:v.kind==='bar'&&getComputedStyle(el).maskImage!=='none'},[sheet]);
    fit(v);observer.observe(v.at);sizes.observe(canvas);
   }
   const id=name(el),still=el.hasAttribute('data-still');
   if(v.id!==id||v.still!==still){v.id=id;v.still=still;tell({kind:'sound',key:v.key,id,still});number(v);}
  }
 }
 function plan(){
  // A list that is made anew comes back in the same turn. Nobody without a program that sends has work for it.
  scan=true;if(planned||!url)return;
  planned=true;requestAnimationFrame(()=>{planned=false;if(scan&&url)look();sight();});
 }
 function tick(p){
  const next=typeof p?.levels_url==='string'?p.levels_url:'';
  if(next!==url){url=next;if(!url)show(false);if(url)start();tell({kind:'url',url:url&&new URL(url,location.href).href});}
  if(!url)return;
  if(scan)look();
  sight();
 }
 function install(){
  new MutationObserver(plan).observe(document.body,{childList:true,subtree:true,attributes:true,attributeFilter:['data-live-sound','data-still']});
  const newLook=()=>{colors=null;plan();};
  new MutationObserver(newLook).observe(document.documentElement,{attributes:true,attributeFilter:['data-theme','style']});
  calm.addEventListener('change',newLook);
  const hidden=()=>tell({kind:'hidden',hidden:document.hidden});
  document.addEventListener('visibilitychange',hidden);
  addEventListener('pagehide',()=>tell({kind:'hidden',hidden:true}));addEventListener('pageshow',hidden);
 }
 return {install,tick,on:()=>on,seen:()=>seen.size,level:id=>{const v=values.get(id);return v?{db:v.db,peak:v.peak,muted:v.muted}:null;},
  // For the tests: what the thread has done so far.
  stats:()=>new Promise(done=>{const more=s=>done({from:on?'stream':'status',views:views.size,seen:seen.size,...s});if(!thread)return more({blocks:0,drawn:0,sounds:[],late:null,missing:0,waits:[]});asked.push(more);tell({kind:'stats'});})};
}

function levelsThread(){
 const KEPT=4096,SMALL=4,LARGE=8; // columns per sound (10 seconds), and the seconds a small and a large wave show
 const sounds=new Map(),names=new Map(),views=new Map(),waits=[],decode=new TextDecoder(),frameOf=f=>requestAnimationFrame(f);
 let url='',link=null,on=false,hidden=false,calm=false,again=0,retry=0,closing=0,frame=0,rate=400,late=null,colors=null,blocks=0,drawn=0,newest=0,missing=0,heard=false;
 // Both clocks belong to this PC, but one of them may have been set anew since the page opened.
 const now=()=>performance.timeOrigin+performance.now();
 const db=v=>v>0?Math.max(-96,20*Math.log10(v)):-96;
 // Loud and quiet both stay visible: half the height is -12 dB, a quiet room is a thin line.
 const tall=v=>Math.sqrt(v);

 function sound(id){
  let s=sounds.get(id);
  if(!s){
   s={low:new Int16Array(KEPT),high:new Int16Array(KEPT),last:0,start:0,loud:0,muted:false,fresh:0,turn:0,clip:-1e9,level:-96,hold:-96,heldAt:0,at:0,number:-96,next:-96,numberAt:0,gap:0,told:''};
   sounds.set(id,s);
  }
  return s;
 }

 // ---- The connection
 const anySeen=()=>{for(const v of views.values())if(v.seen)return true;return false;};
 const wanted=()=>!!url&&!hidden&&anySeen();
 function connect(){
  if(!wanted()){
   // A list that is made anew has nothing to show for a moment. That is no reason to hang up.
   if(link&&!closing)closing=setTimeout(()=>{closing=0;if(!wanted())hangUp();},hidden?0:1500);
   return;
  }
  clearTimeout(closing);closing=0;
  if(!link&&!again)listen();
 }
 function hangUp(){const old=link;link=null;for(const s of sounds.values())s.start=0;old?.abort();cancelAnimationFrame(frame);frame=0;}
 async function listen(){
  const mine=link=new AbortController();
  try{
   const answer=await fetch(url,{signal:mine.signal,cache:'no-store',credentials:'omit',referrerPolicy:'no-referrer'});
   if(!answer.ok||!answer.body)throw new Error('No sound levels: '+answer.status);
   const reader=answer.body.getReader();let rest=null;
   for(;;){
    const {done,value}=await reader.read();
    if(done||mine!==link)break;
    if(rest){const both=new Uint8Array(rest.length+value.length);both.set(rest);both.set(value,rest.length);rest=read(both);}
    else rest=read(value);
    if(!on){retry=0;heard=true;show(true);}
    if(heard){heard=false;draw();}
   }
  }catch(e){if(mine===link)console.info(String(e?.message||e));}
  if(mine!==link)return;
  // The program ended it. The slower values show again until it is back.
  link=null;names.clear();show(false);
  again=setTimeout(()=>{again=0;connect();},Math.min(5000,250*2**retry++));
 }
 function show(yes){if(on===yes)return;on=yes;for(const s of sounds.values())s.told='';postMessage({kind:'on',on:yes});}
 function read(b){
  const v=new DataView(b.buffer,b.byteOffset,b.length);let i=0;
  while(b.length-i>=4){
   const kind=b[i],left=b.length-i;
   if(kind===0){
    const n=v.getUint16(i+2,true);if(left<4+n)break;
    const told=JSON.parse(decode.decode(b.subarray(i+4,i+4+n)));
    rate=told.rate/told.step;names.clear();for(const [k,id] of Object.entries(told.sources))names.set(+k,id);
    for(const id of sounds.keys())if(![...names.values()].includes(id))sounds.delete(id);
    i+=4+n;
   }else if(kind===1){
    if(left<16)break;
    const n=v.getUint16(i+4,true);if(left<16+4*n)break;
    packet(v,i,n);i+=16+4*n;
   }else if(kind===2){if(left<8)break;i+=8;}
   else throw new Error('Unknown message about sound');
  }
  return i===b.length?null:b.slice(i);
 }
 function packet(v,i,n){
  const id=names.get(v.getUint16(i+2,true)),flags=v.getUint8(i+1),at=v.getFloat64(i+8,true);
  if(id===undefined)return;
  blocks++;
  const wait=now()-at;
  late=late===null||wait<late?wait:late+(wait-late)*.0005;
  const s=sound(id),end=Math.round(at*rate/1000);
  // Packets come a little early or late. As long as they belong together the columns follow each other without a hole.
  let c=Math.abs(end-n-s.last)<=16?s.last+1:end-n+1;
  if(c<=s.last||s.muted!==!!(flags&1)){s.turn++;heard=true;} // what is drawn already does not hold any more
  if(!s.start)s.start=c;else if(c-s.last>1&&c-s.last<rate)missing+=(c-s.last-1)*1000/rate;
  for(let gap=Math.max(s.last+1,c-KEPT);gap<c;gap++){s.low[gap%KEPT]=0;s.high[gap%KEPT]=0;}
  s.muted=!!(flags&1);let peak=0;
  for(let k=0;k<n;k++,c++){
   const low=s.muted?0:v.getInt16(i+16+4*k,true),high=s.muted?0:v.getInt16(i+18+4*k,true);
   s.low[c%KEPT]=low;s.high[c%KEPT]=high;peak=Math.max(peak,-low,high);if(low||high)s.loud=c;
  }
  s.last=c-1;
  // What was held up on the way belongs into the wave, but is no level of now.
  if(wait-late>100)return;
  if(peak)heard=true;
  s.fresh=Math.max(s.fresh,peak/32767);newest=Math.max(newest,at);
  if(flags&2&&!s.muted)s.clip=performance.now();
 }

 // ---- Drawing. It runs with the screen while something is seen and moves.
 function draw(){if(!frame&&on&&link&&colors&&!hidden)frame=frameOf(paint);}
 function paint(){
  frame=0;const t=performance.now(),head=(now()-(late||0))*rate/1000,news=[];let moving=false,did=false;
  for(const [id,s] of sounds){
   step(s,t);
   const clip=t-s.clip<2000,told=(s.number<=-90?'':s.number.toFixed(1))+clip+s.muted;
   if(told!==s.told){s.told=told;news.push({id,peak:s.number,db:s.level,clip,muted:s.muted});}
   if(s.level>-96||s.hold>-96||s.number>-96||clip)moving=true;
  }
  if(news.length)postMessage({kind:'values',list:news});
  for(const v of views.values()){
   if(!v.seen||!v.w)continue;
   const s=sounds.get(v.id);
   if(v.shape==='bar')bar(v,s);else moving=wave(v,s,head)||moving;
   did=true;
  }
  if(did)drawn++;
  if(newest){waits.push(now()-newest-(late||0));if(waits.length>600)waits.shift();newest=0;}
  // In silence nothing changes any more. The next packet starts it again.
  if(moving&&did)draw();
 }
 function step(s,t){
  const dt=Math.min(1,(t-s.at)/1000),value=db(s.fresh);s.at=t;s.fresh=0;
  s.level=Math.max(value,s.level-24*dt,-96);
  if(value>=s.hold){s.hold=value;s.heldAt=t;}else if(t-s.heldAt>1000)s.hold=Math.max(-96,s.hold-12*dt);
  // A number that changes 60 times a second cannot be read: up at once, down once a second.
  s.next=Math.max(s.next,value);
  if(value>s.number||t-s.numberAt>1000){s.number=Math.max(value,s.next);s.next=-96;s.numberAt=t;}
 }
 // The whole bar is painted once. Every picture shows the part of it that counts now, and nothing is done when that part is the same.
 function bar(v,s){
  const {w,h,g,scale}=v,part=x=>Math.max(0,Math.min(1,(x+60)/60));
  const full=s?Math.round(part(s.level)*w):0,thick=Math.max(1,Math.round(2*scale)),hold=Math.min(w-thick,s?Math.round(part(s.hold)*w):0);
  if(!v.stale&&v.full===full&&v.held===hold)return;
  if(v.stale)v.sheet=ladder(v);
  g.clearRect(0,0,w,h);
  if(full)g.drawImage(v.sheet,0,0,full,h,0,0,full,h);
  g.globalAlpha=hold>0?.9:.25;g.fillStyle=colors.fg;g.fillRect(hold,0,thick,h);g.globalAlpha=1;
  v.full=full;v.held=hold;v.stale=false;
 }
 function ladder({w,h,scale,steps}){
  const sheet=new OffscreenCanvas(w,h),g=sheet.getContext('2d'),edge=Math.round(2*scale);
  const fade=g.createLinearGradient(0,0,w,0);fade.addColorStop(0,colors.calm);fade.addColorStop(.74,colors.calm);fade.addColorStop(.9,'#ffba65');fade.addColorStop(1,'#ff716b');
  g.fillStyle=fade;
  if(!steps)g.fillRect(0,edge,w,h-2*edge);
  else for(let x=0;x<w;x+=5*scale)g.fillRect(Math.round(x),edge,Math.round(x+4*scale)-Math.round(x),h-2*edge);
  return sheet;
 }
 function wave(v,s,head){
  const {w,h,g,scale,still}=v,right=v.large?w-Math.round(44*scale):w,mid=h/2,reach=mid-(v.large?14*scale:scale);
  if(right<1)return false;
  if(still){
   // The picture stays while the sound goes on, so it needs its own copy.
   if(!v.kept&&s)v.kept={...s,low:s.low.slice(),high:s.high.slice(),head:head-s.gap};
   if(!v.stale)return false;
   s=v.kept;head=s?.head??head;
  }else if(v.kept){v.kept=null;v.stale=true;}
  if(calm&&!v.large){
   // Less movement wanted: a bar instead of a moving wave.
   const part=s?Math.max(0,(s.level+60)/60):0,thick=Math.min(h,5*scale),key=Math.round(w*part)+(s?.level>-1?'clip':s?.level>-6?'loud':'calm');
   if(v.stale||v.drew!==key){
    g.clearRect(0,0,w,h);g.fillStyle=colors.line;g.fillRect(0,mid-thick/2,w,thick);
    g.fillStyle=s?.level>-1?colors.clip:s?.level>-6?colors.loud:colors.calm;g.fillRect(0,mid-thick/2,w*part,thick);v.drew=key;v.stale=false;
   }
   return !!s&&s.level>-60;
  }
  // Packets come every 10 ms and pictures at other times. In the large wave that would tremble at its newest end.
  if(v.large&&s&&!still){const gap=Math.max(0,head-s.last);s.gap=gap>s.gap?Math.min(gap,8):s.gap*.99+Math.min(gap,8)*.01;head-=s.gap;}
  // Every place on the screen always holds the same columns, so the wave moves and does not tremble.
  const each=(v.large?LARGE:SMALL)*rate/right,first=Math.floor(head/each)-right+1,thin=Math.max(1,scale)/2;
  // The same places and the same sound in them: the picture is right already.
  const filled=s?Math.min(s.last,Math.ceil((first+right)*each)-1):0;
  const known=!v.stale&&v.s===s&&v.turn===s?.turn;
  if(known&&(v.first===first&&v.filled===filled||!v.any&&(!s||s.loud<first*each)))return v.any;
  Object.assign(v,{stale:false,s,turn:s?.turn,first,filled,any:false});
  g.clearRect(0,0,w,h);
  if(v.large){if(v.lines?.width!==w||v.lines.height!==h||v.lines.colors!==colors)v.lines=guides(w,h,right,mid,reach,scale);g.drawImage(v.lines,0,0);}
  g.fillStyle=s?.muted||!s?colors.line:colors.quiet;g.globalAlpha=.5;g.fillRect(0,mid-thin,right,thin*2);g.globalAlpha=1;
  let now='';
  if(s)for(let x=0;x<right;x++){
   let a=Math.floor((first+x)*each),b=Math.max(a+1,Math.floor((first+x+1)*each)),low=0,high=0;
   if(b<=s.last-KEPT||a>s.last)continue;
   for(b=Math.min(b,s.last+1),a=Math.max(a,s.last-KEPT+1);a<b;a++){const p=a%KEPT;if(s.low[p]<low)low=s.low[p];if(s.high[p]>high)high=s.high[p];}
   if(!low&&!high)continue;
   v.any=true;
   const loud=Math.max(-low,high),up=Math.max(thin,tall(high/32767)*reach),down=Math.max(thin,tall(-low/32767)*reach),k=loud>=32392?'clip':loud>=16422?'loud':'calm';
   if(k!==now)g.fillStyle=colors[now=k];
   g.fillRect(x,mid-up,1,up+down);
  }
  if(still)v.any=false;
  return v.any;
 }
 // The lines behind the large wave are drawn once and laid under every picture.
 function guides(w,h,right,mid,reach,scale){
  const sheet=new OffscreenCanvas(w,h),g=sheet.getContext('2d');sheet.colors=colors;
  g.font=11*scale+'px "Geist Mono", monospace';g.textBaseline='middle';g.fillStyle=colors.text;g.strokeStyle=colors.line;g.lineWidth=Math.max(1,Math.round(scale));
  for(const level of [0,-6,-12,-24]){
   const y=Math.round(tall(10**(level/20))*reach);
   g.beginPath();for(const at of [mid-y,mid+y]){g.moveTo(0,Math.round(at)+.5);g.lineTo(right,Math.round(at)+.5);}g.stroke();
   g.fillText(String(level),right+8*scale,mid-y);
  }
  return sheet;
 }
 const renew=()=>{for(const v of views.values()){v.stale=true;v.lines=null;}draw();};
 // The fonts of the page do not reach this thread.
 try{const font=new FontFace('Geist Mono','url(GeistMono.woff2)');self.fonts.add(font);font.load().then(renew,()=>{});}catch{}

 self.onmessage=({data:m})=>{
  const v=views.get(m.key);
  if(m.kind==='view')views.set(m.key,{canvas:m.canvas,g:m.canvas.getContext('2d'),shape:m.shape,large:m.large,steps:m.steps,id:'',w:0,h:0,scale:1,seen:false,still:false,stale:true});
  else if(m.kind==='size'){v.canvas.width=v.w=m.w;v.canvas.height=v.h=m.h;v.scale=m.scale;v.stale=true;}
  else if(m.kind==='sound'){v.id=m.id;v.still=m.still;v.stale=true;v.kept=null;}
  else if(m.kind==='seen'){v.seen=m.seen;v.stale=true;}
  else if(m.kind==='gone')views.delete(m.key);
  else if(m.kind==='look'){colors=m.colors;calm=m.calm;renew();}
  else if(m.kind==='hidden'){hidden=m.hidden;if(hidden)hangUp();}
  else if(m.kind==='url'){url=m.url;hangUp();show(false);clearTimeout(again);again=0;retry=0;}
  else if(m.kind==='stats')return postMessage({kind:'stats',stats:{blocks,drawn,sounds:[...sounds.keys()],late,missing,waits:[...waits]}});
  connect();draw();
 };
 return {};
}
if(typeof document!=='undefined')levels.install();
// Older functions call the values they are given "levels", too.
const soundIsLive=()=>levels.on();
