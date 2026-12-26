"""Exercise the same decision model loaded by the desktop, with no UI mocks."""
import argparse
from pathlib import Path
import subprocess

TEST = r"""
'use strict';
const assert=require('node:assert/strict');
const M=require(process.argv[1]);
const opaque='9d48b83f-96dc-4bd0-b3ce-7ed3f8dff670.mkv';
const timestamp=new Date(2026,11,22,4,12,36).getTime();
const friendly=M.takeName(opaque,String(timestamp*1000000));
assert.ok(friendly.startsWith('Take · ')&&friendly.endsWith('04:12:36'));
assert.equal(friendly,M.takeName(opaque,timestamp/1000));
assert.equal(friendly,M.takeName(opaque,timestamp));
assert.equal(M.takeName(opaque,null,7),'Take 07');
assert.equal(M.takeName('Studio walk-through.mkv',timestamp),'Studio walk-through.mkv');
// Studio names an ordinary recording take-<id>. A person's own file may start the same way.
assert.equal(M.takeName('take-'+opaque,timestamp),friendly);
assert.equal(M.takeName('C:/Recordings/take-'+opaque.replace('mkv','mp4'),timestamp),friendly);
for(const own of ['take-home.mkv','take-2.mkv','my-take-'+opaque,'take-take-'+opaque,'take-'+opaque+'.mkv'])assert.equal(M.takeName(own,timestamp),own);
for(const path of ['C:/R/take-'+opaque,'C:/R/'+opaque]){
 assert.equal(M.ownName({path,name:friendly,modified:'12'}),false);
 assert.equal(M.ownName({path,name:M.takeName(path,timestamp+86400000),modified:'12'}),false);
 assert.equal(M.ownName({path,name:'Take 07'}),false);
 assert.equal(M.ownName({path,name:path.split('/').pop(),modified:'12'}),false);
 for(const name of ['Take 07','Take · the good one','Interview'])assert.equal(M.ownName({path,name,modified:'12'}),true);
}
assert.equal(M.ownName({path:'C:/R/Wide.mov',name:'Wide.mov'}),false);
assert.equal(M.ownName({path:'C:/R/Wide.mov',name:friendly}),true);
{
 const cache=M.mediaCache(1024,3);
 const a={id:'shared',path:'C:/Private/One.mkv',size:41,modified:'11'};
 const b={...a,path:'C:/Private/Two.mkv'};
 const original=cache.ticket(a);
 cache.put(a,'thumb','A');
 cache.put(a,'peaks0',[1,2,3,255]);
 assert.ok(cache.get(a).peaks0 instanceof Uint8Array);
 assert.deepEqual([...cache.get(a).peaks0],[1,2,3,255]);
 assert.equal(cache.ticket({...a,id:'copy',name:'New name'}),original);
 assert.equal(cache.get({...a,offline:true}).thumb,undefined);
 assert.ok(!JSON.stringify(cache.get(a)).includes('Private'));
 assert.notEqual(cache.ticket(b),original);
 assert.equal(cache.get(b).thumb,undefined);
 cache.put(b,'thumb','B');
 assert.equal(cache.get(a).thumb,'A');
 const changed={...a,modified:'12'};
 cache.put(changed,'thumb','C');
 cache.get(a);
 cache.put({...a,path:'C:/Private/Other.mkv'},'thumb','D');
 assert.equal(cache.get(b).thumb,undefined);
 assert.equal(cache.get(a).thumb,'A');
 cache.clear();assert.equal(cache.stats().entries,0);
 assert.notEqual(cache.ticket(a),original);
 const batch=M.mediaCache(),samples=new Uint8Array(4096).fill(77);
 for(let i=0;i<4096;i++){
  const item={id:'n'+i,path:'C:/recordings/'+i+'.mkv',size:1024,modified:'23'};
  batch.put(item,'peaks0',samples);
  batch.put(item,'thumb','x'.repeat(20000));
  assert.equal(batch.get(item).peaks0[128],77);
 }
 const stats=batch.stats();
 assert.ok(stats.bytes<=24*1024*1024&&stats.entries<=768);
 console.log(JSON.stringify({mediaSources:4096,...stats}));
}
{
 const global={mute:'Ctrl+M',record:'Ctrl+Shift+R',stream:'Ctrl+Shift+S',transition:'Space',scene_text:'T',room_design:'1'};
 const original=M.keyMap({},global);
 assert.equal(original.bindings.get('Space'),'play');
 assert.equal(original.bindings.get('T'),'title');
 assert.equal(original.bindings.get('Ctrl+Shift+E'),'export');
 assert.equal(original.bindings.has('Ctrl+M'),false);
 assert.equal(original.bindings.has('Ctrl+Shift+S'),false);
 assert.equal(M.keyOverride({},global,'split','Ctrl+M').taken.global,'mute');
 assert.equal(M.keyOverride({},global,'split','Meta+M').taken.global,'mute');
 assert.equal(M.keyOverride({},global,'split','T').taken.id,'title');
 assert.throws(()=>M.keyOverride({},global,'split','1'));
 assert.throws(()=>M.keyOverride({},global,'split','Escape'));
 assert.throws(()=>M.keyOverride({},global,'missing','X'));
 const next=M.keyOverride({},global,'split','Shift+Meta+F7').next;
 assert.equal(next.split,'Ctrl+Shift+F7');
 assert.equal(M.keyMap(next,global).bindings.get('Ctrl+Shift+F7'),'split');
 assert.equal(M.keyMap(next,global).bindings.has('S'),false);
 assert.deepEqual(M.keyOverride(next,global,'split','S').next,{});
 const changed=M.keyMap(next,{...global,stream:'Ctrl+Shift+F7'});
 assert.equal(changed.byAction.get('split').conflict.global,'stream');
 assert.equal(changed.bindings.has('Ctrl+Shift+F7'),false);
 for(const item of original.byAction.values()){
  assert.ok(!item.conflict);
  assert.deepEqual(M.keyOverride({},global,item.id,item.base).next,{});
 }
}
const doc=M.fresh('Example');
const [picture,graphics,speech,music]=doc.tracks;
const asset={id:'take1',kind:'video',name:'Test clip',path:'C:/Private/place.mov',duration:32,width:1920,height:1080,audio:[{channels:2}],grant:'secret'};
const musicFile={id:'track1',kind:'audio',name:'Music',path:'C:/Private/order.wav',duration:60,audio:[{channels:2}]};
doc.assets.push(asset,musicFile);
for(let i=0;i<3;i++){
 const shot=M.assetClip(doc,asset,picture.id,i*90,4+i*3,3);
 shot.id='shot'+i;doc.clips.push(shot);
}
doc.clips.push({...M.assetClip(doc,musicFile,music.id,0,0,9),id:'audio'});
{
 const exportData=M.copy(doc);
 exportData.assets[0].offline=true;
 const picture=M.delivery(exportData,{video:true,audio:true},[0,30]);
 assert.equal(picture.missing.length,1);
 const sound=M.delivery(exportData,{audio:true},[0,30],'role:music');
 assert.equal(sound.issue,'');
 assert.equal(sound.missing.length,0);
 assert.deepEqual([...sound.sources],[musicFile.id]);
 assert.ok(sound.routes.some(([id])=>id==='role:music'));
 assert.ok(sound.routes.some(([id])=>id==='track:'+music.id));
 assert.ok(M.delivery(exportData,{audio:true},[300,400],'track:'+music.id).issue);
 exportData.tracks[0].solo=true;
 assert.ok(M.delivery(exportData,{audio:true},[0,30],'track:'+music.id).issue);
 exportData.tracks[0].hidden=true;
 exportData.tracks[0].mute=true;
 assert.equal(M.delivery(exportData,{video:true,audio:true},[0,90]).missing.length,0);
 const missingCaptions=M.delivery(exportData,{id:'srt',action:'write'},[0,30]);
 assert.ok(missingCaptions.issue);
 assert.equal(missingCaptions.sources.size,0);
 exportData.clips.push(M.titleClip(exportData,graphics.id,0,'Hello','caption'));
 assert.equal(M.delivery(exportData,{id:'vtt',action:'write'},[0,30]).issue,'');
 assert.equal(M.delivery(exportData,{action:'archive'},[0,90]).missing.length,1);
}
{
 const from=M.sequence(doc);
 from.mutate('Detach voice',d=>{
  M.detach(d,'shot1',speech.id);
  M.patchClip(d,'shot1',{x:156,y:74,grade:{exposure:.24},keys:{x:[{frame:10,value:240}]}});
 });
 const snap=M.captureClips(from.data,['shot1']);
 assert.equal(snap.clips.length,2);
 assert.ok(!JSON.stringify(snap).includes('secret'));
 const original=from.serialize();
 const duplicated=from.mutate('Duplicate',d=>M.pasteClips(d,snap,180));
 assert.equal(duplicated.length,2);
 const fresh=M.get(from.data.clips,duplicated[0]);
 assert.equal(fresh.detached,duplicated[1]);
 assert.equal(M.group(from.data,fresh.id).length,2);
 assert.notEqual(fresh.group,M.get(from.data.clips,'shot1').group);
 assert.notEqual(fresh.track,picture.id);
 assert.equal(fresh.asset,asset.id);
 assert.equal(M.get(from.data.clips,fresh.detached).mute,undefined);
 assert.equal(M.get(from.data.clips,'shot2').at,180);
 assert.equal(from.data.assets.length,doc.assets.length);
 from.history();assert.deepEqual(from.serialize(),original);
 const dest=M.fresh('Follow-up',960,540,'24');
 dest.assets.push({...asset,path:'C:/Private/Another.mp4'});
 const to=M.sequence(dest);
 const inserted=to.mutate('Paste linked selection',d=>M.pasteClips(d,snap,7,from.data));
 const layer=M.get(to.data.clips,inserted[0]),sound=M.get(to.data.clips,layer.detached);
 assert.equal(sound.id,inserted[1]);
 assert.equal(sound.src,layer.src);
 assert.notEqual(layer.asset,asset.id);
 assert.equal(M.get(to.data.assets,layer.asset).path,asset.path);
 assert.equal(to.data.assets.length,2);
 assert.equal(layer.at,7);assert.equal(layer.n,72);assert.equal(layer.x,78);assert.equal(layer.y,37);
 assert.equal(layer.grade.exposure,.24);
 assert.equal(layer.keys.x[0].frame,8);assert.equal(layer.keys.x[0].value,120);
 assert.ok(!JSON.stringify(M.context(to)).includes('Private'));
 const old=to.serialize();
 from.mutate('Replace original',d=>{d.assets[0]={...d.assets[0],path:'C:/Private/newer.mp4'};});
 assert.throws(()=>to.mutate('Reject stale copy',d=>M.pasteClips(d,snap,90,from.data)));
 assert.deepEqual(to.serialize(),old);
 to.history();assert.deepEqual(to.serialize(),dest);
 from.history();
 const multiple=M.captureClips(from.data,['shot0','shot1','shot2']);
 const both=to.mutate('Paste three',d=>M.pasteClips(d,multiple,0,from.data));
 assert.equal(both.length,4);
 assert.equal(to.data.assets.length,2);assert.equal(to.duration,216);
 const marked=to.serialize();marked.tracks[0].locked=true;
 assert.throws(()=>M.sceneSize(marked,1920,1080,'30'));
 marked.tracks[0].nest='nested1';
 assert.throws(()=>M.captureClips(marked,[both[0]]));
}
const seq=M.sequence(doc);
const initial=JSON.stringify(seq.data);
const op=(op,args={})=>M.execute(seq,{op,...args});
const get=k=>M.get(seq.data.clips,k);
const act=fn=>seq.mutate('test',fn);
const back=()=>{seq.history();assert.equal(JSON.stringify(seq.data),initial)};
assert.equal(seq.duration,270);
assert.equal(M.parse('00:00:02:10',30),70);
assert.equal(M.parse('2.5',30),75);
assert.equal(M.parse('90f',30),90);
assert.equal(M.timecode(1234,30),'00:00:41:04');
assert.throws(()=>seq.load({...doc,format:'unknown'}));
assert.throws(()=>op('remove'));
op('select',{clip:'shot1'});
op('split',{at:4});
const second=seq.clip;
assert.equal(second.at,120);assert.equal(second.n,60);assert.equal(second.src,8);assert.equal(get('shot1').n,30);back();
seq.history(true);assert.equal(seq.clip.id,second.id);back();
act(d=>M.trim(d,'shot1',100,170));
assert.equal(get('shot1').n,70);assert.equal(get('shot1').src,7+10/30);back();
act(d=>M.trim(d,'shot1',90,192,'roll'));
assert.equal(get('shot2').at,192);assert.equal(get('shot2').n,78);assert.equal(get('shot2').src,10.4);back();
act(d=>M.trim(d,'shot1',100,190,'slip'));
assert.equal(get('shot1').at,90);assert.equal(get('shot1').src,7+10/30);back();
act(d=>M.trim(d,'shot1',78,168,'slide'));
assert.equal(get('shot1').src,7);assert.equal(get('shot0').n,78);assert.equal(get('shot2').at,168);back();
act(d=>M.trim(d,'shot1',90,145,'ripple'));
assert.equal(get('shot2').at,145);assert.equal(get('audio').n,270);back();
act(d=>M.remove(d,'shot1',true));
assert.equal(get('shot2').at,90);assert.equal(seq.duration,180);
assert.equal(seq.data.clips.find(c=>c.asset==='track1'&&c.at===90).src,6);back();
act(d=>M.insert(d,M.titleClip(d,graphics.id,45,'A','title',1),'insert'));
assert.equal(seq.duration,300);assert.equal(get('shot1').at,120);assert.equal(get('audio').n,45);back();
act(d=>M.insert(d,M.assetClip(d,asset,picture.id,30,3,1),'overwrite'));
assert.equal(get('shot0').n,30);assert.equal(seq.duration,270);assert.equal(get('audio').n,270);back();
act(d=>M.detach(d,'shot1',speech.id));
const sound=seq.clip;
assert.equal(sound.kind,'audio');assert.equal(get('shot1').mute,true);
act(d=>M.move(d,'shot1',110));
assert.equal(get(sound.id).at,110);seq.history();
act(d=>M.splitGroup(d,'shot1',136));
assert.equal(seq.data.clips.filter(c=>c.at===136).length,2);
assert.equal(seq.data.clips.find(c=>c.kind==='audio'&&c.at===136).group,seq.clip.group);
seq.history();back();
act(d=>M.transition(d,'shot1','dissolve',15));
assert.equal(get('shot1').at,75);assert.equal(get('shot1').fadeIn,15);
assert.equal(get('shot0').audioOut,15);assert.equal(get('shot0').fadeOut,0);back();
act(d=>M.addKey(d,'shot1','x',90,0,'smooth'));
act(d=>M.addKey(d,'shot1','x',120,100,'smooth'));
assert.equal(M.sample(get('shot1'),'x',15),50);
assert.equal(M.sample(get('shot1'),'x',0),0);assert.equal(M.sample(get('shot1'),'x',30),100);
const v=M.sequence(JSON.parse(JSON.stringify(seq.serialize())));
assert.equal(M.sample(M.get(v.data.clips,'shot1'),'x',15),50);
seq.history();back();
seq.begin('drag');seq.drag(d=>M.move(d,'shot1',105));seq.drag(d=>M.move(d,'shot1',108));
assert.equal(get('shot1').at,108);seq.finish();back();
seq.begin('invalid');seq.drag(d=>M.move(d,'shot1',-50));
assert.throws(()=>seq.finish());assert.equal(get('shot1').at,90);
act(d=>M.updateTrack(d,picture.id,{locked:true}));assert.throws(()=>op('split',{at:4,clip:'shot1'}));back();
op('mute',{clip:'shot1'});assert.equal(get('shot1').mute,true);back();
op('hide',{clip:'shot1'});assert.equal(get('shot1').hidden,true);back();
op('title',{text:'Demo',at:2,duration:3});assert.equal(seq.clip.at,60);assert.equal(seq.clip.n,90);
assert.ok(!JSON.stringify(M.context(seq)).includes('Private'));assert.ok(!JSON.stringify(M.context(seq)).includes('Demo'));back();
op('speed',{clip:'shot1',value:2});assert.equal(get('shot1').n,45);back();
op('grade',{clip:'shot1',value:.6});assert.equal(get('shot1').grade.exposure,.6);back();
op('gain',{clip:'audio',value:-9});assert.equal(get('audio').gain,-9);back();
op('duck');assert.equal(seq.data.duck,true);back();
op('fade',{clip:'shot0',duration:.3});assert.equal(get('shot0').fadeOut,9);back();
op('remove',{clip:'shot0'});assert.ok(!get('shot0'));op('undo');assert.equal(get('shot0').src,4);
op('redo');assert.ok(!get('shot0'));back();
assert.throws(()=>op('grade',{clip:'shot0',value:Infinity}));
assert.throws(()=>op('remove',{clip:'missing'}));assert.throws(()=>op('import'));
// Splitting inside a crossfade preserves every visible frame, sound level
// and eased camera position, including nested edits of a reversed clip.
for(const reverse of [true,false])for(const ease of ['linear','smooth','hold','custom']){
 const c={...get('shot1'),reverse,fadeIn:60,fadeOut:45,slideIn:70,audioIn:48,audioOut:32,keys:{
   x:[{frame:0,value:0,ease,out:3},{frame:89,value:224,ease,in:2}],
   gain:[{frame:8,value:-18,ease,out:1.25},{frame:62,value:4,ease,in:2.2},{frame:76,value:0}],
 }};
 const [left,right]=M.splitAt(c,c.at+31,30);
 const [mid,last]=M.splitAt(right,c.at+62,30);
 const near=(a,b,key)=>assert.ok(Math.abs(a-b)<1e-7,JSON.stringify({a,b,key,ease,reverse}));
 for(let frame=c.at;frame<M.end(c);frame++){
  const part=frame>=last.at?last:frame>=mid.at?mid:left;
  const g=M.geometry(doc,c,frame),actual=M.geometry(doc,part,frame);
  near(g.x,actual.x,'position');near(g.opacity,actual.opacity,'opacity');
  near(M.sourceAt(c,frame,30),M.sourceAt(part,frame,30),'time');
  near(M.previewGain(c,picture,frame-c.at),M.previewGain(part,picture,frame-part.at),'gain');
 }
}
{
 const shot={...asset,id:'version1',path:'C:/Private/scene_01.mp4',duration:3};
 const first=act(d=>M.placeAnimation(d,shot,{at:5,id:'animation_1',name:'Before'}));
 assert.equal(get(first).animation,'animation_1');
 assert.equal(get(first).at,5);assert.equal(get(first).n,90);
 act(d=>{
  M.trim(d,first,11,91);
  M.patchClip(d,first,{x:153,y:91,w:960,h:540,grade:{exposure:.65,temperature:13},gain:-5,
    crop:{left:7,top:2,right:6,bottom:4},keys:{x:[{frame:0,value:153},{frame:32,value:283}]}});
 });
 const original=M.copy(get(first)),saved=seq.serialize();
 const rendered={...shot,id:'version2',path:'C:/Private/scene_02.mp4'};
 const current={clip:first,id:'animation_2',previous:'animation_1',name:'Next'};
 assert.throws(()=>act(d=>M.placeAnimation(d,rendered,{clip:first,id:'animation_2'})));
 assert.throws(()=>act(d=>M.placeAnimation(d,rendered,{...current,clip:'missing'})));
 assert.throws(()=>act(d=>M.placeAnimation(d,rendered,{...current,clip:'shot1'})));
 assert.throws(()=>act(d=>M.placeAnimation(d,{...rendered,duration:1},current)));
 assert.throws(()=>act(d=>M.placeAnimation(d,{...rendered,kind:'image'},current)));
 assert.deepEqual(seq.serialize(),saved);
 assert.equal(act(d=>M.placeAnimation(d,rendered,current)),first);
 assert.deepEqual(get(first),{...original,animation:'animation_2',asset:'version2',name:'Next'});
 assert.equal(get(first).at,11);assert.equal(get(first).n,80);assert.equal(get(first).src,.2);
 assert.deepEqual(M.get(seq.data.assets,'version1'),shot);
 assert.ok(!JSON.stringify(M.context(seq)).match(/animation_1|animation_2|scene_02|Next/));
 const updated=seq.serialize(),newer={...rendered,id:'version3',path:'C:/Private/scene_03.mp4'};
 assert.throws(()=>act(d=>M.placeAnimation(d,newer,{...current,id:'animation_3'})));
 assert.deepEqual(seq.serialize(),updated);
 act(d=>M.placeAnimation(d,newer,{...current,id:'animation_3',previous:'animation_2'}));
 assert.equal(get(first).animation,'animation_3');
 seq.history();assert.deepEqual(seq.serialize(),updated);
 seq.history();assert.deepEqual(seq.serialize(),saved);
 seq.history(true);assert.deepEqual(seq.serialize(),updated);
 seq.history();seq.history();back();
}
{
 const extra={...asset,id:'alternate',path:'C:/Private/guest.mp4'};
 const data=M.fresh('Synchronized');
 data.assets=[asset,extra];
 M.addCameras(data,data.assets);
 const seq=M.sequence(data);
 const [a,b]=M.context(seq).cameras;
 assert.deepEqual(Object.keys(a),['id','index','master','active','available']);
 assert.ok(a.index===1&&a.master&&a.active&&a.available&&b.index===2&&!b.master&&!b.active&&b.available);
 assert.throws(()=>M.execute(seq,{op:'camera',track:'unknown'}));
 assert.throws(()=>M.execute(seq,{op:'camera',track:b.id,at:32}));
 M.execute(seq,{op:'camera',track:b.id,at:1.5});
 assert.equal(seq.at,45);
 assert.ok(M.context(seq).cameras[1].active&&M.context(seq).cameras[0].master);
 assert.equal(seq.data.angles.cuts[1].at,45);
 assert.ok(!JSON.stringify(M.context(seq)).match(/guest|Private|Test clip/));
 M.execute(seq,{op:'undo'});
 assert.ok(M.context(seq).cameras[0].active);
 seq.unrecorded(d=>{d.assets=d.assets.map(a=>a.id===extra.id?{...a,offline:true}:a)});
 assert.ok(!M.context(seq).cameras[1].available);
 assert.throws(()=>M.execute(seq,{op:'camera',track:b.id,at:1.5}));
}
const low=M.duckGain(1,.125,1/30);
assert.ok(low<.5);assert.ok(M.duckGain(low,0,.5)>low);assert.ok(M.duckGain(low,.125,.1)<low);
assert.throws(()=>op('hide',{clip:'audio'}));
assert.deepEqual(Object.keys(M.context(seq).assets[0]),['id','kind','duration','width','height']);
assert.ok(!JSON.stringify(M.context(seq)).match(/secret|place\.mov|Music|Private/));
op('place',{at:1.5,asset:'take1'});
assert.equal(seq.clip.asset,'take1');assert.equal(seq.clip.at,45);
assert.notEqual(seq.clip.track,picture.id);assert.equal(seq.data.clips.length,5);back();
op('place',{at:10,asset:'track1',track:music.id});assert.equal(seq.clip.track,music.id);assert.equal(seq.clip.at,300);back();
assert.throws(()=>op('place',{at:1,asset:'track1',track:music.id}));
assert.throws(()=>op('place',{at:10,asset:'track1',track:picture.id}));
op('swap',{clip:'shot1',asset:'take1'});assert.equal(get('shot1').src,7);back();
assert.throws(()=>op('swap',{clip:'shot1',asset:'track1'}));
assert.throws(()=>op('place',{at:2,asset:'fake'}));
assert.throws(()=>op('place',{at:2,asset:'C:/Private/place.mov'}));
assert.throws(()=>op('place',{at:-1,asset:'take1'}));
op('slip',{clip:'shot1',value:1});assert.equal(get('shot1').src,8);back();
op('ripple',{clip:'shot1'});assert.equal(seq.duration,180);back();
const permissions=M.sequence(doc);
const prev=permissions.revision;
permissions.unrecorded(data=>{data.assets=data.assets.map(a=>({...a,offline:true}));});
assert.notEqual(prev,permissions.revision);assert.equal(M.context(permissions).assets.length,0);
assert.throws(()=>M.execute(permissions,{op:'place',at:2,asset:'take1'}));
const caption=M.sequence(doc);
M.execute(caption,{op:'caption',text:'Wade'});
M.execute(caption,{op:'content',text:'Byron Wade',color:'#000000'});
assert.equal(caption.clip.text,'Byron Wade');assert.equal(caption.clip.color,'#000000');
{
 let cases=0;
 for(const from of M.rates)for(const to of M.rates)for(const speed of [.1,.25,.5,1,2,4,8])for(const n of [1,2,7,8,9,41,70,81,130,320]){
  const src=M.fresh('Fast',1920,1080,from),dest=M.fresh('Other',1280,720,to);
  const file={...asset,duration:Math.max(.001,n*speed/M.rate(from))};
  src.assets.push(file);
  const layer={...M.assetClip(src,file,src.tracks[0].id),n,speed};
  src.clips.push(layer);
  M.validate(src);
  const copied=M.captureClips(src,[layer.id]);
  const target=M.sequence(dest);
  const [id]=target.mutate('Convert speed',d=>M.pasteClips(d,copied,1,src));
  const placed=M.get(target.data.clips,id);
  assert.equal(placed.n,Math.max(1,Math.round(n*M.rate(to)/M.rate(from)+1e-9)));
  assert.equal(placed.speed,speed);
  assert.ok(M.fitsMedia(placed,file,M.rate(to)));
  target.history();
  assert.equal(target.duration,0);
  cases++;
 }
 const media={...asset,duration:3.333};
 const fast=M.fresh('Speed',192,108,'30');
 const layer=M.assetClip(fast,media,fast.tracks[0].id);
 fast.assets.push(media);fast.clips.push(layer);
 const edit=M.sequence(fast);
 edit.mutate('8x',d=>M.retime(d,layer.id,8));
 assert.equal(edit.data.clips[0].n,13);
 assert.ok(!M.fitsMedia({...edit.data.clips[0],n:14},media,30));
 assert.ok(!M.fitsMedia({...edit.data.clips[0],src:media.duration},media,30));
 edit.mutate('1x',d=>M.retime(d,layer.id,1));
 assert.equal(edit.data.clips[0].n,100);
 assert.throws(()=>edit.mutate('Beyond end',d=>M.retime(d,layer.id,8,true)));
 console.log(JSON.stringify({rates:M.rates.length,coverage:cases}));
}
const many=M.fresh();
for(let i=0;i<3000;i++)many.clips.push(M.titleClip(many,many.tracks[1].id,i*22,'Frame '+i,'title',.7));
const large=M.sequence(many);const start=performance.now();
for(let i=0;i<40;i++)large.mutate('nudge',d=>M.move(d,many.clips[i].id,i*22+1));
const ms=(performance.now()-start)/40;
assert.equal(M.context(large).clips.length,60);
assert.equal(large.data.clips.length,3000);
console.log(JSON.stringify({model:'passed',largeEdits:40,clips:3000,meanCommitMs:ms.toFixed(3)}));
"""

