'use strict';
// Owns one WebGL surface while the set editor is visible. No background loop.
const editableSetSurface = (() => {
  function create(o) {
    const T=o.three,canvas=o.canvas;
    let frame=0, closed=false, selected=-1, previous=null, cameraNode=-1, dragging=false, pickStart=null;
    let set, renderer, nav, gizmo, resize, grid, hit, bounds;
    const detach = [];
    function listen(target,type,handler,options) {
      target.addEventListener(type,handler,options);
      detach.push(()=>target.removeEventListener(type,handler,options));
    }
    const orbitCamera=new T.PerspectiveCamera(38,1,.01,1e4);
    orbitCamera.up.set(0,0,1);
    const camera=()=>set.lenses[cameraNode]||orbitCamera;
    const size = new T.Vector2(), pointer = new T.Vector2();
    const ray = new T.Raycaster(), point = new T.Vector3(), radius = new T.Vector3();
    function render(now) {
      frame=0;
      if(closed || !o.visible())return;
      try {
        const again=o.step(now);
        const w=canvas.clientWidth,h=canvas.clientHeight;
        if(!w||!h)return;
        const device=Math.min(window.devicePixelRatio||1,2,Math.sqrt(3840*2160/(w*h)));
        renderer.getSize(size);
        if(size.x!==w||size.y!==h||renderer.getPixelRatio()!==device) {
          renderer.setPixelRatio(device);renderer.setSize(w,h,false);
          orbitCamera.aspect=w/h;orbitCamera.updateProjectionMatrix();
        }
        const c=camera();
        if(c===orbitCamera){
          // Follow the orbit distance. A fixed tiny near plane made close surfaces flicker.
          const near=Math.max(.0001,c.position.distanceTo(nav.target)/500);
          if(Math.abs(c.near-near)>near*.01){c.near=near;c.updateProjectionMatrix();}
        }
        if(c!==orbitCamera && c.isPerspectiveCamera && c.aspect!==w/h) {c.aspect=w/h;c.updateProjectionMatrix();}
        if(bounds.visible)highlight();
        renderer.render(set.world,c);
        if(again)redraw();
      } catch(e) { o.onError(e); }
    }
    function redraw() {
      if(!frame && !closed && o.visible())frame=requestAnimationFrame(render);
    }
    function related(node,root) {
      if(root<0)return true;
      for(let p=node;p&&p!==set.basis;p=p.parent)if(p===set.nodes[root])return true;
      return false;
    }
    function measure(id, box) {
      set.world.updateMatrixWorld(true);box.makeEmpty();
      const active = id===-2;
      let included = null;
      if(active) {
        // Large floors and backdrops can dwarf the actual subject. Start on the
        // performers or tracked props, with Frame all always one click away.
        const visible=set.meshList.filter(m=>set.shown(m.userData.slot));
        const rigs=visible.filter(m=>m.isSkinnedMesh);
        const animated=visible.filter(m=>{
          for(let n=m.parent;n&&n!==set.basis;n=n.parent){
            if(set.index().layers[n.userData.slot][2])return true;
          }
          return false;
        });
        const painted=visible.filter(m=>set.index().view.surfaces[m.userData.order]?.[8]);
        const subjects=rigs.length?rigs:animated.length?animated:painted;
        if(subjects.length)included=new Set(subjects);
      }
      for(const m of set.meshList) {
        if(included&&!included.has(m))continue;
        if(!set.shown(m.userData.slot)||!related(m,id))continue;
        // A click may inspect a deformed mesh. Never scan vertices during playback.
        if(m.isSkinnedMesh){m.skeleton.update();m.computeBoundingBox();}
        const meshBox=m.isSkinnedMesh?m.boundingBox:m.geometry.boundingBox;
        box.union(hit.copy(meshBox).applyMatrix4(m.matrixWorld));
      }
      if(box.isEmpty() && id>=0) {
        set.nodes[id].getWorldPosition(point);
        box.setFromCenterAndSize(point,radius.setScalar(.5));
      }
      if(box.isEmpty())box.setFromCenterAndSize(point.setScalar(0),radius.setScalar(2));
      return box;
    }
    function highlight() {
      const box=bounds.box.makeEmpty();
      for(const m of set.parts[selected]||[]) {
        if(m.isSkinnedMesh)continue;
        box.union(hit.copy(m.geometry.boundingBox).applyMatrix4(m.matrixWorld));
      }
      if(box.isEmpty())bounds.visible=false;
    }
    function frameTarget(i=-1) {
      const box=measure(i,new T.Box3());box.getCenter(point);
      const r=Math.max(.05,box.getSize(radius).length()/2);
      const aspect=Math.max(.15,canvas.clientWidth/Math.max(1,canvas.clientHeight));
      const vf=orbitCamera.fov*Math.PI/360;
      const direction=orbitCamera.position.clone().sub(nav.target);
      if(direction.lengthSq()<1e-6)direction.set(set.rigs.size ? .08 : .38,-1,set.rigs.size ? .075 : .19);
      direction.normalize();
      const right=new T.Vector3().crossVectors(orbitCamera.up,direction);
      if(right.lengthSq()<.0001)right.set(1,0,0);else right.normalize();
      const up=new T.Vector3().crossVectors(direction,right).normalize();
      const extent=v=>.5*(Math.abs(v.x)*radius.x+Math.abs(v.y)*radius.y+Math.abs(v.z)*radius.z);
      const pad=i===-2&&!set.rigs.size ? 1.78 : 1.3;
      const d=Math.max(.12,pad*Math.max(extent(right)/aspect,extent(up))/Math.tan(vf)+extent(direction));
      orbitCamera.far=Math.max(100,d*400);
      orbitCamera.updateProjectionMatrix();
      orbitCamera.position.copy(point).addScaledVector(direction,d);
      nav.target.copy(point);nav.minDistance=Math.max(.001,r*.008);
      nav.maxDistance=Math.max(20,100*d);nav.update();redraw();
    }
    function setCamera(i) {
      cameraNode=set.lenses[i]?i:-1;nav.enabled=cameraNode<0;
      gizmo.camera=camera();
      if(cameraNode>=0){gizmo.detach();bounds.visible=false;}else select(selected,previous);
      redraw();
    }
    function select(i,kind) {
      selected=i;previous=kind;
      gizmo.detach();bounds.visible=false;
      if(cameraNode<0 && set.nodes[i] && set.shown(i) && !o.playing()){
        const mode=({translation:'translate',rotation:'rotate',scale:'scale'})[kind];
        if(mode && o.canTransform(i,kind)){
          gizmo.setMode(mode);gizmo.setSpace(mode==='scale'?'local':'world');
          gizmo.attach(set.nodes[i]);
        }
        bounds.visible=set.parts[i].length>0 && !set.rigs.has(i);
      }
      redraw();
    }
    function snapshot() {
      return {eye:orbitCamera.position.toArray(),target:nav.target.toArray(),camera:cameraNode};
    }
    function park() {
      if(closed)return;
      closed=true;cancelAnimationFrame(frame);frame=0;resize?.disconnect();
      for(const remove of detach.splice(0))remove();
      gizmo?.detach();gizmo?.dispose();nav?.dispose();
      bounds?.dispose();grid?.dispose();set?.dispose();
      renderer?.renderLists?.dispose();renderer?.dispose();
      // The canvas is replaced on resume. Yield this context to the editor.
      renderer?.forceContextLoss?.();
    }
    try {
      set = editableSetView.model(T,o.full);
      if(o.delta)set.update(o.delta);
      if(o.start.scene!=null && set.index().view.roots[o.start.scene])set.scene(o.start.scene);
      set.sample(o.start.seconds||0);
      renderer = new T.WebGLRenderer({canvas,alpha:true,antialias:true,powerPreference:'low-power'});
      renderer.setClearColor(0x111113,0);renderer.toneMapping=T.ACESFilmicToneMapping;
      renderer.toneMappingExposure=1.06;
      hit=new T.Box3();
      bounds=new T.Box3Helper(new T.Box3(),0x98c4fa);bounds.visible=false;
      bounds.material.transparent=true;bounds.material.opacity=.72;bounds.material.depthWrite=false;
      set.world.add(bounds);
      grid=new T.GridHelper(20,40,0x848487,0x77777a);grid.rotation.x=Math.PI/2;
      grid.material.transparent=true;grid.material.opacity=.18;grid.material.depthWrite=false;
      grid.visible=!!o.start.grid;set.world.add(grid);
      gizmo=new T.TransformControls(orbitCamera,canvas);gizmo.setSize(.76);
      set.world.add(gizmo.getHelper());
      nav=new T.OrbitControls(orbitCamera,canvas);nav.enableDamping=false;
      nav.screenSpacePanning=true;nav.zoomToCursor=true;
      listen(nav,'change',redraw);
      listen(nav,'end',()=>{if(!dragging)o.persist();});
      listen(gizmo,'dragging-changed',e=>{dragging=!!e.value;nav.enabled=!dragging&&cameraNode<0;});
      let before=null;
      listen(gizmo,'mouseDown',()=>{
        pickStart=null;o.pause();before=set.read(selected,previous);
      });
      listen(gizmo,'objectChange',()=>{
        if(before)o.change(selected,previous,set.read(selected,previous));
        redraw();
      });
      listen(gizmo,'mouseUp',()=>{
        if(!before)return;
        const v=set.read(selected,previous),original=before;before=null;
        if(v.some((x,i)=>Math.abs(x-original[i])>1e-7))o.commit(selected,previous,v);
      });
      listen(canvas,'pointerdown',e=>{
        if(e.button!==0||gizmo.axis||gizmo.dragging||o.playing()){pickStart=null;return;}
        pickStart=[e.clientX,e.clientY,e.pointerId];
      });
      listen(canvas,'pointercancel',()=>{pickStart=null;});
      listen(canvas,'pointerup',e=>{
        const down=pickStart;pickStart=null;
        if(!down||down[2]!==e.pointerId||dragging||Math.hypot(e.clientX-down[0],e.clientY-down[1])>4)return;
        const r=canvas.getBoundingClientRect();
        pointer.set(((e.clientX-r.left)/r.width)*2-1,1-((e.clientY-r.top)/r.height)*2);
        set.world.updateMatrixWorld(true);
        ray.setFromCamera(pointer,camera());
        const objects=set.meshList.filter(m=>set.shown(m.userData.slot));
        for(const m of objects)if(m.isSkinnedMesh)m.boundingSphere=null;
        const found=ray.intersectObjects(objects,false)[0]?.object?.userData;
        o.pick(found?.slot??-1,found?.primitive||0);
      });
      listen(canvas,'pointermove',e=>{
        if(!gizmo.dragging)return;
        gizmo.setTranslationSnap(e.shiftKey ? .1 : null);gizmo.setRotationSnap(e.shiftKey?Math.PI/12:null);gizmo.setScaleSnap(e.shiftKey ? .1 : null);
      },true);
      listen(canvas,'webglcontextlost',e=>{
        if(closed)return;
        e.preventDefault();o.onError(Error('The graphics device paused. Resume the set to reconnect.'));
      });
      if(o.start.eye && o.start.target){
        orbitCamera.position.fromArray(o.start.eye);nav.target.fromArray(o.start.target);
        const d=orbitCamera.position.distanceTo(nav.target);
        orbitCamera.far=Math.max(10,d*400);
        orbitCamera.updateProjectionMatrix();nav.minDistance=.001;nav.maxDistance=Math.max(20,100*d);nav.update();
      } else frameTarget(-2);
      setCamera(o.start.camera??-1);
      resize=new ResizeObserver(redraw);resize.observe(canvas);redraw();
      return {set,redraw,select,snapshot,dispose:park,setCamera,
        frame:(id=-1)=>{setCamera(-1);frameTarget(id);},
        grid:v=>{grid.visible=!!v;redraw();},moving:()=>dragging,
        stats:()=>({draws:renderer.info.render.calls,triangles:renderer.info.render.triangles,geometry:renderer.info.memory.geometries})};
    } catch(e) {park();throw e;}
  }
  return {create};
})();
if(typeof module!=='undefined'&&module.exports)module.exports=editableSetSurface;
