'use strict';
// Pauses between words, and which of them get shorter. The program listens for them, the person
// chooses, and one step that can be undone takes the time out.
const tightenPauses=(()=>{
 const M=movieModel,TOOL='pauses',SENTENCE=1,LISTEN=2,TRACKS=4,VOICES=['dialogue','picture'];
 const START={shortest:.75,keep:.35,sentence:.6,music:false};
 const WHY={voice:'Another voice may overlap',listen:'There may be quiet speech here',tracks:'Another sound track is not quiet here',loud:'This clip is turned up here, so quiet sound may be heard',music:'This would shorten the music'};
 const keyOf=c=>c.asset+(c.audioTrack?'#'+c.audioTrack:'');

 // --- Pure parts, also used by the checks -------------------------------------
 // The clips in which a viewer can hear someone speak.
 function voices(data,media){
  const tracks=new Map(data.tracks.map(t=>[t.id,t])),solo=data.tracks.some(t=>t.solo);
  return data.clips.filter(c=>{const t=tracks.get(c.track);return ['audio','video'].includes(c.kind)&&t&&!t.mute&&(!solo||t.solo)&&!c.mute&&!c.detached&&c.speed!==0&&!!media(c)?.audio?.length;});
 }
 const joined=list=>{
  const out=[];
  for(const q of list.sort((a,b)=>a.lo-b.lo)){const last=out.at(-1);if(last&&q.lo<=last.hi+1e-6){last.hi=Math.max(last.hi,q.hi);last.bits|=q.bits;}else out.push({...q});}
  return out;
 };
 // Where a clip is quiet enough to cut, and where it does not play at all.
 function quiet(c,found,fps){
  const from=c.at,to=M.end(c),list=[{lo:-Infinity,hi:from,bits:0},{lo:to,hi:Infinity,bits:0}];
  for(const [start,end,a,b,bits] of found.pauses){
   const p=t=>timeCuts.place(c,t,fps),lo=p(start)<=from+.5?from:p(a),hi=p(end)>=to-.5?to:p(b);
   if(hi>lo&&hi>from&&lo<to)list.push({lo:Math.max(lo,from),hi:Math.min(hi,to),bits});
  }
  return joined(list);
 }
 // One row for each time in which everybody is quiet. A quiet start or end of a clip is no pause.
 // `results` has what was heard in each recording, and `pending` those that are still listened to.
 function rows({data,clips,media,results,pending=new Set(),said=[],spots=[],shortest=START.shortest,within=null}){
  const fps=M.rate(data.rate),tracks=new Map(data.tracks.map(t=>[t.id,t])),all=voices(data,media),talk=all.filter(c=>VOICES.includes(tracks.get(c.track).role)),out=[];
  const calm=new Map(),of=c=>{if(!calm.has(c.id))calm.set(c.id,quiet(c,results.get(keyOf(c)),fps));return calm.get(c.id);};
  for(const c of clips){
   const found=results.get(keyOf(c));if(!found||!timeCuts.plays(c)||!all.includes(c))continue;
   for(const [start,end,a,b,bits] of found.pauses){
    const p=t=>timeCuts.place(c,t,fps),from=p(start),to=p(end);
    if(from<=c.at+.5||to>=M.end(c)-.5)continue;
    let parts=[{lo:p(a),hi:p(b),bits}],voice=false,wait=false;
    for(const o of talk){
     if(o.id===c.id||o.at>=p(b)||M.end(o)<=p(a))continue;
     if(pending.has(keyOf(o))){wait=true;break;}
     if(!results.has(keyOf(o))||!timeCuts.plays(o)){voice=true;continue;}
     parts=parts.flatMap(x=>of(o).map(q=>({lo:Math.max(x.lo,q.lo),hi:Math.min(x.hi,q.hi),bits:x.bits|q.bits&~SENTENCE})).filter(y=>y.hi>y.lo));
    }
    // It comes when the other recording was listened to as well.
    if(wait)continue;
    const kept=(to-from-(p(b)-p(a)))/fps;
    for(const x of parts){
     const lo=Math.ceil(x.lo-1e-6),hi=Math.floor(x.hi+1e-6),long=(hi-lo)/fps+kept;
     if(hi-lo<2||long<shortest/(c.speed??1)-2.1/fps)continue;
     if(within&&(lo<within[0]||hi>within[1]))continue;
     const track=tracks.get(c.track),gain=Math.max(...[lo,(lo+hi)/2,hi].map(f=>M.sample(c,'gain',f-c.at)))+(track.gain||0)+(data.master||0);
     const other=x.bits&TRACKS&&all.some(o=>o.asset===c.asset&&(o.audioTrack||0)!==(c.audioTrack||0)&&o.at<hi&&M.end(o)>lo);
     out.push({id:c.id+'|'+start+'|'+lo,clip:c.id,lo,hi,long,kept,sure:!!found.sure,why:voice?'voice':x.bits&LISTEN?'listen':other?'tracks':gain>3?'loud':''});
    }
   }
  }
  // Two microphones find the same pause. It is shown once, with the reason to be careful if one has it.
  const list=[];
  for(const r of out.sort((a,b)=>a.lo-b.lo||b.hi-a.hi)){
   const last=list.at(-1);
   if(last&&r.lo<last.hi){last.why||=r.why;if(r.hi>last.hi)list.push({...r,lo:last.hi});}
   else list.push(r);
  }
  // A transcript may finish after the pause search, and other tracks may
  // change before the edit. Review those places even when the file was quiet.
  const words=said.filter(w=>w.text).sort((a,b)=>a.at-b.at);let n=0;
  const sounds=(list)=>{let i=0;list.sort((a,b)=>a.at-b.at);return r=>{
   while(i<list.length&&list[i].to<=r.lo+1e-6)i++;
   return i<list.length&&list[i].at<r.hi-1e-6;
  };};
  const spoken=sounds([...said]),unsure=sounds(spots.filter(s=>s.kind==='missed'||s.kind==='noisy'));
  const songs=all.filter(c=>tracks.get(c.track).role==='music');
  const good=list.filter(r=>r.hi-r.lo>1);
  for(const r of good){
   if(!r.why)r.why=spoken(r)?'voice':unsure(r)?'listen':songs.some(s=>s.id!==r.clip&&s.at<r.hi&&M.end(s)>r.lo)?'music':'';
   while(n<words.length&&(words[n].at+words[n].to)/2<r.lo)n++;
   r.after=words.slice(Math.max(0,n-5),n).filter(w=>w.to>r.lo-8*fps).map(w=>w.text).join(' ');
  }
  return good;
 }
 // What goes when these rows are chosen. One frame between two cuts would only flash up.
 function cutsOf(list){
  const out=[];
  for(const r of [...list].sort((a,b)=>a.lo-b.lo)){const last=out.at(-1);if(last&&r.lo-last.hi<=1)last.hi=Math.max(last.hi,r.hi);else out.push({lo:r.lo,hi:r.hi});}
  return out;
 }
 const seconds=s=>(s<10?(Math.round(s*10)/10).toFixed(1):Math.round(s))+' s';
 const spell=s=>s<60?seconds(s):Math.floor(Math.round(s)/60)+' min '+Math.round(s)%60+' s';

 // --- The view in the words panel ----------------------------------------------
 // What was chosen last stays for the next clip.
 let last={...START};
 function make(T,ui,host){
  let opts={...last},own=new Map(),list=[],built='',spots=[],focused=0,parts=null,opened=false,rangeWas='';
  const alike=j=>['shortest','keep','sentence'].every(k=>j.asked?.[k]===opts[k])&&!!j.asked?.music===opts.music;
  // Everyone who can be heard while these clips play is listened to, or a pause of one would cut the words of another.
  function sources(){
   const music=new Set(ui.data().tracks.filter(t=>t.role==='music').map(t=>t.id));
   const ready=c=>timeCuts.plays(c)&&!music.has(c.track);
   const mine=host.clips().filter(ready),with_=voices(ui.data(),ui.media).filter(v=>ready(v)&&mine.some(c=>v.at<M.end(c)&&M.end(v)>c.at)),all=new Map();
   for(const c of [...mine,...with_])if(!all.has(keyOf(c))&&ui.media(c)?.audio?.length&&!ui.media(c).offline)all.set(keyOf(c),{key:keyOf(c),asset:ui.media(c),track:c.audioTrack||0});
   return [...all.values()].map(s=>{
    const jobs=T.of(TOOL,s.key).filter(j=>alike(j)&&T.fits(j,s.asset)),done=jobs.findLast(j=>j.status==='done'),newest=jobs.at(-1);
    return {...s,done,ask:done?.result.most!=null&&!done.asked.sure?done.result.most:0,last:newest===done?null:newest,busy:T.busy(TOOL,s.key),error:T.problem(TOOL,s.key)};
   });
  }
  const chosen=r=>own.get(r.id)??(!r.why&&!r.sure);
  const picked=()=>list.filter(chosen);
  let search=0;
  async function find(sure=false){
   const run=++search,view=parts,window=T.who().open;
   const active=()=>run===search&&parts===view&&view?.lines.isConnected&&window===T.who().open;
   for(const s of sources().filter(s=>!s.busy&&(sure?s.ask:!s.done))){
    if(!active())return;
    const heard=T.of('words',s.key).findLast(j=>j.status==='done'&&T.fits(j,s.asset));
    await T.start(TOOL,s.key,{tool:TOOL,media:{id:s.asset.id,grant:s.asset.grant||'',size:s.asset.size??null,modified:s.asset.modified||null},
     settings:{track:s.track,...opts,sure,...(heard?{words:heard.id}:{})}});
   }
   if(active())host.draw();
  }
  const halt=()=>{search++;for(const s of sources())if(s.busy)void Promise.resolve(T.stop(TOOL,s.key)).catch(e=>toast(String(e.message||e)));};
  function build(from=sources()){
   const range=ui.marked(),sign=JSON.stringify([ui.revision(),range,from.map(s=>[s.key,s.done?.id,s.busy]),host.known()]);
   if(sign===built)return false;
   built=sign;
   const results=new Map(from.filter(s=>s.done&&!s.ask).map(s=>[s.key,{...s.done.result,sure:s.done.asked.sure}])),pending=new Set(from.filter(s=>s.busy&&!s.done).map(s=>s.key));
   const previous=new Map(list.map(r=>[r.id,r]));
   list=rows({data:ui.data(),clips:host.clips(),media:ui.media,results,pending,said:host.said(),spots:host.spots(),shortest:opts.shortest,within:range});
   // A choice of a different length or a newly risky pause is no longer approval.
   for(const r of list){
    const old=previous.get(r.id);
    if(!old||old.hi!==r.hi||old.why!==r.why||old.sure!==r.sure)own.delete(r.id);
   }
   return true;
  }
  const clock=f=>{const s=Math.max(0,f/ui.fps()),m=Math.floor(s/60);return m+':'+(s%60).toFixed(1).padStart(4,'0');};
  const say=(text,cls='')=>ui.el('p','tool-line '+cls,text);
  const task=(b,key)=>{b.dataset.key=key;return b;};
  // --- Drawing -------------------------------------------------------------
  function mount(main){
   const top=ui.el('div','cap-check tight-top'),line=ui.el('span'),meter=ui.el('progress'),lines=ui.el('div','tight-list'),foot=ui.el('div','cap-foot');
   ui.attr(line,'role','status');meter.max=1;ui.attr(meter,'aria-label','Looking for pauses');
   const next=task(ui.btn('Next one to listen to · F8','next',()=>toUnsure(1),'Next'),'next'),stop=task(ui.btn('Cancel','close',halt,'Cancel'),'stop');
   top.append(line,meter,next,stop);ui.attr(lines,'role','group');ui.attr(lines,'aria-label','Pauses. Space plays one, Enter chooses it.');
   lines.onkeydown=e=>{if(keys(e)){e.preventDefault();e.stopPropagation();}};
   lines.onclick=e=>{const n=e.target.closest('.tight-row');if(n&&!e.target.closest('button,input,label')){focus(+n.dataset.i);ui.showAt(list[+n.dataset.i].lo,true);}};
   main.append(top,lines,host.noteBox(),foot);
   parts={top,line,meter,next,stop,lines,foot,shown:'',footed:''};built='';
  }
  function options(){
   const d=ui.el('details','tool-more tight-options');d.open=opened;d.ontoggle=()=>{opened=d.open;};d.append(ui.el('summary','','Options'));
   const pick=(name,key,values,text=v=>v+' s')=>{
    const control=task(ui.choice(name,values.map(v=>[String(v),text(v)]),String(opts[key]),v=>{search++;opts={...opts,[key]:key==='music'?v==='true':Number(v)};last={...opts};own=new Map();built='';host.draw();}),'option-'+key);
    return ui.field(name,control);
   };
   d.append(pick('Shortest pause','shortest',[.4,.5,.75,1,1.5,2,3]),pick('Leave in each pause','keep',[.1,.2,.35,.5,.75]),pick('Leave between sentences','sentence',[.2,.35,.6,.8,1,1.5]),
    pick('Music in the recording','music',[false,true],v=>v?'Treat it as silence':'Keep it'));
   return d;
  }
  function facts(from){
   const done=from.filter(s=>s.done),has=code=>done.some(s=>s.done.result.notes?.includes(code)),range=ui.marked(),out=[];
   if(range)out.push('Only between '+clock(range[0])+' and '+clock(range[1])+'.');
   if(has('music_kept')||has('loud_background_kept'))out.push('Music and loud background sound are not counted as pauses.');
   if(has('cuts_music'))out.push('Some of these pauses hold music or other sound.');
   if(done.some(s=>s.done.result.more))out.push('Only the first 5,000 pauses are shown.');
   if(done.some(s=>s.done.result.damaged))out.push('Part of a recording is damaged, so pauses can be missing.');
   return out;
  }
  function row(r,i){
   const n=ui.el('div','tight-row');n.dataset.i=i;
   const label=ui.el('label'),box=ui.el('input');box.type='checkbox';box.checked=chosen(r);box.tabIndex=-1;
   const why=WHY[r.why]||'';ui.attr(box,'aria-label','Shorten the pause at '+clock(r.lo)+(why?'. '+why:''));
   box.onchange=()=>{own.set(r.id,box.checked);focused=i;tell();};box.onfocus=()=>rove(i);
   const text=ui.el('span','tight-text');text.append(ui.el('span','',seconds(r.long)+', becomes '+seconds(r.kept)));
   if(r.after){const s=ui.el('small','muted','after “'+r.after+'”');s.title=r.after;text.append(s);}
   if(why)text.append(ui.el('small','tight-why',why));
   label.append(box,ui.el('span','tight-time',clock(r.lo)));
   n.append(label,text,ui.btn('Play across the pause at '+clock(r.lo),'play',()=>{focus(i);hear(r);}));
   return n;
  }
  function fill(from){
   const {lines}=parts,top=lines.scrollTop,busy=from.some(s=>s.busy),failed=from.filter(s=>!s.done&&!s.busy&&(s.error||s.last)),ready=from.filter(s=>s.done),ask=from.filter(s=>s.ask);
   const intro=ui.el('div','cap-intro');spots=[];
   const loud=voices(ui.data(),ui.media),heard=host.clips().some(c=>timeCuts.plays(c)&&loud.some(v=>v.id===c.id));
   if(!heard)intro.append(say('Nobody can hear these clips. Pauses are found in sound that plays forward and is not muted.','strong'));
   else if(!ready.length&&!busy&&!failed.length)intro.append(say('Find quiet stretches between words. You choose which to shorten.'));
   for(const s of failed)intro.append(say((from.length>1?s.asset.name+': ':'')+(s.error||(s.last.status==='cancelled'?'Cancelled. Nothing was changed.':s.last.error||'This did not finish.')),'strong'));
   if(ask.length){
    const n=ask.reduce((n,s)=>n+s.ask,0),all=ask.reduce((n,s)=>n+s.done.result.duration,0);
    intro.append(say('This would remove '+spell(n)+' of '+spell(all)+'. Nothing is chosen yet.','strong'),ui.row(task(ui.btn('Show them anyway','list',()=>find(true),'Show them anyway'),'anyway')));
   }
   const again=failed.filter(s=>!s.last?.unreadable||s.error).length;
   if(heard&&!busy&&from.length>ready.length&&(again||!failed.length)){const text=failed.length?'Try again':'Find pauses';intro.append(ui.row(task(ui.btn(text,failed.length?'redo':'search',()=>find(),text,'commit'),'find')));}
   if(heard&&ready.length&&!busy&&!list.length&&!ask.length){opened=true;intro.append(say('No pause is longer than '+opts.shortest+' seconds.','strong'));}
   intro.append(...facts(from).map(t=>say(t,'small')),...(heard?[options()]:[]));
   const all=document.createDocumentFragment();all.append(intro);
   list.forEach((r,i)=>{const n=row(r,i);spots.push(n);all.append(n);});
   lines.replaceChildren(all);lines.scrollTop=top;
   focused=Math.max(0,Math.min(focused,spots.length-1));rove(focused);
  }
  function draw(){
   if(!parts?.lines.isConnected)return;
   const from=sources(),changed=build(from),sign=JSON.stringify([built,opts,from.map(s=>[s.last?.id,s.last?.status,s.error,s.ask])]);
   if(changed||sign!==parts.shown){
    const held=parts.lines.contains(document.activeElement)?document.activeElement:null,key=held?.closest('[data-key]')?.dataset.key,inRow=!!held?.closest('.tight-row');
    parts.shown=sign;fill(from);
    if(held){const n=key&&parts.lines.querySelector('[data-key="'+key+'"]');if(n)n.focus({preventScroll:true});else if(inRow&&spots.length)focus(focused);else parts.lines.querySelector('button,summary')?.focus({preventScroll:true});}
    ui.redraw();
   }
   const busy=from.filter(s=>s.busy),now=busy.find(s=>T.latest(TOOL,s.key)?.status==='running')||busy[0],unsure=list.filter(r=>r.why).length;
   const p=now&&T.progress(TOOL,now.key),n=from.length-busy.length;
   const text=now?(from.length>1?n+' of '+from.length+' recordings checked. ':'')+p.line:list.length?T.plural(list.length,'pause')+(unsure?', '+unsure+' to listen to':''):'';
   if(parts.line.textContent!==text)parts.line.textContent=text;
   parts.meter.hidden=!now||p.value==null;if(now&&p.value!=null)parts.meter.value=p.value;
   parts.stop.hidden=!now;parts.next.hidden=!!now||!unsure;parts.top.hidden=!text;
   tell();
  }
  function tell(){
   const {foot}=parts,all=picked(),cuts=cutsOf(all),fps=ui.fps(),gone=timeCuts.frames(cuts)/fps,busy=sources().some(s=>s.busy);
   const now=JSON.stringify([ui.revision(),all.length,gone,busy,cuts,list.length>0]);
   if(now===parts.footed)return;
   parts.footed=now;
   const held=foot.contains(document.activeElement)?document.activeElement.dataset.key:null,label=all.length?'Remove '+T.plural(all.length,'pause'):'Remove pauses';
   const go=task(ui.btn(label,'cut',apply,label,'commit'),'go'),hearAll=task(ui.btn('Play it tightened','play',playAll,'Play it tightened'),'all');
   go.disabled=hearAll.disabled=!all.length||busy;
   const music=all.length&&wordCut.model.music(ui.data(),cuts,new Set(all.map(r=>r.clip)));
   foot.replaceChildren(say(!list.length?'Nothing changes until you remove them.':all.length?spell(gone)+' shorter.'+(music?' Music will be cut here too.':all.some(r=>r.why==='music')?' This also shortens the music.':''):'Choose a pause to remove.','cap-say'),ui.row(go,hearAll));
   if(held)(foot.querySelector('[data-key="'+held+'"]:not(:disabled)')||spots[focused]?.querySelector('input'))?.focus({preventScroll:true});
   ui.redraw();
  }
  // --- Moving, hearing and removing ------------------------------------------
  function rove(i){spots[focused]?.querySelector('input').setAttribute('tabindex','-1');focused=i;spots[i]?.querySelector('input').setAttribute('tabindex','0');}
  function focus(i){const n=spots[i];if(!n)return;rove(i);n.querySelector('input').focus({preventScroll:true});n.scrollIntoView({block:'nearest'});}
  function go(i){if(!spots[i])return;focus(i);ui.showAt(list[i].lo,true);}
  function toUnsure(way){
   const all=list.map((r,i)=>r.why?i:-1).filter(i=>i>=0);if(!all.length)return;
   const on=parts.lines.contains(document.activeElement);
   go((way>0?all.find(i=>on?i>focused:i>=focused):all.findLast(i=>i<focused))??(way>0?all[0]:all.at(-1)));
  }
  function hear(r){const edge=Math.round(ui.fps()*.85);ui.rehearse(Math.max(0,r.lo-edge),r.hi+edge,[{lo:r.lo,hi:r.hi}],r.lo);}
  function playAll(){
   const cuts=cutsOf(picked());if(!cuts.length)return;
   const at=ui.now(),first=cuts.find(c=>c.hi>at)||cuts[0],from=Math.max(0,first.lo-Math.round(ui.fps()*1.5));
   ui.rehearse(from,Math.round(M.duration(ui.data())),cuts,from);
  }
  function apply(){
   if(sources().some(s=>s.busy))return;
   const was=JSON.stringify(cutsOf(picked()));draw();
   const all=picked(),cuts=cutsOf(all);if(!all.length)return;
   if(JSON.stringify(cuts)!==was)throw Error('The movie changed. Look at this again.');
   const name='Remove '+T.plural(all.length,'pause'),gone=timeCuts.frames(cuts)/ui.fps();
   host.edit(name,d=>timeCuts.apply(d,cuts));own=new Map();
   host.done('Removed '+T.plural(all.length,'pause')+'. The movie is '+spell(gone)+' shorter.',cuts[0].lo);
  }
  const all=yes=>{own=new Map(list.map(r=>[r.id,yes&&!r.why]));spots.forEach((n,i)=>{n.querySelector('input').checked=chosen(list[i]);});tell();};
  function keys(e){
   if(e.key==='F8'){toUnsure(e.shiftKey?-1:1);return true;}
   if(e.target.closest('select,summary,button'))return false;
   if((e.ctrlKey||e.metaKey)&&!e.altKey&&!e.shiftKey&&e.key.toLowerCase()==='a'&&list.length){all(true);return true;}
   if(e.ctrlKey||e.altKey||e.metaKey)return false;
   if(e.key==='Escape'){host.close();return true;}
   const n=e.target.closest('.tight-row');if(!n)return false;
   const i=+n.dataset.i,to={ArrowDown:i+1,ArrowUp:i-1,Home:0,End:spots.length-1}[e.key];
   if(to!=null){go(to);return true;}
   if(e.key===' '){hear(list[i]);return true;}
   if(e.key==='Enter'&&e.shiftKey){guarded(apply)();return true;}
   if(e.key==='Enter'||e.key.toLowerCase()==='x'){const box=n.querySelector('input');box.checked=!box.checked;box.onchange();return true;}
   return false;
  }
  return {mount,draw,keys,first:()=>parts?.lines.querySelector('[data-key=find]')||spots[focused]?.querySelector('input')||parts?.lines.querySelector('summary'),
   // The marked range has no message of its own.
   look(){const now=JSON.stringify(ui.marked());if(now!==rangeWas){rangeWas=now;draw();}},
   cuts:()=>parts?.lines.isConnected?cutsOf(picked()):[],leave(){parts=null;},rows:()=>list};
 }
 return {make,model:{voices,rows,cutsOf,quiet}};
})();
if(typeof module!=='undefined'&&module.exports)module.exports=tightenPauses;
