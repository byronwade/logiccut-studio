'use strict';
// Words on the timeline: which are the same, which are nearly the same, and whose words a
// caption holds. Nothing here knows the page or the project, so the checks can try every rule.
const captionWords=(()=>{
 // Within this many seconds two microphones hear one word.
 const ONE=.35,MOST=2e5;
 // So many seconds from its place in the captions a word is still looked for.
 const MOVED=6;
 // Where two words could be the one in a caption, it is the one that is said now, then one that was heard
 // and corrected, then one that a correction said before it was changed.
 const HEARD=.9,WAS=.5;
 const WIDE=/[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}ー]/u,UNSPACED=/[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\p{Script=Thai}ー]/u,OPENS=/[\p{Ps}\p{Pi}]/u;
 // An accent does not make another word. The signs of Hindi, Japanese and Thai do.
 const NOT=/[\u0300-\u036f\u064b-\u065f\u0670\ufe00-\ufe0f]|[^\p{L}\p{N}\p{M}]/gu,signs=new Map();
 const sign=ch=>{let p=signs.get(ch);if(p===undefined)signs.set(ch,p=ch.normalize('NFKD').toLowerCase().replace(NOT,''));return p;};
 // The letters of a text, and where each one stands in it.
 function letters(text){
  let s='';const at=[];
  for(let i=0;i<text.length;){const ch=String.fromCodePoint(text.codePointAt(i)),p=sign(ch);for(let k=0;k<p.length;k++)at.push(i);s+=p;i+=ch.length;}
  return {s,at};
 }
 const plain=text=>letters(text).s;

 // Chinese and Japanese are written without spaces. A passage that was typed as one is cut
 // where its words end, or it would be one line that no picture is wide enough for.
 function wideWords(text){
  if(text.length<8||!WIDE.test(text))return [text];
  const out=[];
  for(const {segment} of new Intl.Segmenter('ja',{granularity:'word'}).segment(text)){
   // Marks stay with the word before them, brackets that open with the one after them.
   const first=[...segment][0],before=[...out.at(-1)||''].at(-1)||'';
   if(before&&!OPENS.test(before)&&(WIDE.test(before)||/[\u3001-\u3011\uff01-\uff65]/.test(before))&&(WIDE.test(first)||OPENS.test(first)))out.push(segment);
   else out[Math.max(0,out.length-1)]=(out.at(-1)||'')+segment;
  }
  return out;
 }
 // A passage is said word by word, each for as long as its letters take.
 function pieces(w){
  const parts=w.text.split(/\s+/).filter(Boolean).flatMap(wideWords),total=parts.reduce((n,p)=>n+p.length,0)||1;let at=w.at;
  return parts.map(text=>{const from=at;at+=(w.to-w.at)*text.length/total;return {text,at:from,to:at};});
 }
 // One entry for each spoken word, in order and never backwards.
 function spoken(items,fps){
  const out=items.flatMap(w=>pieces(w).map(p=>({text:p.text,start:p.at/fps,end:p.to/fps,flag:w.flag}))).sort((a,b)=>a.start-b.start);
  out.forEach((w,i)=>{
   const next=out[i+1];
   if(i&&w.start<=out[i-1].start)w.start=out[i-1].start+.001;
   if(next&&w.end>next.start)w.end=next.start;
   w.end=Math.max(w.end,w.start+.001);
  });
  return out;
 }
 // Two microphones in one room hear the same word. It is one word, so it is shown once, and what
 // a person decided about it in one of them counts: another text, or no text at all.
 function once(list,fps){
  const heard=[];let first=0;
  // A guest who now overlaps a host may have been corrected elsewhere. If the
  // caption already gives that guest a word of their own, it is not an echo.
  const kept=new Set(list.flatMap(w=>w.kept?[w.kept]:[]));
  for(const w of [...list].sort((a,b)=>a.at-b.at||a.to-b.to)){
   if(w.aside&&kept.has(w.id))continue;
   while(first<heard.length&&w.at-heard[first][0].at>=ONE*fps)first++;
   let same=null;
   for(let n=first;n<heard.length&&!same;n++)if(heard[n].every(x=>(x.job!==w.job||x.id===w.id)&&!x.beside?.has(w.id)&&!w.beside?.has(x.id))&&heard[n].some(x=>x.forms.some(f=>f&&w.forms.includes(f))))same=heard[n];
   if(same)same.push(w);else heard.push([w]);
  }
  // One that only stands `aside` tells what was decided about a word, and is no word of its own.
  return heard.filter(all=>all.some(w=>!w.aside)).map(all=>all.find(w=>w.fixed&&!w.aside)||all.find(w=>w.fixed)||all[0]).filter(w=>w.text).sort((a,b)=>a.at-b.at||a.to-b.to);
 }

 // How many letters differ, or more than `most`.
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
 const allow=s=>s.length<4?0:s.length<8?1:2,close=(a,b)=>apart(a,b,allow(a))<=allow(a);
 // Exact words and phrases first, then words that are nearly the same. One entry can hold a
 // whole passage, and each word in it can be found.
 function search(texts,query){
  const asked=query.split(/\s+/).map(plain).filter(Boolean),all=asked.join(''),found=[],taken=new Set();
  if(!all)return found;
  const owner=[],begins=[],whole=[],parts=[];let joined='';
  texts.forEach((text,i)=>{
   const {s,at}=letters(text);let part='',word='';
   for(let k=0;k<s.length;k++){
    const gap=k&&at[k]!==at[k-1]?text.slice(at[k-1],at[k]).replace(/^[\p{L}\p{N}\p{M}]+/u,''):'',begin=!k||/[^'’\p{M}]/u.test(gap);
    if(begin&&part){parts.push([part,i]);part='';}
    if(/\s/.test(gap)&&word){whole.push([word,i]);word='';}
    part+=s[k];word+=s[k];owner.push(i);begins.push(begin);
   }
   if(part)parts.push([part,i]);if(word)whole.push([word,i]);
   joined+=s;
  });
  const free=UNSPACED.test(all);
  for(let n=joined.indexOf(all);n>=0;n=joined.indexOf(all,n+1)){
   if(!begins[n]&&!free)continue;
   const from=owner[n],upto=owner[n+all.length-1];
   if(taken.has(from))continue;
   found.push({from,upto,near:false});for(let i=from;i<=upto;i++)taken.add(i);
  }
  const seen=new Set();
  for(const words of [whole,parts])for(let n=0;n+asked.length<=words.length;n++){
   const from=words[n][1],upto=words[n+asked.length-1][1],key=from+'-'+upto;
   if(taken.has(from)||seen.has(key))continue;
   if(asked.every((q,k)=>close(q,words[n+k][0]))){seen.add(key);found.push({from,upto,near:true});}
  }
  return found.sort((a,b)=>a.from-b.from||a.upto-b.upto);
 }

 // --- Whose words a caption holds ------------------------------------------
 // A caption does not say who spoke. This finds out from the letters and the times of every
 // word that Studio knows, and only what is told to be one of the words that are made anew
 // leaves a caption. A word too many is seen on the screen. A lost one is not.

 // A caption, its letters, and where a word can begin: 1 between two signs that need no space,
 // 2 after a hyphen that ends a line, 3 at a space.
 function reading(c){
  const text=c.text,{s,at}=letters(text),n=s.length,start=Array(n+1).fill(-1),kind=Array(n+1).fill(0),letter=k=>String.fromCodePoint(text.codePointAt(at[k]));
  for(let k=1;k<n;k++){
   if(at[k]===at[k-1]||/^\p{M}/u.test(letter(k)))continue;
   const gap=text.slice(at[k-1]+letter(k-1).length,at[k]),space=gap.search(/\s\S*$/);
   if(space>=0){start[k]=at[k]-gap.length+space+1;kind[k]=/^\p{M}*[-‐]\n$/u.test(gap)?2:3;}
   else if(UNSPACED.test(letter(k))||UNSPACED.test(letter(k-1))){start[k]=at[k]-/[\p{Ps}\p{Pi}]*$/u.exec(gap)[0].length;kind[k]=1;}
  }
  start[0]=0;start[n]=text.length;
  return {c,text,s,n,start,kind,marks:[]};
 }
 // The letters from a to b as text again. A word that a line break cut after its hyphen is whole.
 const said=(r,a,b)=>r.text.slice(a?r.start[a]:0,b===r.n?r.text.length:r.start[b]).replace(/([\p{L}\p{N}]\p{M}*[-‐])\n(?=[\p{L}\p{N}])/gu,'$1').trim();
 // Which of these words, in this order, explain the most letters from a to b.
 function spell(r,a,b,list,worth){
  const n=b-a,m=list.length,best=Array.from({length:n+1},()=>new Float64Array(m+1)),step=Array.from({length:n+1},()=>new Uint8Array(m+1));
  for(let i=n-1;i>=0;i--)for(let j=m-1;j>=0;j--){
   const w=list[j],k=a+i,z=k+w.s.length;let value=best[i+1][j],how=1;
   if(best[i][j+1]>value){value=best[i][j+1];how=2;}
   if(z<=b&&r.start[k]>=0&&r.start[z]>=0&&r.s.startsWith(w.s,k)){
    const v=best[z-a][j+1]+worth(w,r.c.at+r.c.n*k/r.n);
    if(v>value){value=v;how=3;}
   }
   best[i][j]=value;step[i][j]=how;
  }
  const out=[];
  for(let i=0,j=0;i<n&&j<m;){
   if(step[i][j]===3){const w=list[j];out.push({a:a+i,b:a+i+w.s.length,w});i+=w.s.length;j++;}
   else if(step[i][j]===2)j++;else i++;
  }
  return out;
 }
 // caps: captions of one track in order. known: every word of the clips there that Studio knows, as
 // {at,to,texts,was,own,voice,old,word}, where texts holds what was heard and what it was corrected to, `was` what
 // it was corrected to before that, `own` is one that is made anew and `old` one from an earlier listening. blind: the times in which a clip
 // plays whose words Studio does not know. times: what is made anew.
 // For each caption it gives the parts that stay outside those times, and `stay` holds the words
 // of others inside them. `out` holds what leaves although no clip is known to say it there.
 // If a guest moves or changes speed, the old captions still contain each person's
 // words in order. When every word can be accounted for exactly, each belongs to
 // one speaker. A second guess for the same guest must not replace a host word.
 // Keep the more general matching below for cuts, overlaps and incomplete records.
 function separate({caps,known,times,blind=[],fps}){
  if(!caps.length||times.length!==1||blind.length||caps[0].at<times[0][0]||caps.at(-1).at+caps.at(-1).n>times[0][1])return;
  const live=known.filter(w=>!w.old),own=live.filter(w=>w.own),guest=live.filter(w=>!w.own);
  if(!own.length||!guest.length||own.some(w=>w.voice!==own[0].voice)||guest.some(w=>w.voice!==guest[0].voice))return;
  const tokens=[];
  for(const c of caps){
   if(UNSPACED.test(c.text))return;
   const r=reading(c);
   if(!r.n)return;
   for(let a=0;a<r.n;){
    let b=a+1;while(b<r.n&&r.kind[b]!==3)b++;
    tokens.push({c,s:r.s.slice(a,b),text:said(r,a,b)});a=b;
   }
  }
  const inOrder=(a,b)=>a.at-b.at||a.to-b.to;
  const split=(w,text)=>pieces({text,at:w.at,to:w.to}).map(p=>({...p,s:plain(p.text),word:w.word})).filter(p=>p.s);
  const others=guest.flatMap(w=>split(w,w.texts.at(-1))).sort(inOrder);
  if(!others.length||others.length>=tokens.length)return;
  const mine=own.sort(inOrder).map(w=>[...new Set([...(w.was||[]),...w.texts])].map(text=>split(w,text)));
  // A line may hold a previous correction. Try those spellings too, but only in
  // the caption at the original time. Do not guess a solution to a large tangle
  // of repeated words. Each state consumes a word (or an explicit removal).
  const todo=[{i:0,j:0,k:0}],seen=new Set();
  let match;
  while(todo.length&&seen.size<Math.min(MOST,8*(tokens.length+mine.length))){
   const step=todo.pop(),{i,j,k}=step,key=i+'|'+j+'|'+k;
   if(seen.has(key))continue;
   seen.add(key);
   if(i===mine.length&&j===others.length&&k===tokens.length){match=step;break;}
   if(j<others.length&&tokens[k]?.s===others[j].s)todo.push({i,j:j+1,k:k+1,prev:step});
   for(const phrase of mine[i]||[]){
    if(phrase.every((p,n)=>{const t=tokens[k+n];return t&&t.s===p.s&&p.at>=t.c.at-.51&&p.at<t.c.at+t.c.n+.51;}))
     todo.push({i:i+1,j,k:k+phrase.length,prev:step,phrase});
   }
  }
  if(!match)return;
  for(let step=match;step.prev;step=step.prev){
   if(step.phrase)step.phrase.forEach((p,n)=>{tokens[step.prev.k+n].host=p;});
   else tokens[step.prev.k].guest=others[step.prev.j];
  }
  const beside=new Set(own.flatMap(w=>w.word?[w.word.id]:[])),stay=[];
  for(let i=0;i<tokens.length;){
   if(tokens[i].host){i++;continue;}
   // A clip moved elsewhere still speaks in the same order and rhythm. Keep
   // that rhythm between the caption edges and any host words on this line.
   const c=tokens[i].c;
   let j=i+1;while(tokens[j]?.guest&&tokens[j].c===c)j++;
   const left=tokens[i-1]?.host,right=tokens[j]?.host;
   let a=Math.max(c.at,left?.to??c.at),b=Math.min(c.at+c.n,right?.at??c.at+c.n);
   if(b<=a)a=Math.max(c.at,(left?.at??c.at)+.001);
   if(b<=a)return;
   const first=tokens[i].guest.at,span=tokens[j-1].guest.to-first;
   if(span<=0)return;
   const fits=first>=a-.51&&first+span<=b+.51;
   const time=t=>fits?t:a+(t-first)*(b-a)/span;
   for(;i<j;i++){
    const {s,text,guest:p}=tokens[i];
    stay.push({id:'c'+stay.length,job:'caption',clip:null,at:time(p.at),to:time(p.to),flag:0,close:false,
     text,fixed:!!p.word?.fixed,forms:[s],beside,other:true,kept:p.word?.id});
   }
  }
  return {parts:caps.map(()=>[]),stay,out:[],unsaid:[],told:new Set(live)};
 }

 function claim(all){
  const exact=separate(all);if(exact)return exact;
  const got=assign(all),lists=new Map();
  // A clip that was moved since says the same words, only not where the captions have them.
  if(got.unsaid.length)for(const w of all.known)if(!w.own&&!w.old){if(!lists.has(w.voice))lists.set(w.voice,[]);lists.get(w.voice).push(w);}
  const by=moves(got,lists,all.fps);
  if(!by.size)return got;
  const moved=all.known.flatMap(w=>(by.get(w.voice)||[]).map(n=>({...w,at:w.at+n,to:w.to+n,voice:w.voice+'|'+n}))),still=all.known.filter(w=>!by.has(w.voice));
  // It says a word once. Only captions that were partly made after the move have it in both places.
  const there=assign({...all,known:[...still,...moved]}),both=assign({...all,known:[...all.known,...moved]});
  return there.unsaid.length>both.unsaid.length?both:there;
 }
 // How far each clip was moved: the distances at which it says what nobody says there. That must
 // be half or more of what it says from the first to the last of these words, or it is chance.
 // One or two words are also chance when words that nobody says stand beside them.
 function moves({unsaid,told},lists,fps){
  const asked=new Map(),found=new Map(),every=new Map(),far=new Map(),middle=l=>l.map(v=>v.by).sort((a,b)=>a-b)[l.length>>1];
  for(const x of unsaid)asked.set(x.s,(asked.get(x.s)||0)+1);
  const open=new Set(unsaid.map(x=>x.n)),alone=l=>{const own=new Set(l.map(v=>v.x.n));return l.every(({x})=>[x.n-1,x.n+1].every(n=>own.has(n)||!open.has(n)));};
  for(const [voice,list] of lists){
   const words=new Map(),votes=new Map(),lack=list.filter(w=>!told.has(w)),few=lack.length*2>=list.length?Math.min(3,Math.ceil(lack.length/2)):3;
   for(const w of lack)for(const text of w.texts)for(const p of pieces({text,at:w.at,to:w.to})){const s=plain(p.text);if(!words.has(s))words.set(s,[]);words.get(s).push(p.at);}
   // A rare word tells the most about when. In hours of talk the common ones are left out.
   let left=MOST;for(const [s,ats] of [...words].sort((a,b)=>a[1].length-b[1].length))if((left-=ats.length*(asked.get(s)||0))<0)words.delete(s);
   for(const x of unsaid)for(const at of words.get(x.s)||[]){
    const vote={x,at,by:x.at-at,worth:1/words.get(x.s).length},k=Math.floor(vote.by/fps);
    for(const n of [k,k+1]){if(!votes.has(n))votes.set(n,[]);votes.get(n).push(vote);}
   }
   const said=[...words.values()].flat().sort((a,b)=>a-b),before=t=>{let lo=0,hi=said.length;while(lo<hi){const m=(lo+hi)>>1;if(said[m]<t)lo=m+1;else hi=m;}return lo;};
   const good=[...votes].map(([n,l])=>{
    const by=middle(l),at=[...new Set(l.map(v=>v.x))].map(x=>x.at-by).sort((a,b)=>a-b);
    return {n,by,l,count:at.length,of:before(at.at(-1)+fps/2)-before(at[0]-fps/2),worth:l.reduce((n,v)=>n+v.worth,0)};
   }).filter(o=>o.count>=few&&o.count*2>=o.of&&(o.count>2||alone(o.l)));
   if(!good.length)continue;
   found.set(voice,{good,votes});for(const o of good)every.set(o.n,(every.get(o.n)||0)+o.count);
  }
  for(const [voice,{good,votes}] of found){
   const out=[];
   // Clips that were moved together were moved by the same.
   const score=o=>o.worth+every.get(o.n)-o.count;
   for(const {n,by} of good.sort((a,b)=>score(b)-score(a)||Math.abs(a.by)-Math.abs(b.by)))if(out.length<2&&!out.some(o=>Math.abs(o.by-by)<2*fps)){
    // When a word is said inside its caption is a guess, that it is said inside it is not.
    const near=[...new Set([n-1,n,n+1].flatMap(k=>votes.get(k)||[]))],fits=by=>near.filter(({x,at})=>at+by>=x.cap.at&&at+by<x.cap.at+x.cap.n).length;
    const tries=near.filter((_,i)=>!(i%Math.ceil(near.length/50))).map(v=>v.by).sort((a,b)=>Math.abs(a-by)-Math.abs(b-by));
    out.push({by,exact:Math.round(tries.reduce((a,b)=>fits(b)>fits(a)?b:a))});
   }
   far.set(voice,out.map(o=>o.exact));
  }
  return far;
 }
 function assign({caps,known,blind=[],times,fps}){
  const end=c=>c.at+c.n,near=ONE*fps,reads=caps.map(reading);
  const items=known.filter(w=>w.at<end(caps.at(-1))+MOVED*fps&&w.to>caps[0].at-MOVED*fps).map(w=>{
   const it={from:w,at:w.at,to:w.to,own:!!w.own,voice:w.voice,old:!!w.old,word:w.word,there:1/2};
   const read=(text,worth)=>Object.assign(pieces({text,at:w.at,to:w.to}).map(p=>({s:plain(p.text),at:p.at,to:p.to,it,worth})).filter(p=>p.s),{was:worth===WAS});
   // What it says now comes last, so it counts when the captions hold none of them or all of them.
   it.ways=[...w.texts.slice(0,-1).map(t=>read(t,HEARD)),...(w.was||[]).map(t=>read(t,WAS)),read(w.texts.at(-1),1)];
   return it;
  });
  const all=[...new Set(items.flatMap(it=>it.ways.flat()))].sort((a,b)=>a.at-b.at);
  const since=(list,t)=>{let lo=0,hi=list.length;while(lo<hi){const m=(lo+hi)>>1;if(list[m].at<t)lo=m+1;else hi=m;}return lo;};
  // The captions hold what was heard or what it was corrected to: the text they show the most of.
  const size=(list,held)=>{
   if(!held||!list.length)return list.reduce((n,p)=>n+p.s.length,0)*!held;
   const have=list[0].it.ways.flat().filter(p=>held.has(p)).map(p=>p.s);
   return list.reduce((n,p)=>{const i=have.indexOf(p.s);if(i<0)return n;have.splice(i,1);return n+p.s.length;},0);
  };
  // A few small words of an earlier text are soon found by chance, half of it is not.
  const much=(list,held)=>{const n=size(list,held);return list.was&&n*2<size(list)?0:n;};
  const way=(it,held)=>it.ways.reduce((a,b)=>{const x=much(a,held),y=much(b,held);return y>x||y===x&&(!y||size(b)<=size(a))?b:a;});
  const weigh=w=>w.s.length*w.worth;
  // Finds words in the captions: first in their own time and order, then a little beside it.
  function look(list,worth){
   const held=new Map(),marks=reads.map(()=>[]),not=new Set();
   for(const slack of [0,.6*fps]){
    reads.forEach((r,n)=>{
     for(let more=true;more;){
      more=false;
      const here=list.slice(since(list,r.c.at-slack-.51),since(list,end(r.c)+slack-.51)).filter(p=>!held.has(p)&&!not.has(p));
      if(!here.length)break;
      let from=0;const open=[],found=[...marks[n]];
      for(const m of [...found].sort((x,y)=>x.a-y.a)){if(m.a>from)open.push([from,m.a]);from=m.b;}
      if(from<r.n)open.push([from,r.n]);
      // Nobody says their own words in another order.
      const fits=(p,a)=>!found.some(m=>m.w.it.voice===p.it.voice&&(m.a<a?m.w.at>p.at:m.w.at<p.at));
      for(const [a,b] of open)for(const m of spell(r,a,b,here.filter(p=>!held.has(p)&&fits(p,a)),worth)){held.set(m.w,m);marks[n].push(m);more=!!slack;}
     }
    });
    // Of an earlier text the rest can still be found a little beside it.
    const part=list=>{const n=size(list,held);return list.was&&n&&n*2<size(list);};
    for(const it of new Set([...held.keys()].map(p=>p.it)))if(it.ways.length>1&&(slack||!it.ways.some(part))){
     const w=way(it,held);
     for(const p of it.ways.flat())if(!w.includes(p)){
      not.add(p);const m=held.get(p),twin=m&&w.find(x=>x.s===p.s&&!held.has(x));held.delete(p);
      // The same word of the text that counts takes its place.
      if(twin){m.w=twin;held.set(twin,m);}
      else if(m)for(const list of marks)if(list.includes(m))list.splice(list.indexOf(m),1);
     }
    }
   }
   return {held,marks};
  }
  const near01=(w,t)=>Math.min(Math.abs(t-w.at)/fps,4)*.05;
  // How much of what each recording says is really in the captions around a word. A small word
  // such as "the" is soon found by chance, a row of them is not.
  const covered=it=>{const n=since(caps,it.at+.52)-1;return n>=0&&it.at<end(caps[n])+.1*fps;};
  for(const voice of new Set(items.map(it=>it.voice))){
   const list=items.filter(it=>it.voice===voice).sort((a,b)=>a.at-b.at),{held}=look(all.filter(p=>p.it.voice===voice),(w,t)=>weigh(w)-near01(w,t));
   const got=list.map(it=>{const w=way(it,held);return size(w)&&covered(it)?+(size(w,held)*2>=size(w)):null;});
   list.forEach((it,i)=>{let sum=1,n=2;for(let k=Math.max(0,i-12);k<=i+12&&k<got.length;k++)if(got[k]!=null){sum+=got[k];n++;}it.there=sum/n;});
  }
  const {held,marks}=look(all,(w,t)=>weigh(w)*(1+w.it.there)-near01(w,t));
  // Two people who say a word at once have it in the caption once. It is a word of both.
  const spelled=new Map(),shown=it=>it.ways.flat().some(p=>held.has(p));
  for(const p of all)if(!held.has(p)&&p.it.there>=.5&&(!shown(p.it)||way(p.it,held).includes(p))){if(!spelled.has(p.s))spelled.set(p.s,[]);spelled.get(p.s).push(p);}
  for(const [p,m] of [...held]){
   const twin=spelled.get(p.s)?.find(q=>!held.has(q)&&q.it.own!==p.it.own&&Math.abs(q.at-p.at)<.6*fps);
   if(twin){held.set(twin,m);m.both=p.it.own?twin:p;}
  }
  // A word that was found by chance only tells nothing, not even when it was said.
  for(const list of marks)for(let i=list.length-1;i>=0;i--)if(!list[i].both&&list[i].w.it.there<.5)list.splice(i,1);
  // Words that belong here and are not in the captions, so something else may stand for them.
  // Not one that another person said at once: the captions show such a word for both.
  const mine=new Map();for(const p of all)if(p.it.own){if(!mine.has(p.s))mine.set(p.s,[]);mine.get(p.s).push(p.at);}
  const missing=items.filter(it=>!it.old&&it.there>=.5&&covered(it)).flatMap(it=>way(it,held).filter(p=>!held.has(p)&&(it.own||!mine.get(p.s)?.some(t=>Math.abs(t-p.at)<near)))).sort((a,b)=>a.at-b.at);
  const lacks=(from,to)=>missing.slice(since(missing,from-2*fps),since(missing,to)).filter(p=>p.to>from);

  // Every caption as a row of words with a time, each in a part inside or outside of `times`.
  const rows=reads.map((r,n)=>{
   const c=r.c,slots=[];let from=c.at;
   for(const [a,b] of times)if(a<end(c)&&b>c.at){if(a>from)slots.push({from,to:a});slots.push({from:Math.max(a,from),to:Math.min(b,end(c)),inside:[a,b]});from=b;}
   if(from<end(c))slots.push({from,to:end(c)});
   const bits=[];let k=0;
   for(const m of [...marks[n].sort((x,y)=>x.a-y.a),{a:r.n,b:r.n}]){
    for(let a=k;a<m.a;){let b=a+1;while(b<m.a&&r.kind[b]!==3)b++;bits.push({a,b});a=b;}
    if(m.w)bits.push(m);k=m.b;
   }
   if(!r.n&&r.text.trim())bits.push({a:0,b:0});
   for(let i=0;i<bits.length;i++){
    if(bits[i].w){bits[i].at=bits[i].w.at;bits[i].to=bits[i].w.to;continue;}
    // What nobody is known to have said shares the time between the words around it.
    let z=i;while(bits[z+1]&&!bits[z+1].w)z++;
    const a=Math.min(Math.max(bits[i-1]?.w.to??c.at,c.at),end(c)),b=Math.max(a,Math.min(bits[z+1]?.w.at??end(c),end(c))),size=bits[z].b-bits[i].a||1;
    for(let k=i,from=a;k<=z;k++){bits[k].at=from;from+=(b-a)*(bits[k].b-bits[k].a)/size;bits[k].to=from;}
    i=z;
   }
   for(const x of bits){
    x.text=said(r,x.a,x.b);x.s=r.s.slice(x.a,x.b);x.cap=c;
    const mid=Math.min(Math.max((x.at+x.to)/2,c.at),end(c)-.001);x.slot=slots.find(s=>mid<s.to);
   }
   return {r,slots,bits};
  });
  // Words in a row that nobody is known to have said. Words stand in the order in which they were
  // said, so what is missing there was said between the words that the same person says around it.
  const runs=[],line=rows.flatMap(row=>row.bits);let seen=0;
  const beyond=(voice,i,step)=>{for(let n=0;n<40&&line[i];n++,i+=step)if(line[i].w?.it.voice===voice)return line[i].w.at;return step*Infinity;};
  for(const {bits} of rows){for(let i=0;i<bits.length;i++){
   if(bits[i].w||!bits[i].slot.inside)continue;
   let z=i;while(bits[z+1]&&!bits[z+1].w&&bits[z+1].slot===bits[i].slot)z++;
   const list=bits.slice(i,z+1),[a,b]=bits[i].slot.inside,before=seen+i-1,after=seen+z+1;
   const lack=lacks(list[0].at-near,list.at(-1).to+near).filter(p=>p.at>beyond(p.it.voice,before,-1)&&p.at<beyond(p.it.voice,after,1));
   runs.push({list,at:list[0].at,to:list.at(-1).to,own:lack.filter(p=>p.it.own),others:lack.filter(p=>!p.it.own&&(p.at+p.to)/2>=a&&(p.at+p.to)/2<b)});i=z;
  }seen+=bits.length;}
  // A clip whose words are not known is in these captions when they hold more words than are
  // missing from the clips that are known.
  // Two voices can start on the same frame. If the first word cannot be
  // timed between them, that zero-length estimate is still on this clip.
  const overlaps=(x,a,b)=>x.at<b&&(x.to>a||x.to===x.at&&x.at===a);
  const strange=blind.filter(([a,b])=>{
   const words=rows.reduce((n,{bits})=>n+bits.filter(x=>x.slot.inside&&overlaps(x,a,b)).length,0),more=runs.filter(x=>overlaps(x,a,b)).reduce((n,x)=>n+Math.max(0,x.list.length-x.own.length),0);
   return more>=words*.1&&more>0;
  });
  const digits=s=>s.replace(/\P{N}/gu,''),like=(a,b)=>digits(a)===digits(b)&&close(a.length>b.length?a:b,a.length>b.length?b:a);
  for(const x of runs){
   const left=[...x.own],same=x.list.every(y=>{const i=left.findIndex(p=>like(y.s,p.s));return i>=0&&left.splice(i,1);})&&!x.list.some(y=>x.others.some(p=>like(y.s,p.s)));
   const hidden=blind.some(([a,b])=>overlaps(x,a,b)),guest=strange.some(([a,b])=>overlaps(x,a,b));
   // Nearly the same as a word that is made anew: it is that word. Where another clip lacks one,
   // this can be it. Else it was typed over a word that is made anew, or belongs to no clip.
   x.goes=same||!x.others.length&&(!hidden||x.list.length<=x.own.length&&(!guest||x.own.some(p=>p.it.ways.length>1)));
   // Unless it stands where a word was corrected since, the person is told what went.
   const lost=x.goes&&!same&&x.list.length>x.own.filter(p=>p.it.ways.length>1).length;
   for(const y of x.list){y.goes=x.goes;y.same=same;y.lost=lost;}
  }
  // A clip that was moved or made faster since says a word elsewhere than the captions have it. It is missing
  // there, so this is that word. That of another clip stays. That of these clips is made anew, so nothing is lost.
  const absent=new Map(),used=new Set();
  for(const it of items)if(!it.old&&it.there>=.5)for(const p of way(it,held))if(!held.has(p)){if(!absent.has(p.s))absent.set(p.s,[]);absent.get(p.s).push(p);}
  const lacking=(s,at,own)=>(absent.get(s)||[]).filter(p=>p.it.own===own&&!used.has(p)&&Math.abs(p.at-at)<MOVED*fps).reduce((a,b)=>!a||Math.abs(b.at-at)<Math.abs(a.at-at)?b:a,null);
  for(const y of runs.flatMap(x=>x.list))if(y.goes&&!y.same&&y.s){
   const p=lacking(y.s,y.at,false)||lacking(y.s,y.at,true);
   if(p){used.add(p);y.lost=false;y.goes=p.it.own;}
  }
  // A word that is made anew and had its own place in the captions is not one of those that stay.
  const beside=new Set([...held.keys()].filter(p=>p.it.own&&!held.get(p).both&&p.it.word).map(p=>p.it.word.id));
  const stay=[],out=[],parts=rows.map(({r,slots,bits})=>{
   if(!slots.some(s=>s.inside))return [[r.c.at,end(r.c),r.text]];
   for(const x of bits)if(x.w)x.goes=x.w.it.own&&!x.both;
   for(const x of bits)if(x.slot.inside&&!x.goes){
    const at=Math.min(Math.max(x.both?x.both.at:x.at,x.slot.from),x.slot.to-.01),item={id:'c'+stay.length,job:'caption',clip:null,at,to:Math.max(at+.01,Math.min(x.to,x.slot.to)),flag:0,close:false,beside,other:!!x.w&&!x.both};
    const word=x.both?x.both.it.word:x.w&&!x.w.it.own?x.w.it.word:null,text=x.text.replace(/\s+/g,' ');
    // It stays as it is written. A word of both is made anew, so it says what the other clip says now.
    stay.push({...item,text:x.both&&word?word.text:text,fixed:!!word?.fixed,forms:[...new Set([plain(text),...word?.forms||[]])]});
   }
   // When none of it is known, nobody can tell where to cut it.
   const blank=!bits.some(x=>x.w)&&bits.every(x=>!x.slot.inside||x.goes);
   if(!blank||slots.every(s=>s.inside))out.push(...bits.filter(x=>x.lost&&x.text).map(x=>x.text));
   return slots.filter(s=>!s.inside).map(s=>{
    if(blank)return [s.from,s.to,r.text.trim()];
    // Words that follow each other keep the line breaks between them.
    const rows=[];for(const x of bits)if(x.slot===s&&!x.goes){const last=rows.at(-1);if(last?.b===x.a)last.b=x.b;else rows.push({a:x.a,b:x.b});}
    return [s.from,s.to,rows.map(x=>r.text.slice(x.a?r.start[x.a]:0,x.b===r.n?r.text.length:r.start[x.b]).trim()).join(' ')];
   }).filter(p=>p[2]);
  });
  return {parts,stay,out,unsaid:line.flatMap((x,n)=>!x.w&&x.s&&!x.same?[{s:x.s,at:x.at,cap:x.cap,n}]:[]),told:new Set([...held.keys()].filter(p=>p.it.there>=.5).map(p=>p.it.from))};
 }
 return {plain,letters,pieces,spoken,once,search,claim};
})();
