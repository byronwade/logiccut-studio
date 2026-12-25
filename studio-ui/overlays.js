'use strict';
// Only finite numbers, booleans and plain text can replace data slots. Data
// is never interpreted as HTML, CSS, a URL, a plugin or a Studio command.
const feedDesk=(()=>{
 const schema='logiccut/overlay/v1',key='logiccut.overlay.library.v1',sources=new Map();
 let pending=false,received=0,templates=[],revision=0,rerender=null;
 const scalar=value=>value!=null&&['string','boolean','number'].includes(typeof value);
 const display=(v,format)=>{
  if(!scalar(v))return '';
  if(format==='integer'&&Number.isFinite(Number(v)))return Math.round(Number(v)).toLocaleString();
  if(format==='compact'&&Number.isFinite(Number(v)))return Number(v).toLocaleString(undefined,{notation:'compact',maximumFractionDigits:1});
  if(format==='upper')return String(v).toUpperCase().slice(0,300);
  if(format==='percent'&&Number.isFinite(Number(v)))return Math.round(Number(v)*100)+'%';
  return String(v).slice(0,300);
 };
 function flatten(value,prefix='',out=Object.create(null),depth=0){
  if(value&&typeof value==='object'&&depth<8){
   for(const [key,v] of Object.entries(value)){
    if(Object.keys(out).length>=128)break;
    if(key==='__proto__'||key==='constructor'||key==='prototype')continue;
    flatten(v,prefix?prefix+'.'+key:key,out,depth+1);
   }
  }else if(scalar(value)&&prefix)out[prefix]=value;
  return out;
 }
 function publish(id,name,value){
  if(!id||!name||!value)return;
  const source=sources.get(id)||{id,name,revision:0};
  const fields=flatten(value);if(JSON.stringify(source.fields)===JSON.stringify(fields))return;
  Object.assign(source,{fields,revision:source.revision+1,received:Date.now()});
  sources.set(id,source);revision++;schedule();
 }
 function updateStudio(){
  if(!state.studio)return;
  const rec=state.studio.recording||{};
  const elapsed=rec.active?Math.max(0,Date.now()-Date.parse(rec.started_utc)):rec.duration_ms||0;
  publish('studio','Studio',{
   scene:current()?.name||'',resolution:liveDesk.format(),status:state.streaming?'Live':rec.active?'Recording':'Standby',
   recordingTime:new Date(Number.isFinite(elapsed)?elapsed:0).toISOString().slice(11,19),
   clock:new Date().toLocaleTimeString(),framerate:Math.round(state.preview?.fps||0),layers:current()?.items.length||0,
   scenes:state.studio.scenes.length,channels:state.streaming?(state.destinations||[]).filter(d=>d.enabled).length:0
  });
 }
 function resolve(s){
  const link=s.dataLink;
  if(!link?.id||!Array.isArray(link.fields))return s;
  const source=sources.get(link.id);
  if(!source?.fields||link.paused)return s;
  const out={...s};
  for(const entry of link.fields.slice(0,8)){
   const {slot,field,format,prefix,suffix}=entry;
   if(!['title','subtitle','home','away','progress'].includes(slot)||!Object.hasOwn(source.fields,field))continue;
   const raw=source.fields[field];
   if(slot==='home'||slot==='away'||slot==='progress'){
    if(Number.isFinite(Number(raw)))out[slot]=Math.max(0,Math.min(slot==='progress'?100:99999,Number(raw)));
   }else out[slot]=((prefix||'')+display(raw,format)+(suffix||'')).slice(0,250);
  }
  return out;
 }
 function schedule(){
  if(received||!state.studio||panels.mode)return;
  received=setTimeout(()=>{received=0;webGraphics.synchronize();},48);
 }
 async function samples(){
  if(panels.mode||!native||pending)return;
  const live=[...sources.values()].filter(v=>v.local);
  if(!live.length)return;
  pending=true;
  try{
   const revisions=Object.fromEntries(live.filter(v=>v.revision!=null).map(v=>[v.id,v.revision]));
   const updates=await native('studio_data_channel',{action:'samples',revisions});
   let changed=false;
   for(const v of Object.values(updates)){
    const entry=sources.get(v.id);if(!entry)continue;
    const fields=flatten(v.value);
    if(Object.keys(fields).join()!==Object.keys(entry.fields||{}).join())changed=true;
    Object.assign(entry,{error:v.error,fields,revision:v.revision});
    if(v.revision)entry.received=Date.now();
    revision++;
   }
   if(Object.keys(updates).length){schedule();rerender?.(changed);}
  }finally{pending=false;}
 }
 async function add(action){
  if(!native)throw Error('Live data is available in the desktop app.');
  const next=await native('studio_data_channel',{action});if(!next)return null;
  if(action==='listen')next.name+=' '+([...sources.values()].filter(v=>v.address).length+1);
  const feed={...next,local:true,fields:{}};sources.set(feed.id,feed);
  await samples();pluginsPage.sync();return feed;
 }
 async function remove(id){
  if(!sources.get(id)?.local)return;
  await native('studio_data_channel',{action:'close',channel:id});sources.delete(id);
  revision++;schedule();pluginsPage.sync();
 }
 function credentials(feed,parent){
  const ticket=node('details','control-group writer');
  ticket.append(node('summary','','Local writer connection'));
  const field=(title,value,hidden)=>{
   const input=node('input');input.readOnly=true;input.value=value;input.type=hidden?'password':'text';
   input.setAttribute('aria-label',title);
   const row=node('div','control-row');row.append(input,roomTools.action('Copy','Copy '+title,'copy',async()=>{
    try{await navigator.clipboard.writeText(value);toast(title+' copied');}
    catch{input.type='text';input.select();document.execCommand('copy');}
   }));return row;
  };
  ticket.append(node('p','muted','Send a JSON object here with HTTP POST, using the private key as a Bearer token. Only this computer can write to this overlay.'),
   field('Local address',feed.address,false),field('Writer key',feed.ticket,true),node('p','muted','Disconnect to revoke this key. Keys expire when Studio closes.'));
  parent.append(ticket);
 }
 function slots(s){
  if(s.template==='score')return [['title','Home team'],['home','Home score'],['subtitle','Away team'],['away','Away score']];
  if(s.template==='meter')return [['title','Title'],['subtitle','Caption'],['progress','Progress']];
  if(s.template==='badge'||s.template==='plain')return [['title','Text']];
  return [['title','Title'],['subtitle','Subtitle']];
 }
 function binding(parent,get,change){
  updateStudio();
  const {field,action,select}=roomTools;
  const wrap=node('details','control-group overlay-data');wrap.append(node('summary','','Live data'));
  const rows=node('div','binding-rows');wrap.append(rows);parent.append(wrap);
  const update=changeTo=>{
   const link={...(get().dataLink||{}),...changeTo};
   change({dataLink:link},'dataLink');
  };
  function draw(){
   rows.replaceChildren();
   const s=get(),mapping=s.dataLink||{},id=mapping.id||'',src=sources.get(id),fields=src?.fields||{};
   const choose=id=>{
    let list=mapping.fields||[];
    if(!id)list=[];
    if(id&&list.length===0){
     const first=Object.keys(sources.get(id)?.fields||{})[0];
     if(first)list=[{slot:'title',field:first,format:'text'}];
    }
    update({id,fields:list,paused:false});draw();
   };
   const available=[['','Manual'],...[...sources.values()].map(f=>[f.id,f.name])];
   if(id&&!src)available.push([id,'Reconnect source']);
   rows.append(field('Data source',select('Data source',available,id,choose)));
   const buttons=node('div','control-row');
   buttons.append(action('Watch file','Watch a text, CSV or JSON file','M3 6h8l2 2h8v11H3z',async()=>{
    const info=await add('choose');if(info)choose(info.id);
   }),action('Connect plugin','Open a local plugin receiver','M4 14h5l3-9 2 14 2-6h4',async()=>choose((await add('listen')).id)));
   rows.append(buttons);
   if(!id){
    rows.append(node('p','muted','Use a local file, the studio clock, channel statistics, or your own data plugin. Manual values act as fallbacks.'));return;
   }
   if(!src){rows.append(node('p','muted','Choose a data source to reconnect this graphic.'));return;}
   if(src.address)credentials(src,rows);
   if(src.local){
    const note=node('p','muted');note.dataset.feedHealth=src.id;rows.append(note);health();
    rows.append(action('Disconnect','Disconnect live data','M3 3l18 18M15 4l-4 4m8 0-4 4M5 13l6 6',async()=>{
     await remove(id);choose('');
    }));
   }
   if(!Object.keys(fields).length){rows.append(node('p','muted','Waiting for the first values to map to this layer.'));return;}
   rows.append(field('Pause live data',roomTools.flag(!!mapping.paused,v=>update({paused:v})), 'Show the manual values instead.'));
   for(const [key,name] of slots(s)){
    const saved=mapping.fields?.find(e=>e.slot===key)||{};
    const set=patch=>{
     const next=(get().dataLink?.fields||[]).filter(e=>e.slot!==key);
     const row={...saved,...patch,slot:key};
     Object.assign(saved,patch);if(row.field)next.push(row);
     update({fields:next});
    };
    const options=[['','Manual'],...Object.keys(fields).map(k=>[k,k])];
    if(saved.field&&!Object.hasOwn(fields,saved.field))options.push([saved.field,saved.field+' · Missing']);
    rows.append(field(name,select('Bind '+name,options,saved.field||'',field=>{set({field});draw();})));
    if(!saved.field)continue;
    const preview=node('output','feed-value');preview.dataset.feedValue=key;rows.append(preview);
    if(key==='title'||key==='subtitle'){
     const tools=node('details','value-format');tools.append(node('summary','','Format '+name.toLowerCase()));
     tools.append(field('Display',select(name+' display',[['text','As provided'],['integer','Whole number'],['compact','Short number'],['upper','Uppercase'],['percent','Percentage']],saved.format||'text',format=>set({format}))));
     for(const [attr,title]of [['prefix','Before'],['suffix','After']]){
      const t=node('input');t.value=saved[attr]||'';t.maxLength=50;t.oninput=()=>set({[attr]:t.value});
      tools.append(field(title,t));
     }
     rows.append(tools);
    }
   }
   health();
  }
  function health(){
   const src=sources.get(get().dataLink?.id),note=rows.querySelector('[data-feed-health]');
   if(note&&src)note.textContent=src.error||(!src.received?'Waiting for data':('Last update · '+new Date(src.received).toLocaleTimeString()));
   const result=resolve(get());
   for(const row of rows.querySelectorAll('[data-feed-value]'))row.textContent=result[row.dataset.feedValue]??'';
  }
  wrap.addEventListener('toggle',()=>{if(wrap.open)draw();});
  const refresh=(changed=false)=>{if(wrap.isConnected&&wrap.open){if(changed)draw();else health();}};
  rerender=refresh;return refresh;
 }
 function validate(data){
  if(!data||data.schema!==schema||!data.name?.trim||data.name.length>80||!data.name.trim())throw Error('Choose a LogicCut overlay plugin.');
  const s=data.graphic;
  if(!s||!webGraphics.presets.some(([id])=>id===s.template))throw Error('Choose a supported graphic type.');
  const out=webGraphics.initial(s.template);
  for(const [k,v] of Object.entries(out)){
   if(typeof v!==typeof s[k]||k==='until')continue;
   if(typeof v==='number'&&!Number.isFinite(s[k])||typeof v==='string'&&s[k].length>(k==='css'||k==='markup'?7000:1024))throw Error('Check the values in this graphic.');
   if(scalar(s[k]))out[k]=s[k];
  }
  if(Array.isArray(s.strokePoints))out.strokePoints=s.strokePoints.filter(p=>Array.isArray(p)&&p.length===2&&p.every(Number.isFinite)).slice(0,900);
  const fields=(Array.isArray(s.dataLink?.fields)?s.dataLink.fields:[]).slice(0,6).map(item=>{
   if(!slots(out).some(([k])=>k===item.slot))throw Error('Choose a supported field.');
   return Object.fromEntries(['slot','field','format','prefix','suffix'].map(k=>[k,String(item[k]||'').slice(0,120)]));
  });
  if(fields.length)out.dataLink={id:'',fields,paused:false};
  webGraphics.raster(out);
  return {schema,name:data.name.trim(),graphic:out};
 }
 function store(next){
  if(next.length>120)throw Error('Export older overlays first. Studio keeps 120 of them.');
  localStorage.setItem(key,JSON.stringify(next));templates=next;pluginsPage.changed();
 }
 function save(s,defaultName='New overlay',importing=false){
  const f=node('form','simple-form'),name=node('input'),p=node('div','graphic-review'),img=node('img'),button=node('button','commit',importing?'Install overlay':'Save overlay');
  const safe=validate({schema,name:defaultName,graphic:s});
  name.required=true;name.maxLength=80;name.value=safe.name;
  img.src=webGraphics.raster(safe.graphic);img.alt='Graphic preview';p.append(img);
  f.append(p,roomTools.field('Name',name),node('p','muted','The template keeps the text, styles and field names. File locations and connection keys stay private. Reconnect a data source for each new instance.'),button);
  f.onsubmit=guarded(e=>{
   e.preventDefault();if(!name.value.trim())return;
   const next=validate({...safe,name:name.value.trim()});
   if(templates.some(x=>x.name===next.name))return toast('Use a different name for this version.');
   store([...templates,next]);closeModal();toast('Saved to Plugins');
  });
  modal(importing?'Review overlay':'Save overlay',f,{width:460});name.focus();name.select();
 }
 function exportFile(p){
  const link=node('a');link.download=p.name.replace(/[^\p{Letter}\p{Number}-]+/gu,'-')+'.logiccut-overlay.json';
  link.href=URL.createObjectURL(new Blob([JSON.stringify(validate(p),null,2)],{type:'application/json'}));
  document.body.append(link);link.click();link.remove();setTimeout(()=>URL.revokeObjectURL(link.href),3000);
 }
 async function apply(p,scene,at=null){
  const g=validate(p).graphic;
  if(g.template==='countdown'||g.template==='timer')g.until=Date.now()+g.seconds*1000;
  if(!scene)return;
  if(!['design','live','inputs'].includes(state.room))await sceneDesk.open(scene.id);
  await webGraphics.add(g.template,scene,g,at);
 }
 function previewTemplate(data){
  const img=node('img','plugin-preview');img.alt=data.name;img.src=webGraphics.raster(data.graphic);
  const w=node('div','simple-form'),p=node('div','graphic-review');p.append(img);w.append(p);
  const picker=roomTools.select('Scene',state.studio.scenes.map(s=>[s.id,s.name]),current()?.id,()=>{});
  w.append(roomTools.field('Add to',picker));
  if(state.streaming||state.studio.recording?.active)w.append(node('p','shared-note','Changes to Program appear in the active output.'));
  const b=roomTools.action('Add to scene','Add overlay to scene','add',async()=>{
   const s=state.studio.scenes.find(g=>g.id===picker.value);
   closeModal();await apply(data,s);
  },'commit');w.append(b);modal(data.name,w);
 }
 // What the Plugins page shows of the saved graphics.
 const saved=()=>templates.map(p=>({id:'overlay '+p.name,name:p.name,line:p.graphic.dataLink?.fields?.length?'Overlay with live data':'Overlay',
  verb:'Insert',run:()=>previewTemplate(p),menu:()=>[{text:'Export',run:()=>exportFile(p)},null,{text:'Remove',danger:true,run:()=>forget(p)}]}));
 // Graphics that are already in a scene stay there.
 function forget(p){
  const at=templates.indexOf(p);store(templates.filter(x=>x!==p));
  studioSidebar.undo('Removed '+p.name,()=>{const next=[...templates];next.splice(Math.min(at,next.length),0,{...p,name:pluginsPage.freeName(p.name,templates)});store(next);},{stays:true});
 }
 async function design(){
  const target=sceneDesk.scene()||current();
  if(!target)return roomTools.createScene();
  await sceneDesk.open(target.id);webGraphics.library(target);
 }
 const connected=()=>[...sources.values()].filter(s=>s.local).map(s=>s.name);
 function settings(){
  const wrap=node('div','simple-form'),list=node('div','control-group'),buttons=node('div','control-row');
  const draw=()=>{
   list.replaceChildren();
   for(const src of sources.values()){
    const row=node('div','plugin-line'),info=node('div');
    info.append(node('b','',src.name),node('small','muted',Object.keys(src.fields||{}).length+' fields'+(src.error?' · '+src.error:'')));
    row.append(info);
    if(src.local)row.append(button('Disconnect','Disconnect '+src.name,async()=>{await remove(src.id);draw();}));
    list.append(row);if(src.address)credentials(src,list);
   }
  };
  buttons.append(roomTools.action('Watch file','Choose data file','add',async()=>{await add('choose');draw();}),roomTools.action('Connect plugin','Start plugin receiver','add',async()=>{await add('listen');draw();}));
  wrap.append(node('p','muted','Select a graphic in Scenes, then open Live data to map values. Use UTF-8 text, a CSV with headers, or JSON up to 64 KB. CSV uses the latest row.'),list,buttons);
  updateStudio();draw();modal('Live data sources',wrap,{width:460});
 }
 function install(){
  if(panels.mode)return;
  try{templates=JSON.parse(localStorage.getItem(key)||'[]').slice(0,120).map(validate);}catch{templates=[];}
  setInterval(()=>{if(!state.studio||state.closed)return;updateStudio();rerender?.();},1000);
  setInterval(()=>{if(!state.closed)guarded(samples)();},300);
 }
 return {install,saved,design,connected,settings,save,schema,apply,validate,publish,add,remove,samples,resolve,binding,revision:()=>revision,templates:()=>templates,
  importFile(data){const p=validate(data);save(p.graphic,p.name,true);},
  commands(add){add('Manage live data','Plugins',settings,'data|plugin|csv|feed|score');for(const p of templates)add('Insert '+p.name,'Plugins',()=>previewTemplate(p),'overlay|graphic');}};
})();
