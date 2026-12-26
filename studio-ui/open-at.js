'use strict';
// What opens, opens where the person pressed. Every menu and small box asks here for its place,
// and here a press beside it closes it.
//
//  openAt.place(box,{…})   puts a box that is filled and in sight. Says false when nothing belongs to it.
//    menu     a menu: at the pointer after a right-click, else at the button. Without it the box is a
//             short form or a list: beside the whole row that was pressed, else at the button.
//    close    how to close it. saved: what is typed in it is kept anyway, so a press beside it closes it.
//    home     the control it belongs to when nothing was pressed, as after a key or in Search.
//    at       an element, a point {x,y}, or what last() gave. Without it: the last real press.
//    sides, end, width, tall    the order to try, right edges in line, its width, the height it will need.
//  openAt.watch(box,{close})  a box that finds its own place. drop(box): it closed.
//  openAt.turn(box, back)     it shows another page now, at the same place. back: what the way there gave.
//  openAt.last()              the last real press, for something that waits for the program before it opens.
const openAt=(()=>{
 const $=id=>document.getElementById(id);
 const ROWS='.layer-row,.outline-scene,.source-row,.mixer-row,.cue-card,.movie-track-heading';
 const PRESSED='button,summary,select,a,[role=button],[role=option],.movie-block,'+ROWS;
 // These answer the first press, also while something is open. Any other press only closes what is open.
 const AT_ONCE='.air-card,#undoBar,#titlebar,#docbar,#tabs,#micQuick,#solo-silence,.board-press,.deck-pill,.sounds-plus,[aria-label^="Mute "]:not([aria-pressed=true]),[aria-haspopup],input,textarea,select,[contenteditable=true]';
 const NAMES=['layer','scene','id','track','item'];
 const UNDER=['below','above','right','left'],BESIDE=['right','left','below','above'];
 const open=new Map(); // The newest is last.
 let press=null,used=0,twice=null;
 const shown=n=>!!n?.isConnected&&!n.hidden&&n.getClientRects().length>0;
 const rect=n=>{const {left,top,right,bottom,width,height}=n.getBoundingClientRect();return {left,top,right,bottom,width,height};};
 const known=()=>{for(const box of [...open.keys()])if(!shown(box))open.delete(box);return [...open.values()];};
 const newest=()=>known().at(-1);

 // ---- What was pressed
 function note(e){
  const key=e.type==='keydown';
  if(key&&/^(Control|Shift|Alt|Meta|Tab|Escape|Home|End|Arrow.+|Page.+)$/.test(e.key))return;
  const on=key?document.activeElement:e.target,inside=known().reverse().find(m=>m.box.contains(on)),row=on?.closest?.(ROWS);
  const menuKey=key&&(e.key==='ContextMenu'||e.key==='F10'&&e.shiftKey),plain=!e.ctrlKey&&!e.altKey&&!e.metaKey;
  // A key that works everywhere belongs to no button, even when one has the focus. Search belongs to none either.
  if(on?.closest?.('#ask')||key&&!inside&&!menuKey&&!(plain&&(row||['Enter',' '].includes(e.key)))){press=null;return;}
  const el=on?.closest?.(PRESSED)||on;
  press={el,x:key?null:e.clientX,y:key?null:e.clientY,right:!key&&e.button===2,key,menuKey,act:key?plain&&(e.key==='Enter'||e.key===' '&&!!el?.matches?.('button')):!!on?.closest?.('button'),seen:el?.getBoundingClientRect?rect(el):null,room:state.room,
   box:inside?.box,via:inside?.from,time:performance.now()};
 }
 // Pressed in a menu that is gone, or about to show something else: it belongs to what that one was opened at.
 function origin(from,box){while(from?.box&&(from.box===box||!shown(from.box)))from=from.via;return from||null;}
 // A list can draw its rows again. The row of the same thing is the same row.
 function same(el){
  if(!el||shown(el))return el||null;
  const name=el.matches?.(ROWS)&&NAMES.find(k=>el.dataset[k]);
  if(name)return [...document.querySelectorAll(`[data-${name}="${CSS.escape(el.dataset[name])}"]`)].find(n=>n.matches(ROWS)&&shown(n))||null;
  return el.id&&shown($(el.id))?$(el.id):null;
 }
 // Not scrolled away under the edge of its list, and not hidden.
 function inSight(n){
  if(!shown(n))return false;
  const r=rect(n),x=(r.left+r.right)/2,y=(r.top+r.bottom)/2;
  for(let p=n.parentElement;p&&p!==document.body;p=p.parentElement){
   if(getComputedStyle(p).overflow==='visible')continue;
   const q=rect(p);if(x<q.left||x>q.right||y<q.top||y>q.bottom)return false;
  }
  return x>0&&y>0&&x<innerWidth&&y<innerHeight;
 }

 // ---- Where that is on the screen
 function where(from,menu){
  const dot={left:from.x,right:from.x,top:from.y,bottom:from.y};
  if(from.x!=null&&(from.right&&menu||!from.el))return {r:dot,sides:UNDER,gap:menu?1:6};
  const row=same(from.el?.closest?.(ROWS));
  if(row&&(!menu||from.menuKey))return {r:rect(row),sides:BESIDE,gap:6};
  const el=same(from.el),r=el?rect(el):from.room===state.room&&from.seen?.width?from.seen:null;
  if(!r)return null;
  // Something wide, such as a clip or the picture: at the pointer, and above or below a clip, never on it.
  if(!menu&&from.x!=null&&(from.right||r.width>240))return {r:r.height<120?{...r,left:from.x,right:from.x}:dot,sides:UNDER,gap:6};
  return {r,sides:UNDER,gap:6};
 }
 // Where a box goes. Numbers in, numbers out. The first side where all of it fits. Else the side that shows
 // the most, and it scrolls inside. Else narrower beside it. Else over it, but always in the window.
 function spot(at,size,win,{sides=UNDER,end=false,gap=6,edge=8,min=200,narrow=300}={}){
  const L=edge,R=win.w-edge,T=win.bar||edge,B=win.h-edge,under=Math.max(T,at.bottom+gap),over=Math.min(at.top,B+gap);
  const fit=(v,lo,hi)=>Math.max(lo,Math.min(v,hi)),w=Math.min(size.w,R-L);
  const wide={below:R-L,above:R-L,right:R-at.right-gap,left:at.left-gap-L},tall={below:B-under,above:over-gap-T,right:B-T,left:B-T};
  const best=sides.map((side,n)=>{
   const h=Math.min(size.h,tall[side]);
   if(wide[side]<w||h<Math.min(size.h,min))return null;
   return {side,n,w,h,cut:size.h-h,x:side==='right'?at.right+gap:side==='left'?at.left-gap-w:fit(end?at.right-w:at.left,L,R-w),
    y:side==='below'?under:side==='above'?over-gap-h:fit(at.top,T,B-h)};
  }).filter(Boolean).sort((p,q)=>(p.cut>0)-(q.cut>0)||(p.cut>0?q.h-p.h:0)||p.n-q.n)[0];
  if(best)return best;
  const side=wide.right>=wide.left?'right':'left';
  if(wide[side]>=narrow&&wide[side]<w)return spot(at,{...size,w:wide[side]},win,{sides:[side],gap,edge,min,narrow});
  const h=Math.min(size.h,B-T);
  return {side:'over',n:9,w,h,cut:size.h-h,x:fit(at.left,L,R-w),y:fit(under,T,B-h)};
 }

 // ---- One open box
 const STYLE=['position','margin','left','top','right','bottom','width','maxHeight','minHeight','transformOrigin'];
 const fields=box=>[...box.querySelectorAll('input:not([type=search],[type=checkbox],[type=radio],[type=range],[type=file]),textarea')];
 function drop(box){
  const me=open.get(box);
  open.delete(box);
  if(me?.note){box.removeEventListener('change',me.note);box.removeEventListener('click',me.note);}
  if(!me?.placed)return;
  removeEventListener('resize',me.put);box.removeEventListener('input',me.typing);
  for(const k of STYLE)box.style[k]='';
  delete box.dataset.side;box.classList.remove('opens');
 }
 // form: every choice in it counts, not only words. changed: it came back with words in it.
 // aside: offers to bring it back and says true. Where there is no such offer, a box with typed words stays open.
 function watch(box,{close,saved=false,from=null,form=false,changed=false,aside=null}={}){
  drop(box);
  const first=new Map(fields(box).map(n=>[n,n.value]));
  const me={box,close,from,changed,aside,busy:()=>!!box.querySelector('[aria-busy=true]'),unsaved:()=>me.changed||!saved&&fields(box).some(n=>n.value!==(first.has(n)?first.get(n):n.defaultValue))};
  if(form){
   me.note=e=>{if(e.type==='change'||e.target.closest('button')&&!e.target.closest('.dock-heading'))me.changed=true;};
   box.addEventListener('change',me.note);box.addEventListener('click',me.note);
  }
  open.set(box,me);return me;
 }
 function place(box,{at,home,menu=false,close,saved,form,changed,aside,sides,end=false,width,tall=0}={}){
  const recent=press&&performance.now()-press.time<3000?press:null;
  const from=origin(at===undefined?recent:at?.nodeType?{el:at}:at,box);
  const root=document.documentElement,own=()=>(typeof home==='string'?[...document.querySelectorAll(home)]:[home]).find(inSight);
  const find=()=>from&&where(from,menu)||(own()?where({el:own()},menu):null);
  let got=find();
  drop(box);
  if(!got&&!menu)return false;
  const me=watch(box,{close,saved,form,changed,aside,from:from||(own()?{el:own()}:null)}),s=box.style;
  me.placed=true;
  me.put=()=>{
   if(!shown(box))return drop(box);
   got=find()||got;
   // The red border while live takes a little of the window.
   const edge=8+(root.hasAttribute('data-air')?6:0),bar=root.dataset.window?0:$('titlebar')?.getBoundingClientRect().bottom||0;
   const T=Math.max(edge,bar+4),B=innerHeight-edge,px=v=>Math.round(v)+'px';
   Object.assign(s,{position:'fixed',margin:'0',right:'auto',bottom:'auto',left:'0',top:'0',minHeight:'',maxHeight:'none',width:width?Math.min(width,innerWidth-2*edge)+'px':''});
   // A list that is still loading keeps the room it will need, so the box never jumps to another side.
   const measure=()=>({w:box.offsetWidth,h:Math.max(box.offsetHeight,Math.min(tall,innerHeight*.6))});
   const r=got?.r||{left:innerWidth/2,right:innerWidth/2,top:innerHeight/4,bottom:innerHeight/4},how={sides:sides||got?.sides,end,gap:got?.gap,edge};
   const win={w:innerWidth,h:innerHeight,bar:T};
   let size=measure(),p=spot(r,size,win,how);
   if(p.w<size.w){s.width=px(p.w);size=measure();p=spot(r,{...size,w:p.w},win,how);}
   if(!got)p.x=(innerWidth-p.w)/2;
   // The edge at the button stays where it is, and the other one moves when the box grows.
   // Beside a low row it ends where the row ends. When it is too tall for that it moves up no more than it must.
   const beside=p.side==='right'||p.side==='left',up=p.side==='above'||beside&&r.top+size.h>B&&r.bottom-size.h>=T;
   const low=p.side==='above'?p.y+p.h:Math.min(B,r.bottom);
   s.left=px(p.x);
   if(up)Object.assign(s,{top:'auto',bottom:px(innerHeight-low),maxHeight:px(low-T)});
   else Object.assign(s,{top:px(p.y),maxHeight:px(B-p.y)});
   box.dataset.side=p.side;me.room=[T,B];
   const mid=Math.max(0,Math.min(p.w,(r.left+r.right)/2-p.x));
   s.transformOrigin=beside?`${p.side==='right'?'0':'100%'} ${up?'100%':'0'}`:`${Math.round(mid)}px ${up?'100%':'0'}`;
  };
  // Another page in it: the edge at the button stays. When the page is too tall or too short for that it moves no more than it must.
  // Gives back where that edge was, for the way back.
  me.turn=back=>{
   const up=s.bottom!=='auto',[T,B]=me.room,px=v=>Math.round(v)+'px',was=up?innerHeight-parseFloat(s.bottom):parseFloat(s.top);
   Object.assign(s,{minHeight:'',maxHeight:'none'});
   const h=Math.min(box.offsetHeight,B-T),{top=0,bottom=innerHeight}=got?.r||{};
   const y=up?Math.min(Math.max(back??was,T+h),bottom+h):Math.max(Math.min(back??was,B-h),top-h);
   Object.assign(s,up?{bottom:px(innerHeight-y),maxHeight:px(y-T)}:{top:px(y),maxHeight:px(B-y)});
   return was;
  };
  // Its top would come down to meet a shorter list under the pointer. Typing in it freezes the height.
  me.typing=()=>{if(s.bottom!=='auto'&&s.bottom)s.minHeight=box.offsetHeight+'px';};
  me.put();
  addEventListener('resize',me.put);box.addEventListener('input',me.typing,{once:true});
  // Small movement after the mouse. None after a key, and none while viewers or a recording see the screen.
  const busy=state.streaming||state.studio?.recording?.active;
  if(!recent?.key&&!busy){void box.offsetWidth;box.classList.add('opens');}
  return true;
 }

 // ---- A press beside it
 // Somebody goes on elsewhere. Typed words are offered back first. Work that is still going on stays where it is.
 function leave(me){
  if(me.busy()||me.unsaved()&&!me.aside?.())return false;
  me.close();return true;
 }
 // The rest of a press that only closed something: it must not reach what lies under it.
 const REST=['pointerup','mousedown','mouseup','click','auxclick'];
 const stop=e=>{e.preventDefault();e.stopImmediatePropagation();if(e.type==='click'||e.type==='auxclick')free();};
 function free(){for(const type of REST)removeEventListener(type,stop,true);}
 function swallow(e){e.preventDefault();e.stopImmediatePropagation();for(const type of REST)addEventListener(type,stop,true);}
 addEventListener('pointerdown',e=>{
  free();
  // The second half of a double press still belongs to the first. It must not switch a scene that viewers see.
  if(twice&&performance.now()-used<400&&Math.hypot(e.clientX-twice.x,e.clientY-twice.y)<6){twice=null;return swallow(e);}
  twice=null;
  const me=newest(),on=e.target;
  if(!me?.close||me.box.contains(on))return note(e);
  const own=same(me.from?.el),again=own&&!me.from.right&&own.contains(on);
  // A right click opens a menu in its place. A control that answers at once, such as a mute button, leaves typed words open.
  if(!again&&(e.button===2||on.closest?.(AT_ONCE))){
   if(e.button===2||!me.unsaved())leave(me);
   return note(e);
  }
  swallow(e);
  used=performance.now();twice=again?null:{x:e.clientX,y:e.clientY};
  leave(me);
 },true);
 addEventListener('pointerup',()=>setTimeout(free,0));
 addEventListener('pointercancel',free,true);
 addEventListener('dblclick',e=>{if(performance.now()-used<600)stop(e);},true);
 addEventListener('keydown',note,true);
 // Escape closes the newest box also when the keyboard is somewhere else. Inside it, the box's own keys come first.
 addEventListener('keydown',e=>{
  if(e.key!=='Escape'||e.defaultPrevented||shown($('countdown'))||shown($('askMenu')))return;
  const me=newest();
  if(!me?.close||me.box.contains(e.target))return;
  e.preventDefault();e.stopImmediatePropagation();me.close(true);
 },true);

 // Something in it would be lost.
 const held=box=>{const me=open.get(box);return !!me&&(me.unsaved()||me.busy());};
 // Something else is about to take its place: typed words are offered back first.
 const aside=box=>{const me=open.get(box);if(me&&!me.busy()&&me.unsaved())me.aside?.();};
 // A button in it was just pressed: what opens now is its own next step.
 const step=box=>!!press?.act&&press.box===box&&performance.now()-press.time<3000;
 const turn=(box,back)=>{const me=open.get(box);return me?.placed?me.turn(back):undefined;};
 return {place,watch,drop,turn,held,aside,step,leave:box=>{const me=open.get(box);return !!me&&leave(me);},from:box=>open.get(box)?.from||null,spot,last:()=>press,isOpen:()=>known().some(m=>m.close)};
})();
