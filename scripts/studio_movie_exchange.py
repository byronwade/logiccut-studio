"""Local editorial interchange. References are inert until the editor relinks them.

Movie XML never provides paths to the media worker. A restored .lcmovie contains
only numbered media members, verified against a manifest before use.
"""
from __future__ import annotations

import copy
import gzip
import hashlib
import json
import os
from pathlib import Path, PureWindowsPath
import re
import shutil
import uuid
import xml.etree.ElementTree as ET
from fractions import Fraction
from urllib.parse import unquote
from zipfile import ZipFile, ZIP_STORED, BadZipFile

from studio_movie import (
    AUDIO, FPS, IMAGE, PROJECT, VIDEO, MAX_SECONDS, MAX_CLIPS, MAX_ASSETS, MAX_TRACKS,
    MovieError, entries, local, num, number, publish, require, safe_id,
)

TICKS = 254_016_000_000
MAX_DOCUMENT = 32 * 1024 * 1024
MEDIA = AUDIO | VIDEO | IMAGE
PACKAGE = "logiccut.movie.package/1"
MODE = "logiccut.movie/1"
NLE_WARNING = ("Review trims, linking and sound before exporting. Effects, channel maps, transitions, "
               "speed ramps, masks, native graphics and application metadata may need rebuilding.")


def label(value, fallback="Untitled", length=120):
    return (re.sub(r"[\x00-\x1f]+", " ", str(value or "")).strip() or fallback)[:length]


def leaf(text, fallback="Offline clip"):
    return label(PureWindowsPath(unquote(str(text or ""))).name, fallback, 255)


def unique():
    return uuid.uuid4().hex[:16]


def read_document(path):
    with path.open("rb") as f:
        packed = f.read(2) == b"\x1f\x8b"
    try:
        with (gzip.open if packed else open)(path, "rb") as src:
            data = src.read(MAX_DOCUMENT+1)
    except (OSError, EOFError) as exc:
        raise MovieError("This project could not be decompressed. Export a Final Cut XML timeline from the original app.") from exc
    require(len(data) <= MAX_DOCUMENT, "Export an individual sequence under 32 MB.")
    return data


def xml_root(data):
    # Accept the empty, named XMEML / FCPXML declaration. No external identifiers,
    # internal subsets, entities or other DTDs are relevant to an edit list.
    if data.startswith((b"\xff\xfe", b"\xfe\xff")):
        data = data.decode("utf-16")
    else:
        data = data.decode("utf-8-sig")
    data = re.sub(r"<!DOCTYPE\s+(?:xmeml|fcpxml)\s*>", "", data, flags=re.I)
    require(not re.search(r"<!\s*(?:ENTITY|DOCTYPE)", data, re.I) and "\x00" not in data, "Open a plain project XML without linked definitions.")
    try:
        root = ET.fromstring(data)
    except ET.ParseError as exc:
        raise MovieError("This project is not a supported XML document. In Premiere Pro, export Final Cut Pro XML.") from exc
    stack = [(root,0)]
    count = 0
    while stack:
        element,depth = stack.pop()
        count += 1
        require(depth<=128 and count<=350000, "Export a smaller sequence for this edit.")
        stack.extend((child,depth+1) for child in element)
    return root


def exact(value, default=0):
    try:
        s=str(value)
        if s.endswith("s"):
            s=s[:-1]
        if not re.fullmatch(r"-?\d{1,16}(?:[./]\d{1,16})?",s):
            return Fraction(default)
        return Fraction(s)
    except (ValueError,ZeroDivisionError,TypeError):
        return Fraction(default)


def close_rate(fps):
    return min(FPS, key=lambda r:abs(Fraction(r)-fps))


def document(title,rate="30",width=1920,height=1080):
    def size(v,default):
        x=round(number(v,default))
        return x+x%2 if 16<=x<=8192 else default
    width,height=size(width,1920),size(height,1080)
    require(width*height<=8192*4320, "Import a sequence no larger than 8K.")
    return {"format":MODE,"title":label(title),"rate":rate,"width":width,"height":height,
            "background":"#000000","master":0,"duck":False,"limiter":True,
            "tracks":[],"clips":[],"assets":[],"markers":[]}


