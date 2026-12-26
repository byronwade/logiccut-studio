'use strict';
// Same execution and read-back for fast local commands and structured AI plans.
// Thread state contains compact text, selection IDs and one explicit open question.
const studioCopilot=(()=>{
 let generation=0,reverting=false;
 const local=(reply,meta={})=>({reply,meta,cards:[],engine:'Studio local tools'});
 const sceneNow=()=>state.room==='design'&&sceneDesk.scene()?sceneDesk.scene():current();
 const clean=s=>studioActions.norm(s);
 function projectChanged(){
  if(typeof studioMcp!=='undefined')studioMcp.projectChanged();
  generation++;
  for(const c of conversations){
   c.anchor=c.pending=null;c.records.clear();c.recent=[];
  }
  syncRecent();
 }
 function summary(s,i){
  const {title,alias,kind,locked}=studioActions;
  const k=kind(i),p=i.source.settings||{},b=sceneDesk.box(i);
  const data={id:i.id,source:i.source.id,name:alias(i),kind:k,visible:i.transform.visible,locked:locked(i),
   bounds:[b.x,b.y,b.w,b.h].map(Math.round),rotation:i.transform.rot,order:i.transform.order};
  if(webGraphics.is(i.source)){
   const fields=k==='chat'?['network','messageLimit']:['shape','weight','fontSize','align','layerOpacity','accent','ink','base','radius','backgroundOpacity','seconds','gradient'];
   if(!p.dataLink?.id&&!p.audienceComment)data.text=title(i);
   for(const n of fields)if((n!=='shape'||k==='shape')&&p[n]!=null)data[n]=p[n];
   if(p.dataLink?.id)data.linked=true;
  }
  if(i.source.filters?.length)data.filters=i.source.filters.map(f=>f.name).slice(0,10);
  return data;
 }
 function context(){
  const {alias,kind,target,itemAt}=studioActions;
  const selected=state.context||{},s=sceneNow();
  const canvas=state.studio.scenes.find(g=>g.id===s?.id)||s;
  const items=canvas?.items||[];
  const previous=activeChat.include?activeChat.anchor:null;
  const focus=items.find(i=>i.source.id===selected.id||i.id===selected.id);
  const anchor=previous?.scene===s?.id&&itemAt(previous)?previous:null;
  const dims=roomTools.frame(),list=[...items].sort((i,j)=>Number(j.id===focus?.id)-Number(i.id===focus?.id)||Number(j.id===anchor?.id)-Number(i.id===anchor?.id)||j.transform.order-i.transform.order);
  const info={kind:selected.kind,name:studioActions.text(selected.name),id:selected.kind==='clip'?null:selected.id,region:selected.region,
   protocol:'studio-actions/v1',generation,workspace:state.room,program:current()?.id,preview:state.studio.studio.transitions?.preview,
   recording:!!state.studio.recording?.active,streaming:!!state.streaming,break_active:streamer.breakActive(),focus:focus?target(s,focus):null,
   last_layer:anchor,canvas:{scene:s?.id,name:s?.name,width:dims[0],height:dims[1],count:list.length,layers:list.slice(0,72).map(i=>summary(s,i))},
   scenes:state.studio.scenes.slice(0,85).map(g=>({id:g.id,name:g.name,count:g.items.length,...(g.id!==s?.id?{layers:g.items.slice(0,15).map(i=>[i.id,alias(i),kind(i)])}:{})})),
   sound:liveMics().slice(0,44).map(x=>({name:x.name,id:x.id,kind:x.kind,db:x.audio.volume_db,muted:x.audio.muted,tracks:x.audio.tracks})),
   devices:{cameras:deviceDesk.cameras().slice(0,32).map(d=>d.name),microphones:deviceDesk.microphones().slice(0,32).map(d=>d.name)},
   clip:timeline.description(),controls:[...Object.keys(studioActions.actions()),...studioActions.allowedCommands().map(c=>c.label)],
   styles:{theme:state.settings.appearance.theme,accent:state.settings.appearance.accent,fonts:graphicStyle.fonts,templates:webGraphics.presets.map(p=>p[0])}};
  if(activeChat.include&&activeChat.recent.length)info.previous_exchanges=activeChat.recent.map(turn=>({...turn}));
  if(typeof shotDesk!=='undefined')info.shots=shotDesk.summary();
  info.performance=motionSequence.context();
  info.layerMotion=layerMotion.summary?.(s?.id);
  if(typeof editorDesk!=='undefined')info.movie=editorDesk.context?.();
  return info;
 }
 // The assistant finds layers by ID, so it can do without the names of cameras
 // and microphones and the folders that files are in. Those names go along only
 // when the message is about a camera, a microphone or sound.
 const aboutDevices=new RegExp('\\b(?:'+[
  '(?:face|web)?cam(?:era)?s?','mic(?:rophone)?s?','headsets?','(?:loud)?speakers?','droidcam',
  'audio','sounds?','volume','(?:un)?mut(?:e|es|ed|ing)','loud(?:er)?','quieter','too quiet','my voice','voice (?:level|volume|sounds?|is)',
  '(?:background|room) noise','noise (?:gate|reduction|suppression|removal)',
  '(?:video|input|output|capture|recording) devices?','capture cards?','(?:mic|line|video) inputs?',
  '(?:connect|pair|use) (?:my |the |a )?phone(?! number)','phone (?:as|feed|video)'].join('|')+')\\b','i');
 const plain=/^(?:camera|webcam|microphone|mic|phone|display|screen|monitor|droidcam)(?: *(?:·|#)? *\d+)?$/i;
 // Sources keep a device's name after it is unplugged, so go by what they are.
 function deviceNames(info){
  const cameras=[...info.devices?.cameras||[]],mics=[...info.devices?.microphones||[]],other=new Set();
  for(const x of info.sound||[])if(!x.kind||x.kind==='audio_input'||x.kind==='microphone')mics.push(x.name);else other.add(x.name);
  const add=(name,kind)=>{
   if(kind==='camera')cameras.push(name);
   else if(kind==='audio'&&!other.has(name))mics.push(name);
  };
  for(const i of info.canvas?.layers||[])add(i.name,i.kind);
  for(const s of info.scenes||[])for(const i of s.layers||[])add(i[1],i[2]);
  add(info.name,info.kind);
  // A layer name the person typed over the device name is theirs to share.
  const given=new Set(),live=typeof state==='undefined'?[]:state.studio?.scenes||[];
  for(const i of live.flatMap(s=>s.items)){
   const kind=studioActions.kind(i),alias=studioActions.alias(i);
   if(kind!=='camera'&&kind!=='audio')continue;
   if(alias!==i.source.name)given.add(alias);
   if(kind==='camera'||i.source.kind==='audio_input')add(i.source.name,kind);
  }
  const real=list=>[...new Set(list)].filter(n=>typeof n==='string'&&n.trim()&&!plain.test(n.trim())&&!given.has(n));
  return {cameras:real(cameras),mics:real(mics)};
 }
 // Only a file's own name is sent. A folder, or a path that ends in one, is not.
 const drive='(?:\\\\\\\\\\?\\\\)?\\b[a-z]:[\\\\/]',share='\\\\\\\\',posix='(?<![\\w.:/-])(?:file://)?(?:/(?:users|home|volumes|mnt|media|root|private|tmp|var)|~)/';
 const pathText=new RegExp('(?:'+drive+'|'+share+'|'+posix+')(?:(?!\\b[a-z]:[\\\\/])[^:*?"<>|\\r\\n])*(?:\\?\\\\(?:(?!\\b[a-z]:[\\\\/])[^:*?"<>|\\r\\n])*)?|(?:%5c|%2f)(?:users|home)(?:%5c|%2f)[^\\s"&]+','gi');
 const noFolders=v=>v.replace(pathText,path=>{
  const end=path.length-path.trimEnd().length,last=path.trimEnd().split(/[\\/]+/).at(-1);
  const home=/(?:^|[\\/])(?:users|home|documents and settings)[\\/]+[^\\/]*$/i.test(path);
  return (!home&&/\.[a-z0-9]{2,5}(?![a-z0-9])/i.test(last)?last:'a folder')+(end?path.slice(-end):'');
 });
 function outgoing(info,prompt){
  const copy=structuredClone(info),names=new Map();
  const {cameras,mics}=deviceNames(info),said=String(prompt).toLowerCase();
  if(!aboutDevices.test(prompt)&&![...cameras,...mics].some(n=>said.includes(n.toLowerCase()))){
   delete copy.devices;
   for(const [kind,list] of [['Camera',cameras],['Microphone',mics]])
    list.forEach((n,i)=>{if(!names.has(n.toLowerCase()))names.set(n.toLowerCase(),kind+' '+(i+1));});
  }
  // Inside a sentence, a very short name could be part of ordinary words.
  const words=[...names.keys()].filter(n=>n.length>3).sort((a,b)=>b.length-a.length).map(n=>n.replace(/[.*+?^${}()|[\]\\]/g,'\\$&'));
  const inside=words.length?new RegExp('(?<![\\p{L}\\p{N}])(?:'+words.join('|')+')(?![\\p{L}\\p{N}])','giu'):null;
  const hide=v=>names.get(v.toLowerCase())||(inside?v.replace(inside,n=>names.get(n.toLowerCase())||'Device'):v);
  const clean=v=>{
   if(typeof v==='string')return noFolders(hide(v));
   if(Array.isArray(v))return v.map(clean);
   if(v&&typeof v==='object')return Object.fromEntries(Object.entries(v).map(([k,x])=>[/^\w+$/.test(k)?k:clean(k),clean(x)]));
   return v;
  };
  return clean(copy);
 }
 async function reveal(ref){
  const item=studioActions.itemAt(ref);if(!item)throw Error('This layer is no longer in the project.');
  await sceneDesk.open(ref.scene,item.id);
  if(!item.transform.visible)toast('Selected hidden layer · '+item.source.name);
 }
 async function undo(id){
  if(reverting)throw Error('The previous change is still finishing.');
  const record=activeChat.records.get(id);
  if(!record||record.ctx.generation!==generation)throw Error('This change belongs to an earlier project or conversation.');
  if(streamer.breakActive())throw Error('Return from break first.');
  const back=!record.undone,steps=back?[...record.steps].reverse():[...record.steps],done=[];
  reverting=true;
  try{
   await webGraphics.drain();await studioActions.refresh();
   for(const step of steps){
    if(record.ctx.generation!==generation)throw Error('The project changed.');
    await step.undo(back);done.push(step);
   }
   record.undone=back;chatUI.toggleUndo(id,back);
   activeChat.anchor=activeChat.include&&studioActions.itemAt(record.ref)?record.ref:null;
   activeChat.pending=null;
   if(activeChat.include)chatUI.remember(back?'Undo this change':'Redo this change',(back?'Undid ':'Restored ')+record.steps.map(v=>v.label).join(', ')+'.');
   toast(back?'Change undone':'Change restored');
  }catch(e){
   for(const step of done.reverse())try{await step.undo(!back);}catch{throw Error('Only part of the change could be reversed. Check the layers and project versions.');}
   throw e;
  }finally{reverting=false;}
 }
 function recent(redo){
  return [...activeChat.records].reverse().find(([,r])=>!!r.undone===redo);
 }
 function ask(kind,question,plan,items=[]){
  activeChat.pending={kind,plan,items,generation};
  return local(question,{options:items.map(({title,swatch})=>({title,swatch}))});
 }
 function colorQuestion(layer,key='ink',question='What color should the text be?'){
  return ask('color',question,[{tool:'layer',op:'style',layer:layer.id,key,visible:true}],['Black','White','Amber','Blue','Mint'].map(title=>({title,swatch:studioActions.color(title)})));
 }
 function writeOptions(out){
  if(!out?.reply||!out.reply.trim().endsWith('?')||out.meta?.options?.length)return out;
  const q=out.reply.split('?').at(-2).trim();
  if(/\b(?:what|which)\s+colou?r\b/i.test(q))out.meta={...out.meta,options:['Black','White','Amber','Blue','Mint'].map(title=>({title,swatch:studioActions.color(title)}))};
  else if(/(?:^|[.!\n]\s*)(?:should i|shall i|would you like|do you want|want me to|is that|can i)\b/i.test(q)){
   out.meta={...out.meta,options:[{title:'Yes'},{title:'No'}]};
  }
  return out;
 }
 async function execute(plan,ctx,engine='Studio local tools'){
  if(!Array.isArray(plan)||plan.length>12||!plan.length)throw Error('Choose up to twelve actions.');
  if(projectDesk.loading()||reverting||ctx.generation!==generation)throw Error('The project changed. Try again in the current scene.');
  if(sceneDesk.busy())throw Error('Finish moving the layer first.');
  if(panels.current()==='graphic')panels.hide(false);
  await webGraphics.drain();
  const run={ctx,steps:[],undone:false};
  const answers=[];activeChat.pending=null;
  let failure;
  for(const [index,action] of plan.entries()){
   if(ctx.generation!==generation||ctx.program!==current()?.id){
    failure='Program or the project changed. I stopped before editing another shot.';break;
   }
   try{
    const reply=await studioActions.dispatch(action,run);
    if(reply)answers.push(reply);
   }catch(e){
    if(e.candidates&&index===0&&!run.steps.length)return ask('choose',e.message,plan,e.candidates);
    failure=e.message||String(e);break;
   }
  }
  const meta=run.meta={};
  if(run.ref){
   if(activeChat.include)activeChat.anchor=run.ref;
   meta.target=run.ref;
   if(studioActions.itemAt(run.ref)){
    const s=sceneDesk.scene();
    if(state.room==='design'&&s?.id===run.ref.scene){
     await sceneDesk.reconcile();
     const i=sceneDesk.scene()?.items.find(v=>v.id===run.ref.id);
     if(i)sceneDesk.choose(i);
    }else if(current()?.id===run.ref.scene){
     const item=studioActions.itemAt(run.ref);selectContext(studioActions.kind(item),run.ref.name,item.source.id);
    }
   }
  }
  if(run.steps.length&&run.steps.every(st=>st.undo)){
   meta.record=chatUI.id();activeChat.records.set(meta.record,run);
   while(activeChat.records.size>40)activeChat.records.delete(activeChat.records.keys().next().value);
  }
  const cards=run.steps.map(st=>({id:chatUI.id(),label:st.label,detail:st.detail,status:'done'}));
  if(failure){
   if(cards.length)cards.push({id:chatUI.id(),label:'Stopped',detail:failure,status:'error'});
   answers.push(failure);
  }
  if(run.note)answers.push(run.note);
  return {engine,cards,meta,reply:answers.join('\n')||'No changes were needed.'};
 }
 function resolveAnswer(text,ctx){
  const pending=activeChat.pending;
  if(!pending||pending.generation!==generation)return null;
  const {kind,plan,items}=pending,q=clean(text);
  if(/^(?:no|nope|cancel|never mind|nevermind|forget it|stop|leave it|dont)$/.test(q)){
   activeChat.pending=null;return local('Left it as it was.');
  }
  if(kind==='color'){
   const c=studioActions.extract(text);
   if(c&&q.split(' ').length<=5&&/^(?:make (?:it|the text) |use |try |in |go with )?(?:#[0-9a-f]{3,6}|[a-z]+)(?: please| thanks| is fine)?$/i.test(q)){
    const {key,...a}=plan[0];
    return execute([{...a,[key]:c,colorName:Object.keys(studioActions.colors).find(k=>studioActions.colors[k]===c)||c}],ctx);
   }
  }
  if(kind==='choose'){
   const pick=items.find(i=>clean(i.title)===q)||items[Number(q)-1];
   if(pick)return execute([{...plan[0],layer:pick.id},...plan.slice(1)],ctx);
  }
  if(kind==='confirm'&&/^(?:yes|yeah|yep|ok|okay|sure|go ahead|do it|correct|right|absolutely|please)(?: please| do it| go ahead| thanks)?$/.test(q))return execute(plan,ctx);
  activeChat.pending=null;return null;
 }
 function parse(raw,ctx){
  const {color,extract,norm}=studioActions;
  const q=norm(raw),a=raw.trim();
  const program=/\b(?:on air|live ?stream|stream|program(?: picture)?|live picture)$/i.test(q);
  const strip=s=>s.replace(/\s+(?:on|from|form|into|to|in|off|out of)(?: the| my)? (?:program(?: picture)?|live ?stream|live picture|stream|scene|picture|canvas)$/i,'').trim();
  const base=strip(a),l=norm(base),scoped=program?{scene:ctx.program}:{};
  const layer=(op,ref,fields={})=>({tool:'layer',op,layer:ref||'selected',...scoped,...fields});
  const add=(template,fields={})=>({tool:'graphic',template,...scoped,...fields});
  let m;
  if(/^(?:add|put|show|place|display|insert|build|create|make|give me)\b/.test(l)&&/\b(?:chat ?box|chat overlay|chat window|stream chat|streamer chat|live chat|audience chat|twitch chat|youtube chat|kick chat)\b/.test(l)&&!/\b(?:browser|url|widget|embed|custom)\b/.test(l)){
   const network=l.match(/\b(twitch|kick|youtube)\b/)?.[1]||'auto',g=studioActions.scene(scoped.scene,ctx);
   const old=g.items.filter(i=>studioActions.kind(i)==='chat'&&i.source.settings.network===network);
   if(old.length===1&&!old[0].transform.visible)return layer('show',old[0].id);
   if(old.length===1&&!/\b(?:another|second|new)\b/.test(l)&&!ctx.region)return {reply:'There’s already a chat box in '+g.name+'. Choose a message in **Channels** and select **Add to chat**.',meta:{target:studioActions.target(g,old[0])}};
   return add('chat',{network,at:ctx.region?'here':l.match(/\b(?:top|bottom) (?:left|right)\b/)?.[0]});
  }
  if((m=base.match(/^(?:hide|remove|turn off|take off|make invisible|show|bring back|unhide|lock|unlock|select|focus(?: on)?)\s+(?:the |my )?(.+)$/i))&&!/^(?:show (?:me|inputs|scenes|cameras|devices|settings|outputs|chat|live|all|active|projects)|hide (?:menu|sidebar|chat)$)/.test(l)){
   const ref=m[1].replace(/\s+(?:layer|source)$/i,'').trim();
   if(!/\b(?:and|except|every|all|green screen|greenscreen|blue screen|noise gate|compressor|limiter)\b/i.test(ref)){
    const k=l.split(' ')[0],op=['show','bring','unhide'].includes(k)?'show':['lock','unlock'].includes(k)?k:['focus','select'].includes(k)?'select':'hide';
    if(/^(?:lock|unlock|select|focus)/.test(l)||/box|shape|chat|label|(?:lower )?third|camera|title|text|name|it$/.test(l)||ctx.canvas.layers.some(i=>[norm(i.name),norm(i.text)].includes(norm(ref))))return layer(op,ref);
   }
  }
  if((m=base.match(/^(?:add|make|create|insert|put|place|give me|give us|show)(?: a| an| another| new)?\s+(?:(#[\da-f]{3,6}|\w+)\s+)?(?:box|rectangle|square|name ?tag|name ?plate|label|banner|card|lower third)(?: here)?\s+(?:(?:with|that has|containing|saying|reading|called|for|that says|labelled|labeled|with the words?)\s+)?(?:(?:the )?(?:name|words|text|label)(?: of| is)?\s+)?(.+)$/i))){
   const name=m[2].replace(/\s+(?:(?:in|inside|on|over) (?:it|itr|the box)|here|please)$/i,'').replace(/^["“']|["”']$/g,'').trim();
   if(name&&!/^(?:here|on|in|with|for|right|left|under|above|beneath|next to|at|behind|and|to|below|from|that|of|bottom|top|around|like)(?: |$)/i.test(name)&&!/(?: and | with | in (?:black|white|red|blue|the)|\bfont\b)/i.test(name)&&name.length<=110){
    if(m[1]&&!color(m[1]))return null;
    return add(/lower third/.test(l)?'lower':'shape',{text:name,subtitle:'',fill:color(m[1])||undefined,at:'here'});
   }
  }
  if((m=base.match(/^(?:add|place|insert|put|make|create)(?: a| an| new)?\s+(?:(#[\da-f]{3,6}|\w+)\s+)?(shape|box|rectangle|square|circle|ellipse|triangle|star|arrow|diamond)(?: here)?$/i))){
   const shape=({box:'Rectangle',rectangle:'Rectangle',square:'Rectangle',shape:'Rectangle',circle:'Ellipse',ellipse:'Ellipse',triangle:'Triangle',diamond:'Diamond',star:'Star',arrow:'Arrow'})[m[2].toLowerCase()];
   const fill=color(m[1])||undefined;
   if(m[1]&&!fill)return null;
   return add('shape',{shape,fill,...(/circle|square/.test(l)?{width:340,height:340}:{}),at:'here'});
  }
  if((m=base.match(/^(?:add a |add |make a |new |put |insert )?(text|title|lower third|badge|heading)(?: (?:saying|that says|here|with|reading))?\s+["“]([^"”]{1,200})["”](?: here)?$/i)))return add(({heading:'title',title:'title','lower third':'lower',badge:'badge'})[m[1].toLowerCase()]||'plain',{text:m[2],subtitle:''});
  if((m=base.match(/^(?:change|set|edit|update|replace)\s+(?:the )?(?:text (?:on|of|in) )?(.+?) (?:to|with) ["“]([^"”]{1,200})["”]$/i)))return layer('label',m[1],{text:m[2]});
  if((m=base.match(/^(?:put|write|place|add|center)\s+(?:the (?:name|text) )?["“]?(.+?)["”]?\s+(?:over|in|on|inside|on top of)\s+(?:that |this |the )?(.+?(?:box|rectangle|shape)|box|rectangle|shape)$/i)))return layer('label',m[2],{text:m[1],align:'center',visible:true,ink:extract(m[1])||undefined});
  if((m=base.match(/^(?:change|make|set|turn|paint|color|colour)\s+(?:the |my )?(.+?)(?: color| colour)?(?: to| into)?\s+(#[0-9a-f]{3,6}|\w+)$/i))&&color(m[2])){
   const part=norm(m[1]),field=/\b(fill|box|background|shape|rectangle)\b/.test(part)&&!/\b(text|label|name)\b/.test(part)?'fill':'ink';
   const key=part.replace(/\s+(?:fill|background|color|colour)$/,'');
   return layer('style',/^(?:it|its|this|fill|background|text|name|label)$/.test(key)?'selected':key,{[field]:color(m[2]),colorName:m[2].toLowerCase()});
  }
  if(color(l)&&(ctx.focus||ctx.last_layer)){
   const ref=ctx.focus||ctx.last_layer,last=ctx.last_layer;
   const field=ref.id===last?.id?last.role:ref.role;
   return layer('style',ref.id,{[field==='fill'?'fill':'ink']:color(l),colorName:l});
  }
  if((m=base.match(/^(?:move|put|place|send|shift)\s+(?:the )?(.+?)\s+(?:to |in |at )?(?:the )?((?:top|bottom|center)(?:[ -](?:left|right|center))?|left|right|centre|full screen|pip|picture in picture)(?: corner)?$/i)))return layer('move',m[1],{at:norm(m[2])});
  if((m=l.match(/^(?:move|nudge|shift) (.+?) (?:by )?(\d{1,4})(?: ?px| pixels?)? (?:to the )?(left|right|up|down)$/i))||(m=l.match(/^(?:move|nudge|shift) (.+?) (left|right|up|down)(?: by)? (\d{1,4})(?: ?px| pixels?)?$/i))){
   const dir=isNaN(Number(m[2]))?m[2]:m[3],n=Number(m[dir===m[2]?3:2]);
   return layer('move',m[1],{dx:dir==='left'?-n:dir==='right'?n:0,dy:dir==='up'?-n:dir==='down'?n:0});
  }
  if((m=l.match(/^(?:resize|scale|make) (.+?) (?:by |to )?(?:(\d{1,3})% ?)?(smaller|larger|bigger|wider|taller)?$/))&&(m[2]||m[3])){
   const scale=Number(m[2]||15)/100;
   if(!['wider','taller'].includes(m[3]))return layer('move',m[1],{scale:m[3]?m[3]==='smaller'?1-scale:1+scale:scale});
  }
  if((m=base.match(/^rotate (.+?) (?:by )?(-?\d{1,3})(?: ?°| degrees?)?$/i)))return layer('move',m[1],{rotate:Number(m[2])});
  if((m=l.match(/^(?:move|send|bring) (.+?) (?:to )?(?:the )?(front|back)$/)))return layer(m[2],m[1]);
  if((m=l.match(/^(?:center|centre) (.+)$/)))return layer('move',m[1],{at:'center'});
  if((m=l.match(/^(?:give|set|make|round) (.+?) (?:the |a )?(?:corner radius|rounded corners|radius|corners)(?: of| to)?(?: (\d{1,3})(?:px)?)?$/)))return layer('style',m[1],{radius:Number(m[2]||26)});
  if((m=base.match(/^(?:add|create|make)(?: a| new| a new)? scene(?: named| called| for)?\s+["“]?([^"”]+)["”]?$/i)))return {tool:'scene',op:'create',name:m[1]};
  if((m=base.match(/^(?:duplicate|copy) (?:this |the |current )?scene (?:as |to )?["“]?([^"”]+)["”]?$/i)))return {tool:'scene',op:'duplicate',name:m[1]};
  if((m=base.match(/^(?:open|edit) scene (.+)$/i)))return {tool:'scene',op:'edit',name:m[1]};
  if((m=base.match(/^(?:nest|insert) scene (.+)$/i)))return {tool:'scene',op:'nest',name:m[1]};
  if((m=base.match(/^(?:mute|unmute) (?:the |my )?(.+)$/i))&&!/^all\b/i.test(m[1]))return {tool:'audio',layer:m[1],muted:l.startsWith('mute')};
  if((m=base.match(/^(?:set|turn|raise|lower) (?:the |my )?(.+?)(?: volume| level)?(?: down| up)? (to|by) (-?\d+(?:\.\d+)?) ?db$/i)))return {tool:'audio',layer:m[1],[norm(m[2])==='by'?'relative':'db']:Number(m[3])*(l.startsWith('lower')||l.includes(' down ')?-1:1)};
  if((m=l.match(/^(?:trim|select|mark|set range|keep)(?: the clip)?(?: from)? (\d+) ?(?:s|seconds?)? (?:to|through|until|and) (\d+) ?(?:s|seconds?)?$/)))return {tool:'clip',op:'range',start:Number(m[1]),end:Number(m[2])};
  if((m=base.match(/^(?:set|change) (?:the )?(exposure|saturation|temperature|contrast|tint)(?: (?:on|of|for) (.+?))? to ([+-]?\d+(?:\.\d+)?)(%)?$/i)))return {tool:'grade',layer:m[2]||'selected',[norm(m[1])]:Number(m[3])/(m[4]?100:1)};
  if((m=base.match(/^(?:enable|add|turn on|remove|disable|turn off|apply) (?:the |a )?(green screen|greenscreen|blue screen|noise reduction|noise suppression|compressor|limiter|expander|noise gate|sharpening)(?: (?:to|for|on|from) (.+))?$/i))){
   const kind=({'green screen':'green',greenscreen:'green','blue screen':'blue','noise reduction':'denoise','noise suppression':'denoise',expander:'gate','noise gate':'gate',sharpening:'sharpen'})[norm(m[1])]||norm(m[1]);
   return {tool:'effect',kind,enabled:!/^(?:remove|disable|turn off)/.test(l),layer:m[2]||(['compressor','gate','denoise','limiter'].includes(kind)?'mic':'selected')};
  }
  if((m=base.match(/^(switch|change|set|add) (?:my |the )?(camera|mic|microphone)(?: to)? (.+)$/i))){
   const kind=norm(m[2])==='camera'?'camera':'microphone',list=ctx.devices[kind+'s'];
   const hit=list.filter(v=>norm(v)===norm(m[3])||norm(v).includes(norm(m[3])));
   const selected=hit.length===1?hit[0]:list[Number(m[3])-1];
   return {tool:'input',kind,name:selected||m[3],op:norm(m[1])==='add'?'add':'switch'};
  }
  if((m=l.match(/^(?:use|switch to|set|turn on|enable) (?:the )?(dark|light|obsidian)(?: theme| mode)?$/)))return {tool:'appearance',theme:m[1]};
  if((m=l.match(/^(dock|float) (?:the |this )?(?:assistant|chat)$/)))return {tool:'appearance',chatMode:m[1]};
  if((m=l.match(/^(?:open|show|go to|take me to|switch to|bring up|view) (?:the |my )?(.+?)(?: controls| tool| panel| page| room)?$/))){
   const key=({camera:'cameras','camera picker':'cameras',mic:'microphones',mics:'microphones',microphone:'microphones','camera wall':'multiview','soundboard':'sounds','active sources':'active','all sources':'active','all scenes':'overview','stream settings':'outputs','clip editor':'edit','preferences':'settings','color grading':'color','audio mixer':'audio'})[m[1]]||m[1];
   if(!['break','resume','broadcast'].includes(key)&&(Object.hasOwn(studioActions.actions(),key)||ctx.controls.some(name=>norm(name)===key)))return {tool:'open',name:key};
  }
  if(['break','take a break','show break screen','go to break','end break','return from break'].includes(l))return {tool:'open',name:/end|return/.test(l)?'resume':'break'};
  return null;
 }
 async function prompt(raw,ctx){
  const a=String(raw).trim().replace(/^(?:(?:hey )?(?:logiccut|studio)[ ,]+)?(?:(?:please|(?:will|can|would|could) you(?: please)?|you (?:could|can|should)|i(?: would like| want) you to|let[’']?s)\s+)*/i,'')
   .replace(/\s+(?:wity?h|witth|wiht|wih|wtih|wihth)\s+/ig,' with ').replace(/\s+(?:scean|sceen|sceanes|scen)(?=\b)/ig,' scene')
   .replace(/\s+form the live /ig,' from the live ').replace(/[.!?]+$/,'').trim();
  if(!a||a.length>900||/^\//.test(a)||/[\r\n]/.test(a))return null;
  const q=clean(a),answer=resolveAnswer(a,ctx);
  if(answer)return answer;
  const set=await setBuilder.prompt(a);if(set)return set;
  if(ctx.performance||/\b(?:robot|puppet|character|motion sequence|rig|animation|model|animate)\b/.test(q)){
   const direction=await motionSequence.prompt(a,ctx);if(direction)return direction;
  }
  const track=await layerMotion.prompt(a,ctx);if(track)return track;
  if(/^(?:please )?(undo|redo)(?: it| this| that| the last change| last edit| last change)?$/.test(q)){
   const redo=q.startsWith('redo'),entry=recent(redo);
   if(!entry)return local(redo?'There isn’t a chat edit to redo.':'There isn’t a reversible chat edit in this conversation.');
   await undo(entry[0]);return local(redo?'Restored the change.':'Undid the change.');
  }
  if(!ctx.canvas?.scene)return null;
  const {find,scene,itemAt,title,kind,extract}=studioActions;
  const s=scene(null,ctx);
  if(/\b(?:cant|dont|cannot|can not|still dont) see\b|\b(?:invisible|not showing|not visible)\b/.test(q)&&/\b(?:text|name|label|box|it|colou?r|lettering)\b/.test(q)){
   const matches=s.items.filter(i=>title(i)&&q.includes(clean(title(i)))&&webGraphics.is(i.source));
   const hit=matches.length===1?matches[0]:itemAt(ctx.focus)||itemAt(ctx.last_layer);
   if(hit&&title(hit)&&!['chat','clock','timer'].includes(kind(hit))){
    const c=extract(a);
    if(/\bcolou?r\b/.test(q)&&!c)return colorQuestion(hit,'ink','Which color should I use for “'+title(hit)+'”?');
    const settings=hit.source.settings;
    return execute([{tool:'layer',op:'style',layer:hit.id,visible:true,opacity:100,order:'front',ink:c||studioActions.contrast(kind(hit)==='shape'?settings.accent:settings.base)}],ctx);
   }
  }
  let m;
  if((m=a.match(/^(?:(?:edit|change|set|update|adjust) )?(?:the |its )?(?:(text|label|font|type|fill|background|box) )?colou?r(?: of (.+))?$/i))){
   const i=m[2]?find(s,m[2],ctx):itemAt(ctx.focus)||itemAt(ctx.last_layer);
   if(i&&webGraphics.is(i.source)){
    const fill=/fill|background|box/i.test(m[1]||'')||!title(i)&&!m[1];
    return colorQuestion(i,fill?'fill':'ink',fill?'Which fill color?':'What color should “'+title(i)+'” be?');
   }
  }
  if((m=a.match(/^(?:the )?(?:["“]?(.{1,96}?)["”]? )?(?:text|name|label|words?) (?:over|on top of|on|in|inside) (?:the |that |this )?(box|shape|rectangle)$/i))){
   const label=m[1]?.replace(/^the\s+/i,'');
   const boxes=s.items.filter(i=>kind(i)==='shape'&&i.transform.visible);
   const matching=boxes.filter(i=>label&&clean(title(i))===clean(label));
   const hit=matching.length===1?matching[0]:boxes.find(i=>i.id===ctx.last_layer?.id)||boxes.find(i=>i.id===ctx.focus?.id)||(boxes.length===1?boxes[0]:null);
   if(hit&&(label||title(hit))){
    const name=clean(label)===clean(title(hit))?title(hit):label||title(hit);
    const ink=hit.source.settings.ink||'#111113';
    return ask('confirm','Center “'+name+'” inside '+studioActions.alias(hit)+'?',[{tool:'layer',op:'label',layer:hit.id,text:name,ink,align:'center',visible:true,opacity:100,order:'front'}],[{title:'Yes'},{title:'No'}]);
   }
  }
  if(/^(?:yes|yeah|yep|sure|ok|okay|do it|please|go ahead)$/.test(q)&&activeChat.include){
   const previous=activeChat.recent.at(-1)?.assistant||'';
   if((m=previous.match(/(?:center|place|put|add)\s+["“]([^"”]{1,130})["”]\s+(?:centered )?(?:on top of|in|inside|on|over)\s+(?:the )?(?:existing )?(?:box|shape|rectangle)\?/i))){
    const label=m[1],boxes=s.items.filter(i=>kind(i)==='shape'&&i.transform.visible),hit=boxes.find(i=>clean(title(i))===clean(label))||(boxes.length===1?boxes[0]:null);
    if(hit){
     const request=activeChat.recent.slice(-4).reverse().find(t=>studioActions.color(clean(t.user)));
     return execute([{tool:'layer',op:'label',layer:hit.id,text:label,align:'center',visible:true,ink:request?studioActions.color(clean(request.user)):undefined,order:'front'}],ctx);
    }
   }
  }
  // Keep names intact. A request outside the deterministic grammar falls
  // through as one intact prompt to the model, never a half-executed edit.
  const pieces=/["“”]/.test(a)?[a]:a.split(/(?:[,;]\s*|\s+(?:and )?then\s+|\s+and\s+)(?=(?:also )?(?:add|change|make|put|move|resize|rotate|set|turn|hide|show|center|lower|raise|mute|unmute|edit|open|give)\s)/i);
  const plan=pieces.map(v=>parse(v.replace(/^also /i,''),ctx));
  if(plan.length===1&&plan[0]?.reply)return local(plan[0].reply,plan[0].meta);
  if(plan.every(a=>a?.tool))return execute(plan,ctx);
  if(typeof shotDesk!=='undefined'){const shot=await shotDesk.prompt?.(a,ctx);if(shot)return shot;}
  return null;
 }
 async function finish(v,ctx,prompt){
  if(ctx.performance&&v.actions?.length===1&&v.actions[0].tool==='shot'&&v.actions[0].op==='draft'&&
    !/\b(?:another|new|second) (?:2d |3d )?(?:model|character|actor|animation|robot)\b/i.test(prompt)){
   return motionSequence.accept(v,ctx);
  }
  if(v.actions?.length===1&&v.actions[0].tool==='history'){
   const redo=v.actions[0].op==='redo',r=recent(redo);if(!r)return local('There is no matching chat edit.');
   await undo(r[0]);return local(redo?'Restored the change.':'Undid the change.');
  }
  if(v.actions?.length)return execute(v.actions,ctx,v.engine);
  const bad=v.cards?.find(c=>c.status==='error');
  if(bad)return {...v,reply:bad.result?.error||'That change didn’t go through.',meta:{}};
  if(v.cards?.length){
   await studioActions.refresh();
   const card=v.cards.at(-1);
   const i=card.result?.source?.id||card.result?.id||card.arguments?.source;
   const s=sceneNow(),target=s.items.find(item=>[item.id,item.source.id,item.source.name].includes(i));
   if(target&&activeChat.include)activeChat.anchor=studioActions.target(s,target);
   webGraphics.synchronize();
  }
  if(v.reply&&/sign in to chatgpt/i.test(v.reply))return v;
  return writeOptions(v);
 }
 return {outgoing,context,execute,prompt,finish,undo,reveal,projectChanged};
})();
