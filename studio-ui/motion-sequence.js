'use strict';
// A single draft feeds the transport, pose table and render. No render is
// queued while typing, scrubbing, directing or accepting a model proposal.
const motionSequence=(()=>{
 const S=motionScore, cp=structuredClone;
 let currentDesk=null, generation=0, takes=[], clips=[];
 const names={body:'Actions',gesture:'Gesture',keys:'Pose',reach:'Hands',face:'Face',track:'Camera'};
 const icons={
  motion:'M12 2 3 12l9 10 9-10zM7 12h10',
  key:'m12 4 8 8-8 8-8-8Z', cut:'M5 5l14 14M5 19l14-14M3 4a2 2 0 1 1 4 0 2 2 0 1 1-4 0M3 20a2 2 0 1 1 4 0 2 2 0 1 1-4 0',
  fit:'M4 4v16M20 4v16M8 12h8m-5-3-3 3 3 3m2-6 3 3-3 3',
  send:'M12 19V5m-7 7 7-7 7 7',more:'M4 12a1 1 0 1 0 2 0 1 1 0 1 0-2 0M11 12a1 1 0 1 0 2 0 1 1 0 1 0-2 0M18 12a1 1 0 1 0 2 0 1 1 0 1 0-2 0',
  add:'M5 12h14M12 5v14',minus:'M5 12h14',snap:'M5 4v10a7 7 0 0 0 14 0V4h-4v10a3 3 0 0 1-6 0V4zM5 8h4m6 0h4',
  library:'M4 5v14M9 5v14M13 6l4-1 3 13-4 1z',edit:'M4 8h8m4 0h4M4 16h3m4 0h9M12 5h4v6h-4zM7 13h4v6H7z',
  right:'M4 12h16m-7-7 7 7-7 7',left:'M20 12H4m7-7-7 7 7 7',save:'M6 3h12v18l-6-4-6 4z'
 };
 const scene=id=>state.studio?.scenes?.find(s=>s.id===id);
 const selectedScene=()=>state.room==='design'&&sceneDesk.scene()?sceneDesk.scene():current();
 const local=reply=>({reply,meta:{},cards:[],engine:'Studio local tools'});
 const buttonFor=(text,hint,path,handler,classes='')=>roomTools.action(text,hint,icons[path]||path,handler,classes);
 const set=(el,label)=>{el.setAttribute('aria-label',label);el.title=label;return el;};
 const stamp=()=>new Date().toISOString();
 const text=(value,max=64)=>String(value||'').trim().slice(0,max);
 const rig=v=>['rig2d','rig3d'].includes(v?.subject);
 const validDocument=v=>rig(v)||v?.subject==='objects'&&!!(v.objects?.length||v.actors?.length);
 const readOnly=()=>{
  const safe={...context()};for(const k of ['scene','layer','prior','name'])delete safe[k];
  return {protocol:'studio-actions/v1',workspace:'animation',performance:safe};
 };
 function context(){
  const m=currentDesk;
  if(!m||!m.visible())return null;
  const v=S.material(m.h.read());
  return {...m.h.source(),performer:m.h.actorNo?.()??-1,selected:m.selected(),frame:m.h.getFrame(),name:text(v.name),subject:v.subject,fps:v.fps,
   sequence:v.sequence,seconds:v.seconds,keys:v.keys,reach:v.reach,face:v.face,track:v.track,cameraMove:v.camera,lens:v.lens};
 }
 function serial(v){return JSON.stringify(v);}
 function serialize(){
  if(currentDesk?.railVisible?.())currentDesk.rememberFrame();
  return cp({v:1,clips,takes});
 }
 function restore(d){
  generation++;currentDesk=null;clips=[];takes=[];
  if(d?.v!==1)return;
  if(Array.isArray(d.takes))takes=d.takes.filter(t=>t&&typeof t.id==='string'&&typeof t.scene==='string'&&validDocument(t.value)).slice(0,24).map(v=>cp(v));
  if(Array.isArray(d.clips))clips=d.clips.filter(t=>t&&typeof t.id==='string'&&typeof t.name==='string'&&Array.isArray(t.value?.sequence)).slice(0,32).map(v=>cp(v));
 }
 async function checked(v){
  if(rig(v))S.validate(v);else if(!validDocument(v))throw Error('Select a valid character or set.');
  if(native)await native('studio_shot',{action:'validate',args:{recipe:v}});
  return v;
 }
 function recentFor(s,i){
  return takes.find(t=>t.scene===s.name&&t.layer===(i?.source?.name||null));
 }
 async function open(s=selectedScene(),i=null,take=null,options={}){
  if(!s)throw Error('Choose a scene for the performance.');
  if(take){
   if(take.scene!==s.name||take.layer!==(i?.source?.name||null))throw Error('This performance belongs to another scene or layer.');
   const gen=generation;
   await checked(take.value);
   if(gen!==generation||!scene(s.id))throw Error('The project changed while opening this performance.');
   return shotDesk.open(s,i,{...options,prior:take.prior,draft:cp(take.value),saved:cp(take)});
  }
  return shotDesk.open(s,i,options);
 }
 async function resume(s=selectedScene(),i=null){
  const row=s&&recentFor(s,i);
  if(!row)throw Error('No saved performance for this scene.');
  return open(s,i,row);
 }
 async function prompt(raw,ctx){
  const q=S.clean(raw);
  const active=currentDesk?.visible();
  if(currentDesk?.objectActive?.()&&currentDesk.placement.accepts(raw))return currentDesk.placementPrompt(raw,false);
  const explicit=/\b(?:model|robot|character|actor|puppet|avatar|kite|animation|animate|rig|rigged|motion sequence|performance)\b/.test(q);
  const action=S.promptPattern(q);
  const revision=/\b(?:swap|retime|remove|shorter|longer|slower|repeat|faster|softer|gentler|speed|stretch|reduce|smoother|bigger|stronger|double|hand|action \d+|last \d+|frames?|seconds?)\b/.test(q);
  if(!active&&!explicit&&!/^(?:walk|wave|bow|jump|clap|nod|run|dance|spin)\b.+\b(?:then|followed by)\b/.test(q))return null;
  if(/\b(?:stream|layer (?:up|down)|source|microphone|screen capture|webcam|hotkey|recording|clip speed|live chat)\b/.test(q))return null;
  if(active&&/^(?:undo|redo)(?: that| last (?:animation|movement|motion|action|edit))?$/.test(q)){
   const now=serial(currentDesk.h.read());currentDesk.h.revert(q.startsWith('undo'));
   return local(now===serial(currentDesk.h.read())?'No further changes in this take.':(q.startsWith('undo')?'Undid':'Redid')+' the last animation change.');
  }
  if(!action&&!(active&&revision))return null;
  if(!active&&/^(?:add|make|create|preview|render|draft) (?:a |an )?(?:new )?(?:waving|walking|spinning|jumping) (?:2d|3d|blender) (?:robot|character|animation)\b/.test(q))return null;
  if(active){
   if(/\b(?:show me how|what if|can i|could i|why|what would|is it|do you think|describe|explain|is there|would it)\b/.test(q))return null;
   if(/\b(?:for|on|to|of) (?:the )?(?:movie|title|microphone|output|scene|project|layer|text|overlay)\b/.test(q))return null;
   if(/\b(?:a |another |new )(?:2d |3d )?(?:character|robot|model)\b/.test(q)&&/\b(?:new|another)\b/.test(q)){
    const sceneId=currentDesk.h.source().scene,s=scene(sceneId);if(!s)return null;
    return open(s,null,null,{draft:{subject:/\b2d\b/.test(q)?'rig2d':'rig3d'},prompt:raw});
   }
   return currentDesk.prompt(raw,false);
  }
  const s=scene(ctx?.canvas?.scene)||selectedScene();
  if(!s||!native)return null;
  const files=s.items.filter(i=>i.source.kind==='media');
  const file=files.find(i=>i.id===ctx?.focus?.item||i.id===ctx?.focus?.id||i.source.id===ctx?.focus?.source)||files.find(i=>q.includes(i.source.name.toLowerCase()));
  const gen=generation;
  let linked=null,actor=null;
  if(files.length){
   const jobs=await native('studio_shot',{action:'library',args:{}});
   const canon=t=>String(t||'').replaceAll('\\','/').toLowerCase();
   const matches=files.map(i=>[i,jobs.find(j=>j.file&&canon(j.file)===canon(i.source.settings?.local_file)&&j.state==='ready'&&rig(j.recipe||j))]).filter(r=>!!r[1]);
   const match=matches.find(([i])=>i===file)||(!file&&matches.length===1&&!/\bnew\b/.test(q)?matches[0]:null);
   if(gen!==generation||!scene(s.id))throw Error('Choose the character again in this production.');
   if(match)[actor,linked]=match;
   else if(!/\bnew\b/.test(q)&&(file||matches.length>1))return local('Select one Studio character in '+s.name+' or ask for a new one.');
  }
  const saved=/\bnew\b/.test(q)?null:recentFor(s,actor);
  const draft=!linked&&/\b2d\b/.test(q)?{subject:'rig2d'}:undefined;
  return open(s,actor,saved&&(!actor||saved.prior===linked?.id)?saved:null,{prior:linked?.id,draft,prompt:raw});
 }
 // The shot planner has no playback, publishing, render or file authority.
 // Only adopt a single checked edit for exactly the take that was submitted.
 async function plan(raw,v,controller){
  if(!native)throw Error('Sign in to use the connected assistant, or try “Walk in, wave, then bow”.');
  const request={...modelDesk.fields(),context:readOnly(),prompt:
   'Direct the open animated character. Propose just one shot action with op draft. Return its complete sequence with stable IDs and seconds. Keep frame timing 1-based and inclusive, in time order without overlaps, up to 15 seconds. Preserve unrelated clips and keys. Optional keys, face, reach, track, camera or lens may change only when asked. No other actions. If impossible, reply without actions. Direction:\n'+raw};
  const response=await askAssistant(request);
  if(controller.cancelled)throw Error('Direction cancelled.');
  if(!response.actions?.length)throw Error(text(response.reply,200)||'Try a more specific action or timing.');
  const [a]=response.actions;
  if(response.actions.length!==1||a.tool!=='shot'||a.op!=='draft'||!Array.isArray(a.sequence))throw Error('The proposal wasn’t a single animation draft. Your take is unchanged.');
  return proposal(v,a);
 }
 function proposal(v,a){
  const next=cp(v);
  if(!Array.isArray(a?.sequence)||a.fps&&a.fps!==v.fps||a.subject&&a.subject!==v.subject)throw Error('This plan is for a different character or frame rate.');
  for(const k of ['seconds','sequence','keys','face','reach','track','camera','lens']){
   if(Object.hasOwn(a,k))next[k]=cp(a[k]);
  }
  next.motion='still';
  if(!next.sequence.length&&v.sequence.length)throw Error('This direction would empty your action track. Use Remove action to make that edit.');
  return {draft:next,selected:next.sequence[0]?.id,message:'AI direction · '+next.sequence.length+' actions'};
 }
 async function accept(response,ctx){
  const now=currentDesk;
  const [action]=response.actions;
  const match=info=>serial({...info,frame:null});
  if(!now?.visible()||match(ctx.performance)!==match(context()))throw Error('The take changed before this reply. No action was applied.');
  const v=S.material(now.h.read()),result=proposal(v,action);
  await checked(result.draft);
  if(now!==currentDesk||!now.visible()||serial(v)!==serial(S.material(now.h.read())))throw Error('The performance changed during review. Ask again on the selected character.');
  now.apply(result,true);
  return {reply:'Previewing '+result.draft.sequence.length+' actions on '+result.draft.name+'. You can adjust the timing or undo this edit.',engine:response.engine,cards:[],meta:{}};
 }
 function attach(h){
  let selected='',key=null,gesture=false,zoom=1,snap=true,expanded=false,railWidth=0,activeJob=null,detached=false;
  let takeId='',lastDraft='',lastModel='',lastTime=-1,editBox=null,staged=null,focusIntent=null;
  const epoch=generation;
  const area=node('section','performance');area.setAttribute('aria-label','Animation sequence');
  const form=node('form','motion-form'),input=node('input','motion-direction');
  let noteTimer;
  const tip=node('output','motion-result'),transport=h.host.querySelector('.shot-controls'),tools=node('div','motion-tools');
  const table=node('div','motion-sheet'),heads=node('div','motion-heads'),scroller=node('div','motion-scroll'),rail=node('div','motion-rail');
  const line=node('span','motion-needle'),picked=node('button','motion-pick');
  const editButton=buttonFor('','Edit selected action','edit',()=>details());
  const splitButton=buttonFor('','Split at playhead · S','cut',()=>split());
  const saveButton=buttonFor('','Saved performances','library',e=>openLibrary(e));
  const snapButton=buttonFor('','Snap to nearby frames','snap',()=>{snap=!snap;stateButtons();});
  const zoomButton=buttonFor('','Fit animation to width','fit',()=>scale(1));
  const expandButton=buttonFor('','Show all keyframe tracks','key',()=>{expanded=!expanded;build();});
  const go=buttonFor('','Preview direction · Enter','send',()=>{},'motion-go');
  const ai=buttonFor('','Plan direction with the connected assistant','ai',()=>directInput(true),'motion-ai');
  const tryExample=buttonFor('','Direction examples','more',e=>examples(e),'motion-examples');
  const add=buttonFor('Action','Add an action','add',e=>addMenu(e));
  const safe=()=>epoch===generation&&!detached&&h.pane.isConnected;
  const enabled=()=>safe()&&h.enabled();
  const objectActive=()=>enabled()&&h.target?.()?.list==='objects';
  const visible=()=>enabled()&&!objectActive()&&rig(h.read());
  const railVisible=()=>objectActive()||visible();
  const source=()=>S.material(h.read());
  const whole=()=>h.full?.()||h.read();
  const writable=()=>safe()&&h.enabled()&&validDocument(whole());
  const choice=v=>v.sequence.find(c=>c.id===selected);
  const part=v=>v.sequence.find(c=>h.getFrame()>=c.start&&h.getFrame()<=c.end);
  const resetFocus=()=>{key=null;gesture=false;editBox?.remove();editBox=null;};
  const showNote=(msg='',bad=false)=>{tip.classList.toggle('bad',bad);tip.textContent=msg;tip.title=msg;tip.hidden=!msg;clearTimeout(noteTimer);if(msg&&!bad)noteTimer=setTimeout(()=>{tip.hidden=true;},3600);};
  const placement=placementLane.attach({h,rail,heads,hint:showNote,snap:()=>snap,visible:railVisible,refresh:()=>{lastModel='';refresh();}});
  function capture(){
   if(!writable())return;
   const draft=whole(),{scene:sid,layer,prior}=h.source(),s=scene(sid);
   if(!s)return;
   const item=s.items.find(i=>i.id===layer);
   const fingerprint=serial(draft);
   if(fingerprint===lastDraft)return;
   lastDraft=fingerprint;
   const old=takes.find(t=>t.id===takeId);
   if(!takeId||old?.scene!==s.name||old?.layer!==(item?.source?.name||null)||old?.prior!==(prior||null))takeId=crypto.randomUUID();
   const rec={id:takeId,scene:s.name,layer:item?.source?.name||null,prior:prior||null,actor:!!h.artist?.(),value:cp(draft),performer:h.actorNo?.()??-1,frame:h.getFrame(),selected,saved:stamp()};
   takes=[rec,...takes.filter(t=>t.id!==takeId)].slice(0,24);
   projectDesk.touch();
  }
  function resumeView(t){
   if(!t||!writable())return;
   takeId=t.id;selected=t.selected||'';lastDraft=serial(whole());h.seek(t.frame||1);if(visible())build();
  }
  function changed(){capture();}
  function checkpoint(){
   const row=takes.find(t=>t.id===takeId);
   if(row&&(row.frame!==h.getFrame()||row.selected!==selected||row.performer!==(h.actorNo?.()??-1))&&lastDraft===serial(whole())){rememberFrame();projectDesk.touch();}
  }
  function rememberFrame(){
   const row=takes.find(t=>t.id===takeId);
   if(row&&lastDraft===serial(whole())){row.frame=h.getFrame();row.selected=selected;row.performer=h.actorNo?.()??-1;}
  }
  function close(){
   if(detached)return;
   const row=takes.find(t=>t.id===takeId);
   if(row&&row.frame!==h.getFrame()&&lastDraft===serial(whole())){
    row.frame=h.getFrame();row.selected=selected;row.performer=h.actorNo?.()??-1;projectDesk.touch();
   }
   clearTimeout(noteTimer);detached=true;observer.disconnect();
   if(activeJob)activeJob.cancelled=true;
   placement.dispose();
   if(currentDesk===self)currentDesk=null;
  }
  function stateButtons(){
   snapButton.setAttribute('aria-pressed',String(snap));
   expandButton.setAttribute('aria-pressed',String(expanded));
   zoomButton.disabled=zoom===1;
  }
  function apply(result,play=false,frame=null){
   if(!visible())return;
   resetFocus();h.pause();selected=result.selected||'';
   h.mutate(v=>{for(const k of Object.keys(v))if(!(k in result.draft))delete v[k];Object.assign(v,cp(result.draft));},'',true);
   const focus=choice(result.draft);
   h.seek(frame??focus?.start??h.getFrame());capture();
   if(play)h.toggle();
   showNote(result.message||'');
  }
  function edit(action,frame=null){
   try{apply(S.edit(h.read(),action),false,frame);return true;}
   catch(e){showNote(e.message||String(e),true);return false;}
  }
  function split(){
   const v=source(),c=part(v);
   if(!c)return showNote('Move the playhead inside an action.',true);
   edit({op:'split',id:c.id,frame:h.getFrame()});
  }
  async function prompt(raw,strict=false,aiOnly=false){
   if(!visible())return null;
   if(activeJob)throw Error('Finish or stop the current direction first.');
   const original=serial(whole()),before=source(),actor=h.actorNo?.();
   const job={cancelled:false};activeJob=job;
   try{
    let result=!aiOnly&&S.direct(before,raw,selected);
    if(!result&&strict&&!aiOnly&&!state.subscription?.connected&&!modelDesk.receiver().id)throw Error('Try “Walk in from the left, wave, then bow”, or add an account under Settings, Accounts, for free-form direction.');
    if(!result&&!strict)return null;
    if(!result){
     h.pause();showNote('Planning with '+modelDesk.name()+'…');
     ai.disabled=go.disabled=true;stop.hidden=false;
     result=await plan(raw,before,job);
    }
    await checked(result.draft);
    if(!visible()||job.cancelled||actor!==h.actorNo?.()||original!==serial(whole()))throw Error('The take changed. Your edits are intact. Try that direction again.');
    apply(result,true);
    return local(result.message+' Previewing '+result.draft.name+' in Animation. You can adjust any action before rendering.');
   }finally{
    if(job===activeJob)activeJob=null;
    ai.disabled=go.disabled=false;stop.hidden=true;
   }
  }
  async function placementPrompt(raw,aiOnly){
   if(!objectActive()||activeJob)throw Error('Select an object before directing its motion.');
   const job={cancelled:false};activeJob=job;
   try{
    ai.disabled=go.disabled=true;stop.hidden=false;
    const message=await placement.propose(raw,aiOnly,job);
    return local(message+'. The movement is ready to review in Edit.');
   }finally{
    if(job===activeJob)activeJob=null;
    ai.disabled=go.disabled=false;stop.hidden=true;
   }
  }
  async function directInput(useAI=false){
   const raw=input.value.trim();
   if(!raw)return input.focus();
   try{
    const result=objectActive()?await placementPrompt(raw,useAI):await prompt(raw,true,useAI);
    if(result&&input.value.trim()===raw){input.value='';input.placeholder=objectActive()?'Spin twice, slide right, or float up…':'Make the wave slower, or add a smile…';}
   }catch(e){showNote(text(e.message||e,250),true);}
  }
  function examples(e){
   if(objectActive())return placement.preset(e);
   sceneDesk.pop(e,'Try a direction',[
    ['Walk in, wave, look at camera','scene',()=>prefill('Walk in from the left, wave, then look at the camera')],
    ['Run, jump and take a bow','layers',()=>prefill('Run across, jump, then bow for one second')],
    ['Walk while waving','layers',()=>prefill('Walk in from the left while waving, then bow')],
    ['Smile and blink during the wave','ai',()=>prefill('Smile and blink during the wave')],
    ['Follow the walk with the camera','camera',()=>prefill('Follow the walk with the camera')]
   ]);
  }
  function prefill(q){input.value=q;input.focus();input.select();}
  const stop=buttonFor('','Cancel direction','M6 6h12v12H6z',async()=>{
   if(activeJob){activeJob.cancelled=true;await api('cancel_ai');}
  });stop.hidden=true;
  function addMenu(e){
   const v=source(),ref=choice(v);
   sceneDesk.pop(e,ref?'Insert after '+S.names[ref.action]:'Add an action',Object.entries(S.names).map(([action,label])=>[label,icons.motion,()=>edit({op:'add',action,id:ref?.id}),(S.times[action]||1)+' s']));
  }
  function actionMenu(e,c){
   const v=source(),index=v.sequence.findIndex(n=>n.id===c.id),f=h.getFrame();
   pickAction(c,false);
   sceneDesk.pop(e,S.names[c.action]+' · '+c.start+'–'+c.end,[
    ['Timing and movement',icons.edit,()=>details(c),'Enter'],
    [c.gesture?'Adjust gesture…':'Overlay gesture…',icons.key,()=>c.gesture?(pickAction(c,false,true),gestureControl(c)):gestureMenu(undefined,c)],
    ['Insert after…','add',()=>addMenu()],[ 'Duplicate','copy',()=>edit({op:'duplicate',id:c.id}),'Ctrl D'],
    f>c.start&&f<=c.end&&['Split here',icons.cut,()=>split(),'S'],
    index>0&&['Move earlier',icons.left,()=>edit({op:'reorder',id:c.id,index:index-1})],
    index<v.sequence.length-1&&['Move later',icons.right,()=>edit({op:'reorder',id:c.id,index:index+1})],
    '-',['Remove and close gap','remove',()=>edit({op:'delete',id:c.id,ripple:true}),'Delete'],
    ['Leave a gap','remove',()=>edit({op:'delete',id:c.id,ripple:false}),'Shift Del'],
    ['Direct this action…','ai',()=>prefill('Make the '+S.names[c.action].toLowerCase()+' slower'),'ai']
   ]);
  }
  function pickAction(c,seek=true,overlay=false){
   resetFocus();selected=c.id;
   gesture=overlay;const current=gesture&&c.gesture?S.gestureSpan(c):c;
   if(seek)h.seek(current.start);
   for(const el of rail.querySelectorAll('.motion-block'))el.setAttribute('aria-pressed',String(el.dataset.id===selected&&!!el.dataset.gesture===gesture));
   picked.textContent=S.names[current.action]+' · '+S.size(current)+'f';editButton.disabled=false;showNote();
  }
  function pickKey(track,index,show=true){
   const row=h.read()[track]?.[index];
   if(!row)return;
   resetFocus();selected='';key={track,index};
   h.seek(row.frame);
   if(show)h.openTrack?.(track,row);
   for(const el of rail.querySelectorAll('.motion-block,.motion-dot'))el.setAttribute('aria-pressed',String(el.dataset.at===track+':'+index));
   picked.textContent=names[track]+' · '+row.frame;editButton.disabled=false;showNote();
  }
  function keyMenu(e,track,index){
   const row=h.read()[track]?.[index];
   if(!row)return;
   const at=h.getFrame();
   pickKey(track,index);
   const copy=f=>edit({op:'key',track,key:{...row,frame:f}},f);
   const next=Array.from({length:S.count(h.read())-row.frame},(_,i)=>row.frame+i+1).find(f=>!h.read()[track].some(k=>k.frame===f));
   const setCurve=curve=>edit({op:'key',track,key:{...row,curve}},row.frame);
   sceneDesk.pop(e,names[track]+' · frame '+row.frame,[
    ['Edit keyframe',icons.edit,()=>h.openTrack?.(track,row)],
    at!==row.frame&&!h.read()[track].some(k=>k.frame===at)&&['Copy to frame '+at,'copy',()=>copy(at)],
    next&&['Duplicate keyframe','copy',()=>copy(next)],
    track==='keys'&&['Ease','layers',()=>setCurve('smooth')],
    track==='keys'&&['Linear','layers',()=>setCurve('linear')],
    track==='keys'&&['Hold','layers',()=>setCurve('hold')],
    ['Remove keyframe','remove',()=>edit({op:'deleteKey',track,index},row.frame),'danger'],
    ['Ask for a change…','ai',()=>prefill('Adjust the '+names[track].toLowerCase()+' at frame '+row.frame+' to '),'ai']
   ]);
  }
  function popup(title){
   resetFocus();
   const wrap=node('section','motion-options'),bar=node('div','motion-options-head');
   bar.append(node('strong','',title),buttonFor('','Close controls','M6 6l12 12M18 6 6 18',()=>{resetFocus();picked.focus();}));
   wrap.append(bar);wrap.setAttribute('aria-label',title);
   area.append(wrap);editBox=wrap;return wrap;
  }
  function gestureMenu(e,c=choice(source())||part(source())){
   if(!c)return showNote('Start with an action such as Walk.',true);
   sceneDesk.pop(e,'While performing '+S.names[c.action].toLowerCase(),[
    ...S.gestureNames.map(name=>[S.names[name],icons.motion,()=>{
     const value={action:name,offset:0,length:S.size(c),cycles:1,strength:1,ease:'smooth',blend:Math.min(4,Math.floor(S.size(c)/5))};
     if(edit({op:'gesture',id:c.id,value},c.start)){
      const updated=choice(source());pickAction(updated,false,true);gestureControl(updated);
     }
    }]),
    c.gesture&&'-',c.gesture&&['Remove gesture','remove',()=>edit({op:'gesture',id:c.id,value:null}),'danger'],
    ['Direct a gesture…','ai',()=>prefill('Add a wave during the '+S.names[c.action].toLowerCase()),'ai']
   ]);
  }
  function gestureControl(c){
   if(!c?.gesture)return;
   if(editBox){resetFocus();return;}
   h.pause();const g=c.gesture;
   const panel=popup(S.names[g.action]+' during '+S.names[c.action].toLowerCase()),grid=node('div','motion-options-grid');
   const {select,field,number}=roomTools;
   const change=(prop,x)=>{
    if(edit({op:'gesture',id:c.id,value:{...g,[prop]:x}},h.getFrame())){
     const now=choice(source());pickAction(now,false,true);gestureControl(now);
    }
   };
   function num(name,k,max,min=0,step=1){
    grid.append(field(name,number(g[k]??(k==='blend'?0:1),min,max,x=>change(k,x),step)));
   }
   function choiceOf(name,k,items,defaultValue){
    grid.append(field(name,select(name,Object.entries(items),g[k]||defaultValue,x=>change(k,x))));
   }
   choiceOf('Gesture','action',Object.fromEntries(S.gestureNames.map(k=>[k,S.names[k]])),'wave');
   choiceOf('Timing','ease',S.ease,'smooth');
   num('Delay · frames','offset',S.size(c)-g.length);num('Length · frames','length',S.size(c)-g.offset,1);
   num('Strength','strength',2,0,.01);num('Cycles','cycles',12,.25,.01);num('Blend · frames','blend',60);
   if(['wave','point'].includes(g.action))choiceOf('Hand','side',{L:'Left',R:'Right',both:'Both'},'L');
   if(['point','look'].includes(g.action))choiceOf('Look toward','gaze',{camera:'Lens',left:'Left',right:'Right',up:'Up',down:'Down'},'camera');
   const row=node('div','motion-options-end');
   row.append(buttonFor('Remove gesture','Remove gesture','remove',()=>edit({op:'gesture',id:c.id,value:null})));
   panel.append(grid,row);
  }
  function gestures(lane,v,n){
   const occupied=v.sequence.filter(c=>c.gesture);
   if(!occupied.length&&!expanded)return;
   const row=lane('gesture');
   for(const c of occupied){
    const g=S.gestureSpan(c),name=S.names[g.action];
    const b=set(node('button','motion-block motion-gesture'),name+' during '+S.names[c.action]+' · frames '+g.start+' to '+g.end);
    b.type='button';b.dataset.id=c.id;b.dataset.gesture=g.action;
    b.setAttribute('aria-pressed',String(gesture&&selected===c.id));
    b.style.left=(g.start-1)*100/n+'%';b.style.width=g.length*100/n+'%';
    const a=node('span','motion-edge start'),z=node('span','motion-edge end');
    a.dataset.edge='start';z.dataset.edge='end';a.title='Change gesture start';z.title='Change gesture end';
    b.append(a,node('span','motion-title',name),node('small','',g.length+' f'),z);
    b.oncontextmenu=e=>{pickAction(c,false,true);gestureMenu(e,c);};
    b.ondblclick=()=>{pickAction(c,false,true);gestureControl(c);};
    b.onclick=e=>{if(!e.detail)pickAction(c,true,true);};
    row.append(b);
   }
   if(!occupied.length)row.append(buttonFor('Overlay gesture','Add gesture','add',e=>gestureMenu(e),'motion-empty'));
  }
  function details(c=choice(source())){
   if(gesture&&c?.gesture)return gestureControl(c);
   if(key){pickKey(key.track,key.index);return;}
   if(!c)return;
   if(editBox){resetFocus();return;}
   h.pause();
   const v=source(),{field,select}=roomTools;
   const panel=popup('Movement'),grid=node('div','motion-options-grid');
   function update(k,value){
    const now=choice(source());
    if(!now||now.id!==c.id)return;
    if(edit({id:c.id,...(k==='duration'?{op:'resize',length:value}:k==='start'?{op:'move',frame:value}:{op:'patch',change:{[k]:value}})},h.getFrame())){
     details(choice(source()));
    }
   }
   function number(label,k,value,min,max,step=1,fn=null){
    const n=set(node('input'),label);n.type='number';n.min=min;n.max=max;n.step=step;n.value=value;
    n.onchange=()=>{if(n.value===''||!n.reportValidity())return;(fn||((x)=>update(k,x)))(n.valueAsNumber);};
    n.onkeydown=e=>{if(e.key==='Enter'){e.preventDefault();n.blur();}};
    grid.append(field(label,n));return n;
   }
   const choiceOf=(label,k,values,defaultValue)=>grid.append(field(label,select(label,Object.entries(values),c[k]||defaultValue,x=>update(k,x))));
   choiceOf('Action','action',S.names,'idle');choiceOf('Timing','ease',S.ease,'smooth');
   number('Starts at','start',c.start,1,S.cap(v)*v.fps);
   number('Frames','duration',S.size(c),1,S.cap(v)*v.fps);
   number('Strength','strength',c.strength??1,0,2,.01);number('Cycles','cycles',c.cycles??1,.25,12,.01);
   number('Blend · frames','blend',c.blend||0,0,60);
   if(['point','wave','lean','dance'].includes(c.action))choiceOf('Hand','side',{L:'Left',R:'Right',both:'Both'},'R');
   if(['look','lean','point'].includes(c.action))choiceOf('Look toward','gaze',{camera:'Lens',left:'Left',right:'Right',up:'Up',down:'Down'},'camera');
   const detail=node('details','motion-path');
   detail.append(node('summary','','Position in metres'));
   panel.append(grid,detail);
   const positions=node('div','motion-options-grid motion-coordinates');
   for(const end of ['from','to']){
    const p=c[end]||c.from||[0,0,0];
    for(const [j,xyz] of ['X','Y','Z'].entries()){
     const label=(end==='from'?'Start ':'End ')+xyz;
     const box=number(label,end,p[j],-10,10,.01,value=>{
      const next=[...p];next[j]=value;update(end,next);
      if(editBox)editBox.querySelector('details').open=true;
     });
     positions.append(box.parentElement);
    }
   }
   detail.append(positions);
   const controls=node('div','motion-options-end');
   const slot=v.sequence.findIndex(n=>n.id===c.id);
   const earlier=buttonFor('','Move action earlier','left',()=>edit({op:'reorder',id:c.id,index:slot-1}));
   const later=buttonFor('','Move action later','right',()=>edit({op:'reorder',id:c.id,index:slot+1}));
   earlier.disabled=!slot;later.disabled=slot===v.sequence.length-1;
   controls.append(earlier,later,buttonFor('Gesture','Overlay a gesture','key',e=>gestureMenu(e,c)),buttonFor('Duplicate','Duplicate action','copy',()=>edit({op:'duplicate',id:c.id})),
    buttonFor('Remove','Remove action and close gap','remove',()=>edit({op:'delete',id:c.id,ripple:true})));
   panel.append(controls);
  }
  function openLibrary(){
   if(editBox){resetFocus();return;}
   h.pause();
   const v=source(),p=popup('Performances'),label=set(node('input'),'Performance name');
   label.value=text(v.name,30)+' · '+v.sequence.map(c=>S.names[c.action]).join(', ').slice(0,32);
   label.maxLength=64;label.placeholder='Performance name';
   const save=buttonFor('Save','Save reusable motion','save',()=>{
    if(!label.value.trim())return label.focus();
    clips=[{id:crypto.randomUUID(),name:text(label.value),value:S.performance(v)},...clips].slice(0,32);
    projectDesk.touch();resetFocus();showNote('Saved motion in this project.');openLibrary();
   });
   const row=node('div','motion-store');row.append(label,save);p.append(row);
   const title=(name)=>p.append(node('h4','',name));
   function addRow(label,desc,fn,remove){
    const r=node('div','motion-import'),b=button('',label,fn);
    b.append(node('span','',label),node('small','',desc));r.append(b);
    if(remove)r.append(buttonFor('','Remove saved performance','remove',remove));
    p.append(r);
   }
   if(clips.length)title('Use on this character');
   for(const row of clips)addRow(row.name,row.value.sequence.length+' actions · '+row.value.seconds+' s',async()=>{
    const next=S.apply(h.read(),row.value);await checked(next);
    apply({draft:next,selected:next.sequence[0]?.id,message:'Using '+row.name},true,1);
   },()=>{clips=clips.filter(t=>t.id!==row.id);projectDesk.touch();resetFocus();openLibrary();});
   const drafts=takes.filter(t=>scene(h.source().scene)?.name===t.scene);
   if(drafts.length){
    title('Resume in this scene');
    for(const row of drafts){
     const s=scene(h.source().scene),i=s?.items.find(i=>i.source.name===row.layer);
     if(!s||row.layer&&!i)continue;
     addRow(row.value.name,(row.layer||'Draft')+' · '+row.value.seconds+' s · frame '+row.frame,()=>open(s,i,row));
    }
   }
   if(!clips.length)p.append(node('p','muted','Save the actions, poses and timing to use on another character in this project.'));
  }
  // Only the playhead is updated on the frame clock. Building lanes is tied
  // to edits or width changes, never to the render loop.
  function clock(f){
   if(area.hidden||lastTime===f)return;
   const v=whole(),n=S.count(v);lastTime=f;
   placement.clock(f);
   const left=(f-.5)/n*railWidth;
   line.style.transform='translate3d('+left+'px,0,0)';
   if(zoom>1&&h.play()&&(left>scroller.scrollLeft+scroller.clientWidth-4||left<scroller.scrollLeft))scroller.scrollLeft=Math.max(0,left-scroller.clientWidth*.18);
   const actor=v.actors?.[h.actorNo?.()]||v;
   const c=(actor.sequence||[]).find(r=>r.start<=f&&r.end>=f);
   splitButton.disabled=c?c.start===f:f===1||actor.motion==='still';
  }
  function scale(next,x){
   const bounds=scroller.getBoundingClientRect(),f=h.getFrame(),n=S.count(h.read()),at=x==null?(f-.5)/n:(x-bounds.left+scroller.scrollLeft)/railWidth;
   const fixed=at*railWidth-scroller.scrollLeft;
   zoom=S.clamp(next,1,12);build();
   scroller.scrollLeft=at*railWidth-fixed;
  }
  function build(){
   if(!railVisible())return;
   const prop=objectActive();
   const v=prop?whole():source(),n=S.count(v),px=Math.max(1,scroller.clientWidth);
   railWidth=px*zoom;rail.style.width=railWidth+'px';lastTime=-1;
   rail.style.setProperty('--step',(railWidth/v.seconds)+'px');
   const ticks=node('div','motion-ticks');
   let tick=railWidth/v.seconds>=180?Math.max(1,Math.round(v.fps/4)):railWidth/v.seconds>=72?v.fps:Math.ceil(60*v.seconds/railWidth)*v.fps;
   if(railWidth/n>28)tick=2;
   for(let f=0;f<n;f+=tick){
    const label=node('span','',f%v.fps===0?f/v.fps+'s':'+'+(f%v.fps));
    label.style.left=f/n*100+'%';ticks.append(label);
   }
   heads.replaceChildren();rail.replaceChildren(ticks);heads.append(node('span','motion-tick-label',v.fps+' fps'));
   const lane=(t)=>{
    const head=button(names[t],t==='body'?'Select action under the playhead':'Edit '+names[t].toLowerCase()+' keys',()=>{
     if(t==='gesture')gestureMenu();
     else if(t==='body'){const c=part(source());if(c)pickAction(c,false);else addMenu();}
     else h.openTrack?.(t);
    });
    heads.append(head);
    const el=node('div','motion-lane');el.dataset.track=t;rail.append(el);
    return el;
   };
   if(prop){
    placement.build(n);rail.append(line);
    stateButtons();clock(h.getFrame());return;
   }
   const body=lane('body');
   if(!choice(v)&&!key)selected=(part(v)||v.sequence[0])?.id||'';
   for(const c of v.sequence){
    const title=S.names[c.action],b=set(node('button','motion-block'),title+' · frames '+c.start+' to '+c.end);
    b.type='button';b.dataset.id=c.id;b.dataset.action=c.action;
    b.style.left=(c.start-1)/n*100+'%';b.style.width=S.size(c)/n*100+'%';
    b.setAttribute('aria-pressed',String(c.id===selected&&!gesture));
    const a=node('span','motion-edge start'),z=node('span','motion-edge end');
    a.dataset.edge='start';z.dataset.edge='end';a.title='Trim the start';z.title='Resize · Alt to trim · Shift to roll the cut';
    b.append(a,node('span','motion-title',title),node('small','',(S.size(c)/v.fps).toFixed(2).replace(/\.?0+$/,'')+' s'),z);
    b.oncontextmenu=e=>actionMenu(e,c);
    b.ondblclick=()=>{pickAction(c,false);details(c);};
    b.onclick=e=>{if(!e.detail)pickAction(c);};
    body.append(b);
   }
   if(!v.sequence.length){
    const empty=buttonFor('Add an action','Add the first action','add',e=>addMenu(e),'motion-empty');body.append(empty);
   }
   gestures(lane,v,n);
   for(const track of ['keys','reach','face','track']){
    if(!expanded&&!v[track].length)continue;
    const row=lane(track),occurrences=new Map();
    for(const [index,data] of v[track].entries()){
     const f=data.frame,desc=track==='keys'?data.bone+' · '+data.axis:track==='reach'?'Hand '+data.side:track==='face'?Object.keys(data).filter(k=>k!=='frame').join(', '):'Camera';
     const dot=set(node('button','motion-dot'),desc+' · frame '+f);
     const stack=occurrences.get(f)||0;occurrences.set(f,stack+1);
     dot.type='button';dot.dataset.at=track+':'+index;
     dot.style.setProperty('--key-position',((f-.5)/n)*100+'%');dot.style.setProperty('--stack',Math.min(stack,2));
     dot.setAttribute('aria-pressed',String(key?.track===track&&key?.index===index));
     dot.oncontextmenu=e=>keyMenu(e,track,index);
     dot.onclick=e=>{if(!e.detail)pickKey(track,index);};
     row.append(dot);
    }
   }
   placement.build(n);
   rail.append(line);
   const base=choice(v),c=gesture&&base?.gesture?S.gestureSpan(base):base;
   picked.textContent=key?names[key.track]+' · '+h.getFrame():c?S.names[c.action]+' · '+S.size(c)+'f':'Select';
   editButton.disabled=picked.disabled=!c&&!key;
   stateButtons();clock(h.getFrame());
   if(focusIntent){rail.querySelector(focusIntent)?.focus({preventScroll:true});focusIntent=null;}
  }
  function refresh(){
   const show=railVisible();area.hidden=tools.hidden=!show;placement.prepare();
   if(!show){resetFocus();lastModel='';return;}
   const prop=objectActive();
   for(const el of [add,picked,editButton,splitButton,expandButton])el.hidden=prop;
   if(form.dataset.prop!==String(prop)){
    form.dataset.prop=String(prop);
    input.placeholder=prop?'Rise half a meter, then spin once…':'Walk in from the left, wave, then look at the camera…';
    set(input,prop?'Direct this object':'Direct this character');
   }
   const v=prop?whole():h.read(),model=serial([v.sequence,v.motion,v.seconds,v.fps,...S.tracks.map(t=>v[t])])+placement.stamp();
   if(model!==lastModel){lastModel=model;key=null;build();}
  }
  function drag(e){
   if(e.button!==0||!railVisible()||e.target.closest('.motion-empty,.placement-dot,.cast-segment,.placement-empty'))return;
   if(objectActive()){
    e.preventDefault();h.pause();rail.focus({preventScroll:true});
    const rect=rail.getBoundingClientRect(),count=S.count(whole());
    const move=ev=>h.seek(S.clamp(1+Math.floor((ev.clientX-rect.left)/rect.width*count),1,count));
    const done=()=>{rail.removeEventListener('pointermove',move);rail.removeEventListener('lostpointercapture',done);};
    rail.setPointerCapture(e.pointerId);move(e);
    rail.addEventListener('pointermove',move);rail.addEventListener('lostpointercapture',done);return;
   }
   const initialPoint=e.clientX,initialY=e.clientY;
   const hit=e.target.closest('.motion-block,.motion-dot'),edge=e.target.dataset.edge;
   const v=source(),n=S.count(v),c=v.sequence.find(r=>r.id===hit?.dataset.id);
   const [track,index]=hit?.dataset.at?.split(':')||[];
   const row=v[track]?.[index],g=hit?.dataset.gesture&&c?.gesture?S.gestureSpan(c):null;
   const startX=rail.getBoundingClientRect().left;
   let active=false,moved=false,next=null;
   const step=railWidth/n;
   const frame=x=>S.clamp(1+Math.floor((x-startX)/step),1,n);
   const clampFrame=(n,min,max)=>S.clamp(Math.round(n),min,max);
   const targets=[h.getFrame(),1,n,...v.sequence.filter(r=>r!==c).flatMap(r=>[r.start,r.end+1]),...S.tracks.flatMap(k=>v[k].filter(a=>a!==row&&(!c||g||a.frame<c.start||a.frame>c.end)).map(a=>a.frame))];
   const pixelsToSnap=5/step;
   const magnet=f=>{
    if(!snap||e.ctrlKey||e.metaKey)return f;
    const nearest=targets.reduce((p,t)=>Math.abs(t-f)<Math.abs(p-f)?t:p,Infinity);
    return Math.abs(nearest-f)<=pixelsToSnap?nearest:f;
   };
   function update(ev){
    const dx=ev.clientX-initialPoint;
    if(!active&&Math.abs(dx)<3&&Math.abs(ev.clientY-initialY)<3)return;
    active=true;
    if(!hit){h.seek(frame(ev.clientX));return;}
    let delta=Math.round(dx/step);
    let at=frame(ev.clientX);
    if(row)next={op:'moveKey',track,index:Number(index),frame:clampFrame(magnet(row.frame+delta),1,n)};
    else if(g){
     const value={...c.gesture};
     if(edge==='start'){
      const start=clampFrame(magnet(g.start+delta),c.start,g.end);
      value.offset=start-c.start;value.length=g.end-start+1;
     }else if(edge==='end')value.length=clampFrame(magnet(g.end+1+delta)-1,g.start,c.end)-g.start+1;
     else value.offset=clampFrame(magnet(g.start+delta)-c.start,0,S.size(c)-g.length);
     next={op:'gesture',id:c.id,value};
    }
    else if(c){
     if(edge==='start')next={op:'trim',id:c.id,start:clampFrame(magnet(c.start+delta),c.start,c.end)};
     else if(edge==='end'){
      const end=clampFrame(magnet(c.end+delta+1)-1,c.start,S.cap(v)*v.fps);
      if(ev.altKey)next={op:'trim',id:c.id,end:Math.min(c.end,end)};
      else if(ev.shiftKey)next={op:'roll',id:c.id,frame:end};
      else next={op:'resize',id:c.id,length:end-c.start+1};
     }else{
      const neighbor=v.sequence.find(r=>r!==c&&r.start<=at&&r.end>=at);
      if(neighbor&&!ev.altKey)next={op:'reorder',id:c.id,index:v.sequence.indexOf(neighbor)};
      else next={op:'move',id:c.id,frame:Math.max(1,magnet(c.start+delta))};
     }
    }
    if(!next)return;
    try{
     const after=S.edit(v,next).draft;
     const owner=c?after.sequence.find(t=>t.id===c.id):null;
     const item=g?S.gestureSpan(owner):owner;
     hit.classList.add('dragging');hit.classList.remove('invalid');
     if(!item)hit.style.setProperty('--key-position',((next.frame-.5)/n*100)+'%');else hit.style.left=((item.start-1)/n*100)+'%';
     if(item)hit.style.width=S.size(item)/n*100+'%';
     showNote(item?S.names[c.action]+' · '+item.start+'–'+item.end+' · '+S.size(item)+' frames':'Frame '+next.frame);
     moved=true;
    }catch(err){hit.classList.add('invalid');showNote(err.message,true);moved=false;}
   }
   function done(ev){
    window.removeEventListener('pointermove',update,true);window.removeEventListener('pointerup',done,true);window.removeEventListener('pointercancel',abort,true);
    window.removeEventListener('blur',abort);
    if(!visible())return;
    if(!hit){h.fields();return;}
    if(!active)return;
    if(!moved||ev.type!=='pointerup'||serial(v)!==serial(source())){build();return;}
    if(!edit(next,row?next.frame:g?c.start+next.value.offset:null))build();
    else if(g)pickAction(choice(source()),false,true);
   }
   function abort(ev){moved=false;done(ev);}
   e.preventDefault();e.stopPropagation();h.pause();
   if(hit)hit.focus({preventScroll:true});
   else rail.focus({preventScroll:true});
   if(row)pickKey(track,Number(index));
   else if(c){pickAction(c,false,!!g);h.seek(frame(e.clientX));}
   else {resetFocus();h.seek(frame(e.clientX));}
   window.addEventListener('pointermove',update,true);
   window.addEventListener('pointerup',done,true);
   window.addEventListener('pointercancel',abort,true);window.addEventListener('blur',abort);
  }
  function shortcuts(e){
   if(e.target.matches('input,select,textarea,button:not(.motion-block,.motion-dot)')||!e.target.matches('.motion-block,.motion-dot')&&pressesControl(e))return;
   const k=e.key.toLowerCase(),mod=e.ctrlKey||e.metaKey;
   if(objectActive()){
    const amt=e.shiftKey?10:1;
    if(k==='home')h.seek(1);
    else if(k==='end')h.seek(S.count(whole()));
    else if(k==='arrowleft'||k==='arrowright')h.seek(h.getFrame()+(k==='arrowright'?amt:-amt));
    else if(k===' '&&!mod)h.toggle();
    else return;
    e.preventDefault();e.stopPropagation();return;
   }
   const v=source(),c=choice(v),row=key&&v[key.track]?.[key.index];
   const right=k==='arrowright',left=k==='arrowleft';
   if(k==='escape'&&editBox)resetFocus();
   else if(k===' '&&!mod)h.toggle();
   else if(k==='s'&&!mod)split();
   else if((k==='delete'||k==='backspace')&&row)edit({op:'deleteKey',...key},row.frame);
   else if((k==='delete'||k==='backspace')&&gesture&&c)edit({op:'gesture',id:c.id,value:null});
   else if((k==='delete'||k==='backspace')&&c)edit({op:'delete',id:c.id,ripple:!e.shiftKey});
   else if(k==='d'&&mod&&c)edit({op:'duplicate',id:c.id});
   else if(k==='enter'&&c)details(c);
   else if(k==='home')h.seek(1);
   else if(k==='end')h.seek(S.count(v));
   else if(right||left){
    const step=(right?1:-1)*(e.shiftKey?10:1);
    if(row&&e.altKey)edit({op:'moveKey',...key,frame:row.frame+step},row.frame+step);
    else if(c&&e.altKey)edit({op:'reorder',id:c.id,index:v.sequence.indexOf(c)+(right?1:-1)});
    else {h.seek(h.getFrame()+step);h.fields();}
   }else return;
   e.preventDefault();e.stopPropagation();
   if(!rail.contains(document.activeElement)&&!editBox)rail.focus({preventScroll:true});
  }
  const self={h,apply,visible,railVisible,objectActive,placement,placementPrompt,rememberFrame,checkpoint,selectActor:()=>{selected='';resetFocus();lastModel='';refresh();checkpoint();},prompt,refresh,close,clock,changed,resumeView,reset:()=>{takeId='';lastDraft='';resetFocus();},selected:()=>selected};
  currentDesk=self;
  area.hidden=tools.hidden=true;
  input.type='text';input.autocomplete='off';input.maxLength=1300;input.spellcheck=true;
  input.placeholder='Walk in from the left, wave, then look at the camera…';set(input,'Direct this character');
  go.type='submit';
  form.append(tryExample,input,ai,stop,go);
  form.onsubmit=e=>{e.preventDefault();directInput();};
  form.onkeydown=e=>{if((e.ctrlKey||e.metaKey)&&e.key==='Enter'){e.preventDefault();e.stopPropagation();directInput(true);}};
  set(picked,'Edit selected movement');picked.type='button';picked.onclick=()=>details();
  tools.append(placement.strip,add,picked,editButton,splitButton,expandButton,snapButton,
   buttonFor('','Zoom out of animation','minus',()=>scale(zoom/1.5)),zoomButton,
   buttonFor('','Zoom into animation','add',()=>scale(zoom*1.5)),saveButton);
  transport.append(tools);
  tip.setAttribute('aria-live','polite');tip.hidden=true;
  rail.tabIndex=0;rail.setAttribute('aria-label','Animation timeline');
  rail.onpointerdown=drag;rail.onkeydown=shortcuts;
  rail.oncontextmenu=e=>{
   if(objectActive()){e.stopPropagation();e.preventDefault();placement.preset(e);return;}
   if(e.target.closest('.motion-dot,.motion-block'))return;
   const track=e.target.closest('.motion-lane')?.dataset.track;
   if(track==='gesture')return gestureMenu(e);
   if(track&&track!=='body'){
    const f=S.clamp(Math.floor((e.clientX-rail.getBoundingClientRect().left)/railWidth*S.count(h.read()))+1,1,S.count(h.read()));
    sceneDesk.pop(e,names[track]+' · frame '+f,[['Set keyframe…',icons.key,()=>{h.seek(f);h.openTrack?.(track);}],
     ['Direct this track…','ai',()=>prefill('Set the '+names[track].toLowerCase()+' at frame '+f+' to '),'ai']]);
   }else addMenu(e);
  };
  scroller.addEventListener('wheel',e=>{
   if(!e.ctrlKey&&!e.metaKey)return;
   e.preventDefault();e.stopPropagation();scale(zoom*(e.deltaY<0?1.25:.8),e.clientX);
  },{passive:false});
  scroller.append(rail);table.append(heads,scroller);area.append(table,tip,form);
  transport.after(area);area.addEventListener('keydown',e=>{if(e.key==='Escape'&&editBox){e.stopPropagation();e.preventDefault();resetFocus();picked.focus();}});
  h.pane.addEventListener('pointerdown',e=>{if(editBox&&!editBox.contains(e.target)&&!e.target.closest('.motion-tools'))resetFocus();});
  const observer=new ResizeObserver(entries=>{if(railVisible()&&entries[0].contentRect.width&&Math.abs(scroller.clientWidth*zoom-railWidth)>.5)build();});
  observer.observe(scroller);
  refresh();
  return self;
 }
 function connected(){
  if(!currentDesk?.visible()||currentDesk.h.artist?.())return null;
  return {owner:currentDesk,source:currentDesk.h.source(),value:cp(currentDesk.h.read())};
 }
 async function amend(owner,expected,next,check=()=>true){
  if(!owner||!Array.isArray(next?.sequence))throw Error('Select a performance first.');
  const original=serial(expected),value=cp(expected);
  value.sequence=cp(next.sequence);
  await checked(value);
  if(currentDesk!==owner||!owner.visible()||serial(owner.h.read())!==original||!check())throw Error('The performance changed. Request a new preview.');
  owner.h.pause();owner.h.mutate(d=>{d.sequence=value.sequence;},'',true);
  return true;
 }
 return {attach,prompt,context,serialize,restore,open,resume,recentFor,connected,amend,accept};
})();
