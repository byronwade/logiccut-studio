'use strict';
// Typed Studio operations shared by short, offline commands and the model.
// Nothing here evaluates a prompt as code, a DOM selector or a file path.
const studioActions=(()=>{
 const copy=structuredClone,clamp=(n,min,max)=>Math.max(min,Math.min(max,n));
 const text=(s,n=140)=>typeof s==='string'?Array.from(s.replace(/[\u0000-\u0008\u000b-\u001f]/g,'')).slice(0,n).join('').trim():'';
 const norm=s=>text(s,240).toLowerCase().replace(/[“”"‘’'.,?!]/g,'').replace(/[\s_-]+/g,' ').trim();
 const colorNames={
  black:'#000000',white:'#ffffff',ivory:'#fff4db',charcoal:'#28282b',grey:'#96969a',gray:'#96969a',silver:'#babdc1',
  red:'#eb4545',orange:'#fa8739',tan:'#f4b675',beige:'#eed7b0',amber:'#ffac40',peach:'#ffb18c',gold:'#ffcf58',yellow:'#ffe345',
  lime:'#b2e953',green:'#32bd70',mint:'#83ecc3',teal:'#09978c',cyan:'#38e4f1',turquoise:'#42c1c0',blue:'#3478f6',navy:'#15254d',
  indigo:'#535bce',purple:'#985add',violet:'#a080ff',pink:'#fa8fc2',magenta:'#e939b0',brown:'#924d2e'
 };
 const color=value=>{
  const x=norm(value);
  if(/^#[a-f0-9]{6}$/.test(x))return x;
  if(/^#[a-f0-9]{3}$/.test(x))return '#'+[...x.slice(1)].map(v=>v+v).join('');
  return Object.hasOwn(colorNames,x)?colorNames[x]:null;
 };
 const rgb=v=>[1,3,5].map(i=>parseInt((color(v)||'#000000').slice(i,i+2),16));
 function contrast(fill){
  const q=rgb(fill).map(k=>k/255).map(v=>v<=.04045?v/12.92:((v+.055)/1.055)**2.4);
  return q[0]*.2126+q[1]*.7152+q[2]*.0722>.18?'#111113':'#ffffff';
 }
 const colorWords=Object.keys(colorNames);
 const namedColor=/(?:^|\s)(#[a-f\d]{3}(?:[a-f\d]{3})?)(?:$|\s)/i;
 function extract(s){
  const k=norm(s).split(' ').find(c=>colorWords.includes(c))||String(s).match(namedColor)?.[1];return color(k);
 }
 const locked=i=>!!(i?.children?.length||state.studio.studio.status.scene_items?.[i?.id]?.locked);
 const byScene=id=>state.studio?.scenes?.find(s=>s.id===id);
 const itemAt=ref=>byScene(ref?.scene)?.items.find(i=>i.id===ref.id&&i.source.id===ref.source);
 const title=i=>text(i?.source?.settings?.title||i?.source?.settings?.text,110);
 const kind=i=>webGraphics.is(i.source)?i.source.settings.template:sourceType(i.source);
 const alias=i=>sceneDesk.meta().aliases[i.id]||i.source.name;
 const target=(s,i,role)=>({scene:s.id,id:i.id,source:i.source.id,name:alias(i),role:role||(title(i)?'text':'fill')});
 const fresh=(s,i)=>byScene(s.id)?.items.find(j=>j.id===i.id&&j.source.id===i.source.id);
 const same=(a,b)=>JSON.stringify(a)===JSON.stringify(b);
 function scene(key,ctx){
  const all=state.studio.scenes,q=norm(key);
  const match=all.find(s=>s.id===key)||(!['program','here','current','selected','canvas'].includes(q)&&all.find(s=>norm(s.name)===q));
  const g=match||(!q||['here','current','selected','this','this scene','canvas'].includes(q)?byScene(ctx.canvas.scene):
    ['program','on air','live','live stream'].includes(q)?byScene(ctx.program):director.findScene(key||''));
  if(!g)throw Error('I couldn’t find that scene. Choose one in Scenes and try again.');
  return g;
 }
 function find(s,key,ctx,preferVisible=false){
  const original=text(key),hint=norm(original).replace(/^(?:a |an |my |the |this |layer |source |selected )+/,'');
  const focus=ctx.focus,anchor=ctx.last_layer;
  const refs=[ctx.last_result,focus,anchor].filter(ref=>ref?.scene===s.id);
  const obvious=s.items.find(i=>i.id===original||i.source.id===original);
  if(obvious)return obvious;
  if(['','this','it','its','that','that one','selection','selected','layer','last','here','this one','last layer'].includes(hint)){
   const ref=hint.startsWith('last')?ctx.last_result||anchor:refs[0];
   if(ref&&ref.scene===s.id){
    const i=freshRef(ref);if(i)return i;
    throw Error('That layer changed. Select it again before editing it.');
   }
   const visible=s.items.filter(i=>i.transform.visible&&kind(i)!=='audio');
   if(visible.length===1)return visible[0];
   throw choices(visible.length?visible:s.items,'Which layer should I change?');
  }
  const wanted=extract(hint),clean=hint.split(' ').filter(v=>!color(v)).join(' ').replace(/^(?:the |a |an )/,'');
  const scored=[];
  for(const i of s.items){
   const k=kind(i),st=i.source.settings||{},name=norm(alias(i)),id=norm(i.source.name),t=norm(title(i));
   const fields=[name,id,t].filter(Boolean),who=clean.replace(/\s+(?:label|name|text|title|layer|shape|box|source)$/,'').trim();
   let score=0;
   if([name,id,t].includes(hint))score=100;
   else if(who&&fields.includes(who))score=95;
   else if(clean.length>2&&fields.some(f=>f.includes(clean)))score=61;
   else if(t.length>2&&hint.includes(t))score=87;
   else if(!clean&&wanted&&webGraphics.is(i.source))score=25;
   else if(clean===k||clean===norm(st.shape)&&k==='shape')score=75;
   else if(/^(?:tan )?(?:shape|box|square|rectangle|block|card|banner)$/.test(clean)&&k==='shape')score=60;
   else if(/^(?:stream(?:er)? |live |audience )?chat(?: box| overlay)?$/.test(clean)&&k==='chat')score=78;
   else if(/^(?:text|type|typeface|label|name|name tag|nameplate|letters|title|words|caption)$/.test(clean)&&t&&k!=='chat')score=60;
   else if(/^(?:facecam|webcam|cam|camera)$/.test(clean)&&k==='camera')score=70;
   else if(clean==='overlay'&&webGraphics.is(i.source))score=34;
   if(!score)continue;
   if(wanted&&score!==100){
    const sample=(k==='shape'?st.accent:/text|title|label/.test(clean)?st.ink:st.base)||st.ink;
    if(!sample)continue;
    const x=rgb(sample),w=rgb(wanted),dist=Math.hypot(...x.map((v,j)=>v-w[j]));
    if(dist>132)continue;
    score+=Math.round(70-dist*.35);
   }
   if(preferVisible&&i.transform.visible)score+=10;
   if(refs[0]?.id===i.id)score+=9;
   if(refs[1]?.id===i.id)score+=3;
   scored.push({i,score});
  }
  scored.sort((a,b)=>b.score-a.score);
  if(!scored.length)throw Error('I couldn’t find “'+original+'” in '+s.name+'. Select a layer or use its name.');
  if(scored.length>1&&scored[0].score===scored[1].score)throw choices(scored.filter(v=>v.score===scored[0].score).map(v=>v.i),'Which '+(clean||'layer')+' did you mean?');
  return scored[0].i;
 }
 function freshRef(ref){return itemAt(ref);}
 function choices(items,message){
  const error=Error(items.length?message:'This scene is empty. Add a layer first.');
  if(items.length)error.candidates=items.slice(0,6).map(i=>({id:i.id,title:alias(i)+(title(i)?' · '+title(i).slice(0,18):'')}));
  return error;
 }
 function canEdit(i,op){
  if(locked(i)&&op!=='unlock')throw Error(alias(i)+' is locked. Unlock the layer first.');
  if(sceneDesk.busy()||projectDesk.loading())throw Error('Finish the current edit first.');
  if(streamer.breakActive())throw Error('Return from break before changing the show.');
 }
 function scalar(x,min,max,field){
  if(typeof x!=='number'||!Number.isFinite(x)||x<min||x>max)throw Error('Choose '+field+' between '+min+' and '+max+'.');
  return x;
 }
 function values(a,source){
  const s={...source},template=s.template;
  const assign=(key,name,fallback,val=a[name])=>{
   if(val!==undefined){s[key]=color(val)||fallback;if(!s[key])throw Error('Use a color name or six-digit hex color.');}
  };
  if(a.text!==undefined){
   if(!['shape','plain','lower','badge','meter','quote','title','end','break','countdown','score','custom','chat'].includes(template)||template==='shape'&&['Line','Freehand'].includes(s.shape))throw Error('Choose a text layer or a filled shape.');
   if(typeof a.text!=='string')throw Error('Provide the words to put on screen.');
   s.title=text(a.text,template==='plain'?1024:200);
  }
  if(typeof a.subtitle==='string')s.subtitle=text(a.subtitle,180);
  if(a.shape!==undefined){
   if(!graphicStyle.shapes.includes(a.shape)||a.shape==='Freehand')throw Error('Choose a supported shape.');
   s.shape=a.shape;
  }
  if(a.font!==undefined){
   if(!graphicStyle.fonts.includes(a.font))throw Error('Choose one of the fonts in the graphic editor.');
   s.font=a.font;
  }
  if(a.align!==undefined){
   if(!['left','center','right'].includes(a.align))throw Error('Choose left, center or right alignment.');
   s.align=a.align;
  }
  for(const [f,key,min,max] of [['size','fontSize',8,400],['radius','radius',0,400],['weight','weight',100,900],['opacity','layerOpacity',0,100],
   ['stroke','stroke',0,100],['progress','progress',0,100],['padding','padding',0,220],['shadow','shadow',0,85],['tracking','tracking',-12,64],
   ['seconds','seconds',1,86400],['home','home',0,999],['away','away',0,999],['messages','messageLimit',1,9],['background','backgroundOpacity',0,100]]){
   if(a[f]!=null)s[key]=scalar(a[f],min,max,f);
  }
  if(a.size!=null&&!['shape','plain'].includes(template))s.size=clamp(Math.round(a.size*100/(template==='chat'?23:60)),35,170);
  if(a.seconds!=null&&['countdown','timer'].includes(template))s.until=Date.now()+a.seconds*1000;
  for(const field of ['italic','uppercase','gradient'])if(typeof a[field]==='boolean')s[field]=a[field];
  assign('accent','accent');assign('strokeColor','strokeColor');assign('ink','ink');
  if(a.fill!==undefined){
   assign(template==='shape'?'accent':'base','fill');
   if(template==='plain'&&a.background===undefined)s.backgroundOpacity=100;
  }
  if(template==='shape'&&!a.ink&&a.text&&!source.title)s.ink=contrast(s.accent);
  if(template==='chat'&&['auto','twitch','youtube','kick'].includes(a.network))s.network=a.network;
  if(template==='custom'){
   if(a.markup!==undefined)s.markup=String(a.markup).slice(0,6200);
   if(a.css!==undefined)s.css=String(a.css).slice(0,6800);
  }
  return s;
 }
 function place(a,i,ctx,dims){
  const t=copy(i.transform),b=sceneDesk.box(i,t,dims);
  const [w,h]=roomTools.frame(),space=Math.max(12,Math.round(w*.04));
  const key=norm(a.at).replace('centre','center').replace(' corner','');
  const r=ctx.region&&key==='here'?ctx.region:null;
  let width=b.w,height=b.h,x=b.x,y=b.y;
  if(r){
   x=w*r.x;y=h*r.y;width=w*r.width;height=h*r.height;
  }else if(['full screen','fill','fit'].includes(key)){
   width=w;height=h;x=0;y=0;t.rot=0;
  }else{
   if(key==='pip'||key==='picture in picture'||b.w>=w*.92&&b.h>=h*.92&&/top|bottom|left|right/.test(key)){
    const q=Math.min(w*.29/b.natural[0],h*.45/b.natural[1]);width=b.natural[0]*q;height=b.natural[1]*q;
   }
   if(a.width!=null)width=scalar(a.width,1,16384,'width');
   if(a.height!=null)height=scalar(a.height,1,16384,'height');
   if(a.width!=null&&a.height==null)height=b.h*width/b.w;
   if(a.height!=null&&a.width==null)width=b.w*height/b.h;
   if(a.scale!=null){const q=scalar(a.scale,.01,16,'scale');width*=q;height*=q;}
   x+=(b.w-width)/2;y+=(b.h-height)/2;
   if(key&&key!=='here'){
    if(!/^(?:(?:top|bottom|center)(?: (?:right|left|center))?|left|right|pip|picture in picture)$/.test(key))throw Error('Choose a corner, edge, center, picture in picture or fit.');
    x=/left/.test(key)?space:/right|pip|picture/.test(key)?w-space-width:(w-width)/2;
    y=/top/.test(key)?space:/bottom|pip|picture/.test(key)?h-space-height:(h-height)/2;
   }
  }
  if(a.x!=null)x=scalar(a.x,-w,w*2,'x');
  if(a.y!=null)y=scalar(a.y,-h,h*2,'y');
  if(a.dx!=null)x+=scalar(a.dx,-w,w,'horizontal change');
  if(a.dy!=null)y+=scalar(a.dy,-h,h,'vertical change');
  if(a.rotation!=null)t.rot=scalar(a.rotation,-3600,3600,'rotation')%360;
  if(a.rotate!=null)t.rot=(t.rot+scalar(a.rotate,-3600,3600,'rotation'))%360;
  if(a.mirror==='horizontal')t.scale[0]*=-1;
  if(a.mirror==='vertical')t.scale[1]*=-1;
  if(a.crop!=null){
   if(Array.isArray(a.crop)||typeof a.crop!=='object')throw Error('Choose crop amounts in pixels.');
   for(const side of ['left','right','top','bottom'])if(a.crop[side]!=null)t.crop[side]=Math.round(scalar(a.crop[side],0,8192,side+' crop'));
   if(t.crop.left+t.crop.right>=(dims?.width||i.source.settings.width||w)||t.crop.top+t.crop.bottom>=(dims?.height||i.source.settings.height||h))throw Error('That crop would hide the picture.');
  }
  if(width!==b.w||height!==b.h||r){
   t.bounds=[clamp(width,1,16384),clamp(height,1,16384)];t.bounds_type=a.stretch===true||key==='fill'?'stretch':'scale_inner';
  }
  if(x+width<=0||x>=w||y+height<=0||y>=h)throw Error('This change would move the whole layer off the picture.');
  t.pos=[x+b.origin[0]*width,y+b.origin[1]*height];return t;
 }
 async function refresh(){
  await fullRefresh();
  await sceneDesk.reconcile();
  if(typeof crewDesk!=='undefined')crewDesk.changed(sceneDesk.scene()?.id);
  panels.refresh();
 }
 function detail(i){
  const b=sceneDesk.box(i);
  return alias(i)+' · '+Math.round(b.w)+' × '+Math.round(b.h);
 }
 function step(run,label,detail,undo=null,check=null){
  run.steps.push({label,detail,undo,check});
 }
 async function move(s,i,t){
  await api('design_move',{scene:s.id,changes:[{id:i.id,expected:i.transform,transform:t}]});
  await refresh();
 }
 function requireItem(ref){
  const item=itemAt(ref);
  if(!item)throw Error('The layer has changed. Select it again.');
  return item;
 }
 function verify(expression){
  if(!expression)throw Error('The layer changed after this edit. I left the newer changes alone.');
 }
 const signature=t=>JSON.stringify([t.pos,t.bounds,t.bounds_type,t.scale,t.rot,t.crop,t.visible,t.order],(k,v)=>typeof v==='number'?Math.round(v*1000)/1000:v);
 async function adjust(s,i,a,run,added=false){
  const dims=(await api('design_geometry',{scene:s.id})).dimensions?.[i.id]||{};
  const t=place(a,i,run.ctx,dims);
  if(signature(t)===signature(i.transform))return i;
  const prev=copy(i.transform),ref=target(s,i);
  await move(s,i,t);
  const current=requireItem(ref),next=copy(current.transform);
  if(!added)step(run,'Transform layer',detail(current),async back=>{
   const item=requireItem(ref);canEdit(item);
   verify(signature(item.transform)===signature(back?next:prev));
   await move(byScene(ref.scene),item,back?prev:next);
  });
  return current;
 }
 async function patchState(s,i,field,value,run,added=false){
  const ref=target(s,i);
  const get=item=>field==='locked'?locked(item):field==='visible'?item.transform.visible:item.transform.order;
  const old=get(i);
  if(old===value)return i;
  const write=async v=>{
   await api('tool',{tool:'obs_set_scene_item_state',arguments:{scene:s.id,source:ref.id,state:{[field]:v}}});
   await refresh();
  };
  await write(value);
  const changed=requireItem(ref),actual=get(changed);
  if(field!=='order_position'&&actual!==value)throw Error('I couldn’t confirm the layer change.');
  const label=field==='visible'?(actual?'Show layer':'Hide layer'):field==='locked'?(actual?'Lock layer':'Unlock layer'):'Reorder layer';
  if(!added)step(run,label,alias(changed),async back=>{
   const item=requireItem(ref);
   verify(get(item)===(back?actual:old));
   if(field!=='locked')canEdit(item);
   await write(back?old:actual);
  });
  return changed;
 }
 const hasGeometry=a=>['at','scale','width','height','x','y','dx','dy','rotate','rotation','mirror','crop'].some(f=>a[f]!=null);
 function setTarget(run,s,i,role){
  run.ctx.last_result=run.ref=target(s,i,role);
 }
 async function editLayer(s,i,a,run){
  canEdit(i,a.op);
  const name=alias(i),settings=i.source.settings;
  if(a.op==='select'){
   await sceneDesk.open(s.id,i.id);step(run,'Select layer',name);setTarget(run,s,i);return 'Selected “'+name+'” in '+s.name+'.';
  }
  const visible=typeof a.visible==='boolean'?a.visible:a.op==='show'?true:a.op==='hide'?false:null;
  if(['lock','unlock'].includes(a.op)){
   i=await patchState(s,i,'locked',a.op==='lock',run);setTarget(run,s,i);
   return (locked(i)?'Locked ':'Unlocked ')+name+'.';
  }
  let changed=false;
  if(['style','label','write','edit'].includes(a.op)){
   if(!webGraphics.is(i.source))throw Error('Select a Studio graphic to change its lettering or fill.');
   if(settings.dataLink?.id&&!settings.dataLink.paused&&a.text!=null)throw Error('Pause the live data link before editing this text.');
   const before=copy(settings),patch=values(a,before);
   const keys=Object.keys(patch).filter(k=>!same(before[k],patch[k]));
   const ref=target(s,i);
   if(keys.length){
    const shares=state.studio.scenes.filter(g=>g.items.some(it=>it.source.id===i.source.id));
    await webGraphics.save(i.source,s,patch);await refresh();
    i=requireItem(ref);
    const actual=copy(i.source.settings);
    if(keys.some(k=>!same(actual[k],patch[k])))throw Error('The renderer returned a different style. Check this layer.');
    const detail=keys.includes('title')?'“'+title(i)+'”':name+' · '+keys.map(k=>({ink:'text color',accent:'fill',fontSize:'type size',layerOpacity:'opacity'}[k]||k)).join(', ');
    step(run,keys.includes('title')?'Update text':'Update style',detail,async back=>{
     const item=requireItem(ref);canEdit(item);
     const p=copy(item.source.settings);
     for(const k of keys){verify(same(p[k],(back?actual:before)[k]));p[k]=(back?before:actual)[k]??null;}
     await webGraphics.save(item.source,byScene(ref.scene),p);await refresh();
    });
    changed=true;
    if(shares.length>1)run.note='This source is shared across '+shares.length+' scenes.';
   }
  }
  if(hasGeometry(a)&&kind(i)!=='audio')i=await adjust(s,i,a,run);
  if(a.order!=null||['front','back','raise','lower'].includes(a.op)){
   const position=a.order??a.op,last=s.items.length-1,prev=i.transform.order;
   const orders={front:last,back:0,raise:Math.min(last,prev+1),lower:Math.max(0,prev-1)};
   const order=Object.hasOwn(orders,position)?orders[position]:scalar(position,0,last,'layer position');
   i=await patchState(s,i,'order_position',Math.round(order),run);
  }
  if(visible!==null)i=await patchState(s,i,'visible',visible,run);
  setTarget(run,s,i,a.ink||a.text?'text':a.fill?'fill':undefined);
  const what=title(i)&&kind(i)!=='chat'?'“'+title(i)+'”':name;
  if(visible===false)return 'Hid '+what+' in '+s.name+'.';
  if(a.text)return a.align==='center'&&kind(i)==='shape'?'“'+title(i)+'” is centered inside the box.':'Set '+name+' to “'+title(i)+'” in '+s.name+'.';
  if(a.ink||a.fill)return (a.ink?'Text':'Fill')+' on '+what+' is '+(a.colorName||a.ink||a.fill)+'.';
  if(a.op==='show')return 'Showing '+what+' in '+s.name+'.';
  if(a.at)return 'Moved '+what+' to '+a.at+' in '+s.name+'.';
  if(changed)return 'Updated '+what+' in '+s.name+'.';
  return (run.steps.length?'Adjusted ':'Checked ')+what+' in '+s.name+'.';
 }
 async function create(s,a,run){
  const t=a.template||'plain';
  if(!webGraphics.presets.some(p=>p[0]===t))throw Error('Choose an available type of graphic.');
  if(sceneDesk.busy()||streamer.breakActive())throw Error('Finish the current edit or break first.');
  const initial=webGraphics.initial(t);
  if(t==='shape'&&a.text){
   Object.assign(initial,{width:Math.min(1500,Math.max(420,Math.round(Array.from(a.text).length*41+124))),height:142,fontSize:68,weight:650,radius:23,
    accent:color(a.fill)||'#f4b675',ink:color(a.ink)||'#101113',padding:22});
  }
  let settings=values(a,initial);
  if(t==='shape'&&a.width&&a.height){
   settings.width=Math.round(scalar(a.width,32,3840,'width'));settings.height=Math.round(scalar(a.height,24,2160,'height'));
  }
  const ref={},sid=s.id;
  const spawn=async()=>{
   const g=byScene(sid);
   if(!g)throw Error('The scene has changed.');
   return webGraphics.add(t,g,settings,null,false);
  };
  let i=await spawn();
  Object.assign(ref,target(s,i));
  try{
   i=requireItem(ref);
   if(hasGeometry(a)||run.ctx.region){
    i=await adjust(s,i,{...a,at:a.at||'here'},run,true);
   }
  }catch(e){
   if(itemAt(ref))await api('source_remove',{scene:sid,item_id:i.id}).then(refresh).catch(()=>{});
   throw e;
  }
  const next=copy(i.transform);settings=copy(i.source.settings);
  const description=webGraphics.presets.find(p=>p[0]===t)[1];
  step(run,'Add '+description.toLowerCase(),detail(i),async back=>{
   if(back){
    const item=requireItem(ref);canEdit(item);
    verify(signature(item.transform)===signature(next)&&same(item.source.settings,settings));
    verify(!state.studio.scenes.some(g=>g.items.some(j=>j.id!==item.id&&j.source.id===item.source.id)));
    await api('source_remove',{scene:sid,item_id:item.id});await refresh();
   }else{
    const g=byScene(sid),item=await spawn();
    const prev={...ref};Object.assign(ref,target(g,item));
    await move(g,item,next);settings=copy(requireItem(ref).source.settings);
    if(run.ref?.id===prev.id)Object.assign(run.ref,ref);
    if(run.meta?.target?.id===prev.id)Object.assign(run.meta.target,ref);
   }
  });
  setTarget(run,s,i,a.text?'text':undefined);
  if(t==='chat')return 'Added a chat box to '+s.name+'. In Channels, review a message and choose **Add to chat**.'+(a.network&&a.network!=='auto'?' It accepts '+({twitch:'Twitch',youtube:'YouTube',kick:'Kick'}[a.network]||'selected')+' messages.':'');
  if(t==='shape'&&a.text)return 'Added “'+title(i)+'” centered in a new box in '+s.name+'.';
  return 'Added '+(a.text?'“'+title(i)+'”':description)+' to '+s.name+'.';
 }
 async function grade(s,i,a,run){
  canEdit(i);
  await grading.drain();
  if(sourceType(i.source)==='audio')throw Error('Choose a visual layer for color.');
  const ref=target(s,i),before=grading.getInitial(i.source),next=a.reset?grading.getInitial():copy(before);
  for(const k of ['exposure','temperature','tint','contrast','saturation']){
   if(a[k]!=null)next[k]=scalar(a[k],k==='exposure'?-2:-1,['exposure','saturation'].includes(k)?2:1,k);
  }
  if(['neutral','warm','cool'].includes(a.look))next.look=a.look;
  const update=async values=>{
   const it=requireItem(ref);canEdit(it);
   await api('grade',{scene:byScene(ref.scene).name,source:it.source.name,...values});
   await refresh();grading.rebase(requireItem(ref).source);
  };
  await update(next);
  const actual=grading.getInitial(requireItem(ref).source);
  step(run,'Grade image',alias(i),async back=>{
   verify(same(grading.getInitial(requireItem(ref).source),back?actual:before));await update(back?before:actual);
  });
  setTarget(run,s,i);
  return 'Updated live color on '+alias(i)+'.';
 }
 async function mix(a,run){
  const q=norm(a.layer||a.name||'mic');
  const pool=liveMics();
  const exact=pool.filter(x=>x.id===a.layer||norm(x.name)===q);
  const choices=exact.length?exact:pool.filter(x=>q==='discord'?appAudio.discord(x):['mic','microphone','my mic'].includes(q)?x.kind==='audio_input':q&&norm(x.name).includes(q));
  const row=choices.length===1?choices[0]:choices.find(x=>x.id===run.ctx.id);
  if(!row)throw Error(pool.length?'Choose a microphone or app by name. Available sources include '+pool.slice(0,5).map(x=>x.name).join(', ')+'.':'Connect a microphone or application in Audio first.');
  if(appAudio.app(row)&&(a.muted===false||a.tracks?.includes(1))){appAudio.open(row);return 'Review '+row.name+' in the audio controls before sending it to Program.';}
  const patch={},old={};
  if(a.muted!==undefined&&typeof a.muted==='boolean')patch.muted=a.muted;
  if(a.db!=null)patch.gain_db=scalar(a.db,-96,26,'gain in dB');
  if(a.relative!=null)patch.gain_db=clamp(row.audio.volume_db+scalar(a.relative,-48,48,'gain change'),-96,26);
  if(a.sync!=null)patch.sync_offset_ms=Math.round(scalar(a.sync,-950,20000,'delay in milliseconds'));
  if(a.tracks!=null){
   if(!Array.isArray(a.tracks)||!a.tracks.length||a.tracks.length>6||!a.tracks.every(n=>Number.isInteger(n)&&n>0&&n<7))throw Error('Choose recording tracks 1 through 6.');
   patch.tracks=[...new Set(a.tracks)].sort();
  }
  const extract=r=>Object.fromEntries(Object.keys(patch).map(k=>[k,r.audio[k==='gain_db'?'volume_db':k]]));
  if(!Object.keys(patch).length)throw Error('Set a level, delay, track or mute state.');
  Object.assign(old,extract(row));
  const get=()=>liveMics().find(x=>x.id===row.id);
  const change=async p=>{const item=get();if(!item)throw Error('That input disconnected.');await patchMic(item,p);await fullRefresh();};
  await change(patch);
  const result=extract(get());
  if(!appAudio.app(row))step(run,'Audio mix',row.name,async back=>{
   verify(get()&&same(extract(get()),back?result:old));await change(back?old:result);
  });
  else step(run,'Audio mix',row.name);
  return row.name+' is '+(get().audio.muted?'muted':Number(get().audio.volume_db).toFixed(1)+' dB')+'.';
 }
 const actions=()=>({
  scenes:()=>sceneDesk.open(sceneDesk.scene()?.id),layers:()=>sceneDesk.open(sceneDesk.scene()?.id),
  inputs:()=>showRoom('inputs'),devices:()=>deviceDesk.choose(),multiview:()=>deviceDesk.view(true),
  cameras:()=>deviceDesk.choose(),microphones:()=>deviceDesk.mics(),droidcam:()=>droidcam(),
  edit:()=>showRoom('edit'),editing:()=>showRoom('edit'),color:()=>showRoom('color'),audio:()=>showRoom('audio'),
  live:()=>showRoom('live'),channels:()=>channelDesk.open(),twitch:()=>channelDesk.open('twitch'),youtube:()=>channelDesk.open('youtube'),kick:()=>channelDesk.open('kick'),
  discord:()=>appAudio.setup(),streaming:()=>showTab('streaming'),broadcast:()=>liveDesk.preflight(),outputs:()=>liveDesk.outputs(),
  plugins:()=>showRoom('plugins'),settings:appearanceSettings,shortcuts:()=>shortcutSettings(true),help:()=>commandDesk.shortcuts(),
  show:()=>streamSetup.open(),projects:()=>projectDesk.library(),sounds:()=>streamer.soundboard(),streamer:()=>streamer.customize(),
  audience:()=>channelDesk.open(),recordings:()=>showRoom('edit'),export:()=>showRoom('deliver'),
  sources:()=>sourcePicker(state.room==='design'?sceneDesk.scene():current()),graphics:()=>webGraphics.library(state.room==='design'?sceneDesk.scene():current()),
  collaboration:()=>crewDesk.open(),break:()=>streamer.goBreak(),resume:()=>streamer.resume(),
  ...(typeof sceneBoard!=='undefined'?{overview:()=>sceneBoard.overview(),active:()=>sceneBoard.active()}:{}),
  ...(typeof shotDesk!=='undefined'?{blender:()=>shotDesk.open()}:{}),
  ...(typeof lightsDesk!=='undefined'?{lighting:()=>lightsDesk.open()}:{}),
  ...(typeof editorDesk!=='undefined'?{movie:()=>editorDesk.library()}:{})
 });
 const names={show:'show setup',break:'break controls',resume:'return controls',active:'active sources',settings:'Settings',help:'keyboard shortcuts',
  sources:'the Add menu',sounds:'soundboard',collaboration:'collaboration controls',overview:'the scene canvas',broadcast:'broadcast review',streamer:'Live shortcuts'};
 function allowedCommands(){
  // Program output, external messages, sign-in, hotkeys, arbitrary plugins and
  // imported scripts are never run by command-palette matching.
  const safe=/^(?:Recording controls|Stream controls|Streaming destinations|Open media|Editing tools|Export video|Choose video for export|Shorts export|Mark start|Mark end|Set range|Go to time|Play selection|Loop selection|Add marker|Edit markers|Clear selection|Export selection|Export current media|Titles and overlays|Appearance & workspace|Light \/ dark theme|Cycle composition guides|Keyboard shortcuts|Customize shortcuts|Camera multiview|Test microphones|Create scene|New plugin|Live controls|Customize Live|Soundboard|Add voice character|Show break screen and mute|Return from break|Mark a highlight|Set up a show|Channels & chat|Hide featured message|New workflow|Open project|Save version|Versions|Run order|Order of scenes|Invite a collaborator|Phone camera|Connect microphone|Add to scene)$/i;
  return commandDesk.catalog().filter(c=>!['Source','Scene','Plugin'].includes(c.group)&&safe.test(c.label));
 }
 async function open(a,run){
  const key=norm(a.name||a.room),list=actions();
  let caption=names[key]||key;
  if(Object.hasOwn(list,key))await list[key]();
  else{
   const match=allowedCommands().find(c=>norm(c.label)===key);
   if(!match)throw Error('I couldn’t open that tool. Use Ctrl+K to browse commands.');
   caption=match.label;await match.run();
  }
  step(run,'Open tool',caption);
  return 'Opened '+caption+'.';
 }
 function preferences(a,run){
  const allowed={theme:['dark','obsidian','light'],accent:['amber','cobalt','emerald','steel'],density:['compact','comfortable','spacious'],
   guides:['off','thirds','safe','both'],sendMode:['modified','enter']};
  const keys=Object.keys(allowed).filter(k=>Object.hasOwn(a,k));
  if(!keys.length&&Object.keys(a).some(k=>/^chat(Mode|Size|Anchor|Text|Surface)$/.test(k)))
   return 'The chat now has one place, beside the work. Drag its left edge to change its width, or choose Full screen.';
  if(!keys.length)throw Error('Choose a workspace or conversation setting.');
  if(keys.includes('theme')){keys.push('themeAuto');allowed.themeAuto=[false];a={...a,themeAuto:false};}
  const read=()=>Object.fromEntries(keys.map(k=>[k,state.settings.appearance[k]]));
  const apply=patch=>{
   for(const [k,v] of Object.entries(patch)){
    if(v===undefined)delete state.settings.appearance[k];else state.settings.appearance[k]=v;
   }
   applyLayout();updateGuides();saveSettings();
  };
  for(const key of keys)if(!allowed[key].includes(a[key]))throw Error('Unknown '+key+' setting.');
  const before=read();apply(Object.fromEntries(keys.map(k=>[k,a[k]])));const after=read();
  step(run,'Workspace preferences',Object.values(after).filter(v=>typeof v==='string').join(' · '),back=>{
   verify(same(read(),back?after:before));apply(back?before:after);
  });
  return 'Updated '+keys.filter(k=>k!=='themeAuto').map(k=>k.replace(/([A-Z])/g,' $1').toLowerCase()).join(', ')+'.';
 }
 async function sceneAction(s,a,run){
  const name=text(a.name,96);
  if(['create','duplicate'].includes(a.op)){
   if(!name)throw Error('Name the new scene.');
   if(state.studio.scenes.some(g=>norm(g.name)===norm(name)))throw Error('There is already a scene named '+name+'.');
   if(a.op==='duplicate')await api('design_duplicate',{scene:s.id,name});else await tool('obs_create_scene',{name});
   await refresh();
   const newScene=state.studio.scenes.find(g=>g.name===name);
   if(!newScene)throw Error('I couldn’t verify the new scene.');
   run.ctx.canvas.scene=newScene.id;
   run.ctx.focus=null;run.ctx.last_layer=null;run.ctx.last_result=null;
   step(run,'Create scene',name);
   if(state.room==='design')await sceneDesk.open(newScene.id);
   return 'Created “'+name+'”.';
  }
  const child=scene(a.name||a.to,run.ctx);
  if(a.op==='nest'){
   if(s.id===child.id)throw Error('A scene can’t contain itself.');
   await sceneDesk.insert({type:'scene',id:child.id},null,s);await refresh();
   const i=byScene(s.id).items.find(i=>i.source.id===child.id||i.source.name===child.name);
   if(i)setTarget(run,s,i);
   step(run,'Nest scene',child.name);
   return 'Added '+child.name+' as a layer in '+s.name+'.';
  }
  if(a.op==='edit'){
   await sceneDesk.open(child.id);run.ctx.canvas.scene=child.id;run.ctx.focus=run.ctx.last_result=run.ctx.last_layer=null;
   step(run,'Edit scene',child.name);
   return 'Editing '+child.name+'. Program is '+current().name+'.';
  }
  if(!['cue','cut','fade'].includes(a.op))throw Error('Choose edit, cue, cut or fade.');
  if(a.op==='cue'&&!state.studio.studio.transitions.studio_mode)await toggleStudio();
  await director.go(child.name,{action:a.op==='cue'?'cue':'switch',expected:run.ctx.program,transition:a.op==='fade'?'fade':'cut'});
  if(a.op!=='cue'&&current()?.id!==child.id)throw Error('Program didn’t switch.');
  run.ctx.program=current().id;
  step(run,a.op==='cue'?'Cue scene':'Switch Program',child.name);
  return a.op==='cue'?'Cued '+child.name+'. Program is '+current().name+'.':child.name+' is on Program.';
 }
 async function applyEffect(s,a,run){
  const amount=scalar(a.amount??48,0,100,'strength')/100;
  const types={
   green:['Green screen','chroma_key_filter_v2',{key_color_type:'green',similarity:Math.round(120+550*amount),smoothness:80,spill:100}],
   blue:['Blue screen','chroma_key_filter_v2',{key_color_type:'blue',similarity:Math.round(120+550*amount),smoothness:80,spill:100}],
   denoise:['Noise suppression','noise_suppress_filter_v2',{method:'rnnoise',suppress_level:-Math.round(8+42*amount)}],
   compressor:['Voice compressor','compressor_filter',{ratio:2+amount*6,threshold:-10-18*amount,attack_time:8,release_time:120,output_gain:0}],
   limiter:['Peak limiter','limiter_filter',{threshold:-1-5*amount,release_time:60}],
   gate:['Quiet room','expander_filter',{ratio:2+amount*4,threshold:-55+amount*32,attack_time:10,release_time:120}],
   sharpen:['Sharpen','sharpness_filter_v2',{sharpness:.35*amount}]
  };
  if(!Object.hasOwn(types,a.kind))throw Error('Choose a supported audio or video effect.');
  const [label,kindId,settings]=types[a.kind],name='Studio · '+label;
  const audio=['compressor','gate','denoise','limiter'].includes(a.kind);
  const mics=s.items.filter(i=>kind(i)==='audio');
  const i=audio&&['mic','microphone',''].includes(norm(a.layer))&&mics.length===1?mics[0]:find(s,a.layer,run.ctx);
  canEdit(i);
  if(audio&&kind(i)!=='audio')throw Error('Choose a microphone or audio source for '+label+'.');
  if(!audio&&kind(i)==='audio')throw Error('Choose a picture source.');
  const ref=target(s,i);
  const get=()=>{
   const item=requireItem(ref),found=item.source.filters.find(f=>f.name===name);
   if(!found)return null;
   return {enabled:state.studio.studio.status.filter_enabled?.[ref.source+':'+name]!==false,settings:copy(found.settings)};
  };
  const before=get();
  if(!before&&a.enabled===false)return label+' is already off.';
  const set=async value=>{
   const item=requireItem(ref);canEdit(item);
   await api('tool',{tool:'obs_manage_filter',arguments:{scene:s.id,source:item.source.id,
    action:value?(get()?'update':'add'):'remove',name,kind:kindId,...(value||{})}});
   await refresh();
  };
  await set({enabled:a.enabled!==false,settings});
  const actual=get();if(!actual||actual.enabled!==(a.enabled!==false))throw Error('I couldn’t verify the new filter.');
  step(run,label,alias(i),async back=>{verify(same(get(),back?actual:before));await set(back?before:actual);});
  setTarget(run,s,i);
  return label+' is '+(actual.enabled?'on':'off')+' for '+alias(i)+'.';
 }
 async function device(s,a,run){
  const mic=a.kind==='microphone';
  if(!mic&&a.kind!=='camera'||!['switch','add'].includes(a.op))throw Error('Choose a camera or microphone.');
  const name=norm(a.name),list=mic?deviceDesk.microphones():deviceDesk.cameras();
  const matches=list.filter(d=>name&&norm(d.name)===name);
  if(matches.length!==1){if(mic)deviceDesk.mics(s);else deviceDesk.choose(s);return 'Choose a connected '+a.kind+' to finish.';}
  if(streamer.breakActive())throw Error('Resume your show to switch inputs.');
  const review=state.streaming||state.studio.recording?.active;
  await deviceDesk.route(matches[0],a.kind,a.op,s);
  step(run,review?'Review input':'Choose input',matches[0].name);
  if(review)return 'Review the change to '+matches[0].name+' while an output is active.';
  await refresh();
  const item=byScene(s.id).items.find(i=>i.source.settings?.[mic?'device_id':'video_device_id']===matches[0].device_id);
  if(!item)throw Error('I couldn’t verify that device. Check Inputs.');
  setTarget(run,s,item);
  return 'Using '+matches[0].name+' in '+s.name+'.';
 }
 async function process(a,run){
  if(!['crispvoice','silence-trim','speaker-switch'].includes(a.preset))throw Error('Choose CrispVoice, silence trim or speaker switching.');
  const cfg=jobConfig();
  if(a.preset==='speaker-switch'?!cfg.mapping?.length:!cfg.file)throw Error('Choose a clip, or the camera and mic files, first.');
  const p=await api('proposal',{preset:a.preset,config:cfg});showRoom('edit');renderProposal(p);
  step(run,'Prepare edit',editTypes[p.preset]||p.preset);
  return 'The edit is ready to review. Your original recording stays intact.';
 }
 async function dispatch(a,run){
  if(!a||typeof a!=='object'||Array.isArray(a))throw Error('Choose a Studio action.');
  const {ctx}=run;
  const s=scene(a.scene,ctx);
  switch(a.tool){
   case 'open':return open(a,run);
   case 'appearance':return preferences(a,run);
   case 'graphic':return create(s,a,run);
   case 'layer':{
    const i=find(s,a.layer,ctx,a.op==='hide');
    return editLayer(s,i,a,run);
   }
   case 'scene':return sceneAction(s,a,run);
   case 'reuse':{
    const g=scene(a.from,ctx),i=find(g,a.layer,ctx);
    if(kind(i)==='scene')return sceneAction(s,{op:'nest',name:i.source.name},run);
    if(s.items.some(it=>it.source.id===i.source.id))throw Error('That source is already in '+s.name+'.');
    await sceneDesk.insert({type:'source',id:i.source.id},null,s);
    await refresh();const next=byScene(s.id).items.find(it=>it.source.id===i.source.id);
    if(!next)throw Error('I couldn’t verify the linked layer.');
    setTarget(run,s,next);step(run,'Link source',alias(i));return 'Linked '+alias(i)+' in '+s.name+'.';
   }
   case 'input':return device(s,a,run);
   case 'effect':return applyEffect(s,a,run);
   case 'process':return process(a,run);
   case 'audio':return mix(a,run);
   case 'grade':return grade(s,find(s,a.layer,ctx),a,run);
   case 'clip':{
    const reply=await timeline.action(a);step(run,'Clip',reply);return reply;
   }
   case 'studio':{
    const commands={record:'start recording',stop:'stop recording',save:'save version',replay:'save replay',preview:'enable studio mode',program:'disable studio mode'};
    const command=Object.hasOwn(commands,a.op)&&commands[a.op];
    if(!command)throw Error('Choose a supported studio operation.');
    if(a.op==='save'){await projectDesk.checkpoint();step(run,'Save project',projectDesk.title());return 'Saved a project version.';}
    if(a.op==='replay'){const result=await director.prompt(command);step(run,'Replay',result.reply);return result.reply;}
    const active=!!state.studio.recording?.active;
    if(['record','stop'].includes(a.op)){
     if(active===(a.op==='record'))return active?'Already recording.':'No recording is running.';
     await toggleRecord();await refresh();
     if(!!state.studio.recording?.active===active)throw Error('Check recording controls before continuing.');
    }else if(!!state.studio.studio.transitions.studio_mode!==(a.op==='preview'))await toggleStudio();
    step(run,'Recording and preview',command);
    return ({record:'Recording started.',stop:'Recording stopped.',preview:'Preview is on.',program:'Preview is off.'})[a.op];
   }
   default:
    if(typeof layerMotion!=='undefined'&&a.tool==='motion')return layerMotion.action(a,s,run);
    if(typeof shotDesk!=='undefined'&&a.tool==='shot')return shotDesk.action(a,s,run);
    if(typeof lightsDesk!=='undefined'&&a.tool==='light')return lightsDesk.action(a,s,run);
    if(typeof editorDesk!=='undefined'&&a.tool==='movie')return editorDesk.action(a,s,run);
    throw Error('That action is unavailable in this version of Studio.');
  }
 }
 return {dispatch,actions,allowedCommands,refresh,alias,title,kind,locked,scene,itemAt,find,target,text,norm,contrast,extract,color,colors:colorNames};
})();