class Sequence:
    def __init__(self,title,fps,width=1920,height=1080):
        rate=close_rate(fps)
        self.movie=document(title,rate,width,height)
        self.fps=Fraction(rate)
        self.lanes={}
        self.files={}
        self.notices={}
        self.groups={}
        if self.fps!=fps:
            self.note("Frame rate rounded to the nearest supported sequence rate.")

    def note(self,text,n=1):
        if n>0:
            self.notices[text]=self.notices.get(text,0)+n

    def layer(self,tag,role,name="",mute=False,hidden=False):
        if tag in self.lanes:
            return self.lanes[tag]
        require(len(self.lanes)<MAX_TRACKS,"Limit an imported edit to 128 tracks.")
        result={"id":unique(),"name":label(name,role.capitalize()),"role":role,"gain":0,"pan":0,
                "locked":False,"mute":bool(mute),"hidden":bool(hidden),"solo":False}
        self.movie["tracks"].append(result)
        self.lanes[tag]=result
        return result

    def locate(self,reference,name,kind,source=0,duration=0):
        # A hash disambiguates matching file names in different bins without
        # retaining network locations, usernames or full source paths.
        identity=hashlib.sha256(str(reference or name).encode("utf-8")).hexdigest()[:24]
        basename=leaf(reference,leaf(name))
        ext=Path(basename).suffix.lower()[1:]
        actual="image" if ext in IMAGE else ("audio" if ext in AUDIO else ("video" if ext in VIDEO else kind))
        if identity not in self.files:
            require(len(self.files)<MAX_ASSETS,"Limit an edit to 4,096 source files.")
            entry={"id":unique(),"kind":actual,"name":basename,"offline":True,"width":self.movie["width"],
                   "height":self.movie["height"],"duration":.001,"audio":[],"locator":identity,"codec":"Offline"}
            self.files[identity]=entry
            self.movie["assets"].append(entry)
        entry=self.files[identity]
        if actual=="video":
            entry["kind"]="video"
        if kind=="audio" and not entry["audio"]:
            entry["audio"]=[{"channels":2}]
        entry["duration"]=max(entry["duration"],float(min(MAX_SECONDS,source+duration)))
        return entry

    def base(self,track,start,length):
        require(len(self.movie["clips"])<MAX_CLIPS,"Limit a sequence to 20,000 clips.")
        at=max(0,round(start*self.fps))
        frames=round((start+length)*self.fps)-at
        if frames<=0 or at+frames>round(MAX_SECONDS*self.fps):
            self.note("Skipped a placement outside the 24-hour timeline or shorter than one frame.")
            return None
        return {"id":unique(),"track":track["id"],"at":at,"n":frames,
                "w":self.movie["width"],"h":self.movie["height"],"x":0,"y":0}

    def item(self,track,start,length,name,reference,source,kind,*,mute=False,hidden=False,speed=1,has_sound=False):
        c=self.base(track,start,length)
        if c is None:
            return
        if not reference:
            self.note("The place of an original file is missing. Find it by name.")
        if kind=="image" or Path(leaf(reference)).suffix.lower()[1:] in IMAGE:
            source=0
        asset=self.locate(reference,name,kind,source,length)
        if has_sound and not asset["audio"]:
            asset["audio"]=[{"channels":2}]
        if kind!="audio":
            kind=asset["kind"]
        src=max(0,float(source))
        c.update(kind=kind,asset=asset["id"],name=label(name,asset["name"]),src=src,
                 mute=bool(mute),hidden=bool(hidden),audioTrack=0,speed=float(speed),fit="contain")
        if kind!="image":
            key=(asset["id"],c["at"],c["n"],round(src*self.fps))
            if key in self.groups and self.groups[key]["kind"]!=kind:
                other=self.groups[key]
                other["group"]=c["group"]=other.get("group") or unique()
            else:
                self.groups[key]=c
        self.movie["clips"].append(c)
        return c

    def title(self,start,length,text,kind="caption"):
        track=self.layer(kind,"title","Captions" if kind=="caption" else "Titles")
        c=self.base(track,start,length)
        if not c:
            return
        w,h=self.movie["width"],self.movie["height"]
        c.update(kind=kind,text=text[:4096] or "Title",color="#FFFFFF",background="#000000",
                 backgroundOpacity=.72 if kind=="caption" else 0,font="Sans" if kind=="caption" else "Bold",
                 size=max(4,round(h*(.043 if kind=="caption" else .08))),align="center",w=round(w*.9),
                 x=round(w*.05),y=round(h*(.76 if kind=="caption" else .4)),h=round(h*.18))
        self.movie["clips"].append(c)

    def finish(self):
        if not self.movie["tracks"]:
            self.layer("v","picture")
        return {"movie":self.movie,"notices":[{"message":s,"count":n} for s,n in self.notices.items()]}


def legacy_rate(node,default=Fraction(30)):
    base=exact(node.findtext("rate/timebase"),default)
    return base*1000/1001 if node.findtext("rate/ntsc","FALSE").upper()=="TRUE" else base


