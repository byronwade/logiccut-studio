'use strict';
// Every selection belongs to one native review only. No preferences, local
// storage, remote commands or automatic device opens.
const isolatedDesk=(()=>{
 const request=(action,args={})=>native('studio_isolated',{action,args,project:projectDesk.windowTicket()});
 const eligible=()=>!!native&&!panels.mode;
 const glyph={Camera:'camera',DroidCam:'phone',Screen:'fit',Window:'corner',Game:'scene',
              Color:'color',Image:'layers',Video:'scene',Graphic:'props'};
 let chip,monitor,lastKey='',status=null,closed='',opening=false;
 const idOf=record=>{
  const stem=String(record?.path||'').split(/[\\/]/).pop().replace(/\.(mkv|mov|mp4)$/i,'');
  return /^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/.test(stem)?stem:null;
 };
 const clean=path=>String(path||'').replaceAll('\\','/').replace(/^\/\/\?\//,'');
 function ownId(record){
  const id=idOf(record),selected=clean(record?.path);
  return eligible()&&id&&['mkv','mov','mp4'].some(ext=>selected.endsWith('/recordings/'+id+'.'+ext))?id:null;
 }
 async function session(record){
  const id=ownId(record);
  if(!id)return null;
  const selected=clean(record.path);
  const doc=await request('session',{id});
  // A foreign file with the same basename must stay a normal imported clip.
  const master=clean(doc?.program?.path);
  return master===selected||selected===master.replace(/\.(mkv|mov)$/i,'.mp4')?doc:null;
 }
 // How the files of a saved take compare with its layout. Null for a take
 // without one, and 'unchecked' when the comparison could not be made.
 const check=id=>eligible()?request('check',{id}).catch(()=>'unchecked'):null;
 // The layers of this take can't be rebuilt. Say why and offer what is still
 // good. Returns false for an ordinary take, which opens as before.
 async function recover(record,problem,{open,again}){
  const id=ownId(record);
  if(!id)return false;
  const found=await request('recover',{id}).catch(()=>null);
  if(!found)return false;
  const {kind,feeds,names,changed}=found,n=feeds.length,replaced=kind==='replaced';
  const count=(v,word)=>v+' '+word+' file'+(v===1?'':'s');
  const program=found.programs.some(path=>clean(path)===clean(record.path));
  const title=movieModel.takeName(id+'.mkv',Date.parse(found.startedUtc)||record.captured||record.modified);
  const host=node('section','iso-review iso-recover'),copy=node('div','iso-notices'),footer=node('div','iso-commands');
  if(replaced){
   copy.append(node('p','','The recording'+(changed?' and '+count(changed,'separate')+' were':' was')+' replaced after saving.'+
    (n?' '+count(n,'original')+(n===1?' is':' are')+' still good.':'')),note('Studio did not change any files.'));
  }else{
   copy.append(node('p','',found.reason));
   if(n&&kind!=='busy')copy.append(note(count(n,'separate')+(n===1?' is':' are')+' still there.'));
   if(changed)copy.append(note(count(changed,'separate')+(changed===1?' was':' were')+' replaced after recording and won’t be added.'));
  }
  const choose=(text,args,primary)=>{
   // The choice stays on screen until the files are really open.
   const b=button(text,text,async()=>{
    const all=[...footer.children];
    for(const other of all)other.disabled=true;
    try{if(await open({title,names,replaced,program:null,feeds:[],...args})!==false&&host.isConnected)panels.hide(false);}
    finally{for(const other of all)other.disabled=false;}
   });
   if(primary)b.classList.add('commit');
   return b;
  };
  if(kind==='busy'){
   const retry=button('Try again','Try again',()=>{panels.hide(false);return again();});
   retry.classList.add('commit');footer.append(retry);
  }else{
   const both=program&&!replaced&&n;
   if(program)footer.append(choose(replaced?'Open replaced recording':n?'Open recording only':'Open recording',{program:record.path},!n));
   else footer.append(choose('Choose recording file',{program:true,feeds},!n));
   if(n)footer.append(choose(both?'Open with '+count(n,'separate'):'Add '+count(n,replaced?'original':'separate'),{program:both?record.path:null,feeds},true));
  }
  host.append(copy,footer);
  panels.utility('isolated',title,host);
  return true;
 }
 function note(text){return node('p','iso-note',text);}
 function rowLabel(name,detail){
  const copy=node('span','iso-name'),strong=node('strong','',name);
  strong.title=name;copy.append(strong,node('small','',detail));return copy;
 }
 function select(label){
  const input=node('select');input.setAttribute('aria-label',label);return input;
 }
 function option(input,value,text){
  const opt=node('option','',text);opt.value=String(value);input.append(opt);return opt;
 }
 function field(label,control){
  const row=node('label','iso-field');row.append(node('span','',label),control);return row;
 }
 function checkbox(label){
  const input=node('input');input.type='checkbox';input.setAttribute('aria-label',label);
  input.onclick=e=>{if(!e.isTrusted)e.preventDefault();};return input;
 }
 function sizeOf(record){
  const [w,h]=record.resolution||[record.width,record.height];return w&&h?w+' × '+h:'';
 }

 async function open(){
  if(!eligible()||opening)return;
  const rec=state.studio?.recording;
  const same=idOf({path:rec?.config?.output_path})===status?.id;
  if(status&&(status.active||status.retry||same&&(rec?.active||rec?.finalize_pending)))return review();
  if(rec?.active||rec?.finalize_pending){toast('Choose separate feeds before starting a recording.');return;}
  opening=true;
  try{
   const choices=await request('choices');
   setup(choices);
  }finally{opening=false;}
 }

 function setup(data){
  const chosen=new Set(),approved=new Set(),rows=data.rows,byId=new Map(rows.map(row=>[row.id,row]));
  const body=node('div','iso-setup'),tools=node('div','iso-options'),list=node('div','iso-sources');
  const clean=select('Clean background'),quality=select('Maximum feed size');
  option(clean,'','None');
  const background=new Map();
  for(const row of rows.filter(r=>r.enabled&&!r.graphic)){
   background.set(row.id,option(clean,row.id,row.name+(row.visible?'':' · Off program')));
  }
  for(const [value,label] of [[960,'960 px'],[1280,'1,280 px'],[1920,'1,920 px'],[3840,'3,840 px']])option(quality,value,label);
  quality.value='1280';
  const estimate=note('');
  const about=node('details','iso-about');
  about.append(node('summary','','About sizes and scenes'),
   note('Studio lowers a size when that keeps recording at '+Math.round(data.fps*1000)/1000+' fps. Effects stay in the picture.'),
   note('Feeds keep recording across scenes, even while hidden. Changing an input’s settings ends its separate recording.'));
  // Always in view: these files can be shared on their own.
  const sound=note('Each video also contains the sound from your main mix. Edit mutes it when you open the take, but the file itself is not silent.');
  sound.classList.add('iso-sound');
  estimate.classList.add('iso-estimate');
  estimate.setAttribute('role','status');
  const search=node('input','iso-search');search.type='search';search.placeholder='Find a feed';
  search.setAttribute('aria-label','Find a feed');search.hidden=rows.length<=6;
  const header=node('div','iso-heading'),count=node('span');
  const only=button('Selected','Show selected feeds only',()=>{
   selectedOnly=!selectedOnly;
   page=0;search.value='';draw();
  },false);
  only.classList.add('iso-selected');
  header.append(node('strong','','Separate feeds'),only,count);
  const notices=node('div','iso-notices');
  const bottom=node('div','iso-bottom'),warning=node('p','iso-warning');warning.setAttribute('role','alert');warning.hidden=true;
  const footer=node('div','iso-commands');
  const submit=node('button','commit','Start recording');submit.type='button';
  const cancel=button('Cancel','Cancel separate recording',()=>panels.hide());
  const remaining=button('','Show the next permission',()=>{
   // It can be on another page, or hidden by a search.
   const first=rows.findIndex(r=>r===waiting()[0]);
   if(first<0)return;
   search.value='';selectedOnly=false;page=Math.floor(first/pageSize);draw();
   const box=list.querySelector('.iso-privacy input:not(:checked)');
   box?.scrollIntoView({block:'center'});box?.focus();
  });
  remaining.classList.add('iso-remaining');
  footer.append(cancel,submit);bottom.append(warning,remaining,footer);
  notices.append(estimate,sound,about);
  tools.append(field('Clean background',clean),field('Maximum size',quality));
  body.append(tools,header,search,list,notices,bottom);
  const selected=()=>rows.filter(r=>chosen.has(r.id));
  const off=()=>rows.filter(r=>(r.approval||!r.visible)&&(chosen.has(r.id)||clean.value===r.id));
  const waiting=()=>off().filter(r=>!approved.has(r.id));
  let busy=false,stale=false,selectedOnly=false,page=0;
  const pageSize=12;
  const included=r=>chosen.has(r.id)||clean.value===r.id;
  // Mirror the encoder's scale and alignment using the native pixel budget.
  // An offline camera can report a size only once it starts producing video.
  function expected(r,slots){
   const w=r.width,h=r.height;
   if(!slots||r.graphic||!w||!h)return null;
   const ratio=Math.min(1,Number(quality.value)/Math.max(w,h),
      Math.sqrt(data.pixelRate/slots/data.fps/(w*h)));
   const width=Math.floor(w*ratio/4)*4,height=Math.floor(h*ratio/2)*2;
   return {width,height,valid:w<=8192&&h<=8192&&w*h*slots<=data.nativeBudget&&width>=16&&height>=16,scaled:width!==w||height!==h};
  }
  function validate(){
   const n=selected().filter(r=>!r.graphic).length;
   const g=chosen.size-n,total=n+Number(!!clean.value);
   const picked=rows.filter(included),pictures=picked.filter(r=>!r.graphic);
   const invalid=pictures.find(r=>expected(r,total)?.valid===false);
   submit.disabled=busy||stale||!!invalid||!total||waiting().length>0||n>data.maxSources||g>data.maxGraphics;
   count.textContent=n+' / '+data.maxSources+(g?' · '+g+' graphic'+(g>1?'s':''):'');
   only.hidden=rows.length<=6||!picked.length&&!selectedOnly;
   only.setAttribute('aria-pressed',String(selectedOnly));
   only.disabled=busy||stale;
   estimate.classList.toggle('attention',!!invalid);
   estimate.hidden=!invalid&&(!!total||!g);
   estimate.textContent=invalid?'“'+invalid.name+'” exceeds the size limits. Choose fewer feeds or a smaller input.':
      'Choose a video feed to save editable graphics.';
   const left=total?waiting().length:0;
   remaining.hidden=!left;remaining.disabled=busy||stale;
   remaining.textContent=('Allow '+left+(left===1?' input':' inputs')+' to continue');
   submit.textContent=busy?'Starting…':total?'Record '+total+' feed'+(total===1?'':'s')+' + Program':'Start recording';
   for(const [id,opt] of background)if(opt.disabled!==chosen.has(id))opt.disabled=chosen.has(id);
   for(const input of list.querySelectorAll('.iso-row input')){
    const r=byId.get(input.value);
    const isBackground=clean.value===r.id,on=included(r),size=on?expected(r,total):null;
    const cell=input.closest('.iso-row'),meta=cell.querySelector('.iso-name small');
    cell.classList.toggle('iso-clean',isBackground);
    const status=size?(size.valid?sizeOf(size):'Change size'):sizeOf(r);
    const label=r.graphic?'Editable graphic':isBackground?'Background':r.kind;
    meta.textContent=[label,status||(!r.graphic?'Size at start':''),r.filtered?'Effects':''].filter(Boolean).join(' · ');
    meta.title=(size?.scaled?'Original '+sizeOf(r)+' · ':'')+meta.textContent;
    meta.classList.toggle('attention',size?.valid===false);
    input.disabled=busy||stale||!r.enabled||isBackground||
       (!chosen.has(r.id)&&(r.graphic?g>=data.maxGraphics:n>=data.maxSources));
   }
   clean.disabled=quality.disabled=busy||stale;cancel.disabled=busy;
  }
  // Each permission sits under the input it is about.
  function consent(){
   const hidden=off();
   for(const old of list.querySelectorAll('.iso-privacy'))old.remove();
   for(const id of approved)if(!hidden.some(r=>r.id===id))approved.delete(id);
   for(const input of list.querySelectorAll('.iso-row input')){
    const row=hidden.find(r=>r.id===input.value);
    if(!row)continue;
    const label=node('label','iso-privacy');
    const desk=['Screen','Window','Game'].includes(row.kind),part=!row.full&&row.visible;
    const text=(row.graphic?'Saves this graphic':'Saves the whole '+(desk?row.kind.toLowerCase():'picture'))+(!row.visible?' while it’s off program':
      desk?', including covered areas'+(part?' and parts outside the frame':''):', including parts outside the frame');
    const allow=checkbox((row.visible?'Allow full-source recording of ':'Allow off-program recording of ')+row.name);
    allow.checked=approved.has(row.id);
    allow.onchange=e=>{
      if(!e.isTrusted||busy||stale){allow.checked=approved.has(row.id);return;}
      if(allow.checked)approved.add(row.id);else approved.delete(row.id);validate();
    };
    const detail=node('span','',text);
    detail.id='iso-consent-'+rows.indexOf(row);allow.setAttribute('aria-describedby',detail.id);
    label.append(allow,detail);input.closest('.iso-row').after(label);
   }
   validate();
  }
  function draw(){
   list.replaceChildren();
   const q=search.value.trim().toLocaleLowerCase();
   const matches=rows.filter(r=>(!selectedOnly||included(r))&&(r.name+' '+r.kind).toLocaleLowerCase().includes(q));
   page=Math.min(page,Math.max(0,Math.ceil(matches.length/pageSize)-1));
   if(!matches.length)list.append(note(rows.length?'No matching feeds.':'Add a camera, screen, clip or color in Scenes first.'));
   for(const r of matches.slice(page*pageSize,(page+1)*pageSize)){
    const item=node('label','iso-row');
    const check=checkbox('Save '+r.name+' separately');
    check.value=r.id;check.checked=chosen.has(r.id);
    const state=node('small','iso-visibility',!r.enabled?'Disabled':!r.visible?'Off program':'On program');
    if(r.enabled&&r.visible)state.classList.add('on');
    item.append(check,roomTools.icon(glyph[r.kind]||'layers'),rowLabel(r.name,''),state);
    check.onchange=e=>{
     if(!e.isTrusted||busy||stale){check.checked=chosen.has(r.id);return;}
     if(check.checked)chosen.add(r.id);else chosen.delete(r.id);
     warning.hidden=true;consent();if(selectedOnly)draw();
    };
    list.append(item);
   }
   if(matches.length>pageSize){
    const controls=node('div','iso-pages');
    const prev=button('Previous','Previous feeds',()=>{page--;draw();});
    const next=button('Next','Next feeds',()=>{page++;draw();});
    prev.disabled=page===0;next.disabled=(page+1)*pageSize>=matches.length;
    controls.append(prev,node('small','',(page+1)+' / '+Math.ceil(matches.length/pageSize)),next);list.append(controls);
   }
   consent();
  }
  clean.onchange=()=>{warning.hidden=true;consent();if(selectedOnly)draw();};
  quality.onchange=validate;
  search.oninput=()=>{page=0;draw();};
  submit.onclick=async e=>{
   if(!e.isTrusted||busy||submit.disabled||togglingRecord||!body.isConnected)return;
   const current=state.studio?.recording;
   if(current?.active||current?.finalize_pending){toast('Finish the current recording first.');return;}
   busy=togglingRecord=true;warning.hidden=true;validate();
   const rows=selected(),args={token:data.token,clean:clean.value||null,width:Number(quality.value),
     sources:rows.filter(r=>!r.graphic).map(r=>r.id),overlays:rows.filter(r=>r.graphic).map(r=>r.id),
     hidden:off().filter(r=>approved.has(r.id)).map(r=>r.id),scratchBus:data.scratchBus};
   try{
    await layerMotion.stop();
    if(!body.isConnected)return;
    const result=await request('start',args);
    closed='';status=result.isolation;
    if(body.isConnected)review();
    await refreshStudio();
   }catch(err){
    if(body.isConnected){
     stale=true;warning.textContent=String(err?.message||err)+' ';
     const retry=button('Review feeds','Refresh available feeds',open);warning.append(retry);warning.hidden=false;
    }else toast(err?.message||err);
    await refreshStudio().catch(()=>{});
   }finally{
    busy=togglingRecord=false;
    if(body.isConnected){validate();if(!warning.hidden)submit.disabled=true;}
   }
  };
  draw();panels.utility('isolated','Record separate feeds',body);
 }
 function review(){
  if(!status){return open();}
  const host=node('section','iso-review');
  const paint=()=>{
   const v=status,current=state.studio?.recording;
   if(!v||!host.isConnected)return;
   const rec=idOf({path:current?.config?.output_path})===v.id?current:null;
   const done=!v.active&&!rec?.active&&!rec?.finalize_pending;
   const main=node('div','iso-heading');
   main.append(node('strong','','Program'),node('span','',rec?.error?'Check recording':done?'Finished':'Recording'));
   const list=node('div','iso-sources');
   for(const feed of v.feeds){
    const row=node('div','iso-row');
    const info=[feed.clean?'Clean background':'Separate feed',sizeOf(feed),feed.late?'Late start':''].filter(Boolean);
    const text=feed.issue?'Check feed':
      ({recording:'Recording',ready:'Saved',starting:'Starting…',finishing:'Saving…',stopped:'Stopped'})[feed.state]||'Check feed';
    const badge=node('small','iso-visibility',text);
    if(feed.issue||feed.late)badge.classList.add('attention');
    else if(feed.state!=='stopped')badge.classList.add('on');
    row.append(roomTools.icon(feed.clean?'layers':'camera'),rowLabel(feed.name,info.join(' · ')),badge);
    if(v.active&&feed.canStop){
     const end=button('Stop','Stop separate feed '+feed.name,async e=>{
      if(!e.isTrusted||end.disabled||!row.isConnected||status?.id!==v.id||!status.active)return;
      end.disabled=true;
      try{
       const result=await request('stop_feed',{id:v.id,number:feed.number});
       if(status?.id===v.id&&status.active)tick({...state.preview,isolation:result});
      }finally{
       if(end.isConnected)end.disabled=false;
       await refreshStudio();
      }
     });
     end.title='Stop saving this feed for the rest of this take';
     end.classList.add('iso-stop-feed');
     row.append(end);
    }
    list.append(row);
    if(feed.issue)list.append(node('p','iso-warning',feed.issue));
   }
   host.replaceChildren(main,list);
   if(v.active&&v.feeds.some(feed=>feed.canStop)){
    host.append(note('Stop a feed to keep only what’s saved so far. Program and the other feeds continue.'));
   }
   if(v.issue)host.append(node('p','iso-warning',v.issue));
   if(v.late)host.append(note('Late starts leave a gap in Edit so each picture stays in sync.'));
   if(v.limited)host.append(note('Layout history reached its limit. Check later changes in Edit.'));
   const footer=node('div','iso-commands');
   const close=button(done?'Dismiss':'Close','Close separate feed status',()=>{
    if(done&&!status.retry)closed=status.id;
    panels.hide();tick(state.preview);
   });
   footer.append(close);
   if(v.retry)footer.append(button('Retry save','Retry saving the separate layout',async()=>{
    await request('retry',{id:v.id});await refreshStudio();
   }));
   else if(done&&!rec?.error&&idOf({path:rec?.config?.output_path})===v.id){
    footer.append(roomTools.action('Edit take','Edit this recording','cut',async()=>{
     panels.hide();await editorDesk.editTake({path:rec.config.output_path});
    },'commit'));
   }else if(!done){
    footer.append(roomTools.action(rec?.finalize_pending?'Retry Stop':'Stop recording','Finish the recording',null,async e=>{
     if(!e.isTrusted||!host.isConnected)return;
     const now=state.studio?.recording;
     if(idOf({path:now?.config?.output_path})!==v.id||!(now?.active||now?.finalize_pending))return refreshStudio();
     await toggleRecord();
    },'commit'));
   }
   host.append(footer);
  };
  panels.utility('isolated','Separate feeds',host,{},()=>{monitor=null;});monitor=paint;paint();
 }
 function tick(p){
  const v=p?.isolation;
  if(!v&&!chip&&!monitor)return;
  status=v;
  if(!v){if(chip)chip.hidden=true;if(monitor)panels.hide();lastKey='';return;}
  const key=JSON.stringify([v.id,v.active,v.issue,v.retry,v.limited,p.recording?.active,p.recording?.error,p.recording?.finalize_pending,closed,
    v.feeds.map(f=>[f.state,f.issue,f.late,f.resolution,f.canStop])]);
  if(key===lastKey)return;
  lastKey=key;
  const issue=v.issue||v.limited||v.missing||v.late;
  if(!chip){
   chip=button('','Separate feed status',review);
   chip.id='isoIndicator';chip.setAttribute('aria-live','polite');
   $('airSlot').prepend(chip);
  }
  chip.hidden=(!v.active&&!issue)||closed===v.id;
  chip.classList.toggle('attention',!!issue);
  const count=(v.recording||0)+'/'+v.count;
  chip.replaceChildren(roomTools.icon('layers'),node('b','',issue?'Check feeds':count));
  chip.title=issue?'Review separate feeds':count+' separate feeds recording';
  chip.setAttribute('aria-label',chip.title);
  monitor?.();
 }
 return {open,session,recover,check,tick};
})();
