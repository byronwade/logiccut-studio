'use strict';
// Visual controls produce the same scene-source settings as hand-edited web
// graphics. Style choices are enumerated and text content is always escaped.
const graphicStyle=(()=>{
 const fonts=['Segoe UI','Arial','Arial Black','Bahnschrift','Calibri','Cambria','Consolas','Georgia','Impact','Tahoma','Times New Roman','Trebuchet MS','Verdana'];
 const shapes=['Rectangle','Ellipse','Line','Triangle','Diamond','Hexagon','Star','Arrow','Freehand'];
 const clip={Triangle:'50% 0,100% 100%,0 100%',Diamond:'50% 0,100% 50%,50% 100%,0 50%',Hexagon:'24% 0,76% 0,100% 50%,76% 100%,24% 100%,0 50%',Star:'50% 0,62% 35%,98% 35%,69% 57%,80% 95%,50% 72%,20% 95%,31% 57%,2% 35%,38% 35%',Arrow:'0 33%,62% 33%,62% 0,100% 50%,62% 100%,62% 67%,0 67%'};
 const defaults={font:'Segoe UI',weight:650,leading:112,tracking:0,italic:false,uppercase:false,align:'center',shadow:0,outline:0,
  shape:'Rectangle',radius:18,stroke:0,strokeColor:'#FFFFFF',gradient:false,gradientAngle:90,border:0,backgroundOpacity:0,
  fontSize:104,padding:24,progress:50,layerOpacity:100};
 const limit=(x,min,max,fallback=0)=>Number.isFinite(Number(x))?Math.min(max,Math.max(min,Number(x))):fallback;
 const one=(list,x,d)=>list.includes(x)?x:d;
 const alpha=x=>Math.round(255*limit(x,0,100,100)/100).toString(16).padStart(2,'0');
 const color=(v,f)=>/^#[a-fA-F0-9]{6}$/.test(v)?v:f;
 function family(s){
  return 'font-family:'+one(fonts,s.font,'Segoe UI')+',Arial,sans-serif;font-weight:'+limit(s.weight,100,900,650)+';font-style:'+(s.italic?'italic':'normal')+';text-transform:'+(s.uppercase?'uppercase':'none')+
   ';letter-spacing:'+limit(s.tracking,-15,90)+'px;line-height:'+(limit(s.leading,70,220,112)/100)+';'+(s.shadow?'text-shadow:0 4px '+limit(s.shadow,0,100)+'px #000a;':'')+
   (s.outline?'-webkit-text-stroke:'+limit(s.outline,0,12)+'px '+color(s.strokeColor,'#111111')+';paint-order:stroke fill;':'');
 }
 // A shape's title is real on-screen type. Fit it into the available area
 // including the stroke. Older projects with labels use the same renderer.
 let measure;
 function labelSize(s){
  const font=one(fonts,s.font,'Segoe UI'),weight=limit(s.weight,100,900,650);
  const cap=limit(s.fontSize,8,580,64),n=String(s.title||'');
  const rows=(s.uppercase?n.toUpperCase():n).split('\\n').slice(0,32);
  if(!measure)measure=document.createElement('canvas').getContext('2d');
  measure.font=(s.italic?'italic ':'')+weight+' 100px "'+font+'", Arial, sans-serif';
  const pad=limit(s.padding,0,300)+limit(s.stroke,0,180)+limit(s.outline,0,12);
  const room=s.width*(s.shape==='Rectangle'?.98:.66)-pad*2;
  const width=Math.min(...rows.map(l=>100*(room-Math.max(0,s.tracking||0)*l.length)/Math.max(1,measure.measureText(l).width)));
  const height=(s.height*(s.shape==='Rectangle'?.98:.66)-pad*2)/(limit(s.leading,70,220,112)/100*rows.length);
  return Math.max(5,Math.floor(Math.min(cap,height,width)));
 }
 function body(s,{t,u,a,ink,base,bg}){
  const stroke=color(s.strokeColor,'#ffffff'),fill=s.gradient?'linear-gradient('+limit(s.gradientAngle,0,360,90)+'deg,'+a+','+base+')':a;
  const strokePx=limit(s.stroke,0,180),radius=limit(s.radius,0,1024);
  switch(s.template){
   case 'shape':{
    const shape=one(shapes,s.shape,'Rectangle');
    if(shape==='Freehand'){
     const points=Array.isArray(s.strokePoints)?s.strokePoints:[];
     const d=points.slice(0,900).map(p=>[limit(p?.[0],0,1)*s.width,limit(p?.[1],0,1)*s.height].join(',')).join(' ');
     return '<svg xmlns="http://www.w3.org/2000/svg" width="'+s.width+'" height="'+s.height+'"><polyline fill="none" stroke="'+a+'" stroke-width="'+(strokePx||10)+'" stroke-linejoin="round" stroke-linecap="round" points="'+d+'"/></svg>';
    }
    const style=clip[shape]?'clip-path:polygon('+clip[shape]+');':shape==='Line'?'position:absolute;top:50%;transform:translateY(-50%);height:'+Math.max(1,strokePx||8)+'px;':'border-radius:'+(shape==='Ellipse'?'50%':radius+'px')+';border:'+strokePx+'px solid '+stroke+';';
    const justify={left:'flex-start',center:'center',right:'flex-end'}[one(['left','center','right'],s.align,'center')];
    const label=t&&shape!=='Line'?'<span style="display:block;white-space:pre;text-align:'+one(['left','center','right'],s.align,'center')+';font-size:'+labelSize(s)+'px;color:'+ink+';'+family(s)+'">'+t+'</span>':'';
    const layout=label?'display:flex;align-items:center;justify-content:'+justify+';padding:'+limit(s.padding,0,300)+'px;':'';
    return '<div style="height:100%;width:100%;background:'+fill+';opacity:'+limit(s.opacity/100,0,1,1)+';'+style+layout+'">'+label+'</div>';
   }
   case 'plain':{
    const pos=one(['left','center','right'],s.align,'center');
    return '<div style="display:flex;align-items:center;width:100%;height:100%;background:'+base+alpha(s.backgroundOpacity)+';padding:'+limit(s.padding,0,300)+'px;border-radius:'+radius+'px;"><div style="width:100%;overflow:hidden;white-space:pre-wrap;text-align:'+pos+';font-size:'+limit(s.fontSize,8,580,104)+'px;'+family(s)+'">'+t+'</div></div>';
   }
   case 'meter':{
    const percent=limit(s.progress,0,100);
    return '<div style="height:100%;padding:32px 40px;background:'+bg+';border-radius:'+radius+'px;display:flex;gap:14px;flex-direction:column;justify-content:center;"><div style="display:flex;justify-content:space-between;font-size:40px"><b>'+t+'</b><span style="color:'+a+'">'+percent+'%</span></div><div style="height:15px;border-radius:40px;background:'+ink+'33"><div style="height:100%;border-radius:40px;background:'+a+';width:'+percent+'%"></div></div><span style="font-size:26px;opacity:.78">'+u+'</span></div>';
   }
  }
  throw Error('Choose a supported shape or text layer.');
 }
 function tools(wrap,fields,get,change){
  const s=get(),{field,select,flag}=roomTools;
  const styles=node('details','control-group graphic-styles');styles.append(node('summary','',s.template==='shape'?'Shape and fill':'Style'));
  styles.open=['shape','plain'].includes(s.template);
  function combo(key,title,values){
   const t=select(title,values.map(v=>Array.isArray(v)?v:[v,v]),s[key]??defaults[key],v=>change({[key]:v},key));
   fields.set(key,t);styles.append(field(title,t));
  }
  function range(key,title,a,b,step=1){
   const holder=node('span','graphic-range'),t=node('input'),value=node('input');
   t.type='range';t.min=value.min=a;t.max=value.max=b;t.step=value.step=step;value.type='number';
   t.value=value.value=s[key]??defaults[key];t.setAttribute('aria-label',title+' slider');value.setAttribute('aria-label',title+' value');
   t.oninput=()=>{value.value=t.value;change({[key]:t.valueAsNumber},key);};
   value.onchange=()=>{if(value.reportValidity()){t.value=value.value;change({[key]:t.valueAsNumber},key);}};
   holder.append(t,value);fields.set(key,t);t._numeric=value;
   const label=node('div','setting-line');label.append(node('span','',title),holder);styles.append(label);
  }
  function choice(key,title){const t=flag(s[key]??false,v=>change({[key]:v},key));fields.set(key,t);styles.append(field(title,t));}
  function picker(key,title){const t=node('input');t.type='color';t.value=s[key]??defaults[key];t.oninput=()=>change({[key]:t.value},key);fields.set(key,t);styles.append(field(title,t));}
  if(s.template==='shape'){
   combo('shape','Shape',shapes.filter(n=>n!=='Freehand'||s.strokePoints));range('radius','Corner radius',0,500);
   range('stroke','Stroke',0,120);picker('strokeColor','Stroke color');choice('gradient','Gradient');range('gradientAngle','Angle',0,360);
  }else{
   combo('font','Typeface',fonts);
   if(s.template==='plain'){
    range('fontSize','Size',8,400);combo('align','Align',[['left','Left'],['center','Center'],['right','Right']]);
    range('padding','Padding',0,220);range('backgroundOpacity','Background',0,100);range('radius','Corners',0,300);
   }
   range('weight','Weight',100,900,50);
   range('tracking','Tracking',-12,64,.5);range('leading','Line height',72,220);
   range('shadow','Shadow',0,85);range('outline','Outline',0,12,.5);picker('strokeColor','Outline color');
   choice('italic','Italic');choice('uppercase','All caps');
  }
  if(s.template==='shape'&&!['Freehand','Line'].includes(s.shape)){
   const shapeStyle=styles.open;styles.open=false;
   styles.querySelector('summary').textContent='Fill and outline';
   styles.open=shapeStyle&&!s.title;
   combo('font','Label font',fonts);range('fontSize','Maximum type size',8,400);range('weight','Label weight',100,900,50);
   combo('align','Label alignment',[['left','Left'],['center','Center'],['right','Right']]);
   range('padding','Inset',0,220);
  }
  range('layerOpacity','Layer opacity',0,100);
  wrap.append(styles);
 }
 return {defaults,fonts,shapes,family,labelSize,tools,body};
})();
