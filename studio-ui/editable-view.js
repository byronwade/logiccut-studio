'use strict';
// Uses only packaged Three.js symbols. No loader, URL, source paths or user code.
const editableSetView = (() => {
  const slots = ['translation', 'rotation', 'scale', 'weights'];
  const good = condition => { if (!condition) throw Error('This set needs a smaller or compatible preview.'); };
  const numberArray = a => Array.isArray(a) && a.every(x => Number.isFinite(x) && Math.abs(x) <= 1e8);
  function streams(view) {
    good(view?.version === 1 && typeof view.data === 'string' && view.data.length <= 22369624);
    const bytes = Uint8Array.fromBase64 ? Uint8Array.fromBase64(view.data) :
      Uint8Array.from(atob(view.data), ch => ch.charCodeAt(0));
    good(bytes.length % 4 === 0 && bytes.length <= 16777216 && view.ranges.length <= 16384);
    const all = new Float32Array(bytes.buffer, bytes.byteOffset, bytes.length / 4);
    for (let i = 0; i < all.length; ++i) good(Number.isFinite(all[i]) && Math.abs(all[i]) <= 1e8);
    let cursor = 0;
    for (const [start, count, width] of view.ranges) {
      good(cursor === start && Number.isInteger(count) && count > 0 && [1, 3, 4, 16].includes(width));
      cursor += count * width;
    }
    good(cursor === all.length);
    return (id, size) => {
      const [start, count, width] = view.ranges[id] || [];
      good(count && (!size || size === width));
      return all.subarray(start, start + count * width);
    };
  }

  function studio(path, v) {
    if (path === 'weights') return Array.from(v);
    const [x,y,z,w] = v;
    if (path === 'rotation') return [x, -z, y, w];
    return [x, path === 'scale' ? z : -z, y];
  }
  function local(path, v) {
    if (path === 'weights') return Array.from(v);
    const [x,y,z,w] = v;
    if (path === 'rotation') return [x, z, -y, w];
    return [x, z, path === 'scale' ? y : -y];
  }

  function sampler(T, mode, clock, values, channel, count) {
    const width = channel === 8 ? count : channel === 2 ? 4 : 3;
    const stride = mode === 3 ? 3 * width : width;
    const offset = mode === 3 ? width : 0;
    good([1,2,4,8].includes(channel) && [1,2,3].includes(mode) && width >= 1 && width <= 64);
    good(clock.length && values.length === stride * clock.length);
    let old = -1;
    for (const t of clock) { good(t >= 0 && t <= 86400 && t > old); old = t; }
    let prev = 0;
    const out = new Float32Array(width);
    function at(sec) {
      let a = prev;
      if (sec <= clock[0]) a = 0;
      else if (sec >= old) a = clock.length - 1;
      else if (sec < clock[a] || sec >= clock[a+1]) {
        if (sec >= clock[a+1] && sec < clock[a+2]) ++a;
        else {
          let lo = 0, hi = clock.length;
          while (lo+1 < hi) {
            const mid = (lo+hi) >>> 1;
            if (clock[mid] <= sec) lo = mid;
            else hi = mid;
          }
          a = lo;
        }
      }
      prev = a;
      const from = a * stride + offset, to = from + stride;
      if (mode === 2 || a === clock.length-1 || sec <= clock[a]) {
        for (let j=0;j<width;++j) out[j]=values[from+j];
      } else {
        const span = clock[a+1] - clock[a], u = (sec-clock[a])/span;
        if (mode === 3) {
          const s=u*u, c=s*u, h0=2*c-3*s+1, h1=(c-2*s+u)*span, h2=3*s-2*c, h3=(c-s)*span;
          for (let j=0;j<width;++j) out[j]=h0*values[from+j]+h1*values[from+width+j]+h2*values[to+j]+h3*values[to-width+j];
        } else if (channel === 2) {
          T.Quaternion.slerpFlat(out,0,values,from,values,to,u);
        } else {
          for (let j=0;j<width;++j) out[j]=values[from+j]+(values[to+j]-values[from+j])*u;
        }
      }
      if (channel === 2) {
        const length = Math.hypot(...out);
        if (length > 1e-9) for (let j=0;j<4;++j) out[j] /= length;
        else { out[0]=out[1]=out[2]=0; out[3]=1; }
      }
      return out;
    }
    return {mode, clock, channel, width, at};
  }

  function model(T, initial) {
    const src = initial.view, layers = initial.layers;
    good(src?.geometry && layers.length > 0 && layers.length <= 4096 && src.poses.length === layers.length);
    const raw = streams(src);
    const world = new T.Scene(), basis = new T.Group();
    world.add(basis); basis.rotation.x=Math.PI/2;
    const geometries = [], materials = [], rigs = new Map(), meshList = [], lighting = [], lenses = [];
    const nodes = layers.map(([parent, mask], i) => {
      good(Number.isInteger(parent) && parent >= -1 && parent < layers.length && parent !== i);
      const n=(mask & 2) ? new T.Bone() : new T.Group();
      n.userData.slot = i;
      return n;
    });
    const parts = nodes.map(()=>[]), tracks = new Map(), weights=nodes.map(()=>[]);
    let current, sampled = [], sceneNo=src.scene, disposed=false;
    function orphanCheck(i) {
      let parent = i, d=0;
      while (parent >= 0) {
        good(layers[parent] && ++d <= 97);
        parent = layers[parent][0];
      }
    }
    function pose(n, v) {
      good(numberArray(v) && (v.length === 10 || v.length === 16));
      n.matrixAutoUpdate = v.length !== 16;
      if (!n.matrixAutoUpdate) {
        n.matrix.fromArray(v);
        n.matrixWorldNeedsUpdate=true;
      } else {
        n.position.fromArray(v);
        n.quaternion.fromArray(v,3).normalize();
        n.scale.fromArray(v,7);
      }
    }
    function set(i, flag, v) {
      const n=nodes[i];
      if (flag===1) n.position.fromArray(v);
      if (flag===2) n.quaternion.fromArray(v).normalize();
      if (flag===4) n.scale.fromArray(v);
      if (flag===8) {
        const w=weights[i];
        for(let j=0;j<v.length;j++)w[j]=v[j];
        for(const mesh of parts[i]) {
          const f=mesh.morphTargetInfluences;
          if(f) for(let j=0;j<v.length;j++) f[j]=v[j];
        }
      }
    }
    function read(i,path) {
      const n=nodes[i];
      if(path==='weights') return [...weights[i]];
      const prop=path==='translation'?'position':path==='rotation'?'quaternion':'scale';
      return studio(path,n[prop].toArray());
    }
    function scene(k) {
      good(Number.isInteger(k) && src.roots[k]);
      sceneNo=k;
      const roots = new Set(src.roots[k]);
      for(const n of basis.children) n.visible=roots.has(n.userData.slot);
    }
    function shown(i) {
      for(let n=nodes[i];n && n!==basis;n=n.parent) if(!n.visible)return false;
      return true;
    }
    function surface(m,s) {
      good(m && numberArray(s) && s.length===17);
      m.color.fromArray(s,2);
      if(m.isMeshStandardMaterial){
        m.roughness=s[6];m.metalness=s[7];m.emissive.fromArray(s,9);m.emissiveIntensity=s[12];
      }
      m.opacity=s[13] ? s[5] : 1;
      m.transparent = s[13]===2;
      m.depthWrite=!m.transparent;
      m.alphaTest=s[13]===1?s[14]:0;
      m.side=s[15]?T.DoubleSide:T.FrontSide;
    }
    function changeLight(light,v) {
      light.color.fromArray(v,2);light.intensity=v[5];
      if(light.isPointLight || light.isSpotLight) light.distance=v[6];
      if(light.isSpotLight){ light.angle=v[7];light.penumbra=1-v[8]/v[7]; }
    }
    function dispose(){
      if(disposed)return;
      disposed=true;
      for(const g of geometries)g.dispose();
      for(const m of materials)m.dispose();
      for(const s of rigs.values())s.dispose();
      for(const l of lighting)l?.dispose();
      world.clear();
    }

    function update(index) {
      const v=index.view;
      good(v?.version === 1 && v.poses.length===nodes.length && v.surfaces.length===materials.length);
      good(index.layers.every((row,i)=>row[0]===layers[i][0] && row[1]===layers[i][1] && row[3]===layers[i][3] && row[4]===layers[i][4]));
      const data=v===src?raw:streams(v), next=[];
      for(const [id,channel,mode,clock,value] of v.tracks) {
        good(nodes[id] && !(layers[id][1]&32));
        const s=sampler(T,mode,data(clock,1),data(value),channel,layers[id][3]);
        next.push({...s,id});
      }
      v.poses.forEach((p,i)=>pose(nodes[i],p));
      for(const [i,...w] of v.faces) {good(w.length===layers[i]?.[3]);set(i,8,w);}
      for(const s of v.surfaces) surface(parts[s[0]][s[1]].material,s);
      for(const v0 of v.lenses) {
        const [id,kind,fov,aspect,near,far]=v0;
        const camera=lenses[id];
        if(kind===1){camera.fov=fov;camera.aspect=aspect||16/9;}
        else{camera.left=-fov;camera.right=fov;camera.top=aspect;camera.bottom=-aspect;}
        camera.near=near;camera.far=far;camera.updateProjectionMatrix();
      }
      for(const lamp of v.lamps)changeLight(lighting[lamp[0]],lamp);
      current=index;sampled=next;tracks.clear();
      for(const s of next)tracks.set(s.id*16+s.channel,s);
      scene(sceneNo);
    }
    function sample(sec) {
      for(const s of sampled)set(s.id,s.channel,s.at(sec));
    }
    const channel=k=>1<<slots.indexOf(k);
    function track(i,path){return tracks.get(i*16+channel(path));}
    function preview(change) {
      const i=change.node;
      if(change.kind==='transform'||change.kind==='key')set(i,channel(change.path),local(change.path,change.value));
      if(change.kind==='material') {
        const m=parts[i][change.primitive].material;
        m.color.fromArray(change.rgba);
        if(m.transparent || m.alphaTest)m.opacity=change.rgba[3];
        if(m.isMeshStandardMaterial){m.roughness=change.roughness;m.metalness=change.metallic;}
      }
      if(change.kind==='light') {
        lighting[i].color.fromArray(change.rgb);lighting[i].intensity=change.intensity;
      }
      if(change.kind==='lens'){lenses[i].fov=change.vertical_fov;lenses[i].updateProjectionMatrix();}
    }
    function material(i,primitive){
      const mesh=parts[i]?.[primitive],m=mesh?.material;
      if(!m)return null;
      const row=current.view.surfaces[mesh.userData.order];
      return {kind:'material',node:i,primitive,rgba:[...m.color.toArray(),row[5]],roughness:m.roughness??row[6],metallic:m.metalness??row[7]};
    }
    function meshGeometry(section) {
      const [, ,p,n,ix,c,j,w] = section;
      const g=new T.BufferGeometry();geometries.push(g);
      const pos=raw(p,3),size=pos.length/3;
      g.setAttribute('position',new T.BufferAttribute(pos,3));
      function attr(key,index,width) {
        const stream=raw(index,width);
        good(stream.length===size*width);
        g.setAttribute(key,new T.BufferAttribute(stream,width));
      }
      if(ix>=0) {
        const index=raw(ix,1);
        good(index.length%3===0 && index.every(k=>Number.isInteger(k)&&k>=0&&k<size));
        const types=size>65535?Uint32Array:Uint16Array;
        g.setIndex(new T.BufferAttribute(types.from(index),1));
      }
      if(n>=0)attr('normal',n,3);else g.computeVertexNormals();
      if(c>=0) {
        const width=src.ranges[c][2];good(width===3||width===4);attr('color',c,width);
      }
      if(j>=0){attr('skinIndex',j,4);attr('skinWeight',w,4);}
      if(section.length>8) {
        g.morphTargetsRelative=true;
        const hasNormals=section.some((x,i)=>i>=9&&i%2===1&&x>=0);
        let zero=null;
        const vector=ref=>{
          const a=ref<0?(zero??=new Float32Array(pos.length)):raw(ref,3);good(a.length===pos.length);
          return new T.BufferAttribute(a,3);
        };
        const morph=g.morphAttributes;
        morph.position=[];
        if(hasNormals)morph.normal=[];
        for(let k=8;k<section.length;k+=2){
          morph.position.push(vector(section[k]));
          if(hasNormals)morph.normal.push(vector(section[k+1]));
        }
      }
      g.computeBoundingBox();g.computeBoundingSphere();
      return g;
    }
    try {
      good(T.Bone && T.Skeleton && T.SkinnedMesh && T.SpotLight);
      nodes.forEach((n,i)=>{
        orphanCheck(i);
        (layers[i][0]<0 ? basis : nodes[layers[i][0]]).add(n);
        pose(n,src.poses[i]);
      });
      basis.updateMatrixWorld(true);
      for(const [i,bind,...jointIds] of src.binds) {
        const matrices=bind>=0?raw(bind,16):null;
        good(!matrices || matrices.length===16*jointIds.length);
        const joints=jointIds.map(j=>nodes[j]);good(joints.every(n=>n?.isBone));
        const inverses=joints.map((_,k)=>matrices?new T.Matrix4().fromArray(matrices,16*k):new T.Matrix4());
        rigs.set(i,new T.Skeleton(joints,inverses));
      }
      good(src.sections.length===src.surfaces.length && src.sections.length<=1400);
      for(let k=0;k<src.sections.length;k++) {
        const section=src.sections[k],s=src.surfaces[k];
        const [i,j]=section;
        good(s[0]===i && s[1]===j && j===parts[i].length && section.length===8+2*layers[i][3]);
        const g=meshGeometry(section);
        const mat=s[16]?new T.MeshBasicMaterial():new T.MeshStandardMaterial();
        materials.push(mat);mat.vertexColors=section[5]>=0;
        const skin=rigs.get(i);
        const mesh=skin?new T.SkinnedMesh(g,mat):new T.Mesh(g,mat);
        if(skin) {
          good(g.attributes.skinIndex && g.attributes.skinWeight);
          mesh.bind(skin,new T.Matrix4());
          mesh.frustumCulled=false;
        }
        mesh.userData.slot=i;mesh.userData.primitive=j;mesh.userData.order=k;
        nodes[i].add(mesh);meshList.push(mesh);parts[i].push(mesh);
      }
      for(const [i,k] of src.lenses) {
        const cam=k===1?new T.PerspectiveCamera():new T.OrthographicCamera();
        lenses[i]=cam;nodes[i].add(cam);
      }
      for(const [i,k] of src.lamps) {
        const l=k===1?new T.PointLight():k===2?new T.SpotLight():new T.DirectionalLight();
        lighting[i]=l;
        if(l.target){ l.target.position.set(0,0,-1);nodes[i].add(l.target); }
        // Retain all lamp controls while bounding simultaneous interactive lights.
        if(lighting.filter(Boolean).length<=8)nodes[i].add(l);
      }
      const sky=new T.HemisphereLight(0xfff6e9,0x778699,src.lamps.length ? .45 : 1.65);
      sky.position.set(0,0,1);
      const main=new T.DirectionalLight(0xffefda,src.lamps.length ? .4 : 2.6);
      main.position.set(4,-5,6);
      const edge=new T.DirectionalLight(0xb4ceff,src.lamps.length ? .12 : 1.45);
      edge.position.set(-3,4,2.5);
      world.add(sky,main,edge);
      update(initial);sample(initial.clips?.[src.clip]?.[0]||0);
      world.updateMatrixWorld(true);
      return {world,basis,nodes,parts,rigs,meshList,lenses,lighting,shown,scene,read,material,
        preview,update,sample,track,dispose,index:()=>current,sceneNumber:()=>sceneNo};
    } catch(e) {dispose();throw e;}
  }
  return {model,sampler,studio,local,slots};
})();
if(typeof module!=='undefined' && module.exports)module.exports=editableSetView;
