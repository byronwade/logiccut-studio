'use strict';
// A long movie seen as a whole has thousands of clips a few pixels wide. A clip that narrow shows nothing but its
// color, so a row with many of them paints them on one canvas instead of building a button for each.
// The clip under the pointer and the selected clip are real buttons all the same. Clicking, dragging, menus, hints
// and the keyboard therefore work on them as they do on every other clip.
const clipCrowd=desk=>{
 const NARROW=28,MANY=60,HEIGHT=40,LEAST=2;
 const root=document.documentElement,colors=new Map();
 let rows=[],over=null;
 const width=c=>c.n*desk.scale();
 // The colors stay in movie.css. A clip of each sort is asked once for its own.
 function color(c,role){
  const missing=!!desk.media(c)?.offline,key=[root.dataset.theme,c.kind,role,missing].join();
  let v=colors.get(key);
  if(!v){
   const b=node('button','movie-block'+(missing?' offline':''));
   b.dataset.kind=c.kind;b.dataset.role=role;b.hidden=true;desk.host().append(b);
   v=getComputedStyle(b).backgroundColor;b.remove();colors.set(key,v);
  }
  return v;
 }
 const faint=(c,t)=>t.hidden||c.hidden||c.kind==='audio'&&(t.mute||c.mute);
 function paint(row){
  const {canvas,t,list,from,wide}=row,g=canvas.getContext('2d'),dots=canvas.width/wide;
  const accent=getComputedStyle(root).getPropertyValue('--accent'),chosen=desk.selection();
  g.clearRect(0,0,canvas.width,canvas.height);
  for(const c of list){
   if(row.real.has(c.id))continue;
   const a=Math.round((desk.x(c.at)-from)*dots),b=Math.max(Math.round((desk.x(c.at+c.n)-from)*dots),a+LEAST*dots);
   const w=b-a>=3*dots?b-a-dots:b-a;
   g.globalAlpha=!desk.media(c)?.offline&&faint(c,t)?.48:1;
   g.fillStyle=color(c,t.role);
   if(w<4*dots)g.fillRect(a,0,w,canvas.height);
   else{
    // The corners and the light edge of a real clip, so that both sorts can stand side by side.
    g.beginPath();g.roundRect(a,0,w,canvas.height,Math.min(5*dots,w/2));g.fill();
    g.beginPath();g.roundRect(a+dots/2,dots/2,w-dots,canvas.height-dots,Math.min(4.5*dots,w/2-dots/2));g.lineWidth=dots;g.strokeStyle='#ffffff14';g.stroke();
   }
   if(chosen.has(c.id)){g.globalAlpha=1;g.fillStyle=accent;g.fillRect(a,0,w,2*dots);g.fillRect(a,canvas.height-2*dots,w,2*dots);}
  }
  g.globalAlpha=1;
 }
 function real(row,c){
  const b=desk.block(c,row.t);
  row.real.set(c.id,b);row.lane.append(b);
  b.addEventListener('pointerleave',leave);
  return b;
 }
 // The one the pointer was on goes back into the painting, unless it was chosen or is being dragged.
 function leave(){
  const was=over;over=null;
  if(!was||was.id===desk.selected()||desk.dragging())return;
  was.row.real.get(was.id)?.remove();was.row.real.delete(was.id);paint(was.row);
 }
 function find(row,clientX){
  const f=desk.frame(clientX),least=LEAST/desk.scale(),reach=NARROW/desk.scale();
  let lo=0,hi=row.list.length;
  while(lo<hi){const m=(lo+hi)>>1;if(row.list[m].at<=f)lo=m+1;else hi=m;}
  for(let i=lo-1;i>=0&&row.list[i].at>=f-reach-1;i--)if(row.list[i].at+Math.max(row.list[i].n,least)>f)return row.list[i];
  return null;
 }
 // The real button for the painted clip at this place, or nothing where the row is empty.
 function pick(e){
  const row=rows.find(r=>r.canvas===e.target);
  if(!row)return null;
  const c=find(row,e.clientX);
  if(over&&(over.row!==row||over.id!==c?.id))leave();
  if(!c)return null;
  let b=row.real.get(c.id);
  if(!b){b=real(row,c);over={row,id:c.id};paint(row);}
  return b;
 }
 new MutationObserver(()=>{for(const row of rows)paint(row);}).observe(root,{attributes:true,attributeFilter:['data-theme','data-accent']});
 return {
  pick,
  start(){rows=[];over=null;},
  // Takes the clips of a row that are in view. Paints what is too small to read and gives back the rest.
  row(lane,t,list){
   const small=list.filter(c=>width(c)<NARROW);
   if(small.length<=MANY)return list;
   const {from,wide}=desk.view(),dots=Math.min(2,devicePixelRatio||1),canvas=node('canvas','movie-crowd');
   canvas.width=Math.round(wide*dots);canvas.height=HEIGHT*dots;
   canvas.style.left=from+'px';canvas.style.width=wide+'px';
   canvas.setAttribute('role','img');canvas.setAttribute('aria-label',t.name+' · '+small.length.toLocaleString()+' clips. Zoom in to see each one.');
   canvas.onpointermove=e=>{if(!e.buttons)pick(e);};
   canvas.onpointerleave=e=>{if(over&&!over.row.real.get(over.id)?.contains(e.relatedTarget))leave();};
   const row={lane,t,canvas,list:small,from,wide,real:new Map()};
   // Under the marks for missing pictures, which can be clicked too.
   lane.insertBefore(canvas,lane.querySelector(':scope>.movie-gap'));rows.push(row);
   const chosen=small.find(c=>c.id===desk.selected());if(chosen)real(row,chosen);
   paint(row);
   return list.filter(c=>width(c)>=NARROW);
  },
  // Another clip was chosen, maybe from the keyboard: it needs its button, and the one before goes back.
  chosen(){
   const id=desk.selected();
   for(const row of rows){
    for(const [key,b] of row.real)if(key!==id&&key!==over?.id&&b!==document.activeElement){b.remove();row.real.delete(key);}
    const c=!row.real.has(id)&&row.list.find(c=>c.id===id);
    if(c)real(row,c);
    paint(row);
   }
  }
 };
};
