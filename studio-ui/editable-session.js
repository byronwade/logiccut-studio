'use strict';
// Holds opaque local IDs for this project. No web storage, path input or cross-project cache.
const editableSetSession = (() => {
  const id=s=>typeof s==='string'&&/^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i.test(s);
  const slot=(v,min,max,fallback)=>Number.isInteger(v)&&v>=min&&v<=max?v:fallback;
  const vector=a=>Array.isArray(a)&&a.length===3&&a.every(x=>Number.isFinite(x)&&Math.abs(x)<=1e8);
  const kinds=['translation','rotation','scale','weights','material','lens','light'];
  const changed=()=>Error('The set has changed. Reopen your project’s saved version.');
  function reference(r) {
    if(typeof r==='string')r={document:r};
    if(!id(r?.document) || (r.revision!=null&&!id(r.revision)))return null;
    const copy={document:r.document,clip:slot(r.clip,0,63,0),scene:slot(r.scene,0,63,0),
      node:slot(r.node,-1,4095,-1),primitive:slot(r.primitive,0,8191,0),
      seconds:Number.isFinite(r.seconds)&&r.seconds>=0&&r.seconds<=86400?r.seconds:0,
      camera:slot(r.camera,-1,4095,-1),grid:r.grid===true,
      channel:kinds.includes(r.channel)?r.channel:'translation'};
    if(id(r.revision))copy.revision=r.revision;
    if(vector(r.eye)&&vector(r.target)&&r.eye.some((v,i)=>Math.abs(v-r.target[i])>1e-7)){
      copy.eye=[...r.eye];copy.target=[...r.target];
    }
    return copy;
  }
  function verify(s) {
    if(!id(s?.document)||!id(s.active)||!id(s.generation)||!Array.isArray(s.history)||
       !s.history.length||s.history.length>256||!Array.isArray(s.layers)||!s.layers.length||
       !Array.isArray(s.clips)||s.clips.length>64)throw changed();
    const known=new Set();
    for(const v of s.history){
      if(!id(v?.revision)||known.has(v.revision)||(known.size===0?v.parent!==null:!known.has(v.parent)))throw changed();
      known.add(v.revision);
    }
    if(!known.has(s.active))throw changed();
    return s;
  }
  function create(invoke) {
    let full=null,delta=null,head=null,alive=true,inFlight=null,issue=null;
    const redos=new Map();
    function args(s=head){return {document:s.document,generation:s.generation};}
    async function action(task) {
      if(!alive)throw changed();
      if(inFlight)throw Error('Finish saving this change first.');
      // Start now, so a project switch in the same moment waits for this change.
      const promise=(async()=>task())();
      inFlight=promise;
      try{return await promise;}finally{if(inFlight===promise)inFlight=null;}
    }
    async function call(op,args){
      if(!alive)throw changed();
      const result=await invoke(op,args);
      if(!alive)throw changed();
      return result;
    }
    async function view(s,clip,first) {
      const count=s.clips.length;
      const key=Math.min(slot(clip,0,63,0),Math.max(0,count-1));
      const packet=verify(await call('read_glb_view',{...args(s),clip:key,geometry:first}));
      if(packet.generation!==s.generation||packet.document!==s.document||packet.active!==s.active||
         packet.view?.clip!==key||packet.view?.geometry!==first)throw changed();
      return packet;
    }
    async function open(options={}) {
      return action(async()=>{
        let source,key;
        if(options.document!=null) {
          key=reference(options);if(!key)throw changed();
          source=verify(await call('inspect_glb_set',{document:key.document}));
          if(source.document!==key.document)throw changed();
          if(key.revision && source.active!==key.revision){
            if(!source.history.some(v=>v.revision===key.revision))throw changed();
            // A project copy or stored checkpoint may refer to an older instant.
            // Start a private take for it without checking out the source project's history.
            const original=source.document;
            source=verify(await call('fork_glb_set',{...args(source),revision:key.revision}));
            if(source.document===original)throw changed();
          }
        } else {
          const picked=await call('pick_model',{});
          if(!picked)return null;
          if(picked.format!=='glb'||!id(picked.ticket))throw Error('Choose an embedded GLB for editing. Add other models as a prop.');
          source=verify(await call('open_glb_set',{ticket:picked.ticket}));
        }
        const packet=await view(source,key?.clip||0,true);
        head=source;full=packet;delta=null;issue=null;redos.clear();
        return reference({...key,document:source.document,revision:source.active,clip:packet.view.clip,
          scene:key?.scene??packet.view.scene,seconds:key?.seconds??packet.clips[packet.view.clip]?.[0]??0});
      });
    }
    function stamp(state){
      if(!head)return null;
      return reference({...state,document:head.document,revision:head.active,clip:(delta||full).view.clip});
    }
    const parent=()=>head?.history.find(v=>v.revision===head.active)?.parent||null;
    const onward=()=>head?.history.filter(v=>v.parent===head.active)||[];
    const child=()=>redos.get(head?.active)||onward().at(-1)?.revision||null;
    async function switchTo(actionName,fields,clip){
      return action(async()=>{
        if(!head||issue)throw changed();
        const before=head;
        const next=verify(await call(actionName,{...args(),...fields}));
        if(next.document!==before.document||next.generation===before.generation||
          (fields.revision&&next.active!==fields.revision))throw changed();
        if(next.active===parent())redos.set(next.active,before.active);
        if(actionName==='edit_glb_set')redos.set(before.active,next.active);
        head=next;
        try {
          delta=await view(next,clip,false);return delta;
        } catch(e) {
          issue=true;throw Error('Your change was saved. Reopen this set to refresh its preview.');
        }
      });
    }
    function edit(changes,clip){
      if(!Array.isArray(changes)||!changes.length||changes.length>128)throw Error('Choose one or more controls to change.');
      if(head?.room===0)return continueSet(changes,clip);
      return switchTo('edit_glb_set',{changes},clip);
    }
    // This set's history is full. Continue in a new one from the same version.
    // Projects may still use the old versions, so none are removed.
    async function continueSet(changes,clip){
      await action(async()=>{
        if(!head||issue)throw changed();
        const next=verify(await call('fork_glb_set',{...args(),revision:head.active}));
        if(next.document===head.document)throw changed();
        head=next;redos.clear();
      });
      return switchTo('edit_glb_set',{changes},clip);
    }
    function restore(revision,clip) {
      if(!id(revision)||!head?.history.some(v=>v.revision===revision))throw changed();
      return switchTo('restore_glb_set',{revision},clip);
    }
    async function take(clip) {
      return action(async()=>{
        if(!head||issue)throw changed();
        const packet=await view(head,clip,false);delta=packet;return packet;
      });
    }
    async function save(){
      return action(()=>call('save_glb_copy',args()));
    }
    return {open,edit,restore,take,save,stamp,parent,child,
      busy:()=>!!inFlight,error:()=>issue,flush:()=>inFlight?.then(()=>true,()=>false)||Promise.resolve(true),
      room:()=>head?.room??Infinity,
      head:()=>head,full:()=>full,delta:()=>delta,packet:()=>delta||full,
      dispose(){alive=false;full=delta=head=null;redos.clear();}};
  }
  return {create,reference};
})();
if(typeof module!=='undefined' && module.exports)module.exports=editableSetSession;
