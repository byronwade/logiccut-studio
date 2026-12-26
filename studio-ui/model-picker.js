// The model switcher in the chat box. Everything it shows comes from the program's
// snapshot (contract: `studio_models`), so there are no model names in this file.
// Load it before every other script: it must see its keys first.
(function(){
'use strict';
const svg=path=>`<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${path}</svg>`;
const ICON={next:svg('<path d="m6 4 4 4-4 4"/>'),back:svg('<path d="m10 4-4 4 4 4"/>'),check:svg('<path d="m3 8.5 3.2 3L13 4.5"/>'),star:svg('<path d="m8 2 1.8 3.8 4.2.6-3 2.9.7 4.1L8 11.4l-3.7 2 .7-4.1-3-2.9 4.2-.6z"/>')};
const MAIN=4,SEARCH_FROM=9,NAMES='logiccut.model.names';
const el=(tag,cls,text)=>{const n=document.createElement(tag);if(cls)n.className=cls;if(text!=null)n.textContent=text;return n};
const icon=name=>{const t=el('template');t.innerHTML=ICON[name];return t.content.firstChild};
const short=name=>String(name||'').replace(/^GPT-/,'');
// The first sentence of a longer explanation. Settings shows the rest.
const first=text=>String(text||'').split(/[:\n]/)[0].trim().replace(/\.?$/,'.');

let snap={stops:[],default:null,chatgpt:{},providers:[],models:[]},heard='';
// What this chat was given, or null while nobody chose. A new list never changes it.
let mine=null;
let button=null,panel=null,wave=null,rail=null,sign=null,wideButton=0,opts={},view='slider',refill=null,drag=null,pressed=null,stale=false;
// Names seen before, so a saved chat never shows an id while the list is being read.
let names={};try{names=JSON.parse(localStorage.getItem(NAMES))||{}}catch{}

const model=id=>snap.models.find(m=>m.id===id);
const provider=id=>snap.providers.find(p=>p.id===id);
const isPlan=id=>!String(id).startsWith('own:');
const plan=()=>reading()?[]:snap.models.filter(m=>m.source==='plan');
const keyed=()=>snap.models.filter(m=>m.source!=='plan'&&m.on!==false);
const usable=()=>[...plan(),...keyed()].filter(m=>m.available!==false);
const reading=()=>!!snap.chatgpt.connected&&snap.chatgpt.models_from==='starting';
const isOpen=()=>!!panel&&!panel.hidden;
const levelName=id=>({low:'Light',xhigh:'Extra high'})[id]||String(id).charAt(0).toUpperCase()+String(id).slice(1);
function nameOf(id){
 if(names[id])return names[id];
 const words=String(id).replace(/^own:[^:]*:/,'').split('/').pop().replace(/:.*$/,'').replace(/(\d)-(\d)(?=-|$)/g,'$1.$2').split(/[-_ ]+/);
 return words.map(w=>/^gpt$/i.test(w)?'GPT':w.charAt(0).toUpperCase()+w.slice(1)).join(' ').replace(/^GPT (?=\d)/,'GPT-');
}
function remember(s){
 if(!s||!s.name||names[s.model]===s.name)return;
 delete names[s.model];names[s.model]=s.name;names=Object.fromEntries(Object.entries(names).slice(-80));
 try{localStorage.setItem(NAMES,JSON.stringify(names))}catch{}
}

// What a choice means with the list of this moment. Kinds: stops (the recommended steps), model (one model's
// own levels), off (there, but not usable now), gone, out (ChatGPT signed out), reading, none.
function look(c){
 if(!c||!(c.stop||c.model))return {kind:'none',steps:[],i:0,s:null};
 const saved=c.model?{key:'',model:c.model,name:nameOf(c.model),effort:c.effort||null,level:c.effort?levelName(c.effort):''}:null;
 const steps=snap.stops.map(s=>({key:s.slot,model:s.model,name:s.model_name,effort:s.effort,level:s.effort_name||'',line:s.line})),i=c.stop?steps.findIndex(s=>s.key===c.stop):-1;
 if(reading()&&(c.stop||isPlan(c.model)))return {kind:'reading',steps,i,s:c===mine||!c.stop?saved:null};
 if(i>=0)return {kind:'stops',steps,i,s:steps[i]};
 if(!c.model)return c===mine?look(snap.default):{kind:'none',steps:[],i:0,s:null};
 const m=model(c.model);
 if(!m)return {kind:isPlan(c.model)&&!snap.chatgpt.connected?'out':'gone',steps:[saved],i:0,s:saved};
 const own=(m.levels||[]).map(l=>({key:l.id,model:m.id,name:m.name,effort:l.id,level:l.name,line:l.description}));
 if(!own.length)own.push({key:'',model:m.id,name:m.name,effort:null,level:''});
 let k=own.findIndex(s=>s.effort===c.effort);if(k<0)k=Math.max(0,own.findIndex(s=>s.effort===m.default_level));
 return {kind:m.available===false?'off':'model',steps:own,i:k,s:own[k]};
}
const now=()=>look(mine||snap.default);
const spoken=s=>[s.name,s.level&&s.level.toLowerCase()+' thinking'].filter(Boolean).join(', ');

// What a message is sent with. Always what the button says.
function current(){
 const v=now();if(!v.s)return {};
 const out={model:v.s.model};if(v.s.effort)out.effort=v.s.effort;
 // A step that is not offered right now stays with the chat, so it comes back when the list does.
 if(v.kind==='stops')out.stop=v.s.key;else if(mine&&mine.stop)out.stop=mine.stop;
 return out;
}
function paint(s){
 if(!button)return;
 const v=now(),shown=s||v.s;if(v.kind==='stops'||v.kind==='model'||v.kind==='off')remember(v.s);
 const name=shown?short(shown.name):v.kind==='reading'?'Automatic':'Choose a model',l=button.querySelector('.mp-level');
 const side=s?s.level:{off:'Not available',gone:'Not available',out:'Not connected'}[v.kind]||(shown?shown.level:'');
 button.querySelector('.mp-name').textContent=name;l.textContent=side;l.hidden=!side;
 const say=shown?[spoken(shown),shown.level===side?'':side].filter(Boolean).join('. '):name;
 button.setAttribute('aria-label','Model: '+say);button.title=say;
 const n=v.steps.length,k=s?v.steps.findIndex(x=>x.key===s.key):v.i;
 sign.set(v.kind!=='stops'&&v.kind!=='model'?null:n>1?Math.max(0,k)/(n-1):.5);
}
function commit(next){
 const before=JSON.stringify(current());mine=next;paint();
 const after=current();if(JSON.stringify(after)!==before&&opts.onchange)opts.onchange(after);
}

// The quiet line under the slider.
function words(v,s){
 const m=s&&model(s.model),p=m&&provider(m.provider),codex=snap.chatgpt.codex||{};
 if(v.kind==='reading')return ['Reading the models in your plan.'];
 if(v.kind==='out')return ['ChatGPT is not connected.','Connect',opts.connect];
 if(v.kind==='gone')return ['This model is not available any more. Choose another.'];
 const known=(v.kind==='stops'||m&&m.source==='plan')&&opts.state&&opts.state(codex);
 if(known)return known;
 if(v.kind==='off')return [m.notice?first(opts.tidy?opts.tidy(m.notice):m.notice):'Not available now.'];
 if(m&&m.source==='address')return [p&&p.local?'Runs on this PC.':'Sent to '+(p&&p.host||'your address')+'.'];
 if(m&&m.source==='key')return ['Billed by '+(p?p.name:'the company')+'.'];
 return [v.kind==='stops'&&s.key==='deepest'?'Slowest, and uses more of your plan.':s.line||''];
}

function place(){
 if(!isOpen())return;
 if(!button.getClientRects().length)return close(false);
 const b=button.getBoundingClientRect(),mid=b.right-(wideButton||b.width)/2,w=panel.offsetWidth,edge=12,box=opts.within&&opts.within.getBoundingClientRect();
 // Stay over the chat box it belongs to, and always inside the window.
 const low=box&&box.width>=w?box.left:edge,high=box&&box.width>=w?box.right:innerWidth-edge;
 const left=Math.max(edge,Math.min(innerWidth-w-edge,Math.max(low,Math.min(high-w,mid-w/2))));
 panel.style.left=Math.round(left*devicePixelRatio)/devicePixelRatio+'px';panel.style.setProperty('--mp-x',mid-left+'px');
 const above=b.top-24,below=innerHeight-b.bottom-24,up=above>=Math.min(panel.scrollHeight,360)||above>=below;
 panel.classList.toggle('down',!up);
 panel.style.top=up?'auto':b.bottom+8+'px';panel.style.bottom=up?innerHeight-b.top+8+'px':'auto';
 panel.style.maxHeight=Math.min(560,Math.max(120,up?above:below))+'px';
 if(panel.contains(rail)){
  // Put the wave on whole dots of the screen. While the panel opens it is drawn smaller: k takes that out.
  const p=panel.getBoundingClientRect(),q=rail.getBoundingClientRect(),k=w/p.width,d=devicePixelRatio,x=(q.left-p.left)*k,y=(q.top-p.top)*k,off=v=>Math.round(v*d)/d-v;
  panel.style.left=left+off(left+x)+'px';
  if(up){const h=innerHeight-b.top+8;panel.style.bottom=h-off(innerHeight-h-p.height*k+y)+'px'}
  else{const h=b.bottom+8;panel.style.top=h+off(h+y)+'px'}
 }
}
function draw(next,focus){
 view=next;refill=null;panel.style.height='';
 panel.classList.toggle('listing',view!=='slider');panel.dataset.view=view;panel.replaceChildren();
 if(view==='slider')drawSlider();else drawList();
 place();if(focus)focusFirst();
}
function focusFirst(){for(const q of ['.mp-track:not([aria-disabled=true])','.mp-find','[aria-current]','.mp-pick:not(:disabled)','button']){const t=panel.querySelector(q);if(t){t.focus({preventScroll:true});return}}}
function open(){
 if(!button)return;if(!panel)make();panel.hidden=false;wideButton=button.offsetWidth;openAt.watch(panel,{close,from:{el:button}});button.setAttribute('aria-expanded','true');
 draw(now().kind==='none'&&usable().length?'models':'slider',true);if(view==='slider'&&panel.contains(rail))wave.wake();
 if(opts.refresh)opts.refresh();
}
function close(back){
 if(!isOpen())return;
 undoDrag();wave.rest();panel.hidden=true;openAt.drop(panel);stale=false;pressed=null;button.setAttribute('aria-expanded','false');paint();
 if(back)button.focus({preventScroll:true});
}
function leave(run){close(false);if(run)run()}
function stepBack(){if(view==='slider'||view==='models'&&now().kind==='none')close(true);else draw(view==='models'?'slider':'models',true)}

// Plain keys pressed in the panel belong to the panel. In Studio digits switch cameras on air, Space plays and letters
// cut, and those listeners sit on the window too. Ctrl, Alt and F keys go through, so somebody on air can still mute.
// Keyup always goes through: a held push-to-talk key may be let go here.
addEventListener('keydown',e=>{
 if(!isOpen()||!(panel.contains(e.target)||e.target===document.body||e.target===document.documentElement))return;
 if(e.ctrlKey||e.altKey||e.metaKey||/^F\d+$/.test(e.key))return;
 e.stopImmediatePropagation();if(!e.isComposing)onkey(e);
},true);
function onkey(e){
 const at=document.activeElement,track=panel.querySelector('.mp-track'),find=panel.querySelector('.mp-find');
 if(e.key==='Tab'){
  const all=[...panel.querySelectorAll('button:not(:disabled),input,[tabindex="0"]')].filter(n=>n.getClientRects().length),i=all.indexOf(at);
  e.preventDefault();if(all.length)all[i<0?0:(i+(e.shiftKey?-1:1)+all.length)%all.length].focus();return;
 }
 if(e.key==='Escape'){
  e.preventDefault();if(e.repeat)return;
  if(drag)return undoDrag();
  if(find&&find.value){find.value='';find.oninput();return find.focus()}
  return stepBack();
 }
 if(drag)return e.preventDefault();
 if(track&&at===track){
  // Enter also opens the panel, so a held Enter must not close it again.
  if(e.key==='Enter'){e.preventDefault();if(!e.repeat)close(true)}
  else if(track.step(e.key))e.preventDefault();
 }else if(view!=='slider'&&(e.key==='ArrowDown'||e.key==='ArrowUp')){
  const all=[...panel.querySelectorAll('.mp-find,.mp-pick:not(:disabled)')],i=all.indexOf(at),down=e.key==='ArrowDown';
  e.preventDefault();const t=i<0?all[0]:all[(i+(down?1:-1)+all.length)%all.length];if(t)t.focus();
 }
}
function make(){
 panel=el('div','mp-panel');rail=el('div','mp-rail');wave=studioWave.slider(rail);panel.hidden=true;panel.setAttribute('role','dialog');panel.setAttribute('aria-label','Model');document.body.append(panel);
 // A press must end on the row where it began. A list that arrives in between waits.
 // A finger brings the stars out for good. The tap that did so still belongs to the row (see row()).
 panel.addEventListener('pointerdown',e=>{pressed=e.target;panel.classList.toggle('touch',e.pointerType==='touch')},true);
 const release=e=>{if(pressed)setTimeout(()=>{pressed=null;if(stale&&!drag)settle()},e.pointerType==='touch'?150:0)};
 addEventListener('pointerup',release,true);addEventListener('pointercancel',release,true);addEventListener('blur',release);
 panel.addEventListener('pointermove',e=>{if(!e.buttons&&!drag)release(e)});
 panel.addEventListener('focusout',e=>{if(e.relatedTarget&&!panel.contains(e.relatedTarget)&&!button.contains(e.relatedTarget))close(false)});
 addEventListener('resize',place);
 const watch=new ResizeObserver(place);watch.observe(button);if(opts.within)watch.observe(opts.within);
}

function undoDrag(){if(!drag)return;const d=drag;d.end();d.undo()}
function drawSlider(){
 const v=now();if(v.kind==='none')return drawAsk();
 const able=v.kind==='stops'||v.kind==='model',live=able&&v.steps.length>1,count=v.steps.length>1?v.steps.length:5;let i=v.i,said='';
 const title=el('button','mp-title'),name=el('b'),level=el('span'),text=el('p','mp-note');
 title.type='button';title.dataset.mp='title';title.append(name,level,icon('next'));title.onclick=()=>draw('models',true);
 const say=k=>{
  const s=live?v.steps[k]:v.s,[line,act,run]=words(v,s);
  fade(s?s.model+' '+s.level:'');
  name.textContent=s?short(s.name):'Automatic';level.textContent=s?s.level:'';level.hidden=!level.textContent;
  title.setAttribute('aria-label',(s?spoken(s):'Automatic')+'. Choose another model');
  text.replaceChildren(line);
  if(act&&run){const b=el('button','mp-link',act);b.type='button';b.dataset.mp='act';b.onclick=()=>leave(run);text.append(' ',b)}
  text.classList.toggle('wrap',!live||!!act);
 };
 // Name and level change with a short cross-fade. For that moment the old words lie over the new ones.
 const fade=next=>{
  const was=said;said=next;if(!was||was===next||studioWave.less())return;
  title.querySelector('.mp-was')?.remove();
  const old=el('i','mp-was');old.setAttribute('aria-hidden','true');old.append(...[...title.children].map(n=>n.cloneNode(true)));title.append(old);
  old.animate([{opacity:1},{opacity:0}],{duration:120,fill:'forwards'}).onfinish=()=>old.remove();
  for(const n of title.children)if(n!==old)n.animate([{opacity:0},{opacity:1}],120);
 };
 panel.append(title);
 // As wide as its longest step from the start, so nothing moves while somebody slides.
 if(live)title.style.minWidth=Math.max(...v.steps.map(s=>{name.textContent=short(s.name);level.textContent=s.level;level.hidden=!s.level;return title.offsetWidth}))+1+'px';
 if(live||v.kind==='reading'){
  const track=el('div','mp-track');
  track.tabIndex=live?0:-1;track.dataset.mp='track';track.setAttribute('role','slider');track.setAttribute('aria-label','Speed and depth');track.setAttribute('aria-valuemin','1');track.setAttribute('aria-valuemax',String(count));
  if(!live)track.setAttribute('aria-disabled','true');
  track.append(rail);panel.append(track);
  wave.set({count,at:Math.max(0,i),mode:live?'live':'flat',rise:true});
  const mark=k=>{track.setAttribute('aria-valuenow',String(k+1));if(live){track.setAttribute('aria-valuetext',spoken(v.steps[k]));paint(v.steps[k])}say(k)};
  // The step is taken from the list the person saw, also when a newer list is waiting.
  const save=k=>{i=k;wave.free(k);mark(k);const s=v.steps[k],next={model:s.model,effort:s.effort};if(v.kind==='stops')next.stop=s.key;commit(next)};
  if(live)mark(i);else say(0);
  // The playhead follows the finger, the words follow the nearest step, letting go snaps.
  const pos=e=>e.clientX-rail.getBoundingClientRect().left;
  track.addEventListener('pointerdown',e=>{
   if(e.button||!live||drag)return;
   e.preventDefault();track.focus({preventScroll:true});track.setPointerCapture(e.pointerId);
   drag={id:e.pointerId,x:e.clientX,moved:false,undo(){wave.land(i);mark(i)},end(){drag=null;track.classList.remove('dragging');if(track.hasPointerCapture(this.id))track.releasePointerCapture(this.id)}};
   const k=wave.near(pos(e));wave.ring(false);wave.land(k);mark(k);
  });
  track.addEventListener('pointermove',e=>{if(!drag||e.pointerId!==drag.id||(!drag.moved&&Math.abs(e.clientX-drag.x)<3))return;drag.moved=true;track.classList.add('dragging');const x=pos(e);wave.hold(x,e.timeStamp);mark(wave.near(x))});
  track.addEventListener('pointerup',e=>{if(!drag||e.pointerId!==drag.id)return;const k=wave.near(pos(e));drag.end();save(k)});
  track.addEventListener('pointerenter',e=>wave.over(live&&e.pointerType==='mouse'));track.addEventListener('pointerleave',()=>wave.over(false));
  const ring=()=>wave.ring(track.matches(':focus-visible'));track.addEventListener('focus',ring);track.addEventListener('blur',()=>wave.ring(false));
  track.addEventListener('pointercancel',e=>{if(drag&&e.pointerId===drag.id)undoDrag()});
  track.step=key=>{const to={ArrowLeft:i-1,ArrowDown:i-1,ArrowRight:i+1,ArrowUp:i+1,PageDown:i-1,PageUp:i+1,Home:0,End:count-1}[key];if(to==null)return false;requestAnimationFrame(ring);save(Math.max(0,Math.min(count-1,to)));return true};
 }else{
  // Nothing to slide: one step only, or a model that cannot be used now. The same row, at rest.
  const still=el('div','mp-still');still.setAttribute('aria-hidden','true');still.append(rail);panel.append(still);
  wave.set({count:1,at:0,mode:able?'still':'flat'});say(0);
 }
 // Levels without a description leave no empty strip.
 text.hidden=live?!v.steps.some(s=>words(v,s)[0]):!text.textContent;
 panel.classList.toggle('bare',text.hidden);panel.append(text);
}
function drawAsk(){
 const box=el('div','mp-ask'),row=el('div'),a=el('button','','Connect ChatGPT'),b=el('button','','Use a key');
 box.append(el('strong','','No model connected'),el('p','',opts.settings?'Use the models in your ChatGPT plan, or your own key.':'Use the models in your ChatGPT plan.'),row);
 a.type=b.type='button';a.onclick=()=>leave(opts.connect);b.onclick=()=>leave(opts.settings);
 row.append(a);if(opts.settings)row.append(b);panel.append(box);
}

function row({key,name,line,on,off,star,go,pick}){
 const r=el('div','mp-row'+(go?' mp-go':'')),b=el('button','mp-pick');
 b.type='button';b.dataset.mp=key;b.append(el('b','',name));if(off||line)b.append(el('small','',off||line));b.onclick=pick;b.disabled=!!off;
 if(on)b.setAttribute('aria-current','true');
 r.append(b);
 if(star){
  const s=el('button','mp-star'),say=()=>{s.setAttribute('aria-pressed',String(!!star.favorite));s.setAttribute('aria-label','Favorite: '+name);s.title=star.favorite?'Remove from favorites':'Add to favorites'};
  s.type='button';s.dataset.mp='star '+key;s.append(icon('star'));say();s.onclick=e=>{if(e.pointerType==='touch'&&pressed&&!s.contains(pressed))return pick();star.favorite=!star.favorite;say();if(opts.favorite)opts.favorite(star.id,star.favorite)};
  r.classList.add('mp-starred');r.append(s);
 }
 if(on){r.classList.add('mp-on');r.append(icon('check'))}else if(go)r.append(icon('next'));
 return r;
}
function modelRow(m,line){
 const v=now(),same=!!v.s&&v.s.model===m.id;
 return row({key:m.id,name:m.name,line:line===undefined?m.description:line,on:same&&v.kind!=='stops',off:m.available===false&&(m.notice?first(m.notice):'Not available now.'),star:m,
  pick:()=>{commit({model:m.id,effort:same&&current().effort||m.default_level||null});draw('slider',true)}});
}
function drawList(){
 const head=el('div','mp-head'),back=el('button','mp-back'),rows=el('div','mp-rows'),chat=view==='chatgpt',company=()=>provider(view);
 back.type='button';back.dataset.mp='back';back.append(icon('back'));back.setAttribute('aria-label','Back');back.onclick=stepBack;
 head.append(back,el('span','',view==='models'?'Models':chat?'ChatGPT':company()?company().name:'Models'));panel.append(head);
 let fill;
 if(view==='models')fill=()=>fillModels(rows);
 else{
  head.append(el('em','',chat?'Your plan':view==='custom'?'Your address':'Your key'));
  const all=()=>chat?plan():keyed().filter(m=>m.provider===view);let find=null;
  if(all().length>=SEARCH_FROM){
   find=el('input','mp-find');find.type='search';find.placeholder='Find a model';find.setAttribute('aria-label','Find a model');find.spellcheck=false;find.dataset.mp='find';
   // The panel keeps its height while somebody searches, so the field stays under their eyes.
   find.oninput=()=>{panel.style.height=panel.offsetHeight+'px';fill();rows.scrollTop=0;place()};
   panel.append(find);
  }
  fill=()=>{
   const q=find?find.value.trim().toLowerCase():'',found=all().filter(m=>(m.name+' '+m.id).toLowerCase().includes(q));
   rows.replaceChildren(...found.map(m=>modelRow(m)));if(!found.length)rows.append(el('p','mp-none',q?'No model with that name.':'No models here now.'));
  };
 }
 panel.append(rows);fill();refill=()=>{fill();return rows};
}
function fillModels(rows){
 rows.replaceChildren();
 const v=now(),mainly=plan(),own=keyed(),usual=!reading()&&(snap.stops.find(s=>s.slot==='balanced')||snap.stops[0]);
 if(usual)rows.append(row({key:'stops',name:'Recommended',line:'The right model for each step, fast to deep',on:v.kind==='stops',pick:()=>{if(now().kind!=='stops')commit({stop:usual.slot,model:usual.model,effort:usual.effort});draw('slider',true)}}));
 if(reading())rows.append(el('p','mp-none','Reading the models in your plan.'));
 // The newest few, the favorites and the one in use. The rest is one step away.
 const shown=(mainly.length?mainly:own).slice(0,MAIN);
 for(const m of [...snap.models.filter(m=>m.favorite&&m.on!==false&&(m.source!=='plan'||!reading())),v.s&&v.kind!=='stops'&&model(v.s.model)])if(m&&!shown.includes(m))shown.push(m);
 shown.forEach(m=>rows.append(modelRow(m,m.source==='plan'?m.description:(provider(m.provider)||{}).name)));
 const more=[];
 if(mainly.length>MAIN)more.push({key:'chatgpt',name:'All ChatGPT models',pick:()=>draw('chatgpt',true)});
 for(const p of snap.providers)if(own.some(m=>m.provider===p.id&&(mainly.length||!shown.includes(m))))more.push({key:'company '+p.id,name:p.name,line:p.id==='custom'?'Your address':'Your key',pick:()=>draw(p.id,true)});
 if(!snap.chatgpt.connected&&opts.connect)more.push({key:'connect',name:'Connect ChatGPT',pick:()=>leave(opts.connect)});
 if(opts.settings)more.push({key:'settings',name:'Models and keys',pick:()=>leave(opts.settings)});
 if(!rows.childElementCount)rows.append(el('p','mp-none',opts.settings?'No models yet. Connect ChatGPT or add your own key.':'No models yet. Connect ChatGPT first.'));
 else if(more.length)rows.append(el('div','mp-line'));
 more.forEach(o=>rows.append(row({...o,go:true})));
}

// A new list changes what is on screen in place. The person keeps their spot, the focus and the search words.
function settle(){
 stale=false;paint();if(!isOpen())return;
 const at=document.activeElement,inside=panel.contains(at)||at===document.body,key=at&&at.dataset?at.dataset.mp:null,top=(panel.querySelector('.mp-rows')||{}).scrollTop||0;
 const waited=!!panel.querySelector('.mp-track[aria-disabled=true]');
 const lost=view!=='slider'&&view!=='models'&&view!=='chatgpt'&&!provider(view),find=panel.querySelector('.mp-find');
 const many=view!=='slider'&&view!=='models'&&(view==='chatgpt'?plan():keyed().filter(m=>m.provider===view)).length>=SEARCH_FROM;
 if(!lost&&refill&&(!!find===many||find&&find.value)){refill().scrollTop=top;place()}
 else{draw(lost?'models':view==='slider'&&now().kind==='none'&&usable().length?'models':view);const rows=panel.querySelector('.mp-rows');if(rows)rows.scrollTop=top}
 if(!inside||panel.contains(document.activeElement)&&!waited)return;
 if(waited&&view==='slider')return focusFirst();
 const again=key&&[...panel.querySelectorAll('[data-mp]')].find(n=>n.dataset.mp===key&&!n.disabled&&n.tabIndex>=0);
 if(again)again.focus({preventScroll:true});else focusFirst();
}
function update(next){
 const text=JSON.stringify(next);if(text===heard)return;heard=text;
 snap=Object.assign({stops:[],default:null,providers:[],models:[]},next,{chatgpt:next.chatgpt||{}});
 if(drag||pressed&&isOpen()){stale=true;return}
 settle();
}
function set(v){
 undoDrag();mine=v&&(v.stop||v.model)?{stop:v.stop||undefined,model:v.model,effort:v.effort}:null;
 if(pressed&&isOpen()){stale=true;paint();return}
 settle();
}
function mount(host,options){
 opts=options||{};button=el('button','mp-button');button.type='button';button.id='modelButton';button.setAttribute('aria-haspopup','dialog');button.setAttribute('aria-expanded','false');
 button.append(el('span','mp-name'),el('span','mp-level'));sign=studioWave.sign(button);button.onclick=()=>isOpen()?close(true):open();
 host.append(button);paint();return button;
}
// While an answer is written the five bars in the button move in the rhythm of the chosen step.
function thinking(yes){if(button){button.classList.toggle('thinking',yes);sign.think(yes)}}
window.studioModel={mount,update,current,set,open,close,nameOf,thinking};
})();