def legacy_xml(root):
    refs={f.get("id"):f for f in root.iter("file") if f.get("id") and f.findtext("pathurl")}
    movies=[]
    for seq in root.iter("sequence"):
        if seq.find("media") is None:
            continue
        sr=legacy_rate(seq)
        require(sr>0,"Unknown XML sequence rate.")
        out=Sequence(seq.findtext("name"),sr,seq.findtext("media/video/format/samplecharacteristics/width"),seq.findtext("media/video/format/samplecharacteristics/height"))
        for kind in ("video","audio"):
            sound=kind=="audio"
            for i,t in enumerate(seq.findall("media/"+kind+"/track")):
                muted=t.findtext("enabled","TRUE").upper()=="FALSE"
                role="dialogue" if sound else "picture"
                track=out.layer((kind,i),role,t.findtext("name") or ("Audio " if sound else "Video ")+str(i+1),muted and sound,muted and not sound)
                items=[x for x in t if x.tag in ("clipitem","transitionitem","generatoritem")]
                for j,c in enumerate(items):
                    if c.tag!="clipitem":
                        out.note("Review transitions and generated titles from the original timeline.")
                        continue
                    first=exact(c.findtext("start"))
                    last=exact(c.findtext("end"))
                    if first<0 and j:
                        first=exact(items[j-1].findtext("start"))
                    if last<0 and j+1<len(items):
                        last=exact(items[j+1].findtext("end"))
                    if c.find("sequence") is not None:
                        out.note("A nested sequence is available separately. Place its render at this cut.")
                        continue
                    rate=legacy_rate(c,sr)
                    if rate<=0:
                        rate=sr
                    source=exact(c.findtext("in"))/rate
                    ref=c.find("file")
                    if ref is None:
                        out.note("Missing clip file reference.")
                        continue
                    ref=refs.get(ref.get("id"),ref)
                    name=c.findtext("name") or ref.findtext("name")
                    loc=ref.findtext("pathurl") or name
                    disabled=c.findtext("enabled","TRUE").upper()=="FALSE"
                    out.item(track,first/sr,(last-first)/sr,name,loc,source,kind,
                             mute=not sound or disabled,hidden=disabled and not sound)
                    out.note("Review unsupported XML filters or effects.",len(c.findall("filter")))
        for m in seq.findall("marker"):
            out.movie["markers"].append({"id":unique(),"at":max(0,round(exact(m.findtext("in"))*out.fps/sr)),
                                        "name":label(m.findtext("name"),"Marker")})
        movies.append(out.finish())
        require(len(movies)<=128,"Export fewer sequences in one XML.")
    return movies


def final_cut(root):
    resources={x.get("id"):x for x in root.findall("./resources/*") if x.get("id")}
    movies=[]
    for project in root.iter("project"):
        seq=project.find("sequence")
        if seq is None:
            continue
        fmt=resources.get(seq.get("format"),{})
        period=exact(fmt.get("frameDuration"),Fraction(1,30))
        require(period>0,"Unknown Final Cut sequence rate.")
        out=Sequence(project.get("name"),1/period,fmt.get("width"),fmt.get("height"))
        def walk(parent,offset,origin,depth=0):
            require(depth<40,"Simplify the nesting of this Final Cut project.")
            cursor=origin
            for node in parent:
                lane=int(number(node.get("lane"),0))
                local_start=exact(node.get("offset"),cursor)
                start=offset+local_start-origin
                source=exact(node.get("start"))
                duration=exact(node.get("duration"))
                if not lane:
                    cursor=local_start+duration
                if node.tag in {"video","audio","asset-clip"}:
                    asset=resources.get(node.get("ref"))
                    if asset is None:
                        out.note("Missing Final Cut media reference.")
                        continue
                    reference=asset.get("src") or next((x.get("src") for x in asset.findall("media-rep") if x.get("kind")=="original-media"),None)
                    has_audio=asset.get("hasAudio")=="1"
                    audio=node.tag=="audio" or (asset.get("hasVideo")!="1" and has_audio)
                    role="dialogue" if audio else "picture"
                    layer=out.layer((lane,role),role,("Audio " if audio else "Picture ")+str(abs(lane) or 1))
                    src=source-exact(asset.get("start"))
                    c=out.item(layer,start,duration,node.get("name") or asset.get("name"),reference,
                               max(0,src),"audio" if audio else "video",mute=node.get("enabled")=="0" or node.tag=="video",
                               hidden=node.get("enabled")=="0" and not audio,has_sound=has_audio)
                    volume=node.find("adjust-volume")
                    if c and volume is not None:
                        c["gain"]=max(-60,min(18,number(volume.get("amount","0").removesuffix("dB"))))
                    if src<0:
                        out.note("Review source in-points before the original media start.")
                elif node.tag in ("title","caption"):
                    text="\n".join("".join(n.itertext()).strip() for n in node.findall("text"))
                    out.title(start,duration,text or node.get("name","Title"),node.tag)
                    out.note("Recreated text as an editable Studio title. Review the original style.")
                elif node.tag=="marker":
                    out.movie["markers"].append({"id":unique(),"at":max(0,round((offset+source-origin)*out.fps)),
                                                 "name":label(node.get("value"),"Marker")})
                elif node.tag in ("transition","ref-clip","mc-clip","sync-clip","audition","filter-video","filter-audio","timeMap","adjust-transform"):
                    out.note("Review unsupported "+node.tag+" items in Final Cut.")
                if node.tag in ("gap","clip","asset-clip","spine","video","audio"):
                    walk(node,start,source,depth+1)
        spine=seq.find("spine")
        if spine is not None:
            walk(spine,0,exact(seq.get("tcStart")))
        indexes={value["id"]:key[0] for key,value in out.lanes.items() if isinstance(key,tuple)}
        out.movie["tracks"].sort(key=lambda t:indexes.get(t["id"],10000))
        movies.append(out.finish())
        require(len(movies)<=128,"Export fewer Final Cut projects in one XML.")
    return movies


