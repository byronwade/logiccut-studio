'use strict';
// Only creative intent belongs in a project. Fixture addresses, readbacks,
// calibrated permissions and Program approvals live in the native session.
const lightsDesk=(()=>{
 const slots=['key','fill','rim'],roles={key:'Key',fill:'Fill',rim:'Rim'};
 const presets={natural:[[48,5100],[25,4900],[41,5700]],warm:[[52,3450],[22,3800],[47,4100]],
  contrast:[[56,4300],[11,6100],[61,5600]],cool:[[41,5950],[27,5500],[50,6350]]};
 const icons={light:'M9 18h6m-5 3h4M8 15C8 12 5 12 5 8a7 7 0 1 1 14 0c0 4-3 4-3 7z',
  spot:'M2 9V4h5m10 0h5v5m0 6v5h-5M7 20H2v-5M12 8a4 4 0 1 0 .1 0',
  left:'M14 5l-7 7 7 7',forward:'M10 5l7 7-7 7',exit:'M6 6l12 12M18 6 6 18'};
 const copy=o=>structuredClone(o),same=(a,b)=>JSON.stringify(a)===JSON.stringify(b);
 const cap=(n,a,b)=>Math.max(a,Math.min(b,n)),upper=s=>s[0].toUpperCase()+s.slice(1);
 const scene=id=>state.studio?.scenes.find(s=>s.id===id),active=()=>scene(owner);
 const resolved=()=>active()&&look(active()),error=m=>{throw Error(m);};
 const list=fn=>Object.fromEntries(slots.map((k,i)=>[k,fn(k,i)]));
 const int=(v,lo,hi)=>Number.isInteger(v)&&v>=lo&&v<=hi?v:error('Check brightness, warmth and fade time.');
 const clean=text=>String(text||'').replace(/[\x00-\x1f\x7f]/g,'').trim().slice(0,26);
 const preset=(key='natural',prior)=>({preset:key,trim:0,fade:prior?.fade??1200,slots:list((k,i)=>({
  name:prior?.slots[k].name||roles[k],level:presets[key][i][0],kelvin:presets[key][i][1]}))});
 const pick=()=>sceneDesk.scene?.()||current();
 const channel=(l,k)=>({level:cap(l.slots[k].level+l.trim,1,100),kelvin:l.slots[k].kelvin});
 const command=s=>({scene:s.id,name:s.name,look:{fade:look(s).fade,targets:list(k=>channel(look(s),k))}});
 const catalog=new Map(),past=new Map(),approvals=new Map();
 const look=s=>catalog.get(s.id)||preset();
 const blank=()=>({epoch:0,panels:{},approved:[],testOnly:true,armed:false,held:false,busy:false});
 let rig=blank(),owner='',body=null,task='',fence=0,version=0,view='stage',reading=null,meterEpoch=0,notice='',installed=false;
 let lastUndo='',sampleAt=0,poll=0,frame=0,tile=null,cal={},binding='key',address='',meterTimer=0,shortcuts=null,busyRead=false;
 const online=()=>Object.keys(rig.panels).length;
 const selected=()=>slots.filter(k=>rig.panels[k]?.limits);
 const verified=s=>!!s&&rig.armed&&!rig.held&&rig.approved.includes(s.id)&&same(approvals.get(s.id),command(s));
 const locked=()=>!!task||rig.busy;
 const display=()=>!!body?.isConnected&&panels.current()==='lighting';
 const stage=()=>{view='stage';notice='';paint();};
 function normalize(d){
  if(!d||typeof d!=='object'||!d.slots)error('Invalid saved look.');
  const result={preset:Object.hasOwn(presets,d.preset)?d.preset:'custom',
   trim:int(d.trim,-15,15),fade:int(d.fade,500,10000),slots:list(k=>({
    name:clean(d.slots[k]?.name)||roles[k],level:int(d.slots[k]?.level,1,100),
    kelvin:int(d.slots[k]?.kelvin,2900,7000)}))};
  if(result.preset!=='custom'&&!same(result.slots,preset(result.preset,result).slots))result.preset='custom';
  return result;
 }
 function serialize(){
  return {version:1,scenes:(state.studio?.scenes||[]).filter(s=>catalog.has(s.id)).map(s=>({name:s.name,look:copy(look(s))}))};
 }
 function restore(data){
  if(display())panels.hide(false);
  catalog.clear();past.clear();approvals.clear();version++;lastUndo='';meterEpoch++;reading=null;
  if(online()||locked())disarm().catch(toast);
  if(data?.version!==1||!Array.isArray(data.scenes))return;
  const byName=new Map((state.studio?.scenes||[]).map(s=>[s.name,s.id]));
  for(const row of data.scenes.slice(0,2048)){
   const id=byName.get(row?.name);if(!id)continue;
   try{catalog.set(id,normalize(row.look));}catch{/* Skip one unsupported scene without importing any rig metadata. */}
  }
 }
 function write(s,d,record=true){
  if(!s||!scene(s.id)||projectDesk.loading())error('Choose a scene in the open project.');
  const next=normalize(d),old=look(s);
  if(same(old,next))return;
  if(record){
   const history=past.get(s.id)||[];
   history.push(copy(old));if(history.length>40)history.shift();past.set(s.id,history);
  }
  catalog.set(s.id,next);version++;projectDesk.touch();
  if(approvals.delete(s.id)){
   notice='Look changed. Review it again to follow Program.';
   // Revocation is immediate locally. A native cue also checks exact values.
   if(locked())interrupt('hold').catch(toast);
   else send('forget',s.id).catch(toast);
  }
 }
 function edit(fn,group='',repaint=true){
  const s=active();if(!s)return;
  const d=copy(look(s));fn(d);
  write(s,d,!group||lastUndo!==group);lastUndo=group;
  if(repaint)paint();else updateStage();
 }
 function undo(){
  const s=active(),older=past.get(s?.id)?.pop();if(!older)return;
  lastUndo='';write(s,older,false);paint();
 }
 function context(s=pick()){
  if(typeof s==='string')s=scene(s);
  if(!s)return null;
  const d=look(s);
  return {scene:s.id,preset:d.preset,fade:d.fade,trim:d.trim,slots:list(k=>({...d.slots[k],effective:channel(d,k).level}))};
 }

 // No machine-controlled action can link, arm, test, approve or cue a light.
 function action(a,s,run){
  if(!s||!scene(s.id)||a.op!=='draft'||Object.keys(a).some(k=>!['tool','scene','op','slot','preset','level','kelvin','trim','fade'].includes(k)))
   error('Draft a lighting look. A local operator controls the panels.');
  if(a.slot!==undefined&&!slots.includes(a.slot))error('Choose key, fill or rim.');
  if(a.preset!==undefined&&!Object.hasOwn(presets,a.preset))error('Choose natural, warm, contrast or cool.');
  if(!['preset','level','kelvin','fade','trim'].some(k=>a[k]!==undefined))error('Choose a look or set a light level.');
  if(verified(s)||locked())error('Hold scene lighting before changing this draft.');
  const before=copy(look(s)),d=a.preset?preset(a.preset,before):copy(before),key=a.slot||'key';
  for(const field of ['level','kelvin'])if(a[field]!==undefined){d.slots[key][field]=a[field];d.preset='custom';}
  for(const field of ['trim','fade'])if(a[field]!==undefined)d[field]=a[field];
  const next=normalize(d);
  if(same(before,next))return 'This lighting draft already matches.';
  run?.check?.();write(s,next);lastUndo='';
  if(run?.steps){
   const id=s.id,name=s.name;
   run.ref=studioActions.target(s);
   run.steps.push({undo:async reverse=>{
    const current=scene(id);
    if(!current||current.name!==name||verified(current)||locked()||!same(look(current),reverse?next:before))error('The lighting look changed.');
    write(current,reverse?before:next,false);
    if(owner===id)paint();
   }});
  }
  if(owner===s.id)paint();
  return 'Drafted lighting for '+s.name+' · '+next.slots[key].name+' '+channel(next,key).level+'% at '+next.slots[key].kelvin+' K. No devices changed.';
 }
 function prompt(raw){
  const text=String(raw||'').trim().toLowerCase(),s=pick();
  if(!s||!/(?:\bscene (?:lights?|lighting)\b|\blighting (?:look|preset|draft)\b|\b(?:key|fill|rim) lights?\b)/.test(text))return null;
  const reply=message=>({reply:message,engine:'Studio local tools',cards:[],meta:{}});
  if(/\b(?:apply|arm|disarm|power|off|on|enable|connect|flash|blink|strobe|cue|go live|test|approve|activate)\b/.test(text))
   return reply('Open Scene lighting to review and operate connected panels. I can draft the look here.');
  if(/^(?:show|open|review)\b/.test(text)){open(s);return reply('Opened scene lighting for '+s.name+'.');}
  const a={tool:'light',op:'draft',slot:text.match(/\b(key|fill|rim)\b/)?.[1]||'key'};
  const tone=text.match(/\b(natural|warm|contrast|cool)\b/),pct=text.match(/\b(\d{1,3})\s*(?:%|percent)/),temp=text.match(/\b(\d{4})\s*(?:k\b|kelvin\b)/);
  if(tone)a.preset=tone[1];if(pct)a.level=Number(pct[1]);if(temp)a.kelvin=Number(temp[1]);
  if(!tone&&!pct&&!temp)return null;
  try{return reply(action(a,s));}catch(e){return reply(e.message);}
 }

 const status=()=>native('studio_light',{action:'status',args:{}});
 function sync(v){
  if(!v||v.epoch<rig.epoch)return;
  rig=v;
  for(const key of approvals.keys())if(!rig.approved.includes(key))approvals.delete(key);
  if(!online()){cal={};address='';}
  marker();schedule();
 }
 function schedule(){
  clearTimeout(poll);
  if(!rig.armed&&!rig.busy&&!task)return;
  const token=fence;
  poll=setTimeout(async()=>{
   if(busyRead||token!==fence){schedule();return;}
   busyRead=true;
   try{
    const v=await status();
    if(token===fence){
     const changed=v.epoch!==rig.epoch||v.armed!==rig.armed||v.held!==rig.held;
     sync(v);
     if(changed)paint();else refreshRig();
    }
   }catch{schedule();}finally{busyRead=false;}
  },locked()?350:5000);
 }
 async function send(kind,data){
  if(!native||panels.mode)error('Open Scene lighting in the main window.');
  if(locked())error('Wait for the current lighting change, or press Hold.');
  const token=fence;
  notice='';task=kind;
  if(['cue','preview','restore','probe','arm','resume'].includes(kind))paint();
  marker();schedule();
  try{
   const result=await native('studio_light',{action:kind,args:{epoch:rig.epoch,data:data??null}});
   if(token!==fence)return;
   sync(result);
   if(kind==='approve'){
    if(scene(data.scene)&&same(command(scene(data.scene)),data))approvals.set(data.scene,copy(data));
    else notice='Draft changed. Review this look again.';
   }
   if(kind==='arm'||kind==='approve'||kind==='resume')view='stage';
   if(kind==='probe'){address='';binding=slots.find(k=>!rig.panels[k])||binding;}
   if(kind==='forget')notice='Look changed. Review it again to follow Program.';
   return result;
  }catch(e){
   if(token!==fence)return;
   const current=await status().catch(()=>null);if(token!==fence)return;
   sync(current);notice=String(e?.message||e);
   // In-panel feedback stays with its controls. A workspace notice is
   // needed only when a cue fails after the operator closed this panel.
   if(!display())throw e;
  }finally{
   if(token===fence){task='';marker();schedule();paint();}
  }
 }
 async function interrupt(kind){
  if(!native||panels.mode)return;
  const token=++fence;approvals.clear();clearTimeout(poll);
  task=kind;marker();
  try{
   const v=await native('studio_light',{action:kind,args:{}});
   if(token!==fence)return;
   sync(v);notice='';
   if(kind==='disarm'){cal={};address='';binding='key';view='stage';}
  }finally{if(token===fence){task='';marker();schedule();paint();}}
 }
 async function disarm(){
  approvals.clear();meterEpoch++;reading=null;clearTimeout(poll);
  if(!native||panels.mode)return;
  if(!rig.armed&&!online()&&!locked())return;
  await interrupt('disarm');
  for(let n=0;rig.busy&&n<24;n++){await new Promise(r=>setTimeout(r,65));sync(await status());}
  if(rig.armed||rig.busy)error('Wait for the lighting controller to disconnect.');
 }
 function program(name){
  if(!installed||panels.mode)return;
  const s=current();
  if(reading&&reading.id!==s?.id){meterEpoch++;reading=null;}
  if(display()&&!active()){panels.hide(false);return;}
  if(!s||name!==s.name||!rig.armed||rig.held||projectDesk.loading()){if(display())paint();return;}
  if(locked()){
   if(task==='cue'||task==='preview')interrupt('hold').catch(toast);
   return;
  }
  if(verified(s))send('cue',command(s)).catch(toast);
  else if(display())paint();
 }
 function own(fn){return event=>{if(!event?.isTrusted)error('Use the local lighting controls.');return fn(event);};}
 function act(text,label,fn,key='',cl=''){
  return roomTools.action(text,label,icons[key]||key,fn,cl);
 }
 const manual=(text,label,fn,key,cl)=>act(text,label,own(fn),key,cl);
 function marker(){
  if(!shortcuts)return;
  shortcuts.hidden=!rig.armed;
  if(shortcuts.hidden)return;
  shortcuts.dataset.held=String(rig.held);
  const mode=rig.physical?'Lights':'Test lights';
  const target=shortcuts.firstElementChild;
  target.title=mode+(rig.held?' held':' armed')+' · Review lighting';
  target.setAttribute('aria-label',target.title);
  shortcuts.lastElementChild.disabled=rig.held;
 }
 function install(){
  if(installed||panels.mode||!native)return;
  installed=true;
  shortcuts=node('span','lc-light-indicator');
  shortcuts.hidden=true;shortcuts.id='lightingIndicator';
  shortcuts.append(act('','Review lighting',()=>open(),'light','icon-button'),
   manual('','Hold all scene lighting',()=>interrupt('hold'),'pause','icon-button'));
  $('airSlot')?.prepend(shortcuts);
  // A reload never inherits physical authority from a previous WebView.
  interrupt('disarm').catch(toast);
  window.addEventListener('pagehide',()=>{if(online()||locked())interrupt('disarm').catch(()=>{});});
 }

 // A small diffuse material study driven only by the draft. Three scalar
 // bases are cached once, mixed on the next display frame and freed on close.
 function color(kelvin){
  const stops=[[2900,255,161,97],[3900,255,204,159],[5000,255,234,215],[5600,247,247,255],[6500,190,218,255],[7000,158,200,255]];
  const i=Math.max(1,stops.findIndex(s=>s[0]>=kelvin)),a=stops[i-1],b=stops[i];
  const t=(kelvin-a[0])/(b[0]-a[0]);
  return [1,2,3].map(n=>Math.round(a[n]*(1-t)+b[n]*t));
 }
 function buildTile(w,h){
  const image=new ImageData(w,h),source=new Uint8ClampedArray(w*h*4),data=image.data;
  for(let y=0,i=0;y<h;y++)for(let x=0;x<w;x++,i+=4){
   const u=(x-w*.5)/h,v=y/h,dx=u/.302,dy=(.43-v)/.302,r2=dx*dx+dy*dy;
   let key,fill,rim,ambient;
   if(r2<1){
    const z=Math.sqrt(1-r2);
    key=Math.max(0,-dx*.72+dy*.52+z*.44);
    fill=Math.max(0,dx*.8+dy*.12+z*.52);
    rim=Math.pow(Math.max(0,dx*.5+dy*.75-z*.3),2.7)+.26*Math.pow(1-z,4);
    key=key*.81+.26*Math.pow(key,8);fill=fill*.86+.16*Math.pow(fill,10);
    ambient=14+dy*5+z*7;
   }else if(Math.abs(u)<.388&&v>=.776-.067*Math.sqrt(1-(u/.388)**2)){
    const x=u/.388,top=v<.776+.067*Math.sqrt(1-x*x),occlusion=1-.94*Math.exp(-14*x*x-300*(v-.728)**2);
    key=top?.59*occlusion:Math.max(.025,(1-x)*.31);
    fill=top?.4*occlusion:Math.max(.04,(1+x)*.24);
    rim=top?.136*occlusion:.26*Math.pow(Math.abs(x),13);
    ambient=11;
   }else{
    key=.125*Math.exp(-((u+.55)**2)*2-(v-.44)**2*2);
    fill=.144*Math.exp(-((u-.59)**2)*1.7-(v-.55)**2*2);
    rim=.24*Math.exp(-u*u*3-(v-.32)**2*4);
    ambient=7+4*v;if(v>.91){key*=.68;fill*=.68;}
   }
   source[i]=key*200;source[i+1]=fill*200;source[i+2]=rim*210;
   source[i+3]=ambient+((x*17+y*19+x*y*3)%7-3)*.4;data[i+3]=255;
  }
  return {image,source};
 }

 function paintTile(){
  frame=0;const canvas=body?.querySelector('.lt-tile'),d=resolved();
  if(!canvas?.isConnected||!d)return;
  const {image,source}=tile??=buildTile(canvas.width,canvas.height);
  const mix=slots.map(slot=>{
   const v=channel(d,slot);
   return color(v.kelvin).map(x=>x*Math.sqrt(v.level/48)/212);
  });
  const [a,b,c]=mix,out=image.data;
  for(let i=0;i<out.length;i+=4){
   const k=source[i],f=source[i+1],r=source[i+2],ambient=source[i+3];
   for(let j=0;j<3;j++)out[i+j]=ambient+k*a[j]+f*b[j]+r*c[j];
  }
  canvas.getContext('2d',{alpha:false}).putImageData(image,0,0);
 }
 function stageImage(){
  const wrap=node('div','lt-image'),canvas=node('canvas','lt-tile');
  canvas.width=704;canvas.height=250;canvas.setAttribute('role','img');
  canvas.setAttribute('aria-label','A material sphere rendered with the three draft lights');
  const measure=manual('Meter','Read a region of Program locally',()=>previewMeter(),'spot');
  measure.disabled=active()?.id!==current()?.id;
  if(measure.disabled)measure.title='Only the Program picture can be metered.';
  wrap.append(canvas,node('span','lt-tag','Virtual stage'),measure);
  return wrap;
 }
 function tuneSample(x,y){
  if(!reading)return;
  reading.x=cap(x,.09,.91);reading.y=cap(y,.11,.89);paint();
 }
 function measureSample(shot){
  const {canvas,x,y}=shot,w=canvas.width,h=canvas.height;
  const pixels=canvas.getContext('2d').getImageData(Math.floor((x-.085)*w),Math.floor((y-.1)*h),Math.max(1,Math.floor(.17*w)),Math.max(1,Math.floor(.2*h))).data;
  let sum=0,clipped=0,sum2=0;
  for(let i=0;i<pixels.length;i+=4){
   const value=.2126*pixels[i]+.7152*pixels[i+1]+.0722*pixels[i+2];
   sum+=value;sum2+=value*value;
   if(value<9||value>246)clipped++;
  }
  const n=pixels.length/4,mean=sum/n,contrast=Math.sqrt(Math.max(0,sum2/n-mean*mean));
  const confidence=Math.round(100*cap((1-clipped/n)*(1-Math.min(.56,contrast/150)),0,1));
  const percent=Math.round(mean*100/255),delta=Math.abs(percent-50)<=5?0:cap(Math.round((50-percent)/5),-4,4);
  return {confidence,percent,delta};
 }

 async function previewMeter(){
  const id=active()?.id,token=++meterEpoch;
  if(!id||id!==current()?.id)error('Choose Program to read the picture.');
  reading={id,waiting:true};paint();
  try{
   // Request a fresh, reduced Program frame through the existing private IPC.
   await native('studio_share_frame',{program:id});
   for(let n=0;n<12;n++){
    await new Promise(r=>setTimeout(r,96));
    if(token!==meterEpoch||active()?.id!==id||current()?.id!==id)return;
    const bytes=new Uint8Array(await native('studio_share_frame',{program:id}));
    if(bytes.length<40||bytes.length>2_000_000)continue;
    const image=await createImageBitmap(new Blob([bytes],{type:'image/jpeg'}));
    if(token!==meterEpoch||active()?.id!==id||current()?.id!==id){image.close();return;}
    const canvas=node('canvas','lt-program');
    canvas.width=400;canvas.height=Math.max(1,Math.min(800,Math.round(400*image.height/image.width)));
    canvas.getContext('2d',{willReadFrequently:true}).drawImage(image,0,0,canvas.width,canvas.height);
    image.close();
    reading={id,canvas,x:.5,y:.5,stamp:performance.now(),version};
    clearTimeout(meterTimer);
    meterTimer=setTimeout(()=>{
     if(token!==meterEpoch||reading?.canvas!==canvas||!display())return;
     const b=body.querySelector('.lt-suggest');
     if(b){b.disabled=true;b.querySelector('.action-label').textContent='Refresh to measure again';}
    },12020);
    paint();return;
   }
   error('Program has no recent picture. Check the preview and try again.');
  }catch(e){if(token===meterEpoch){reading=null;notice=e.message||String(e);paint();}}
 }
 function closeMeter(){meterEpoch++;clearTimeout(meterTimer);reading=null;paint();}
 function spotMeter(){
  const group=node('section','lt-meter'),top=node('div','lt-line');
  top.append(node('strong','lt-grow','Program meter'),act('Close','Close meter',closeMeter,'exit'));
  group.append(top);
  if(reading.waiting){group.append(node('p','lt-hint','Reading the current picture locally…'));return group;}
  const shot=reading,picture=node('button','lt-sample'),target=node('i');
  picture.type='button';picture.setAttribute('aria-label','Pick a neutral midtone. Arrow keys move the sample.');
  target.style.left=(shot.x*100)+'%';target.style.top=(shot.y*100)+'%';
  picture.onclick=e=>{
   if(!e.detail)return;
   const r=shot.canvas.getBoundingClientRect();tuneSample((e.clientX-r.x)/r.width,(e.clientY-r.y)/r.height);
  };
  picture.onkeydown=e=>{
   const shift={ArrowLeft:[-.04,0],ArrowRight:[.04,0],ArrowDown:[0,.04],ArrowUp:[0,-.04]}[e.key];
   if(!shift)return;e.stopPropagation();e.preventDefault();tuneSample(shot.x+shift[0],shot.y+shift[1]);body.querySelector('.lt-sample')?.focus({preventScroll:true});
  };
  picture.append(shot.canvas,target);
  const {confidence,percent,delta}=measureSample(shot),line=node('div','lt-line');
  const fresh=()=>performance.now()-shot.stamp<12000&&shot.version===version&&shot.id===current()?.id;
  const suggested=cap(resolved().slots.key.level+delta,1,100);
  line.append(node('span','lt-grow',percent+'% luma · '+(confidence>=80?'High':confidence>=60?'Medium':'Low')+' sample confidence'),
   manual('Refresh','Refresh Program meter',previewMeter,'redo'));
  group.append(picture,line);
  if(confidence<60)group.append(node('p','lt-hint','Pick a more even midtone with fewer clipped highlights or deep shadows.'));
  else if(!delta)group.append(node('p','lt-hint','This midtone falls inside the 45–55% target.'));
  else{
   const suggest=manual('Draft key at '+suggested+'%','Use suggested key level in draft',()=>{
    if(!fresh()||performance.now()-sampleAt<1200)error('Refresh the meter first.');
    sampleAt=performance.now();reading=null;
    edit(d=>{d.preset='custom';d.slots.key.level=suggested;});
   },'light','commit lt-suggest');
   suggest.disabled=!fresh()||suggested===resolved().slots.key.level;
   group.append(node('p','lt-hint','Pick a midtone in the picture. Suggestions change the draft only.'),suggest);
  }
  return group;
 }

 function range(label,key,min,max,value,step,fn,cl=''){
  const input=node('input','lt-range '+cl);
  input.type='range';input.min=min;input.max=max;input.step=step;input.value=value;
  input.setAttribute('aria-label',label);input.dataset.knob=key;
  input.oninput=guarded(()=>fn(Number(input.value),key));
  input.onchange=()=>{lastUndo='';};input.onblur=()=>{lastUndo='';};
  return input;
 }
 function number(label,min,max,value,step,fn){
  const n=node('input','lt-number');n.type='number';n.min=min;n.max=max;n.step=step;n.value=value;
  n.setAttribute('aria-label',label);
  n.onchange=guarded(()=>{
   if(!n.value||!Number.isFinite(Number(n.value))){n.value=value;return;}
   const v=cap(Math.round(Number(n.value)/step)*step,min,max);n.value=v;fn(v);
  });
  n.onfocus=()=>n.select();
  return n;
 }
 const note=text=>node('p','lt-hint',text);
 function rolesRow(d,k){
  const row=node('div','lt-bus'),title=node('span','lt-role',d.slots[k].name),dot=node('i');
  row.dataset.role=k;title.title=d.slots[k].name+' · '+roles[k]+' light';
  title.prepend(dot);
  const level=d.slots[k].level,kelvin=d.slots[k].kelvin;
  const set=(field,value,group)=>edit(d=>{d.slots[k][field]=value;d.preset='custom';},group,false);
  const brightness=range(roles[k]+' brightness',k,1,100,level,1,(v,g)=>set('level',v,g));
  const amount=number(roles[k]+' percent',1,100,level,1,v=>set('level',v));
  const colorTemp=number(roles[k]+' Kelvin',2900,7000,kelvin,1,v=>set('kelvin',v));
  const levelBox=node('label','lt-number-wrap'),kelvinBox=node('label','lt-number-wrap');
  levelBox.append(amount,node('span','','%'));kelvinBox.append(colorTemp,node('span','','K'));
  row.append(title,brightness,levelBox,kelvinBox);
  return row;
 }

 function updateStage(){
  if(!body||!active())return;
  const d=resolved();
  const undo=body.querySelector('.lt-undo');if(undo)undo.disabled=!past.get(owner)?.length;
  for(const b of body.querySelectorAll('[data-look]'))b.setAttribute('aria-pressed',String(b.dataset.look===d.preset));
  for(const row of body.querySelectorAll('.lt-bus')){
   const k=row.dataset.role,v=d.slots[k];
   row.querySelector('.lt-role i').style.background='rgb('+color(v.kelvin).join(' ')+')';
   const [level,t]=row.querySelectorAll('.lt-number');
   if(document.activeElement!==level)level.value=v.level;
   if(document.activeElement!==t)t.value=v.kelvin;
   const range=row.querySelector('input[type=range]');
   range.value=v.level;
   range.setAttribute('aria-valuetext',v.level+' percent, '+channel(d,k).level+' percent with trim');
  }
  for(const knob of body.querySelectorAll('.lt-range')){
   const k=knob.dataset.knob;
   if(k==='trim'||k==='fade'){
    knob.value=d[k];knob.nextElementSibling.textContent=k==='trim'?(d.trim>0?'+':'')+d.trim+'%':(d.fade/1000).toFixed(1)+' s';
   }
   knob.style.setProperty('--fill',100*(Number(knob.value)-Number(knob.min))/(Number(knob.max)-Number(knob.min))+'%');
  }
  const values=body.querySelector('.lt-effective');
  if(values){
   values.hidden=!d.trim;values.textContent='Final levels · '+slots.map(k=>channel(d,k).level+'%').join(' / ');
  }
  if(!frame)frame=requestAnimationFrame(paintTile);
 }
 function presetsRow(){
  const row=node('div','lt-presets');row.role='group';row.ariaLabel='Lighting presets';
  for(const key of Object.keys(presets)){
   const b=button(upper(key),upper(key)+' lighting',()=>edit(d=>Object.assign(d,preset(key,d))));
   b.dataset.look=key;row.append(b);
  }
  return row;
 }
 function stageControls(d){
  const content=node('div','lt-controls');
  const headings=node('div','lt-bus-head');headings.append(node('span','','Light'),node('span','','Level'),node('span','','Warmth'));
  content.append(headings,...slots.map(k=>rolesRow(d,k)));
  const line=node('div','lt-global');
  for(const [key,label,min,max,step] of [['trim','Trim',-15,15,1],['fade','Fade',500,10000,100]]){
   const wrap=node('label');
   const knob=range(label,key,min,max,d[key],step,(v,group)=>edit(d=>d[key]=v,group,false));
   wrap.append(node('span','',label),knob,node('output'));line.append(wrap);
  }
  content.append(line,node('small','lt-effective'));
  return content;
 }
 function infoRow(text,fn){
  const b=act(text,text,fn,'forward','lt-detail');
  b.append(b.firstElementChild);return b;
 }
 function readyLimits(k){
  const actual=rig.panels[k]?.current;
  if(!actual)return;
  return cal[k]??={picked:true,floor:Math.min(10,actual.level),ceiling:Math.max(70,actual.level),
   warm:Math.min(3200,Math.floor(actual.kelvin/50)*50),cool:Math.min(7000,Math.max(6500,Math.ceil(actual.kelvin/50)*50))};
 }
 function calibrate(k){
  const p=rig.panels[k],cfg=readyLimits(k),wrap=node('section','lt-cal');
  const head=node('label','lt-line'),cb=node('input');cb.type='checkbox';cb.checked=cfg.picked;
  cb.setAttribute('aria-label','Select '+roles[k]+' light');
  cb.onchange=()=>{cfg.picked=cb.checked;paint();};
  head.append(cb,node('strong','lt-grow',roles[k]+' · '+p.model),node('span','lt-reading',p.current.level+'%  '+p.current.kelvin+' K'));
  wrap.append(head);
  if(!cfg.picked)return wrap;
  const row=node('div','lt-limits');
  for(const field of ['floor','ceiling','warm','cool']){
   const t=field==='warm'||field==='cool',min=t?2900:1,max=t?7000:100;
   const name=({floor:'Min %',ceiling:'Max %',warm:'Min K',cool:'Max K'})[field];
   const n=number(roles[k]+' '+name,min,max,cfg[field],1,v=>cfg[field]=v);
   const label=node('label');label.append(node('span','',name),n);row.append(label);
  }
  wrap.append(row);return wrap;
 }
 function box(title,description){
  const wrap=node('div','lt-review');wrap.append(node('h3','',title),note(description));return wrap;
 }
 function canTake(s){return s?.id===current()?.id&&verified(s)&&!locked();}
 function previewLimits(d){
  for(const k of selected()){
   const v=channel(d,k),l=rig.panels[k].limits;
   if(v.level<l.floor||v.level>l.ceiling||v.kelvin<l.warm||v.kelvin>l.cool)
    return roles[k]+' exceeds '+l.floor+'–'+l.ceiling+'% or '+l.warm+'–'+l.cool+' K.';
  }
  return '';
 }
 function armConfirmation(){
  const selected={},rows=[];
  for(const k of slots.filter(k=>rig.panels[k])){
   const {picked,...limits}=readyLimits(k);
   if(!picked)continue;
   const v=rig.panels[k].current;
   if(limits.floor>=limits.ceiling||limits.warm>=limits.cool||v.level<limits.floor||v.level>limits.ceiling||v.kelvin<limits.warm||v.kelvin>limits.cool)
    error('Include the current '+roles[k].toLowerCase()+' level and temperature inside your limits.');
   selected[k]=limits;rows.push([roles[k],limits.floor+'–'+limits.ceiling+'%',limits.warm+'–'+limits.cool+' K']);
  }
  if(!rows.length)error('Select a panel to arm.');
  confirmRig('Arm '+(rig.physical?'local lights':'test panels')+'?',rig.physical?
   'Only approved looks can follow Program. The operator can test these panels for 30 minutes. Disarm stops control and keeps the last levels.':
   'Rehearse with simulated feedback for 30 minutes. Real lights stay disconnected.',rows,'Arm selected',()=>send('arm',selected));
 }
 function confirmRig(title,description,rows,confirm,submit){
  const epoch=rig.epoch,pid=owner,wrap=node('div','lt-root lt-confirm'),actions=node('div','lt-actions');
  wrap.append(note(description));
  for(const cells of rows){
   const line=node('div','lt-summary');
   cells.forEach((v,i)=>line.append(node(i?'span':'strong','',v)));wrap.append(line);
  }
  actions.append(button('Cancel','Cancel',closeModal),manual(confirm,confirm,()=>{
   closeModal();
   if(rig.epoch!==epoch||active()?.id!==pid||locked()||!display())error('Review the current lighting setup first.');
   return submit();
  },'','commit'));
  wrap.append(actions);modal(title,wrap);
 }
 function review(kind){
  const s=active(),d=resolved(),cue=command(s),issue=previewLimits(d);
  if(issue)error(issue);
  const simulate=!rig.physical,preview=kind==='preview',apply=kind==='cue';
  const rows=selected().map(k=>{
   const from=rig.panels[k].current,to=channel(d,k);
   return [roles[k],from.level+' → '+to.level+'%',from.kelvin+' → '+to.kelvin+' K'];
  });
  const title=preview?'Test this look?':apply?'Light Program now?':'Follow Program?';
  const text=(simulate?'Test panels':'Real lights')+' · '+s.name+' · '+(d.fade/1000).toFixed(1)+' s minimum fade. '+
   (preview?'Hold for three seconds, then restore the previous levels. Hold or a lost connection stops further changes.':
   apply?'This changes the current Program lighting now. Restore brings back the confirmed previous levels.':
   'Each switch to this scene can change the selected lights, including while live. Edits require a new approval.');
  confirmRig(title,text,rows,preview?'Start preview':apply?'Take lighting now':'Approve look',()=>{
   if(!same(cue,command(active())))error('Review the updated light levels first.');
   return send(kind,cue);
  });
 }
 function rigSetup(){
  const section=node('div','lt-setup');
  if(!online()){
   section.append(box('Rehearse first','Run three test panels with readback, fades and a reversible preview. No equipment required.'),
    manual('Use test panels','Use test panels',()=>send('demo'),'light','commit'));
  }
  if(!rig.testOnly&&(!online()||rig.physical)&&!rig.armed){
   const wrap=box('Elgato Key Light','Connect one panel at a time on a trusted private network. This reads identity and levels only. Control uses unencrypted local HTTP.');
   const row=node('div','lt-link'),host=node('input');
   host.placeholder='192.168.1.24';host.type='text';host.maxLength=15;host.autocomplete='off';
   host.spellcheck=false;host.value=address;host.inputMode='decimal';host.setAttribute('aria-label','Panel IPv4 address');
   host.oninput=()=>{address=host.value.trim();};
   const check=manual('Check','Check local panel',()=>{
    if(!address)error('Enter a private IPv4 address.');
    return send('probe',{slot:binding,host:address});
   });
   check.disabled=locked();
   row.append(roomTools.select('Light role',slots.map(k=>[k,roles[k]]),binding,v=>binding=v),host,check);
   wrap.append(row);section.append(wrap);
  }else if(rig.testOnly&&!online())section.append(note('Test session · Physical connections are disabled.'));
  if(online()&&!rig.armed){
   section.append(box('Set limits','Include the current reading in each range. Only selected panels can receive changes.'),
    ...slots.filter(k=>rig.panels[k]).map(calibrate));
   const bottom=node('div','lt-actions');
   bottom.append(manual('Disconnect','Disconnect panels',()=>interrupt('disarm')),
    manual('Review','Review selected lights',armConfirmation,'','commit'));section.append(bottom);
  }
  if(rig.armed)section.append(controls());
  return section;
 }

 function refreshRig(){
  if(!body)return;
  const line=body.querySelector('.lt-health');
  if(line){
   const pending=task||rig.activity;
   const busy={preview:'Testing and restoring',restore:'Restoring',cue:'Changing',arm:'Checking',probe:'Checking',disarm:'Disconnecting'};
   const name=rig.physical?'Local lights':'Test panels';
   line.textContent=name+' · '+(pending?busy[pending]||'Checking':rig.held?'Held':rig.armed?Math.ceil(rig.remaining/60)+' min left':'Ready');
   line.dataset.status=rig.held?'held':pending?'busy':'armed';
  }
  const readback=body.querySelector('.lt-readback');if(!readback)return;
  readback.replaceChildren();
  for(const k of selected()){
   const p=rig.panels[k],level=p.current,limits=p.limits;
   const v=node('span','',roles[k]+' '+level.level+'%');
   v.title=level.kelvin+' K · Range '+limits.floor+'–'+limits.ceiling+'% · '+limits.warm+'–'+limits.cool+' K';
   readback.append(v);
  }
 }
 function controls(){
  const section=node('div','lt-live'),head=node('div','lt-line'),info=node('strong','lt-health lt-grow');
  const hold=rig.held?manual('Resume','Resume checked lights',()=>send('resume')):manual('Hold','Hold lighting',()=>interrupt('hold'),'pause');
  hold.disabled=rig.held&&locked();
  head.append(info,hold,manual('Disarm','Disarm lighting',()=>interrupt('disarm')));
  section.append(head,node('div','lt-readback'));
  const s=active(),issue=previewLimits(resolved()),ok=verified(s),rows=node('div','lt-actions');
  if(!rig.held){
   const preview=manual('Test 3s','Preview lighting for three seconds',()=>review('preview'));
   const next=ok?manual('Take','Take approved lighting',()=>review('cue'),'','commit'):
    manual('Follow Program','Review Program lighting',()=>review('approve'),'','commit');
   next.disabled=locked()||!!issue||(ok&&!canTake(s));preview.disabled=locked()||!!issue;
   rows.append(preview,next);
   if(ok){
    const forget=manual('Unlink','Stop following this scene',()=>{approvals.delete(s.id);return send('forget',s.id);});
    forget.disabled=locked();rows.prepend(forget);
   }
  }
  if(rig.canRestore){
   const restore=manual('Restore','Restore previous levels',()=>send('restore'),'undo');restore.disabled=locked();
   rows.prepend(restore);
  }
  if(rows.childElementCount)section.append(rows);
  if(issue||notice||rig.detail){
   const tip=note(issue||notice||rig.detail);tip.setAttribute('role',notice||rig.held?'alert':'status');
   section.append(tip);
  }
  if(!rig.physical){
   const more=node('details','lt-sim'),row=node('div','lt-actions');
   more.append(node('summary','','Rehearse a fault'));
   for(const [name,fault] of [['Unplug','offline'],['Manual','manual'],['No reply','unconfirmed']]){
    const b=manual(name,'Simulate '+name,()=>send('testFault',{slot:selected()[0],fault}));
    b.disabled=locked()||rig.held;row.append(b);
   }
   more.append(row);section.append(more);
  }
  return section;
 }
 function moreSetup(){
  const wrap=node('details','lt-more');
  wrap.append(node('summary','','Name your lights'));
  const row=node('div','lt-names');
  for(const k of slots){
   const label=node('label','',roles[k]),input=node('input');
   input.type='text';input.maxLength=26;input.value=resolved().slots[k].name;
   input.onchange=guarded(()=>edit(d=>d.slots[k].name=clean(input.value)||roles[k]));
   label.append(input);row.append(label);
  }
  wrap.append(row);return wrap;
 }
 function paint(){
  if(!body||!active())return;
  const root=node('div','lt-layout'),s=active(),d=resolved();
  if(view==='setup'){
   const back=act('Back to look','Back to lighting look',stage,'left');
   root.append(back,rigSetup());
   if(!rig.armed&&(notice||rig.detail&&online()))root.append(note(notice||rig.detail));
  }else{
   const heading=node('div','lt-line lt-top'),choose=roomTools.select('Lighting scene',
    state.studio.scenes.map(s=>[s.id,s.name]),s.id,id=>{
     if(!scene(id))return;owner=id;meterEpoch++;reading=null;lastUndo='';notice='';paint();
    });
   choose.className='lt-grow';
   heading.append(choose,act('','Undo lighting change',undo,'undo','lt-undo'));
   root.append(heading,reading?spotMeter():stageImage(),presetsRow(),stageControls(d));
   if(rig.armed)root.append(controls());
   else{
    const link=infoRow(online()?'Review lights':'Connect lights',()=>{reading=null;meterEpoch++;view='setup';paint();});
    link.prepend(roomTools.icon(icons.light));root.append(link);
    if(notice)root.append(note(notice));
   }
   root.append(moreSetup());
  }
  body.replaceChildren(root);refreshRig();updateStage();
 }
 function open(s=pick()){
  if(!s||!scene(s.id)||panels.mode)error('Open scene lighting from the main window.');
  if(display())panels.hide(false);
  owner=s.id;view='stage';reading=null;notice='';lastUndo='';
  const holder=node('div','lt-root');body=holder;paint();
  panels.utility('lighting','Scene lighting',holder,{},()=>{
   if(body!==holder)return;
   meterEpoch++;clearTimeout(meterTimer);reading=null;body=null;tile=null;cancelAnimationFrame(frame);frame=0;
  });
  if(native){
   const token=fence;
   status().then(v=>{
    if(token!==fence)return;
    sync(v);if(holder===body)refreshRig();
   }).catch(toast);
  }
 }
 return {install,open,disarm,program,serialize,restore,action,prompt,context};
})();
