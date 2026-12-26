// Which model each chat uses. The switcher draws the button, the program knows what there is,
// and this file keeps the two and the open chat together. What the button says is what is sent.
'use strict';
const modelDesk=(()=>{
 // A chat's choice is {model, effort, stop}, or null while nobody chose: then it follows the one for new chats.
 let snap=null,answers=0,asked=0,probing=null,posted=null,saving=0;
 const main=()=>!panels.mode;
 const same=(a,b)=>JSON.stringify([a?.model||'',a?.effort||'',a?.stop||''])===JSON.stringify([b?.model||'',b?.effort||'',b?.stop||'']);
 // Without the program's own list, for example in a browser, there is only what the account says.
 function plain(v=state.subscription||{}){
  const rows=v.model_list||(v.models||[]).map(id=>({id,name:studioModel.nameOf(id),levels:[]}));
  const models=v.connected?rows.map(m=>({...m,provider:'chatgpt',source:'plan',on:true,available:m.available!==false})):[];
  const first=models.find(m=>m.id===v.default_model)||models.find(m=>m.available);
  return {stops:[],default:first?{model:first.id,effort:first.default_level||null}:null,providers:[],models,
   chatgpt:{connected:!!v.connected,models_from:v.models_from||'account',codex:v.codex||{status:'unchecked'}}};
 }
 // A new list never changes what a chat was given. It only changes what can be chosen.
 function got(v){
  answers++;
  const {problem,...rest}=v;
  // Ollama says its own name. An address somebody typed is only known as the place it is.
  snap={...rest,providers:v.providers.map(p=>p.local&&p.id==='custom'?{...p,name:'On this PC'}:p)};
  studioModel.update(snap);tell();
 }
 // The separate chat window can't ask the program, so it gets the list from here. It has no use for the end of a key.
 function tell(){
  if(main()&&snap&&panels.has('chat'))panels.post('models',{...snap,providers:snap.providers.map(({last4,...p})=>p)},'chat');
 }
 async function read(){
  if(!main())return panels.post('chat-action',{action:'models'});
  if(!native)return got(plain());
  try{
   // If another answer came in between, this one may be the older of the two.
   let before,v;do{before=answers;v=await native('studio_models',{op:'list',args:{}});}while(before!==answers);
   got(v);
  }catch(e){got({...plain(),failed:e?.message||String(e)});}
 }
 // The plan's own list is read once after the start. If that failed, opening the switcher or the account tries again.
 async function refresh(){await read();probe();}
 // Resolves when nothing is being read any more.
 function probe(){
  if(main()&&snap?.chatgpt.connected&&snap.chatgpt.models_from==='starting'&&!probing&&Date.now()-asked>20000)start();
  return probing||Promise.resolve();
 }
 function start(){
  asked=Date.now();
  return probing=api('subscription_probe').then(subscription).catch(()=>{}).finally(()=>{probing=null;});
 }
 async function favorite(id,on){
  if(!main())return panels.post('chat-action',{action:'favorite',id,on});
  try{got(await native('studio_models',{op:'prefs',args:{favorite:{[id]:on}}}));}
  catch(e){toast(e.message||e);read();}
 }
 const accounts=row=>()=>main()?settingsPage.open('accounts',row):panels.post('settings',{section:'accounts',row});
 // Chosen in a chat that has not begun, it is also the model for the next new chats. The program keeps it, so
 // Settings says the same. A choice in a running chat stays in that chat.
 function usual(v){
  clearTimeout(saving);
  if(!native||activeChat.title||!v||snap?.chatgpt.models_from==='starting')return;
  saving=setTimeout(()=>native('studio_models',{op:'prefs',args:{default:v.stop?{stop:v.stop}:{model:v.model,effort:v.effort}}}).then(got).catch(()=>{}),500);
 }
 // The person chose in this window.
 function chose(v){
  activeChat.choice=v;
  if(main()){usual(v);panels.syncChat(true);}
  else{posted={v,at:Date.now()};panels.post('chat-action',{action:'model',value:v});}
 }
 // The person chose in the separate chat window.
 function choose(v){activeChat.choice=v?.model||v?.stop?v:null;usual(activeChat.choice);show();}
 // The main window says what the chat has. An answer from before the last choice made here is too old.
 function heard(v){
  if(posted&&!same(posted.v,v)&&Date.now()-posted.at<3000)return;
  posted=null;
  if(same(activeChat.choice,v))return;
  activeChat.choice=v||null;show();
 }
 const show=()=>studioModel.set(activeChat.choice);
 const fields=()=>{const {model,effort}=studioModel.current();return {...(model&&{model}),...(effort&&{effort})};};
 // Who gets a message sent with this model. `key` tells two of them apart.
 function receiver(id=fields().model){
  const m=snap?.models.find(m=>m.id===id),p=m&&snap.providers.find(p=>p.id===m.provider);
  if(!p)return {key:'plan',kind:'plan',name:'OpenAI'};
  return {key:p.id+' '+(p.host||p.plan||''),kind:p.local?'here':m.source,id:p.id,plan:p.plan,name:p.host?.split('/')[0]||p.name};
 }
 const nameOf=id=>snap?.models.find(m=>m.id===id)?.name||(id?studioModel.nameOf(id):'');
 // The first message fixes the model of its chat. A later change for new chats leaves this chat alone.
 function take(){
  const now=studioModel.current();
  if(!activeChat.choice&&now.model){activeChat.choice=now;show();}
  return fields();
 }
 // The program may have had to use another model. It says so once, and the chat keeps what was really used.
 function settle(u,sent){
  if(!u?.id)return;
  if(u.notice){$('chatThread').append(node('div','chat-message muted chat-stopped',u.notice));read();}
  const now=activeChat.choice,off=snap?.models.some(m=>m.id===sent.model&&m.available===false);
  // The person may have chosen again while the reply was written. A model that waits for a newer Codex also stays.
  if(!same(sent,now&&{model:now.model,effort:now.effort})||now&&(!u.notice||off))return;
  activeChat.choice={model:u.id,effort:u.effort||undefined};show();
 }
 function install(){
  if(panels.mode&&panels.mode!=='chat')return;
  studioModel.mount($('modelHost'),{within:$('chatForm'),onchange:chose,refresh,favorite,connect:accounts('chatgpt'),
   ...(native&&{settings:accounts(),keys:accounts('key')})});
  asked=Date.now();
 }
 return {install,got,read,probe,start,now:()=>snap,tell,take,settle,fields,receiver,choose,heard,show,favorite,nameOf,choice:()=>activeChat.choice,name:()=>nameOf(fields().model)||'the assistant'};
})();