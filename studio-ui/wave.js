// The thinking wave: one row of bars that says how deep the assistant thinks. As a slider with a playhead in the model
// menu, and as five small bars in the model button, which move while an answer is written. All movement comes from the one
// motor in this file: springs that start from what is on the screen, can be interrupted at any moment and stop by
// themselves. At rest nothing is drawn.
//   studioWave.slider(host)   set({count,at,mode,rise}) · wake() · land(k) · hold(x,time) · free(k) · rest()
//                             over(yes) the mouse is on it · ring(yes) used by keyboard
//                             near(x) the step at x · spot(k) where step k is       x in CSS pixels from the left of host
//                             mode: 'live' a slider · 'still' only one step · 'flat' nothing to choose now
//   studioWave.sign(host)     set(depth) from 0 to 1, null for flat · think(yes)
//   studioWave.less()         less motion, in Settings or in Windows
(function(){
'use strict';
// Stiffness and damping: of a bar, of the playhead, of the size of the whole wave. One small step of time, in seconds.
const BAR=[420,34],HEAD=[760,52],SWELL=[1600,80],SUB=1/240,root=document.documentElement;
// Chosen by eye, in CSS pixels where it is a length (notes.md).
const LOOK={high:56,pitch:6,bar:3,pad:22,low:[4,7],tall:[8,44],rise:1.35,most:3,wide:11,calm:.72,flat:3,dim:.2,mark:.55,
 head:3,grip:[12,22],held:[10,26],over:[14,24],spread:.05,fast:900,lean:.3,least:3,trail:6,reach:5,curl:7,ring:5,beat:.012,pulse:190};
const calm=matchMedia('(prefers-reduced-motion:reduce)'),system=matchMedia('(forced-colors:active)');
const less=()=>calm.matches||root.dataset.motion==='less',strong=()=>root.dataset.contrast==='more';
const clamp=(v,a,b)=>Math.max(a,Math.min(b,v)),mix=(a,b,t)=>a+(b-a)*t;

// ---- The motor
const moving=new Set(),all=new Set();let frame=0,last=0;
function tick(now){
 frame=0;const dt=last?clamp((now-last)/1000,.001,.05):1/60;last=now;
 for(const w of moving){if(!w.step(dt))moving.delete(w);w.draw();}
 if(moving.size)frame=requestAnimationFrame(tick);else last=0;
}
function run(w){moving.add(w);if(!frame){last=0;frame=requestAnimationFrame(tick);}}
const spring=()=>({x:0,v:0});
// Pulls a spring toward its goal. Says whether it still moves; close enough, it lies exactly on the goal.
function pull(s,to,[k,c],dt,near){
 s.v+=(k*(to-s.x)-c*s.v)*dt;s.x+=s.v*dt;
 if(Math.abs(s.x-to)>near||Math.abs(s.v)>near*40)return true;
 s.x=to;s.v=0;return false;
}
// Theme, contrast, zoom or less motion can change while a wave is on the screen. Only then it is drawn again.
const fresh=()=>all.forEach(w=>w.fresh());
new MutationObserver(fresh).observe(root,{attributes:true,attributeFilter:['data-theme','data-accent','data-motion','data-contrast']});
for(const q of [calm,system])q.addEventListener('change',fresh);
addEventListener('resize',fresh);

// A canvas whose dots are exactly the dots of the screen.
function sheet(host,high,wide){
 const c=document.createElement('canvas'),g=c.getContext('2d');c.setAttribute('aria-hidden','true');host.append(c);
 const s={c,g,d:1,key:'',fit(){
  const w=wide||host.clientWidth,d=devicePixelRatio||1;if(!w||!c.getClientRects().length)return false;
  const look=getComputedStyle(c),key=[w,d,look.color,look.outlineColor,system.matches,strong(),less()].join();if(key===s.key)return false;
  if(c.width!==Math.round(w*d)||s.d!==d){c.width=Math.round(w*d);c.height=Math.round(high*d);c.style.width=c.width/d+'px';c.style.height=c.height/d+'px';}
  s.key=key;s.d=d;s.color=look.color;s.lit=system.matches?look.outlineColor:look.color;s.ring=look.outlineColor;return true;
 }};
 return s;
}
// A bar is a line with round ends, so it can lean.
function stroke(g,x,top,bottom,wide,lean){
 const a=Math.min(top+wide/2,(top+bottom)/2),b=Math.max(bottom-wide/2,a+.01),h=(b-a)/2;
 g.lineWidth=wide;g.beginPath();g.moveTo(x+lean*h,a);g.lineTo(x-lean*h,b);g.stroke();
}

function slider(host){
 const S=sheet(host,LOOK.high),L=LOOK;let count=2,at=0,mode='flat',d=1,n=0,pitch=6,wide=3,x0=0,swings=[1],grips={},bars=[];
 // held: where the finger is. gap: how far the playhead still is from it. waking: seconds since the panel opened.
 let goal=0,held=null,gap=0,speed=0,since=0,idle=0,waking=null,rings=[],landed=true,over=false,ringed=false;
 const head=spring(),tall=spring(),lift=spring(),temper=spring(),gw=spring(),gh=spring();
 const end=()=>x0+(n-1)*pitch,place=k=>count>1?x0+k/(count-1)*(n-1)*pitch:end();
 const depth=()=>less()||count<2?1:at/(count-1);
 // The height of a bar. Between two steps the wave swings a whole number of times, less often from step to step: quick low
 // ripples on the left, one slow wide swell on the right. So every step stands on a crest, and the picture stays put.
 function shape(i,c){
  if(mode==='flat')return L.flat;
  const s=swings,m=s.length,u=i/(n-1),k=Math.min(m-1,Math.floor(u*m)),t=u*m-k;
  const slope=j=>j<=0?s[0]:j>=m?s[m-1]*.7:(s[j-1]+s[j])/2,a=slope(k),b=slope(k+1);
  const turns=t*a+t*t*(3*s[k]-2*a-b)+t*t*t*(a+b-2*s[k]),e=Math.pow(u,L.rise),low=mix(...L.low,e);
  return low+(mix(...L.tall,e)-low)*(.5+.5*Math.cos(turns*2*Math.PI))*mix(L.calm,1,c);
 }
 const level=v=>Math.round(v*d);
 // Bars, places and sizes in dots of the screen. True when anything is different: also a color that changed while nobody looked.
 function build(){
  if(!S.fit()&&!S.odd)return false;
  S.odd=false;d=S.d;pitch=Math.max(3,Math.round(L.pitch*d));wide=Math.max(1,Math.round(L.bar*d));
  const parts=Math.max(1,count-1),per=Math.max(2,Math.floor((S.c.width-2*L.pad*d)/pitch/parts)),was=[n,x0,wide].join();
  n=per*parts+1;x0=Math.round((S.c.width-(n-1)*pitch)/2)+(wide%2)/2;
  // Fewer than 2.6 bars for one swing would only look rough.
  const most=Math.min(L.most*Math.sqrt(4/parts),per/2.6);
  swings=Array.from({length:parts},(_,j)=>Math.max(1,Math.round(mix(most,Math.max(1,per/L.wide),parts>1?j/(parts-1):.6))));
  // The grip has the same middle as the bars, to the dot.
  const even=v=>{const x=Math.round(v*d);return (x-wide)%2?x+1:x};
  grips={rest:[even(L.grip[0]),even(L.grip[1])],held:[even(L.held[0]),even(L.held[1])],over:[even(L.over[0]),even(L.over[1])]};
  if(was!==[n,x0,wide].join())bars=Array.from({length:n},()=>({x:0,v:0,lean:spring(),late:0,up:true}));
  return true;
 }
 // Everything where it belongs, at once.
 function rest(){
  goal=place(at);head.x=goal;tall.x=1;temper.x=depth();lift.x=gap=speed=0;[gw.x,gh.x]=grips.rest;
  for(const s of [head,tall,lift,temper,gw,gh])s.v=0;
  held=waking=null;rings=[];landed=true;
  bars.forEach((b,i)=>{b.x=level(shape(i,temper.x));b.v=b.lean.x=b.lean.v=0;b.up=true;});
  moving.delete(w);
 }
 function draw(){
  const g=S.g,H=S.c.height,mid=Math.round(H/2),live=mode==='live',per=(n-1)/Math.max(1,count-1);w.drawn++;
  g.clearRect(0,0,S.c.width,H);g.lineCap='round';
  const dim=strong()?.5:L.dim,mark=strong()?.85:L.mark;
  bars.forEach((b,i)=>{
   // A step is one brighter bar alone in a gap, just wide enough for the playhead: an empty seat, found without looking for it.
   if(live&&(i%per===1||i%per===per-1))return;
   const x=x0+i*pitch,on=mode==='flat'?0:live?clamp((head.x-x)/pitch+.5,0,1):1,step=live&&i%per===0;
   let light=system.matches?1:mix(step?mark:dim,1,on);
   // The playhead has room of its own: the bars right beside it step back.
   if(live)light*=mix(1,clamp((Math.abs(head.x-x)/pitch-1)/.6,0,1),clamp(tall.x,0,1));
   if(light<.004)return;
   const h=Math.max(wide,b.x);
   g.strokeStyle=on>.5?S.lit:S.color;g.globalAlpha=light;stroke(g,x,mid-h/2,mid+h/2,wide,b.lean.x);
  });
  g.globalAlpha=1;if(!live)return;
  let line=Math.round(L.head*d);if((line-wide)%2)line++;
  const box=(a,b)=>{if(b<=0)return;g.beginPath();g.roundRect(head.x-a/2,H/2-b/2,a,b,a/2);g.fill();},k=clamp(tall.x*1.3,0,1);
  g.fillStyle=S.lit;box(line,Math.max(0,H*tall.x));
  // By keyboard the grip has the ring, not the whole row: the wave has no box.
  if(ringed&&!system.matches){
   const o=2*Math.round(2*d),r=o+2*Math.round(2*d);
   g.globalCompositeOperation='destination-out';box((gw.x+r)*k,(gh.x+r)*k);g.globalCompositeOperation='source-over';
   g.fillStyle=S.ring;box((gw.x+r)*k,(gh.x+r)*k);g.globalCompositeOperation='destination-out';box((gw.x+o)*k,(gh.x+o)*k);g.globalCompositeOperation='source-over';g.fillStyle=S.lit;
  }
  box(gw.x*Math.sqrt(k),gh.x*k);
 }
 function small(dt){
  let busy=false;
  if(held!==null){
   // Under the finger. What was missing at the first move is gone after a few pictures.
   gap*=Math.exp(-dt/.022);if(Math.abs(gap)<.05)gap=0;head.x=held+gap;
   idle+=dt;if(idle>.03)speed*=Math.exp(-dt/.05);if(Math.abs(speed)<2)speed=0;
   busy=gap!==0||speed!==0;
  }else{
   busy=pull(head,goal,HEAD,dt,.03);
   // At most 4 percent beyond the mark, and never out of the picture.
   const far=.04*(n-1)*pitch,a=Math.min(goal+far,S.c.width-8*d),b=Math.max(goal-far,8*d);
   if(landed||Math.abs(head.x-goal)<far){if(head.x>a){head.x=a;head.v=Math.min(0,head.v);}if(head.x<b){head.x=b;head.v=Math.max(0,head.v);}}
   speed=head.v;
   if(!landed&&Math.abs(head.x-goal)<5*d){landed=true;rings.push({t:0,n:0});gh.v+=90*d;}
  }
  const fast=clamp(Math.abs(speed)/(L.fast*d),0,1),way=Math.sign(speed),up=held===null?fast*.6:.55+.45*fast,g=held!==null?grips.held:over?grips.over:grips.rest;
  // The wave grows with the depth under the finger.
  const deep=held===null?depth():(head.x-x0)/((n-1)*pitch);
  for(const [s,to,k,near] of [[lift,up,BAR,.002],[tall,1,HEAD,.002],[temper,deep,SWELL,.002],[gw,g[0],HEAD,.03],[gh,g[1],HEAD,.03]])if(pull(s,to,k,dt,near))busy=true;
  // The mark answers: one short pulse that runs out from it to both sides.
  for(const r of rings){r.t+=dt;while(r.n<L.ring&&r.n*L.beat<=r.t){r.n++;for(const s of [-1,1]){const b=bars[Math.round((goal-x0)/pitch)+s*(r.n+1)];if(b)b.v+=L.pulse*d*(1-(r.n-1)/L.ring);}}}
  rings=rings.filter(r=>r.n<L.ring);if(rings.length)busy=true;
  // Once everything else is still, all bars go to whole dots of the screen together.
  const lay=!busy;let asleep=false;if(waking!==null)waking+=dt;
  for(let i=0;i<n;i++){
   const b=bars[i];if(!b.up){if(waking<b.late){asleep=true;continue;}b.up=true;}
   let to=shape(i,temper.x),lean=0;const away=x0+i*pitch-head.x,q=Math.abs(away)/pitch;
   if(lift.x>.001){
    const near=q<6?Math.cos(q/6*Math.PI/2)**2:0,back=-away/pitch*way;
    to+=(to*.35+L.least)*near*lift.x;
    // A small wave runs after the hand, and the bars lean back from where it goes.
    if(back>0)to+=L.trail*fast*Math.exp(-back/L.reach)*Math.sin(back/L.curl*2*Math.PI);
    lean=-way*fast*L.lean*(back>0?Math.exp(-back/L.reach):near);
   }
   to=clamp(to,L.bar,L.high-4);
   if(pull(b,lay?level(to):to*d,BAR,dt,.04))busy=true;
   if(b.x<wide){b.x=wide;b.v=Math.max(0,b.v);}
   if(pull(b.lean,lean,BAR,dt,.002))busy=true;
  }
  if(asleep)busy=true;else waking=null;
  return busy;
 }
 const w={drawn:0,canvas:S.c,draw,
  step(dt){let busy=false;for(let left=dt;left>1e-6;left-=SUB)busy=small(Math.min(SUB,left));return busy;},
  fresh(){if(!S.fit())return;S.odd=true;build();rest();draw();},
  // What there is to choose. A row that is the same goes on moving where it is.
  set(next){
   const was=mode+count,flat=mode==='flat';({count=count,at=at,mode=mode}=next);
   if(was!==mode+count)S.odd=true;
   if(build()||was!==mode+count){rest();if(next.rise&&flat&&mode!=='flat')w.wake();else draw();}
   else if(held===null&&goal!==place(at))w.land(at);
  },
  // The panel opens: the bars rise out of the middle line, from the playhead to both ends.
  wake(){
   if(less()||mode==='flat')return;
   rest();const far=Math.max(goal-x0,end()-goal,1);
   bars.forEach((b,i)=>{b.x=wide;b.up=false;b.late=Math.abs(x0+i*pitch-goal)/far*L.spread;});
   waking=0;tall.x=0;draw();run(w);
  },
  land(k){at=k;goal=place(k);held=null;landed=false;if(less()){rest();draw();}else run(w);},
  hold(x,time=performance.now()){
   const to=clamp(x*d,x0,end());
   if(held===null){gap=head.x-to;speed=0;}
   else{const dt=(time-since)/1000;if(dt>0)speed=mix(speed,(to-held)/Math.max(dt,.004),clamp(dt/.03,.15,1));}
   held=to;since=time;idle=0;
   if(less()){gap=speed=0;head.x=to;draw();}else run(w);
  },
  // The speed of the hand goes on. Away from the mark only a little of it, because the mark is where it ends.
  free(k){const v=speed;if(held!==null)head.v=(place(k)-head.x)*v>=0?v:clamp(v*.25,-600*d,600*d);w.land(k);},
  over(yes){if(over===yes)return;over=yes;if(mode==='live'&&!less())run(w);},
  ring(yes){if(ringed===yes)return;ringed=yes;if(n&&!moving.has(w))draw();},
  rest(){if(!n)return;over=false;rest();draw();},
  near:x=>Math.round(clamp((x*d-x0)/((n-1)*pitch),0,1)*(count-1)),spot:k=>place(k)/d,
  now:()=>({head:head.x/d,goal:goal/d,bars:bars.map(b=>b.x/d),lean:bars.map(b=>b.lean.x),moving:moving.has(w),held:held!==null,first:x0/d,pitch:pitch/d,wide:wide/d,mode,count,at})
 };
 all.add(w);return w;
}

// Five bars in a button: the same wave, very small.
function sign(host){
 const HIGH=16,WIDE=18,S=sheet(host,HIGH,WIDE),bars=Array.from({length:5},spring),light=spring();let deep=.5,on=false,seen=true,turn=0;
 // At rest: quick and low, or one wide swell.
 const still=i=>deep===null?3:mix(i%2?6:4,[5,9,13,9,5][i],deep),level=v=>2*Math.round(v*S.d/2);
 const beat=()=>mix(.8,2.6,deep??.5);
 function step(dt){
  const c=deep??.5,quiet=less();let busy=on;turn+=dt/beat()*(quiet?.6:1);
  if(pull(light,on?1:0,BAR,dt/2,.004))busy=true;
  for(let left=dt;left>1e-6;left-=SUB)bars.forEach((b,i)=>{
   // Light thinks quick and small, deep thinks slow and wide.
   const to=on&&!quiet?(mix(3,3.5,c)+mix(5,10,c)*(.5-.5*Math.cos(turn*2*Math.PI-i*mix(2.3,1.05,c))))*S.d:level(still(i));
   if(quiet){b.x=to;b.v=0;}else if(pull(b,to,BAR,Math.min(SUB,left),.04))busy=true;
  });
  return busy;
 }
 function draw(){
  const g=S.g,H=S.c.height,d=S.d,wide=Math.max(1,Math.round(2*d)),pitch=Math.round(4*d),x0=Math.round((S.c.width-4*pitch-wide)/2)+wide/2;w.drawn++;
  g.clearRect(0,0,S.c.width,H);g.lineCap='round';g.strokeStyle=S.color;
  bars.forEach((b,i)=>{
   // With less motion only the light goes from bar to bar.
   const glow=on&&less()?.35+.65*(.5-.5*Math.cos(turn*2*Math.PI-i*1.05)):1,h=Math.max(wide,b.x);
   g.globalAlpha=(system.matches?1:mix(strong()?.9:.62,1,light.x))*glow;stroke(g,x0+i*pitch,H/2-h/2,H/2+h/2,wide,0);
  });
  g.globalAlpha=1;
 }
 const rest=()=>{light.x=on?1:0;light.v=0;bars.forEach((b,i)=>{b.x=level(still(i));b.v=0;});};
 const w={drawn:0,canvas:S.c,step,draw,
  fresh(){if(!S.fit())return;rest();draw();if(on&&seen)run(w);},
  set(next){if(next===deep)return;const first=!S.key;deep=next;if(S.fit()||first||less()){rest();draw();}else if(seen)run(w);},
  think(yes){if(on===yes)return;on=yes;if(yes)turn=0;if(seen)run(w);},
  now:()=>({bars:bars.map(b=>b.x/S.d),on,seen,moving:moving.has(w),deep})
 };
 // A button nobody sees does not move.
 new IntersectionObserver(list=>{seen=list.at(-1).isIntersecting;if(!seen){moving.delete(w);rest();}else{S.key='';w.fresh();}}).observe(S.c);
 all.add(w);return w;
}
window.studioWave={slider,sign,less};
})();
