"""Open only Studio's freshly generated render artifact, without scripts."""
from pathlib import Path
import json
import sys

import bpy
from mathutils import Vector

if not bpy.app.background:
    raise RuntimeError("Use the headless verifier")
folder=Path(sys.argv[sys.argv.index("--")+1]).resolve(strict=True)
job=json.loads((folder/"request.json").read_text("utf-8"))
report=json.loads((folder/"scene.json").read_text("utf-8"))
source=folder/"shot.blend"
if source.is_symlink():
    raise ValueError("Expected a generated Blender source")
bpy.ops.wm.open_mainfile(filepath=str(source),load_ui=False,use_scripts=False)
scene=bpy.context.scene
assert scene.camera and scene.frame_start==1 and scene.frame_end==report["frames"]
assert scene.render.resolution_x==report["dimensions"][0]
assert json.loads(scene["LogicCut"])==job["recipe"]
assert len(bpy.data.armatures)==1
rigs=[ob for ob in scene.objects if ob.type=="ARMATURE"]
assert len(rigs)==1
rig=rigs[0]
assert rig.animation_data and rig.animation_data.action
assert not any(c.name.startswith("Reference · temporary") for c in bpy.data.collections)
detail={"armature":rig.name,"action":rig.animation_data.action.name,"bones":len(rig.data.bones),"frames":scene.frame_end}
if "retarget" in report:
    mapping=report["retarget"]
    assert mapping["armature"]==rig.name and mapping["bones"]==json.loads(rig["LogicCut joints"])
    assert all(name in rig.data.bones for name in mapping["bones"].values())
    assert (folder/"artist.blend").is_file()
    assert all(x in rig for x in ["LogicCut base","LogicCut start"])
else:
    mapping={"bones":{b.name:b.name for b in rig.data.bones}}
names=mapping["bones"]
def joint(role):
    return rig.pose.bones[names[role]]
for clip in job["recipe"].get("sequence",[]):
    assert any(m.frame==clip["start"] and clip["action"].title() in m.name for m in scene.timeline_markers)
    if "gesture" in clip:
        g=clip["gesture"]
        assert any(m.frame==clip["start"]+g["offset"] and g["action"].title() in m.name for m in scene.timeline_markers)
def snapshot(f):
    scene.frame_set(f)
    point=lambda role: (rig.matrix_world@joint(role).head).copy()
    return point("upper.L"),point("hand.L"),point("foot.L")
a=snapshot(1)
middle=snapshot(6)
b=snapshot(12)
if any(c.get("gesture",{}).get("action")=="wave" for c in job["recipe"].get("sequence",[])):
    assert a[1].z<a[0].z and b[1].z<b[0].z
    assert middle[1].z>middle[0].z
    assert b[0].x>a[0].x+.5
    detail["raise_m"]=round(middle[1].z-a[1].z,4)
if rig.name=="Mica":
    assert any(a.name=="Mica · signal" and a.use_fake_user for a in bpy.data.actions)
    assert joint("upper.L").name=="mixamorig:LeftArm"
    obj=scene.objects["Companion · animated prop"]
    assert obj.animation_data and obj.animation_data.action
    assert scene.objects["Torch · held prop"].parent==rig
    bound=0
    for mesh in [ob for ob in scene.objects if ob.type=="MESH" and ob.parent==rig]:
        assert any(m.type=="ARMATURE" and m.object==rig for m in mesh.modifiers)
        assert len(mesh.vertex_groups)==1 and mesh.vertex_groups[0].name in rig.data.bones
        assert all(abs(mesh.vertex_groups[0].weight(v.index)-1.)<1.e-6 for v in mesh.data.vertices)
        bound+=1
    assert bound>=25
    detail["weightedMeshes"]=bound
    scene.frame_set(1)
    assert abs(obj.location.z-1.20)<.0001
    assert abs(rig.pose.bones["mixamorig:Receiver"].rotation_euler[2]+.2)<.0001
    scene.frame_set(6)
    assert abs(obj.location.z-1.55)<.0001
    assert abs(rig.pose.bones["mixamorig:Receiver"].rotation_euler[2]-.2)<.0001
    detail["props"]="retained"
    if job["recipe"].get("face"):
        face=report["expressionTracks"]
        assert "blink" in face["applied"] and "smile" in face["applied"]
        keys=scene.objects["Voice"].data.shape_keys.key_blocks
        assert abs(keys["Radio"].value-.63)<.0001
        assert abs(keys["mouthSmile"].value-.9)<.0001
        assert abs(keys["jawOpen"].value-.2)<.0001
        scene.frame_set(3)
        for eye in [obj for obj in scene.objects if obj.name.startswith("Eye")]:
            assert abs(eye.data.shape_keys.key_blocks[1].value-1.)<.0001
        detail["expressions"]=face
print("VERIFIED",json.dumps(detail),flush=True)