def premiere(root):
    # Resolve object links inside the project only. Nested sequences are expanded
    # onto child lanes and timing is clipped against each parent placement.
    refs={key:n for n in root if (key:=n.get("ObjectID") or n.get("ObjectUID"))}
    sequences=root.findall("Sequence")
    require(len(sequences)<=128,"Export fewer Premiere sequences at once.")
    result=[]
    def ref(parent,path):
        link=parent.find(path) if parent is not None else None
        return refs.get(link.get("ObjectRef") or link.get("ObjectURef")) if link is not None else None
    def groups(seq):
        return [g for link in seq.findall("TrackGroups/TrackGroup")
                if (g:=ref(link,"Second")) is not None and g.tag in ("AudioTrackGroup","VideoTrackGroup")]
    def tick(node,field):
        return exact(node.findtext(field))/TICKS if node is not None else Fraction()
    def flagged(node,fields):
        return any(node.findtext(field,"").lower() in {"true","1"} for field in fields)
    for sequence in sequences:
        picture=next((g for g in groups(sequence) if g.tag=="VideoTrackGroup"),None)
        tb=tick(picture,"TrackGroup/FrameRate")
        size=picture.findtext("FrameRect","") if picture is not None else ""
        values=size.split(",")
        width,height=values[-2:] if len(values)==4 else (1920,1080)
        out=Sequence(sequence.findtext("Name"),1/tb if tb else 30,width,height)
        visited=0
        def process(seq,offset=Fraction(),origin=Fraction(),last=Fraction(MAX_SECONDS),kind=None,parents=(),base=""):
            nonlocal visited
            seq_id=seq.get("ObjectUID") or seq.get("ObjectID")
            if seq_id in parents or len(parents)>=12:
                out.note("Stopped at a repeated or deeply nested Premiere sequence.")
                return
            ancestors=(*parents,seq_id)
            for group in groups(seq):
                audio=group.tag=="AudioTrackGroup"
                media_type="audio" if audio else "video"
                if kind and media_type!=kind:
                    continue
                links=group.findall("TrackGroup/Tracks/Track")
                for i,link in enumerate(links):
                    actual=refs.get(link.get("ObjectURef") or link.get("ObjectRef"))
                    if actual is None:
                        out.note("An offline sequence track could not be resolved.")
                        continue
                    cliptrack=actual.find("ClipTrack")
                    if cliptrack is None:
                        continue
                    items=cliptrack.findall("ClipItems/TrackItems/TrackItem")
                    if not items:
                        continue
                    name=cliptrack.findtext("Track/Name") or ("Audio " if audio else "Video ")+str(i+1)
                    layer=None
                    lane=base+name
                    track_off=flagged(cliptrack,["Track/IsMuted","Track/Muted","Track/IsDisabled"])
                    for item in items:
                        visited+=1
                        require(visited<=50000,"Simplify this nested sequence before importing.")
                        part=refs.get(item.get("ObjectRef"))
                        body=part.find("ClipTrackItem") if part is not None else None
                        if body is None:
                            out.note("A timeline item could not be resolved.")
                            continue
                        first=tick(body,"TrackItem/Start")
                        end=tick(body,"TrackItem/End")
                        start=max(first,origin)
                        tail=min(end,last)
                        if start>=tail:
                            continue
                        placement=offset+start-origin
                        length=tail-start
                        sub=ref(body,"SubClip")
                        clip=ref(sub,"Clip")
                        content=ref(clip,"Clip/Source")
                        if content is None:
                            out.note("An unsupported source or placeholder left an empty range.")
                            continue
                        clip_in=tick(clip,"Clip/InPoint")
                        clip_out=tick(clip,"Clip/OutPoint")
                        src=max(0,clip_in)+start-first
                        disabled=flagged(body,["TrackItem/IsDisabled","TrackItem/Disabled","IsDisabled"])
                        if content.tag.endswith("SequenceSource"):
                            child=ref(content,"SequenceSource/Sequence")
                            if child is None:
                                out.note("Missing nested sequence.")
                                continue
                            out.note("Expanded a nested sequence into editable child clips.")
                            process(child,placement,src,src+length,media_type,ancestors,
                                    lane+" / "+label(child.findtext("Name"))+" / ")
                            continue
                        media=ref(content,"MediaSource/Media")
                        if media is None:
                            out.note("Review a generated item or missing media object.")
                            continue
                        filename=media.findtext("ActualMediaFilePath") or media.findtext("FilePath") or media.findtext("RelativePath") or media.findtext("Title")
                        clipname=sub.findtext("Name") or media.findtext("Title")
                        still=Path(leaf(filename)).suffix.lower()[1:] in IMAGE
                        if layer is None:
                            layer=out.layer((base,media_type,i),"dialogue" if audio else "picture",lane,
                                            mute=track_off and audio,hidden=track_off and not audio)
                        if clip_out>clip_in and not still and abs((clip_out-clip_in)-(end-first))>1/out.fps:
                            out.note("The source duration differs from the cut. Review time remapping.")
                        out.item(layer,placement,length,clipname,filename,0 if still else src,media_type,
                                 mute=not audio or disabled,hidden=disabled and not audio)
                    out.note("Recreate transitions over the original cut points.",
                             len(cliptrack.findall("TransitionItems/TrackItems/TrackItem")))
        process(sequence)
        for node,notice in (("VideoFilterComponent","Video effects need a separate pass."),
                            ("AudioFilterComponent","Audio effects need a separate pass."),
                            ("CaptionTrackItem","Import captions from a subtitle sidecar.")):
            out.note(notice,len(root.findall(node)))
        result.append(out.finish())
    return result


