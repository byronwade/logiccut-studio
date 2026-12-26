// Why the assistant does not answer: one sentence and one button for every reason. The chat, the line above its box,
// the person at the bottom left, Settings, Plugins and the model switcher all ask here. No other file has these words.
//  says.now(account)         what is known before a message is sent, or null: {code, text, short, label, act, tone}
//  says.error(e, event)      what came back instead of an answer, with its code
//  says.failed(e, ...)       keeps it, and gives the chat what it shows at the message
//  says.run(act, id)         what the one button does
'use strict';
const says=(()=>{
 // One line for each account that can answer. More of them: refine/ACCOUNTS.md.
 const accounts={chatgpt:'ChatGPT',own:'The assistant'},makers={chatgpt:'OpenAI'};
 const accountOf=model=>String(model||'').startsWith('own:')?'own':'chatgpt';
 const main=()=>!panels.mode,ink=s=>String(s).replace(/\u202f/g,'\u00a0');
 // Reasons that last. The other ones belong to their message only.
 const LASTS=['offline','storage','codex_missing','signing_in','signed_out','codex_old','limit'];

 // ---- The words
 // "today, 5:00 PM", "tomorrow, 9:00 AM", "Saturday, 5:00 PM", "January 3, 1:00 PM"
 function until(seconds,short=false,now=new Date()){
  const at=new Date(seconds*1000),day=d=>new Date(d.getFullYear(),d.getMonth(),d.getDate()),days=Math.round((day(at)-day(now))/864e5);
  const name=days<1?'today':days===1?'tomorrow':at.toLocaleDateString('en-US',days<7?{weekday:'long'}:{month:'long',day:'numeric'});
  const time=at.toLocaleTimeString([],{hour:'numeric',minute:'2-digit'});
  return ink(short?days<1?time:name:name+',\u00a0'+time);
 }
 // Sentences of the program that say what to do pass. Its inner workings do not.
 function plain(text){
  const s=String(text||'').split('\n')[0].trim();
  if(!s||s.length>220||/codex|\brpc\b|endpoint|runtime|\bai turn\b|https?:|\d{3,}|[{}<>\\_`]|\berror\b|exception|failed to|undefined|\bnull\b/i.test(s))return '';
  return /[.!?…]$/.test(s)?s:s+'.';
 }
 function words(code,name,{resets_at,text,again}={}){
  const w=(text,short,label,act,tone='wait')=>({code,text,short,label,act,tone});
  switch(code){
   case 'limit':return resets_at?w(`${name} is used up until ${until(resets_at)}.`,`Used up until\n${until(resets_at,true)}`,'See usage','usage'):w(`${name} is used up for now.`,'Used up\nfor now','See usage','usage');
   case 'signed_out':return again?w(`Your ${name} sign-in ran out.`,'Sign in again','Sign in again','sign_in','bad'):w(`You are not signed in to ${name}.`,'Not signed in','Sign in','sign_in','');
   case 'signing_in':return w(`Finish signing in to ${name} in your browser.`,'Signing in…','Cancel','sign_out_of_it');
   case 'storage':return w('Windows could not open the place where sign-ins are kept.','Not signed in','Try again','ask','bad');
   case 'offline':return w('There is no internet connection.','No internet','Try again','again');
   case 'codex_missing':return w(`${name} needs a small helper on this PC.`,'Helper missing','Install…','install');
   case 'codex_old':return w(`The ${name} helper on this PC is too old.`,'Helper too old','Update…','install');
   case 'busy':return w(`${name} is busy right now.`,'','Try again','again');
   case 'slow':return w(`${name} took too long to answer.`,'','Try again','again');
   case 'too_long':return w('This chat is too long to continue. A new one takes your message along.','','New chat','new_chat');
   case 'model_gone':return w(plain(text)||'This model is not available right now.','','Choose a model','models');
   case 'blocked':return w('The answer asked for something LogicCut never allows. Nothing was changed.','','Try again','again');
   default:return /choose another/i.test(text)?w(plain(text),'','Choose a model','models'):w(plain(text)||'The chat could not finish this.','','Try again','again');
  }
 }
 // The program's sentences are fixed, so a sentence that comes without its code still finds it.
 const known=[[/PowerShell[^]*npm install[^]*latest|newer Codex/i,'codex_old'],[/needs the Codex program/i,'codex_missing'],[/^(Reconnect|Sign in) to ChatGPT/i,'signed_out'],
  [/reached your ChatGPT limit/i,'limit'],[/^No internet connection/i,'offline'],[/^ChatGPT is busy/i,'busy'],[/slow to start|not answering on this PC|took too long|timed out/i,'slow'],
  [/too long to continue|conversation is too large/i,'too_long'],[/isn't available right now/i,'model_gone'],[/does not allow\.$/i,'blocked']];
 const codeOf=text=>known.find(([r])=>r.test(text))?.[1]||'other';
 const message=e=>e?.message||String(e);
 const command=text=>String(text||'').split('\n').slice(1).at(-1)?.trim()||'';

 // ---- What is known now
 // trouble: the last message, or the last look at the account, found this. The program does not always keep it.
 let trouble=null,was=false,signing=0,looking=false,asked=0,told=null;
 const over=at=>!!at&&at*1000<=Date.now();
 function lasting(account='chatgpt'){
  const v=state.subscription,found={},mine=account==='chatgpt';
  if(navigator.onLine===false||trouble?.code==='offline')found.offline={};
  if(!mine||!v)return found;
  if(v.storage==='unavailable')found.storage={};
  if(v.codex?.status==='missing'||trouble?.code==='codex_missing')found.codex_missing={};
  if(!v.connected&&signing)found.signing_in={};
  if(!v.connected||trouble?.code==='signed_out')found.signed_out={again:!!(v.connected||v.needs_refresh)};
  // With another model the chat still works, so only the model switcher speaks of it.
  if(v.codex?.status==='update'&&!v.models?.length)found.codex_old={};
  const limit=trouble?.code==='limit'?trouble:v.limit?.reached?v.limit:null;
  if(limit&&!over(limit.resets_at))found.limit={resets_at:limit.resets_at};
  return found;
 }
 function now(account='chatgpt'){
  if(!main())return told;
  const found=lasting(account),code=LASTS.find(c=>found[c]);
  if(!code)return null;
  const w=words(code,accounts[account],found[code]);
  if(w.act==='again')w.act='ask';
  if(w.act==='install')w.command=state.subscription.codex?.command||command(state.subscription.codex?.message)||command(trouble?.text);
  return looking&&w.act==='ask'?{...w,label:'Checking…',busy:true}:w;
 }
 const chatAccount=()=>accountOf(modelDesk.fields().model);
 // The account is fine: said by an answer, or by the account itself.
 function good(used){
  if(!used)return;
  if(accountOf(used.id)==='chatgpt'){trouble=null;if(state.subscription)state.subscription.limit=null;}
  else if(trouble?.code==='offline')trouble=null;
  changed();
 }
 // Asks the account. It is no message and uses nothing up. Without an answer the program still knows why.
 let asking=null;
 function ask(){
  asked=Date.now();
  return asking||=(async()=>{
   try{const v=await api('subscription_probe');trouble=null;subscription(v);}
   catch(e){
    const text=message(e),code=codeOf(text);
    if(['signed_out','codex_missing','offline'].includes(code))trouble={code,text};else if(trouble?.code==='codex_missing'||trouble?.code==='offline'&&['busy','limit'].includes(code))trouble=null;
    subscription(await api('subscription'));
    throw Error(code==='other'&&!plain(text)?accounts.chatgpt+' did not answer. Try again in a moment.':words(code,accounts.chatgpt,{text,again:true}).text);
   }finally{asking=null;}
  })();
 }

 // ---- A message without an answer
 function error(e,event){
  if(e?.unanswered)return e;
  const text=message(e);
  return Object.assign(Error(text),{unanswered:true,code:event?.code||codeOf(text),resets_at:event?.resets_at||null});
 }
 function learn(e,account){
  if(!['limit','signed_out','offline','codex_missing'].includes(e.code)||account!=='chatgpt'&&e.code!=='offline')return;
  trouble={code:e.code,resets_at:e.resets_at,text:e.message};
  // A sentence alone has no time, and an account that answers is signed in. The program knows both.
  if(e.code==='limit'&&(!e.resets_at||!state.subscription?.connected))api('subscription').then(v=>{if(trouble?.code==='limit'&&v.limit?.resets_at)trouble.resets_at=v.limit.resets_at;subscription(v);}).catch(()=>{});
 }
 function failed(e,prompt,model){
  const account=accountOf(model),{kind,name,id,region}=state.context;
  const say={id:chatUI.id(),code:e.code,resets_at:e.resets_at,text:e.message,account,prompt,target:{kind,name,id,region},at:Date.now()};
  learn(e,account);say.view=view(say);
  // The answer in the chat says it. The line and its voice stay quiet.
  key=stamp(now(chatAccount()));changed();
  return ['assistant',say.view.text,'',{say}];
 }
 // For a field that asks the assistant without the chat: the same sentence, and every place knows it.
 function elsewhere(e){
  const err=error(e),text=err.message;
  if(/cancelled/i.test(text)||err.code==='other'&&plain(text))return e;
  learn(err,'chatgpt');changed();
  return Error(words(err.code,accounts.chatgpt,{resets_at:err.resets_at,text,again:true}).text);
 }
 // What stands at the message now. A reason can be over; then the message can go out again.
 function view(say){
  if(!main())return say.view;
  const found=lasting(say.account)[say.code];
  if((say.account==='chatgpt'?['limit','signed_out','offline','codex_missing']:['offline']).includes(say.code)&&!found)return {text:'This message was not answered.',label:'Try again',act:'again'};
  const {text,label,act}=words(say.code,accounts[say.account],{...say,...found});
  return {text,label,act};
 }

 // ---- On the screen
 function put(el,v,id){
  const text=el.firstChild,b=el.lastChild;
  if(text.textContent!==v.text)text.textContent=v.text;
  if(b.textContent!==v.label){b.textContent=v.label;b.setAttribute('aria-label',v.label.replace('…','')+'. '+v.text);}
  // Still there for the keyboard while it works.
  b.setAttribute('aria-disabled',String(!!v.busy));b.onclick=guarded(()=>run(v.act,id));
 }
 function pair(cl){const el=node('div',cl),b=button('','',()=>{});b.className='say-do';el.append(node('span','say-text'),b);return el;}
 // The answer at the message. Its own voice is off: hear() says it once.
 function row(say){
  const el=pair('say-row'),v=view(say);el.setAttribute('aria-live','off');put(el,v,say.id);
  if(Date.now()-say.at<4000)hear(say.id,v.text);
  return el;
 }
 let line=null,voice=null,key='',heard='',timer=0;
 function hear(id,text){if(voice&&heard!==id){heard=id;voice.textContent=text;}}
 const stamp=v=>v?v.code+'|'+v.text:'';
 const chats=()=>conversations.flatMap(c=>[...(c===activeChat?$('chatThread'):c.messages).children]);
 const find=id=>chats().find(m=>m._entry?.meta?.say?.id===id);
 function draw(){
  if(!line)return;
  const v=now(chatAccount()),last=$('chatThread').lastElementChild?._entry?.meta?.say;
  // The same words are never there twice, and nothing appears or goes while a reply is on its way.
  line.hidden=!v||$('sendChat').disabled||!!last&&view(last).text===v.text;
  if(v)put(line,v);
  const next=stamp(v);if(next!==key){key=next;if(v&&!line.hidden)hear(next,v.text);}
  if(helper?.isConnected&&!$('modalBackdrop').hidden&&ready()){helper=null;closeModal();toast(accounts.chatgpt+' is ready.');}
 }
 // Something about the account is new, or a time is over. Every place follows.
 function changed(){
  if(main()){
   // Signed out or in: what was wrong with the account before goes with it.
   const on=!!state.subscription?.connected;
   if(on!==was&&['limit','signed_out'].includes(trouble?.code))trouble=null;
   was=on;
   for(const m of chats()){
    const say=m._entry?.meta?.say;if(!say)continue;
    const v=view(say);if(JSON.stringify(v)===JSON.stringify(say.view))continue;
    say.view=v;m._entry.text=v.text;put(m.querySelector('.say-row'),v,say.id);
   }
   studioSidebar.account();pluginsPage.sync();panels.syncChat();wait();
  }
  draw();
 }
 // One clock for all of it: when the limit ends, when "tomorrow" becomes "today", and now and then while nobody knows the end.
 function wait(){
  clearTimeout(timer);
  const found=lasting(),at=(found.limit?.resets_at||0)*1000,night=new Date().setHours(24,0,0,0);
  const lonely=trouble?.code==='offline'&&navigator.onLine!==false;
  if(!found.limit&&!lonely)return;
  const next=Math.min(found.limit?at||Date.now()+300000:Infinity,night,lonely?Date.now()+60000:Infinity);
  timer=setTimeout(()=>{changed();if(!document.hidden&&(lonely||!at||over(at/1000)))ask().catch(()=>{});},Math.max(0,next-Date.now())+400);
 }
 // Back in this window: the PC may have slept, or the person signed in or installed something elsewhere.
 async function back(){
  if(!main()||document.hidden||!state.subscription)return;
  changed();
  const v=now();if(!v||v.code==='signing_in'||Date.now()-asked<20000)return;
  if(v.code==='signed_out'&&!state.subscription.connected){asked=Date.now();const s=await api('subscription');if(s.connected){subscription(s);await ask();}return;}
  await ask();
 }

 // ---- The button
 async function run(act,id){
  // The separate chat window asks the main one. What opens beside the button opens where it was pressed.
  if(!main()&&!['install','models'].includes(act))return panels.post('chat-action',{action:'turn',kind:'say',value:{act,id}});
  const say=id&&find(id)?._entry.meta.say;
  switch(act){
   case 'usage':return settingsPage.open('account');
   case 'models':return $('modelButton').click();
   case 'install':return install(say);
   case 'ask':return look();
   case 'sign_in':return signIn();
   case 'sign_out_of_it':signing=0;await api('auth',{action:'cancel_login'});return changed();
   case 'again':
    if($('sendChat').disabled)return toast('Wait for this reply or stop it first.');
    if(!say)return look();
    selectContext(say.target.kind,say.target.name,say.target.id,say.target.region);
    return sendChat(say.prompt,false,id);
   case 'new_chat':{
    const from=activeChat;newConversation();
    if(!say||activeChat===from)return;
    selectContext(say.target.kind,say.target.name,say.target.id,say.target.region);
    $('chatPrompt').value=say.prompt;$('chatPrompt').oninput();return panels.syncChat(true);
   }
  }
 }
 async function look(){
  if(looking)return;
  looking=true;changed();
  // Without a network there is nobody to ask. The button still shows that it was pressed.
  try{if(navigator.onLine===false)await new Promise(done=>setTimeout(done,500));else await ask();}
  catch(e){if(!now())throw e;}finally{looking=false;changed();}
 }
 // The company's own page in the browser. Afterwards the program has the sign-in, and nobody has to tell this page.
 async function signIn(){
  try{
   // The program refuses a new sign-in while it still has the one that ran out.
   if(state.subscription?.connected)subscription(await api('auth',{action:'logout'}));
   await api('auth',{action:'login'});
  }catch(e){throw elsewhere(e);}
  trouble=null;signing=Date.now()+150000;changed();
  const mine=signing;
  while(signing===mine&&Date.now()<mine){
   await new Promise(done=>setTimeout(done,1500));
   if(signing!==mine)return;
   const v=await api('subscription').catch(()=>null);
   if(!v?.connected&&!v?.issue)continue;
   signing=0;subscription(v);
   if(v.connected){toast('Signed in to '+accounts.chatgpt+'.');return ask().catch(()=>{});}
   break;
  }
  if(signing===mine)signing=0;
  changed();
 }
 // The helper is a program of its own, so the person puts it in. One line to copy, and the box closes when it is there.
 let helper=null;
 const ready=()=>main()?state.subscription?.codex?.status==='ready':!['codex_missing','codex_old'].includes(told?.code);
 function install(say){
  const w=now(),codex=state.subscription?.codex,old=(say?.code||w?.code)==='codex_old'||codex?.status==='update',name=accounts.chatgpt,text=command(say?.text)||w?.command||command(codex?.message);
  if(!text)return main()?settingsPage.open('account'):panels.post('settings',{section:'account'});
  const box=helper=node('div','say-install'),row=node('div','say-command'),note=node('p','say-note'),steps=node('ol');
  const copy=button('Copy','Copy this line',async()=>{await navigator.clipboard.writeText(text);copy.textContent='Copied';setTimeout(()=>copy.textContent='Copy',1500);});
  const again=button('Check again','Check again',async()=>{
   if(again.getAttribute('aria-disabled')==='true')return;
   again.setAttribute('aria-disabled','true');again.textContent='Checking…';note.textContent='';
   try{if(main())await look();else{run('ask');await new Promise(done=>setTimeout(done,3000));}}
   finally{again.setAttribute('aria-disabled','false');again.textContent='Check again';}
   if(helper===box)note.textContent='It is not there yet. Wait until PowerShell is finished, then check again.';
  });
  again.className='commit';note.setAttribute('role','status');row.append(node('code','',text),copy);
  steps.append(node('li','','Copy this line.'),node('li','','Open PowerShell from the Windows start menu, paste the line and press Enter.'),node('li','','Come back here when it is finished.'));
  box.append(node('p','',`LogicCut talks to ${name} through a small free program from ${makers.chatgpt}.`),row,steps,note,again);
  modal((old?'Update':'Install')+' the '+name+' helper',box,{});
 }

 // ---- The rest of the pages
 // Trying again: the message stays the one that is there. Only its missing answer goes.
 function resend(id){
  const m=find(id),say=m?._entry.meta.say;if(!m)return;
  let mine=m.previousElementSibling;while(mine&&!(mine.matches('.user')&&mine._entry?.text===say.prompt))mine=mine.previousElementSibling;
  m.remove();
  if(!mine)return chatMessage('user',say.prompt,say.target.kind==='studio'?'':say.target.name);
  if(mine.nextElementSibling)$('chatThread').append(mine);
  jumpToLatest();
 }
 // The waiting line. Between "lost" and "back" the other steps do not talk over it.
 let lost='';
 function waiting(event){
  if(event.stage==='accepted'){lost='';return 'Checking your workspace…';}
  if(event.stage==='retrying')lost=plain(event.message)||'Connection lost. Trying again…';
  else if(['model_chosen','model_started','reconnected'].includes(event.stage))lost='';
  return lost||'Thinking…';
 }
 const plan=()=>{const p=state.subscription?.plan;return p?accounts.chatgpt+' '+p[0].toUpperCase()+p.slice(1):'';};
 // The model switcher: the same sentence and button. A helper that is only too old for the best models is said there, not in the chat.
 function models(codex){
  const v=now(),old=codex?.status==='update'?'codex_old':codex?.status==='missing'?'codex_missing':'',w=v||old&&words(old,accounts.chatgpt);
  return w?[w.text,w.label,()=>run(w.act)]:null;
 }
 const tidy=text=>String(text||'').replace(/(a newer|the) Codex\b( program)?/g,(m,a)=>a+' '+accounts.chatgpt+' helper');
 // The main window tells the separate chat window.
 function tell(v){told=v||null;draw();}
 function mount(){
  if(panels.mode&&panels.mode!=='chat')return;
  line=pair('say-line');line.id='chatSays';line.hidden=true;$('chatForm').prepend(line);
  voice=node('p','sr-only');voice.id='chatHeard';voice.setAttribute('role','status');$('aiPanel').append(voice);
  const watch=new MutationObserver(draw);watch.observe($('chatThread'),{childList:true});watch.observe($('sendChat'),{attributes:true,attributeFilter:['disabled']});
  if(!main())return;
  window.addEventListener('online',()=>{if(trouble?.code==='offline')trouble=null;changed();if(state.subscription?.connected)ask().catch(()=>{});});
  window.addEventListener('offline',changed);
  for(const [to,name] of [[window,'focus'],[document,'visibilitychange']])to.addEventListener(name,()=>back().catch(()=>{}));
 }
 return {name:accounts.chatgpt,plan,install:mount,now,chat:()=>now(chatAccount()),looking:()=>looking,words,until,error,elsewhere,failed,row,run,ask,good,resend,waiting,changed,tell,models,tidy};
})();
