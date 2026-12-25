"""Exercise the exact transient clip selector with track changes and large sequences."""
import argparse
import json
import subprocess
from pathlib import Path


def read_fragment(fixture):
    if fixture:
        path = Path(__file__).with_name("movie-drag.patch")
        lines = path.read_text(encoding="utf-8").splitlines()
        content = "\n".join(line[1:] for line in lines if line.startswith("+ "))
        return content[:content.index("  const draft=seq.busy?")]
    content = Path("studio-ui/movie.js").read_text(encoding="utf-8")
    start = content.index(" function gestureFrame(clips,frame){")
    assert "const draft=seq.busy?gestureFrame(seq.data.clips,frame):null;" in content
    return content[start:content.index(" function showPicture(){", start)]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--fixture", action="store_true")
    args = ap.parse_args()
    prefix = "const fragment=" + json.dumps(read_fragment(args.fixture)) + ";const assert=require('node:assert/strict');"
    source = r"""
function exercise(){
const selector=Function(fragment+';return gestureFrame;')();
const results=[];
for(const n of [512,2048,4096,20000]){
 const tracks=16,frame=150;
 const data=Array.from({length:n},(_,i)=>({id:'id'+String(i),track:'track'+i%tracks,at:Math.floor(i/tracks)*10,n:10}));
 const initial=Array.from({length:tracks},(_,i)=>data.filter(c=>c.track==='track'+i));
 const edited=data.slice(),selected=initial[0].find(c=>c.at===frame);
 const selectedIndex=edited.indexOf(selected);
 edited[selectedIndex]={...selected,x:91};
 const previous=()=>{
  const out=[];
  for(const row of initial)for(const item of row){
   const c=edited.find(x=>x.id===item.id)||item;
   if(c.at<=frame&&frame<c.at+c.n)out.push(c);
  }
  return out;
 };
 let begin=performance.now();
 let active=selector(edited,frame);
 for(let repeat=0;repeat<180;repeat++)active=selector(edited,frame);
 const updated=(performance.now()-begin)/181;
 const current=Array.from(active.values()).flat();
 assert.equal(current.length,tracks);
 let old;
 if(n<=4096){
  begin=performance.now();const prior=previous();old=performance.now()-begin;
  assert.equal(JSON.stringify(prior),JSON.stringify(current));
 }
 assert.equal(active.get(selected.track)[0].x,91);
 edited[selectedIndex]={...selected,track:'track3',at:148,n:15};
 const shifted=selector(edited,frame);
 assert(!shifted.has(selected.track));
 assert.equal(shifted.get('track3')[0].id,selected.id);
 assert.equal(shifted.get('track3').length,2);
 assert.equal(selector(edited,163).get('track3').length,1);
 results.push({n,old,updatedMs:Math.round(updated*1000)/1000});
}
return results;
}
console.log(JSON.stringify(exercise(),null,2));
"""
    result = subprocess.run(["node", "-e", prefix + source], check=True, timeout=20,
                            stdout=subprocess.PIPE, encoding="utf-8",
                            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
    print(result.stdout)


if __name__ == "__main__":
    main()
