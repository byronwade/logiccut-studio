'use strict';
// A read-only release snapshot. Never change task status based on local usage.
const featureList=(()=>{
 let snapshot;
 const clean=value=>String(value||'').toLocaleLowerCase().normalize('NFKD').replace(/[^\p{L}\p{N}]+/gu,' ').trim();
 function choose(label,id,options){
  const el=node('select');el.id=id;el.setAttribute('aria-label',label);
  for(const [value,name] of options){const o=node('option','',name);o.value=value;el.append(o);}
  return el;
 }
 function row(f){
  const d=node('details','build-feature'),header=node('summary');
  d.dataset.feature=f.id;d.dataset.state=f.state;
  const id=node('code','',f.id),title=node('strong','',f.title),status=node('span','feature-state',f.state);
  header.append(id,title,status);d.append(header);
  d.ontoggle=()=>{
   if(!d.open||d.childElementCount>1)return;
   const info=node('div','feature-checks');
   info.append(node('div','feature-area',f.group+'  ·  '+f.priority));
   for(const [key,name] of [['Scope','Scope'],['Verify','Test'],['Evidence','Results'],['Notes','Notes']]){
    if(!f[key])continue;
    const text=f[key].startsWith('Claimed by ')?'In development on a separate branch. Integration and verification are pending.':f[key];
    const entry=node('p');entry.append(node('b','',name),node('span','',text));info.append(entry);
   }
   d.append(info);
  };
  return d;
 }
 async function mount(host){
  if(!native)throw Error('Open the desktop app to review this build.');
  snapshot??=JSON.parse(await native('studio_feature_list'));
  const groups=[...new Map(snapshot.map(r=>[r.area,r.group]))];
  const box=node('section','feature-browser'),filters=node('div','feature-filters');
  const query=node('input');query.type='search';query.id='featureSearch';query.autocomplete='off';
  query.placeholder='Find a feature or test';query.setAttribute('aria-label','Search features');
  const area=choose('Feature group','featureGroup',[['','All areas'],...groups]);
  const status=choose('Progress','featureState',[['','All states'],['open','Open'],...['In progress','Partial','Checked','Planned'].map(k=>[k,k])]);
  filters.append(query,area,status);
  const list=node('div','feature-results');
  const count=node('output','feature-count');
  count.setAttribute('aria-live','polite');
  const footer=node('footer','feature-foot');
  footer.append(node('span','muted','Snapshot at build time'),count);
  box.append(filters,list,footer);
  const rows=snapshot.map(f=>({data:f,index:clean(Object.values(f).join(' ')),el:row(f)}));
  const none=node('div','feature-empty');
  const reset=()=>{query.value=area.value=status.value='';update();query.focus();};
  none.append(node('span','muted','No matching features'),button('Clear filters','Clear filters',reset));
  const columns=[];
  for(const [a,name] of groups){
   const group=node('section','feature-group'),items=rows.filter(r=>r.data.area===a);
   group.append(node('h3','',name),...items.map(r=>r.el));
   columns.push({group,items});list.append(group);
  }
  list.append(none);
  function update(){
   const words=clean(query.value).split(' '),scope=area.value,filter=status.value;
   const code=/^[A-Z]+[- ]\d{2,}$/i.test(query.value.trim())?query.value.trim().toUpperCase().replace(' ','-'):null;
   let total=0;
   for(const {group,items} of columns){
    const before=total;
    for(const {data,index,el}of items){
     const match=(!scope||scope===data.area)&&(!filter||(filter==='open'?data.state!=='Checked':data.state===filter))&&(code?data.id===code:words.every(w=>index.includes(w)));
     if(match)total++;
     if(el.hidden===match)el.hidden=!match;
    }
    group.hidden=before===total;
   }
   none.hidden=total>0;
   count.textContent=total+' of '+rows.length;
   list.scrollTop=0;
  }
  for(const f of [query,area,status])f.oninput=update;
  box.addEventListener('keydown',event=>{
   if(event.ctrlKey||event.altKey||event.metaKey)return;
   if(event.key==='/'&&event.target!==query){event.preventDefault();query.focus();query.select();}
   else if(event.key==='Escape'&&event.target===query&&query.value){event.stopPropagation();event.preventDefault();query.value='';update();}
   else if((event.key==='ArrowDown'||event.key==='Enter')&&event.target===query){
    event.preventDefault();const first=list.querySelector('.build-feature:not([hidden])');
    if(first){first.querySelector('summary').focus();if(event.key==='Enter')first.open=true;}
   }
  });
  update();host.append(box);
 }
 return {mount};
})();
