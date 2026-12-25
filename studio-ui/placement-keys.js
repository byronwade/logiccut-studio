'use strict';
// The same strip represents world placement of an actor or the local transform
// of an object. A user action stamps only this layer and this shot.
const placementLane=(()=>{
 const P=placementScore;
 const clamp=(x,a,b)=>Math.max(a,Math.min(b,x));
 const diamond='M12 3 21 12 12 21 3 12zM7 12h10M12 7v10';
 const curves={smooth:'Ease in & out',linear:'Linear',hold:'Hold'};
 const valid=(r,v)=>r&&v?.[r.list]?.[r.index];
 function attach({h,rail,heads,hint,refresh,snap,visible}){
  const {action}=roomTools;
  let previous=0,dots=new Map(),name='',line=null,job=null,locked=false,showOthers=true;
  const current=()=>h.target?.();
  const selected=()=>valid(current(),h.full());
  const isProp=()=>current()?.list==='objects'&&!!selected();
  const frameCount=()=>h.full().fps*h.full().seconds;
  const layers=()=>h.full().actors||[];
  const label=o=>o?.name||o?.text||o?.shape||'Object';
  const status=()=>current()?.list==='objects'?'object':'character';
  const prefix=()=>current()?.list+':'+current()?.index;
  const chooseButton=action('','Add transform key · K',diamond,()=>setAt(h.getFrame()),'placement-add');
  const prev=action('','Previous transform key','M13 6 7 12l6 6M3 5v14M20 6l-6 6 6 6',()=>go(-1),'placement-prev');
  const next=action('','Next transform key','m11 6 6 6-6 6M21 5v14M4 6l6 6-6 6',()=>go(1),'placement-next');
  const easing=action('Ease','Transform interpolation','M3 17h3c6 0 5-10 11-10h4',e=>options(e),'placement-shape');
  const motion=action('Movement','Create transform animation','M3 12h5l3-8 3 16 3-8h4',e=>preset(e),'placement-preset');
  const cast=action('','Toggle other performances','M3 5h18v5H3zM3 14h8v5H3zM15 14h6v5h-6z',()=>{
   showOthers=!showOthers;cast.setAttribute('aria-pressed',String(showOthers));refresh();
  },'placement-cast');
  const strip=node('div','placement-tools');
  strip.append(prev,chooseButton,next,easing,motion,cast);
  strip.hidden=true;
  function at(f){
   const rows=selected()?.poses;
   return rows?.find(p=>p.frame===f);
  }
  function go(dir){
   const keys=selected()?.poses||[],f=h.getFrame();
   const tick=dir<0?keys.findLast(k=>k.frame<f):keys.find(k=>k.frame>f);
   if(tick){h.seek(tick.frame);h.fields();}
  }
  function write(poses,frame,caption){
   const point=current(),item=selected();
   if(!point||!item||!visible())return;
   P.validate(item,frameCount(),poses);
   h.pause();h.seek(frame);
   h.mutateFull(v=>{
    const target=valid(point,v);
    if(poses.length)target.poses=poses;
    else delete target.poses;
   },'',true);
   if(caption)hint(caption);
  }
  function run(action){
   try{
    const {op,frame,to}=action,now=selected();
    if(!now)return;
    const poses=P.change(now,frameCount(),action);
    write(poses,to??frame,op==='remove'?'Removed transform at frame '+frame:null);
   }catch(err){hint(err.message||String(err),true);}
  }
  function setAt(frame){run({op:'set',frame});}
  function options(e,frame=h.getFrame()){
   const o=selected();
   if(!o)return;
   const row=at(frame);
   const items=[];
   if(row){
    for(const [curve,title] of Object.entries(curves)){
     const checked=(row.curve||'smooth')===curve;
     items.push([title,checked?'M4 12l5 5L20 5':diamond,()=>run({op:'set',frame,value:{curve}})]);
    }
    const to=(o.poses||[]).find(t=>t.frame>frame)?.frame||frameCount()+1;
    if(to>frame+1)items.push(['Duplicate key','copy',()=>run({op:'copy',frame,to:Math.min(frame+Math.floor(h.full().fps/2),to-1)})]);
    items.push(['Remove key','remove',()=>run({op:'remove',frame}),'danger']);
   }else items.push(['Add key',diamond,()=>setAt(frame)]);
   items.push(['Animate placement…','ai',()=>focusInput('Move right 0.5 m, then rise 0.2 m')]);
   sceneDesk.pop(e,label(o)+' · frame '+frame,items);
  }
  function stamp(){
   const t=current(),v=h.full();
   if(!t&&!v.actors?.length)return '';
   return JSON.stringify([t,selected()?.poses,label(selected()),(v.actors||[]).map(a=>[a.name,a.color,a.sequence?.map(c=>[c.action,c.start,c.end])])]);
  }
  function clock(f){
   if(!line||!selected()||!visible())return;
   const row=at(f),q=selected()?.poses;
   chooseButton.setAttribute('aria-pressed',String(!!row));
   const title=(row?'Update':'Add')+' transform key · K';chooseButton.title=title;chooseButton.setAttribute('aria-label',title);
   prev.disabled=!q?.length||f<=q[0].frame;next.disabled=!q?.length||f>=q.at(-1).frame;
   easing.disabled=!row;easing.hidden=!q?.length;
   prev.hidden=next.hidden=!q?.length;
   if(row){const text={smooth:'Ease',hold:'Hold',linear:'Linear'}[row.curve||'smooth'];
    const child=easing.querySelector('.action-label');if(child&&child.textContent!==text)child.textContent=text;}
   if(f!==previous){
    dots.get(previous)?.classList.remove('current');dots.get(f)?.classList.add('current');previous=f;
   }
  }
  function prepare(){
   const active=visible(),available=!!(active&&selected());
   strip.hidden=!available;
   motion.hidden=!isProp();cast.hidden=layers().length<=1;
   cast.setAttribute('aria-pressed',String(showOthers));
  }
  function keyGrab(e,key,b){
   if(e.button!==0)return;
   e.stopPropagation();e.preventDefault();h.pause();h.seek(key.frame);h.fields();
   b.focus({preventScroll:true});
   const start=e.clientX,original=selected(),size=frameCount(),width=rail.getBoundingClientRect().width;
   let to=key.frame;
   b.setPointerCapture(e.pointerId);
   b.onpointermove=ev=>{
    if(ev.pointerId!==e.pointerId||!width)return;
    const dx=ev.clientX-start;
    const f=clamp(key.frame+Math.round(dx/width*size),1,size);
    to=f;
    if(snap()&&!ev.metaKey&&!ev.ctrlKey&&Math.abs(dx)>4){
     const marks=(original.sequence||[]).flatMap(c=>[c.start,c.end]);
     for(const n of [1,size,...marks])if(Math.abs(f-n)*width/size<5){to=n;break;}
    }
    const conflict=to!==key.frame&&!!at(to);
    b.classList.toggle('invalid',conflict);
    b.style.setProperty('--key-position',(to-.5)/size*100+'%');
    b.title=conflict?'Frame in use':'Frame '+to;
   };
   const end=ev=>{
    b.onpointermove=b.onpointerup=b.onpointercancel=b.onlostpointercapture=null;
    if(b.hasPointerCapture(e.pointerId))b.releasePointerCapture(e.pointerId);
    b.style.setProperty('--key-position',(key.frame-.5)/size*100+'%');
    b.classList.remove('invalid');
    if(ev.type==='pointerup'&&to!==key.frame&&selected()===original)run({op:ev.altKey?'copy':'move',frame:key.frame,to});
   };
   b.onpointerup=b.onpointercancel=b.onlostpointercapture=end;
  }
  function build(total){
   dots.clear();previous=0;line=null;prepare();
   if(!visible())return;
   const item=selected(),target=current();
   if(item){
    name=label(item);
    const header=node('button','placement-label',isProp()?name:'Transform');
    header.type='button';header.title='Transform · '+name;header.onclick=()=>h.openPlacement?.();
    heads.append(header);
    line=node('div','motion-lane transform-lane');line.dataset.track='placement';
    line.oncontextmenu=e=>{
     e.stopPropagation();e.preventDefault();
     const rect=rail.getBoundingClientRect();
     const f=clamp(1+Math.floor((e.clientX-rect.left)*total/rect.width),1,total);
     h.seek(f);h.fields();options(e,f);
    };
    line.ondblclick=e=>{if(e.target===line)setAt(h.getFrame());};
    rail.append(line);
    const rows=item.poses||[];
    if(!rows.length){
     const label=node('button','placement-empty','Add a transform key');
     label.type='button';label.onpointerdown=e=>e.stopPropagation();label.onclick=()=>setAt(h.getFrame());
     line.append(label);
    }
    for(const [i,row] of rows.entries()){
     const end=rows[i+1];
     if(end){
      const link=node('i','placement-span '+(row.curve||'smooth'));
      link.style.left=(row.frame-.5)/total*100+'%';link.style.width=(end.frame-row.frame)/total*100+'%';
      line.append(link);
     }
     const dot=node('button','motion-dot placement-dot');dot.type='button';dot.dataset.transform=row.frame;
     dot.style.setProperty('--key-position',(row.frame-.5)/total*100+'%');
     dot.title=name+' · frame '+row.frame+' · '+curves[row.curve||'smooth'];
     dot.setAttribute('aria-label',dot.title);
     dot.oncontextmenu=e=>{e.preventDefault();e.stopPropagation();h.seek(row.frame);h.fields();options(e,row.frame);};
     dot.onclick=e=>{if(!e.detail){h.seek(row.frame);h.fields();}};
     dot.ondblclick=e=>{e.stopPropagation();options(e,row.frame);};
     dot.onpointerdown=e=>keyGrab(e,row,dot);
     dot.onkeydown=e=>{
      if(['Delete','Backspace'].includes(e.key)){e.preventDefault();e.stopPropagation();run({op:'remove',frame:row.frame});}
      else if((e.key==='ArrowRight'||e.key==='ArrowLeft')&&e.altKey){
       e.stopPropagation();e.preventDefault();const to=clamp(row.frame+(e.key==='ArrowLeft'?-1:1)*(e.shiftKey?10:1),1,total);
       run({op:'move',frame:row.frame,to});dots.get(to)?.focus({preventScroll:true});
      }
     };
     line.append(dot);dots.set(row.frame,dot);
    }
   }
   const v=h.full();
   if(!showOthers||!layers().length)return;
   const limit=h.pane.clientHeight>790?4:2;
   let shown=0;
   for(const [index,a] of layers().entries()){
    if(target?.list==='actors'&&target.index===index||shown>=limit)continue;
    shown++;
    const select=node('button','placement-label cast-label',a.name);select.type='button';
    select.title='Direct '+a.name;select.setAttribute('aria-label',select.title);
    select.style.setProperty('--cast-tone',a.color);
    select.onclick=()=>h.selectActor(index);heads.append(select);
    const lane=node('div','motion-lane cast-lane');lane.dataset.track='cast';lane.style.setProperty('--cast-tone',a.color);
    const parts=a.sequence?.length?a.sequence:[{action:a.motion||'idle',start:1,end:total}];
    for(const action of parts){
     const el=node('button','cast-segment',motionScore.names[action.action]||action.action);el.type='button';
     el.style.left=(action.start-1)/total*100+'%';el.style.width=(action.end+1-action.start)/total*100+'%';
     el.title=a.name+' · '+(motionScore.names[action.action]||action.action);
     el.onpointerdown=e=>e.stopPropagation();
     el.onclick=()=>{h.selectActor(index);h.seek(action.start);};
     lane.append(el);
    }
    lane.oncontextmenu=e=>{e.preventDefault();e.stopPropagation();h.selectActor(index);};rail.append(lane);
   }
  }

  function focusInput(q){
   const el=h.pane.querySelector('.motion-direction');
   if(!el)return;
   el.value=q;el.focus();el.select();
  }
  function preset(e){
   const object=selected();if(!object)return;
   const picks=[['Full turn','Spin once'],['Float','Float up 30 cm'],['Bounce','Bounce twice, then spin once'],['Scale pulse','Pulse twice'],['Slide & tilt','Slide right 0.5 m, then tilt 15 degrees']];
   sceneDesk.pop(e,label(object)+' · movement',[
    ...picks.map(([title,words])=>[title,diamond,()=>propose(words).catch(err=>hint(err.message||String(err),true))]),
    (object.poses?.length>1)&&['Reverse keys','left',()=>propose('Reverse it').catch(err=>hint(err.message||String(err),true))],
    ['Write a direction…','ai',()=>focusInput('Rise half a meter, then spin once')],
    object.poses?.length&&['Clear transforms','remove',()=>write([],h.getFrame(),'Removed placement keys. Undo restores them.'),'danger']
   ].filter(Boolean));
  }
  const accepts=raw=>isProp()&&/^(?:(?:please |animate (?:it |this )?(?:to )?)*)(?:move|spin|turn|rotate|raise|slide|rise|roll|tilt|bounce|pulse|jump|fall|grow|shrink|float|lift|scale|drift|reverse)\b/i.test(raw)&&
    !/\b(?:scene|live|camera|mic|chat|stream|clip|track|title|music|audio)\b/i.test(raw);
  async function propose(phrase,online=false,signal={}){
   if(locked)throw Error('Finish the current movement first.');
   const item=selected(),target=prefix(),draft=h.full(),f=h.getFrame();
   if(!item||!visible())throw Error('Select an object in the shot first.');
   locked=true;
   const original=JSON.stringify(draft),token={};job=token;
   try{
    h.pause();
    let poses=null;
    if(!online){
     try{poses=P.direct(item,phrase,draft.fps,draft.seconds,f);}
     catch(e){
      if(!state.subscription?.connected&&!modelDesk.receiver().id||!/Plan with AI|Choose a movement/i.test(e.message))throw e;
     }
    }
    if(!poses){
     hint('Planning a movement…');
     // Only the selected numeric transforms travel with the instruction.
     const metadata={kind:status(),fps:draft.fps,seconds:draft.seconds,frame:f,
      rest:P.key({...item,poses:[]},1),poses:item.poses||[],spin:item.spin||[0,0,0]};
     const result=await askAssistant({prompt:phrase.trim(),context:{protocol:'studio-actions/v1',workspace:'model-motion',placement:metadata},...modelDesk.fields()});
     const op=result.actions?.[0];
     if(!op||result.actions.length!==1||op.tool!=='shot'||op.op!=='draft'||!op.poses?.length)throw Error(result.reply||'Try a shorter direction.');
     poses=op.poses;
    }
    P.validate(item,frameCount(),poses);
    const changed=structuredClone(draft),t=current();
    if(!t||target!==prefix())throw Error('The selection changed. Select the model again.');
    changed[t.list][t.index].poses=poses;
    if(native)await native('studio_shot',{action:'validate',args:{recipe:changed}});
    if(signal.cancelled||job!==token||target!==prefix()||!visible()||original!==JSON.stringify(h.full()))throw Error('The take changed. Your edits are intact.');
    const message=String(poses.length)+' transform keys · '+label(item);
    write(poses,/\b(?:here|playhead)\b/i.test(phrase)?f:1,message);
    h.toggle();
    return message;
   }finally{if(job===token)job=null;locked=false;}
  }
  function keys(e){
   if(!visible()||!selected()||e.defaultPrevented||e.repeat||e.ctrlKey||e.altKey||e.metaKey||e.shiftKey||e.key.toLowerCase()!=='k')return;
   if(e.target.closest('input,textarea,select,video,[contenteditable=true],#aiPanel,.motion-options,.photo-scan'))return;
   if(!$('modalBackdrop').hidden||!$('contextPop').hidden||!$('askMenu').hidden)return;
   e.stopPropagation();e.preventDefault();setAt(h.getFrame());
  }
  h.pane.addEventListener('keydown',keys,true);
  function dispose(){job=null;h.pane.removeEventListener('keydown',keys,true);dots.clear();}
  return {build,prepare,selected,isProp,strip,stamp,clock,dispose,preset,accepts,propose,setAt};
 }
 return {attach};
})();