def read_captions(data,path):
    try:
        text=data.decode("utf-8-sig") if not data.startswith((b"\xff\xfe",b"\xfe\xff")) else data.decode("utf-16")
    except UnicodeError as exc:
        raise MovieError("Save the subtitle file as UTF-8 or UTF-16.") from exc
    def seconds(s):
        parts=s.replace(",",".").split(":")
        total=Fraction()
        for n in parts:
            total=total*60+exact(n)
        return total
    pattern=r"((?:\d+:)?\d{1,2}:\d\d[.,]\d{1,3})[ \t]*-->[ \t]*((?:\d+:)?\d{1,2}:\d\d[.,]\d{1,3})"
    cues=[]
    for block in re.split(r"\n[ \t]*\n",text.replace("\r\n","\n").replace("\r","\n")):
        rows=block.splitlines()
        for i,s in enumerate(rows[:2]):
            match=re.match(pattern,s.strip())
            if match:
                start,end=map(seconds,match.groups())
                content=re.sub(r"<[^>\n]{1,80}>","","\n".join(rows[i+1:])).strip()
                if end>start and content:
                    cues.append({"start":float(start),"end":float(end),"text":content[:4096]})
                break
        require(len(cues)<=MAX_CLIPS,"Import up to 20,000 captions at a time.")
    require(cues,"No timed captions found. Open an SRT or WebVTT file.")
    return {"format":path.suffix[1:].upper(),"captions":cues,"warnings":["Caption timing and text only. Review placement, wrapping and styling."]}


def load(path):
    ext=path.suffix.lower()[1:]
    if ext=="lcmovie":
        return extract(path, None)
    data=read_document(path)
    if ext in ("srt","vtt"):
        return read_captions(data,path)
    root=xml_root(data)
    if root.tag=="PremiereData":
        movies=premiere(root)
        name="Premiere Pro"
    elif root.tag in ("xmeml","sequence"):
        movies=legacy_xml(root)
        name="Premiere / Final Cut XML"
    elif root.tag=="fcpxml":
        movies=final_cut(root)
        name="Final Cut Pro"
    else:
        raise MovieError("Open an XML sequence or FCPXML project. Other XML documents are not movie timelines.")
    require(movies,"No sequences found. Export a timeline from the original app.")
    response={"format":name,"sequences":movies,"warnings":[NLE_WARNING,
        "Media is offline until you choose the local originals. No external file has been opened."]}
    require(len(json.dumps(response,ensure_ascii=False).encode())<=MAX_DOCUMENT,"Export fewer sequences at a time.")
    return response


def stamp(value):
    n=Fraction(value).limit_denominator(1_000_000_000)
    return str(n)+"s"


def writer_assets(movie,paths):
    assets=entries(movie["assets"],"media",MAX_ASSETS)
    res={}
    warnings=[]
    for key,asset in assets.items():
        if key not in paths:
            warnings.append("Skipped offline source "+leaf(asset.get("name")))
            continue
        res[key]=paths[key]
    return assets,res,warnings


