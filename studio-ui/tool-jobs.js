'use strict';
// Tools that run beside Studio. Each one is a panel here, a name in Rust and
// nothing else. crates/CONNECTING.md explains how to add one.
const toolDesk=(()=>{
 let ui=null,jobs=new Map(),owner,polling=0,view=null,bar=null,lost={count:0,bytes:0};
 // A start that has not answered yet, by tool and subject. The panel shows it at once.
 const starts=new Map(),slot=(tool,subject)=>tool+'|'+subject;
 const open=j=>['queued','running'].includes(j?.status);
 const who=()=>({id:projectDesk.summary()?.id??null,open:projectDesk.windowTicket()});
 const same=(a,b)=>a.id===b.id&&a.open===b.open;
 const ask=(action,args,project)=>native('studio_tool',{action,args,project});
 const all=()=>[...jobs.values()];
 // One recording can hold several sound tracks, each with its own words.
 const about=j=>j.subject+(j.tool==='words'&&j.asked?.track?'#'+j.asked.track:'');
 const of=(tool,subject)=>all().filter(j=>j.tool===tool&&about(j)===subject);
 const latest=(tool,subject)=>of(tool,subject).at(-1);
 const files=j=>j?.result?.files||[];
 const plural=(n,one,many=one+'s')=>n+' '+(n===1?one:many);
 const clock=s=>{const n=Math.max(0,s),m=Math.floor(n/60);return m+':'+(n%60).toFixed(1).padStart(4,'0');};
 const span=s=>s<60?plural(Math.max(1,Math.round(s)),'second'):plural(Math.round(s/60),'minute');
 const when=t=>new Date(t).toLocaleString([],{day:'numeric',month:'short',hour:'2-digit',minute:'2-digit'});
 const task=(b,key)=>{b.dataset.task=key;return b;};
 function keep(list,project){
  // A different project starts with nothing from the last one.
  if(!owner||!same(owner,project)){
   if(owner?.id&&owner.id!==project.id)leave();
   jobs=new Map();owner=project;lost={count:0,bytes:0};
  }
  for(const j of list)jobs.set(j.id,j);
 }
 function leave(){starts.clear();closeBar(false);captionDesk.reset();if(view?.wrap.isConnected)ui.close();view=null;}
 async function refresh(){
  const project=who();
  if(!project.id){keep([],project);return;}
  const list=await ask('watch',{},project);
  if(!same(project,who()))return;
  const before=jobs;
  jobs=new Map();keep(list.jobs.reverse(),project);lost=list.lost||lost;
  for(const j of all())if(open(before.get(j.id))&&!open(j)&&!showing(j))tell(j);
 }
 const showing=j=>!!(view?.wrap.getClientRects().length&&view.tool===j.tool&&view.subject===j.subject||bar?.box.getClientRects().length&&j.tool==='shots'&&bar.asset===j.subject||j.tool==='words'&&captionDesk.shows(j.subject));
 // How many of the versions that were asked for exist.
 function count(j){
  const made=files(j).length,all=j.status==='done'?made+(j.result.failed?.length||0):j.asked?.places?.length||made;
  return {made,all,text:made<all?made+' of '+all+' versions made':plural(made,'version')+' ready'};
 }
 function tell(j){
  const words=j.tool==='shots'?'Cuts in '+j.title+' are ready':j.tool==='words'?'The words in '+j.title+' are ready':j.tool==='check'?'The check of '+j.title+' is ready':j.title+': '+count(j).text;
  if(j.status==='done')toast(words);
  else if(j.status==='failed')toast(j.title+': '+j.error+(files(j).length?' '+count(j).text+'.':''));
  else return;
  const home=owner,b=ui.btn('Show',null,()=>{$('toast').hidden=true;if(same(home,who()))return reveal(j);},'Show','toast-show');
  $('toast').append(b);
  // Long enough to reach with the keyboard.
  clearTimeout(toastTimer);toastTimer=setTimeout(()=>{if($('toast').contains(b)&&!$('toast').contains(document.activeElement))$('toast').hidden=true;},9000);
 }
 function reveal(j){
  if(j.tool==='check')return openCheck(j.subject,j.title);
  if(j.tool==='versions')return openVersions(j.subject,j.title);
  // First a clip that can show this result, then any other one of the recording, which says itself why it cannot.
  const own=c=>j.tool==='words'?c.asset+(c.audioTrack?'#'+c.audioTrack:'')===about(j):c.asset===j.subject;
  const c=ui.reach((c,a)=>own(c)&&(j.tool==='words'?c.speed!==0&&!c.reverse&&!c.detached:searchable(c,a)))||ui.reach(own);
  if(!c)throw Error('That clip is no longer in this movie. Its result is kept.');
  ui.select(c.id);return j.tool==='words'?captionDesk.open(c.id):findCuts(c.id);
 }
 function changed(){captionDesk.draw();view?.draw();bar?.draw();ui?.queueChanged();}
 async function poll(){
  const mine=++polling;
  for(let quiet=0;mine===polling;){
   await new Promise(r=>setTimeout(r,450));
   if(mine!==polling)return;
   try{await refresh();quiet=0;}
   catch(e){if(++quiet>20)return;continue;}
   changed();
   if(!all().some(j=>open(j)||j.unsaved))return;
  }
 }
 async function look(){
  await refresh();
  if(all().some(j=>open(j)||j.unsaved))poll();
 }
 async function send(args,action){
  const stay=projectDesk.stay();
  await projectDesk.flush();
  if(!projectDesk.summary()){projectDesk.touch();await projectDesk.save();}
  stay();
  const project=who(),job=await ask(action,args,project);
  stay();keep([job],project);poll();
  return job;
 }
 // Say "Starting" first, then ask. A slow computer never looks like a dead button.
 async function start(tool,subject,args,action='start'){
  keep([],who());
  const key=slot(tool,subject);
  if(starts.get(key)&&!starts.get(key).error)return;
  const s={at:performance.now()};starts.set(key,s);changed();
  try{
   const job=await send(args,action);
   if(starts.get(key)===s)starts.delete(key);
   if(s.stop)await cancel(job);
  }catch(e){
   if(starts.get(key)!==s)return;
   if(s.stop)starts.delete(key);else s.error=String(e.message||e);
  }
  changed();
 }
 async function cancel(j){const project=who(),next=await ask('cancel',{id:j.id},project);if(same(project,who()))keep([next],project);changed();poll();}
 function stop(tool,subject){
  const s=starts.get(slot(tool,subject)),j=latest(tool,subject);
  if(s&&!s.error){s.stop=true;changed();}else if(open(j))return cancel(j);
 }
 const busy=(tool,subject)=>{const s=starts.get(slot(tool,subject));return s&&!s.error||open(latest(tool,subject));};
 // What a waiting or running job says. The time is not announced again and again.
 function progress(tool,subject){
  const s=starts.get(slot(tool,subject)),j=s?null:latest(tool,subject),front=j?.status==='queued'&&j.behind;
  if(s?.stop)return {line:'Cancelling',time:''};
  if(front){
   const names={words:'the words in ',shots:'cuts in ',check:'the check of ',versions:'versions of '};
   return {line:'Waiting for '+(front.own?(names[front.tool]||'')+front.title:'work in another project'),time:'',front:front.own&&jobs.get(front.id)};
  }
  if(!j||j.status==='queued')return {line:'Starting',time:''};
  const p=j.progress,t=j.seconds||0,left=p>=.15&&p<1&&t>=8?t*(1-p)/p:0;
  return {line:(j.stage||'Working')+(p==null?'':' · '+Math.round(p*100)+'%'),value:p,time:span(t)+' so far'+(left?' · about '+span(left)+' left':'')};
 }

 // One panel for one tool and one export. It redraws only when something
 // finished or started, so reading and keyboard focus are not disturbed.
 function sheet(tool,subject,title,draw){
  keep([],who());
  const wrap=ui.body(),state=ui.el('div','tool-state');wrap.append(state);wrap.classList.add('tool-sheet');
  let drawn='',line,time,meter,go;
  const mine={wrap,tool,subject,state,title,redraw(){drawn='';mine.draw();},draw(){
   if(!wrap.isConnected){if(view===mine)view=null;return;}
   const s=starts.get(slot(tool,subject)),now=[s&&(s.error||(s.stop?'stop':'start')),...of(tool,subject).map(j=>j.id+j.status+j.unsaved),mine.extra?.()].join();
   if(drawn!==now){
    const held=state.contains(document.activeElement)?document.activeElement:null,key=held?.dataset.task,first=!drawn;
    drawn=now;state.replaceChildren();line=null;
    if(busy(tool,subject)){
     const box=ui.el('div','tool-busy');
     line=ui.el('p','tool-line strong');ui.attr(line,'role','status');time=ui.el('p','tool-line');
     meter=ui.el('progress');meter.max=1;ui.attr(meter,'aria-label',title+' progress');
     go=ui.btn('Show it','list',()=>{const f=progress(tool,subject).front;if(f)return reveal(f);},'Show it');
     box.append(line,meter,time,ui.row(task(ui.btn('Cancel','close',()=>stop(tool,subject),'Cancel'),'stop'),go),ui.el('p','tool-line small','You can close this and keep editing.'));
     state.append(box);
    }
    draw(state,s?.error);
    if(held)((key&&state.querySelector('[data-task="'+key+'"]'))||state.querySelector('button:not([hidden]):not(:disabled)'))?.focus({preventScroll:true});
    else if(first)wrap.parentElement.scrollTop=0;
   }
   if(line){
    const p=progress(tool,subject);
    if(line.textContent!==p.line)line.textContent=p.line;
    time.textContent=p.time;time.hidden=!p.time;go.hidden=!p.front;
    meter.hidden=p.value==null;if(p.value!=null)meter.value=p.value;
   }
  }};
  view=mine;ui.panel(tool,title,wrap,()=>{if(view===mine)view=null;});mine.draw();
  return mine;
 }
 function details(state,text,...parts){const d=ui.el('details','tool-more');d.append(ui.el('summary','',text),...parts);state.append(d);return d;}
 // Why it stopped, in plain words, with the one thing that can help.
 function trouble(state,j,error,again){
  const kept=files(j).length,text=error||(j.status==='cancelled'?(kept?'Cancelled. What was already finished is kept.':'Cancelled. Nothing was changed.'):j.error||'This did not finish.');
  const p=ui.el('p','tool-line strong',text);ui.attr(p,'role','status');state.append(p);
  if(!error&&j.unreadable&&j.tool!=='shots')state.append(ui.row(task(ui.btn('Export again','export',ui.exportMovie,'Export again','commit'),'again')));
  else if(again)state.append(ui.row(task(ui.btn('Try again','redo',again,'Try again','commit'),'again')));
  if(!error&&j.detail)details(state,'Details',ui.el('p','muted',j.detail));
 }
 const unsaved=(state,j)=>{if(j.unsaved){const p=ui.el('p','tool-line strong','Studio cannot save this result yet. '+(files(j).length?'Save copies of the files before you close Studio.':'Keep Studio open and free some space.'));ui.attr(p,'role','alert');state.append(p);}};
 // The way back, with focus on the button that led here.
 async function back(key){
  await ui.queue();
  document.querySelector('#movieQueueList [data-task="'+key+'"]')?.focus({preventScroll:true});
 }
 // Two steps for something that cannot be undone.
 function removal(key,text,sure,run){
  const box=ui.row();
  const rest=()=>box.replaceChildren(task(ui.btn(text,'remove',()=>{
   const yes=task(ui.btn(sure,'remove',async()=>{await run();await refresh();changed();view?.redraw();},sure,'tool-danger'),key),no=task(ui.btn('Keep','close',()=>{rest();box.querySelector('button').focus();},'Keep'),key+'-no');
   box.replaceChildren(yes,no);no.focus();
  },text),key));
  rest();return box;
 }
 const remove=j=>ask('remove',{id:j.id},who());

 // --- Find cuts -----------------------------------------------------------
 // The first timeline frame that shows the new shot, or null when this clip
 // does not reach it. A tool rounds to a thousandth of a second.
 function frameOf(c,time,fps){
  const speed=c.speed??1;if(!(speed>0))return null;
  const x=(time-(c.src||0))*fps/speed,near=.05;
  const f=c.reverse?movieModel.end(c)-Math.ceil(x-near):c.at+Math.ceil(x-near);
  return f>c.at&&f<movieModel.end(c)?f:null;
 }
 // Later cuts first, so each split leaves the piece before it under its own ID.
 function splitAll(data,marks){
  const made=[],seen=new Set();
  for(const m of [...marks].sort((a,b)=>b.frame-a.frame)){
   if(seen.has(m.clip+':'+m.frame))continue;
   seen.add(m.clip+':'+m.frame);made.push(movieModel.splitGroup(data,m.clip,m.frame));
  }
  return made;
 }
 const stamp=a=>[a?.path,a?.size,a?.modified].join('|');
 const matches=(source,size,modified)=>(size==null||size===source?.size)&&(!modified||String(modified)===String(source?.modified));
 const fits=(j,a)=>!!a&&!a.offline&&matches(j.source,a.size,a.modified);
 const searchable=(c,a)=>c?.kind==='video'&&a&&!a.offline&&a.kind!=='image'&&c.speed!==0;
 const reasons={Dissolve:'Slow change. A zoom or moving light can look the same.',Fade:'Goes dark or light. The scene may do that itself.',Cut:'Sudden change. A flash can look the same.'};
 async function findCuts(id){
  const c=ui.clip(id),a=ui.media(c),stay=projectDesk.stay();
  if(!c||!a||a.offline)throw Error('Find the file of this clip first.');
  if(c.speed===0)throw Error('This clip holds one frame, so it has no cuts.');
  const mine=openBar(c,a);
  try{await look();stay();}catch(e){if(bar===mine)closeBar();throw e;}
  if(bar!==mine)return;
  mine.ready=true;
  const job=latest('shots',a.id);
  if(!job||!open(job)&&!(job.status==='done'&&fits(job,a)))await start('shots',a.id,mine.args);
  else changed();
 }
 function closeBar(focus=true){
  if(!bar)return;
  const old=bar;bar=null;ui.dock(null);ui.redraw();
  if(focus)ui.focusClip([...old.pieces].reverse().find(id=>ui.clip(id))||old.clip);
 }
 // A slim bar under the picture. The marks themselves are on the clip.
 function openBar(c,a){
  // Another project may have opened since the last look. Leave it before this one starts.
  keep([],who());if(bar)closeBar(false);captionDesk.close(false);
  const box=ui.el('section','tool-bar'),note=ui.el('p','tool-line'),mine={box,clip:c.id,asset:a.id,movie:ui.movie(),mark:stamp(a),pieces:new Set([c.id]),
   args:{tool:'shots',media:{id:a.id,grant:a.grant||'',size:a.size??null,modified:a.modified||null}},byClip:new Map()};
  ui.attr(box,'aria-label','Find cuts');ui.attr(note,'role','status');
  const ignored=new Set(),shots=new Map();
  let marks=[],picked=null,undoAt=null,drawn='',time=null,note2='';
  const job=()=>{const j=latest('shots',a.id);return j?.status==='done'&&fits(j,a)?j:null;};
  const button=(...x)=>ui.btn(...x);
  const every=button('Split at all sure cuts','cut',()=>split(waiting().filter(m=>m.cut.sure),true),'Split','commit');
  const previous=button('Previous cut','back',()=>step(-1)),next=button('Next cut','next',()=>step(1));
  const now=ui.el('div','tool-now');now.tabIndex=0;ui.attr(now,'role','slider');ui.attr(now,'aria-label','Cut');
  const pair=ui.el('span','tool-pair'),images=['Before','After'].map(t=>{const f=ui.el('span','tool-frame'),i=ui.el('img');i.alt=t+' the cut';i.hidden=true;f.append(i,ui.el('small','',t));pair.append(f);return i;});
  const words=ui.el('span','tool-words'),head=ui.el('strong'),why=ui.el('small','muted');words.append(head,why);now.append(pair,words);
  const hear=button('Play around this cut · Space','play',around),here=button('Split here','split',()=>split([picked]),'Split here'),
   no=button('Not a cut','close',()=>{const at=picked;ignored.add(at.index);step(1,at);},'Not a cut');
  const back=button('Undo','undo',()=>{ui.undo();(waiting().length?now:shut).focus();},'Undo');
  const again=button('Try again','redo',()=>start('shots',a.id,mine.args),'Try again'),halt=button('Cancel','close',()=>mine.ready?stop('shots',a.id):closeBar(),'Cancel');
  const front=button('Show it','list',()=>{const f=progress('shots',a.id).front;if(f)return reveal(f);},'Show it');
  const shut=button('Close Find cuts','close',()=>closeBar());shut.classList.add('tool-shut');
  const nav=ui.el('div','tool-nav');nav.append(previous,now,next,hear,here,no);
  box.append(note,every,back,nav,front,halt,again,shut);
  // Look each mark up in the timeline as it is now, never as it was.
  function read(){
   const j=job(),clips=[...mine.pieces].map(id=>ui.clip(id)).filter(c=>c&&c.asset===a.id);
   marks=(j?.result.cuts||[]).map((cut,index)=>{
    for(const c of clips){const frame=frameOf(c,cut.time,ui.fps());if(frame!=null)return {cut,index,clip:c.id,frame};}
    return {cut,index,frame:null,split:clips.length>1&&clips.some(c=>edgeGap(c,cut.time)<=1)};
   });
   mine.byClip=new Map();
   for(const m of waiting()){if(!mine.byClip.has(m.clip))mine.byClip.set(m.clip,[]);mine.byClip.get(m.clip).push(m);}
   if(picked)picked=waiting().find(m=>m.index===picked.index)||null;
  }
  const waiting=()=>marks.filter(m=>m.frame!=null&&!ignored.has(m.index));
  function edgeGap(c,t){
   const x=(t-(c.src||0))*ui.fps()/(c.speed||1);
   return Math.min(Math.abs(x),Math.abs(x-c.n));
  }
  function check(){
   if(ui.movie()!==mine.movie||stamp(ui.asset(a.id))!==mine.mark)throw Error('This clip changed. Open Find cuts again.');
  }
  function split(list,many=false){
   check();
   const use=list.map(m=>m&&marks[m.index]).filter(m=>m?.frame!=null),from=use[0]?.index;
   if(!use.length)throw Error('Those cuts are already split or outside this clip.');
   let ids=[];
   const made=ui.edit(use.length===1?'Split at cut':'Split at cuts',d=>{ids=splitAll(d,use);return ids.at(-1);});
   for(const id of ids)mine.pieces.add(id);
   ui.select(made);undoAt=ui.revision();picked=null;read();
   note2=use.length===1?'Split. ':'Split at '+use.length+' cuts. ';
   const after=!many&&(waiting().find(m=>m.index>from)||waiting()[0]);
   if(after)pick(after);else draw();
   ui.redraw();
   if(after)now.focus();else back.focus();
  }
  function pick(m){
   picked=m;note2='';ui.showAt(m.frame,true);draw();ui.redraw();void frames(m);
  }
  function step(way,from=picked){
   read();
   const list=waiting(),at=from?.index??(way>0?-1:Infinity);
   const m=way>0?list.find(m=>m.index>at)||list.at(-1):list.findLast(m=>m.index<at)||list[0];
   if(m)pick(m);else{picked=null;draw();ui.redraw();}
   (m?now:shut).focus();
  }
  function around(){
   if(!picked)return;
   const half=Math.round(ui.fps()/2);
   ui.listen(Math.max(0,picked.frame-half),picked.frame+half,picked.frame);
  }
  // The last frame before the change and the first one after it.
  async function frames(m){
   const show=got=>{if(picked?.index!==m.index)return;images.forEach((img,i)=>{img.hidden=!got?.[i];if(got?.[i])img.src=got[i];});};
   show(shots.get(m.index));
   if(shots.has(m.index))return;
   for(let n=0;n<5&&bar===mine&&picked?.index===m.index;n++){
    let got=null;
    try{check();got=await ui.pictures(a.id,[Math.max(0,m.cut.start-.05),Math.min(job().result.duration-.02,m.cut.end+.05)]);}catch{}
    if(got?.[0]&&got[1]){shots.set(m.index,got);show(got);return;}
    // A busy computer can miss a picture.
    await new Promise(r=>setTimeout(r,1200));
   }
  }
  function draw(){
   if(ui.movie()!==mine.movie){closeBar(false);return;}
   const j=latest('shots',a.id),s=starts.get(slot('shots',a.id)),done=job(),working=!done||!mine.ready||busy('shots',a.id);
   const held=box.contains(document.activeElement)?document.activeElement:null;
   const failed=mine.ready&&!busy('shots',a.id)&&!done&&(s?.error||j&&!open(j));
   for(const b of [every,back,nav])b.hidden=working;
   front.hidden=!working||!!failed||!mine.ready||!progress('shots',a.id).front;
   halt.hidden=!working||!!failed;again.hidden=!failed||!!j?.unreadable&&!s?.error;
   if(working){
    const p=mine.ready?progress('shots',a.id):{line:'Starting',time:''};
    const text=failed?s?.error||(j.status==='cancelled'?'Cancelled. Nothing was changed.':j.error||'This did not finish.'):p.line;
    if(note.textContent!==text)note.textContent=text;
    note.title=failed&&j?.detail||'';
    if(!time){time=ui.el('small','muted');note.after(time);}
    time.textContent=failed?'':[p.time,'You can close this and keep editing.'].filter(Boolean).join(' · ');
   }else{
    time?.remove();time=null;note.title='';
    if(drawn!==done.id){drawn=done.id;read();ui.redraw();}
    const list=waiting(),sure=list.filter(m=>m.cut.sure).length,maybe=list.length-sure,outside=marks.filter(m=>m.frame==null&&!m.split).length;
    const text=note2+(!marks.length?'No cuts found. This looks like one shot.':!list.length?(marks.length===outside?'No cuts inside this part of the clip.':'Nothing left to split.'):
     [sure&&plural(sure,'sure cut'),maybe&&maybe+' to check'].filter(Boolean).join(', ')+'.')+(outside&&list.length?' '+outside+' more outside this clip.':'');
    if(note.textContent!==text)note.textContent=text;
    const label=sure===1?'Split at the sure cut':'Split at all '+sure+' sure cuts';
    every.querySelector('.action-label').textContent=label;ui.attr(every,'aria-label',label);every.title=label;
    every.hidden=!sure;nav.hidden=!list.length;back.hidden=undoAt!==ui.revision();
    here.disabled=no.disabled=hear.disabled=!picked;pair.hidden=!picked;
    const i=picked?list.findIndex(m=>m.index===picked.index):-1;
    head.textContent=picked?(picked.cut.kind+(picked.cut.sure?' ':'? ')+clock(picked.cut.time)+' · '+(i+1)+' of '+list.length):'Go through '+plural(list.length,'cut');
    why.textContent=picked?(picked.cut.sure?'Sure':'Not sure. '+reasons[picked.cut.kind]):'Arrow keys move, Space plays';why.title=why.textContent;
    ui.attr(now,'aria-valuemin',list.length?1:0);ui.attr(now,'aria-valuemax',list.length);ui.attr(now,'aria-valuenow',i+1);
    ui.attr(now,'aria-valuetext',picked?head.textContent+'. '+why.textContent:head.textContent);
   }
   if(held&&(held.disabled||!held.getClientRects().length))(working?failed?again.hidden?shut:again:halt:nav.hidden?shut:now).focus({preventScroll:true});
  }
  Object.assign(mine,{box,draw,read:()=>{read();draw();},pick:i=>{const m=waiting().find(m=>m.index===i);if(m){pick(m);now.focus({preventScroll:true});}},
   selected:()=>picked?.index,
   keys(e){
    if(e.key==='Escape'){closeBar();return true;}
    if(e.target!==now||e.ctrlKey||e.altKey||e.metaKey||e.shiftKey)return false;
    const list=waiting(),end={Home:list[0],End:list.at(-1)}[e.key];
    if(end)pick(end);
    else if(['ArrowRight','ArrowDown'].includes(e.key))step(1);
    else if(['ArrowLeft','ArrowUp'].includes(e.key))step(-1);
    else if(e.key===' ')around();
    else if(e.key==='Enter'&&picked)guarded(()=>split([picked]))();
    else return false;
    return true;
   }});
  bar=mine;ui.dock(box);draw();halt.focus({preventScroll:true});
  return mine;
 }

 // --- Finished exports ----------------------------------------------------
 const SOUND=/\.(?:wav|mp3|m4a|flac|ogg|opus|aac|aiff|caf|mp2|ac3)$/i,MOVIE=/\.(?:mp4|mov|mkv|webm|avi|ts)$/i;
 const PLACES=[['youtube-1080p','YouTube 1080p','Widescreen, for most sites',16/9],['youtube-4k','YouTube 4K','Widescreen in 4K',16/9],
  ['vertical','Vertical short','Shorts, Reels and TikTok',9/16],['square','Square','For feeds',1],['podcast','Podcast sound','MP3 at podcast loudness'],
  ['master','High-quality copy','Large ProRes file for more editing']];
 // Is the export still the file that was checked? Null when it is gone.
 const unchanged=(j,x)=>!x?.made?null:x.made.file?matches(j.source,x.made.file.size,x.made.file.modified):null;
 function findings(state,j,x,title){
  const r=j.result,fresh=unchanged(j,x),n=r.found.length;
  if(fresh!==true)state.append(ui.el('p','tool-line strong tool-warn',fresh===false?'This file changed after the check, so the result below is old.':'This export has moved or was deleted. The result below is from '+when(j.created)+'.'));
  const line=ui.el('p','tool-line strong',n?plural(n,'thing')+' to look at':'No problems found');ui.attr(line,'role','status');state.append(line);
  if(n){
   const list=ui.el('ul','tool-list found'),buttons=[];
   for(const f of r.found.slice(0,200)){
    const li=ui.el('li'),at=f.start==null?'':f.end-f.start>=.1?clock(f.start)+' to '+clock(f.end):'at '+clock(f.start);
    if(at&&fresh){
     const b=ui.btn(f.text+', '+at,null,()=>play(f),f.text,'tool-finding');b.append(ui.el('small','muted',at));
     b.tabIndex=buttons.length?-1:0;buttons.push(b);li.append(b);
    }else{li.append(f.text);if(at)li.append(ui.el('small','muted',at));}
    list.append(li);
   }
   if(n>200)list.append(ui.el('li','muted',(n-200)+' more'));
   list.onkeydown=e=>{
    const i=buttons.indexOf(document.activeElement),to={ArrowDown:i+1,ArrowUp:i-1,Home:0,End:buttons.length-1}[e.key];
    if(i<0||to==null||!buttons[to])return;
    e.preventDefault();e.stopPropagation();buttons[i].tabIndex=-1;buttons[to].tabIndex=0;buttons[to].focus();
   };
   state.append(list);
   if(buttons.length)state.append(ui.el('p','tool-line small','Choose one to play it from just before.'));
  }
  // On the timeline while it is still the edit that was exported, else the export itself.
  function play(f){
   const early=Math.max(0,f.start-1),late=Math.min(f.end,f.start+4)+1;
   if(ui.unedited(x.made)){const to=s=>ui.frames(x.made.start+s);return ui.listen(to(early),to(late),to(f.start));}
   ui.watch(x.result.path,title,early,()=>openCheck(j.subject,title));
  }
  state.append(ui.el('p','tool-line small','It cannot judge focus, color, spelling or lip sync.'));
  const lists=[['Looked at',r.checked],['Not checked',r.unchecked]].flatMap(([name,items])=>{
   if(!items.length)return [];
   const ul=ui.el('ul','tool-list');for(const t of items)ul.append(ui.el('li','',t));
   return [ui.el('h3','',name),ul];
  });
  details(state,'What was checked',...lists);
 }
 const checking=id=>start('check',id,{tool:'check',export:id});
 async function openCheck(id,title){
  let x=ui.exportOf(id);
  const mine=sheet('check',id,'Check of '+title,(state,error)=>{
   const last=latest('check',id),done=of('check',id).findLast(j=>j.status==='done'),working=busy('check',id);
   x=ui.exportOf(id);
   if(!working&&(error||last&&last!==done))trouble(state,last,error,done?null:()=>checking(id));
   if(done&&(!working||!last||last===done)){unsaved(state,done);findings(state,done,x,title);}
   if(!working){
    const row=ui.row();
    if(done&&x)row.append(task(ui.btn('Check again','redo',()=>checking(id),'Check again',unchanged(done,x)===true?'':'commit'),'again'));
    if(done&&x&&MOVIE.test(x.result?.name||''))row.append(task(ui.btn(offer(id),'film',()=>makeVersions(id,title),offer(id)),'versions'));
    row.append(task(ui.btn('Back to exports','back',()=>back('check-'+id),'Back to exports'),'back'));
    if(done&&x&&unchanged(done,x)&&!done.result.unchecked.every(t=>t!=='Overall loudness'))state.append(ui.el('p','tool-line small','Make versions also sets the loudness for you.'));
    state.append(row);
   }
  });
  mine.back=()=>back('check-'+id);mine.extra=()=>JSON.stringify(ui.exportOf(id)?.made?.file??null);
  // The file may have changed since the list was read.
  await ui.readExports();mine.draw();
  return mine;
 }
 async function checkFile(id,title){
  await openCheck(id,title);
  const last=latest('check',id);
  if(!busy('check',id)&&(!last||last.status!=='done'&&!of('check',id).some(j=>j.status==='done')))return checking(id);
 }
 const offer=id=>of('versions',id).some(j=>files(j).length)?'See versions':'Make versions';
 const paths=new Map();
 function versionRow(j,f,index,lead,title){
  const item=ui.el('div','movie-job tool-version'),key=j.id+'-'+index;
  const facts=[f.width?f.width+' × '+f.height:f.place==='podcast'||/\.mp3$/i.test(f.name)?'Sound':'',f.duration!=null&&clock(f.duration),ui.size(f.bytes)].filter(Boolean);
  const text=ui.el('div','tool-words');text.append(ui.el('strong','',f.label),ui.el('span','muted',facts.join(' · ')));
  if(f.cut)text.append(ui.el('span','tool-warn',f.cut));
  const thumb=ui.el('span','tool-thumb'),plays=f.place!=='master',bad=ui.el('p','tool-line strong');bad.hidden=true;
  const row=ui.row();
  const path=async()=>{if(!paths.has(key))paths.set(key,(await ask('look',{id:j.id,index},who())).path);return paths.get(key);};
  if(plays)row.append(task(ui.btn('Play '+f.label,'play',async()=>ui.watch(await path(),f.label+' of '+title,0,()=>openVersions(j.subject,title)),'Play'),'play-'+key));
  row.append(task(ui.btn('Save a copy of '+f.label,'export',async()=>{
   if((await ask('save',{id:j.id,index},who())).saved)toast('Saved '+f.label);
  },'Save a copy',lead?'commit':''),'save-'+key));
  item.append(thumb,text,row,bad);
  if(f.notes?.length)details(item,'Details',...f.notes.map(n=>ui.el('p','muted',n)));
  thumb.append(ui.icon(f.width||f.place!=='podcast'?'film':'audio'));
  path().then(p=>{
   if(!plays||f.place==='podcast'||!thumb.isConnected)return;
   const v=ui.el('video');v.muted=true;v.preload='metadata';v.tabIndex=-1;ui.attr(v,'aria-hidden','true');
   v.onloadedmetadata=()=>{v.currentTime=Math.min(1,(v.duration||0)/2);};
   v.onseeked=()=>thumb.replaceChildren(v);v.onerror=()=>v.remove();v.src=ui.source(p);thumb.append(v);
  }).catch(e=>{bad.textContent=String(e.message||e);bad.hidden=false;for(const b of row.querySelectorAll('button'))b.disabled=true;});
  return item;
 }
 function openVersions(id,title){
  const mine=sheet('versions',id,'Versions of '+title,(state,error)=>{
   const list=of('versions',id),last=list.at(-1),made=list.filter(j=>files(j).length).reverse(),working=busy('versions',id),x=ui.exportOf(id);
   if(!working&&(error||last&&last.status!=='done'))trouble(state,last||{},error,last&&!error?()=>start('versions',id,{id:last.id},'retry'):()=>choose(id,title));
   if(made.length){
    const total=made.reduce((n,j)=>n+files(j).length,0),line=ui.el('p','tool-line strong',made.length===1?count(made[0]).text:plural(total,'version')+' ready');
    ui.attr(line,'role','status');state.append(line);
   }
   if(!working){
    const row=ui.row();
    if(x)row.append(task(ui.btn('Make other versions','new',()=>choose(id,title),'Make other versions'),'other'));
    row.append(task(ui.btn('Back to exports','back',()=>back('versions-'+id),'Back to exports'),'back'));state.append(row);
   }
   made.forEach((j,n)=>{
    unsaved(state,j);
    if(made.length>1)state.append(ui.el('h3','','Made '+when(j.created)));
    files(j).forEach((f,i)=>state.append(versionRow(j,f,i,!n&&!i,title)));
    for(const f of j.result.failed||[]){
     const item=ui.el('div','movie-job');item.append(ui.el('strong','',f.label+' was not made'),ui.el('p','muted',f.error));
     if(f.detail)details(item,'Details',ui.el('p','muted',f.detail));state.append(item);
    }
    const size=ui.size(j.bytes);
    state.append(removal('remove-'+j.id,'Remove '+plural(files(j).length,'file')+' · '+size,'Remove '+size+' for good',()=>remove(j)));
   });
   if(last?.status==='failed'&&!files(last).length)for(const f of last.result?.failed||[])state.append(ui.el('p','muted',f.label+': '+f.error));
  });
  mine.back=()=>back('versions-'+id);
  return mine;
 }
 async function makeVersions(id,title){
  if(busy('versions',id)||of('versions',id).some(j=>files(j).length||j.status==='failed'))return openVersions(id,title);
  return choose(id,title);
 }
 // Choose where it will be posted. A shape that differs shows what is lost.
 function choose(id,title){
  const x=ui.exportOf(id);if(!x)throw Error('This export has moved or was deleted.');
  const name=x.result?.name||'',info=x.made||{},sound=SOUND.test(name),mute=!!info.silent&&!sound,ratio=info.width/info.height||0;
  const last=latest('versions',id)?.asked,wrap=ui.body(),list=ui.el('div','tool-places');
  const chosen=new Set(last?.places||(sound?['podcast']:['youtube-1080p','vertical']));let framing=last?.framing||'blur';
  if(mute)chosen.delete('podcast');
  const go=task(ui.btn('Make versions','export',()=>{
   const args={tool:'versions',export:id,settings:{places:PLACES.map(p=>p[0]).filter(p=>chosen.has(p)),framing}};
   openVersions(id,title);return start('versions',id,args);
  },'Make','commit'),'go');
  const film=ui.el('video');film.muted=true;film.preload='auto';let frame=false;
  film.onloadedmetadata=()=>{film.currentTime=(film.duration||0)/2;};film.onseeked=()=>{frame=true;paint();};
  if(ratio&&x.result?.path&&!sound)film.src=ui.source(x.result.path);
  const pictures=[],differs=p=>p[3]&&ratio&&Math.abs(p[3]/ratio-1)>.02;
  const loses=p=>Math.round((1-Math.min(p[3]/ratio,ratio/p[3]))*100);
  function paint(){
   for(const [canvas,p] of pictures){
    const g=canvas.getContext('2d'),w=canvas.width,h=canvas.height;
    const put=cover=>{const s=(cover?Math.max:Math.min)(w/ratio,h),a=s*ratio;g.drawImage(film,(w-a)/2,(h-s)/2,a,s);};
    g.fillStyle='#000';g.fillRect(0,0,w,h);if(!frame)continue;
    if(framing==='blur'){g.save();g.filter='blur(7px) brightness(.7)';put(true);g.restore();}
    put(framing==='fill');
   }
  }
  function draw(){
   const held=list.contains(document.activeElement)&&document.activeElement.dataset.task;
   list.replaceChildren();pictures.length=0;let first=true;
   for(const p of PLACES.filter(p=>!sound||p[0]==='podcast')){
    const [key,text,about]=p,off=mute&&key==='podcast',row=ui.el('label','tool-place'),box=task(ui.el('input'),'place-'+key);
    box.type='checkbox';box.checked=chosen.has(key);box.value=key;box.disabled=off;
    box.onchange=()=>{box.checked?chosen.add(key):chosen.delete(key);draw();};
    const words=ui.el('span','',text);words.append(ui.el('small','muted',off?'This export is silent':about));row.append(box,words);list.append(row);
    if(!chosen.has(key)||!differs(p))continue;
    const part=ui.el('div','tool-framing'),canvas=ui.el('canvas'),side=ui.el('div','tool-words');
    canvas.height=108;canvas.width=Math.round(108*p[3]);if(canvas.width>192){canvas.height=Math.round(192/p[3]);canvas.width=192;}
    ui.attr(canvas,'role','img');ui.attr(canvas,'aria-label',text+' with this framing');pictures.push([canvas,p]);
    if(first)side.append(task(ui.choice('Framing',[['blur','Show everything, blurred sides'],['fit','Show everything, with bars'],['fill','Fill the frame, cut the edges']],framing,v=>{framing=v;draw();}),'framing'));
    first=false;
    side.append(ui.el('span',framing==='fill'?'tool-warn':'muted',framing==='fill'?loses(p)+'% of the picture is cut off':'Nothing is cut off'));
    part.append(canvas,side);list.append(part);
   }
   paint();
   const n=chosen.size,label=n?'Make '+plural(n,'version'):'Choose a version';
   go.disabled=!n;go.querySelector('.action-label').textContent=label;ui.attr(go,'aria-label',label);go.title=label;
   if(held)list.querySelector('[data-task="'+held+'"]')?.focus({preventScroll:true});
  }
  wrap.classList.add('tool-sheet');
  const foot=ui.el('div','tool-foot');foot.append(ui.row(go,task(ui.btn('Back','back',()=>of('versions',id).some(j=>files(j).length)?openVersions(id,title):back('versions-'+id),'Back'),'back')));
  wrap.append(ui.el('p','muted','Makes new files and sets the loudness. Your export stays as it is.'),list,foot);
  draw();const mine={wrap,draw(){},redraw(){},back:()=>back('versions-'+id)};
  ui.panel('versions','Make versions of '+title,wrap,()=>{film.removeAttribute('src');film.load();if(view===mine)view=null;});view=mine;
 }
 // What the Exports list shows for one finished movie or sound file.
 function exported(j){
  const name=j.result?.name||'',title=j.title||name;
  if(!SOUND.test(name)&&!MOVIE.test(name)&&!/\.gif$/i.test(name))return null;
  const check=of('check',j.id).findLast(c=>c.status==='done'),last=latest('check',j.id),fresh=check&&unchanged(check,j);
  const state=busy('check',j.id)?'Checking…':check?(fresh===false?'Changed after the check':check.result.found.length?plural(check.result.found.length,'thing')+' to look at':'No problems found'):
   last&&last.status!=='cancelled'?'The check did not finish':'Check this file';
  const list=of('versions',j.id),made=list.filter(v=>files(v).length),newest=list.at(-1),error=starts.get(slot('versions',j.id))?.error;
  const text=busy('versions',j.id)?'Making versions…':made.length?(made.length===1&&count(made[0]).made<count(made[0]).all?count(made[0]).text:'See versions'):
   error||newest&&['failed','interrupted'].includes(newest.status)?'Versions failed':'Make versions';
  // A tick would read as passed.
  const icon=!busy('check',j.id)&&state!=='Check this file'&&state!=='No problems found'?'alert':'check';
  return {check:task(ui.btn(state+' · '+name,icon,()=>checkFile(j.id,title),state,'tool-status'),'check-'+j.id),
   versions:task(ui.btn(text+' · '+name,'film',()=>makeVersions(j.id,title),text),'versions-'+j.id),
   more:check&&!busy('check',j.id)?[['Check again','redo',async()=>{await openCheck(j.id,title);return checking(j.id);}]]:[]};
 }
 // Checks and versions whose export is no longer here, and folders that can only be removed.
 function earlier(known){
  const old=new Map();
  for(const j of all().filter(j=>!['shots','words'].includes(j.tool)&&!known.has(j.subject)&&(open(j)||files(j).length)))old.set(j.subject,j);
  if(!old.size&&!lost.count)return null;
  const box=ui.el('section','tool-earlier');
  if(old.size)box.append(ui.el('h3','','Versions of exports that are gone'));
  for(const j of [...old.values()].reverse()){
   const item=ui.el('div','movie-job');
   item.append(ui.el('strong','',j.title),ui.el('span','muted',[open(j)?'Working':plural(of('versions',j.subject).reduce((n,v)=>n+files(v).length,0),'file'),when(j.created)].join(' · ')));
   const text=open(j)?'Open':'See versions';
   item.append(ui.row(task(ui.btn(text+' of '+j.title+', '+when(j.created),'film',()=>j.tool==='check'?openCheck(j.subject,j.title):openVersions(j.subject,j.title),text),'old-'+j.id)));box.append(item);
  }
  if(lost.count){
   const size=ui.size(lost.bytes),item=ui.el('div','movie-job');
   item.append(ui.el('strong','','Leftover files'),ui.el('span','muted',plural(lost.count,'folder')+' that Studio can no longer read · '+size),
    removal('lost','Remove leftovers','Remove '+size+' for good',()=>ask('remove-lost',{},who())));box.append(item);
  }
  return box;
 }
 // The clip a person means: the selected one, or the one under the playhead.
 function target(){
  const list=[ui.selected(),...ui.under()].filter(Boolean);
  return list.find(c=>searchable(c,ui.media(c)));
 }
 function cutsHere(){
  const c=target();if(!c)throw Error('Select a video clip on the timeline first.');
  ui.select(c.id);return findCuts(c.id);
 }
 async function newest(run){
  editorDesk.open();await ui.readExports();
  const j=ui.exports().find(j=>j.status==='done'&&exported(j));
  if(!j)throw Error('Export the movie first.');
  await look();return run(j.id,j.title||j.result.name);
 }
 function commands(add){
  if(!ui)return;
  add('Find cuts in this clip','Edit',()=>{editorDesk.open();return cutsHere();},'find cuts|scene detection|split at cuts|shots');
  add('Make captions from speech','Edit',()=>{editorDesk.open();return captionDesk.open();},'captions|subtitles|transcript|transcribe|srt|speech to text|words');
  add('Check this file','Outputs',()=>newest(checkFile),'check export|problems|quality|silence|black frames');
  add('Make versions','Outputs',()=>newest(makeVersions),'versions|vertical|square|youtube|podcast|shorts|reels');
 }
 function install(){
  if(panels.mode||ui||!native)return;
  // On the window, so it comes before the panel's own Escape, which only closes.
  addEventListener('keydown',e=>{
   if(e.key!=='Escape'||e.defaultPrevented||!view?.back||!view.wrap.isConnected||!$('utility').contains(e.target)||!$('modalBackdrop').hidden)return;
   e.preventDefault();e.stopImmediatePropagation();guarded(view.back)();
  },true);
  editorDesk.toolBridge(api=>{ui=api;
   captionDesk.install({ask,start,stop,busy,latest,of,progress,look,keep,who,same,plural,span,fits,alone:()=>{keep([],who());closeBar(false);},
    problem:(tool,subject)=>starts.get(slot(tool,subject))?.error||'',titleOf:id=>{const c=ui.clip(id);return c?.name||ui.media(c)?.name||'Clip';}},ui);return {
   captions:()=>captionDesk.open(),canCaption:()=>captionDesk.model.heard(ui.data(),ui.media).length>0,resized:captionDesk.resized,
   clip:(c,a)=>[...captionDesk.menu(c,a),...(searchable(c,a)?[['Find cuts','cuts',()=>findCuts(c.id)]]:[])],
   exported,earlier,cutsHere,canCut:()=>!!target(),
   edited:()=>{bar?.read();captionDesk.edited();},reset:()=>{starts.clear();closeBar(false);captionDesk.reset();},
   marks:c=>bar?.byClip.get(c.id)?.map(m=>({at:m.frame-c.at,index:m.index,sure:m.cut.sure,on:bar.selected()===m.index}))||[],
   mark:i=>bar?.pick(i),keys:e=>!!bar?.keys(e)||captionDesk.keys(e),
   // Exports still open when the tools cannot answer yet.
   opened:()=>look().then(()=>ui.queueChanged()).catch(()=>{}),
  };});
 }
 return {install,findCuts,checkFile,makeVersions,jobs:all,refresh:look,commands,model:{frameOf,splitAll}};
})();