def check_render_bounds():
    """Run the same rate conversion matrix through the offline render planner."""
    from fractions import Fraction
    import studio_movie as service

    media = {"id":"media","kind":"video","duration":1}
    shot = {"id":"shot","track":"picture","asset":"media","at":0,"kind":"video","n":1}
    data = {"format":"logiccut.movie/1","width":192,"height":108,"assets":[media],
            "tracks":[{"id":"picture","role":"picture"}],"clips":[shot]}
    count = 0
    for old in service.FPS:
        for new in service.FPS:
            data["rate"] = new
            ratio = Fraction(new) / Fraction(old)
            for speed in (.1, .25, .5, 1, 2, 4, 8):
                for n in (1, 2, 7, 8, 9, 41, 70, 81, 130, 320):
                    media["duration"] = max(.001, float(n * speed / Fraction(old)))
                    shot["n"] = max(1, int(n * ratio + Fraction(1, 2)))
                    shot["speed"] = speed
                    plan = service.Timeline(data, {"media":"fixture"}, "lossless", {})
                    if plan.frames != shot["n"]:
                        raise AssertionError("Rate conversion changed the render plan")
                    count += 1
    data["rate"] = "30"
    media["duration"] = 3.333
    shot.update(speed=8, n=14)
    try:
        service.Timeline(data, {"media":"fixture"}, "lossless", {})
    except service.MovieError as exc:
        if "past its source" not in str(exc):
            raise
    else:
        raise AssertionError("A high-speed clip cannot start a frame beyond its source")
    print(f"Verified {count} corresponding render plans", flush=True)


if __name__=="__main__":
    check_render_bounds()
    parser=argparse.ArgumentParser()
    parser.add_argument("--module", type=Path, default=Path(__file__).resolve().parents[1]/"studio-ui/movie-model.js")
    options=parser.parse_args()
    subprocess.run(["node","-",str(options.module.resolve())],input=TEST.replace("process.argv[1]","process.argv[2]").encode(),check=True,timeout=30)
