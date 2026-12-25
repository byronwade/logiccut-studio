'use strict';
// Explicit local WebRTC pairing. The host owns every capability. Wire messages
// carry small numbered shapes, never raw project objects, media paths, access
// tokens, device IDs, scene settings or arbitrary tool names.
const crewDesk=(()=>{
 const MAX_PEERS=6,MAX_TEXT=46000,wire='LC1.',peers=new Set(),roles=[['review','Comment'],['layout','Arrange layers'],['switch','Switch scenes'],['direct','Arrange and switch']];
 const sendText='M12 20V4m-6 6 6-6 6 6',group='M3 20v-1a5 5 0 0 1 5-5h2a5 5 0 0 1 5 5v1M6 7a3.5 3.5 0 1 0 7 0 3.5 3.5 0 1 0-7 0M16 4q5 3 0 6m2 4q4 1 4 6';
 const online=p=>p?.channel?.readyState==='open'&&peers.has(p);
 const hostPeers=()=>[...peers].filter(p=>p.host&&online(p));
 const layout=p=>['direct','layout'].includes(p.role);
 const switcher=p=>['direct','switch'].includes(p.role);
 const bool=v=>v===true;
 const trim=(v,n=80)=>typeof v==='string'?v.replace(/[\u0000-\u001f\u007f-\u009f\u202a-\u202e\u2066-\u2069]/g,' ').trim().slice(0,n):'';
 const nameOf=(v,fallback)=>/(?:[\\/]|(?:bearer|oauth|token|api[_-]?key|password)[:= ]|https?:|rtmps?:)/i.test(v)?fallback:trim(v,64)||fallback;
 const validId=n=>Number.isSafeInteger(n)&&n>=0&&n<100000;
 const clamp=(v,l,h)=>Math.max(l,Math.min(h,v));
 const colors=['#ecaa71','#80cdda','#b3b0ed','#93d1a3','#e691ad','#e3c368'];
 let panel,bar,board,outline,form,log,chat,participants,tools,setup;
 let self='',guest=null,remote=null,pending=null,focusId=null,revision=0,snapshot=null,lastSignature='',again=false,busy=false,feedBusy=false,session=0;
 let viewSrc='',frameAt=0,hot=false,unread=0,frameSeq=0,drag=null,memberId=1;
 const messages=[],motions=new Map();
 const myName=()=>self||'Host';
 const send=(p,body)=>{
  if(!online(p)||p.channel.bufferedAmount>1048576)return false;
  const line=JSON.stringify(body);if(line.length>MAX_TEXT)return false;
  try{p.channel.send(line);return true;}catch{return false;}
 };
 function notify(){
  const n=$('crewOpen');if(!n)return;
  const count=[...peers].filter(online).length;
  n.classList.toggle('linked',count>0);
  n.title=count?'Crew · '+count+' connected':'Collaborate';
  n.setAttribute('aria-label',n.title);
  n.classList.toggle('unread',unread>0);
 }
 function addLog(name,message,sys=false){
  const msg={name:trim(name,48),text:trim(message,480),sys,time:new Date().toLocaleTimeString([],{hour:'2-digit',minute:'2-digit'})};
  if(!msg.text)return;messages.push(msg);if(messages.length>120)messages.shift();
  if((!panel?.isConnected||!panels.front())&&!sys)unread++;
  notify();renderLog();
 }
 function renderLog(){
  if(!log?.isConnected)return;
  const sticky=log.scrollTop+log.clientHeight+28>=log.scrollHeight;
  log.replaceChildren(...messages.slice(-60).map(m=>{
   const line=node('div',m.sys?'crew-line muted':'crew-line');
   if(!m.sys)line.append(node('strong','',m.name));
   line.append(node('span','',m.text),node('small','muted',m.time));return line;
  }));if(sticky)log.scrollTop=log.scrollHeight;
 }
 function broadcast(body,ignore){for(const p of hostPeers())if(p!==ignore)send(p,body);}
 function resetImage(){
  if(viewSrc)URL.revokeObjectURL(viewSrc);viewSrc='';frameAt=0;
  if(board){const img=board.querySelector('img');img.removeAttribute('src');img.hidden=true;}
 }
 function clearLink(p,reason=''){
  if(!p||!peers.delete(p))return;
  clearTimeout(p.timeout);clearTimeout(p.lost);
  p.channel?.close();p.pc.close();
  if(p===guest){guest=null;remote=null;focusId=null;resetImage();}
  if(p===pending)pending=null;
  if(reason)toast(reason);
  if(!peers.size){
   session++;messages.length=0;unread=0;motions.clear();snapshot=null;lastSignature='';revision=0;
   if(drag)drag=null;
  }else if(p.host)broadcast({t:'system',text:p.name+' left.'});
  if(peers.size&&p.name)addLog('',p.name+' left.',true);
  notify();repaint();
 }
 function finish(){
  for(const p of [...peers])clearLink(p);
  if(panels.current()==='crew')panels.hide();
 }
 function code(pc,type){
  const local=pc.localDescription;
  if(local?.type!==type||!local.sdp?.includes('a=candidate:'))throw Error('No local connection found. Connect both computers to the same network.');
  return wire+btoa(JSON.stringify({type,sdp:local.sdp}));
 }
 function decode(input,expected){
  try{
   if(typeof input!=='string'||input.length>24000)throw 0;
   const v=input.trim();
   if(!v.startsWith(wire))throw 0;
   const {type,sdp}=JSON.parse(atob(v.slice(wire.length)));
   const lines=sdp.split(/\r?\n/);
   const media=lines.filter(l=>l.startsWith('m='));
   if(type!==expected||media.length!==1||!/^m=application \d+ UDP\/DTLS\/SCTP webrtc-datachannel$/.test(media[0])||
     lines.some(l=>l.startsWith('a=candidate:')&&!l.includes(' typ host'))||
     !lines.some(l=>l.startsWith('a=fingerprint:sha-256 '))||!lines.some(l=>l.startsWith('a=ice-ufrag:')))throw 0;
   return {type,sdp};
  }catch{throw Error(expected==='offer'?'Paste the invite from your host.':'Paste the reply code from this guest.');}
 }
 async function gather(pc,desc){
  await pc.setLocalDescription(desc);
  if(pc.iceGatheringState==='complete')return;
  await new Promise(resolve=>{
   const done=()=>{clearTimeout(timer);pc.removeEventListener('icegatheringstatechange',tick);resolve();};
   const tick=()=>{if(pc.iceGatheringState==='complete')done();};
   const timer=setTimeout(done,4200);pc.addEventListener('icegatheringstatechange',tick);tick();
  });
 }
 function create(host,name){
  if(!window.RTCPeerConnection)throw Error('This WebView cannot create a local peer connection.');
  if(pending||guest||peers.size>=MAX_PEERS||(!host&&peers.size))throw Error('Finish the current pairing or leave the current session.');
  const pc=new RTCPeerConnection({iceServers:[],iceTransportPolicy:'all',bundlePolicy:'max-bundle'});
  const order=memberId++;
  const p={pc,host,name:trim(name,36)||'Guest '+order,role:'review',picture:false,joined:false,id:order,color:colors[(order-1)%colors.length],
   at:0,n:0,mutable:0,lastMouse:0,ack:0,offer:'',answer:''};
  pending=p;if(!host)guest=p;peers.add(p);
  p.timeout=setTimeout(()=>clearLink(p,'Pairing expired. Make a new invite.'),180000);
  pc.onconnectionstatechange=()=>{
   if(!peers.has(p))return;
   if(['failed','closed'].includes(pc.connectionState))clearLink(p,'Connection ended. Use a new code to reconnect.');
   if(pc.connectionState==='disconnected')p.lost=setTimeout(()=>clearLink(p,'Crew connection was lost.'),12000);
   if(pc.connectionState==='connected')clearTimeout(p.lost);
  };
  function wireChannel(channel){
   if(channel.label!=='studio-crew-v1'||p.channel||!peers.has(p)){channel.close();return;}
   p.channel=channel;channel.binaryType='arraybuffer';
   channel.onclose=()=>clearLink(p);
   channel.onopen=()=>{
    if(!peers.has(p))return;
    clearTimeout(p.timeout);p.joined=true;if(pending===p)pending=null;
    if(host){
     send(p,{t:'access',role:p.role,picture:p.picture,color:p.color});
     changed(true);
    }else{send(p,{t:'hello',name:myName()});addLog('','Connected to the host.',true);}
    notify();repaint();
   };
   channel.onmessage=e=>{
    if(!online(p))return;
    const now=performance.now();
    if(now-p.at>=1000){p.at=now;p.n=0;}
    if(++p.n>250){clearLink(p,'Stopped a connection sending too many updates.');return;}
    if(typeof e.data!=='string'){
     if(p===guest&&p.picture)receiveImage(p,e.data);
     return;
    }
    if(e.data.length>MAX_TEXT)return;
    let data;try{data=JSON.parse(e.data);}catch{return;}
    if(!data||typeof data.t!=='string')return;
    if(host)receiveGuest(p,data).catch(()=>send(p,{t:'reject',text:'That change could not be made. Check the shot and try again.'}));
    else receiveHost(p,data);
   };
  }
  if(host)wireChannel(pc.createDataChannel('studio-crew-v1',{ordered:true}));
  else pc.ondatachannel=e=>wireChannel(e.channel);
  return p;
 }
 async function invite(name=''){
  const p=create(true,name);
  try{await gather(p.pc,await p.pc.createOffer());p.offer=code(p.pc,'offer');repaint();return p.offer;}
  catch(e){clearLink(p);throw e;}
 }
 async function join(input,name){
  const offer=decode(input,'offer');self=trim(name,36)||'Guest';
  const p=create(false,'Host');
  try{
   await p.pc.setRemoteDescription(offer);await gather(p.pc,await p.pc.createAnswer());
   p.answer=code(p.pc,'answer');repaint();return p.answer;
  }catch(e){clearLink(p);throw e;}
 }
 async function accept(input){
  const p=pending;
  if(!p?.host||!p.offer)throw Error('Make an invitation first.');
  const reply=decode(input,'answer');
  try{await p.pc.setRemoteDescription(reply);p.waiting=true;repaint();}
  catch{clearLink(p);throw Error('That reply did not match this invite. Start a new pairing.');}
 }
 function access(p,role,picture=false){
  if(!p?.host||!online(p)||!roles.some(([id])=>role===id))return;
  p.role=role;p.picture=!!picture&&!!native&&!!state.preview?.obs_live;
  send(p,{t:'access',role,picture:p.picture,color:p.color});changed(true);
 }
 function note(text){
  const message=trim(text,480);if(!message)return;
  if(guest)send(guest,{t:'note',text:message});
  else{broadcast({t:'note',name:myName(),text:message});addLog(myName(),message);}
 }
 function pointer(x,y){
  if(!Number.isFinite(x+y))return;
  const data={t:'pointer',x:clamp(x,0,1),y:clamp(y,0,1)};
  if(guest)send(guest,data);else broadcast({...data,id:0,name:'Host',color:'#a7e99d'});
 }
 function showPointer(m){
  if(!Number.isFinite(m.x)||!Number.isFinite(m.y)||!validId(m.id)||m.y<0||m.x<0||m.y>1||m.x>1||!/^#[a-f0-9]{6}$/i.test(m.color))return;
  let pointer=motions.get(m.id);
  if(!pointer){pointer=node('div','crew-pointer');motions.set(m.id,pointer);}
  pointer.textContent=trim(m.name,30);
  pointer.style.setProperty('--person',m.color);
  pointer.style.left=m.x*100+'%';pointer.style.top=m.y*100+'%';
  const host=board?.isConnected?board:!guest&&state.room==='design'&&sceneDesk.scene()?.id===current()?.id?$('designSurface'):null;
  if(host&&host!==pointer.parentNode)host.append(pointer);
  clearTimeout(pointer.hide);pointer.hide=setTimeout(()=>{motions.delete(m.id);pointer.remove();},1700);
 }
 const currentScene=()=>state.studio?.scenes?.find(s=>s.id===current()?.id);
 function model(s){
  const scenes=director.ordered().slice(0,100),tr=state.studio.studio.transitions;
  const layers=[...s.items].filter(i=>sourceType(i.source)!=='audio'&&i.transform.visible&&!i.children?.length)
    .sort((a,b)=>b.transform.order-a.transform.order).slice(0,100);
  const locked=layers.map(i=>!!state.studio.studio.status.scene_items?.[i.id]?.locked);
  const signature=JSON.stringify([s.id,roomTools.frame(),tr.studio_mode,tr.preview,scenes.map(a=>[a.id,a.name]),
    layers.map((i,n)=>[i.id,i.source.name,i.transform,locked[n]])]);
  return {signature,scenes,layers,locked,sid:s.id};
 }
 async function changed(force=false){
  if(!hostPeers().length||!currentScene()||projectDesk.loading()||sceneDesk.busy())return;
  if(busy){again=true;return;}
  const data=model(currentScene());
  if(force!==true&&lastSignature===data.signature)return;
  const thisSession=session;
  busy=true;
  try{
   const {dimensions}=await api('design_geometry',{scene:data.sid});
   if(thisSession!==session||!currentScene()||model(currentScene()).signature!==data.signature)return;
   const tr=state.studio.studio.transitions;
   const message={t:'state',rev:++revision,frame:roomTools.frame(),studio:!!tr.studio_mode,
    live:data.scenes.findIndex(s=>s.id===data.sid),cue:data.scenes.findIndex(s=>s.name===tr.preview),
    scenes:data.scenes.map((s,n)=>nameOf(s.name,'Scene '+(n+1))),
    boxes:data.layers.map((i,n)=>{
     const b=sceneDesk.box(i,i.transform,dimensions?.[i.id]||{});
     return {x:b.x,y:b.y,w:b.w,h:b.h,origin:b.origin,rot:i.transform.rot,locked:data.locked[n],
       name:nameOf(i.source.name,'Layer '+(n+1))};
    })};
   snapshot={...data,message};lastSignature=data.signature;
   broadcast(message);renderBoard();
  }catch{lastSignature='';}
  finally{busy=false;if(again){again=false;queueMicrotask(()=>changed(true));}}
 }
 async function receiveGuest(p,m){
  const now=performance.now();
  if(m.t==='hello'&&!p.greeted){
   p.greeted=true;p.name=nameOf(trim(m.name,36),p.name);
   addLog('',p.name+' joined to comment.',true);
   broadcast({t:'system',text:p.name+' joined.'},p);renderPeople();return;
  }
  if(m.t==='note'&&now-(p.noteAt??-500)>400){
   p.noteAt=now;
   const text=trim(m.text,480);if(!text)return;
   addLog(p.name,text);broadcast({t:'note',text,name:p.name});return;
  }
  if(m.t==='pointer'&&now-p.lastMouse>45&&Number.isFinite(m.x)&&Number.isFinite(m.y)){
   p.lastMouse=now;const msg={t:'pointer',name:p.name,id:p.id,color:p.color,x:clamp(m.x,0,1),y:clamp(m.y,0,1)};
   showPointer(msg);broadcast(msg,p);return;
  }
  if(m.t==='refresh'&&now-(p.refreshAt||0)>600){p.refreshAt=now;changed(true);return;}
  const deny=text=>send(p,{t:'reject',text});
  if(!['move','shot'].includes(m.t)||!validId(m.index))return;
  if(streamer.breakActive())return deny('The host is on a break.');
  if((m.t==='move'&&!layout(p))||(m.t==='shot'&&!switcher(p)))return deny('Ask the host for access to this control.');
  if(p.working||now-p.mutable<110)return deny('Wait for the last change to finish.');
  p.mutable=now;
  if(!snapshot||!currentScene()||snapshot.message.rev!==m.rev||model(currentScene()).signature!==lastSignature||sceneDesk.busy()||projectDesk.loading()){
   changed(true);return deny('The host changed the scene. Try again.');
  }
  p.working=true;
  try{
   let text='';
   if(m.t==='move'){
    const i=snapshot.layers[m.index],box=snapshot.message.boxes[m.index];
    if(!i||box.locked)return deny('That layer is locked or unavailable.');
    const [W,H]=snapshot.message.frame;
    const {x,y,w,h}=m;
    if(![x,y,w,h].every(Number.isFinite)||x<=-w||y<=-h||x>=W||y>=H||w<1||h<1||w>W*4||h>H*4)return deny('Keep the layer on the stage.');
    const expect=snapshot.signature;
    await director.transform(currentScene(),i,(t,b)=>{
     if(!online(p)||!layout(p)||!currentScene()||model(currentScene()).signature!==expect)throw Error('Session changed.');
     if(Math.abs(w-box.w)>.1||Math.abs(h-box.h)>.1){
      if(t.bounds_type==='none'){t.scale=[t.scale[0]*w/b.w,t.scale[1]*h/b.h];}
      else t.bounds=[w,h];
     }
     t.pos=[x+w*b.origin[0],y+h*b.origin[1]];
    });
    text=p.name+' adjusted '+box.name+'.';
   }else{
    const choice=snapshot.scenes[m.index],st=snapshot.message,verb=m.verb;
    if(!choice||!(st.studio?verb==='cue'||(verb==='take'&&st.cue===m.index):verb==='switch'))return deny('Check the current switcher mode.');
    await director.go(choice.name,{action:verb,expected:snapshot.sid,remote:true});
    text=p.name+(verb==='cue'?' cued ':' took ')+st.scenes[m.index]+'.';
   }
   addLog('',text,true);broadcast({t:'system',text});changed(true);
  }finally{p.working=false;}
 }
 function receiveHost(p,m){
  if(p!==guest)return;
  if(m.t==='access'&&roles.some(([v])=>v===m.role)){
   p.role=m.role;p.picture=bool(m.picture);p.color=/^#[\da-f]{6}$/i.test(m.color)?m.color:colors[0];
   if(!p.picture){p.frame=null;resetImage();}
   renderPeople();renderBoard();return;
  }
  if(m.t==='pointer')return showPointer(m);
  if(m.t==='note'||m.t==='system')return addLog(m.name,m.text,m.t==='system');
  if(m.t==='reject'){toast(trim(m.text,100));renderBoard();return;}
  if(m.t!=='state'||!Number.isSafeInteger(m.rev)||!Array.isArray(m.scenes)||m.scenes.length>100||
    !Array.isArray(m.boxes)||m.boxes.length>100||!Array.isArray(m.frame)||m.frame.length!==2||
    m.frame.some(k=>!Number.isFinite(k)||k<1||k>32768)||m.boxes.some(b=>!b||!Array.isArray(b.origin)||b.origin.length!==2||
    [b.x,b.y,b.w,b.h,b.rot,...b.origin].some(k=>!Number.isFinite(k)||Math.abs(k)>200000)))return;
  if(remote?.live!==m.live){focusId=null;resetImage();}
  m.scenes=m.scenes.map(n=>trim(n,64));m.boxes.forEach(b=>b.name=trim(b.name,64));
  remote=m;renderBoard();
 }
 // Ordered small chunks avoid browser-specific SCTP message limits. Skip
 // entire frames for slow peers so a picture never queues behind seconds of video.
 const CHUNK=15360,LIMIT=524288;
 async function preview(){
  if(feedBusy||!native||!currentScene()||!state.preview?.obs_live)return;
  const ready=hostPeers().filter(p=>p.picture&&p.channel.bufferedAmount<16384);
  if(!ready.length)return;
  feedBusy=true;const sid=currentScene().id;
  try{
   const data=new Uint8Array(await native('studio_share_frame',{program:sid}));
   if(data.length<20||data.length>LIMIT||sid!==currentScene()?.id)return;
   const id=++frameSeq%65536,count=Math.ceil(data.length/CHUNK);
   for(let i=0;i<count;i++){
    const part=data.subarray(CHUNK*i,CHUNK*(i+1)),packet=new Uint8Array(4+part.length);
    packet.set([id>>8,id&255,i,count]);packet.set(part,4);
    for(const p of ready)if(online(p)&&p.picture)p.channel.send(packet.buffer);
   }
  }catch{}finally{feedBusy=false;}
 }
 function receiveImage(p,data){
  if(!(data instanceof ArrayBuffer)||data.byteLength>4+CHUNK||data.byteLength<5)return;
  const b=new Uint8Array(data),id=b[0]*256+b[1],n=b[2],count=b[3];
  if(!count||count>Math.ceil(LIMIT/CHUNK)||n>=count)return;
  if(!n)p.frame={id,count,chunks:[],size:0};
  const f=p.frame;
  if(!f||id!==f.id||count!==f.count||n!==f.chunks.length)return;
  f.chunks.push(b.subarray(4));f.size+=b.byteLength-4;
  if(n!==count-1)return;
  p.frame=null;
  if(f.size>LIMIT||f.chunks[0][0]!==255||f.chunks[0][1]!==216||!board?.isConnected)return;
  const src=URL.createObjectURL(new Blob(f.chunks,{type:'image/jpeg'})),img=board.querySelector('img');
  if(viewSrc)URL.revokeObjectURL(viewSrc);
  viewSrc=src;img.src=src;img.hidden=false;frameAt=performance.now();
 }
 function setBox(el,b,[W,H]){
  el.style.left=b.x/W*100+'%';el.style.top=b.y/H*100+'%';
  el.style.width=b.w/W*100+'%';el.style.height=b.h/H*100+'%';
  el.style.transformOrigin=b.origin.map(n=>n*100+'%').join(' ');el.style.transform='rotate('+b.rot+'deg)';
 }
 function start(e,n,el){
  if(e.button!==0||!guest||!layout(guest)||remote?.boxes[n]?.locked||drag)return;
  e.stopPropagation();e.preventDefault();
  const b=remote.boxes[n],r=board.getBoundingClientRect(),[W,H]=remote.frame,x=e.clientX,y=e.clientY;
  const resize=e.target.tagName==='I',rev=remote.rev;let last;
  focusId=n;
  el.setPointerCapture(e.pointerId);drag=el;el.classList.add('dragging');
  el.onpointermove=event=>{
   const dx=(event.clientX-x)*W/r.width,dy=(event.clientY-y)*H/r.height;
   last={...b};
   if(resize){
    const ratio=clamp(1+((dx*b.w+dy*b.h)/(b.w*b.w+b.h*b.h)),Math.min(1,12/Math.max(b.w,b.h)),Math.min(4*W/b.w,4*H/b.h));
    last.w*=ratio;last.h*=ratio;
   }else{last.x=clamp(b.x+dx,1-b.w,W-1);last.y=clamp(b.y+dy,1-b.h,H-1);}
   setBox(el,last,remote.frame);
  };
  el.onpointerup=()=>{
   if(last&&drag===el&&remote.rev===rev&&layout(guest)){
    const {x,y,w,h}=last;send(guest,{t:'move',rev,index:n,x,y,w,h});
   }
   drag=null;renderBoard();
  };
  el.onpointercancel=el.onlostpointercapture=()=>{if(drag===el){drag=null;renderBoard();}};
 }
 function renderBoard(){
  if(!board?.isConnected||drag)return;
  const d=guest?remote:snapshot?.message;
  board.hidden=!d;tools.hidden=!d;bar.hidden=!d;
  if(!d)return;
  if(focusId!==null&&!d.boxes[focusId])focusId=null;
  board.style.aspectRatio=d.frame.join(' / ');
  board.style.width='min(100%,'+(38*d.frame[0]/d.frame[1])+'vh)';
  board.classList.toggle('has-video',!!guest?.picture);
  board.classList.toggle('arrange',!!guest&&layout(guest));
  const name=d.scenes[d.live]||'Program';
  bar.replaceChildren(node('strong','',name),node('span','muted',d.frame.join(' × ')+(guest?.picture?' · Silent preview':' · Layout only')));
  const fragment=document.createDocumentFragment();
  for(let n=d.boxes.length-1;n>=0;n--){
   const b=d.boxes[n],el=node('div','crew-box');
   const active=n===focusId;
   if(b.y*board.clientWidth/d.frame[0]>26)el.classList.add('label-above');
   el.classList.toggle('chosen',active);el.classList.toggle('frozen',b.locked);el.title=b.name;
   el.append(node('span','',b.name));setBox(el,b,d.frame);
   if(guest&&!b.locked&&layout(guest)){
    el.append(node('i'));el.onpointerdown=e=>start(e,n,el);
   }
   fragment.append(el);
  }
  outline.replaceChildren(fragment);
  tools.replaceChildren();
  if(guest&&layout(guest)&&d.boxes.length){
   const opts=d.boxes.map((b,i)=>[i,b.name+(b.locked?' · Locked':'')]);
   tools.append(roomTools.select('Select layer',[['','All layers'],...opts],focusId??'',id=>{focusId=id===''?null:Number(id);renderBoard();}));
  }
  if(guest&&switcher(guest)){
   const id=d.studio?d.cue:d.live;
   const choice=roomTools.select('Host scene',d.scenes.map((s,i)=>[i,s]),id,()=>{});
   const stage=verb=>send(guest,{t:'shot',rev:d.rev,index:Number(choice.value),verb});
   const go=button(d.studio?'Preview':'Switch',d.studio?'Cue host scene':'Switch host scene',()=>stage(d.studio?'cue':'switch'));
   const take=button('Take','Take preview to Program',()=>stage('take'));
   choice.onchange=()=>{go.disabled=Number(choice.value)===id;take.disabled=Number(choice.value)!==d.cue||d.cue===d.live;};
   choice.onchange();tools.append(choice,go);if(d.studio)tools.append(take);
  }
  tools.hidden=!tools.children.length;
 }
 function renderPeople(){
  if(!participants?.isConnected)return;
  participants.replaceChildren();
  for(const p of peers){
   if(!online(p))continue;
   const row=node('div','crew-person'),who=node('strong','',p.host?p.name:(roles.find(([v])=>p.role===v)?.[1]||'Comment'));
   who.style.setProperty('--person',p.color);row.append(who);
   if(p.host){
    row.append(roomTools.select('Access for '+p.name,roles,p.role,r=>access(p,r,p.picture)));
    if(native&&state.preview?.obs_live)row.append(roomTools.field('Share picture',roomTools.flag(p.picture,v=>access(p,p.role,v))));
   }
   const leave=button(p.host?'Remove':'Leave',(p.host?'Remove ':'Leave ')+p.name,()=>clearLink(p));
   row.append(leave);participants.append(row);
  }
 }
 function field(name,read=''){
  const area=node('textarea','crew-code');
  area.value=read;area.readOnly=!!read;area.spellcheck=false;area.maxLength=24000;area.rows=2;
  area.placeholder=name;area.setAttribute('aria-label',name);area.autocomplete='off';
  const box=node('div','crew-codebox');
  box.append(area);box.input=area;
  if(read){
   area.onfocus=()=>area.select();
   box.append(button('Copy','Copy '+name,async()=>{
    try{await navigator.clipboard.writeText(read);toast('Code copied');}
    catch{area.focus();area.select();if(!document.execCommand('copy'))toast('Press Ctrl+C to copy.');}
   }));
  }
  return box;
 }
 function repaint(){
  if(!panel?.isConnected)return;
  const active=[...peers].some(online);
  setup.replaceChildren();form.hidden=!active;log.hidden=!active;
  renderPeople();renderBoard();renderLog();
  if(pending){
   const p=pending,back=button('Cancel','Cancel pairing',()=>clearLink(p));
   setup.append(node('strong','',p.host?'Invite a guest':'Return this code'),node('p','muted',p.host?'Send this invite privately. Paste the reply from the person you trust.':'Send your reply privately to the host. Leave this window open.'));
   if(p.host&&p.offer&&!p.waiting){
    const inviteCode=field('invite',p.offer),reply=field('Paste reply');
    setup.append(inviteCode,reply);
    const box=node('div','crew-actions');
    const confirm=button('Connect','Connect guest',()=>accept(reply.input.value));confirm.className='primary';
    box.append(back,confirm);setup.append(box);
   }else{
    if(p.answer)setup.append(field('reply',p.answer));
    setup.append(node('p','muted','Waiting for a connection…'),back);
   }
   return;
  }
  if(guest)return;
  const actions=node('div','crew-actions');
  if(!active){
   setup.append(node('h3','','Work together'),node('p','muted','Invite someone on this network. They’ll see scene names and layer outlines. You decide who can see the picture, adjust layers or switch shots.'));
   const label=node('input');label.placeholder='Your name';label.value=self;label.maxLength=36;label.setAttribute('aria-label','Your name');
   label.oninput=()=>self=trim(label.value,36);setup.append(label);
   actions.append(button('Join','Join a crew',()=>{
    const area=field('Paste invite'),row=node('div','crew-actions');
    const cn=button('Create reply','Create reply',()=>join(area.input.value,label.value));cn.className='primary';
    row.append(button('Back','Back to crew',repaint),cn);actions.replaceWith(area,row);area.input.focus();
   }));
  }else actions.append(button('End session','End crew session',finish));
  if(peers.size<MAX_PEERS){
   const start=button(active?'Invite another':'Create invite','Create invite',async()=>{start.disabled=true;try{await invite();}finally{start.disabled=false;}});
   if(!active)start.className='primary';actions.append(start);
  }
  setup.append(actions);
  if(!active)setup.append(node('small','muted','Codes expire in 3 minutes and include connection details. Only share them privately. No microphone audio.'));
 }
 function open(){
  if(panels.mode)return;
  if(panels.current()==='crew'){
   if(panels.front())return panels.hide();
   unread=0;notify();return panels.bring();
  }
  unread=0;notify();
  panel=node('div','crew-desk');bar=node('div','crew-name');board=node('div','crew-board');outline=node('div','crew-wire');
  const image=node('img');image.hidden=true;image.alt='Shared Program';image.draggable=false;
  board.append(image,outline);
  board.onpointermove=e=>{
   if(drag||hot||!e.shiftKey)return;
   hot=true;setTimeout(()=>hot=false,60);const r=board.getBoundingClientRect();
   pointer((e.clientX-r.left)/r.width,(e.clientY-r.top)/r.height);
  };
  board.title='Hold Shift to point';
  participants=node('div','crew-people');tools=node('div','crew-tools');
  log=node('div','crew-log');log.setAttribute('role','log');
  form=node('form','crew-form');chat=node('input');chat.placeholder='Message the crew';chat.setAttribute('aria-label',chat.placeholder);chat.maxLength=480;
  form.onsubmit=e=>{e.preventDefault();note(chat.value);chat.value='';};
  const submit=roomTools.action('','Send to crew',sendText,()=>{},'primary');submit.type='submit';form.append(chat,submit);
  setup=node('div','crew-setup');panel.append(bar,board,tools,participants,log,form,setup);
  panels.utility('crew','Crew',panel,{},()=>{resetImage();drag=null;panel=null;});
  repaint();if(online(guest))send(guest,{t:'refresh'});
 }
 function commands(add){add('Collaborate on this network','Crew',open,'local crew|pair|guest|join|share|comment');}
 function install(){
  if(panels.mode)return;
  const el=$('crewOpen');el.append(roomTools.icon(group));el.onclick=guarded(open);
  window.addEventListener('pagehide',finish);
  setInterval(()=>{if(hostPeers().length)changed();if(guest&&viewSrc&&performance.now()-frameAt>1600)resetImage();},420);
  setInterval(preview,240);
 }
 return {open,commands,install,invite,join,accept,finish,note,pointer,changed,connected:()=>!!peers.size};
})();