def write_final(movie,paths):
    assets,res,warnings=writer_assets(movie,paths)
    rate=Fraction(movie["rate"])
    span=max((x["at"]+x["n"] for x in movie["clips"]),default=0)
    require(span>0,"Add a timeline clip first.")
    out=ET.Element("fcpxml",version="1.10")
    resources=ET.SubElement(out,"resources")
    ET.SubElement(resources,"format",id="r1",frameDuration=stamp(1/rate),
                  width=str(movie["width"]),height=str(movie["height"]))
    ids={}
    for i,(key,path) in enumerate(res.items(),start=2):
        a=assets[key]
        ids[key]="r"+str(i)
        values={"id":ids[key],"name":leaf(path.name),"start":"0s","duration":stamp(a["duration"])}
        if a["kind"]!="audio":
            values.update(hasVideo="1",format="r1")
        if a.get("audio"):
            values.update(hasAudio="1",audioSources=str(len(a["audio"])),audioChannels=str(int(a["audio"][0].get("channels",2))))
        node=ET.SubElement(resources,"asset",**values)
        ET.SubElement(node,"media-rep",kind="original-media",src=path.as_uri())
    lib=ET.SubElement(out,"library")
    event=ET.SubElement(lib,"event",name="LogicCut")
    project=ET.SubElement(event,"project",name=label(movie["title"]))
    sequence=ET.SubElement(project,"sequence",format="r1",duration=stamp(span/rate),tcStart="0s",tcFormat="NDF",audioLayout="stereo",audioRate="48k")
    gap=ET.SubElement(ET.SubElement(sequence,"spine"),"gap",name="Timeline",offset="0s",start="0s",duration=stamp(span/rate))
    tracks=list(movie["tracks"])
    for i,track in enumerate(tracks,start=1):
        for c in sorted((v for v in movie["clips"] if v["track"]==track["id"]),key=lambda x:x["at"]):
            if c.get("asset") not in ids:
                warnings.append("A title, generator or offline clip is absent. Export a reference movie for appearance.")
                continue
            audio=c["kind"]=="audio"
            attrs={"name":label(c.get("name") or assets[c["asset"]].get("name")),
                   "ref":ids[c["asset"]],"lane":str(-i if audio else i),"offset":stamp(c["at"]/rate),
                   "start":stamp(c.get("src",0)),"duration":stamp(c["n"]/rate)}
            if audio and (track.get("mute") or c.get("mute")) or not audio and (track.get("hidden") or c.get("hidden")):
                attrs["enabled"]="0"
            only_picture=not audio and (c.get("mute") or track.get("mute"))
            tag="audio" if audio else "video" if only_picture else "asset-clip"
            node=ET.SubElement(gap,tag,**attrs)
            if c.get("gain") and tag!="video":
                ET.SubElement(node,"adjust-volume",amount=f"{c['gain']:.2f}dB")
    for m in movie.get("markers",[]):
        ET.SubElement(gap,"marker",start=stamp(m["at"]/rate),duration=stamp(1/rate),value=label(m.get("name")))
    warnings.append("Exports original file references, sequence timing, simple volume, markers and track placement. Check lane order and mute states in the receiving app.")
    return out,warnings


def child(node,tag,value):
    x=ET.SubElement(node,tag)
    x.text=str(value)
    return x


def legacy_tag(node,fps):
    rate=ET.SubElement(node,"rate")
    child(rate,"timebase",round(fps))
    child(rate,"ntsc","TRUE" if fps.denominator==1001 else "FALSE")


def write_legacy(movie,paths):
    assets,res,warnings=writer_assets(movie,paths)
    fps=Fraction(movie["rate"])
    root=ET.Element("xmeml",version="5")
    seq=ET.SubElement(root,"sequence",id="sequence-1")
    child(seq,"name",label(movie["title"]))
    child(seq,"duration",max((c["at"]+c["n"] for c in movie["clips"]),default=0))
    legacy_tag(seq,fps)
    media=ET.SubElement(seq,"media")
    refs={}
    k=0
    for scope in ("video","audio"):
        sound=scope=="audio"
        side=ET.SubElement(media,scope)
        if not sound:
            format_node=ET.SubElement(ET.SubElement(side,"format"),"samplecharacteristics")
            legacy_tag(format_node,fps)
            child(format_node,"width",movie["width"])
            child(format_node,"height",movie["height"])
        for t in movie["tracks"]:
            layer=None
            for c in sorted((v for v in movie["clips"] if v["track"]==t["id"]),key=lambda x:x["at"]):
                tag=c.get("asset")
                if tag not in res:
                    warnings.append("Export a reference movie for titles, generators and unavailable media.")
                    continue
                a=assets[tag]
                if sound:
                    if not a.get("audio") or c.get("mute") or t.get("mute"):
                        continue
                elif c["kind"]=="audio":
                    continue
                if layer is None:
                    layer=ET.SubElement(side,"track")
                    child(layer,"name",label(t.get("name"),scope))
                k+=1
                item=ET.SubElement(layer,"clipitem",id=f"clipitem-{k}")
                child(item,"name",label(c.get("name") or a.get("name")))
                local=Fraction(close_rate(exact(a.get("fps"),fps))) if a["kind"]=="video" else fps
                legacy_tag(item,local)
                child(item,"enabled","FALSE" if c.get("hidden") and not sound else "TRUE")
                child(item,"start",c["at"])
                child(item,"end",c["at"]+c["n"])
                first=round(c.get("src",0)*local)
                child(item,"in",first)
                child(item,"out",first+round(c["n"]/fps*local))
                if tag in refs:
                    ET.SubElement(item,"file",id=refs[tag])
                else:
                    refs[tag]="file-"+str(len(refs)+1)
                    source=ET.SubElement(item,"file",id=refs[tag])
                    child(source,"name",res[tag].name)
                    child(source,"pathurl",res[tag].as_uri())
                    legacy_tag(source,local)
                    child(source,"duration",round(a["duration"]*local))
                origin=ET.SubElement(item,"sourcetrack")
                child(origin,"mediatype",scope)
                child(origin,"trackindex",1+(c.get("audioTrack",0) if sound else 0))
    for m in movie.get("markers",[]):
        target=ET.SubElement(seq,"marker")
        child(target,"name",label(m.get("name")))
        child(target,"in",m["at"])
        child(target,"out",-1)
    warnings.append("Picture and sound are separate in the XML. Verify linking and channel routing after import.")
    return root,warnings


