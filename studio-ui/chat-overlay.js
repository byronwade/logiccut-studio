'use strict';
// A real graphic, backed by the same moderated inbox as Channels. Viewer text
// lives only in memory, not in source settings, AI context, project files or logs.
const chatOverlay=(()=>{
 const providers=['twitch','youtube','kick'],names={twitch:'Twitch',youtube:'YouTube',kick:'Kick'};
 const rows=new Map(),armed=new Map(),reviewed=new Map(),after=new Map();
 let revision=0,pending=false,signature='',epoch=0;
 const source=i=>webGraphics.is(i?.source)&&i.source.settings.template==='chat';
 const targets=(scene=current())=>(scene?.items||[]).filter(i=>source(i)&&i.transform.visible);
 function twitchOnly(){
  return state.destinations?.some(d=>d.enabled&&(/twitch\.tv|\.contribute\.live-video\.net|ingest\.global-contribute\.live-video\.net/i.test(d.server_url)||d.service==='twitch'));
 }
 function allows(s,p){
  return providers.includes(p)&&(!twitchOnly()||p==='twitch')&&(!s.network||s.network==='auto'||s.network===p);
 }
 function messages(s){
  if(streamer.breakActive())return [];
  const id=s.overlayId;
  const links=armed.get(id);
  const items=links&&allows(s,links.service)?(rows.get(links.service)||[]).filter(m=>m.n>links.start):reviewed.get(id)||[];
  return items.filter(m=>allows(s,m.provider)).slice(-Math.max(1,Math.min(9,Number(s.messageLimit)||5)));
 }
 function markup(s,{t,a,ink,bg,esc}){
  const limit=(x,min,max)=>Math.min(max,Math.max(min,Number(x)||0));
  const items=messages(s),k=limit((s.size||100)/100,.5,1.7);
  const radius=limit(s.radius,0,180);
  const bar=s.displayHeader===false?'':'<div style="display:flex;align-items:center;gap:13px;font-size:'+Math.round(26*k)+'px;padding:2px 0 19px;margin-bottom:9px;border-bottom:1px solid '+ink+'24"><svg width="27" height="27" viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg" fill="none" stroke="'+a+'" stroke-linejoin="round" stroke-linecap="round" stroke-width="1.8"><path d="M4 3h16a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H9l-6 4V5a2 2 0 0 1 1-2Z M8 8h9 M8 12h5"/></svg><b style="font-weight:620;letter-spacing:-.035em">'+(t||'Live chat')+'</b></div>';
  const lines=items.map(m=>{
   const name=esc(Array.from(m.name).slice(0,26).join('')),str=Array.from(m.text);
   const text=esc(str.length>118?str.slice(0,116).join('')+'…':m.text);
   return '<div style="flex:none;line-height:1.35;padding:10px 0;overflow:hidden;display:-webkit-box;-webkit-box-orient:vertical;-webkit-line-clamp:3"><b style="color:'+a+'">'+name+'</b>&#160;&#160;'+text+'</div>';
  }).join('');
  return '<div style="display:flex;flex-direction:column;height:100%;background:'+bg+';border:1px solid '+ink+'1f;border-radius:'+radius+'px;padding:23px 27px;font-size:'+Math.round(23*k)+'px;font-weight:440">'+bar+'<div style="display:flex;flex-direction:column;justify-content:flex-end;overflow:hidden;flex:1;min-height:0;letter-spacing:-.02em">'+lines+'</div></div>';
 }
 const bounded=(text,n)=>Array.from(String(text||'').replace(/[\u0000-\u001F\u007F-\u009F\u202A-\u202E\u2066-\u2069\uFFFE\uFFFF]/g,' ')).slice(0,n).join('').trim();
 const clean=(provider,m)=>({n:Number(m.n),id:bounded(m.id||m.n,512),name:bounded(m.name,50)||'Viewer',text:bounded(m.text,180),provider});
 async function repaint(){
  revision++;
  const seen=new Set();
  for(const group of state.studio.scenes)for(const i of group.items){
   if(!source(i)||seen.has(i.source.id))continue;
   seen.add(i.source.id);await webGraphics.paint(i.source);
  }
 }
 function eligible(service,scene=current()){
  return targets(scene).filter(i=>allows(i.source.settings,service)&&!armed.has(i.source.settings.overlayId));
 }
 async function approve(sceneId,service,message){
  if(current()?.id!==sceneId||streamer.breakActive())throw Error('Program changed. Review this message again.');
  const list=eligible(service);if(!list.length)throw Error('Show a chat layer for this channel first.');
  const row=clean(service,message);if(!row.text)return;
  for(const i of list){
   const id=i.source.settings.overlayId;
   const values=(reviewed.get(id)||[]).filter(m=>m.provider!==service||m.id!==row.id);
   reviewed.set(id,[...values,row].slice(-9));
  }
  await repaint();
 }
 async function receive(p){
  const token=epoch;
  const result=await native('studio_channel',{provider:p,action:'inbox',args:{after:after.get(p)||0}});
  if(token!==epoch)return;
  const changed=result.n!==after.get(p);
  if(!result.running){
   for(const [id,a] of armed)if(a.service===p)armed.delete(id);
   after.delete(p);rows.delete(p);return true;
  }
  if(result.items||!result.n)rows.set(p,(result.items||[]).map(i=>clean(p,i)).filter(i=>i.text));
  after.set(p,result.n);return changed;
 }
 async function poll(){
  if(pending||panels.mode||!state.studio)return;
  const active=new Set(state.studio.scenes.flatMap(s=>targets(s).map(i=>i.source.settings.overlayId)));
  const services=new Set();
  for(const [id,a]of armed)if(active.has(id))services.add(a.service);
  const next=[twitchOnly(),streamer.breakActive(),...services].join('.');
  if(!services.size&&!signature)return;
  pending=true;
  try{
   let changed=signature!==next;signature=next;
   for(const p of services){
    try{changed=await receive(p)||changed;}catch{rows.delete(p);after.delete(p);changed=true;}
   }
   if(changed)await repaint();
  }finally{pending=false;}
 }
 function reset(){
  epoch++;rows.clear();armed.clear();reviewed.clear();after.clear();revision++;signature='';
 }
 function fields(wrap,fields,s,change){
  const id=s.overlayId;
  const hint=node('p','muted'),buttons=node('div','control-row');
  const select=roomTools.select('Chat source',[['auto','Reviewed messages'],...providers.map(p=>[p,names[p]])],s.network||'auto',p=>{
   armed.delete(id);reviewed.delete(id);change({network:p});render();
  });
  fields.set('network',select);
  function channel(){return providers.includes(s.network)?s.network:'';}
  function render(){
   const p=channel(),show=armed.has(id);
   hint.textContent=!id?'Re-add this layer to receive messages.':show?'Showing incoming '+names[p]+' messages. Stop automatic display to return to review.':
    p&&!allows(s,p)?'This channel is hidden while Twitch is a destination.':
    'Choose a message in Channels, then Add to chat. Automatic display is off.';
   const open=button('Channels','Choose messages in Channels',()=>channelDesk.open(p));
   const clear=button('Clear','Clear shown messages',async()=>{
    reviewed.delete(id);const live=armed.get(id);if(live)live.start=after.get(live.service)||0;await repaint();
   });
   buttons.replaceChildren(open,clear);
   if(!id||!p||!allows(s,p))return;
   const toggle=button(show?'Stop automatic':'Automatic…','Manage automatic chat display',async()=>{
    if(show){armed.delete(id);reviewed.delete(id);await repaint();render();return;}
    const review=node('div','channel-form');
    const yes=button('Show new messages','Show new messages without review',async()=>{
     if(!allows(s,p)||channel()!==p||streamer.breakActive())throw Error('Review the channel again.');
     const status=await native('studio_channel',{provider:p,action:'inbox',args:{after:0}});
     if(!status.running)throw Error('Start '+names[p]+' chat in Channels first.');
     reviewed.delete(id);armed.set(id,{service:p,start:status.n});closeModal();await repaint();render();
    });
    yes.className='commit';
    review.append(node('p','','New '+names[p]+' messages will appear on the picture without review. Use your channel’s moderation tools and check that you can show viewer names. This lasts for this session only.'),button('Keep reviewing','Cancel',closeModal),yes);
    modal('Show chat automatically?',review);
   });
   buttons.append(toggle);
  }
  const n=roomTools.number(s.messageLimit||5,1,9,v=>change({messageLimit:v}));
  const h=roomTools.flag(s.displayHeader!==false,v=>change({displayHeader:v}));
  fields.set('messageLimit',n);fields.set('displayHeader',h);
  wrap.append(roomTools.field('Source',select),roomTools.field('Messages',n),roomTools.field('Show heading',h),hint,buttons);
  render();
 }
 function install(){
  if(!panels.mode)setInterval(()=>{if(armed.size||reviewed.size)guarded(poll)();},800);
 }
 return {markup,version:()=>revision,install,approve,eligible,fields,reset,repaint,allows};
})();
