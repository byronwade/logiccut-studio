"""Check native archive, subtitle and editing exchange using generated media.

Optional --premiere-folder accepts local metadata-only public test fixtures
from Pouf/py-premiere at 726283686ea1ffe6c91ab748bba9f26a1b30b8aa. No footage,
external references or network requests are required.
"""
from pathlib import Path
import argparse
import json
import shutil
import tempfile
import zipfile
from verify_movie import Suite, check, clip, file_hash, new_movie, picture, audio
from studio_movie_exchange import extract, load, xml_root
from studio_movie import MovieError

PINNED={
    "972b768b9f591310e48ed34c985734997ab21c73796a03d1983c12213aed5c13":("05_features",1),
    "b52c419dfaa1d8823ef2a8c82165ea8d99c54ff544ad8edbc28e45e4777ef790":("07_transitions",2),
    "c39ce082bb3e1df1140521dbc5f1d55d9ea357f78af9db20cd0ec0cd20944544":("17_audio_mute",2)
}


def fail(fn,label):
    try:
        fn()
    except MovieError:
        return
    raise AssertionError(label)


def exchange(s):
    movie=new_movie("30000/1001")
    movie["clips"]=[clip("v1","camera",0,15,src=0,mute=True),
                    clip("v2","camera",15,15,src=.5,mute=True),
                    clip("a1","voice",5,20,"a","audio",src=.7),
                    clip("c",None,8,16,"x","caption",text="First line\nSecond line")]
    movie["markers"]=[{"id":"one","name":"Cutaway","at":15}]
    entries=s.entries(movie)
    for a in movie["assets"]:
        a["grant"]="fixture grant"
        a["path"]="never share the original path"
        a["rights"]={"status":"Created here","credit":"Studio test"}
    args={"movie":movie,"entries":entries}
    for profile in ["xml","fcpxml","srt","vtt"]:
        directory, info=s.request("write-"+profile,"write",{**args,"profile":profile})
        path=directory/info["name"]
        _, imported=s.request("read-"+profile,"read",{"path":str(path)})
        if profile in ["srt","vtt"]:
            cues=imported["captions"]
            check(len(cues)==1 and cues[0]["text"]==movie["clips"][-1]["text"],"caption text")
            check(abs(cues[0]["start"]-8*1001/30000)<.001,"caption timing")
        else:
            copy=imported["sequences"][0]["movie"]
            check(copy["rate"]==movie["rate"],"XML rate")
            check(len(copy["clips"])==3,"XML placement count")
            check(len(copy["markers"])==1 and copy["markers"][0]["at"]==15,"marker timing")
            check(all(x["offline"] and "path" not in x for x in copy["assets"]),"inert import references")
            shots=sorted(copy["clips"],key=lambda x:x["at"])
            check([(x["at"],x["n"]) for x in shots]==[(0,15),(5,20),(15,15)],"edit decisions")
            check(abs(shots[-1]["src"]-.5)<.05,"source trim")
        s.metrics[profile]="round trip passed"
    archive_dir, info=s.request("pack","archive",args)
    package=archive_dir/info["name"]
    raw=package.read_bytes()
    check(b"fixture grant" not in raw and b"never share" not in raw,"grants or source paths in package")
    moved=s.out/"another machine"
    moved.mkdir()
    dest=moved/package.name
    shutil.copyfile(package,dest)
    check(load(dest)["package"]["files"]==2,"manifest")
    _, unpacked=s.request("unpack","restore",{"path":str(dest)})
    returned=unpacked["movie"]
    for item in returned["assets"]:
        check(file_hash(Path(item["path"]))==s.originals[item["id"]],"restored original changed")
        check(item.get("rights",{}).get("credit")=="Studio test","metadata lost")
    reference=s.render("before",movie)
    for item in returned["assets"]:
        s.paths[item["id"]]=item["path"]
    final=s.render("after",returned)
    check(picture(reference)==picture(final),"returned pixels differ")
    check(audio(reference)==audio(final),"returned sound differs")
    altered=s.out/"changed.lcmovie"
    with zipfile.ZipFile(dest,"r") as source, zipfile.ZipFile(altered,"x") as bad:
        for f in source.namelist():
            payload=source.read(f)
            if f.startswith("media/"):
                payload=bytes([payload[0]^1])+payload[1:]
            bad.writestr(f,payload)
    safe=s.out/"reject"
    safe.mkdir()
    fail(lambda:extract(altered,safe),"damaged media accepted")
    check(not list(safe.glob("media-*")),"partial extraction retained")
    fail(lambda:xml_root(b'<!DOCTYPE xmeml [<!ENTITY label "unsafe">]><xmeml/>'),"XML entity accepted")
    s.metrics["package"]={"assets":len(returned["assets"]),"identical":True,"rejectedChange":True}


def actual(s,where):
    checked=[]
    for path in where.glob("*.prproj"):
        if path.stat().st_size>200_000:
            continue
        expected=PINNED.get(file_hash(path))
        if expected is None:
            continue
        name,count=expected
        output=load(path)
        seq=output["sequences"]
        check(len(seq)==count,"Premiere sequence count")
        for item in seq:
            data=item["movie"]
            check(data["rate"]=="30000/1001","Premiere timebase")
            check(data["width"]==64 and data["height"]==36,"Premiere resolution")
            expected=[("image",0,149)]
            if count>1:
                expected.append(("audio",149,29))
            check([(c["kind"],c["at"],c["n"]) for c in data["clips"]]==expected,"Premiere cut decisions")
            check(all(a["offline"] for a in data["assets"]),"Premiere opened referenced media")
        if count>1:
            check(any("nested" in n["message"] for n in seq[1]["notices"]),"nesting note")
        if name=="07_transitions":
            check(any("transition" in n["message"] for n in seq[0]["notices"]),"transition warning")
        checked.append(name)
    check(len(set(checked))==len(PINNED),"Pin all three public Premiere test files locally.")
    s.metrics["premiere"]=checked


if __name__=="__main__":
    parser=argparse.ArgumentParser()
    parser.add_argument("--out",required=True,type=Path)
    parser.add_argument("--premiere-folder",type=Path)
    p=parser.parse_args()
    p.out.mkdir(parents=True,exist_ok=True)
    suite=Suite(Path(tempfile.mkdtemp(prefix="exchange-",dir=p.out)).resolve())
    suite.media()
    exchange(suite)
    if p.premiere_folder:
        actual(suite,p.premiere_folder)
    suite.finish()
