'use strict';
// Words that are chosen in the words panel, and the time that leaves the movie when they are cut.
// The program finds the quiet places. Nothing changes until the person presses the button.
const wordCut=(()=>{
 const M=movieModel,TIME=1,key=w=>w.clip+'|'+w.id,middle=w=>(w.at+w.to)/2,called=w=>'“'+(w.text||w.heard)+'”';
 // --- Pure parts, also used by the checks -----------------------------------
 // All that goes with the chosen words. Between them can be words that the list shows from another
 // microphone, and words that were only taken out of the captions. Both are still in this sound.
 function whole(said,items,run){
  if(!run.length)return [];
  const own=new Set(run.map(key)),shown=new Set(items.map(key)),clips=new Set(run.map(w=>w.clip));
  const from=Math.min(...run.map(w=>w.at)),to=Math.max(...run.map(w=>w.to));
  return said.filter(w=>own.has(key(w))||!shown.has(key(w))&&clips.has(w.clip)&&middle(w)>from&&middle(w)<to);
 }
 // One question for each stretch of a recording that plays without a break, also over a split. A
 // recording that is used twice is only cut where the words were chosen.
 function pieces(data,words){
  const by=new Map(),out=[],fps=M.rate(data.rate);
  for(const w of words){if(!by.has(w.clip))by.set(w.clip,[]);by.get(w.clip).push(w);}
  for(const [c,list] of [...by].map(([id,list])=>[M.get(data.clips,id),list]).filter(([c])=>c).sort((a,b)=>a[0].at-b[0].at)){
   const p=out.find(p=>p.job===list[0].job&&timeCuts.follows(p.clips.at(-1),c,fps));
   if(p){p.clips.push(c);p.words.push(...list);}else out.push({job:list[0].job,clips:[c],words:[...list]});
  }
  return out;
 }
 // Why a person should hear this cut first. Only the words at its edges decide where it is.
 function doubt(said,words,spots,cuts){
  const own=new Set(words.map(key));
  for(const id of new Set(words.map(w=>w.clip))){
   const line=said.filter(w=>w.clip===id).sort((a,b)=>a.at-b.at),mine=w=>!!w&&own.has(key(w));
   for(let i=0;i<line.length;i++){
    const edge=mine(line[i])?!mine(line[i-1])||!mine(line[i+1]):mine(line[i-1])||mine(line[i+1]);
    if(edge&&line[i].flag&TIME)return 'The time of '+called(line[i])+' is not certain. Play it first.';
   }
  }
  return spots.some(s=>s.kind==='missed'&&cuts.some(c=>s.at<c.hi&&s.to>c.lo))?'Words may be missing here. Play it first.':'';
 }
 // Words that nobody chose and that go too, because someone else speaks at the same time.
 function also(items,words,cuts){
  const own=new Set(words.map(key));
  return items.filter(w=>!own.has(key(w))&&cuts.some(c=>w.at<c.hi-1e-6&&w.to>c.lo+1e-6));
 }
 // Music that began before a cut stays in one piece. Only what starts in it, or is linked, is cut.
 const music=(data,cuts,own)=>timeCuts.under(data,cuts,own).some(x=>{
  if(!x.music)return false;
  const c=M.get(data.clips,x.id);return !!c.group||cuts.some(k=>c.at>=k.lo&&c.at<k.hi);
 });
 // One frame of fade on each side of a join that can be heard.
 function soften(data,cuts,rough,tracks){
  for(const k of rough){
   const at=timeCuts.after(cuts,k.lo);
   for(const c of [...data.clips])if(tracks.has(c.track)&&c.asset){
    if(M.end(c)===at&&!(c.audioOut??c.fadeOut))M.patchClip(data,c.id,{audioOut:1});
    if(c.at===at&&!(c.audioIn??c.fadeIn))M.patchClip(data,c.id,{audioIn:1});
   }
  }
 }
 const seconds=s=>(s<10?(Math.round(s*10)/10).toFixed(1):Math.round(s))+' s';

 // --- The chosen words of one open panel --------------------------------------
 function make(T,ui,host){
  let picked=new Set(),turn=0,plan=null,working=false,slow=false,error='',room=.08,soft=true,played='',more=false,cutting=false,timer=0;
  const has=w=>!!w&&picked.has(key(w)),run=()=>picked.size?host.said().filter(has):[],words=()=>whole(host.said(),host.items(),run());
  let owner=null;
  const ours=()=>owner!=null&&T.same(owner,T.who());
  // Some word and warning updates arrive independently of the movie revision.
  const mark=list=>JSON.stringify([ui.revision(),room,list.map(w=>[key(w),w.add||0,w.at,w.to,w.flag]),host.spots().filter(s=>s.kind==='missed').map(s=>[s.at,s.to])]);
  const current=()=>plan&&ours()&&plan.mark===mark(words())?plan:null;
  function reset(){turn++;clearTimeout(timer);if(working&&ours())T.ask('cut-stop',{},owner).catch(()=>{});plan=null;working=slow=false;error=played='';}
  function pick(list){
   reset();picked=new Set(list.map(key));owner=picked.size?T.who():null;soft=true;more=false;
   if(picked.size)timer=setTimeout(()=>void measure(),300);
   host.draw();
  }
  const clear=()=>{if(picked.size)pick([]);};
  // The movie or the words changed. What is still there stays chosen.
  function fit(){
   if(!picked.size)return;
   const left=run();
   if(!left.length){reset();picked=new Set();return;}
   if(left.length!==picked.size)picked=new Set(left.map(key));
   if(!cutting&&plan&&!current()){reset();timer=setTimeout(()=>void measure(),300);}
  }
  async function measure(){
   if(!ours())return;
   reset();
   const mine=turn,project=T.who(),still=()=>mine===turn&&T.same(project,T.who());
   working=true;host.draw();
   const wait=setTimeout(()=>{if(still()&&working){slow=true;host.draw();}},400);
   try{
    // A word that was typed a moment ago is on the disk first.
    await host.settled();if(!still())return;
    const list=words(),sign=mark(list),data=ui.data(),fps=ui.fps(),wanted=[];let uneven=false,damaged=false;
    for(const p of pieces(data,list)){
     const got=await T.ask('cut',{id:p.job,words:p.words.filter(w=>!w.add).map(w=>w.i),typed:p.words.filter(w=>w.add).map(w=>w.add),fps,room},project);
     if(!still())return;
     uneven||=got.uneven;damaged||=got.damaged;
     for(const c of p.clips)for(const [from,to,harsh] of got.gone)wanted.push({clip:c.id,from,to,harsh});
    }
    // The movie changed while it was measured.
    if(mark(words())!==sign){working=false;timer=setTimeout(()=>void measure(),100);return;}
    const cuts=timeCuts.plan(data,wanted),own=new Set(list.map(w=>w.clip)),places=wanted.filter(w=>w.harsh).map(w=>timeCuts.shade(M.get(data.clips,w.clip),w.from,w.to,fps)).filter(Boolean);
    const out=also(host.items(),list,cuts),other=timeCuts.under(data,cuts,own);
    const song=other.some(x=>x.music),overlap=other.some(x=>!x.music&&['picture','dialogue'].includes(M.get(data.tracks,M.get(data.clips,x.id).track)?.role));
    const listen=doubt(host.said(),list,host.spots(),cuts)||((song||damaged)?'Play it first.':'');
    plan={mark:sign,cuts,rough:cuts.filter(k=>places.some(s=>s.lo<k.hi&&s.hi>k.lo)),seconds:timeCuts.frames(cuts)/fps,doubt:listen,
     tracks:new Set(list.map(w=>M.get(data.clips,w.clip)?.track)),notes:[out.length?'This also cuts '+called({text:out.map(w=>w.text).join(' ')})+'.':overlap&&'This also cuts sound from another track.',
      song&&(music(data,cuts,own)?'Music will be cut here too.':'This also shortens the music.'),
      uneven&&'This recording has an uneven frame rate, so a cut can be a frame off.',damaged&&'Part of this recording is damaged.'].filter(Boolean)};
   }catch(e){if(still())error=String(e.message||e);}
   finally{clearTimeout(wait);if(still()&&!timerWaits()){working=slow=false;host.draw();}}
  }
  const timerWaits=()=>!plan&&!error&&!working;
  function halt(){reset();error='Cancelled. Nothing was changed.';host.draw();}
  // Before the answer is there, the words themselves show about where it will be.
  function cuts(){
   if(!picked.size)return [];
   const p=current();if(p)return p.cuts;
   const out=[];
   for(const w of words().sort((a,b)=>a.at-b.at)){const last=out.at(-1);if(last&&w.at<=last.hi+ui.fps()/2)last.hi=Math.max(last.hi,w.to);else out.push({lo:w.at,hi:w.to});}
   return out;
  }
  // The movie can change while it is measured, also by somebody else. Then it is measured again, but never for
  // words that were chosen since: what was asked for were these.
  async function ready(){
   const asked=picked;
   for(let n=0;n<3&&ours()&&picked===asked&&!current()&&!(n&&error);n++)await measure();
   return picked===asked?current():null;
  }
  async function play(){
   const p=await ready();if(!p?.cuts.length||p!==current())return;
   const edge=Math.round(ui.fps()*1.5),lo=p.cuts[0].lo;
   ui.rehearse(Math.max(0,lo-edge),p.cuts.at(-1).hi+edge,p.cuts,lo);
   played=p.mark;host.draw();
  }
  async function cut(){
   if(cutting||!picked.size)return;
   cutting=true;
   try{
    const n=run().length,p=await ready();if(!p||p!==current())return;
    if(!p.cuts.length)throw Error('These words are too short to cut on their own. Select more of them.');
    if(p.doubt&&played!==p.mark){host.draw();return;}
    host.edit('Cut '+T.plural(n,'word'),d=>{timeCuts.apply(d,p.cuts);if(soft)soften(d,p.cuts,p.rough,p.tracks);});
    reset();picked=new Set();
    host.done('Cut '+T.plural(n,'word')+'. The movie is '+seconds(p.seconds)+' shorter.',p.cuts[0].lo);
   }catch(e){error=String(e.message||e);host.draw();}
   finally{cutting=false;}
  }
  async function copy(){await navigator.clipboard.writeText(run().map(w=>w.text).filter(Boolean).join(' '));toast('Copied');}
  // What the buttons under the words say. It is drawn again only when this changes.
  const sign=()=>JSON.stringify([[...picked],!!current(),working,slow,error,soft,more,room,played===plan?.mark]);
  function foot(f,keyed){
   const list=run(),p=current(),n=list.length,spoken=list.reduce((s,w)=>s+w.to-w.at,0)/ui.fps(),again=p&&played===p.mark,rough=!!p?.rough.length;
   const line=ui.el('p','tool-line cap-say'),text=error||(slow?'Finding a quiet place to cut':p?[p.doubt&&!again?p.doubt:'',...p.notes,rough?'You may hear this cut.':''].filter(Boolean).join(' '):'');
   line.append(ui.el('strong','',T.plural(n,'word')+', '+(p?'':'about ')+seconds(p?p.seconds:spoken)+'. '));
   const say=ui.el('span','',text);ui.attr(say,'role','status');line.append(say);
   const label=p?.doubt&&again?'Cut anyway':'Cut from the movie',go=keyed(ui.btn(label,'cut',cut,label,'commit'),'cut');
   go.disabled=!!error||!!p?.doubt&&!again;
   const second=error?keyed(ui.btn('Try again','redo',()=>measure(),'Try again'),'again'):slow?keyed(ui.btn('Cancel','close',halt,'Cancel'),'halt'):keyed(ui.btn('Play without it','play',play,'Play without it'),'hear');
   const rest=keyed(ui.btn(more?'Fewer choices':'More choices','controls',()=>{more=!more;host.draw();}),'more');ui.attr(rest,'aria-expanded',more);
   f.append(line,ui.row(go,second,rest));
   if(!more)return;
   const texts=list.filter(w=>w.text),calm=rough&&keyed(ui.btn(soft?'The sound fades at the cut':'The sound stops hard at the cut','audio',()=>{soft=!soft;host.draw();},'Soften the sound'),'soft');
   if(calm)ui.attr(calm,'aria-pressed',soft);
   f.append(ui.row(...(texts.length?[keyed(ui.btn('Remove from captions','remove',()=>host.remove(texts),'Remove from captions'),'off'),
     keyed(ui.btn('Copy the words · Ctrl C','copy',copy,'Copy the words'),'copy')]:[]),
    keyed(ui.btn('Mark this range','mark',()=>{const k=cuts();ui.range(Math.floor(k[0].lo),Math.ceil(k.at(-1).hi));},'Mark this range'),'range'),...(calm?[calm]:[]),
    keyed(ui.choice('Room around the cut',[[.02,'Cut close to the words'],[.08,'Leave a little room'],[.2,'Leave more room']],room,v=>{room=Number(v);measure();}),'room')));
  }
  // A pending ready() must also see that the old selection ended.
  function close(){picked=new Set();reset();owner=null;}
  return {pick,clear,fit,has,any:()=>picked.size>0,run,cuts,play,cut,copy,foot,sign,close};
 }
 return {make,seconds,model:{whole,pieces,doubt,also,music,soften}};
})();
if(typeof module!=='undefined'&&module.exports)module.exports=wordCut;
