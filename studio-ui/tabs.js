'use strict';
// The open things, as tabs over the work. A tab is only a remembered place, because there is one view of everything.
// So a tab never changes what viewers see, and closing one stops nothing and throws nothing away.
const studioTabs=(()=>{
 const signs={live:'M12 12h.01M8.5 8.5a5 5 0 0 0 0 7M15.5 8.5a5 5 0 0 1 0 7M5.6 5.6a9 9 0 0 0 0 12.8M18.4 5.6a9 9 0 0 1 0 12.8',
  scene:'M12 3 3 8l9 5 9-5zM3 12.5l9 5 9-5',edit:'M6 6l12 12M6 18 18 6M4 6a2 2 0 1 0 4 0 2 2 0 1 0-4 0M4 18a2 2 0 1 0 4 0 2 2 0 1 0-4 0',
  animate:'M12 3 4 12l8 9 8-9z',inputs:'camera',deliver:'M12 3v12m-5-5 5-5 5 5M4 14v6h16v-6'};
 const words={live:'Record & live',edit:'Edit',animate:'Animate',inputs:'Devices',deliver:'Outputs'};
 let list=null,at=null,going=null,recent=[],strip,plus,kept='';
 const scenes=()=>state.studio?.scenes||[];
 // Settings, Plugins and the chat in full screen are pages of their own. No tab is open then, and every tab leads back to the work.
 const page=()=>document.documentElement.classList.contains('settings-open')||state.room==='plugins'||fullChat();
 const fullChat=()=>studioSidebar.isFull()&&!$('aiPanel').hidden;
 const sceneOf=id=>scenes().find(s=>s.id===id);
 function here(){
  const r=state.room;
  if(r==='design')return {place:'scene',id:sceneDesk.scene()?.id};
  if(animationDesk.active())return {place:'animate'};
  // Color and Sound are steps of the same video.
  return ['edit','color','audio'].includes(r)?{place:'edit',room:r}:{place:r};
 }
 const name=t=>t.place==='scene'?sceneOf(t.id)?.name||'Scene':t.place==='edit'?(typeof editorDesk!=='undefined'&&editorDesk.name?.())||words.edit:words[t.place];
 // The tabs of the last time. A scene that is gone, or belongs to another project, drops out without a word.
 function restore(){
  const old=state.settings?.layout?.tabs;list=[];
  for(const t of Array.isArray(old)?old.slice(0,12):[])if(t&&(words[t.place]||t.place==='scene'&&t.id)&&!list.some(o=>o.place===t.place&&o.id===t.id))list.push({place:t.place,id:t.id,room:t.room});
 }
 function sync(){
  // At the start the place of the last time is still being opened.
  if(!strip||!state.settings||!state.studio||document.documentElement.dataset.start)return;
  if(!list)restore();
  if(scenes().length){list=list.filter(t=>t.place!=='scene'||sceneOf(t.id));if(!list.includes(at))at=null;}
  const now=here();
  if(!going&&!page()&&(now.place!=='scene'||now.id)){
   let tab=list.find(t=>t.place===now.place&&t.id===now.id);
   // Another scene chosen in the list opens in the same tab. "+" makes a second one.
   if(!tab&&now.place==='scene'){tab=at?.place==='scene'?at:recent.find(t=>t.place==='scene'&&list.includes(t))||list.find(t=>t.place==='scene');if(tab)tab.id=now.id;}
   if(!tab){tab=now;list.splice(at?list.indexOf(at)+1:list.length,0,tab);}
   if(now.room)tab.room=now.room;
   at=tab;recent=[tab,...recent.filter(t=>t!==tab)];
  }
  draw();keep();
 }
 function keep(){
  const value=list.map(({place,id,room})=>({place,...(id?{id}:{}),...(room&&room!=='edit'?{room}:{})})),text=JSON.stringify(value);
  if(text===kept)return;
  const first=!kept;kept=text;
  if(first&&text===JSON.stringify(state.settings.layout.tabs))return;
  state.settings.layout.tabs=value;saveSettings();
 }
 async function go(tab){
  if(tab===at&&!going&&!page())return;
  settingsPage.leave();if(fullChat())studioSidebar.fullScreen(false);
  if(tab===at&&!going&&state.room!=='plugins')return sync();
  const mine=going=at=tab;draw();
  try{
   if(tab.place==='scene')await sceneDesk.open(tab.id);
   else if(tab.place==='animate')await studioSidebar.animate();
   else showRoom(tab.room||tab.place);
  }finally{if(going===mine){going=null;sync();}}
 }
 function open(place,id){
  let tab=list.find(t=>t.place===place&&t.id===id);
  if(!tab){tab={place,...(id?{id}:{})};list.splice(list.indexOf(at)+1,0,tab);}
  return go(tab);
 }
 function close(tab){
  if(!tab||list.length<2)return;
  const i=list.indexOf(tab),inside=strip.contains(document.activeElement);
  list.splice(i,1);recent=recent.filter(t=>t!==tab);
  const next=tab===at?recent.find(t=>list.includes(t))||list[Math.min(i,list.length-1)]:null,done=()=>{if(inside)strip.querySelector('[aria-current=page]')?.focus({preventScroll:true});};
  if(next){at=null;return go(next).finally(done);}
  draw();keep();done();
 }
 const step=by=>{const i=list.indexOf(at);if(list.length>1)return go(list[(i+by+list.length)%list.length]);};
 function more(){
  const free=scenes().filter(s=>!list.some(t=>t.place==='scene'&&t.id===s.id)),others=['live','edit','animate','inputs','deliver'].filter(p=>!list.some(t=>t.place===p));
  const hidden=[...strip.querySelectorAll('.tab[hidden]')].map(b=>b.tab),items=hidden.length?[{heading:'Open'},...hidden.map(t=>({text:name(t),run:()=>go(t)}))]:[];
  if(free.length)items.push(...(items.length?[null]:[]),{heading:'Scenes'},...free.slice(0,10).map(s=>({text:s.name,run:()=>open('scene',s.id)})));
  if(others.length)items.push(...(items.length?[null]:[]),...others.map(p=>({text:words[p],run:()=>open(p)})));
  if(typeof editorDesk!=='undefined')items.push(...(items.length?[null]:[]),{text:'Open a video…',run:async()=>{await open('edit');return editorDesk.library();}});
  appMenu.open(plus,items,'Open in a new tab');
 }
 function draw(){
  const air=!!(state.streaming||state.studio.recording?.active);
  const away=page(),rows=list.map(t=>[t,name(t),t===at&&!away,air&&t.place==='live']),key=JSON.stringify(rows.map(r=>[r[0].place,r[0].id,...r.slice(1)]))+list.length;
  if(strip.dataset.key===key)return;
  strip.dataset.key=key;
  const held=strip.contains(document.activeElement)&&document.activeElement.closest('.tab')?.tab;
  strip.replaceChildren(...rows.map(([tab,text,on,live])=>{
   const box=node('div','tab'),b=button('',text,()=>go(tab));
   b.className='tab-name';b.title=text;b.append(roomTools.icon(signs[tab.place]),node('span','',text));
   if(on)b.setAttribute('aria-current','page');
   b.tabIndex=on||away&&tab===at?0:-1;box.classList.toggle('on',on);box.classList.toggle('on-air',live);box.append(b);box.tab=tab;
   if(list.length>1){const x=button('','Close '+text,()=>close(tab));x.className='tab-close';x.title='Close'+(on?' · Ctrl+W':'');x.tabIndex=-1;x.append(roomTools.icon('M6 6l12 12M18 6 6 18'));box.append(x);}
   // The middle press closes, as in a browser.
   box.onpointerdown=e=>{if(e.button===1)e.preventDefault();};
   box.onauxclick=e=>{if(e.button===1){e.preventDefault();close(tab);}};
   return box;
  }),plus);
  if(held)([...strip.querySelectorAll('.tab')].find(b=>b.tab===held)||strip).querySelector('.tab-name')?.focus({preventScroll:true});
  tight();
 }
 // Little space: long names get shorter first. Then only the open tab keeps its words and the others show their sign.
 // What does not even fit as a sign is in the menu of "+", the one used longest ago first.
 function tight(){
  const tabs=[...strip.querySelectorAll('.tab')],room=strip.clientWidth-38;if(!tabs.length||!strip.clientWidth)return;
  strip.classList.remove('tight');for(const b of tabs)b.hidden=false;
  const least=tabs.map(b=>Math.min(b.querySelector('span').scrollWidth+44+(b.tab===at?20:0),130)),small=least.reduce((sum,w)=>sum+w+2,0)>room;
  strip.classList.toggle('tight',small);
  const kept=new Set([at,...recent,...list].filter(t=>list.includes(t)).filter((t,i,all)=>all.indexOf(t)===i).slice(0,1+Math.max(0,Math.floor((room-132)/38))));
  tabs.forEach((b,i)=>{b.style.minWidth=small?'':least[i]+'px';b.hidden=small&&!kept.has(b.tab);});
 }
 function keys(e){
  if(!e.ctrlKey||e.altKey||e.metaKey||e.repeat||!list?.length||!['Tab','w','W'].includes(e.key)||e.key!=='Tab'&&e.shiftKey)return;
  // Settings has keys of its own, for example while a new key is chosen there.
  if(document.documentElement.classList.contains('settings-open')||!$('modalBackdrop').hidden||!$('countdown').hidden||!$('askMenu').hidden)return;
  e.preventDefault();e.stopImmediatePropagation();
  // On one of the pages the first press only goes back to the work.
  guarded(()=>page()?at&&go(at):e.key==='Tab'?step(e.shiftKey?-1:1):close(at))();
 }
 function install(){
  if(panels.mode)return;
  strip=$('tabs');plus=button('','Open another scene or video',more);plus.id='tabPlus';plus.title='Open another scene or video';plus.setAttribute('aria-haspopup','menu');plus.append(roomTools.icon('M12 5v14M5 12h14'));
  strip.addEventListener('keydown',e=>{
   const all=[...strip.querySelectorAll('.tab-name'),plus],i=all.indexOf(e.target),to={ArrowRight:i+1,ArrowLeft:i-1,Home:0,End:all.length-1}[e.key];
   if(i<0||e.ctrlKey||e.altKey||e.metaKey)return;
   if(e.key==='Delete'&&e.target!==plus){e.preventDefault();e.stopPropagation();return void guarded(()=>close(e.target.closest('.tab').tab))();}
   if(to===undefined)return;
   e.preventDefault();e.stopPropagation();all[Math.max(0,Math.min(all.length-1,to))].focus();
  });
  addEventListener('keydown',keys,true);new ResizeObserver(tight).observe(strip);sync();
 }
 return {install,sync,open,close:()=>close(at),list:()=>(list||[]).map(t=>({place:t.place,id:t.id,name:name(t),on:t===at&&!page()}))};
})();
