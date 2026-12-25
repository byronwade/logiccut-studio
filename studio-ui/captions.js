'use strict';
// Make captions: listen to the speech, show the words beside the picture, and
// put lines on the timeline. Nothing there changes until the person asks.
const captionDesk=(()=>{
 let ui=null,T=null,desk=null,setup=null;
 const loaded=new Map(),M=movieModel,TOOL='words',NOT_READY='Speech recognition is not set up on this computer.';
 const TIME=1,WORD=2;
 const STYLES=[
  ['box','Dark box',{font:'Sans',color:'#FFFFFF',background:'#000000',backgroundOpacity:.76},1,0],
  ['outline','Bold outline',{font:'Bold',color:'#FFFFFF',background:'#000000',backgroundOpacity:0},1.15,.09],
  ['yellow','Yellow',{font:'Bold',color:'#FFE14D',background:'#000000',backgroundOpacity:0},1.15,.09],
  ['light','Light box',{font:'Bold',color:'#15181D',background:'#FFFFFF',backgroundOpacity:.94},1,0]];
 const PLACES=[['bottom','Bottom'],['middle','Middle'],['top','Top']];
 const LANGUAGES=[['','Find out by listening'],['en','English'],['es','Spanish'],['fr','French'],['de','German'],['pt','Portuguese'],['it','Italian'],['nl','Dutch'],
  ['pl','Polish'],['tr','Turkish'],['uk','Ukrainian'],['ru','Russian'],['ar','Arabic'],['hi','Hindi'],['id','Indonesian'],['vi','Vietnamese'],['ja','Japanese'],['ko','Korean'],['zh','Chinese']];
 const short=s=>{const n=Math.max(0,Math.floor(s)),h=Math.floor(n/3600),m=Math.floor(n/60)%60;return (h?h+':'+String(m).padStart(2,'0'):m)+':'+String(n%60).padStart(2,'0');};
 const near=s=>s<8?'a few seconds':s<50?Math.ceil(s/10)*10+' seconds':s<90?'a minute':s<5400?Math.round(s/60)+' minutes':(s/3600).toFixed(1)+' hours';

 // --- Pure parts, also used by the checks -----------------------------------
 const plain=t=>t.normalize('NFKD').toLowerCase().replace(/[^\p{L}\p{N}]+/gu,'');
 // Where a moment of the source is on the timeline, in frames and parts of one.
 const spot=(c,t,fps)=>c.at+(t-(c.src||0))*fps/(c.speed??1);
 const plays=c=>c.speed!==0&&!c.reverse;
 // The clips whose sound a viewer hears as speech.
 function heard(data,media){
  const tracks=new Map(data.tracks.map(t=>[t.id,t])),solo=data.tracks.some(t=>t.solo);
  return data.clips.filter(c=>{
   const t=tracks.get(c.track),a=media(c);
   return ['audio','video'].includes(c.kind)&&t&&t.role!=='music'&&!t.mute&&(!solo||t.solo)&&!c.mute&&!c.detached&&!!a?.audio?.length&&!a.offline;
  });
 }
 const sourceKey=c=>c.asset+(c.audioTrack?'#'+c.audioTrack:'');
 // Long stretches without a word that the tool did not list itself. Loud noise can hide a
 // voice from it completely, so these are places to listen to as well.
 const QUIET=10;
 function without(set){
  const added=set.edits?.add||[],fix=set.edits?.fix||{},list=[];
  const taken=[...set.words.filter((_,i)=>fix[i]!=='').map(w=>[w[1],w[2]]),...added,...set.missed||[],...set.noisy||[]].sort((a,b)=>a[0]-b[0]);
  if(!taken.length)return list;
  let from=0;
  for(const [a,b] of [...taken,[set.duration||0,0]]){if(a-from>=QUIET)list.push([from,a]);from=Math.max(from,b);}
  return list;
 }
 // Every word as the edit plays it. A word belongs to the clip that holds its middle.
 function onTimeline(clips,sets,fps){
  const items=[],spots=[];
  for(const c of clips){
   const set=sets.get(sourceKey(c));if(!set||!plays(c))continue;
   const from=c.src||0,to=from+c.n*(c.speed??1)/fps,inside=(a,b)=>(a+b)/2>=from&&(a+b)/2<to;
   const at=t=>M.clamp(spot(c,t,fps),c.at,M.end(c)),fix=set.edits?.fix||{},ends=new Set(set.ends);
   const added=set.edits?.add||[];
   set.words.forEach(([text,a,b,flag],i)=>{
    if(!inside(a,b))return;
    const own=fix[i],shown=own??text;
    if(shown)items.push({id:set.id+'|'+i,job:set.id,i,text:shown,at:at(a),to:at(b),flag:own!=null?flag&TIME:flag,clip:c.id,close:ends.has(i+1),fixed:own!=null});
   });
   added.forEach(([a,b,text],n)=>{if(inside(a,b))items.push({id:set.id+'|a'+n,job:set.id,add:n,text,at:at(a),to:at(b),flag:0,clip:c.id,close:true,fixed:true});});
   for(const kind of ['missed','noisy','quiet'])for(const [a,b] of kind==='quiet'?without(set):set[kind]||[]){
    if(b<=from||a>=to||kind==='missed'&&added.some(x=>x[0]<b&&x[1]>a))continue;
    if(kind==='quiet'&&Math.min(b,to)-Math.max(a,from)<QUIET)continue;
    spots.push({id:kind+'|'+c.id+'|'+a,kind,job:set.id,clip:c.id,range:[a,b],at:at(a),to:at(b)});
   }
  }
  items.sort((a,b)=>a.at-b.at||a.to-b.to);
  // Two microphones in one room hear the same word. Keep it once.
  const last=new Map(),once=items.filter(w=>{
   const key=plain(w.text),before=last.get(key);
   if(key&&before&&before.job!==w.job&&w.at-before.at<.35*fps)return false;
   last.set(key,w);return true;
  });
  // While one person is quiet, another microphone may have the words.
  const open=spots.filter(s=>s.kind!=='quiet'||!once.some(w=>w.job!==s.job&&w.at>=s.at&&w.at<s.to)).sort((a,b)=>a.at-b.at);
  return {items:once,spots:open};
 }
 // The places to listen to, in order: gaps, noise and runs of doubtful words.
 // A small word in the middle of a sentence with only its time in doubt stays underlined
 // but is not a stop. One beside a pause can be seconds off, and a caption may start there.
 function checks(items,spots,pause){
  const list=[...spots],edge=(a,b)=>!a||!b||a.close||b.at-a.to>=pause;
  for(let i=0;i<items.length;i++){
   if(!items[i].flag)continue;
   let n=i;while(items[n+1]?.flag&&items[n+1].flag===items[i].flag&&n-i<5)n++;
   if(items[i].flag===TIME&&!edge(items[i-1],items[i])&&!edge(items[n],items[n+1])){i=n;continue;}
   list.push({id:'w'+items[i].id,kind:items[i].flag&TIME?'time':'word',from:i,upto:n,at:items[i].at,to:items[n].to});i=n;
  }
  return list.sort((a,b)=>a.at-b.at);
 }
 function apart(a,b,most){
  if(Math.abs(a.length-b.length)>most)return most+1;
  let row=Array.from({length:b.length+1},(_,i)=>i);
  for(let i=1;i<=a.length;i++){
   const next=[i];let low=i;
   for(let k=1;k<=b.length;k++){next[k]=Math.min(row[k]+1,next[k-1]+1,row[k-1]+(a[i-1]===b[k-1]?0:1));low=Math.min(low,next[k]);}
   if(low>most)return most+1;row=next;
  }
  return row[b.length];
 }
 // Exact words and phrases first, then words that are nearly the same.
 function search(texts,query){
  const asked=query.split(/\s+/).map(plain).filter(Boolean),all=asked.join(''),found=[],taken=new Set();
  if(!all)return found;
  const words=texts.map(plain),begins=[];let joined='';
  words.forEach((w,i)=>{for(let n=0;n<w.length;n++)begins.push(n?-i-1:i);joined+=w;});
  const owner=n=>begins[n]<0?-begins[n]-1:begins[n],free=/[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\p{Script=Thai}]/u.test(all);
  for(let n=joined.indexOf(all);n>=0;n=joined.indexOf(all,n+1)){
   if(begins[n]<0&&!free)continue;
   const from=owner(n),upto=owner(n+all.length-1);
   if(taken.has(from))continue;
   found.push({from,upto,near:false});for(let i=from;i<=upto;i++)taken.add(i);
  }
  const allow=t=>t.length<4?0:t.length<8?1:2;
  for(let i=0;i+asked.length<=words.length;i++){
   if(taken.has(i))continue;
   if(asked.every((q,k)=>words[i+k]&&apart(q,words[i+k],allow(q))<=allow(q)))found.push({from:i,upto:i+asked.length-1,near:true});
  }
  return found.sort((a,b)=>a.from-b.from);
 }
 // One entry for each spoken word, in order and never backwards.
 function spoken(items,fps){
  const out=[];
  for(const w of items){
   const parts=w.text.split(/\s+/).filter(Boolean),total=parts.reduce((n,p)=>n+p.length,0)||1;let at=w.at;
   for(const p of parts){const n=(w.to-w.at)*p.length/total;out.push({text:p,start:at/fps,end:(at+n)/fps,flag:w.flag});at+=n;}
  }
  out.sort((a,b)=>a.start-b.start);
  out.forEach((w,i)=>{
   const next=out[i+1];
   if(i&&w.start<=out[i-1].start)w.start=out[i-1].start+.001;
   if(next&&w.end>next.start)w.end=next.start;
   w.end=Math.max(w.end,w.start+.001);
  });
  return out;
 }
 const pen=document.createElement('canvas').getContext('2d');
 const FACES={Sans:'400 100px "Segoe UI", Arial, sans-serif',Bold:'700 100px "Segoe UI", Arial, sans-serif',Serif:'400 100px Georgia, serif',Mono:'400 100px Consolas, monospace'};
 function width(text,font){pen.font=FACES[font]||FACES.Sans;return Math.max(1,...text.split('\n').map(t=>pen.measureText(t).width/100));}
 // A box that hugs its words.
 function box(data,c,text){
  const lines=text.split('\n').length,pad=c.backgroundOpacity?1:.4;
  const w=Math.min(data.width,Math.ceil((width(text,c.font)*1.02+pad)*c.size+2*(c.outline||0))),h=Math.ceil((lines*1.2+.4)*c.size+2*(c.outline||0));
  return {w,h,x:Math.round((data.width-w)/2)};
 }
 function shape(data,styleId,place){
  const [,,look,scale,edge]=STYLES.find(s=>s[0]===styleId)||STYLES[0],size=Math.max(4,Math.round(data.height*.043*scale));
  const letter=look.font==='Bold'?.57:.52,tall=data.height>data.width;
  // Sites draw their own buttons over the bottom of a vertical video.
  const lines={bottom:data.height*(tall?.8:.93),top:data.height*(tall?.14:.07),middle:data.height/2};
  return {patch:{...look,size,align:'center',outline:edge?Math.min(25,Math.max(1,Math.round(size*edge))):0},
   chars:Math.round(M.clamp(data.width*.86/(size*letter),12,42)),line:lines[place]??lines.bottom,place};
 }
 function captionClips(data,track,cues,styleId,place){
  const s=shape(data,styleId,place),fps=M.rate(data.rate),widest=Math.max(...cues.map(c=>width(c[2],s.patch.font)));
  const room=data.width*.94/(widest*1.02+1);
  const patch={...s.patch,size:Math.max(4,Math.min(s.patch.size,Math.floor(room)))},made=[];
  for(const [from,to,text] of cues){
   const at=Math.max(M.frames(from,fps),made.length?M.end(made.at(-1)):0),n=Math.max(1,M.frames(to,fps)-at);
   const c={...M.titleClip(data,track,at,text,'caption'),n,...patch},b=box(data,c,text);
   made.push({...c,...b,y:Math.round(place==='top'?s.line:place==='middle'?s.line-b.h/2:s.line-b.h)});
  }
  return made;
 }
 // A caption that hugs its words keeps doing so when they are edited.
 function resized(data,c,text){
  if(c.kind!=='caption')return {};
  const old=box(data,c,c.text);
  if(Math.abs(old.w-c.w)>2||Math.abs(old.h-c.h)>2)return {};
  const b=box(data,c,text),mid=c.y+c.h/2;
  return {w:b.w,h:b.h,x:Math.round(c.x+(c.w-b.w)/2),y:Math.round(mid>data.height*.6?c.y+c.h-b.h:mid<data.height*.4?c.y:mid-b.h/2)};
 }
 // What was typed for one listening, on the words of another one: the same word at the same moment.
 function moved(old,now){
  const edits={fix:{},add:[]},same=t=>plain(t)||t;let kept=0,left=0;
  const at=(text,t)=>{let best=-1,gap=.5;now.words.forEach((w,i)=>{const d=Math.abs(w[1]-t);if(d<gap&&same(w[0])===same(text)){gap=d;best=i;}});return best;};
  const there=(text,t)=>at(text.split(/\s+/)[0],t)>=0;
  for(const [i,text] of Object.entries(old.edits?.fix||{})){
   const w=old.words[i];if(!w)continue;
   const k=at(w[0],w[1]);
   if(k>=0){edits.fix[k]=text;kept++;}else if(!text||there(text,w[1]))kept++;else left++;
  }
  for(const [a,b,text] of old.edits?.add||[]){
   const taken=now.words.some(w=>(w[1]+w[2])/2>a&&(w[1]+w[2])/2<b);
   if(!taken&&b<=(now.duration??Infinity)){edits.add.push([a,b,text]);kept++;}else if(there(text,a))kept++;else left++;
  }
  return {edits,kept,left};
 }
 function estimate(seconds,paces){
  if(!paces?.length||!(seconds>0))return null;
  const close=paces.filter(p=>p[0]>0&&p[1]>0).sort((a,b)=>Math.abs(Math.log(a[0]/seconds))-Math.abs(Math.log(b[0]/seconds)))[0];
  return close?seconds*close[1]/close[0]:null;
 }

 // --- The panel -------------------------------------------------------------
 const signature=list=>JSON.stringify(list.map(c=>[c.id,c.at,c.n,c.text,c.x,c.y,c.w,c.h,c.size,c.color,c.font,c.background,c.backgroundOpacity,c.outline]));
 function close(focus=true){
  if(!desk)return;
  const old=desk;desk=null;clearInterval(old.timer);ui.beside(null);
  if(focus)ui.focusClip(old.clip||ui.clips()[0]?.id);
 }
 async function open(clipId=null){
  const c=clipId&&ui.clip(clipId),a=c&&ui.media(c);
  if(clipId&&(!a||a.offline))throw Error('Find the file of this clip first.');
  if(c&&!a.audio?.length)throw Error('This clip has no sound, so it has no words.');
  if(c&&!plays(c))throw Error(c.reverse?'This clip plays backwards, so its words cannot be used.':'This clip holds one frame, so it has no words.');
  if(!c&&!heard(ui.data(),ui.media).length)throw Error('There is no speech to listen to. Add a clip with sound to the timeline first.');
  const stay=projectDesk.stay();
  close(false);T.alone();
  const mine=desk=panel(c?.id||null);
  try{await T.look();stay();}catch(e){if(desk===mine)close();throw e;}
  if(desk!==mine)return;
  mine.ready=true;await mine.begin();
 }
 async function readSetup(){const project=T.who();setup=null;const got=await T.ask('speech',{},project);setup=got;return got;}
 function panel(clip){
  const root=ui.el('section','cap-panel movie-sheet');ui.attr(root,'aria-label','Captions');
  const head=ui.el('header','cap-head'),title=ui.el('h2','','Captions'),scope=ui.el('span','cap-scope');
  const shut=ui.btn('Close captions','close',()=>close());head.append(title,scope,shut);
  const main=ui.el('div','cap-main');root.append(head,main);
  const mine={root,clip,movie:ui.movie(),ready:false,view:'',items:[],spots:[],checks:[],now:-1};
  let error='',checking=false,look='box',place='bottom',placed=null,history=[],brought='',saving=Promise.resolve(),parts=null,spans=[],picked=null,styling=false,asking='',said=null,
   found=[],hit=-1,focused=0,relisten=null,noted=null,setting=false,loading=new Set(),fitting=false;
  const clips=()=>clip?[ui.clip(clip)].filter(Boolean):heard(ui.data(),ui.media);
  // Each recording is listened to once, however often it is cut.
  function sources(){
   const all=new Map();
   for(const c of clips())if(plays(c)&&!all.has(sourceKey(c)))all.set(sourceKey(c),{key:sourceKey(c),asset:ui.media(c),track:c.audioTrack||0});
   return [...all.values()].map(s=>{
    const last=T.latest(TOOL,s.key),done=T.of(TOOL,s.key).findLast(j=>j.status==='done'&&T.fits(j,s.asset));
    return {...s,last:last&&T.fits(last,s.asset)?last:null,done,busy:T.busy(TOOL,s.key),error:T.problem(TOOL,s.key)};
   });
  }
  const silent=s=>!s.done&&!s.busy&&!!s.last?.unreadable&&/no sound/.test(s.last.error||'');
  const args=(s,language)=>({tool:TOOL,media:{id:s.asset.id,grant:s.asset.grant||'',size:s.asset.size??null,modified:s.asset.modified||null},settings:{track:s.track,...(language?{language}:{})}});
  async function begin(all=false,language=''){
   const list=sources().filter(s=>!s.busy&&!silent(s)&&(all||!s.done));
   error='';setting=false;
   if(!list.length){draw();return;}
   checking=true;draw();
   try{await readSetup();}catch(e){error=String(e.message||e);}
   checking=false;
   if(desk!==mine)return;
   if(error||!setup?.ready){
    // Words that are already here stay. The missing step is still said.
    setting=!error&&sources().some(s=>s.done);draw();if(error&&parts?.words)note(error);return;
   }
   for(const s of list){
    if(desk!==mine)break;
    // Finished parts of a job that was cut short are used again.
    if(!all&&s.last?.resumable)await T.start(TOOL,s.key,{id:s.last.id},'retry');
    else await T.start(TOOL,s.key,args(s,language));
   }
   draw();
  }
  mine.begin=()=>{
   const list=sources();
   // Work that was cut short waits for the person to carry on.
   if(list.some(s=>!s.done&&!s.busy&&s.last&&['failed','cancelled','interrupted'].includes(s.last.status)&&!silent(s))&&list.every(s=>s.done||s.last)){draw();return readSetup().then(draw,()=>{});}
   return begin();
  };
  function halt(){for(const s of sources())if(s.busy)void Promise.resolve(T.stop(TOOL,s.key)).catch(e=>toast(String(e.message||e)));if(!mine.ready)close();}
  async function fetchWords(list){
   for(const s of list){
    if(!s.done||loaded.has(s.done.id)||loading.has(s.done.id))continue;
    const id=s.done.id;loading.add(id);
    try{
     const got=await T.ask('words',{id},T.who()),set={...got,id,edits:got.edits||null};
     // Nothing typed here yet, but for an earlier listening of the same recording: take it along.
     const all=T.of(TOOL,s.key),old=!set.edits&&all.slice(0,all.findIndex(j=>j.id===id)).findLast(j=>j.status==='done'&&j.result?.edited);
     if(old)try{
      const {edits,kept,left}=moved(await T.ask('words',{id:old.id},T.who()),set);
      if(Object.keys(edits.fix).length||edits.add.length){set.edits=edits;history.push({id,before:null});}
      brought+=(brought?' ':'')+(!kept?'Your corrections from before do not fit the new words.':
       T.plural(kept,'correction')+' from before '+(kept===1?'is':'are')+' in these words too.'+(left?' '+left+(left===1?' does':' do')+' not fit them.':''));
     }catch(e){brought='Your corrections from before could not be opened: '+String(e.message||e);}
     loaded.set(id,set);if(set.edits&&old)store(id,null);
    }
    catch(e){error=String(e.message||e);}
    finally{loading.delete(id);}
    if(desk===mine)draw();
    if(brought&&desk===mine&&parts?.words){note(brought,...(history.length?['Undo',back]:[]));brought='';}
   }
  }
  // --- What to show -------------------------------------------------------
  function draw(){
   if(desk!==mine)return;
   if(ui.movie()!==mine.movie||clip&&!ui.clip(clip)){close(false);return;}
   scope.textContent=clip?T.titleOf(clip):'Whole edit';scope.title=scope.textContent;
   const list=sources(),working=!mine.ready||checking||list.some(s=>s.busy);
   const waiting=list.filter(s=>!s.done&&!silent(s)),missing=waiting.length&&(setup&&!setup.ready||waiting.some(s=>s.last?.error===NOT_READY));
   const view=working?'busy':error&&!list.some(s=>s.done)?'trouble':setting||missing&&!list.some(s=>s.done)?'setup':waiting.length&&!list.some(s=>s.done)?'trouble':
    list.some(s=>s.done)?(list.every(s=>!s.done||loaded.has(s.done.id))?'words':'busy'):'silent';
   if(view==='busy'&&!working)void fetchWords(list);
   const sign=view+(view==='words'?list.map(s=>s.done?.id+'/'+(s.last?.status||'')).join():view==='busy'?'':JSON.stringify([setup,error,list.map(s=>[s.key,s.last?.id,s.last?.status,s.error])]));
   if(sign!==mine.view){
    const inside=root.contains(document.activeElement);
    mine.view=sign;parts=null;spans=[];main.replaceChildren();main.dataset.view=view;
    ({busy:drawBusy,setup:drawSetup,trouble:drawTrouble,silent:drawSilent,words:drawWords})[view](list);
    if(inside||mine.first!==false)first(view)?.focus({preventScroll:true});
    mine.first=false;
   }
   if(view==='busy')tellBusy(list);
   if(view==='words')foot();
  }
  mine.draw=draw;
  const first=view=>view==='words'?spans[Math.max(0,Math.min(focused,spans.length-1))]||shut:main.querySelector('button:not([hidden]):not(:disabled)')||shut;
  const say=(text,cls='')=>ui.el('p','tool-line '+cls,text);
  function drawBusy(){
   const line=say('','strong'),time=say(''),meter=ui.el('progress');ui.attr(line,'role','status');meter.max=1;ui.attr(meter,'aria-label','Listening');
   const stop=ui.btn('Cancel','close',halt,'Cancel');
   main.append(line,meter,time,ui.row(stop),say('You can close this and keep editing. Studio listens on this PC and uploads nothing.','small'));
   parts={line,time,meter};
  }
  function tellBusy(list){
   const {line,time,meter}=parts,going=list.filter(s=>s.busy),now=going.find(s=>s.last?.status==='running')||going[0];
   let text='Starting',value=null,note='';
   if(checking)text='Looking for speech recognition';
   else if(now){
    const p=T.progress(TOOL,now.key),job=now.last,at=list.indexOf(now)+1;
    text=p.line.replace(/^Listening/,list.length>1?'Listening to '+at+' of '+list.length:'Listening');value=p.value??null;
    const paces=setup?.paces,spent=job?.status==='running'?job.seconds||0:0,rest=s=>estimate(s.asset.duration,paces);
    // Once it has measured this file, that is a better guide than older jobs.
    // The time left is worked out when a part is done, and counts down until the next one.
    if(value>0&&(parts.job!==job?.id||parts.value!==value))Object.assign(parts,{job:job?.id,value,total:spent/value});
    const own=value>0?Math.max(1,parts.total-spent):rest(now)!=null?rest(now)-spent:null,later=going.filter(s=>s!==now).map(rest);
    if(own!=null&&!later.includes(null)){
     const left=own+later.reduce((a,b)=>a+b,0);
     note=own<-3&&value==null?'Taking longer than last time':'About '+near(left)+' left';
    }else if(job?.status==='running')note=now.asset.duration>130?'The first estimate comes after two minutes of sound':'No estimate yet, because this is the first time';
    if(spent>=1)note=[note,near(spent)==='a few seconds'?'':T.span(spent)+' so far'].filter(Boolean).join(' · ');
   }else if(loading.size)text='Opening the words';
   if(line.textContent!==text)line.textContent=text;
   if(time.textContent!==note)time.textContent=note;
   time.hidden=!note;meter.hidden=value==null;if(value!=null)meter.value=value;
  }
  const copy=(text,name)=>ui.btn('Copy '+name,'copy',async()=>{await navigator.clipboard.writeText(text);toast('Copied');},'Copy');
  function code(text,name){const r=ui.el('div','cap-code'),c=ui.el('code','',text);c.tabIndex=0;r.append(c,copy(text,name));return r;}
  function drawSetup(){
   const s=setup||{},engine=!!s.engine,model=!!s.model||s.own;
   const step=(ok,name,...inner)=>{const li=ui.el('li',ok?'cap-ok':'');li.append(ui.icon(ok?'check':'alert'),ui.el('strong','',name+(ok?': ready':': not found')),...(ok?[]:inner));return li;};
   const list=ui.el('ol','cap-steps');
   list.append(step(engine,'Speech engine',
     ...(s.python?[ui.el('p','','Studio found Python, but not faster-whisper. Run this in a terminal to add it:'),code('"'+s.python+'" -m pip install faster-whisper','the command')]
      :[ui.el('p','','Studio did not find Python. Install Python 3.10 or newer, then come back for the next step.')]),
     ui.el('p','','If you already have LogicCut, choose its folder. It includes the engine.'),
     ui.row(ui.btn('Choose LogicCut folder','media',async()=>{if(await studioSafety.chooseProcessing())await begin(setting);},'Choose LogicCut folder'))),
    step(model,'Speech model',
     ui.el('p','','Get the model “faster-whisper-small” by Systran from huggingface.co, about 480 MB. Put its files in a folder named small, here:'),
     code((s.folder||'')+'\\small','the folder'),ui.el('p','muted','It needs model.bin, config.json and tokenizer.json. A larger model, such as medium, also works in a folder with its own name.')));
   main.append(ui.el('h3','','Set up speech recognition'),say('Do this once. Studio then hears words on this PC and uploads nothing. Studio does not download these for you.'),list,
    ui.row(ui.btn('Look again','redo',()=>begin(setting),'Look again','commit'),...(setting?[ui.btn('Back to the words','back',()=>{setting=false;draw();},'Back to the words')]:[])));
  }
  function drawTrouble(list){
   const bad=list.find(s=>!s.done&&!silent(s)&&(s.error||s.last)),j=bad?.last,cut=j?.status==='interrupted';
   const text=error||bad?.error||(j?.status==='cancelled'?'Cancelled. Nothing was changed.':cut?'Studio closed before it finished.'+(j.resumable?' What it already heard is kept.':''):j?.error||'This did not finish.');
   const line=say(text,'strong');ui.attr(line,'role','status');main.append(line);
   if(list.length>1&&bad)main.append(say(bad.asset.name));
   const label=cut&&j.resumable?'Carry on':j?.status==='cancelled'?'Listen again':'Try again';
   main.append(ui.row(ui.btn(label,'redo',()=>begin(),label,'commit')));
   if(j?.detail&&!error){const d=ui.el('details','tool-more');d.append(ui.el('summary','','Details'),ui.el('p','muted',j.detail));main.append(d);}
  }
  function drawSilent(){const p=say(clip?'This clip has no sound, so it has no words.':'These clips have no sound, so they have no words.','strong');ui.attr(p,'role','status');main.append(p);}

  // --- The words ----------------------------------------------------------
  function read(){
   const sets=new Map();
   for(const s of sources())if(s.done&&loaded.has(s.done.id))sets.set(s.key,loaded.get(s.done.id));
   Object.assign(mine,onTimeline(clips(),sets,ui.fps()));mine.checks=checks(mine.items,mine.spots,ui.fps()/2);
   if(picked)picked=mine.checks.find(c=>c.id===picked.id)||null;
  }
  const seconds=f=>f/ui.fps();
  const reason=c=>c.kind==='missed'?'Words may be missing here':c.kind==='noisy'?'Noisy, so words can be missing or wrong':c.kind==='quiet'?'No words here. Check if someone speaks':
   (c.kind==='time'?'Not sure when this is said: ':'Not sure of ')+'“'+mine.items.slice(c.from,c.upto+1).map(w=>w.text).join(' ')+'”';
  function drawWords(list){
   read();
   const find=ui.el('input');find.type='search';find.placeholder='Find words';find.maxLength=200;ui.attr(find,'aria-label','Find words');
   const count=ui.el('output','cap-count'),prev=ui.btn('Previous match · Shift Enter','back',()=>toHit(-1)),next=ui.btn('Next match · Enter','next',()=>toHit(1));
   const searchRow=ui.el('div','cap-find');searchRow.append(ui.icon('search'),find,count,prev,next);
   find.oninput=()=>{lookFor(find.value,true);};
   find.onkeydown=e=>{
    if(e.key==='Enter'){e.preventDefault();toHit(e.shiftKey?-1:1);}
    else if(e.key==='Escape'){e.preventDefault();e.stopPropagation();if(find.value){find.value='';lookFor('');}else focusWord(focused);}
    else if(e.key==='ArrowDown'){e.preventDefault();focusWord(found[hit]?.from??focused);}
    else if(e.key==='F8'){e.preventDefault();toCheck(e.shiftKey?-1:1);}
   };
   const check=ui.el('div','cap-check'),checkText=ui.el('span');ui.attr(checkText,'role','status');
   const hear=ui.btn('Play this place · Space','play',()=>listen()),go=ui.btn('Next place to check · F8','next',()=>toCheck(1),'Next');
   check.append(checkText,hear,go);
   const words=ui.el('div','cap-words');ui.attr(words,'role','group');ui.attr(words,'aria-label','Words. Enter corrects a word, Space plays from it.');
   words.onclick=e=>{const w=wordAt(e),s=e.target.closest('[data-spot]');if(w!=null){focusWord(w);jump(w);}else if(s&&!e.target.closest('button,input'))choose(mine.checks.find(c=>c.id===s.dataset.spot));};
   words.ondblclick=e=>{const w=wordAt(e);if(w!=null)correct(w);};
   const note=ui.el('div','cap-note'),foot=ui.el('div','cap-foot');
   const failed=list.filter(s=>!s.done&&!silent(s)),held=clips().filter(c=>!plays(c)).length,cut=list.some(s=>s.done&&loaded.get(s.done.id)?.short);
   const tools=ui.el('div','cap-tools');tools.append(searchRow,check);
   main.append(tools,words,note,foot);parts={find,count,prev,next,check,checkText,hear,go,words,note,foot};
   const facts=[failed.length&&'Studio could not listen to '+failed.map(s=>s.asset.name).join(', ')+'.',held&&T.plural(held,'clip')+' that '+(held===1?'plays':'play')+' backwards or '+(held===1?'holds':'hold')+' a frame '+(held===1?'is':'are')+' left out.',cut&&'Part of the sound could not be read, so words after that are missing.'].filter(Boolean);
   parts.facts=facts;parts.failed=failed;
   fill();lookFor('');
  }
  function block(){return ui.el('p','cap-lines');}
  function fill(){
   const {words}=parts,top=words.scrollTop;spans=[];
   const all=document.createDocumentFragment();
   const intro=ui.el('div','cap-intro');intro.append(say('Words can be missing where it is noisy.','small'),...parts.facts.map(f=>say(f,'small strong')));
   if(parts.failed.length)intro.append(ui.row(ui.btn('Try those again','redo',()=>begin(),'Try again')));
   all.append(intro);
   if(!mine.items.length)all.append(say('No speech was found.','strong'));
   let p=null,size=0,s=0,before=null;const gap=1.4*ui.fps();
   const spotsUpTo=f=>{for(;s<mine.spots.length&&mine.spots[s].at<=f;s++){all.append(spotRow(mine.spots[s]));p=null;}};
   mine.items.forEach((w,i)=>{
    spotsUpTo(w.at);
    if(!p||w.at-before.to>gap||size>=55&&before.close||size>=90||w.clip!==before.clip&&before.close){
     p=block();size=0;const t=ui.el('span','cap-time',short(seconds(w.at)));ui.attr(t,'aria-hidden','true');p.append(t);all.append(p);
    }
    const n=ui.el('span','cap-word',w.text);n.dataset.i=i;n.tabIndex=-1;ui.attr(n,'role','button');mark(n,w);
    p.append(n,' ');spans.push(n);size++;before=w;
   });
   spotsUpTo(Infinity);
   words.replaceChildren(all);words.scrollTop=top;
   focused=Math.max(0,Math.min(focused,spans.length-1));if(spans[focused])spans[focused].tabIndex=0;
   mine.now=-1;follow();drawChecks();
  }
  function mark(n,w){
   n.className='cap-word'+(w.flag&TIME?' late':'')+(w.flag&WORD?' doubt':'')+(w.fixed?' fixed':'');
   const why=[w.flag&WORD&&'Not sure of this word',w.flag&TIME&&'Not sure when this is said',w.fixed&&'Corrected'].filter(Boolean).join('. ');
   n.title=why;ui.attr(n,'aria-label',w.text+(why?'. '+why:''));
  }
  function spotRow(c){
   const box=ui.el('div','cap-spot');box.dataset.spot=c.id;box.tabIndex=-1;
   const text=ui.el('span','',({missed:'Words may be missing',noisy:'Noisy. Check the words',quiet:'No words'})[c.kind]+' · '+short(seconds(c.at))+' to '+short(seconds(c.to)));
   box.append(ui.icon('alert'),text,ui.btn('Play '+short(seconds(c.at)),'play',()=>{choose(c,false);listen(c);}));
   box.append(ui.btn(c.kind==='missed'?'Type the words that are missing at '+short(seconds(c.at)):'Type words at the playhead','text',()=>typeIn(c,box),'Type'));
   return box;
  }
  function typeIn(c,box){
   const n=ui.el('input');n.type='text';n.maxLength=200;n.placeholder='What is said here?';ui.attr(n,'aria-label','Words that are missing');
   // A short gap is filled whole. In a long one the words go where the playhead is.
   const whole=c.kind==='missed',held=ui.clip(c.clip),at=ui.now()>c.at&&ui.now()<c.to?ui.now():c.at;
   const start=whole?c.range[0]:Math.max(c.range[0],(held.src||0)+(at-held.at)*(held.speed??1)/ui.fps());
   const until=text=>whole?c.range[1]:Math.min(c.range[1],start+Math.max(1,text.split(/\s+/).length*.35));
   if(!whole){n.placeholder='What is said at '+short(seconds(at))+'?';if(ui.playing())ui.play();}
   let over=false;
   const end=save=>{
    if(over)return;over=true;const text=n.value.trim();n.remove();
    if(save&&text){change(c.job,e=>{e.add.push([start,until(text),text]);});focusWord(mine.items.findIndex(w=>w.job===c.job&&w.add!=null&&w.text===text));}
    else box.focus();
   };
   n.onkeydown=e=>{e.stopPropagation();if(e.isComposing)return;if(['Enter','Escape'].includes(e.key)){e.preventDefault();end(e.key==='Enter');}};
   n.onblur=()=>end(true);box.append(n);n.focus();if(whole)listen(c);
  }
  const wordAt=e=>{const n=e.target.closest?.('.cap-word');return n&&!n.isContentEditable?Number(n.dataset.i):null;};
  function focusWord(i){
   const n=spans[i];if(!n){parts?.words.querySelector('[tabindex]')?.focus();return;}
   if(spans[focused])spans[focused].tabIndex=-1;
   focused=i;n.tabIndex=0;n.focus({preventScroll:true});n.scrollIntoView({block:'nearest'});
  }
  const jump=i=>{const w=mine.items[i];if(w)ui.showAt(Math.ceil(w.at-.02),true);follow();};
  // The word that is being said, as the picture plays.
  function follow(){
   if(!parts?.words||!parts.words.isConnected)return;
   const f=ui.now(),list=mine.items;let lo=0,hi=list.length;
   while(lo<hi){const m=(lo+hi)>>1;if(list[m].at<=f+.02)lo=m+1;else hi=m;}
   const i=lo-1;
   if(i===mine.now)return;
   spans[mine.now]?.classList.remove('now');mine.now=i;
   const n=spans[i];if(!n)return;
   n.classList.add('now');
   if(ui.playing()){
    const a=n.getBoundingClientRect(),b=parts.words.getBoundingClientRect();
    if(a.bottom>b.bottom-12||a.top<b.top)parts.words.scrollTop+=a.top-b.top-b.height*.3;
   }
  }
  mine.timer=setInterval(()=>{if(desk===mine&&root.getClientRects().length)follow();},80);
  // --- Places to check ----------------------------------------------------
  function drawChecks(){
   const n=mine.checks.length,i=picked?mine.checks.indexOf(picked):-1,{checkText,hear,go,check}=parts;
   const text=!n?(mine.items.length?'No doubtful places were found':''):picked?(i+1)+' of '+n+' · '+reason(picked):T.plural(n,'place')+' to check';
   if(checkText.textContent!==text)checkText.textContent=text;
   checkText.title=text;hear.hidden=!picked;go.hidden=!n;check.hidden=!text;
   parts.words.querySelectorAll('.picked').forEach(x=>x.classList.remove('picked'));
   if(!picked)return;
   if(picked.from!=null)for(let k=picked.from;k<=picked.upto;k++)spans[k]?.classList.add('picked');
   else parts.words.querySelector('[data-spot="'+CSS.escape(picked.id)+'"]')?.classList.add('picked');
  }
  function choose(c,focus=true){
   if(!c)return;
   picked=c;ui.showAt(Math.floor(c.at),true);drawChecks();
   if(!focus)return;
   if(c.from!=null)focusWord(c.from);
   else{const n=parts.words.querySelector('.cap-spot.picked');n?.focus({preventScroll:true});n?.scrollIntoView({block:'nearest'});}
  }
  function toCheck(way){
   const list=mine.checks;if(!list.length)return;
   const i=picked?list.indexOf(picked)+way:way>0?list.findIndex(c=>c.at>=ui.now()):list.findLastIndex(c=>c.at<ui.now());
   choose(list[((i<0&&!picked?0:i)+list.length)%list.length]);
  }
  function listen(c=picked){if(c)ui.listen(Math.max(0,Math.floor(c.at-ui.fps()*.6)),Math.ceil(c.to+ui.fps()*.6),Math.floor(c.at));}
  // --- Search -------------------------------------------------------------
  function lookFor(text,move=false){
   for(const h of found)for(let i=h.from;i<=h.upto;i++)spans[i]?.classList.remove('hit','near','on');
   found=text.trim()?search(mine.items.map(w=>w.text),text):[];hit=-1;
   for(const h of found)for(let i=h.from;i<=h.upto;i++)spans[i]?.classList.add('hit',...(h.near?['near']:[]));
   if(move&&found.length){const at=found.findIndex(h=>!h.near);toHit(1,at<0?0:at);}else tellHits(text);
  }
  function tellHits(text=parts.find.value){
   const close=found.filter(h=>h.near).length;
   parts.count.textContent=!text.trim()?'':!found.length?'None':(hit>=0?(hit+1)+' of ':'')+found.length+(found[hit]?.near?' · close':'');
   parts.count.title=close?T.plural(close,'close match','close matches'):'';
   parts.prev.hidden=parts.next.hidden=found.length<2;
  }
  function toHit(way,to){
   if(!found.length)return;
   for(let i=found[hit]?.from;i<=found[hit]?.upto;i++)spans[i]?.classList.remove('on');
   hit=to??(hit+way+found.length)%found.length;
   for(let i=found[hit].from;i<=found[hit].upto;i++)spans[i]?.classList.add('on');
   jump(found[hit].from);spans[found[hit].from]?.scrollIntoView({block:'nearest'});tellHits();
  }
  // --- Corrections --------------------------------------------------------
  function correct(i){
   const n=spans[i],w=mine.items[i];if(!n||n.isContentEditable)return;
   focusWord(i);jump(i);
   n.contentEditable='plaintext-only';n.textContent=w.text;n.setAttribute('role','textbox');n.focus({preventScroll:true});
   const range=document.createRange();range.selectNodeContents(n);const s=getSelection();s.removeAllRanges();s.addRange(range);
   let over=false;
   const end=(save,then=i)=>{
    if(over)return;over=true;
    const text=n.textContent.replace(/\s+/g,' ').trim().slice(0,200);
    n.contentEditable='false';n.removeAttribute('contenteditable');n.setAttribute('role','button');n.textContent=w.text;
    if(save&&text!==w.text)rewrite(i,text);
    if(then!=null)focusWord(Math.min(then,spans.length-1));
   };
   n.onkeydown=e=>{
    e.stopPropagation();if(e.isComposing)return;
    if(e.key==='Enter'||e.key==='Escape'){e.preventDefault();end(e.key==='Enter');}
    else if(e.key==='Tab'){e.preventDefault();const to=i+(e.shiftKey?-1:1);end(true,to);if(spans[to]&&mine.items[to])correct(to);}
   };
   n.onblur=()=>end(true,null);
  }
  function rewrite(i,text){
   const w=mine.items[i];
   change(w.job,e=>{
    if(w.add!=null){if(text)e.add[w.add][2]=text;else e.add.splice(w.add,1);return;}
    const heard=loaded.get(w.job).words[w.i][0];
    if(text===heard)delete e.fix[w.i];else e.fix[w.i]=text;
   },text?'':'Removed “'+w.text+'”.');
  }
  function change(id,fn,text){
   const set=loaded.get(id),before=set.edits,next=structuredClone(before||{fix:{},add:[]});fn(next);
   history.push({id,before});apply(id,next);store(id,before);note(text||'Corrected.','Undo',back);
  }
  function apply(id,edits){
   loaded.get(id).edits=edits;read();fill();const text=parts.find.value;lookFor(text);foot();
  }
  function store(id,before){
   const project=T.who(),edits=loaded.get(id).edits||{fix:{},add:[]};
   saving=saving.then(async()=>{const job=await T.ask('correct',{id,edits},project);if(T.same(project,T.who()))T.keep([job],project);}).catch(e=>{
    // Never show a correction that is not on the disk.
    if(loaded.get(id)?.edits!==edits&&loaded.get(id)?.edits)return;
    if(desk===mine&&parts?.words){history=[];apply(id,before);note('Not saved: '+String(e.message||e));}
   });
  }
  function back(){
   const h=history.pop();if(!h)return false;
   const now=loaded.get(h.id).edits;apply(h.id,h.before);store(h.id,now);note('Correction undone.');focusWord(focused);return true;
  }
  function note(text,label,fn,...more){
   noted=null;said=text?[text,label,fn,...more]:null;const n=parts?.note;if(!n)return;
   n.replaceChildren();n.hidden=!text;if(!text)return;
   const p=ui.el('span','',text);ui.attr(p,'role','status');n.append(p);
   for(let i=1;i<said.length;i+=2)if(said[i])n.append(ui.btn(said[i],null,said[i+1],said[i]));
  }
  // --- The timeline -------------------------------------------------------
  const captionsOn=t=>ui.clips().filter(c=>c.track===t.id);
  function existing(){
   const all=ui.data().tracks.filter(t=>t.role==='title'&&!t.locked).filter(t=>{const l=captionsOn(t);return l.length&&l.every(c=>c.kind==='caption');});
   const t=all.find(t=>t.id===placed?.track)||all.at(-1);
   return t&&{track:t,clips:captionsOn(t).filter(c=>{const s=clip&&ui.clip(clip);return !s||c.at<M.end(s)&&M.end(c)>s.at;})};
  }
  const stamp=()=>JSON.stringify([look,place,ui.data().width,ui.data().height,mine.items.map(w=>[w.text,Math.round(w.at),Math.round(w.to)])]);
  function foot(){
   const {foot:f}=parts,old=existing(),there=old?.clips.length,own=there&&placed?.sign===signature(old.clips),fresh=own&&placed.stamp===stamp();
   const now=JSON.stringify([there,own,fresh,look,place,styling,asking,fitting,!!mine.items.length]);
   if(f.dataset.now===now)return;
   const held=f.contains(document.activeElement)?document.activeElement.dataset.key:null;
   f.dataset.now=now;f.replaceChildren();root.classList.toggle('styling',styling&&!asking);
   const key=(b,k)=>{b.dataset.key=k;return b;};
   if(asking){
    f.append(say('Replace the '+T.plural(there||0,'caption')+' on “'+old.track.name+'”? Changes you made to them on the timeline go away. Undo brings them back.','strong'),
     ui.row(key(ui.btn('Replace them','redo',()=>put(true),'Replace them','commit'),'yes'),key(ui.btn('Use a new track','new',()=>put(false),'Use a new track'),'new'),key(ui.btn('Keep them','close',()=>{asking='';foot();},'Keep them'),'no')));
   }else{
    if(styling){
     const cards=ui.el('div','cap-styles');ui.attr(cards,'role','group');ui.attr(cards,'aria-label','Caption style');
     for(const [id,name,s,,edge] of STYLES){
      const b=key(ui.btn(name,null,()=>{look=id;foot();},name,'cap-style'),'style-'+id),t=ui.el('span','cap-sample'),x=ui.el('span','','Your words');
      Object.assign(x.style,{color:s.color,fontWeight:s.font==='Bold'?700:400,background:s.backgroundOpacity?s.background+Math.round(s.backgroundOpacity*255).toString(16).padStart(2,'0'):'none',webkitTextStroke:edge?'3px black':''});
      ui.attr(t,'aria-hidden','true');t.append(x);b.prepend(t);ui.attr(b,'aria-pressed',look===id);cards.append(b);
     }
     f.append(cards,ui.row(key(ui.choice('Place on the picture',PLACES,place,v=>{place=v;foot();}),'place'),key(more(),'more')));
     if(relisten)f.append(relisten);
    }
    const label=fitting?'Making captions':fresh?'Export with captions':there?'Update captions':'Put captions on the timeline';
    const go=key(ui.btn(label,fresh?'export':'caption',fresh?()=>ui.exportMovie({tab:'watch',profile:'web'}):()=>there&&!own?(asking='yes',foot(),f.querySelector('[data-key=yes]').focus()):put(true),label,'commit'),'go');
    go.disabled=fitting||!mine.items.length;
    const style=key(ui.btn('Style: '+STYLES.find(s=>s[0]===look)[1],'text',()=>{styling=!styling;relisten=null;foot();},'Style'),'style');ui.attr(style,'aria-expanded',styling);
    f.append(ui.row(go,...(fresh?[key(ui.btn('Export a subtitle file, SRT or VTT','caption',()=>ui.exportMovie({tab:'edit',profile:'srt'}),'SRT or VTT'),'srt')]:[]),style));
    if(there&&own&&!fresh)f.append(say('The captions on the timeline do not have your latest changes yet.','small'));
   }
   if(held)(f.querySelector('[data-key="'+held+'"]:not(:disabled)')||f.querySelector('button:not(:disabled)'))?.focus({preventScroll:true});
  }
  // Listening again gives new words, so it says what happens to the corrections.
  function more(){
   return ui.btn('Listen again','redo',()=>{
    if(relisten){relisten=null;styling=true;parts.foot.dataset.now='';foot();return;}
    let language='';const box=ui.el('div','cap-relisten'),fixes=sources().reduce((n,s)=>n+Object.keys(loaded.get(s.done?.id)?.edits?.fix||{}).length+(loaded.get(s.done?.id)?.edits?.add?.length||0),0);
    if(fixes)box.append(say(T.plural(fixes,'correction')+' will be kept where the same words are heard again.','strong'));
    box.append(ui.row(ui.choice('Spoken language',LANGUAGES,language,v=>{language=v;}),ui.btn('Listen again now','redo',()=>{relisten=null;styling=false;history=[];return begin(true,language);},'Start')));
    relisten=box;parts.foot.dataset.now='';foot();
   },'Listen again');
  }
  async function put(replace){
   if(fitting)return;
   const project=T.who();asking='';fitting=true;foot();
   try{
    for(let turn=0;turn<3;turn++){
     await saving;read();
     const data=ui.data(),rev=ui.revision(),fps=ui.fps(),mark=stamp(),list=spoken(mine.items,fps),s=shape(data,look,place);
     if(!list.length)throw Error('There are no words to put on the timeline.');
     const spokenIn=new Set(mine.items.map(w=>loaded.get(w.job)?.language||''));
     const got=await T.ask('fit',{language:spokenIn.size===1&&[...spokenIn][0]||null,words:list.map(w=>[w.text,w.start,w.end]),fps:data.rate,duration:Math.max(M.duration(data)/fps,list.at(-1).end),chars:s.chars,lines:2},project);
     if(desk!==mine||!T.same(project,T.who()))return;
     if(ui.revision()!==rev||stamp()!==mark)continue;
     const old=replace&&existing();let track=old?.track.id;
     ui.edit(old?.clips.length?'Update captions':'Make captions',d=>{
      const gone=new Set(old?.clips.map(c=>c.id)||[]);
      if(gone.size)d.clips=d.clips.filter(c=>!gone.has(c.id));
      track||=M.addTrack(d,'title','Captions');
      const taken=d.clips.filter(c=>c.track===track);
      let made=captionClips(d,track,got.cues,look,place);
      // Captions of other clips on the same track keep their place.
      made=made.filter(c=>!taken.some(t=>t.at<M.end(c)&&M.end(t)>c.at));
      d.clips.push(...made);
     });
     const now=captionsOn({id:track}).filter(c=>!clip||c.at<M.end(ui.clip(clip))&&M.end(c)>ui.clip(clip).at);
     placed={track,sign:signature(now),stamp:mark};history=[];styling=false;
     const late=list.filter(w=>w.flag&TIME).map(w=>w.start),doubt=got.cues.filter(c=>late.some(t=>Math.abs(t-c[0])<.05)).length;
     const at=ui.revision();
     note(T.plural(now.length,'caption')+' on the timeline.'+(doubt?' '+T.plural(doubt,'one starts','start')+' at a time that is not sure.':''),'Undo',()=>{if(ui.revision()===at)ui.undo();else throw Error('The edit has changed since. Use Undo in the toolbar.');note('');});
     noted=at;
     return;
    }
    throw Error('The edit keeps changing. Pause it and try again.');
   }catch(e){if(desk===mine)note(String(e.message||e));}
   finally{fitting=false;if(desk===mine&&parts?.foot){parts.foot.dataset.now='';foot();parts.foot.querySelector('[data-key=go]:not(:disabled)')?.focus({preventScroll:true});}}
  }
  // The timeline changed under the panel.
  let queued=false;
  mine.edited=()=>{
   if(queued)return;queued=true;
   queueMicrotask(()=>{
    queued=false;if(desk!==mine)return;
    if(ui.movie()!==mine.movie||clip&&!ui.clip(clip)){close(false);return;}
    if(!parts?.words){draw();return;}
    // What was said about the last placement is only true until the next edit.
    if(noted!=null&&ui.revision()!==noted)note('');
    const was=JSON.stringify(mine.items.map(w=>[w.id,w.at]));read();
    if(JSON.stringify(mine.items.map(w=>[w.id,w.at]))!==was&&!parts.words.contains(getSelection()?.focusNode?.parentElement?.closest('[contenteditable=plaintext-only]')||null)){fill();lookFor(parts.find.value);}
    draw();
   });
  };
  mine.keys=e=>{
   const here=root.contains(e.target),plainKey=!e.ctrlKey&&!e.altKey&&!e.metaKey;
   if(e.key==='F8'&&parts?.words&&plainKey){toCheck(e.shiftKey?-1:1);return true;}
   if(!here)return false;
   if(e.key==='Escape'){if(asking){asking='';foot();}else if(styling){styling=false;relisten=null;foot();}else close();return true;}
   if((e.ctrlKey||e.metaKey)&&!e.altKey&&!e.shiftKey&&e.key.toLowerCase()==='z'&&history.length){guarded(back)();return true;}
   if(!plainKey)return false;
   const word=e.target.closest('.cap-word'),row=e.target.closest('.cap-spot'),button=e.target.closest('button,summary');
   if(word){
    const i=Number(word.dataset.i),step={ArrowRight:1,ArrowLeft:-1}[e.key];
    if(step){if(spans[i+step]){focusWord(i+step);jump(i+step);}return true;}
    if(['ArrowDown','ArrowUp'].includes(e.key)){const to=line(i,e.key==='ArrowDown'?1:-1);if(to!=null){focusWord(to);jump(to);}return true;}
    if(e.key==='Home'||e.key==='End'){const to=e.key==='Home'?0:spans.length-1;focusWord(to);jump(to);return true;}
    if(e.key==='Enter'||e.key==='F2'){correct(i);return true;}
    if(e.key===' '){if(!ui.playing())jump(i);ui.play();return true;}
    if(e.key==='Delete'||e.key==='Backspace'){rewrite(i,'');focusWord(Math.min(i,spans.length-1));return true;}
   }else if(row&&!button){
    if(e.key===' '){listen(mine.checks.find(c=>c.id===row.dataset.spot));return true;}
    if(e.key==='Enter'){row.querySelector('button:last-of-type').click();return true;}
   }
   // A letter typed here must not cut or remove a clip.
   return e.key.length===1&&!(e.key===' '&&button)||['Delete','Backspace'].includes(e.key);
  };
  // The nearest word in the line above or below.
  function line(i,way){
   const a=spans[i].getBoundingClientRect(),mid=(a.left+a.right)/2;let best=null,gap=Infinity,top=null;
   for(let n=i+way;spans[n]&&Math.abs(n-i)<200;n+=way){
    const b=spans[n].getBoundingClientRect();
    if(Math.abs(b.top-a.top)<4)continue;
    if(top==null)top=b.top;else if(Math.abs(b.top-top)>4)break;
    const d=Math.abs((b.left+b.right)/2-mid);if(d<gap){gap=d;best=n;}
   }
   return best;
  }
  ui.beside(root,()=>{if(desk===mine)close(false);});draw();return mine;
 }
 function install(kit,bridge){T=kit;ui=bridge;}
 return {install,open,close,draw:()=>desk?.draw(),edited:()=>desk?.edited(),keys:e=>!!desk?.keys(e),
  reset(){close(false);loaded.clear();setup=null;},
  shows:asset=>!!desk?.root.getClientRects().length&&ui.clips().some(c=>c.asset===asset&&(!desk.clip||c.id===desk.clip)),
  resized:(c,text)=>resized(ui.data(),c,text),
  menu:(c,a)=>['audio','video'].includes(c.kind)&&a?.audio?.length&&!a.offline&&plays(c)?[['Make captions','caption',()=>open(c.id)]]:[],
  model:{moved,onTimeline,checks,search,spoken,captionClips,resized,shape,box,estimate,heard,near}};
})();
