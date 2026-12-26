'use strict';
// A private, optional channel surface. No chat or API result is passed to
// the assistant. A message becomes a graphic only after operator review.
const channelDesk=(()=>{
 const platforms=['twitch','youtube','kick','discord'];
 const captions={twitch:'Twitch',youtube:'YouTube',kick:'Kick',discord:'Discord'};
 const marks={
  twitch:'M5 3h16v12l-5 5h-4l-3 2v-2H4V6zM11 7v5M16 7v5',
  youtube:'M3 7q0-2 3-2h12q3 0 3 2v10q0 2-3 2H6q-3 0-3-2zM10 9l5 3-5 3z',
  kick:'M5 3h5v6h2V7h2V5h2V3h4v6h-2v2h-2v2h2v2h2v6h-5v-2h-2v-2h-3v4H5z',
  get discord(){return appAudio.callIcon;}
 };
 const icon='M4 5h16v11H9l-5 4zM8 10h.1m3.9 0h.1m3.9 0h.1',arrow='M8 5l7 7-7 7',external='M11 5H5v14h14v-6M11 13 20 4M13 4h7v7';
 const note=(text,cls='muted')=>node('p',cls,text);
 const action=(...args)=>roomTools.action(...args),row=(...els)=>{const r=node('div','control-row');r.append(...els);return r;};
 const compact=(label,fn,path)=>action(label,label,path,fn);
 const resource=(id,label)=>action(label,label,external,()=>native('studio_resource',{id}),'resource');
 const field=(label,element,caption='')=>{
  const l=node('label','channel-field');element.setAttribute('aria-label',label);l.append(node('span','',label),element);
  if(caption)l.append(node('small','muted',caption));return l;
 };
 function input(value='',placeholder='',type='text'){
  const el=node(type==='multiline'?'textarea':'input');
  if(el.localName==='input')el.type=type;
  el.value=value;el.placeholder=placeholder;el.autocomplete='off';el.spellcheck=type==='text'||type==='multiline';
  return el;
 }
 function logo(p){const sym=roomTools.icon(marks[p]);sym.dataset.brand=p;return sym;}
 function primary(text,fn){
  const b=button(text,text,async e=>{if(b.disabled)return;b.disabled=true;try{await fn(e);}finally{b.disabled=false;}});
  b.className='commit';return b;
 }
 let active='',body=null,connections={},generation=0,polling=0,transferTimer=0;
 const drafts={},info={},following=new Set(),disabled=new Set();
 function request(service,action,args={}){
  if(!native)throw Error('Open the desktop version to use Channels.');
  return native('studio_channel',{provider:service,action,args:{session:connections[service]?.session||'',...args}});
 }
 const confirmed=(p,action,args={})=>request(p,action,{...args,confirmed:true});
 let asked=0,told=0;
 // An answer that comes late never replaces a newer one.
 const statuses=async()=>{const mine=++asked,answer=await request('twitch','status');if(mine>told){told=mine;connections=answer;pluginsPage.linked(answer);}return connections;};
 function stopView(){
  clearInterval(polling);clearInterval(transferTimer);
  polling=0;body=null;generation++;
 }
 function access(p,head=false){
  const t=connections[p]||{};
  if(!head&&(!t.connected||!t.name))return '';
  return captions[p]+(t.connected?' · '+t.name:'');
 }
 function showReview(title,text,accept,fn,details=[]){
  const box=node('div','simple-form channel-review');
  box.append(note(text),...details);
  const tip=note('','channel-error');tip.hidden=true;
  const proceed=primary(accept,async()=>{
   try{await fn();if(tip.isConnected)closeModal();}
   catch(e){tip.textContent=e.message||e;tip.hidden=false;}
  });
  const cancel=button('Cancel','Cancel',closeModal);
  box.append(tip,row(cancel,proceed));modal(title,box);cancel.focus();
 }
 async function open(p='',opts={}){
  if(panels.mode&&panels.mode!=='audience'){panels.post('channels',{provider:p});return;}
  if(!native)return toast('Connect services in the desktop application.');
  if(panels.has('audience'))return panels.detach('audience',{p});
  const wrap=node('div','channel-shell');
  panels.utility('audience','Channels',wrap,{p},stopView);
  body=wrap;active=p;
  const token=++generation;
  wrap.append(note('Checking connections…'));
  try{
   await statuses();if(token!==generation||!wrap.isConnected)return;
   if(opts.upload&&connections.youtube?.upload){render();return uploadForm(opts.upload===true?null:opts.upload);};
   render();
  }catch(e){wrap.replaceChildren(note(e.message||e,'signal-note'));}
 }
 function render(){
  if(!body?.isConnected)return;
  ++generation;clearInterval(polling);clearInterval(transferTimer);polling=0;
  body.replaceChildren();$('panelContent').scrollTop=0;panels.patch('audience',{p:active});
  if(!active||!platforms.includes(active)){
   active='';$('panelTitle').textContent='Channels';
   const list=node('div','channel-list');
   for(const p of platforms){
    const a=connections[p],b=button('',captions[p]+' channel',()=>{active=p;render();});
    const meta=node('div');
    meta.append(node('strong','',captions[p]),node('span','muted',a?.connected?a.name:p==='discord'?'Channel announcements':p==='youtube'?'Broadcasts, uploads and live chat':'Stream settings, titles and chat'));
    b.append(logo(p),meta);
    if(a?.connected)b.append(node('span','channel-dot','Linked'));
    b.append(roomTools.icon(arrow));list.append(b);
   }
   body.append(list);
   const block=node('div','channel-hint');
   block.append(node('strong','','Just want to stream?'),note('Choose your platform in Outputs and paste a stream key. Chat and channel tools are optional.'),compact('Open Outputs',()=>openOutput(),'props'));
   body.append(block);
   return;
  }
  const p=active,a=connections[p];$('panelTitle').textContent='Channels';
  const back=action('','Back to channels','M15 5l-7 7 7 7',()=>{active='';render();});back.classList.add('channel-back');
  const identity=node('div','channel-name');
  const info=node('div');info.append(node('strong','',a?.name||captions[p]));
  if(a?.connected)info.append(node('span','muted',p==='discord'?a.hook+' · '+a.destination:captions[p]+' · Connected'));
  identity.append(back,logo(p),info);
  if(p!=='discord')identity.append(resource(p+'-dashboard','Dashboard'));
  if(a?.connected)identity.append(action('','Manage connection','props',()=>settings(p)));
  body.append(identity);
  if(!a?.connected)return p==='discord'?hookForm():connectForm(p);
  if(p==='discord')return announcements(p);
  dashboard(p);
 }
 function openOutput(p){
  if(panels.mode){panels.post('channel-output',{p});return;}
  panels.hide();
  studioHeader.outputs(true);
  if(p)liveDesk.addService(captions[p]);
 }
 async function refresh(){
  const wrap=body;await statuses();if(body===wrap&&wrap?.isConnected)render();
 }
 function youtubeTerms(parent){
  const more=node('details','channel-policy');
  more.append(node('summary','','YouTube terms and privacy'),
   note('By using this connection you agree to the YouTube Terms of Service. Studio uses YouTube API Services to retrieve channel details and perform the actions you choose.'),
   note('Credentials and paused uploads stay encrypted on this device. Chat history is temporary. Disconnect to remove this local connection or review permissions in your Google Account.'),
   row(resource('youtube-terms','YouTube terms'),resource('google-privacy','Google privacy'),resource('google-remove','Permissions')));
  parent.append(more);
 }
 function hookForm(){
  const name=input('','#announcements'),hook=input('','Paste incoming webhook','password');
  const app=node('div','channel-form');
  app.append(note('Post a reviewed message to one channel. Call audio and voice controls are separate.'),
   field('Channel label',name),field('Discord webhook',hook,'Encrypted on this computer. Confirm the channel ID before posting.'),
   resource('discord-webhook','Create a webhook in Discord'),
   primary('Connect webhook',async()=>{
    const url=hook.value.trim();hook.value='';
    await confirmed('discord','connect',{label:name.value.trim(),webhook:url});
    await refresh();
   }));
  body.append(app);
 }
 function connectForm(p){
  const a=connections[p],yt=p==='youtube';
  const app=node('div','channel-form'),opts=node('details','channel-options');
  app.append(primary('Set up with a stream key',()=>openOutput(p)),note('For chat and channel controls, connect a developer app from '+captions[p]+'.'));
  opts.append(node('summary','','Connect an account'));
  const box=node('div','channel-form');
  const id=input('','Client ID'),secret=input('','Client secret','password');
  const description=yt?'Create a desktop OAuth client with YouTube Data API v3 enabled.':
    p==='kick'?'Use your own Kick developer app. To receive chat, set up its signed webhook too.':
    'Choose a Public application with a local redirect. A client secret is unnecessary.';
  box.append(note(description),resource(p+'-console','Open '+captions[p]+' developer settings'));
  const uri=input(a.redirect);uri.readOnly=true;uri.onclick=()=>uri.select();
  if(!yt)box.append(field('Redirect URL',uri));
  box.append(field('Client ID',id));
  if(p!=='twitch')box.append(field('Client secret',secret));
  if(yt){
   box.append(note('Continuing means you agree to the YouTube Terms of Service.'),resource('youtube-terms','YouTube terms'));
   youtubeTerms(box);
  }
  const fields={};
  for(const [key,label] of [['chat','Live chat'],['manage',yt?'Schedule broadcasts':'Channel controls'],['ingest','Use my stream key'],...(yt?[['upload','Upload videos']]:[])]){
   fields[key]=roomTools.flag(key==='chat',()=>{});box.append(roomTools.field(label,fields[key]));
  }
  const status=note('');status.hidden=true;
  const cancel=button('Cancel sign-in','Cancel sign-in',()=>request(p,'cancel'));cancel.hidden=true;
  const sign=primary('Continue in browser',async()=>{
   const args={client_id:id.value.trim(),client_secret:secret.value.trim()};
   for(const [k,el]of Object.entries(fields))args[k]=el.checked;
   secret.value='';status.hidden=cancel.hidden=false;status.textContent='Finish signing in in your browser.';
   try{await confirmed(p,'connect',args);await refresh();}
   catch(e){status.textContent=e.message||e;}
   finally{cancel.hidden=true;}
  });
  box.append(status,sign,cancel);opts.append(box);app.append(opts);body.append(app);
 }
 function settings(p){
  const t=connections[p];
  const b=node('div','simple-form');
  b.append(note(access(p)),note('Disconnect removes this link and its automatically linked stream key from Studio. Previously posted content stays on the service.'));
  if(p==='youtube')youtubeTerms(b);
  if(p==='discord')b.append(note('Delete the webhook in Discord too if you want to disable it for other applications.'));
  const stop=primary('Disconnect',async()=>{
   const v=await confirmed(p,'disconnect');
   delete info[p];delete drafts[p];following.delete(p);broadcastMetrics(p,{});
   await fullRefresh();panels.refresh();closeModal();await refresh();
   if(!v.revoked)toast('Local connection removed. Review permissions in your channel dashboard.');
  });
  b.append(row(button('Keep connected','Keep connected',closeModal),stop));modal('Manage connection',b,{width:400});
 }
 function broadcastMetrics(p,m){
  if(!platforms.includes(p)||p==='discord'||!m)return;
  const data={};for(const k of ['live','viewers','title','category','health','started','encoder'])if(typeof m[k]==='string'||typeof m[k]==='boolean'||Number.isFinite(m[k]))data[k]=m[k];
  if(panels.mode){panels.post('channel-data',{p,m:data});return;}
  feedDesk.publish(p,captions[p],data);
 }
 async function updateInfo(p){
  const version=connections[p]?.session;
  if(!version||!connections[p]?.connected)return;
  const v=await request(p,'info');
  if(version!==connections[p]?.session)return;
  info[p]=v;broadcastMetrics(p,v);return v;
 }
 function dashboard(p){
  const a=connections[p],yt=p==='youtube',twitch=p==='twitch',box=node('div','channel-health');
  const metrics=node('div','channel-meta');
  function draw(m){
   metrics.replaceChildren();
   if(!m||m.select){metrics.append(note(m?.select?'Choose a broadcast for chat and encoder health.':'Load the latest channel details.'));return;}
   const live=m.live?'Live':m.state||'Offline';
   const stat=node('span',m.live?'channel-dot':'muted',live);
   metrics.append(node('strong','',m.title||a.name),row(stat,...[m.category,Number.isFinite(m.viewers)?m.viewers.toLocaleString()+' viewers':'',m.health,m.privacy].filter(Boolean).map(s=>node('span','muted',s))));
   if(yt&&m.bound&&m.state!=='complete')metrics.append(note(m.automatic?'Receiving video can start this broadcast automatically.':'Start the broadcast in YouTube Studio after sending the video signal.'));
  }
  const refreshButton=action('','Refresh '+captions[p]+' details','M3 11a9 9 0 1 1 2 7M3 4v7h7',async()=>{
   refreshButton.disabled=true;
   try{const m=await updateInfo(p);if(m)draw(m);}
   finally{refreshButton.disabled=false;}
  });
  draw(info[p]);box.append(metrics,refreshButton);body.append(box);
  if(!info[p])refreshButton.click();
  const tools=node('div','channel-tools');
  if(yt){
   tools.append(compact('Broadcasts',broadcastList,'layers'));
   if(a.manage)tools.append(compact('Schedule',()=>videoForm(true),'add'));
   if(a.upload)tools.append(compact('Upload',()=>uploadForm(),'M12 16V3m-5 5 5-5 5 5M4 15v5h16v-5'));
  }else if(a.manage){
   tools.append(compact('Title & category',()=>changeTitle(p),'M4 15 16 3l5 5-12 12-6 1zM13 6l5 5'));
   if(twitch){
    tools.append(compact('Marker',marker,'mark'),compact('Clip',()=>showReview('Create a Twitch clip?','This requests a clip from the current Twitch stream. Twitch may make it public.','Create clip',async()=>{
     await confirmed(p,'clip');toast('Clip requested. Check Clips on Twitch.');
    }),'M3 4l18 16M3 20 21 4M7 6a2 2 0 1 0-4 0 2 2 0 0 0 4 0M7 18a2 2 0 1 0-4 0 2 2 0 0 0 4 0'));
   }
  }
  if(a.ingest&&(!yt||a.bound))tools.append(compact('Link output',()=>showReview('Link '+captions[p]+' to Outputs?',access(p)+' will be added with streaming disabled. Review and enable it in Outputs when you’re ready. Updating an existing link replaces its key.',a.imported?'Update link':'Link output',async()=>{
   const v=await confirmed(p,'output');
   liveDesk.destinations(v);panels.refresh();await refresh();toast('Linked. Enable your destination in Outputs.');
  }),'props'));
  tools.append(compact('Outputs',()=>openOutput(),'M4 5h16v12H4zM8 21h8m-4 0v-4'));
  body.append(tools);
  if(a.chat&&(!yt||a.has_chat))inbox(p);
  if(p==='kick'&&a.chat)kickOptions(a);
  if(yt&&a.upload)transfer(a);
  const more=node('details','channel-options');more.append(node('summary','','Live data'));
  const toggle=roomTools.flag(following.has(p),v=>{if(v){following.add(p);refreshButton.click();}else{following.delete(p);}});
  more.append(roomTools.field('Update channel data',toggle,'Every 60 seconds while this window is open. Uses service quota.'),note('Use a data field in a graphic to show details from this channel. Viewer messages stay private unless you feature one.'));
  body.append(more);
  if(yt)youtubeTerms(body);
 }
 function kickOptions(a){
  const d=node('details','channel-options');d.append(node('summary','','Receive Kick chat'));
  const endpoint=input(a.listener);endpoint.readOnly=true;endpoint.onclick=()=>endpoint.select();
  const start=!a.subscribed;
  d.append(note('Forward signed requests from your own public HTTPS webhook to this local address. Preserve the request body and Kick headers. Studio only listens while chat is active.'),
   field('Local receiver',endpoint),resource('kick-events','Kick webhook guide'),
   button(start?'Subscribe to chat':'Remove subscription','Manage Kick chat subscription',()=>showReview(start?'Subscribe to Kick chat?':'Remove the Kick subscription?',
    start?'Kick will deliver this channel’s messages to the webhook in your app settings.':'Kick will stop sending messages to this subscription.',
    start?'Subscribe':'Remove',async()=>{await confirmed('kick',start?'subscribe':'unsubscribe');await refresh();})));
  body.append(d);
 }
 function marker(){
  const name=input('','What happened?');name.maxLength=140;
  showReview('Add Twitch marker',access('twitch'),'Add marker',async()=>{await confirmed('twitch','highlight',{label:name.value.trim()});toast('Marker saved to Twitch');},[field('Marker',name)]);
  name.focus();
 }
 function changeTitle(p){
  const wrap=node('div','simple-form channel-form'),s=info[p]||{};
  const title=input(s.title||'','Stream title'),search=input('','Find a category'),result=node('div','category-list');
  title.maxLength=140;let choice=null;
  const searchNow=primary('Find',async()=>{
   const v=await request(p,'categories',{term:search.value.trim()});
   result.replaceChildren();
   for(const item of v){
    const b=button(item.name,item.name,()=>{choice=item;search.value=item.name;result.replaceChildren();});
    result.append(b);
   }
   if(!v.length)result.append(note('No categories found.'));
  });
  search.oninput=()=>{choice=null;};
  search.onkeydown=e=>{if(e.key==='Enter'){e.preventDefault();searchNow.click();}};
  search.setAttribute('aria-label','Category');
  wrap.append(field('Stream title',title),note('Current category · '+(s.category||'Unchanged')),row(search,searchNow),result);
  const submit=primary('Review changes',()=>{
   const data={title:title.value,category:choice?.id||''};
   showReview('Update '+captions[p]+'?',access(p),'Update channel',async()=>{
    await confirmed(p,'change',data);delete info[p];await refresh();toast('Channel updated');
   },[note(data.title,'review-message'),note('Category · '+(choice?.name||s.category||'Unchanged'))]);
  });
  wrap.append(row(button('Cancel','Cancel',closeModal),submit));modal('Title & category',wrap,{width:420});
 }
 function announcements(p){
  const a=connections[p],compose=input(drafts[p]||'','','multiline');
  compose.rows=5;compose.maxLength=2000;compose.oninput=()=>drafts[p]=compose.value;
  const post=primary('Review announcement',()=>{
   const message=compose.value.trim();
   if(!message)return compose.focus();
   showReview('Send to Discord?',a.name+' · '+a.hook+' · '+a.destination,'Send announcement',async()=>{
    await confirmed(p,'post',{message});compose.value=drafts[p]='';toast('Discord acknowledged the message');
   },[note(message,'review-message'),note('Mentions, push notifications and link previews are off.')]);
  });
  const message=node('div','channel-form');
  message.append(field('Announcement',compose),note('Share only details you want everyone in the destination channel to read.'),post);
  body.append(message);
  if(!panels.mode)body.append(compact('Call audio & virtual camera',appAudio.setup,appAudio.callIcon));
 }
 function inbox(p){
  const wrap=node('section','channel-inbox'),header=row(node('strong','','Live chat'),node('span','spacer')),lines=node('div','chat-audience');
  let running=false,pending=false,n=-1;
  const stateLine=note('Chat stays off until you start it.');
  const toggle=button('Start','Start or stop '+captions[p]+' chat',async()=>{
   toggle.disabled=true;
   try{
    if(running){await request(p,'stop');lines.replaceChildren();n=-1;}
    else{await request(p,'start');}
    await load();
   }finally{toggle.disabled=false;}
  });
  const draw=items=>{
   const bottom=lines.scrollHeight-lines.scrollTop-lines.clientHeight<40;
   const focused=lines.querySelector(':focus')?.dataset.n;
   lines.replaceChildren();
   for(const i of items){
    const msg=button('','Review message from '+i.name,()=>feature(p,i));
    msg.dataset.n=i.n;msg.append(node('strong','',i.name||'Viewer'),node('span','',i.text));lines.append(msg);
    if(focused===String(i.n))msg.focus({preventScroll:true});
   }
   lines.hidden=!items.length;
   if(bottom||n<0)lines.scrollTop=lines.scrollHeight;
  };
  async function load(){
   if(!wrap.isConnected||pending)return;
   pending=true;
   try{
    const v=await request(p,'inbox',{after:Math.max(0,n)});
    toggle.textContent=v.running?'Stop':'Start';
    running=v.running;
    stateLine.textContent=v.label||'Start to receive messages in this window.';
    if(v.items)draw(v.items);
    else if(!v.n)draw([]);
    n=v.n;
   }finally{pending=false;}
  }
  const message=input(drafts[p]||'','Message '+captions[p]);message.setAttribute('aria-label','Chat message');
  message.maxLength=p==='youtube'?200:500;
  message.oninput=()=>drafts[p]=message.value;
  const send=action('','Review chat message','M4 5l17 7-17 7 3-7zM7 12h14',()=>{
   const text=message.value.trim();if(!text)return message.focus();
   showReview('Send to '+captions[p]+'?',access(p)+(p==='youtube'?' · '+(info[p]?.title||connections[p].broadcast):''),'Send message',async()=>{
    await confirmed(p,'post',{message:text});message.value=drafts[p]='';toast('Message sent to '+captions[p]);
   },[note(text,'review-message')]);
  });
  message.onkeydown=e=>{if(e.key==='Enter'){e.preventDefault();send.click();}};
  lines.hidden=true;lines.setAttribute('role','log');
  header.append(action('','Hide featured message','M2 12q10-14 20 0-10 14-20 0zM4 4l16 16',hideMessage),toggle);wrap.append(header,stateLine,lines,row(message,send));body.append(wrap);
  guarded(load)();polling=setInterval(()=>{if(running)guarded(load)();},700);
 }
 function feature(p,i){
  if(panels.mode){panels.post('feature-comment',{p,i});return;}
  if(!platforms.includes(p)||p==='discord')return;
  const caption=captions[p]+' · '+String(i.name||'Viewer').slice(0,56);
  const title=String(i.text||'').slice(0,110);
  const s=current();
  const twitch=state.streaming&&state.destinations?.some(d=>d.enabled&&/\.contribute\.live-video\.net|ingest\.global-contribute\.live-video\.net/.test(d.server_url));
  if(twitch&&p!=='twitch')return toast('While streaming to Twitch, keep other services’ chat in the operator window.');
  if(!s||streamer.breakActive())return toast('Return from break to feature messages.');
  const review=node('div','channel-form');
  const text=input(title,'','multiline');text.maxLength=110;
  review.append(note('This adds a visible graphic to '+s.name+'. Everyone watching Program can see it.'),field('Message',text),note(caption));
  const accept=primary('Add to Program',async()=>{
   if(s.id!==current()?.id||streamer.breakActive())throw Error('Program changed. Review the message again.');
   if(!text.value.trim())return text.focus();
   const previous=s.items.find(it=>webGraphics.is(it.source)&&it.source.settings?.audienceComment);
   const payload={title:text.value.trim(),subtitle:caption,audienceComment:true};
   if(previous){
    if(state.studio.studio.status.scene_items?.[previous.id]?.locked)throw Error('Unlock the featured message layer first.');
    await webGraphics.save(previous.source,s,{...previous.source.settings,...payload});
    if(!previous.transform.visible)await tool('obs_set_scene_item_state',{scene:s.id,source:previous.id,state:{visible:true}});
   }else await webGraphics.add('quote',s,payload,null,false);
   closeModal();toast('Message featured. Use Hide message to remove it from Program.');
  });
  const controls=row(button('Cancel','Cancel',closeModal));
  if(chatOverlay.eligible(p,s).length)controls.append(button('Add to chat','Add reviewed message to on-screen chat',async()=>{
   if(!text.value.trim())return text.focus();
   await chatOverlay.approve(s.id,p,{...i,text:text.value.trim()});closeModal();toast('Added to on-screen chat');
  }));
  controls.append(accept);review.append(controls);modal('Feature a message?',review);
 }
 async function hideMessage(){
  if(panels.mode){panels.post('hide-comment');return;}
  const s=current(),i=s?.items.find(i=>i.source.settings?.audienceComment&&i.transform.visible);
  if(!i)return toast('No featured message in this scene.');
  await tool('obs_set_scene_item_state',{scene:s.id,source:i.id,state:{visible:false}});
 }
 async function broadcastList(){
  const wrap=node('div','simple-form channel-form');
  const entries=await request('youtube','broadcasts');
  if(!entries.length)wrap.append(note('No active or scheduled broadcasts. Create one here or in YouTube Studio.'));
  for(const i of entries){
   const pick=button('','Choose '+i.title,async()=>{
    const value=await request('youtube','select',{id:i.id});
    info.youtube=value;closeModal();await refresh();
   });
   pick.className='broadcast-choice';
   pick.append(node('strong','',i.title),node('small','muted',[i.privacy,i.state,i.starts&&new Date(i.starts).toLocaleString()].filter(Boolean).join(' · ')));
   wrap.append(pick);
  }
  wrap.append(resource('youtube-dashboard','YouTube Studio'));
  modal('YouTube broadcasts',wrap);
 }
 function uploadForm(path=null){
  if(connections.youtube?.transfer?.active||connections.youtube?.resume)return toast('Review your current upload first.');
  videoForm(false,path);
 }
 function videoForm(live,path){
  const box=node('div','channel-form simple-form'),choose=button('Choose video','Choose video',async()=>{
   const v=await native('studio_choose_media',{videoOnly:true});
   if(v){path=v;choose.textContent=baseName(v);if(!title.value)title.value=baseName(v).replace(/\.[^.]+$/,'').slice(0,100);}
  });
  if(!live){if(path)choose.textContent=baseName(path);box.append(choose);}
  const title=input(path?baseName(path).replace(/\.[^.]+$/,'').slice(0,100):'');
  const description=input('','Description','multiline');
  title.maxLength=100;description.maxLength=5000;description.rows=3;
  const privacy=roomTools.select('Visibility',[['private','Private'],['unlisted','Unlisted'],['public','Public']],'private',()=>{});
  const yesNo=(question)=>roomTools.select(question,[['','Choose'],['yes','Yes'],['no','No']],'',()=>{});
  const kids=yesNo('Made for kids?'),altered=yesNo('Realistic altered content?');
  const time=input('','','datetime-local');
  const when=new Date(Date.now()+30*60000);
  time.value=new Date(when.getTime()-when.getTimezoneOffset()*60000).toISOString().slice(0,16);
  const flags=roomTools.flag(false,()=>{});
  box.append(note(access('youtube')),field('Title',title),field('Description',description),roomTools.field('Visibility',privacy),roomTools.field('Made for kids?',kids));
  if(live)box.append(field('Start time on this computer',time),roomTools.field('Start and stop with encoder',flags,'YouTube may go live as soon as video arrives.'));
  else box.append(roomTools.field('Realistic altered content?',altered,'Includes realistic AI creations or meaningful edits.'),roomTools.field('Notify subscribers',flags));
  youtubeTerms(box);
  const review=primary(live?'Review broadcast':'Review upload',()=>{
   if(!live&&!path)return choose.focus();
   if(!title.value.trim())return title.focus();
   if(!kids.value)return kids.focus();
   if(!live&&!altered.value)return altered.focus();
   if(live&&!(Date.parse(time.value)>Date.now()))return time.focus();
   if(new TextEncoder().encode(description.value).length>5000||/[<>]/.test(description.value+title.value))throw Error('Remove angle brackets and keep the description under 5,000 bytes.');
   const data={title:title.value.trim(),description:description.value,privacy:privacy.value,kids:kids.value==='yes'};
   if(live)Object.assign(data,{automatic:flags.checked,scheduled:new Date(time.value).toISOString()});
   else Object.assign(data,{file:path,synthetic:altered.value==='yes',notify:flags.checked});
   const details=[node('strong','',data.title),note(data.description,'review-message'),note([privacy.selectedOptions[0].textContent,data.kids?'Made for kids':'General audience',live?new Date(data.scheduled).toLocaleString():data.synthetic?'Altered content':'No altered content'].join(' · '))];
   if(!live)details.push(note(baseName(path)+(data.notify?' · Notify subscribers':''),'review-message'),note('Check your rights to the video and its music. Some unverified YouTube API apps are limited to private uploads.'));
   if(live)details.push(note(data.automatic?'Encoder auto-start is enabled.':'Start manually in YouTube Studio.','signal-note'));
   details.push(button('Back to details','Back to details',()=>modal(live?'Schedule on YouTube':'Upload to YouTube',box)));
   showReview(live?'Schedule this broadcast?':'Upload this video?',access('youtube'),live?'Schedule on YouTube':'Upload to YouTube',async()=>{
    if(!live){startTransfer('upload',data);return;}
    const value=await confirmed('youtube','schedule',data);delete info.youtube;
    await refresh();toast(value.warning||'Scheduled. Link and enable the destination when ready.');
   },details);
  });
  box.append(row(button('Cancel','Cancel',closeModal),review));
  modal(live?'Schedule on YouTube':'Upload to YouTube',box);
 }
 function startTransfer(action,args={}){
  closeModal();
  const a=connections.youtube;
  a.transfer={active:true,title:args.title||a.resume?.title};
  render();
  confirmed('youtube',action,args).then(r=>toast(r.paused?'Upload paused':'YouTube received your upload. Check the video in YouTube Studio.')).catch(e=>toast(e.message||e)).finally(()=>guarded(refresh)());
 }
 function transfer(a){
  if(a.transfer?.active){
   const group=node('div','transfer-status'),meter=node('progress'),text=note('Preparing…');
   const pause=button('Pause','Pause upload',async()=>{await request('youtube','cancel');pause.disabled=true;pause.textContent='Pausing…';});
   meter.setAttribute('aria-label','YouTube upload progress');
   group.append(node('strong','',a.transfer.title||'YouTube upload'),meter,row(text,node('span','spacer'),pause));
   body.append(group);
   transferTimer=setInterval(guarded(async()=>{
    const v=await request('youtube','transfer');
    if(!group.isConnected)return;
    if(!v?.active){clearInterval(transferTimer);await refresh();return;}
    if(v.total>0){meter.max=v.total;meter.value=v.bytes;text.textContent=Math.floor(v.bytes/v.total*100)+'% received';}
   }),1400);
  }else if(a.resume){
   const group=node('div','transfer-status'),label=[a.resume.file,a.resume.privacy,a.resume.notify?'Notify subscribers':''].filter(Boolean).join(' · ');
   group.append(node('strong','','Paused · '+a.resume.title),note(label),
    row(button('Forget','Forget upload',()=>showReview('Forget local upload?',label,'Forget',async()=>{await confirmed('youtube','discard');await refresh();})),
     primary('Resume',()=>showReview('Resume upload?',access('youtube'),'Resume upload',()=>startTransfer('resume'),[note(a.resume.title),note(label)]))));
   body.append(group);
  }
 }
 async function validate(initial){
  if(!native||panels.mode)return;
  if(!state.studio){if(initial)setTimeout(()=>validate(true).catch(()=>{}),2600);return;}
  const a=(await statuses()).twitch;
  if(a?.connected){
   try{await request('twitch','validate',{initial});disabled.delete('twitch');}
   catch{if(!disabled.has('twitch'))toast('Check your Twitch connection in Live → Channels.');disabled.add('twitch');}
  }
 }
 function install(){
  if(!native)return;
  if(!panels.mode){
   setTimeout(()=>validate(true).catch(()=>{}),3400);
   setInterval(()=>validate(false).catch(()=>{}),55*60*1000);
  }
  setInterval(()=>{
   for(const p of following)updateInfo(p).catch(()=>{following.delete(p);toast(captions[p]+' data paused. Check the connection.');});
  },60000);
 }
 function commands(add){
  add('Channels & chat','Live',()=>open(),'channel stream comments social community');
  for(const p of platforms)add(captions[p]+(p==='discord'?' announcements':' channel'),'Live',()=>open(p),p+' setup');
  add('Upload a video to YouTube','Outputs',()=>open('youtube',{upload:state.clipPath||true}),'upload youtube');
  add('Hide featured message','Live',hideMessage,'hide audience comment');
 }
 return {marks,open,states:statuses,install,commands,openOutput,broadcastMetrics,feature,hideMessage,icon};
})();
