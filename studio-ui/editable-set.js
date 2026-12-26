'use strict';
// An inline 3D editing surface. Project persistence is supplied by the host.
const editableSet = (() => {
  const icons={
    back:'M19 12H5m6-6-6 6 6 6', undo:'M4 11h10a6 6 0 0 1 6 6v2M9 6l-5 5 5 5',
    redo:'M20 11H10a6 6 0 0 0-6 6v2M15 6l5 5-5 5',
    box:'M12 3 3 8v9l9 5 9-5V8L12 3ZM3 8l9 5 9-5m-9 5v9M7.5 5.5l9 5',
    save:'M4 16v4h16v-4M12 4v11m-5-5 5 5 5-5',
    open:'M3 7V5h6l2 2h9v3M3 10h19l-3 9H4l-2-9Z',
    play:'M7 4v16l13-8L7 4Z',pause:'M8 5v14M16 5v14',
    prev:'M6 5v14M18 5l-10 7 10 7V5Z',next:'M18 5v14M6 5l10 7-10 7V5Z',
    grid:'M3 4h18v16H3zM9 4v16m6-16v16M3 12h18',
    fit:'M4 9V4h5m6 0h5v5m0 6v5h-5m-6 0H4v-5M9 12h6m-3-3v6',
    translation:'M3 12h18M12 3v18M9 6l3-3 3 3M6 9l-3 3 3 3m3 3 3 3 3-3m3-9 3 3-3 3',
    rotation:'M20 10a8 8 0 1 0-1 6M20 4v6h-6',
    scale:'M5 14V5h9M9 9h10v10H9Zm0 0 9-6m-4 0h4v4',
    key:'M12 3 3 12l9 9 9-9-9-9ZM9 12h6m-3-3v6',
    material:'M12 21a9 9 0 1 0-9-9c0 5 3 6 6 5a2 2 0 0 1 3 2v2ZM7 12h.1M9 8h.1M14 7h.1M17 11h.1',
    lens:'M4 7h4l2-3h4l2 3h4v12H4zM16 13a4 4 0 1 1-8 0 4 4 0 0 1 8 0Z',
    light:'M8 15a7 7 0 1 1 8 0l-1 2H9l-1-2ZM10 21h4',
    weights:'M4 13h3l2-7 4 12 3-10 2 5h2',
    up:'M12 20V5M5 12l7-7 7 7',close:'M5 5l14 14M19 5 5 19'
  };
  const names={translation:'Move',rotation:'Rotate',scale:'Scale',weights:'Face',material:'Surface',lens:'Lens',light:'Light'};
  const flags={translation:1,rotation:2,scale:4,weights:8};
  const label=(n)=>String(n+1).padStart(2,'0');
  const clamp=(n,lo,hi)=>Math.min(hi,Math.max(lo,n));
  const unit=v=>String(+v.toFixed(4));
  const pathGlyph=(name)=>{
    const ns='http://www.w3.org/2000/svg',svg=document.createElementNS(ns,'svg'),p=document.createElementNS(ns,'path');
    svg.setAttribute('viewBox','0 0 24 24');svg.setAttribute('aria-hidden','true');
    p.setAttribute('d',icons[name]);svg.append(p);return svg;
  };
  function el(cls,tag='div',text) {
    const e=document.createElement(tag);e.className=cls;
    if(text!=null)e.textContent=text;return e;
  }
  function title(e,s){e.title=s;e.setAttribute('aria-label',s);return e;}
  function btn(icon,text,hint,fn,cls='') {
    const b=title(el('es-btn '+cls,'button'),hint);b.type='button';
    if(icon)b.append(pathGlyph(icon));if(text)b.append(el('es-label','span',text));
    b.addEventListener('click',fn);return b;
  }
  function select(hint,fn,cls='') {
    const box=title(el('es-select '+cls,'select'),hint);
    box.onchange=()=>fn(box.value);return box;
  }
  function options(box,choices,value) {
    box.replaceChildren();
    const list=document.createDocumentFragment();
    for(const [id,name] of choices){
      const option=el('','option',name);option.value=String(id);list.append(option);
    }
    box.append(list);box.value=String(value);
  }
  function attach(host){
    const T=host.three;
    const pane=host.pane;
    let session=editableSetSession.create(host.invoke),saved=null,state={},viewer=null;
    let opened=false,disposed=false,suspended=false,hidden=false,busy=false,error=false,playing=false;
    let at=0,base=0,touched=0,waiter=0,changed=false,renderInputs=null,faceIndex=0,revealed=0;
    let held='';
    const actions=[],listen=[],drains=[];
    function settle(){
      if(!busy||disposed)for(const resolve of drains.splice(0))resolve(!disposed);
    }
    function flush(){return busy&&!disposed?new Promise(resolve=>drains.push(resolve)):Promise.resolve(!disposed);}
    const root=el('es-desk','section');root.tabIndex=-1;root.hidden=true;root.setAttribute('aria-label','Edit 3D set');
    const top=el('es-bar es-top'),stage=el('es-stage'),tools=el('es-view-tools'),bottom=el('es-bar es-time');
    const context=el('es-bar es-context'),modes=el('es-modes'),inputs=el('es-inputs');
    const canvasWrap=el('es-image'),readout=el('es-state','span'),notice=el('es-note','div');
    const waiting=el('es-progress'),track=el('es-track'),rail=el('es-ticks'),tip=el('es-tip','p');
    const jump=btn('back','Animation','Back to animation',close,'es-back');
    const openButton=btn('open','Open','Open another GLB set',()=>open());
    const save=btn('save','Save copy','Save an editable GLB copy',saveCopy,'es-save');
    const undo=btn('undo','','Undo the last set change',()=>switchRevision(session.parent()));
    const redo=btn('redo','','Redo the set change',()=>switchRevision(session.child()));
    const revision=select('Version history',id=>switchRevision(id),'es-history');
    const scene=select('Scene',v=>switchScene(+v));
    const layer=select('Selected layer',v=>pick(+v),'es-layer');
    const parent=btn('up','','Select parent layer',()=>pick(index().layers[state.node][0]));
    const lens=select('View camera',v=>{viewer.setCamera(+v);persist();},'es-lens');
    const fit=btn('fit','','Frame selection or scene',frame);
    const grid=btn('grid','','Show floor grid',()=>{
      state.grid=!state.grid;grid.setAttribute('aria-pressed',String(state.grid));viewer.grid(state.grid);persist();
    });
    const take=select('Animation take',v=>loadClip(+v),'es-take');
    const play=btn('play','','Play animation',toggle,'es-play');
    const prev=btn('prev','','Previous key',()=>stepKey(-1));
    const next=btn('next','','Next key',()=>stepKey(1));
    const time=title(el('es-seconds','input'),'Time in seconds');
    const scrub=title(el('es-slider','input'),'Animation playhead');
    const key=btn('key','Key','Add or update a key at this time',insertKey,'es-key');
    const dismiss=btn('close','','Clear selection',()=>pick(-1));
    const retry=btn('open','Resume','Reconnect this preview',()=>restore());
    retry.hidden=true;tip.textContent='Select a layer to edit · Drag to orbit';
    time.type='number';time.min='0';time.max='86400';time.step='any';
    scrub.type='range';scrub.min='0';scrub.step='any';
    scrub.oninput=()=>seek(scrub.valueAsNumber);scrub.onchange=persist;
    time.onchange=()=>{if(Number.isFinite(time.valueAsNumber))seek(time.valueAsNumber);clock(true);persist();};
    notice.setAttribute('role','status');notice.hidden=true;readout.setAttribute('aria-live','polite');
    waiting.hidden=true;waiting.setAttribute('aria-hidden','true');rail.setAttribute('aria-hidden','true');
    const heading=el('es-heading');heading.append(pathGlyph('box'),el('','span','3D set'));
    const version=el('es-versions');version.append(undo,redo,revision);
    top.append(jump,heading,version,readout,openButton,save);
    tools.append(scene,layer,parent,el('es-gap'),lens,grid,fit);
    stage.append(canvasWrap,tools,tip,notice,retry,waiting);
    context.append(modes,inputs,key,dismiss);context.hidden=true;
    track.append(scrub,rail);bottom.append(take,prev,play,next,track,time,el('es-suffix','span','s'));
    actions.push(openButton,save,undo,redo,scene,revision,layer,parent,lens,grid,fit,take,play,prev,next,time,scrub,key,dismiss);
    root.append(top,stage,context,bottom);pane.append(root);
    const index=()=>session.packet();
    const active=()=>opened&&!disposed;
    const visible=()=>active()&&!suspended&&!hidden&&!document.hidden&&!!host.active()&&root.isConnected;
    const model=()=>viewer?.set;
    const maxTime=()=>Math.max(1,index().clips[state.clip]?.[1]||0,state.seconds);
    const selectedTrack=()=>state.node>=0&&flags[state.channel]?model()?.track(state.node,state.channel):null;
    const changedValue=(i,path,v)=>({node:i,path,value:v});
    function remember(value){
      if(!value||disposed)return;
      saved=value;
      try{host.remember?.(value.document,structuredClone(value));}catch{message('The set is safe locally. Save the project again to keep this link.',true);}
    }
    function persist(){
      if(!opened||disposed||!session.head())return;
      if(viewer)Object.assign(state,viewer.snapshot(),{scene:model().sceneNumber()});
      remember(session.stamp(state));
    }
    function serialize(){return editableSetSession.reference(saved);}
    function seed(){
      try{const initial=host.recall?.();if(initial&&typeof initial.then!=='function')saved=editableSetSession.reference(initial);}
      catch{/* A missing project link leaves the native picker available. */}
    }
    seed();
    function message(text,bad=false){
      clearTimeout(waiter);notice.classList.toggle('bad',bad);notice.textContent=text||'';notice.hidden=!text;
      if(text&&!bad)waiter=setTimeout(()=>{notice.hidden=true;},2600);
    }
    function failed(e){
      const t=typeof e==='string'?e:e?.message;
      const safe=typeof t==='string'&&t.length<=166&&!/[:\\/{}<>]/.test(t)?t:'Studio couldn’t open this view. Choose a smaller self-contained GLB.';
      if(active())message(safe,true);else host.info(safe,true);
    }
    function flagsFor(i){return index()?.layers[i]||[];}
    const labels=[];
    function role(i){return labels[i]||'Layer '+label(i);}
    function layers(){
      const children=new Map(),choices=[[-1,'All layers']],counts=new Map();
      labels.length=0;
      index().layers.forEach(([p,r,,w],i)=>{
        if(!children.has(p))children.set(p,[]);
        children.get(p).push(i);
        const name=(r&8)?'Camera':(r&16)?'Light':(r&2)?'Joint':w?'Face':(r&4)?'Rigged mesh':(r&1)?'Mesh':'Group';
        const order=counts.get(name)||0;
        labels[i]=name+' '+label(order);counts.set(name,order+1);
      });
      function tree(i,depth){
        choices.push([i,(depth?'  '.repeat(Math.min(depth,5))+'↳ ':'')+role(i)]);
        for(const c of children.get(i)||[])tree(c,depth+1);
      }
      for(const i of index().view.roots[state.scene])tree(i,0);
      options(layer,choices,state.node);
      const cams=model().lenses.flatMap((n,i)=>n&&model().shown(i)?[[i,role(i)]]:[]);
      options(lens,[[-1,'Orbit'],...cams],viewer.snapshot().camera);lens.hidden=!cams.length;
    }
    // Saving disables and rebuilds controls. Keep the keyboard where it was.
    function keepFocus(){
      const now=document.activeElement;
      if(now===root||!root.contains(now))return;
      held=now.getAttribute('aria-label')||'';
      root.focus({preventScroll:true});
    }
    function returnFocus(){
      if(held&&document.activeElement===root){
        const same=[...root.querySelectorAll('button,input,select,canvas')].find(n=>
          n.getAttribute('aria-label')===held&&!n.disabled&&n.getClientRects().length);
        same?.focus({preventScroll:true});
      }
      held='';
    }
    function lock(v,word=''){
      if(v)keepFocus();
      busy=v;root.setAttribute('aria-busy',String(v));waiting.hidden=!v;
      for(const b of actions)b.disabled=v||!viewer;
      if(!v){
        openButton.disabled=false;save.disabled=!session.head();
      }
      inputs.inert=modes.inert=v;
      readout.textContent=v?word:'';
      if(!v&&viewer){
        const x=index();
        undo.disabled=!session.parent();redo.disabled=!session.child();
        revision.disabled=x.history.length<2;
        readout.textContent=x.counts.meshes+' meshes';
        if(selectedTrack()?.mode===3)readout.textContent='Cubic keys · read only';
        key.disabled=!canKey(state.node,state.channel);
        play.disabled=!x.view.tracks.length;
        prev.disabled=next.disabled=!selectedTrack()?.clock?.length;
        if(!x.view.tracks.length){prev.disabled=true;next.disabled=true;}
        if(x.view.surfaces.some(s=>s[8]) && state.channel==='material')readout.textContent='Color preview';
        take.disabled=x.clips.length<=1;
        viewer.select(state.node,state.channel);
      }
      jump.disabled=v;if(!v)returnFocus();settle();
    }
    function clock(force=false){
      const sec=state.seconds;
      if(force||performance.now()-touched>50){
        scrub.max=String(maxTime());scrub.value=String(sec);
        scrub.setAttribute('aria-valuetext',unit(sec)+' seconds');
        if(force||document.activeElement!==time)time.value=unit(sec);
        touched=performance.now();
      }
      if(renderInputs&&(force||!playing))renderInputs();
    }
    function tickMarks(){
      rail.replaceChildren();
      const keys=selectedTrack()?.clock||[];const d=maxTime();
      const marks=document.createDocumentFragment(),stride=Math.max(1,Math.ceil(keys.length/240));
      for(let i=0;i<keys.length;i+=stride){
        const mark=el('es-tick','i');mark.style.left=100*keys[i]/d+'%';marks.append(mark);
      }
      rail.append(marks);
    }
    function seek(t){
      if(!viewer||busy||!Number.isFinite(t))return;
      pause();state.seconds=clamp(t,0,86400);
      model().sample(state.seconds);viewer.redraw();clock(true);
      if(+scrub.max!==revealed){tickMarks();revealed=+scrub.max;}
    }
    function stepKey(d){
      const keys=selectedTrack()?.clock;if(!keys?.length)return;
      let lo=0,hi=keys.length;
      const sec=state.seconds+d*1e-7;
      while(lo<hi){const mid=(lo+hi)>>>1;if(keys[mid]<=sec)lo=mid+1;else hi=mid;}
      seek(keys[clamp(d>0?lo:lo-1,0,keys.length-1)]);persist();
    }

    function step(now){
      if(!playing)return false;
      if(!at)at=now;
      const span=index().clips[state.clip]||[0,1];
      const low=span[0],length=Math.max(.1,span[1]-low);
      state.seconds=low+((base+Math.max(0,now-at)/1000-low)%length+length)%length;
      model().sample(state.seconds);clock(false);return true;
    }
    function pause(){
      if(!playing)return;
      playing=false;at=0;
      play.replaceChildren(pathGlyph('play'));title(play,'Play animation');
      if(viewer){viewer.select(state.node,state.channel);clock(true);persist();}
    }
    function toggle(){
      if(!viewer||busy||play.disabled)return;
      if(playing){pause();return;}
      const span=index().clips[state.clip];
      if(!span||span[1]<=span[0])return;
      if(state.seconds>=span[1]||state.seconds<span[0])state.seconds=span[0];
      playing=true;at=0;base=state.seconds;play.replaceChildren(pathGlyph('pause'));
      title(play,'Pause animation');viewer.select(state.node,state.channel);viewer.redraw();
    }
    function canKey(i,path){
      if(i<0||!flags[path]||!viewer)return false;
      const [,role,,morphs]=flagsFor(i);
      if((role&32)||((role&4)&&path!=='weights')||(path==='weights'&&!morphs))return false;
      const stream=model().track(i,path);
      return !stream||(stream.mode!==3&&stream.clock.length<=120000&&stream.clock.length*(path==='weights'?morphs:1)<500000);
    }
    function canTransform(i,path){return !busy&&!playing&&path!=='weights'&&canKey(i,path);}
    function asChange(i,path,value,force=false){
      const entry=changedValue(i,path,value);
      const [,r,animated]=flagsFor(i);
      if(force||(r&2)||path==='weights'||(animated&flags[path])){
        return {...entry,kind:'key',clip:state.clip,seconds:state.seconds};
      }
      return {...entry,kind:'transform'};
    }
    function move(i,path,value,write){
      if(!canKey(i,path))return;
      const change=asChange(i,path,value);
      if(write)commit([change]);
      else {changed=true;if(renderInputs)renderInputs();}
    }
    function insertKey(){
      const i=state.node,k=state.channel;
      if(!canKey(i,k))return;
      pause();commit([asChange(i,k,model().read(i,k),true)]);
    }
    function preview(change){
      if(busy||!viewer)return;
      pause();changed=true;model().preview(change);viewer.redraw();
    }
    function cancel(){
      if(!viewer||!changed||busy)return;
      changed=false;model().update(index());model().sample(state.seconds);
      controls();viewer.redraw();
    }
    function coordinates(path,i){
      const arr=model().read(i,path);
      if(path!=='rotation')return arr;
      const e=new T.Euler().setFromQuaternion(new T.Quaternion().fromArray(arr),'XYZ');
      return [e.x,e.y,e.z].map(v=>v*180/Math.PI);
    }
    function fromValues(path,v){
      if(path!=='rotation')return v;
      return new T.Quaternion().setFromEuler(new T.Euler(...v.map(x=>x*Math.PI/180),'XYZ')).normalize().toArray();
    }
    function group(text,control,cls=''){
      const l=el('es-pair '+cls,'label');
      l.append(el('','span',text),control);inputs.append(l);return control;
    }
    function field(name,hint,min,max,value,onEdit,range=false){
      const input=title(el('es-number','input'),hint);
      input.type=range?'range':'number';input.min=String(min);input.max=String(max);input.step=range?'.001':'any';
      input.value=unit(value);input.inputMode='decimal';input.autocomplete='off';
      const update=final=>{
        let v=input.valueAsNumber;
        if(!Number.isFinite(v)){if(final){cancel();if(renderInputs)renderInputs();}return;}
        v=clamp(v,min,max);if(final)input.value=unit(v);
        onEdit(v,final);
      };
      input.oninput=()=>update(false);input.onchange=()=>update(true);
      return group(name,input,range?'es-meter':'');
    }
    function color(name,initial,edit){
      const entry=title(el('es-color','input'),name);entry.type='color';
      entry.value='#'+new T.Color().fromArray(initial).getHexString();
      entry.oninput=()=>edit(new T.Color(entry.value).toArray(),false);
      entry.onchange=()=>edit(new T.Color(entry.value).toArray(),true);
      group(name,entry);return entry;
    }
    function editable(i,k){
      const [,mask,,morphs,parts]=flagsFor(i);
      if(k==='material')return parts>0;
      if(k==='light')return !!(mask&16);
      if(k==='lens')return model()?.lenses[i]?.isPerspectiveCamera;
      if(k==='weights')return morphs>0&&!(mask&32);
      return !(mask&32)&&!(mask&4);
    }
    function controls(){
      const i=state.node;
      const [,mask,,morphs,parts]=flagsFor(i);
      const inside=context.contains(document.activeElement);if(inside)keepFocus();
      renderInputs=null;inputs.replaceChildren();modes.replaceChildren();
      context.hidden=i<0;tip.hidden=i>=0;
      parent.hidden=i<0||flagsFor(i)[0]<0;
      layer.value=String(i);
      if(i<0){viewer.select(-1);tickMarks();return;}
      const possible=Object.keys(names).filter(k=>editable(i,k));
      if(!possible.includes(state.channel))state.channel=possible[0]||'';
      const k=state.channel;
      for(const name of possible){
        const hint=names[name];
        const action=btn(name,hint,hint+' controls',()=>{
          if(k===name)return;
          pause();state.channel=name;controls();lock(false);persist();
        },'es-mode');
        action.setAttribute('aria-pressed',String(k===name));modes.append(action);
      }
      key.hidden=!flags[k];key.disabled=!canKey(i,k);
      if(!k)inputs.append(el('es-readonly','span','This layer has a fixed transform.'));
      else if(flags[k]&&!canKey(i,k))inputs.append(el('es-readonly','span','These source curves are read only.'));
      else if(k==='material'){
        state.primitive=clamp(state.primitive,0,parts-1);
        if(parts>1){
          const choose=select('Surface to edit',v=>{state.primitive=+v;controls();persist();});
          options(choose,Array.from({length:parts},(_,j)=>[j,'Part '+label(j)]),state.primitive);inputs.append(choose);
        }
        const initial=model().material(i,state.primitive);
        const patch=(obj,final)=>{
          const next={...initial,...obj};
          if(final)commit([next]);else preview(next);
        };
        color('Color',initial.rgba,(v,f)=>patch({rgba:[...v,initial.rgba[3]]},f));
        field('Rough','Surface roughness',0,1,initial.roughness,(v,f)=>patch({roughness:v},f),true);
        field('Metal','Metallic finish',0,1,initial.metallic,(v,f)=>patch({metallic:v},f),true);
      }else if(k==='lens'){
        const cam=model().lenses[i];
        field('Vertical field','Vertical field of view in degrees',1,179,cam.fov,(value,f)=>{
          const op={kind:'lens',node:i,vertical_fov:value};
          if(f)commit([op]);else preview(op);
        });
        const look=btn('lens','Look through','View through camera',()=>{
          const id=viewer.snapshot().camera===i?-1:i;
          lens.value=String(id);viewer.setCamera(id);persist();
        });
        inputs.append(look);
      }else if(k==='light'){
        const lamp=model().lighting[i];
        const start={kind:'light',node:i,rgb:lamp.color.toArray(),intensity:lamp.intensity};
        const change=(obj,f)=>{const op={...start,...obj};if(f)commit([op]);else preview(op);};
        color('Color',start.rgb,(rgb,f)=>change({rgb},f));
        field('Intensity','Light intensity',0,1e7,lamp.intensity,(v,f)=>change({intensity:v},f));
      }else if(k==='weights'){
        faceIndex=clamp(faceIndex,0,morphs-1);
        const who=select('Morph target',id=>{faceIndex=+id;controls();});
        options(who,Array.from({length:morphs},(_,j)=>[j,'Target '+label(j)]),faceIndex);
        inputs.append(who);
        const w=model().read(i,k);
        const slider=field('Weight','Morph weight',Math.min(-1,w[faceIndex]),Math.max(1,w[faceIndex]),w[faceIndex],(v,final)=>{
          const updated=model().read(i,k);updated[faceIndex]=v;
          const op=asChange(i,k,updated);if(final)commit([op]);else preview(op);
        },true);
        renderInputs=()=>{if(document.activeElement!==slider)slider.value=unit(model().read(i,k)[faceIndex]);};
      }else{
        const axes=coordinates(k,i);
        const fields=axes.map((v,j)=>{
          const acc=({translation:[-10000,10000],scale:[.0001,1000],rotation:[-3600,3600]})[k];
          const axis='XYZ'[j];
          const hint=({translation:'Position in meters',rotation:'Angle in degrees',scale:'Scale'})[k];
          return field(axis,axis+' '+hint,...acc,v,(value,f)=>{
            const updated=coordinates(k,i);updated[j]=value;
            const op=asChange(i,k,fromValues(k,updated));if(f)commit([op]);else preview(op);
          });
        });
        renderInputs=()=>{
          const v=coordinates(k,i);fields.forEach((f,j)=>{if(f!==document.activeElement)f.value=unit(v[j]);});
        };
        if(mask&2)key.title='Joint changes are keyed at the playhead';
      }
      viewer.select(i,k);tickMarks();
      if(inside&&!busy)returnFocus();
    }

    function frame(){
      if(!viewer||busy)return;
      viewer.frame(state.node);lens.value='-1';persist();
    }
    function pick(i,primitive=0) {
      if(!viewer||busy)return;
      pause();state.node=i>=0&&model().shown(i)?i:-1;state.primitive=primitive;
      const [,r,,w]=flagsFor(state.node);
      state.channel=r&8?'lens':r&16?'light':r&4?w?'weights':'material':r&2?'rotation':'translation';
      controls();lock(false);persist();
    }
    function switchScene(i){
      if(!viewer||busy||!index().view.roots[i])return;
      pause();state.scene=i;model().scene(i);layers();pick(-1);frame();
    }
    function sync(){
      const data=index();
      if(!viewer||!data)return;
      const roots=data.view.roots;
      if(!roots[state.scene])state.scene=data.view.scene;
      scene.hidden=roots.length<2;options(scene,roots.map((_,i)=>[i,'Scene '+label(i)]),state.scene);
      model().scene(state.scene);model().sample(state.seconds);
      if(!model().nodes[state.node]||!model().shown(state.node))state.node=-1;
      if(!model().lenses[state.camera]||!model().shown(state.camera))state.camera=-1;
      viewer.setCamera(state.camera);state.clip=data.view.clip;
      options(revision,data.history.map((v,i)=>[v.revision,'Version '+(i+1)]).reverse(),data.active);
      options(take,data.clips.length?data.clips.map((_,i)=>[i,'Take '+label(i)]):[[0,'New take']],state.clip);
      grid.setAttribute('aria-pressed',String(state.grid));
      layers();controls();clock(true);viewer.redraw();
      revealed=+scrub.max;
    }
    function activate(){
      if(!visible()||viewer||!index())return;
      retry.hidden=true;error=false;
      const canvas=title(el('es-canvas','canvas'),'3D picture. Click a layer, drag to orbit or scroll to zoom.');
      canvas.tabIndex=0;canvasWrap.replaceChildren(canvas);
      try{
        viewer=editableSetSurface.create({canvas,three:T,full:session.full(),delta:session.delta(),start:state,
          visible,step,pick,pause,persist,canTransform,playing:()=>playing,
          change:(i,k,v)=>move(i,k,v,false),commit:(i,k,v)=>move(i,k,v,true),
          onError:graphicsError});
        sync();lock(busy);viewer.redraw();persist();
      }catch(e){graphicsError(e);}
    }
    function graphicsError(e){
      pause();park();error=true;retry.hidden=false;lock(true);jump.disabled=false;openButton.disabled=false;
      save.disabled=!session.head();waiting.hidden=true;readout.textContent='';
      busy=false;root.setAttribute('aria-busy','false');settle();failed(e);
    }
    function park(){
      if(!viewer)return;
      pause();persist();viewer.dispose();viewer=null;canvasWrap.replaceChildren();renderInputs=null;
    }
    async function revise(word,job,clipChanged=false){
      if(busy||!viewer||disposed)return;
      pause();persist();lock(true,word);message('');
      try {
        const result=await job();
        if(disposed||!active())return;
        if(clipChanged)state.seconds=result.clips[result.view.clip]?.[0]??0;
        state.clip=result.view.clip;changed=false;
        if(viewer){model().update(result);sync();}persist();
      }catch(e){
        if(disposed)return;
        changed=false;
        if(session.error()){persist();graphicsError(e);return;}
        if(viewer){model().update(index());sync();}
        failed(e);
      }finally{if(!disposed&&!error)lock(false);}
    }
    async function commit(changes){
      const before=session.head()?.document;
      await revise('Saving…',()=>session.edit(changes,state.clip));
      if(disposed||error||!notice.hidden)return;
      const left=session.room();
      if(before&&session.head()?.document!==before)message('Undo starts again from here. Earlier versions stay on this PC.');
      else if(left<=3)message(left?left+(left===1?' more change':' more changes')+' before undo starts again.':'Undo starts again with your next change.');
    }
    function switchRevision(id){
      if(!id||id===session.head()?.active)return;
      return revise('Restoring…',()=>session.restore(id,state.clip));
    }
    function loadClip(clip){return revise('Loading…',()=>session.take(clip),true);}
    async function saveCopy(){
      if(busy||disposed||!session.head())return;
      pause();persist();lock(true,'Saving…');
      try{
        const result=await session.save();
        if(!disposed&&result?.saved)message('Saved an editable GLB copy');
      }catch(e){if(!disposed)failed(e);}
      finally{if(!disposed)lock(false);}
    }
    async function open(opts={}){
      if(!host.active()||disposed||busy)return false;
      host.pause();pause();persist();
      const first=!opened;
      if(!first)lock(true,'Opening…');else busy=true;
      try{
        const next=await session.open(opts);
        if(!next||disposed)return false;
        if(viewer){viewer.dispose();viewer=null;}
        state=next;changed=false;faceIndex=0;opened=true;error=false;
        pane.classList.add('es-active');root.hidden=false;
        suspended=!host.active();hidden=false;busy=false;message('');
        activate();
        if(viewer){
          persist();root.focus({preventScroll:true});
          if(opts.document&&opts.document!==next.document)message('Your project’s saved version opened as an independent copy.');
          else if(index().view.surfaces.some(s=>s[8]))message('Preview shows surface colors. Embedded textures stay in the saved file.');
          else if(index().view.lamps.length>8)message('Preview uses the first eight lights. Your file keeps every light.');
        }
        return true;
      }catch(e){if(!disposed)failed(e);return false;}
      finally{if(!disposed){busy=false;if(active())lock(false);else settle();}}
    }
    function suspend(){
      if(!active())return;
      suspended=true;park();
    }
    function restore(data){
      if(disposed)return;
      if(arguments.length&&data!==undefined){saved=editableSetSession.reference(data);return;}
      if(!opened)return;
      if(session.error())return open(session.stamp(state));
      suspended=false;hidden=false;message('');activate();
    }
    function close(){
      if(disposed||busy||!opened)return;
      park();opened=false;error=false;root.hidden=true;pane.classList.remove('es-active');
      clearTimeout(waiter);session.dispose();session=editableSetSession.create(host.invoke);
      pane.focus({preventScroll:true});host.draw();
    }
    function button(){
      const b=btn('box','Edit GLB…','Open a GLB with editable layers, materials and animation',async()=>{
        if(busy)return;
        b.disabled=true;
        try{
          const previous=editableSetSession.reference(await host.recall?.())||serialize();
          if(previous)await open(previous);else await open();
        }catch(e){failed(e);}finally{if(b.isConnected)b.disabled=false;}
      },'es-launch');
      const prior=serialize();
      if(prior){
        b.querySelector('.es-label').textContent='Resume 3D set';
        title(b,'Reopen this project’s editable GLB');
        const entry=el('es-entry');
        entry.append(b,btn('open','','Open a different GLB',()=>open(),'es-other'));
        return entry;
      }
      return b;
    }
    function dispose(){
      if(disposed)return;
      park();disposed=true;opened=false;session.dispose();settle();
      pane.classList.remove('es-active');root.remove();clearTimeout(waiter);
      for(const off of listen.splice(0))off();
    }
    function keyboard(e){
      if(!active()||!root.contains(e.target)||e.defaultPrevented||e.isComposing)return;
      if(e.key==='Tab'&&inputs.contains(e.target)){
        // Leaving a field can save it, which disables the row. Continue there afterwards.
        const fields=[...inputs.querySelectorAll('input,select,button')].filter(n=>n.getClientRects().length);
        const next=fields[fields.indexOf(e.target)+(e.shiftKey?-1:1)]?.getAttribute('aria-label');
        if(next){e.preventDefault();held=next;root.focus({preventScroll:true});if(!busy)returnFocus();}
        return;
      }
      if(e.key==='Escape'){
        e.stopPropagation();e.preventDefault();
        if(changed)cancel();else if(playing)pause();else if(state.node>=0)pick(-1);else close();
        return;
      }
      if(e.target.closest('input,select,textarea,[contenteditable=true]')){
        if(e.key==='Enter'&&e.target.matches('input[type=number]')){e.preventDefault();root.focus({preventScroll:true});}
        return;
      }
      const code=e.key.toLowerCase();
      const command=e.ctrlKey||e.metaKey;
      let fn=null;
      if(command&&code==='z')fn=()=>switchRevision(e.shiftKey?session.child():session.parent());
      else if(command&&code==='y')fn=()=>switchRevision(session.child());
      else if(!command&&!e.altKey){
        if(code===' '&&!e.target.closest('button')&&!e.repeat)fn=toggle;
        if(code==='f')fn=frame;
        if(code==='arrowleft')fn=()=>stepKey(-1);
        if(code==='arrowright')fn=()=>stepKey(1);
        if(code==='k')fn=insertKey;
      }
      if(fn){e.preventDefault();e.stopPropagation();if(!busy)fn();}
    }
    function watch(node,event,callback,opts){
      node.addEventListener(event,callback,opts);listen.push(()=>node.removeEventListener(event,callback,opts));
    }
    watch(root,'keydown',keyboard,true);
    watch(document,'visibilitychange',()=>{if(!active())return;if(document.hidden)park();else activate();});
    watch(window,'pagehide',()=>{if(active())park();});
    if(typeof IntersectionObserver!=='undefined'){
      const observer=new IntersectionObserver(entries=>{
        if(!active()||suspended)return;
        const entry=entries.at(-1);
        if(entry?.isIntersecting){hidden=false;activate();}
        else if(!root.getClientRects().length){hidden=true;park();}
      });
      observer.observe(root);listen.push(()=>observer.disconnect());
    }
    return {button,open,active,toggle,pause,suspend,restore,close,dispose,serialize,
      flush,busy:()=>busy,stats:()=>viewer?.stats()||null};
  }
  return {attach};
})();
