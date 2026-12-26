'use strict';
// A short first-run path. Build real editable scenes and reuse the chosen
// inputs, preserving the original Program, project and run order.
const streamSetup=(()=>{
 const action=(...args)=>roomTools.action(...args);
 const byName=name=>state.studio.scenes.find(s=>s.name===name);
 const colors=[['Dusk','#f5ad78','#1a161c'],['Lagoon','#7ee2ce','#0c1c21'],['Eclipse','#aba8ff','#161524'],['Graphite','#e3e3df','#101010']];
 let building=false,activeIntro='',rearming=false;
 const safe=(c,def)=>/^#[a-f0-9]{6}$/i.test(c)?c:def;
 function poster(s,v){
  const accent=safe(v.a,colors[0][1]),base=safe(s.base,'#101116'),ink=safe(s.ink,'#ffffff');
  const w=+s.width,h=+s.height;
  const px=Math.max(52,Math.min(174,1520/Math.max(2,s.title.length*.52)))*Math.min(1.36,Math.max(.5,(s.size||100)/100));
  let shape='';
  // Parametric ribbon, rendered once into the same transparent graphic
  // texture as other editable titles.
  for(let j=0;j<53;j++){
   const q=j/52;
   shape+='<path d="M-125 '+(925+j*7)+' C 546 '+(1240-j*3)+' 1008 '+(1640-j*12)+' '+(1340+q*348)+' '+(660-q*460)+' S 2220 '+(j*11-110)+' 2280 184" opacity="'+(.10+.56*q*q).toFixed(3)+'"/>';
  }
  const art='<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1920 1080" width="1920" height="1080" style="position:absolute;inset:0" fill="none" stroke="'+accent+'" stroke-width="1.7">'+shape+'</svg>';
  const canvas='position:relative;width:1920px;height:1080px;transform-origin:top left;transform:scale('+(w/1920)+','+(h/1080)+');color:'+ink+
   ';background:radial-gradient(ellipse at 91% 117%,'+accent+'85,transparent 56%),radial-gradient(ellipse at 110% 36%,'+accent+'36,transparent 44%),linear-gradient(126deg,#06070966,transparent),'+base+
   ';display:flex;flex-direction:column;justify-content:center;align-items:flex-start;padding:118px';
  return '<div style="'+canvas+'">'+art+
   '<div style="display:flex;align-items:center;gap:23px;margin-bottom:44px;position:relative;font-size:40px;font-weight:540;letter-spacing:-1.3px;color:'+accent+'"><span style="width:54px;height:5px;border-radius:8px;background:'+accent+'"></span>'+v.u+'</div>'+
   '<b style="position:relative;font-size:'+px+'px;line-height:1.06;letter-spacing:-.062em">'+v.t+'</b>'+
   (s.timerSpace?'<div style="height:170px"></div>':s.template==='countdown'?'<div style="position:relative;margin-top:62px;font-size:82px;font-weight:500;letter-spacing:-3px;font-variant-numeric:tabular-nums">'+v.countdown+'</div>':'')+'</div>';
 }
 function startIntro(name){
  if(activeIntro===name||rearming)return;
  activeIntro=name;
  const scene=byName(name);
  const item=scene?.items?.find(i=>i.transform.visible&&['timer','countdown'].includes(i.source.settings?.template)&&i.source.settings.restartOnTake);
  if(!item)return;
  const s=item.source.settings;
  if(!webGraphics.is(item.source)||!Number.isFinite(+s.seconds))return;
  rearming=true;
  const until=Date.now()+Math.min(Math.max(+s.seconds,1),3600)*1000;
  webGraphics.save(item.source,scene,{...s,until}).catch(toast).finally(()=>rearming=false);
 }
 // The opening: a title, and a clock that starts again whenever the scene is shown.
 async function opening(scene,seconds,look){
  await webGraphics.add('title',scene,{...look,title:'Starting soon',timerSpace:true},null,false);
  const [cw,ch]=roomTools.frame(),unit=Math.min(cw/1920,ch/1080);
  await webGraphics.add('timer',scene,{seconds,until:Date.now()+seconds*1000,restartOnTake:true,weight:500},
   {x:(cw-1920*unit)/2+(118+130)*unit,y:(ch-1080*unit)/2+714*unit},false);
 }
 // A button of the live board needs its screen. Viewers see it only once it is complete.
 async function card(kind){
  const start=kind==='start',same=projectDesk.stay(),name=workspaceUI.distinct(start?'Starting soon':'Stream ending');
  const [,accent,base]=colors[0],look={showCard:true,accent,base,subtitle:projectDesk.summary()?.title&&projectDesk.summary().title!=='Untitled project'?projectDesk.summary().title:'',width:1920,height:1080};
  await tool('obs_create_scene',{name});same();
  if(start)await opening(byName(name),300,look);else await webGraphics.add('end',byName(name),{...look,title:'Thanks for watching'},null,false);
  same();return byName(name);
 }
 async function prepare(opts,progress=()=>{}){
  if(building)throw Error('The show is already being prepared.');
  if(state.streaming||state.studio.recording?.active)throw Error('Set up a whole show between sessions. Use Add to change one scene now.');
  const original=state.studio.scenes.find(s=>s.id===opts.main);
  if(!original)throw Error('Choose the scene where most of your show happens.');
  const [style,accent,base]=colors[opts.style]||colors[0];
  const name=String(opts.title||'').trim().slice(0,50)||'Live session';
  const sceneNames=[];
  let same=()=>{};
  const make=async title=>{
   same();const label=workspaceUI.distinct(title);
   await tool('obs_create_scene',{name:label});sceneNames.push(label);return byName(label);
  };
  const art={showCard:true,accent,base,subtitle:name,width:1920,height:1080};
  const add=async(scene,template,fields)=>{same();return webGraphics.add(template,scene,{...art,...fields},null,false);};
  building=true;
  try{
   await projectDesk.flush();if(native)await projectDesk.save(true);
   same=projectDesk.stay();
   const before=director.serialize();
   progress('Preparing your opening…');
   const intro=await make('Starting soon');
   const duration=Number(opts.seconds)||180;
   same();await opening(intro,duration,art);
   progress('Setting up the conversation…');
   const host=await make('Just chatting');
   const cam=original.items.find(i=>sourceType(i.source)==='camera'&&i.transform.visible);
   const mic=original.items.find(i=>i.source.kind==='audio_input'&&!i.source.audio.muted&&i.transform.visible);
   let attached=false;
   if(cam&&opts.camera){
    const item=await api('source_link',{scene:host.id,source_id:cam.source.id});
    const [w,h]=roomTools.frame();
    const t={...structuredClone(item.transform),pos:[0,0],bounds:[w,h],bounds_type:'scale_inner',rot:0};
    const [ax,ay]=sceneDesk.box(item,t).origin;t.pos=[ax*w,ay*h];
    await api('design_move',{scene:host.id,changes:[{id:item.id,transform:t}]});
    attached=true;
   }else{
    await add(host,'title',{title:'Just chatting',size:78});
   }
   if(mic&&opts.microphone)await api('source_link',{scene:host.id,source_id:mic.source.id});
   if(opts.character){
    const [w,h]=roomTools.frame();
    await webGraphics.add('voice',host,{badge:'orb',voiceSource:mic&&opts.microphone?mic.source.name:'',accent,title:opts.host||'Orbit'}, {x:w*.825,y:h*.713},false);
   }else if(attached)await webGraphics.add('lower',host,{title:opts.host||name,subtitle:'Host',accent,base},null,false);
   progress('Preparing break and end screens…');
   const brb=await make('Be right back');
   await add(brb,'break',{title:'Be right back',safetyCard:true});
   const end=await make('Thanks for watching');
   await add(end,'end',{title:'Thanks for watching'});
   await fullRefresh();
   const order=[intro.name,original.name,host.name,brb.name,end.name];
   director.restore({...before,order:[...order,...before.order.filter(n=>!order.includes(n))]});
   projectDesk.touch();await projectDesk.flush();
   return {order,style,name};
  }catch(e){
   await fullRefresh().catch(()=>{});
   if(sceneNames.length)throw Error('Stopped after adding '+sceneNames.length+' scenes. '+String(e.message||e)+' Your previous layout is in Versions.');
   throw e;
  }finally{building=false;}
 }
 function open(){
  const currentScene=current();if(!currentScene)return roomTools.createScene();
  const body=node('div','show-setup'),preview=node('img','show-picture'),controls=node('div','show-fields');
  const title=node('input');title.value=projectDesk.summary()?.title||'';title.placeholder='Name of your show';title.maxLength=50;
  const style=node('div','graphic-swatches show-styles');
  const data={style:0,main:currentScene.id,title:'',seconds:180};
  const choose=roomTools.select('Main scene',state.studio.scenes.map(s=>[s.id,s.name]),data.main,id=>{data.main=id;devices();display();});
  const minutes=roomTools.select('Starting soon',[[30,'30 seconds'],[60,'1 minute'],[180,'3 minutes'],[300,'5 minutes'],[600,'10 minutes']],180,s=>{data.seconds=+s;display();});
  const options=node('div','show-devices');
  const description=node('p','muted','Adds a countdown, a chat scene, a break and a closing screen. Your main scene stays as it is.');
  const foot=node('div','dialog-actions'),create=button('Create scenes','Create show scenes',async()=>{
   create.disabled=true;controls.inert=foot.inert=true;title.disabled=true;body.setAttribute('aria-busy','true');
   try{
    const v=await prepare({...data},message=>{description.textContent=message;});
    body.removeAttribute('aria-busy');
    if(!body.isConnected)return toast('“'+v.name+'” is ready in Record & live.');
    closeModal();showRoom('live');complete(v);
   }catch(e){description.textContent=e.message||String(e);}
   finally{body.removeAttribute('aria-busy');create.disabled=controls.inert=foot.inert=title.disabled=false;}
  });
  create.className='commit';
  function devices(){
   options.replaceChildren();const src=state.studio.scenes.find(s=>s.id===data.main);
   const camera=src.items.find(i=>sourceType(i.source)==='camera'&&i.transform.visible);
   const mic=src.items.find(i=>i.source.kind==='audio_input'&&!i.source.audio.muted&&i.transform.visible);
   data.camera=!!camera;data.microphone=!!mic;data.character=!camera;
   for(const [label,key,allowed] of [['Reuse '+camera?.source.name,'camera',camera],['Reuse '+mic?.source.name,'microphone',mic],['Talking character','character',true]]){
    if(allowed)options.append(roomTools.field(label,roomTools.flag(data[key],v=>data[key]=v)));
   }
  }
  function display(){
   const [,accent,base]=colors[data.style];data.title=title.value.trim();
   preview.src=webGraphics.raster({...webGraphics.initial('countdown'),showCard:true,accent,base,subtitle:data.title||'Live session',seconds:data.seconds,until:Date.now()+data.seconds*1000});
   [...style.children].forEach((b,i)=>b.setAttribute('aria-pressed',String(i===data.style)));
  }
  colors.forEach(([name,a],i)=>{
   const b=button('',name,()=>{data.style=i;display();});b.title=name;b.style.setProperty('--swatch',a);style.append(b);
  });
  title.oninput=display;preview.alt='Starting soon screen';
  controls.append(roomTools.field('Show',title),roomTools.field('Main scene',choose),roomTools.field('Countdown',minutes),roomTools.field('Look',style),options);
  foot.append(button('Cancel','Cancel',closeModal),create);
  devices();display();body.append(preview,description,controls,foot);modal('Set up a show',body,{width:450,tall:520,form:true});title.focus();title.select();
 }
 function complete(v){
  const box=node('div','show-ready'),choices=node('div','quick-tools');
  const scene=byName(v.order[1]),title=byName(v.order[0]);
  choices.append(action('Preview opening','Open the countdown in Scenes','layers',()=>{panels.hide();sceneDesk.open(title.id);}),
   action('Camera and mic','Choose cameras and microphones','camera',()=>{panels.hide();showRoom('inputs');}),
   action('Discord','Set up Discord',appAudio.callIcon,appAudio.setup),
   action('Game audio','Capture game audio',appAudio.levelIcon,()=>appAudio.catalog(scene)),
   action('Set up channels','Open destinations','props',()=>{panels.hide();studioHeader.outputs(true);}),
   action('Shortcuts','Keys for other apps','grid',()=>settingsPage.open('shortcuts','apps-on')));
  box.append(node('p','muted','This uses the first five scenes. Starting soon begins again each time you switch to it. Nothing is sent before you press Go live.'),choices);
  panels.utility('show-ready',v.name,box);
 }
 function commands(add){add('Set up a show','Live',open,'streamer wizard intro break scenes setup game');}
 return {poster,startIntro,card,open,commands,prepare,building:()=>building};
})();