def write_timeline(movie,paths,profile,work):
    if profile in ("srt","vtt"):
        def clock(n):
            ms=round(n*1000/Fraction(movie["rate"]))
            h,r=divmod(ms,3600000)
            minute,r=divmod(r,60000)
            sec,ms=divmod(r,1000)
            return f"{h:02}:{minute:02}:{sec:02}{',' if profile=='srt' else '.'}{ms:03}"
        visible={t["id"] for t in movie["tracks"] if not t.get("hidden")}
        cues=sorted((x for x in movie["clips"] if x["kind"]=="caption" and not x.get("hidden") and x["track"] in visible),
                    key=lambda x:x["at"])
        require(cues,"Add captions before exporting a subtitle file.")
        lines=["WEBVTT",""] if profile=="vtt" else []
        for i,c in enumerate(cues,1):
            lines.extend([str(i),clock(c["at"])+" --> "+clock(c["at"]+c["n"]),
                          re.sub(r"\n{2,}","\n",c["text"].replace("\r","").strip()),""])
        file=work/("Captions."+profile)
        file.write_text("\n".join(lines)+"\n",encoding="utf-8",newline="\n")
        return {"name":file.name,"count":len(cues),"warnings":["Timed text only. Review line wrapping in the player."]}
    require(profile in ("xml","fcpxml"),"Choose a timeline XML or caption format.")
    root,warnings=(write_legacy if profile=="xml" else write_final)(movie,paths)
    ET.indent(root)
    file=work/("Sequence."+profile)
    with file.open("xb") as out:
        out.write(f'<?xml version="1.0" encoding="UTF-8"?>\n<!DOCTYPE {root.tag}>\n'.encode())
        out.write(ET.tostring(root,encoding="utf-8"))
    return {"name":file.name,"warnings":[*dict.fromkeys(warnings),NLE_WARNING]}


def project_only(value,depth=0):
    """Remove open-file grants and transients in either direction."""
    require(depth<=16,"Keep the movie document shallow.")
    if isinstance(value,dict):
        ignore={"grant","path","url","secret","token","thumb","peaks","offline","poster","__proto__","constructor","prototype"}
        return {k:project_only(v,depth+1) for k,v in value.items() if k.lower() not in ignore}
    if isinstance(value,list):
        return [project_only(v,depth+1) for v in value]
    return value


def checksum(source,target,callback):
    digest=hashlib.sha256()
    total=0
    while chunk:=source.read(1024*1024):
        digest.update(chunk)
        target.write(chunk)
        total+=len(chunk)
        callback(len(chunk))
    return total,digest.hexdigest()


def meter(work,size):
    done=0
    next_report=0
    def emit(amount):
        nonlocal done,next_report
        done+=amount
        if done>=next_report:
            publish(work, min(.99, done/max(1,size)), "Checking media")
            next_report=done+8*1024*1024
    return emit


