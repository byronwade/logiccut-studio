"""Assemble the unchanged, previously packaged OBS runtime after checking its digest."""
from pathlib import Path, PurePosixPath
import sys,shutil,hashlib,zipfile,os
def sha(path):
    with path.open('rb') as f:return hashlib.file_digest(f,'sha256').hexdigest()
def seed(archive,expected,folder):
    if sha(archive).lower()!=expected.lower():raise ValueError('OBS runtime archive checksum failed')
    target=folder.resolve()/'obs-runtime'
    target.mkdir(parents=True,exist_ok=False)
    count=0
    used=set()
    with zipfile.ZipFile(archive) as src:
        for row in src.infolist():
            name=PurePosixPath(row.filename)
            if not name.parts or name.parts[0]!='obs-runtime' or row.is_dir():continue
            if {'..','.'}.intersection(name.parts) or any(c in row.filename for c in '\\:') or row.external_attr>>28==10:raise ValueError('Unsafe runtime path')
            path=(folder/name).resolve()
            if not path.is_relative_to(target) or str(path).casefold() in used: raise ValueError('Unsafe or duplicate runtime path')
            used.add(str(path).casefold())
            path.parent.mkdir(exist_ok=True,parents=True)
            with src.open(row) as f,path.open('xb') as output:shutil.copyfileobj(f,output,length=1<<20)
            count+=1
    verify(folder)
    print('Verified OBS runtime',count,'files, sha256',expected)
def verify(folder):
    target=folder.resolve()/'obs-runtime'
    for file in ('bin/64bit/obs.dll','core/obs-ffmpeg/obs-ffmpeg.dll','core/win-wasapi/win-wasapi.dll','core/win-dshow/win-dshow.dll','core/rtmp-services/rtmp-services.dll'):
        if not (target/file).is_file():raise ValueError('Missing '+file)
if __name__=='__main__':
    seed(Path(sys.argv[1]),sys.argv[2],Path(sys.argv[3]))
