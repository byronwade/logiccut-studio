'use strict';
// Controls that act on a particular scene or source. Capture references live in
// closures, so changing the selection never retargets a queued edit.
const roomTools=(()=>{
 const glyph={
  props:'M3 7h18m-18 10h18M8 4v6m8 4v6',add:'M12 5v14M5 12h14',
  layers:'M3 8l9-5 9 5-9 5-9-5M3 12l9 5 9-5M3 16l9 5 9-5',
  eye:'M2 12Q12 -2 22 12Q12 26 2 12M9 12a3 3 0 1 0 6 0 3 3 0 1 0-6 0',
  lock:'M5 10h14v11H5zM8 10V7a4 4 0 0 1 8 0v3',
  remove:'M4 6h16M9 6V3h6v3M6 6l1 15h10l1-15M10 10v7m4-7v7',
  ai:'M3 4h18v13H9l-6 4zM7 9h10m-10 4h5',
  cut:'M3 4h7v16H3zM14 4h7v16h-7z',solo:'M4 4h16v16H4zM9 9h6v6H9z',
  fit:'M8 4H4v4m12-4h4v4M4 16v4h4m12-4v4h-4M8 9h8v6H8z',
  corner:'M3 5h18v14H3zM11 11h7v5h-7z',front:'M4 7l4-4 4 4M8 3v15m4-7h8v9h-8',
  back:'M4 17l4 4 4-4M8 21V6m5-2h7v9h-7',
  undo:'M4 5v6h6M4 11a8 8 0 1 1 2 7',redo:'M20 5v6h-6m6 0a8 8 0 1 0-2 7',
  more:'M4 12h.5m7.25 0h.5M19.5 12h.5',copy:'M9 9h11v12H9zM5 15H3V3h11v2',
  color:'M12 2a10 10 0 1 0 0 20h2c3 0 3-3 1-4-3-3 0-4 3-4 3 0 4-2 4-4 0-4-4-8-10-8zM7 10h1m3-4h1m4 3h1M6 15h1',
  phone:'M6 3h12v18H6zM11 17h2',mic:'M9 6a3 3 0 1 1 6 0v6a3 3 0 1 1-6 0zM5 11a7 7 0 0 0 14 0M12 18v3',
  scene:'M3 5h18v14H3zM10 9v6l5-3z',ok:'M4 12l5 5L20 6',
  guides:'M3 8h18M3 16h18M8 3v18M16 3v18',
  camera:'M3 6h12v12H3zM15 10l6-3v10l-6-3',
  grid:'M3 4h7v6H3zM14 4h7v6h-7zM3 14h7v6H3zM14 14h7v6h-7z',
  pause:'M8 5v14m8-14v14',mark:'M6 3h12v18l-6-4-6 4z'
 };
 const icon=k=>deskGlyph(glyph[k]||k);
 const nameOf=s=>sourceType(s)==='graphic'?'Graphic':sourceType(s)==='scene'?'Scene':({camera_dshow:'Camera',droid_cam:'Phone camera',display_capture:'Screen',window_capture:'Window',audio_input:'Microphone',audio_output:'Desktop audio',application_audio:'App sound',media:'Video or sound',image:'Picture',browser:'Web page',color:'Background color'})[s.kind]||String(s.kind||'Source').replace(/_/g,' ').replace(/^./,c=>c.toUpperCase());
 const entries=new Map(),keyFor=(s,scene)=>scene.id+'/'+s.id;
 const sourceContext=s=>({kind:sourceType(s),id:s.id,name:s.name});
 function action(text,label,key,fn,klass=''){
  const b=button('',label,fn);b.className=klass;b.title=label;
  if(text)b.append(node('span','action-label',text));
  if(key)b.prepend(icon(key));return b;
 }
 function ask(context,draft=''){
  if(panels.mode&&panels.mode!=='chat'){panels.post('assistant',{context,draft});return;}
  const {kind,name,id,region}=context;
  selectContext(kind,name,id,region);toggleAI(true);
  const input=$('chatPrompt');
  if(draft){input.value+=(input.value?'\n':'')+draft;input.oninput();}
  setChatIdeas(false);input.focus();
  panels.syncChat(true);
 }
 function select(label,choices,value,onchange){
  const control=node('select');control.setAttribute('aria-label',label);
  for(const [key,name] of choices){
   const option=node('option','',name);option.value=key;control.append(option);
  }
  control.value=String(value??'');control.onchange=guarded(()=>onchange(control.value,control));return control;
 }
 function field(label,input,note){
  const row=node('label','setting-line');
  const title=node('span','',label);if(note)title.append(node('small','muted',note));
  if(!input.hasAttribute('aria-label'))input.setAttribute('aria-label',label);
  row.append(title,input);return row;
 }
 function section(title){
  const box=node('div','control-group');box.append(node('h3','',title));return box;
 }
 function box(title,open=false){
  const group=node('details','control-group');
  group.open=open;group.append(node('summary','',title));return group;
 }
 function flag(value,fn){
  const input=node('input','setting-toggle');input.type='checkbox';input.checked=!!value;
  input.onchange=guarded(()=>fn(input.checked));return input;
 }
 function number(value,low,high,fn,step=1){
  const input=node('input');input.type='number';input.min=low;input.max=high;
  input.value=value;input.required=true;input.step=step;
  // A number that nobody typed is never used: 60 instead of -60 would be as loud as it gets. The last one comes back. Only
  // one between two steps is rounded.
  let last=input.value;input.addEventListener('focus',()=>{if(input.validity.valid)last=input.value;});
  input.onchange=guarded(()=>{
   if(!input.validity.valid){
    const v=input.valueAsNumber,far=input.validity.rangeOverflow||input.validity.rangeUnderflow,lo=Number(input.min),by=Number(input.step)||1;
    if(far)toast('Use a number from '+[input.min,input.max].map(n=>String(Number(Number(n).toFixed(2))).replace('-','\u2212')).join(' to ')+'.');
    input.value=far||!Number.isFinite(v)?last:Number(Math.min(Number(input.max),lo+Math.round((v-lo)/by)*by).toFixed(6));
    if(input.value===last)return;
   }
   last=input.value;return fn(input.valueAsNumber);
  });
  input.onkeydown=e=>{if(e.key==='Enter'){e.preventDefault();input.blur();}};
  input.follow=v=>{v=String(v);if(input.value===v||document.activeElement===input&&input.value!==last)return;input.value=last=v;};
  return input;
 }
 function session(source,scene){
  const key=keyFor(source,scene);
  let edit=entries.get(key);
  // A change that failed in another window, or before this one was reopened,
  // is still this editor's to retry or discard.
  function resume(){
   if(edit.busy||edit.pending||Object.keys(edit.failed).length)return;
   const kept=unsavedEdits.claim(key);
   if(!kept)return;
   Object.assign(edit,{failed:{...kept.values},base:{...kept.base},sent:{...kept.sent},error:kept.error,owner:kept.owner});
   Object.assign(edit.current,kept.values);
  }
  if(edit&&!edit.busy&&!edit.pending)edit.current={...source.settings,...edit.failed};
  if(edit){resume();return edit;}
  edit={current:{...source.settings},undo:[],redo:[],busy:false,pending:null,failed:{},base:{},sent:{},error:''};
  entries.set(key,edit);
  const live=()=>unsavedEdits.source(source.id)?.settings||source.settings;
  const track=()=>{
   const values={...edit.failed,...edit.sending,...edit.pending};
   if(!Object.keys(values).length)return unsavedEdits.drop(key);
   unsavedEdits.put({key,kind:'settings',scene:scene.id,source:source.id,name:source.name,owner:edit.owner,
    base:{...edit.base},sent:{...edit.sent},values,error:edit.error,draft:!Object.keys(edit.failed).length});
  };
  const notify=(text,bad=false)=>{
   const view=edit.view;if(!view)return;
   view.message.textContent=text;view.message.classList.toggle('bad',bad);view.message.classList.toggle('source-error',bad);
   view.undo.disabled=!edit.undo.length&&!edit.typed;view.redo.disabled=!edit.redo.length;view.unsaved.update();
  };
  // typed: a web address or a file that is not complete yet. It waits here, also while another layer is chosen.
  edit.report=fallback=>Object.keys(edit.failed).length?notify('Not saved. '+edit.error,true):edit.typed?notify(edit.typed.why,true):notify(fallback);
  unsavedEdits.watch(key,{visible:()=>!!edit.view,sync:(how,e)=>{
   if(how==='failed'){edit.error=e.error;edit.report();return;}
   if(how==='refreshed'){if(edit.busy||edit.pending||Object.keys(edit.failed).length)return;}
   else{
    edit.failed={};edit.sent={};edit.error='';
    for(const k of Object.keys(edit.base))if(!(k in {...edit.sending,...edit.pending}))delete edit.base[k];
    if(how==='discarded'){edit.undo=[];edit.redo=[];}
   }
   Object.assign(source.settings,live());
   edit.current={...live(),...edit.sending,...edit.pending};
   notify(how==='saved'?'Saved':'Change discarded');edit.view?.draw();
  }});
  const write=async()=>{
   if(edit.busy||!edit.pending)return;
   edit.busy=true;
   const delta=edit.sending=edit.pending;edit.pending=null;
   notify('Saving…');
   try{
    // Undo or a new value after a failure must not replace a later change either.
    if(Object.keys(delta).some(k=>k in edit.failed||k in edit.sent))await api('retry_edit',{kind:'settings',scene:scene.id,source:source.id,base:edit.base,sent:edit.sent,values:delta},edit.owner);
    else await api('tool',{tool:'obs_update_source_settings',arguments:{scene:scene.id,source:source.id,settings_patch:delta,refresh_browser:false}},edit.owner);
    edit.sending=null;
    for(const [k,value] of Object.entries(delta)){
     delete edit.failed[k];delete edit.sent[k];
     if(edit.pending&&k in edit.pending)edit.base[k]=value;else delete edit.base[k];
    }
    if(!Object.keys(edit.failed).length)edit.error='';
    for(const group of state.studio.scenes){
     for(const i of group.items)if(i.source.id===source.id)Object.assign(i.source.settings,delta);
    }
    Object.assign(source.settings,delta);
    if(state.selected?.id===source.id)Object.assign(state.selected.settings,delta);
    track();edit.report('Saved');panels.refresh();
   }catch(err){
    edit.sending=null;edit.error=String(err.message||err);Object.assign(edit.sent,delta);
    for(const [k,value] of Object.entries(delta))if(!(edit.pending&&k in edit.pending))edit.failed[k]=value;
    track();edit.report('Saving…');
   }finally{edit.busy=false;if(edit.pending)write();}
  };
  const queue=(patch,delay)=>{
   if(!edit.busy&&!edit.pending&&!Object.keys(edit.failed).length)edit.owner=projectDesk.windowTicket();
   Object.assign(edit.current,patch);
   for(const k of Object.keys(patch))if(!(k in edit.base))edit.base[k]=live()[k];
   edit.pending={...edit.pending,...patch};track();
   notify('Saving…');clearTimeout(edit.timer);edit.timer=setTimeout(write,delay);
  };
  edit.commit=(patch,delay=0)=>{
   const before={};
   for(const [key,value] of Object.entries(patch))if(edit.current[key]!==value)
    before[key]=edit.current[key]??({res_type:0,frame_interval:-1,hw_decode:false,deactivate_when_not_showing:false,
     audio_output_mode:0,allow_hw_accel:true,activated:false,capture_cursor:true,color:0xff000000,width:1920,height:1080})[key]
     ??(typeof value==='boolean'?false:typeof value==='number'?0:'');
   if(!Object.keys(before).length)return;
   const last=edit.undo.at(-1);
   if(delay&&last&&Date.now()-last.at<720&&Object.keys(last.after).join()===Object.keys(patch).join()){
    last.after=patch;last.at=Date.now();
   }else edit.undo.push({before,after:patch,at:Date.now()});
   if(edit.undo.length>48)edit.undo.shift();edit.redo=[];queue(patch,delay);
  };
  edit.go=redo=>{
   // What was typed and never used goes first. Nothing that is saved changes for it.
   if(!redo&&edit.typed){edit.typed=null;edit.view?.draw();return edit.report(edit.busy||edit.pending?'Saving…':'Changes save automatically');}
   const step=(redo?edit.redo:edit.undo).pop();if(!step)return;
   (redo?edit.undo:edit.redo).push(step);step.at=0;edit.typed=null;
   queue(redo?step.after:step.before,0);edit.view?.draw();
  };
  edit.flush=()=>{clearTimeout(edit.timer);return write();};edit.notify=notify;resume();
  return edit;
 }
 let micSwitch=null;
 function micPaint(){
  const m=micSwitch?.input.isConnected&&appAudio.sources().find(x=>x.id===micSwitch.id);
  if(m&&micSwitch.input.checked!==m.audio.muted)micSwitch.input.checked=m.audio.muted;
 }
 function properties(s,scene=current()){
  if(appAudio.app(s)&&!panels.mode)return appAudio.open(s,scene);
  if(webGraphics.is(s))return webGraphics.edit(s,scene);
  if(s&&sourceType(s)==='scene')return sceneDesk.open(s.id);
  if(!s||!scene||state.scale){toast('Select a source in a scene first.');return;}
  const item=scene.items.find(i=>i.source.id===s.id);
  if(!item)return;
  s={...s,...(state.studio.scenes.find(g=>g.id===scene.id)?.items.find(i=>i.id===item.id)||item).source,item};
  const edit=session(s,scene),wrap=node('div','source-settings');
  const meta=node('div','setting-meta');
  const description=node('div');description.append(node('strong','',nameOf(s)),node('small','muted',scene.name));
  const askButton=action('Ask','Ask about '+s.name,'ai',()=>ask(sourceContext(s)),'quiet');
  meta.append(sourceGlyph(s),description,askButton);
  const form=node('div','control-sections'),footer=node('div','control-footer'),message=node('span','muted');
  message.setAttribute('role','status');
  const undo=action('','Undo source change','undo',()=>edit.go(false));
  const redo=action('','Redo source change','redo',()=>edit.go(true));
  const unsaved=unsavedEdits.actions(()=>keyFor(s,scene));
  footer.append(message,unsaved,undo,redo);wrap.append(meta,form,footer);
  function draw(){
   const open=Array.from(form.querySelectorAll('details[open]'),d=>d.querySelector('summary').textContent);
   form.replaceChildren();
   const data=edit.current,commit=edit.commit;
   if(state.studio.scenes.filter(g=>g.items.some(i=>i.source.id===s.id)).length>1){
    form.append(node('p','shared-note','Changes to this source affect every scene that uses it.'));
   }
   if(deviceDesk.isHeld(state.studio.scenes.flatMap(g=>g.items).find(i=>i.source.id===s.id)?.source)){
    form.append(deviceDesk.connectNote(s,draw));
   }
   if(s.kind==='camera_dshow'||s.kind==='camera'){
    deviceDesk.cameraSettings(s,edit,form);
   }else if(['droidcam','droid_cam'].includes(s.kind)){
    const phone=section('Connection');
    phone.append(action('DroidCam setup','Open DroidCam setup','phone',()=>deviceDesk.phone(s)),
     field('Hardware acceleration',flag(data.allow_hw_accel!==false,v=>commit({allow_hw_accel:v}))),
     field('Sync audio and video',flag(data.sync_av,v=>commit({sync_av:v}))));
    form.append(phone);
   }else if(sourceType(s)==='audio'){
    const device=section('Audio');
    const m=liveMics().find(i=>i.id===s.id);
    if(m){
     const mute=flag(m.muted,v=>patchMic(m,{muted:v}));micSwitch={id:s.id,input:mute};
     device.append(field('Mute',mute),
      field('Gain · dB',number(m.audio.volume_db,-60,20,v=>patchMic(m,{gain_db:v}),.5)),
      field('Sync offset · ms',number(m.audio.sync_offset_ms,-950,20000,v=>patchMic(m,{sync_offset_ms:v}))));
    }
    if(s.kind==='audio_input')device.append(action('Test microphones','Switch or test microphones','mic',()=>deviceDesk.mics(scene)));
    form.append(device);
   }else{
    const general=section('Content');
    if(s.kind==='color'){
     const tint=node('input'),hex=node('input'),pair=node('div','color-pair');
     const color=data.color??0xff000000;
     tint.type='color';tint.value=layerHex(color);tint.setAttribute('aria-label','Layer color');
     hex.value=tint.value.toUpperCase();hex.pattern='#[a-fA-F0-9]{6}';hex.required=true;
     hex.maxLength=7;hex.setAttribute('aria-label','Layer hex color');
     tint.oninput=()=>{hex.value=tint.value.toUpperCase();commit({color:layerColor(tint.value,edit.current.color>>>24)},55);};
     hex.oninput=()=>{if(hex.validity.valid){tint.value=hex.value;commit({color:layerColor(hex.value,edit.current.color>>>24)},120);}};
     hex.onblur=()=>{hex.value=tint.value.toUpperCase();};
     pair.append(tint,hex);general.append(pair);
     general.append(field('Opacity · %',number(Math.round((color>>>24)/2.55),0,100,v=>commit({color:layerColor(tint.value,Math.round(v*2.55))}))));
    }
    const property=({text:'text',browser:'url',media:'local_file',image:'file'})[s.kind];
    if(property){
     const label=({text:'Text on screen',url:'Web address',file:'Image file',local_file:'Media file'})[property];
     const row=node('div','inspector-entry');
     const file=['file','local_file'].includes(property);
     const input=node(property==='text'?'textarea':'input');
     input.setAttribute('aria-label',label);
     input.value=data[property]||'';if(file)input.title=input.value;
     if(property==='text'){
      input.rows=3;input.oninput=()=>commit({text:input.value},120);
     }else{
      input.spellcheck=false;if(property==='url')input.type='url';
      if(edit.typed){input.value=edit.typed.value;input.setCustomValidity(edit.typed.why);}
      input.oninput=()=>input.setCustomValidity('');
      input.onchange=()=>{
       const value=input.value.trim().replace(/^"(.+)"$/,'$1');let valid=!!value;
       if(property==='url'){
        try{const url=new URL(value);valid=['http:','https:'].includes(url.protocol)&&!url.username&&!url.password;}catch{valid=false;}
       }
       if(valid){edit.typed=null;commit({[property]:value});}
       else{const why=file?'Choose a file.':'Enter an HTTP or HTTPS link without login details.';input.setCustomValidity(why);edit.typed={value:input.value,why};}
       edit.report(edit.pending?'Saving…':'Changes save automatically');
      };
      input.onkeydown=e=>{if(e.key==='Enter'){input.blur();if(edit.typed)input.focus();}};
     }
     row.append(input);
     if(file&&native)row.append(action('','Change source file',mediaFolder,async()=>{
      const same=projectDesk.stay(),path=await native('studio_choose_media',{videoOnly:false,imageOnly:property==='file'});
      same();
      if(path){input.value=path;input.title=path;input.setCustomValidity('');input.onchange();input.scrollLeft=input.scrollWidth;}
     }));
     general.append(node('span','muted',label),row);
     if(s.kind==='browser')general.append(action('Reload page','Reload browser source','undo',()=>tool('obs_update_source_settings',{scene:scene.id,source:s.id,settings_patch:{},refresh_browser:true})));
    }
    if(['browser','color'].includes(s.kind)||data.width>0){
     for(const [k,label,v] of [['width','Width',1920],['height','Height',1080]])
      general.append(field(label,number(data[k]||v,1,8192,n=>commit({[k]:n}))));
    }
    for(const [k,label,types]of [
     ['looping','Loop playback',['media']],['restart_on_activate','Restart when shown',['media']],
     ['close_when_inactive','Close when hidden',['media']],['capture_cursor','Show pointer',['display_capture']],
     ['cursor','Show pointer',['window_capture']],['shutdown','Stop when hidden',['browser']],
     ['restart_when_active','Refresh when shown',['browser']]
    ])if(types.includes(s.kind)||typeof data[k]==='boolean'){
     general.append(field(label,flag(data[k]??['restart_on_activate','cursor','capture_cursor'].includes(k),v=>commit({[k]:v}))));
    }
    if(data.fps>0)general.append(field('Frames per second',number(data.fps,1,240,v=>commit({fps:v}))));
    if(general.children.length>1)form.append(general);
   }
   if(sourceType(s)!=='audio')form.append(placement(s,scene));
   const filters=s.filters||[];
   if(filters.length){
    const group=box('Filters · '+filters.length);
    for(const f of filters){
     const key=s.id+':'+f.name;
     const enabled=state.studio.studio.status.filter_enabled?.[key]!==false;
     group.append(field(f.name,flag(enabled,async v=>{
      await tool('obs_manage_filter',{scene:scene.id,source:s.id,action:'toggle',name:f.name,enabled:v});
      panels.refresh();
     })));
    }
    form.append(group);
   }
   for(const d of form.querySelectorAll('details'))if(open.includes(d.querySelector('summary')?.textContent))d.open=true;
  }
  const view={message,undo,redo,unsaved,draw};
  panels.utility('source',s.name,wrap,{id:s.id,scene:scene.id},()=>{
   edit.flush();if(edit.view===view)edit.view=null;unsavedEdits.paint();
  });
  if(!wrap.isConnected)return;
  edit.view=view;draw();edit.report(edit.pending?'Saving…':'Changes save automatically');unsavedEdits.paint();
 }
 function transformFor(s,scene){
  const selected=state.studio.scenes.find(g=>g.id===scene.id)?.items.find(i=>i.source.id===s.id);
  if(!selected)throw Error('This item is no longer in the scene.');
  return structuredClone(selected.transform);
 }
 function frame(){
  const vid=state.studio?.studio.status.video;
  return [vid?.base_width||1920,vid?.base_height||1080];
 }
 async function position(s,scene,change){
  if(state.studio.studio.status.scene_items?.[s.item.id]?.locked)throw Error('Unlock this layer to move it.');
  const t=transformFor(s,scene),[w,h]=frame();
  const align=state.studio.studio.status.scene_items?.[s.item.id]?.alignment;
  if(typeof change==='function')change(t);
  else{
   const pip=change==='pip',size=pip?.285:1,margin=Math.round(w*.025);
   const topLeft=pip?[w*(1-size)-margin,h*(1-size)-margin]:[0,0];
   const center=align===0;
   t.bounds=[w*size,h*size];t.bounds_type='scale_inner';
   t.pos=topLeft.map((v,i)=>Math.round(v+(center?t.bounds[i]/2:0)));
   t.scale=[1,1];t.rot=0;t.crop={left:0,right:0,top:0,bottom:0};
  }
  await tool('obs_set_transform',{item_id:s.item.id,transform:t});
  if(scene.id!==current()?.id)await fullRefresh();
  await sources.draw(true);panels.refresh();
 }
 // The fields follow the layer: a drag, an Undo and the assistant move it, too.
 let placed=null;
 function follow(){
  if(!placed)return;
  if(!placed.group.isConnected){placed=null;return;}
  placed.now();
 }
 function placement(s,scene){
  const group=box('Position and size'),locked=()=>!!state.studio.studio.status.scene_items?.[s.item.id]?.locked;
  const item=()=>state.studio.scenes.find(g=>g.id===scene.id)?.items.find(i=>i.source.id===s.id);
  let was=locked(),show=()=>{};
  const fill=()=>{
   group.replaceChildren(group.firstElementChild);show=()=>{};
   if(was)group.append(node('p','muted','Unlock the layer to change its position.'));else show=places(s,scene,group);
  };
  fill();
  placed={group,now(){
   if(!item())return;
   if(was!==locked()){was=!was;fill();}else show();
  }};
  return group;
 }
 function places(s,scene,group){
  const row=node('div','control-row'),fields=node('div','field-pairs');
  const t=transformFor(s,scene),shown=[];
  for(const [name,k,i] of [['X','pos',0],['Y','pos',1],['Width','bounds',0],['Height','bounds',1]]){
   const input=number(Math.round(t[k][i]),k==='pos'?-16000:0,16000,v=>position(s,scene,p=>{
    p[k][i]=v;if(k==='bounds')p.bounds_type=p.bounds.every(n=>n>0)?'scale_inner':'none';
   }));
   shown.push(t=>input.follow(Math.round(t[k][i])));fields.append(field(name,input));
  }
  const angle=number(Math.round(t.rot),-360,360,v=>position(s,scene,p=>p.rot=v)),mirror=flag(t.scale[0]<0,v=>position(s,scene,p=>p.scale[0]=Math.abs(p.scale[0])*(v?-1:1)));
  shown.push(t=>angle.follow(Math.round(t.rot)),t=>{mirror.checked=t.scale[0]<0;});
  fields.append(field('Angle',angle),field('Mirror',mirror));
  const now=()=>{const t=transformFor(s,scene);for(const show of shown)show(t);};
  for(const [label,type,kind]of [['Fit to frame','fit','fit'],['In corner','pip','corner']])
   row.append(action(label,label,kind,async()=>{await position(s,scene,type);now();}));
  group.append(row,fields);return now;
 }
 function reveal(s,scene){
  if(state.room==='design')return sceneDesk.open(scene.id,scene.items.find(i=>i.source.id===s.id)?.id||s.item?.id);
  if(scene.id!==current()?.id||state.room!=='inputs')return;
  studioSidebar.openRoom();
  $('sourceSearch').value='';$('sourceFilters').querySelector('[data-kind=""]').click();
  const active=liveSources().find(item=>item.id===s.id);
  if(active){
   selectSource(active);
   requestAnimationFrame(()=>{
    $('sourceList').scrollTop=Math.max(0,(liveSources().findIndex(x=>x.id===s.id)-1)*sources.height);
    sources.draw(true);
   });
  }
 }
 async function link(s,scene){
  await api('source_link',{scene:scene.id,source_id:s.id});await fullRefresh();panels.refresh();
  closeModal();reveal(s,scene);toast('Added '+s.name+' to '+scene.name);
 }
 function useIn(s){
  const list=node('div','other-scenes');
  for(const scene of state.studio.scenes){
   const has=scene.items.some(i=>i.source.id===s.id);
   const b=action(scene.name,'Add to '+scene.name,has?'ok':'scene',()=>link(s,scene));
   b.disabled=has;if(has)b.append(node('small','muted','Already added'));list.append(b);
  }
  list.append(node('p','muted','Each scene has its own placement. Device settings and filters are shared.'));
  modal('Use '+s.name+' in another scene',list,{width:320,home:`.source-row[data-id="${s.id}"]`});
 }
 function remove(s,scene){
  const wrap=node('div','remove-source'),row=node('div','control-row');
  const cancel=button('Cancel','Cancel removal',closeModal);
  const confirm=button('Remove','Remove from scene',async()=>{
   confirm.disabled=true;
   try{
    await api('source_remove',{scene:scene.id,item_id:s.item.id});closeModal();rightColumn.settle();
    entries.delete(keyFor(s,scene));
    if(state.selected?.id===s.id){state.selected=null;selectContext('studio','Studio');}
    if(state.room==='design')sceneDesk.added(scene,s.item,true);
    await fullRefresh();panels.refresh();await sceneDesk.reconcile();await sources.draw(true);
   }finally{confirm.disabled=false;}
  });
  confirm.className='danger-commit';row.append(cancel,confirm);
  wrap.append(node('p','','Remove “'+s.name+'” from '+scene.name+'? Files and other scenes are kept.'),row);
  modal('Remove source',wrap);cancel.focus();
 }
 // A new scene asks for its name right where it was pressed. Then it opens in Scenes; what is showing stays.
 let naming=null;
 const usual=['Starting soon','Be right back','Stream ending','Main camera','Screen share'];
 function createScene(){
  const plus=[...document.querySelectorAll('#deck [aria-label="New scene"]')].find(b=>b.checkVisibility()),press=sourceLibrary.origin();
  const from=press.pressed||!plus?press:{el:plus,at:plus.getBoundingClientRect()},again=!!naming&&!!from.el&&from.el===naming.el;
  naming?.aside();naming?.close(again);if(again)return;
  nameScene(from,press);
 }
 // typed: the name from before, when it comes back.
 function nameScene(from,press,typed=''){
  naming?.aside();naming?.close();
  const back=document.activeElement?.checkVisibility?.()&&document.activeElement!==document.body?document.activeElement:state.opener;
  closePalette();closeContext();appMenu.close();sourceLibrary.close();if(!$('modalBackdrop').hidden){setAside();closeModal();}
  const taken=new Set(state.studio.scenes.map(g=>g.name));
  let n=taken.size+1;while(workspaceUI.distinct('Scene '+n)!=='Scene '+n)n++;
  const first='Scene '+n,box=node('form','name-scene'),field=node('input'),row=node('div','name-scene-row'),list=node('div','name-scene-list');
  const make=node('button','commit','Create'),issue=node('p','name-scene-issue'),title=node('strong','','New scene');
  const air=state.streaming?'Viewers don’t see it yet.':state.studio.recording?.active?'It isn’t in the recording yet.':'';
  let picks=[],active=-1,busy=false;
  box.id='newScene';box.setAttribute('role','dialog');box.setAttribute('aria-label','New scene');
  make.type='submit';issue.hidden=true;issue.setAttribute('role','alert');
  field.value=typed||first;field.maxLength=108;field.autocomplete='off';field.spellcheck=false;
  for(const [k,v] of [['aria-label','Name of the new scene'],['role','combobox'],['aria-expanded','true'],['aria-controls','newSceneNames'],['aria-autocomplete','list']])field.setAttribute(k,v);
  list.id='newSceneNames';list.setAttribute('role','listbox');list.setAttribute('aria-label','Usual scenes');
  row.append(field,make);box.append(title,row,issue,list);
  if(air)box.append(node('p','name-scene-note',air));
  const select=i=>{
   active=i;picks.forEach((b,k)=>b.setAttribute('aria-selected',String(k===i)));
   if(picks[i])field.setAttribute('aria-activedescendant',picks[i].id);else field.removeAttribute('aria-activedescendant');
  };
  // The usual scenes that are not there yet. Typing leaves the ones that begin like that.
  const draw=()=>{
   const text=field.value===first?'':field.value.trim().toLocaleLowerCase();
   picks=usual.filter(u=>!taken.has(u)&&(' '+u.toLocaleLowerCase()).includes(' '+text)&&u.toLocaleLowerCase()!==text).map((u,i)=>{
    const b=button(u,'',()=>create(u));b.removeAttribute('aria-label');b.id='newSceneName'+i;b.tabIndex=-1;b.setAttribute('role','option');return b;
   });
   list.replaceChildren(...picks);list.hidden=!picks.length;field.setAttribute('aria-expanded',String(!!picks.length));select(-1);
  };
  const place=()=>{
   box.style.maxHeight='none';
   const r=from.el?.isConnected&&from.el.getClientRects().length?from.el.getBoundingClientRect():from.at,s=sourceLibrary.spot(r,box.offsetWidth,box.offsetHeight,null),above=s.side==='above',px=v=>Math.round(v)+'px';
   Object.assign(box.style,{left:px(s.x),top:above?'auto':px(s.y),bottom:above?px(innerHeight-s.y-s.h):'auto',maxHeight:px(s.h),transformOrigin:above?'left bottom':'left top'});
  };
  // The keyboard went somewhere else. Typed words stay beside a mute button, and make way for another window.
  const outside=e=>{
   if(box.contains(e.target)||from.el?.contains(e.target)||e.target.closest?.('#undoBar'))return;
   if(!openAt.held(box))shut();else if(e.target.closest?.('.modal,#insertMenu,#settingsNav,#settingsPage'))openAt.leave(box);
  };
  // While it is being made there is nothing to bring back.
  const aside=()=>busy||!field.value.trim()||field.value===first||offerBack('New scene',()=>nameScene(from,press,field.value));
  const me={el:from.el,close:shut,aside};
  function shut(focus=false){
   if(naming!==me)return;
   naming=null;openAt.drop(box);box.remove();removeEventListener('resize',place);from.el?.removeAttribute('aria-expanded');
   document.removeEventListener('focusin',outside);
   if(focus&&back?.isConnected)back.focus({preventScroll:true});
  }
  async function create(text){
   text=text.trim();if(busy)return;if(!text)return field.focus();
   busy=make.disabled=true;issue.hidden=true;const same=projectDesk.stay();
   try{
    const name=workspaceUI.distinct(text);
    // Who is heard now is heard there, too. A microphone that is in no scene is heard everywhere already.
    const inside=(items,id)=>!!items?.some(i=>i.source.id===id||inside(i.children,id));
    const voices=quietScene(name)?[]:studioSidebar.micsHere().filter(m=>state.studio.scenes.some(g=>inside(g.items,m.id)));
    await tool('obs_create_scene',{name});same();
    const scene=state.studio.scenes.find(g=>g.name===name);
    if(!scene)throw Error('The scene wasn’t made. Try again.');
    let left=0;
    for(const m of voices)try{await api('source_link',{scene:scene.id,source_id:m.id});}catch{left++;}
    if(voices.length){await fullRefresh();same();}
    if(left)toast('Your microphone is not in the new scene yet. Add it there.');
    const stayed=naming===me;shut();panels.refresh();
    // Closed while it was made: nobody is taken to another place, away from the live controls.
    if(panels.mode||!stayed)return toast('Added “'+name+'”.');
    await sceneDesk.open(scene.id);sceneDesk.reveal(scene.id,true);
   }catch(e){
    if(naming!==me)return toast(e.message||String(e));
    issue.textContent=e.message||String(e);issue.hidden=false;field.focus();
   }finally{busy=make.disabled=false;}
  }
  field.oninput=draw;
  box.onsubmit=e=>{e.preventDefault();create(field.value);};
  box.onkeydown=e=>{
   if(e.isComposing)return;
   const step={ArrowDown:1,ArrowUp:-1}[e.key];
   if(e.key==='Escape')shut(true);
   // Only the arrow keys choose one of the usual names. The mouse just passes over them.
   else if(e.key==='Enter'&&e.target===field&&picks[active])create(picks[active].textContent);
   else if(e.key==='Tab')(document.activeElement===field?make:field).focus();
   else if(step&&e.target===field&&picks.length)select(active<0?(step>0?0:picks.length-1):(active+step+picks.length+1)%(picks.length+1)===picks.length?-1:active+step);
   else return;
   e.preventDefault();e.stopPropagation();
  };
  naming=me;draw();document.body.append(box);place();from.el?.setAttribute('aria-expanded','true');
  box.classList.toggle('moves',!press.keys&&!air);
  openAt.watch(box,{close:shut,aside,changed:!!typed,from:{el:from.el}});document.addEventListener('focusin',outside);addEventListener('resize',place);
  field.focus();if(!typed)field.select();
 }

 let target=null,returnTo;
 function close(restore=false){
  if($('contextPop').hidden)return;
  $('contextPop').hidden=true;openAt.drop($('contextPop'));$('contextPop').setAttribute('role','menu');target=null;pages=[];
  if(restore)returnFocus(returnTo);
  $('regionBox').hidden=true;
 }
 // A menu that another desk fills. Escape returns to its opener too.
 function opener(el){returnTo=mouseLast?null:el||null;}
 function chosen(){state.opener=returnTo;close();}
 // ---- The rows of a menu
 // A row: [name, icon, what it does, and its key, 'danger' or 'ai']. '-' is a line. A list in place of what it does is a
 // page of its own in the same box, with the way back on top; with a single row in it, that row stands there itself.
 // A page has at most eight rows. What is needed less often goes under More.
 let pages=[],turned=0;
 const leads='M9 6l6 6-6 6',shapes={place:'M4 3v18M8 5h12v5H8zM8 14h7v5H8z',newScene:'M3 5h18v14H3zM12 9v6m-3-3h6',toOther:'M3 4h13v11H3zM8 19h13V9M9.5 7v5M7 9.5h5',mixer:'M5 4v16m7-16v16m7-16v16M3 9h4m3 6h4m3-6h4'};
 const whole=list=>list.flatMap(v=>{
  if(!v||!Array.isArray(v[2]))return v?[v]:[];
  const under=whole(v[2]),rows=under.filter(r=>r!=='-');return rows.length>1?[[v[0],v[1],under]]:rows;
 });
 // The rules for every page, also for lists that other desks hand in: the chat after the rest, what removes something last,
 // and what is too much under More. A long list of names, such as everything in a set, scrolls instead.
 function tidy(list){
  const all=whole(list),of=kind=>all.filter(v=>v[3]===kind),talk=of('ai'),last=of('danger');
  const rest=all.filter(v=>!talk.includes(v)&&!last.includes(v)),rows=rest.filter(v=>v!=='-'),room=8-talk.length-last.length;
  if(rows.length>room&&rows.length<16){const from=rest.indexOf(rows[room-1]);rest.splice(from,Infinity,['More','more',rest.slice(from)]);}
  return [...rest,...talk,'-',...last];
 }
 function draw(){
  const main=$('objectActions'),page=pages.at(-1),list=tidy(page.list),shape=v=>glyph[v[1]]||v[1];
  main.replaceChildren();
  // The same picture on two rows says nothing, so neither of them gets it.
  const twice=new Set(list.filter(v=>v!=='-').map(shape).filter((v,i,a)=>a.indexOf(v)!==i));
  // The second half of a double press belongs to the first: it never runs a row of the page that has just opened.
  const press=fn=>e=>{if(!(e?.detail>1||e?.detail&&e.timeStamp-turned<350))return fn();};
  function row(entry){
   const [name,key,run,info]=entry,under=Array.isArray(run),bare=twice.has(shape(entry));
   const b=action(name,name,bare?null:key,press(under?()=>turn({name,list:run,after:page.after},b):async()=>{
    chosen();try{await run();}finally{state.opener=null;}
    page.after?.();
   }),'right-action');
   b.setAttribute('role','menuitem');b.tabIndex=-1;b.classList.toggle('bare',bare);
   if(under){const more=icon(leads);more.classList.add('leads');b.setAttribute('aria-haspopup','menu');b.append(more);}
   else if(info==='danger')b.classList.add('danger');
   else if(info&&info!=='ai')b.append(node('kbd','',info));
   main.append(b);
  }
  if(pages.length>1){
   const back=action(page.name,'Back from '+page.name,'M15 6l-6 6 6 6',press(()=>turn()),'right-action page-back');
   back.setAttribute('role','menuitem');back.tabIndex=-1;main.append(back,node('hr'));
  }
  for(const entry of list)if(entry==='-')main.append(node('hr'));else row(entry);
  for(const line of main.querySelectorAll('hr'))if(!line.previousElementSibling||!line.nextElementSibling||line.nextElementSibling.matches('hr'))line.remove();
 }
 // To another page of the same menu, or back to the row it came from.
 function turn(next,from){
  const pop=$('contextPop'),rows=()=>[...pop.querySelectorAll('button')];
  const old=pages.at(-1);
  if(next){Object.assign(old,{at:rows().indexOf(from),top:pop.scrollTop});pages.push(next);}else pages.pop();
  // A little movement after the mouse. None after a key, and none while viewers or a recording see the screen.
  if(mouseLast&&!state.streaming&&!state.studio?.recording?.active)pop.dataset.turn=next?'in':'out';else delete pop.dataset.turn;
  turned=mouseLast?performance.now():0;draw();
  const {at=1,top=0,edge}=pages.at(-1),was=openAt.turn(pop,edge);
  if(next)old.edge=was;
  pop.scrollTop=top;rows()[at]?.focus({preventScroll:true});
 }
 // Escape goes back one page. A press beside the menu closes all of it.
 const leave=key=>key===true&&pages.length>1?turn():close(key);
 // after: when a row has done its work.
 function menu(title,list,{at,home,after}={}){
  const pop=$('contextPop');
  pages=[{list,after}];turned=0;delete pop.dataset.turn;$('popSugg').replaceChildren();
  setText('popTarget',title);$('popTarget').title=title;pop.setAttribute('aria-label',title+' actions');
  draw();pop.hidden=false;pop.scrollTop=0;
  openAt.place(pop,{at,home,menu:true,close:leave});
  pop.querySelector('button')?.focus({preventScroll:true});
 }
 function expand(el,x,y,region){
  const pop=$('contextPop');
  if(!el)return;
  openAt.aside(pop);pop.setAttribute('role','menu');
  closePalette();opener(el.tabIndex>=0?el:document.activeElement);target=el;
  const at=el.closest('.source-row'),channel=el.closest('.mixer-row');
  const s=at&&!state.scale?liveSources().find(v=>v.id===at.dataset.id):null;
  const mic=channel&&!state.scale?liveMics().find(v=>v.id===channel.dataset.id):null;
  const scene=el.dataset.contextKind==='scene'?state.studio.scenes.find(g=>g.id===el.dataset.contextId):current();
  const isScene=el.dataset.contextKind==='scene'&&scene;
  const monitor=el.matches('#videoWell,#previewStage,#stage');
  const kind=el.dataset.contextKind||'monitor';
  const title=region?'Selected region':el.dataset.ai||'Studio';
  const ctx={kind,name:el.dataset.ai||title,id:el.dataset.contextId||null,...(region?{region}:{})};
  if(region)selectContext(kind,ctx.name,ctx.id,region);
  const talk=['Ask in chat…','ai',()=>ask(ctx)];
  const idea=name=>[name,'M9 18h6m-5 3h4M8.5 15Q5 12 6 8a6 6 0 0 1 12 0q1 4-2.5 7z',
   ()=>ask(ctx,name+' for '+(region?'the selected region':ctx.name)+'. Show suggestions before making changes.')];
  let list;
  if(s){
   const patch=async state=>{await tool('obs_set_scene_item_state',{scene:scene.id,source:s.item.id,state});await sources.draw(true);};
   const sound=sourceType(s)==='audio',top=scene.items.length-1,order=s.item.transform.order;
   const alone=sound?state.micSoloId===s.id:state.sourceSoloId===s.id,lock=[s.locked?'Unlock':'Lock','lock',()=>patch({locked:!s.locked})];
   list=[
    ['Settings','props',()=>{selectSource(s);properties(s,scene);},'Enter'],'-',
    [sound?s.visible?'Turn off in this scene':'Turn on in this scene':s.visible?'Hide':'Show','eye',()=>patch({visible:!s.visible})],
    [(sound?'Hear ':'Show ')+(alone?'the others again':'only this one'),'solo',async()=>{await soloSource(s);await sources.draw(true);}],
    s.locked&&lock,
    !s.locked&&!sound&&['Position',shapes.place,[
     ['Fit to frame','fit',()=>position(s,scene,'fit')],['Picture in picture','corner',()=>position(s,scene,'pip')],
     order<top&&['Bring to front','front',()=>patch({order_position:top})],order>0&&['Send to back','back',()=>patch({order_position:0})]]],
    ['More','more',[
     !s.locked&&lock,
     s.kind==='droid_cam'&&['DroidCam setup…','phone',()=>deviceDesk.phone(s)],
     !sound&&['Adjust color','color',()=>{selectSource(s);showRoom('color');}],
     !sound&&['Compare cameras','grid',()=>deviceDesk.view(true)],
     ['Add to another scene…',shapes.toOther,()=>useIn(s)],idea('Suggest improvements')]],
    talk,'-',!s.locked&&['Remove from scene…','remove',()=>remove(s,scene),'danger']
   ];
  }else if(mic){
   list=[
    [mic.muted?'Unmute':'Mute','mic',()=>patchMic(mic,{muted:!mic.muted})],
    [mic.solo?'Hear the others again':'Hear only this one','solo',()=>soloMic(mic)],'-',
    scene.items.some(i=>i.source.id===mic.id)&&['Settings','props',()=>properties(mic)],
    ['Test microphones','M4 10v4m4-8v12m4-15v18m4-14v10m4-7v4',()=>deviceDesk.mics()],
    [state.room==='audio'?'Choose this microphone':'Open the mixer',shapes.mixer,()=>{state.selected=mic;showRoom('audio');}],
    '-',talk,idea('Check the sound')
   ];
  }else if(isScene){
   const first=state.studio.studio.transitions.studio_mode;
   list=[
    state.room!=='design'&&!panels.mode&&['Edit scene','layers',()=>sceneDesk.open(scene.id)],
    (first||scene.id!==current()?.id)&&[first?'Set as next':'Show this scene','scene',()=>switchScene(scene.name)],'-',
    ['Add…','add',()=>sourcePicker(scene)],['New scene…',shapes.newScene,createScene],
    ['More','more',[
     ['Add microphone…','mic',()=>deviceDesk.mics(scene)],['Add from another scene…','copy',()=>sourcePicker(scene,'existing')],
     state.room!=='live'&&['Open Record & live','M12 12h.01M8.5 8.5a5 5 0 0 0 0 7m7-7a5 5 0 0 1 0 7M5.5 5.5a9 9 0 0 0 0 13m13-13a9 9 0 0 1 0 13',()=>showRoom('live')],
     idea('Check this scene')]],
    talk
   ];
  }else if(monitor){
   list=state.clipPath&&state.room==='edit'?[
    [$('clipPlayer').paused?'Play clip':'Pause clip','scene',()=>$('clipPlay').click(),'Space'],
    ...[['Mark start','markIn','I','M10 4H5v16h5M20 12H10m4-4-4 4 4 4'],['Mark end','markOut','O','M14 4h5v16h-5M4 12h10m-4-4 4 4-4 4'],['Add marker','cutMarker','M','mark']]
     .map(([name,id,key,shape])=>$(id)&&[name,shape,()=>$(id).click(),key])
   ]:[
    ['Add…','add',()=>sourcePicker()],['Compare cameras','grid',()=>{showRoom('inputs');deviceDesk.view(true);}],
    gradeTarget()&&['Adjust color','color',()=>showRoom('color')]
   ];
   list.push('-',['Guides','guides',()=>$('guides').click()],
    [state.settings.appearance.cinema?'Exit cinema':'Cinema mode','fit',()=>toggleCinema(),state.settings.shortcuts.cinema],
    '-',talk,idea(region?'Suggest a composition':'Check the framing'));
  }else if(el.dataset.contextKind==='destination'){
   const on=el.querySelector('input[type=checkbox]');
   list=[
    ['Settings','props',()=>el.querySelector('button')?.click()],
    [on?.checked?'Turn off':'Turn on','ok',()=>on?.click()],
    ['Test connections','eye',()=>$('testStream').click()],'-',talk,idea('Explain this setup')
   ];
  }else if(el.matches('#sourceList,#sceneList,.scene-dock')){
   list=[['Add…','add',()=>sourcePicker()],['New scene…',shapes.newScene,createScene],['Connect a microphone','mic',()=>deviceDesk.mics()],'-',talk,idea('Explain this setup')];
  }else{
   list=[
    ['Add…','add',()=>sourcePicker()],state.room!=='audio'&&['Open the mixer',shapes.mixer,()=>showRoom('audio')],
    ['Keyboard shortcuts','props',()=>shortcutSettings()],'-',talk,idea(region?'Suggest a composition':'Explain this setup')
   ];
  }
  menu(title,list,{at:region?{x,y}:undefined,home:el,after:()=>{if(!panels.mode)panels.refresh();}});
 }
 // A short question at the button it belongs to. The right column keeps what it shows.
 // again: how it comes back with the words in it.
 function question(from,title,content,{changed=false,again}={}){
  const pop=$('contextPop');
  closePalette();closeContext();opener(from);target=from;
  setText('popTarget',title);$('popTarget').title=title;
  $('objectActions').replaceChildren(content);$('popSugg').replaceChildren();
  pop.setAttribute('role','dialog');pop.setAttribute('aria-label',title);
  pop.hidden=false;pop.scrollTop=0;
  openAt.place(pop,{at:from,close,changed,aside:()=>offerBack(title,again||(()=>question(from,title,content,{changed:true})))});
  content.querySelector('input,button')?.focus({preventScroll:true});
 }
 function menuEvents(){
  const pop=$('contextPop');
  pop.onkeydown=e=>{
   const form=pop.getAttribute('role')==='dialog';
   const on=document.activeElement,paged=!form&&pages.length>1,stop=()=>{e.preventDefault();e.stopPropagation();};
   // Right opens a page. Left and Escape go back one.
   if(paged&&['Escape','ArrowLeft'].includes(e.key)){stop();turn();return;}
   if(!form&&e.key==='ArrowRight'&&on?.getAttribute('aria-haspopup')){stop();on.click();return;}
   if(e.key==='Escape'||e.key==='Tab'&&!form){stop();close(true);return;}
   // A key that is held down presses once. It must not go on in the page that has just opened.
   if(!form&&e.repeat&&['Enter',' '].includes(e.key)){stop();return;}
   const all=[...pop.querySelectorAll(form?'input,button':'button')],i=all.indexOf(on);
   const next=(i+1)%all.length,last=(i-1+all.length)%all.length;
   // In a field Home and End move the text cursor.
   const to={ArrowDown:next,ArrowUp:last,Tab:e.shiftKey?last:next,...(e.target.matches('input')?{}:{Home:0,End:all.length-1})}[e.key];
   if(to!=null){e.preventDefault();all[to]?.focus();}
   e.stopPropagation();
  };
  addEventListener('blur',()=>{if(!openAt.held($('contextPop')))close();});
  document.addEventListener('contextmenu',e=>{
   if(e.target.closest('input,select,textarea,[contenteditable=true],#chatThread,#modalBackdrop,#utility'))return;
   const el=e.target.closest('[data-ai],#sourceList,#sceneList,.scene-dock,#mixer');
   if(el){e.preventDefault();expand(el,e.clientX,e.clientY);}
  });
  document.addEventListener('keydown',e=>{
   if(e.key!=='ContextMenu'&&!(e.key==='F10'&&e.shiftKey))return;
   const el=e.target.closest('[data-ai],#sourceList,#sceneList,.scene-dock,#mixer');
   if(el){e.preventDefault();expand(el,0,0);}
  },true);
 }
 async function drain(){
  for(const edit of entries.values())await edit.flush();
  for(let n=0;n<600;n++){
   if(![...entries.values()].some(v=>v.busy||v.pending))return;
   await new Promise(resolve=>setTimeout(resolve,10));
  }
  throw Error('A source is still saving. Try again in a moment.');
 }
 return {menu,shapes,opener,follow,chosen,drain,resetProject:()=>{for(const e of entries.values())clearTimeout(e.timer);entries.clear();},action,ask,close,createScene,expand,field,flag,frame,icon,link,menuEvents,micPaint,nameOf,number,question,
  position,properties,reveal,section,select,sourceContext,remove,useIn};
})();
