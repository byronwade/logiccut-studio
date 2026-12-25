'use strict';
// Actor source tickets and Blender bone names are local. The assistant only
// receives the canonical Studio skeleton and the timed motion it can edit.
const rigSetup=(()=>{
 const words={root:'Hips',chest:'Chest',head:'Head',antenna:'Antenna',upper:'Upper arm',lower:'Forearm',thigh:'Thigh',shin:'Shin',hand:'Hand',foot:'Foot'};
 const role=id=>{const [base,side]=id.split('.');return (words[base]||base)+(side?' · '+(side==='L'?'left':'right'):'');};
 const set=(el,label)=>{el.title=label;el.setAttribute('aria-label',label);return el;};
 function inspect({reference,previous,name,onReady,onOriginal,valid}){
  const box=node('section','rig-setup'),intro=node('div','rig-intro'),controls=node('div','rig-actions');
  const line=node('p','rig-note','Review the skeleton and direct a character, or render the existing camera and action.');
  const status=node('div','rig-note');status.setAttribute('role','status');
  intro.append(node('strong','',name||'Blender project'),line,
   node('p','rig-trust','Continue only with a trusted, packed Blender project. Studio reads a local copy with auto-run scripts disabled. Linked resources may still open.'));
  const cancel=button('Cancel','Cancel character setup',closeModal);
  const open=button('Check skeleton','Inspect trusted skeleton',start);open.classList.add('commit');
  controls.append(cancel);
  if(onOriginal)controls.append(button('Use original','Render original camera and motion',()=>{if(valid()){closeModal();onOriginal();}}));
  controls.append(open);box.append(intro,status,controls);modal('Use a Blender model',box);
  const here=()=>!$('modalBackdrop').hidden&&box.isConnected&&valid();
  async function start(){
   if(!here()||open.disabled)return;
   open.disabled=true;
   status.textContent='Reading armatures…';
   try{
    const answer=await native('studio_shot',{action:'probe',args:{trusted:true,...reference}});
    if(!here())return;
    if(!answer.rigs?.length){status.textContent='This project has no armature to direct. Use the original animation or choose a rigged character.';return;}
    configure(answer);
   }catch(error){if(here()){open.disabled=false;status.textContent=error?.message||String(error);}}
  }
  function configure(info){
   const {select,field}=roomTools;
   const {roles,required,rigs}=info;
   const fields=node('div','rig-fields'),bones=node('div','rig-bones'),head=node('div','rig-columns'),description=node('p','rig-note');
   const selected=rigs.findIndex(r=>r.armature===previous?.armature);
   const compatible=rigs.filter(r=>r.compatible);
   const only=compatible.length===1?rigs.indexOf(compatible[0]):rigs.length===1?0:-1;
   const first=selected>=0?selected:only;
   const options=rigs.map((r,i)=>[i,r.armature]);
   if(first<0)options.unshift([-1,'Choose a character']);
   const rig=select('Skeleton',options,first,index=>assign(+index));
   const framing=select('Camera',[
    ...(info.camera?[['scene','From the project']]:[]),['studio','Studio lighting and camera']
   ],previous?.framing==='studio'||!info.camera?'studio':'scene',()=>{});
   head.append(field('Skeleton',rig),field('Camera',framing));
   const selector=select('Bone mapping',[['auto','Automatic'],['studio','Studio rig'],['humanoid','Humanoid']],previous?.preset||'auto',()=>{});
   const presets=field('Skeleton type',selector);
   const save=button('Direct character','Use this skeleton for animation',proceed);
   save.classList.add('commit');
   const search=set(node('input','rig-find'),'Filter bones');search.type='search';search.placeholder='Find a bone…';
   const align=node('div','rig-head');align.append(search,status);
   search.oninput=()=>{
    for(const el of bones.children)el.hidden=!(role(el.dataset.slot)+' '+el.querySelector('select').value).toLowerCase().includes(search.value.trim().toLowerCase());
   };
   fields.append(head,description,presets,align,bones);
   intro.replaceChildren(node('strong','',name||'Blender character'),node('p','rig-note','Direct the movement on a Studio stand-in. The render uses your original mesh, materials and skin weights.'));
   controls.replaceChildren(cancel,save);box.replaceChildren(intro,fields,controls);
   let actual,pairs;
   function assign(index){
    actual=rigs[index];pairs={};bones.replaceChildren();search.value='';description.textContent='';
    if(!actual){status.textContent='Select a skeleton.';save.disabled=true;return;}
    const available=actual.names.filter(n=>!actual.blocked?.includes(n));
    const prior=previous?.armature===actual.armature?previous:null;
    const template=document.createDocumentFragment();
    for(const name of available){const option=node('option','',name);option.value=name;template.append(option);}
    selector.value=prior?.preset||'auto';
    for(const id of roles){
     const box=set(node('select'),role(id)),mandatory=required.includes(id);
     const placeholder=node('option','',mandatory?'Choose a bone':'Optional');placeholder.value='';
     box.append(placeholder,template.cloneNode(true));
     const value=prior?.bones?.[id]??actual.bones?.[id];
     box.value=available.includes(value)?value:'';
     pairs[id]=box;box.onchange=review;
     const line=field(role(id),box);line.dataset.slot=id;
     bones.append(line);
    }
    description.textContent=actual.names.length+' bones · '+(info.camera?'Camera available':'Using Studio camera')+' · '+info.lights+' lights'+(info.truncated?' · Some names omitted':'')+(actual.blocked?.length?' · Some bones are constrained':'');
    if(actual.expressions?.length)description.textContent+=' · Face · '+actual.expressions.join(', ');
    review();
   }
   function review(){
    if(!actual)return;
    const taken=new Map();let missing=0,duplicates=0;
    for(const [key,select] of Object.entries(pairs)){
     const bone=select.value,twin=bone&&taken.get(bone),missingBone=required.includes(key)&&!bone;
     if(missingBone)missing++;
     select.setAttribute('aria-invalid',String(!!twin||missingBone));
     if(twin){twin.setAttribute('aria-invalid','true');duplicates++;}
     if(bone)taken.set(bone,select);
    }
    save.disabled=!!(duplicates||missing);
    status.textContent=duplicates?'Use each bone once':missing?missing+' required':taken.size+' matched';
    status.classList.toggle('attention',save.disabled);
   }
   function proceed(){
    if(!actual||!here())return;
    review();if(save.disabled)return;
    const chosen={preset:selector.value,armature:actual.armature,framing:framing.value,bones:Object.fromEntries(Object.entries(pairs).map(([k,el])=>[k,el.value]))};
    closeModal();onReady(chosen);
   }
   assign(first);
  }
 }
 return {inspect};
})();