def archive(movie,paths,work):
    require(movie.get("format")==MODE,"Choose a LogicCut movie.")
    assets=entries(movie.get("assets"),"sources",MAX_ASSETS)
    require(set(assets)==set(paths),"Find every missing file before making a portable copy.")
    file=work/"Edit.lcmovie"
    partial=work/"packing.tmp"
    manifest={"format":PACKAGE,"movie":project_only(movie),"files":[]}
    unique_paths={}
    for tag,path in paths.items():
        unique_paths.setdefault(path,[]).append(tag)
    expected=sum(p.stat().st_size for p in unique_paths)
    require(shutil.disk_usage(work).free>expected+4_194_304,"Free space for a separate copy of the media.")
    progress=meter(work,expected)
    try:
        with ZipFile(partial,"x",compression=ZIP_STORED,allowZip64=True) as z:
            for i,(path,ids) in enumerate(unique_paths.items()):
                name=f"media/{i+1:04d}"+path.suffix.lower()
                before=path.stat()
                with path.open("rb") as source,z.open(name,mode="w",force_zip64=True) as dest:
                    n,digest=checksum(source,dest,progress)
                after=path.stat()
                require(n==before.st_size==after.st_size and before.st_mtime_ns==after.st_mtime_ns,
                        "A source changed during the copy. Wait for recording to finish and try again.")
                manifest["files"].append({"entry":name,"name":leaf(path.name),"assets":ids,"size":n,"sha256":digest})
            text=json.dumps(manifest,ensure_ascii=False,allow_nan=False,separators=(",",":")).encode()
            require(len(text)<=MAX_DOCUMENT,"Split this edit into smaller projects.")
            z.writestr("movie.json",text)
        partial.rename(file)
        return {"name":file.name,"count":len(unique_paths),"bytes":file.stat().st_size}
    finally:
        partial.unlink(missing_ok=True)


def extract(path,work):
    written=[]
    try:
        with ZipFile(path,"r") as z:
            files=z.infolist()
            require(0<len(files)<=MAX_ASSETS+1 and len({f.filename for f in files})==len(files),
                    "This package contains unexpected files.")
            require(all(v.compress_type==ZIP_STORED and v.file_size==v.compress_size and not v.flag_bits&1 for v in files),
                    "Open an unmodified Studio media package.")
            info=z.getinfo("movie.json")
            require(info.file_size<=MAX_DOCUMENT,"This movie manifest is too large.")
            manifest=json.loads(z.read(info))
            require(manifest["format"]==PACKAGE and manifest["movie"]["format"]==MODE,"Unsupported movie package.")
            film=project_only(manifest["movie"])
            assets=entries(film["assets"],"sources",MAX_ASSETS)
            entries(film["tracks"],"tracks",MAX_TRACKS)
            entries(film["clips"],"clips",MAX_CLIPS)
            items=manifest["files"]
            allowed=set(assets)
            require(len(files)==len(items)+1,"The manifest does not match the media in this package.")
            size=0
            for i,item in enumerate(items):
                name=item["entry"]
                ext=Path(name).suffix.lower()[1:]
                require(ext in MEDIA and name==f"media/{i+1:04d}.{ext}", "Unexpected member name in this package.")
                count=z.getinfo(name).file_size
                require(item["size"]==count>0 and re.fullmatch("[0-9a-f]{64}",item["sha256"]),"Invalid item in the media list.")
                require(isinstance(item["assets"],list) and item["assets"],"Unlinked file inside package.")
                for key in item["assets"]:
                    require(key in allowed,"Repeated or unknown source in the media list.")
                    allowed.remove(key)
                size+=count
            require(not allowed and size<=path.stat().st_size,"Missing original media in this project.")
            if work is None:
                return {"format":"LogicCut movie","package":{"title":label(film.get("title")),"files":len(items),
                                                          "size":size,"clips":len(film["clips"])}}
            require(shutil.disk_usage(work).free>size+4_194_304,"Free more space before unpacking this movie.")
            progress=meter(work,size)
            for i,item in enumerate(items):
                suffix=Path(item["entry"]).suffix.lower()
                target=work/f"media-{i+1:04d}{suffix}"
                with z.open(item["entry"]) as source,target.open("xb") as dest:
                    written.append(target)
                    actual,digest=checksum(source,dest,progress)
                require(actual==item["size"] and digest==item["sha256"],"Media failed its integrity check. Open a fresh copy of the package.")
                for key in item["assets"]:
                    a=assets[key]
                    a.update(name=leaf(a.get("name"),leaf(item["name"])),path=str(target),modified=str(target.stat().st_mtime_ns),
                             size=actual,sha256=digest)
            return {"movie":film,"count":len(items),"bytes":size}
    except (BadZipFile,KeyError,ValueError,TypeError,MovieError,EOFError,OSError,NotImplementedError,RuntimeError) as exc:
        for p in written:
            p.unlink(missing_ok=True)
        if isinstance(exc,MovieError):
            raise
        raise MovieError("Studio could not verify this movie package. Obtain a fresh copy.") from exc


def exchange(req,work):
    action,args=req["action"],req["args"]
    if action=="read":
        return load(local(args["path"],PROJECT))
    if action=="restore":
        return extract(local(args["path"],{"lcmovie"}),work)
    paths={safe_id(e["id"]):local(e["path"],MEDIA) for e in args["entries"]}
    if action=="archive":
        return archive(args["movie"],paths,work)
    if action=="write":
        return write_timeline(args["movie"],paths,args.get("profile"),work)
    raise MovieError("Unknown interchange format.")
