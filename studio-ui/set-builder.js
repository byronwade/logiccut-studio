'use strict';
// Composition directions create a bounded local draft. Nothing is rendered
// or placed on an output until an operator chooses a destination.
const setBuilder=(()=>{
 const C={
  orbit:{title:'Night studio',sky:'#18212b',skin:'#1b3946',floor:'#203240',metal:'#9dafa8',accent:'#ffb662',light:'studio'},
  mesa:{title:'Sunrise',sky:'#76678b',skin:'#c16b56',floor:'#cb8565',metal:'#eaa276',accent:'#ffdc84',light:'daybreak'},
  gallery:{title:'Gallery',sky:'#364247',skin:'#385657',floor:'#40615e',metal:'#e3dfcb',accent:'#e58b4e',light:'studio'}
 };
 const words={one:1,two:2,three:3,four:4,five:5,six:6};
 const style=text=>/sun|desert|sand|canyon|mountain|landscape|mesa|dune|outdoor|dusk/i.test(text)?'mesa':/gallery|museum|art |marble|exhibit|sculpture/i.test(text)?'gallery':'orbit';
 const buildId=()=>crypto.randomUUID();
 const common=['sequence','reach','track','face','objects','actors','keys'];
 const copy=structuredClone;
 function describe(text){
  const q=text.trim().toLowerCase();
  const n=q.match(/\b([1-6]|one|two|three|four|five|six)\s+(?:animated |3d |2d |little |waving |dancing )*(?:robot|character|presenter|performer|host|avatar|actor|figure)s?\b/i)?.[1];
  const count=/\b(?:no|without|remove all) (?:the )?(?:robots|characters|actors|hosts|performers)\b/.test(q)?0:
   n?words[n]||Number(n):/duo|pair|both|two[- ]person|interview/.test(q)?2:/robot|character|presenter|performer|host|avatar|actor|figure/i.test(q)?1:0;
  return {count,key:style(text),q};
 }
 function create(text,source){
  const {count,key,q}=describe(text),c=C[key];
  const seconds=Math.min(15,Math.max(1,Number(q.match(/\b(\d{1,2})\s*(?:s\b|second|sec\b)/)?.[1]||4)));
  const fps=source.fps||24;
  const width=source.width||960;
  const v={subject:'objects',motion:'still',color:'#359898',accent:c.accent,backdrop:c.sky,transparent:false,name:c.title,
   light:/\b(noir|black and white|monochrome)\b/.test(q)?'noir':/\b(moon|moonlight)\b/.test(q)?'moon':/\b(warm|golden|sunrise|sunset)\b/.test(q)?'daybreak':c.light,
   lens:54,yaw:0,camera:/push|dolly|zoom in|move in/.test(q)?'push':/arc|orbit|circle the/.test(q)?'arc':/tilt/.test(q)?'tilt':'locked',
   width,fps,seconds,quality:'preview',...Object.fromEntries(common.map(k=>[k,[]]))};
  function put(name,shape,position,size,color,rotation=[0,0,0],meta={}){
   const record={id:buildId(),name,shape,position,size,color,rotation,metal:.08,roughness:.42,bevel:.045,spin:[0,0,0],...meta};
   v.objects.push(record);return record.id;
  }
  put('Stage','box',[0,.36,-.09],[8,7,.18],c.floor);
  if(key==='mesa'){
   put('Sky','box',[0,4,1.96],[8,.1,5.3],c.sky);
   put('Sun','tube',[1.06,3.68,2.26],[1.79,1.79,.14],c.accent,[90,0,0],{bevel:.02,roughness:.7});
   const peaks=[[-3.5,1,2.85],[-2.4,.8,2.7],[-.85,.11,3.1],[.8,-.32,3],[2.6,.38,3.2],[3.7,.9,2.8]];
   for(let i=0;i<peaks.length;i++){
    const [x,z,w]=peaks[i];
    put('Ridge '+(i+1),'gem',[x,2.8+.09*(i%3),z-.76],[w,1.24,3.68],i%2?'#b77b72':'#996465',[7,i%2?-18:10,i*11]);
   }
   for(const sign of [-1,1]){
    put('Mesa','tube',[sign*2.85,1.2,.21],[1.46,1.5,1.5],c.skin,[0,0,10]);
    put('Sandstone','gem',[sign*2.24,.39,.15],[1.29,1.67,.92],c.metal,[22,8,24]);
    put('Stone','gem',[sign*1.85,-.2,.07],[.42,.36,.58],c.skin,[4,7,25]);
   }
  }else{
   put('Backdrop','box',[0,2.82,1.8],[8,.22,5.7],c.sky);
   for(const sign of [-1,1]){
    const tower=put(sign<0?'Left wing':'Right wing','box',[sign*2.68,1.32,1.42],[1.42,.49,3.66],c.skin,[0,0,sign*19]);
    for(let j=0;j<5;j++)put('Fin '+(j+1),'box',[(j-2)*.26,-.29,0],[.066,.086,3.55],j===1?c.accent:c.metal,[0,0,0],{parent:tower,bevel:.01,metal:.54});
    put('Floor trim','box',[sign*1.85,.34,.007],[.027,5.34,.014],c.accent,[0,0,sign*13],{bevel:0,metal:.49});
   }
   if(key==='gallery'){
    for(const sign of [-1,1]){
     const pedestal=put('Plinth','box',[sign*1.95,.4,.46],[.72,.8,.92],c.metal);
     put('Exhibit',sign<0?'gem':'sphere',[0,0,.95],[.75,.76,.83],c.accent,[26,13,40],{parent:pedestal,metal:.5,spin:[0,0,.5]});
    }
   }else{
    put('Inset','tube',[0,2.18,1.45],[3.51,3.51,.18],c.skin,[90,0,0],{bevel:.05});
    put('Light ring','ring',[0,2,1.45],[3.15,3.15,.55],c.accent,[90,0,0],{metal:.47});
    put('Inner trim','ring',[0,1.94,1.45],[2.8,2.8,.34],c.metal,[90,0,0],{metal:.65});
   }
  }
  if(count!==1||/podium|jewel|gem|crystal|sculpture|display|trophy/.test(q)){
   const p=put('Podium','tube',[0,.06,.24],[.74,.74,.48],c.metal);
   put('Podium top','tube',[0,0,.245],[.84,.84,.065],c.accent,[0,0,0],{parent:p,metal:.67,bevel:.014});
   const shape=/cube|box/.test(q)?'box':/ball|sphere|globe/.test(q)?'sphere':/cone/.test(q)?'cone':'gem';
   const tone=/blue (gem|crystal|sphere|box|cube)/.test(q)?'#5494ee':/red (gem|crystal|sphere|box|cube)/.test(q)?'#d94c3b':c.accent;
   put('Centerpiece',shape,[0,0,1.05],[.67,.67,.84],tone,[15,10,13],{parent:p,metal:.5,spin:[0,0,/still|stationary/.test(q)?0:1]});
   if(/halo|ring/.test(q))put('Halo','ring',[0,0,1.05],[1.42,1.42,.7],c.metal,[90,0,0],{parent:p,metal:.64});
  }
  const title=text.match(/(?:title|say|reads?|sign|label|named)\s+[“"']([^“”"']{1,48})[”"']/i)?.[1];
  if(title)put('Title','text',[0,1.45,2.69],[3.44,.32,.22],'#fff9eb',[0,0,0],{text:title});
  const palette=['#309f9d','#c95d3b','#718bd3','#bf6890','#bf9c62','#876cb5'];
  for(let i=0;i<count;i++){
   const scale=count>4?.5:count>=3?.61:.82;
   const x=count===1?(/podium|sculpture/.test(q)?-1.09:0):count===2?(i?1.15:-1.15):(i-(count-1)/2)*4/(count-1);
   const a=setEditor.performer(v,i,{id:buildId(),subject:/\b2d\b/.test(q)?'rig2d':'rig3d',name:['Kite','Pip','Ada','Cove','Juno','Bo'][i],
    color:palette[i],accent:'#ffa84e',position:[x,.12*(i%2),.005],rotation:[0,0,count===2?(i?-8:8):0],scale});
   const action=actionFor(q,i,count);
   const moving=['walk','run'].includes(action);
   a.motion='still';
   const from=moving?[i===0?-2.5:2.5,0,0]:[0,0,0];
   const first={id:buildId(),start:1,end:fps*seconds,action,from,to:[0,0,0],cycles:moving?3:action==='wave'?2:1,strength:1,blend:0,ease:moving?'linear':'smooth'};
   if(moving&&/wav/.test(q))first.gesture={action:'wave',offset:0,length:first.end,cycles:2,side:'L',blend:3,strength:1,ease:'smooth'};
   a.sequence=[first];v.actors.push(a);
  }
  return v;
 }
 function actionFor(q,i,count){
  const cues=[['walk',/walk|steps? in/],['run',/\brun/],['wave',/wav/],['bow',/\bbow/],['jump',/jump/],['clap',/clap/],['point',/point/],['spin',/turn around/],['dance',/danc/],['look',/look/],['nod',/\bnod/]];
  const actions=cues.map(([a,r])=>[a,q.search(r)]).filter(([,pos])=>pos>=0).sort((a,b)=>a[1]-b[1]).map(([a])=>a);
  if(i&&actions[1]&&/while wav/.test(q)&&['walk','run'].includes(actions[0]))actions.splice(1,1);
  return actions[i]||(actions.length===1?actions[0]:i?'bow':count===1?'idle':'wave');
 }
 const validate=async v=>{
  if(!v||!Array.isArray(v.objects)||v.objects.some(o=>o.shape==='mesh'||o.asset))throw Error('Generated sets may only use Studio shapes. Attach local models separately.');
  if(!v.objects.length&&!v.actors?.length)throw Error('The proposal needs a character or an object.');
  for(const [i,a] of (v.actors||[]).entries())motionScore.validate(setEditor.extract(v,i));
  if(native)await native('studio_shot',{action:'validate',args:{recipe:v}});
  return v;
 };
 async function generate(text,v,online=false){
  if(!text.trim())throw Error('Describe a set and who should be in it.');
  if(!online)return validate(create(text,v));
  const result=await askAssistant({prompt:text.trim(),context:{protocol:'studio-actions/v1',workspace:'set-builder',format:{seconds:v.seconds,width:v.width,fps:v.fps}},...modelDesk.fields()});
  const item=result.actions?.[0];
  if(!item||result.actions.length!==1||item.tool!=='shot'||item.op!=='draft')throw Error(result.reply||'Try describing the scene in fewer words.');
  const {tool,op,...spec}=item;
  const draft={...Object.fromEntries(common.map(k=>[k,[]])),subject:'objects',name:'New set',width:v.width,fps:v.fps,seconds:v.seconds,
   color:'#429e99',accent:'#ffa060',backdrop:'#242b35',motion:'still',transparent:false,camera:'locked',lens:54,light:'studio',quality:'preview',...spec};
  return validate(draft);
 }
 function open(h){
  h.pause();
  if(!h.active())throw Error('Return to the animation sketch first.');
  const wrap=h.pane.querySelector('.set-build')||node('section','set-build');wrap.replaceChildren();
  const heading=node('div','set-head');
  const area=node('textarea','set-request');area.rows=3;area.maxLength=1800;area.setAttribute('aria-label','Describe the set');
  area.placeholder='Two characters on a night stage. One waves, one bows. Push the camera in.';
  const status=node('div','set-feedback');status.setAttribute('role','status');
  const cancel=roomTools.action('','Close scene builder','M6 6l12 12M6 18 18 6',close);
  const tips=node('div','set-picks');
  const templates=[['Night studio','Two robots on a night studio set with a spinning gem. One waves and the other bows.'],['Sunrise','One character walking in and waving in the desert at sunrise.'],['Gallery','A modern art gallery with a revolving sculpture and a slow camera push.']];
  for(const [name,text] of templates)tips.append(roomTools.action(name,'Use '+name+' direction',null,()=>{area.value=text;area.focus();}));
  const foot=node('div','set-picks');
  let job=null;
  function close(){
   if(job){job.abort=true;if(job.ai)api('cancel_ai').catch(()=>{});}
   wrap.remove();
  }
  async function submit(ai){
   if(job)return;
   const start=JSON.stringify(h.read());
   const request=job={abort:false,ai};area.disabled=plan.disabled=local.disabled=true;tips.inert=true;
   status.textContent=ai?'Planning with the connected assistant…':'Building a draft…';
   try{
    const next=await generate(area.value||area.placeholder,h.read(),ai);
    if(!h.active()||!wrap.isConnected||request.abort)return;
    if(start!==JSON.stringify(h.read()))throw Error('The shot changed. Review your edits and try again.');
    job=null;close();h.install(next);
   }catch(e){if(!request.abort)status.textContent=e.message||String(e);}
   finally{job=null;area.disabled=plan.disabled=local.disabled=false;tips.inert=false;}
  }
  const plan=roomTools.action('Plan with AI','Plan the full set with the connected assistant','ai',()=>submit(true));
  const local=roomTools.action('Build locally','Build scene from local shapes','M12 18V6m-5 5 5-5 5 5',()=>submit(false),'primary');
  heading.append(node('strong','','Build a scene'),cancel);
  foot.append(plan,local);
  wrap.append(heading,area,tips,node('p','set-hint','Build locally starts with one of three sets. AI can plan a custom layout. Undo restores the previous draft.'),status,foot);
  h.stage.append(wrap);area.focus();
  wrap.onkeydown=e=>{
   if(e.key==='Escape'){e.preventDefault();e.stopPropagation();close();}
   if((e.ctrlKey||e.metaKey)&&e.key==='Enter'){e.preventDefault();submit(false);}
  };
 }
 async function prompt(text){
  if(!native||!/^(?:build|generate|create|design|draft|make|stage)\b/i.test(text)||!/\b(?:3d (?:scene|stage|set|world)|blender scene|night studio|sunrise set|studio set|gallery set|desert set)\b/i.test(text))return;
  const active=shotDesk.stage();
  const from=active?.snapshot()||{width:960,fps:24,seconds:4};
  const next=await generate(text,from,false);
  if(active){
   if(active!==shotDesk.stage()||!active.active()||JSON.stringify(active.snapshot())!==JSON.stringify(from))throw Error('The draft changed. Try the same direction again.');
   active.install(next);
  }else await shotDesk.open(undefined,null,{draft:next});
  return {reply:next.name+' is open in Edit with '+next.objects.length+' objects and '+next.actors.length+' characters. Select a performer to direct it or move an object on the set.',meta:{},cards:[],engine:'Studio local tools'};
 }
 return {open,create,generate,prompt};
})();
