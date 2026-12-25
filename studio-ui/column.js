'use strict';
// The right column holds the settings of a thing. The AI chat has a column of its own, beside the sidebar.
// In Scenes the settings follow the chosen layer. That never moves the keyboard, and it never opens a closed column,
// because then the picture would move under the pointer.
const rightColumn=(()=>{
 // Panels that belong to the chosen layer. The next choice may replace them. Any other panel stays until it is closed.
 const LAYER=['source','graphic','appmix','placement','nothing'];
 let ready=false,down=false,wanted=false;
 const scenes=()=>!panels.mode&&state.room==='design';
 const layerSide=()=>panels.docked()&&LAYER.includes(panels.kind());
 // The settings of a layer are open in Scenes. Escape on the picture then lets go of the layer first.
 const following=()=>scenes()&&layerSide();
 // Somebody works with an open panel.
 const busy=()=>!!panels.current()&&panels.current()!=='mcp';
 const chosen=()=>sceneDesk.selected(),one=()=>{const l=chosen();return l.length===1?l[0]:null;};
 const nested=i=>sourceType(i.source)==='scene';
 // Its settings can have a window of their own. Choosing a layer must not call that window to the front.
 const away=i=>panels.has('source')&&!webGraphics.is(i.source)&&!appAudio.app(i.source);
 const about=()=>{const l=chosen();return {scene:sceneDesk.scene()?.id,id:l.length===1?l[0].source.id:'#'+l.length};};
 const fits=()=>{const a=panels.about(),b=about();return !!a.id&&a.id===b.id&&a.scene===b.scene;};

 // Never an empty column: what to do, in one sentence, and one button when there is one.
 function nothing(what){
  const l=chosen(),i=one(),body=node('div','column-empty');
  const say=what==='typing'?['Text','Type on the picture. Enter saves it, Escape takes it back.']:
   what==='gone'||!l.length?['Layer','Choose something in the picture or in the list. You change it here.']:
   !i?[l.length+' layers','Choose one of them to change it.']:
   nested(i)?[sceneDesk.labelOf(i),'This is a scene of its own. Open it to change what is in it.']:
   [sceneDesk.labelOf(i),'Its settings are open in their own window.'];
  body.append(node('p','muted',say[1]));
  if(i&&nested(i)&&!what)body.append(roomTools.action('Open scene','Open '+say[0],'scene',()=>sceneDesk.open(i.source.id)));
  if(say[0]==='Layer')body.append(roomTools.action('Add','Add to this scene','add',()=>sourcePicker(sceneDesk.scene())));
  panels.utility('nothing',say[0],body,what?{id:'#'+what}:about());
 }
 function fill(){
  const i=one();
  if(!i||nested(i)||away(i))return nothing();
  sceneDesk.properties(i);
 }
 // The choice changed. A press that is still down may become a drag, so the column waits for the end of it.
 function follow(){
  if(!ready)return;
  if(down){wanted=true;return;}
  wanted=false;
  if(following()&&!fits())panels.quietly(fill);
  paint();
 }
 // A layer went away, another scene opens, or text is typed on the picture. The column keeps its width.
 function settle(what='gone'){
  if(following())panels.quietly(()=>nothing(what));
  else panels.hide(false);
 }
 // Scenes is left. The settings of its layer stay behind, so they are never in the way somewhere else.
 function leave(){if(layerSide())panels.hide(false);}
 // The chosen layer changed somewhere else, for example with Undo. Its settings are built again.
 function refill(){if(following()&&one())panels.quietly(fill);paint();}
 // Escape on the picture ends what is going on there before it closes the column: a drag, the pen, then the choice.
 // A chat over the whole work covers the picture and is closed first. In the sidebar Escape means the column itself.
 const first=e=>scenes()&&!studioSidebar.isFull()&&!$('utility').contains(e.target)&&!$('side').contains(e.target)&&(down||!!$('designViewport').dataset.draw||following()&&!!chosen().length);

 // A layer is called by its name in the list, also right after it was renamed there.
 function paint(){
  const i=ready&&following()&&fits()&&one();
  if(i)panels.name(sceneDesk.labelOf(i));
 }
 function install(){
  if(panels.mode)return;
  ready=true;
  const up=()=>{down=false;if(wanted)setTimeout(follow);};
  addEventListener('pointerdown',()=>{down=true;},true);
  addEventListener('pointerup',up,true);addEventListener('pointercancel',up,true);addEventListener('blur',up);
 }
 return {install,follow,settle,leave,paint,following,refill,first,busy};
})();
