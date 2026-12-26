"""Check a locally generated integration fixture, in offline factory Blender only."""

import json
import sys
from math import radians
from pathlib import Path

import bpy
from bpy_extras import anim_utils
from mathutils import Euler, Matrix

if not bpy.app.background or bpy.app.online_access:
    raise ValueError("Use offline background Blender with factory startup.")
base = Path(sys.argv[sys.argv.index("--") + 1]).resolve(strict=True)
if base.name != "generated-archive-check":
    raise ValueError("Run the ignored native exchange regression.")


def local(name):
    file = base / name
    if not file.is_file() or file.is_symlink() or file.resolve().parent != base:
        raise ValueError("Incomplete verification fixture.")
    return file


job = json.loads(local("verify.json").read_text("utf8"))
if job["scope"] != "studio-generated-fixture" or job["info"]["source"] != "studio":
    raise ValueError("Only generated Studio fixtures may be reopened here.")
file = local("Scene.blend")
bpy.ops.wm.open_mainfile(filepath=str(file), load_ui=False, use_scripts=False)
s = bpy.context.scene
r = job["recipe"]
channels = {
    obj["LogicCut ID"]: obj
    for obj in s.objects
    if obj.type == "EMPTY" and obj.get("LogicCut ID")
}
assert not bpy.data.libraries and not bpy.data.texts
assert len(bpy.data.sounds) == job["info"]["packedAudio"]
for sound in bpy.data.sounds:
    assert sound.packed_file and sound.filepath.replace(chr(92), "/").startswith(
        "//Dialogue/"
    ), sound.filepath
    assert sound.packed_file.size > 100, sound.packed_file.size
for im in bpy.data.images:
    if im.source == "FILE" and im.type not in {"RENDER_RESULT", "COMPOSITING"}:
        assert im.packed_file and im.filepath.replace(chr(92), "/").startswith(
            "//Textures/"
        ), im.filepath
        assert im.packed_file.size > 64, im.packed_file.size
        print(
            "PACKED_IMAGE",
            im.filepath,
            im.packed_file.size,
            [k.filepath for k in im.packed_files],
            flush=True,
        )
for key in bpy.data.texts:
    raise AssertionError(key.name)
print("PACKED_SOUNDS", [x.filepath for x in bpy.data.sounds], flush=True)

N = int(r["fps"] * r["seconds"])


def at(layer, t, actor=False):
    points = layer.get("poses")
    if not points:
        a = b = layer
        q = 0
    else:
        k = 0
        while k + 1 < len(points) and points[k + 1]["frame"] <= t:
            k += 1
        a = points[k]
        b = points[k + 1] if k + 1 < len(points) else a
        q = min(1, max(0, (t - a["frame"]) / max(1, b["frame"] - a["frame"])))
        if a.get("curve", "smooth") == "smooth":
            q = q * q * (3 - 2 * q)
        if a.get("curve") == "hold":
            q = 0

    def mix(x, y):
        return x * (1 - q) + y * q

    def vec(key, default=(0, 0, 0)):
        return [mix(x, y) for x, y in zip(a.get(key, default), b.get(key, default))]

    pos = vec("position")
    spin = layer.get("spin", (0, 0, 0))
    rot = [
        radians(x + 360 * y * (t - 1) / (N - 1)) for x, y in zip(vec("rotation"), spin)
    ]
    if actor:
        scale = [mix(a.get("scale", 1), b.get("scale", 1))] * 3
    else:
        scale = [
            v / w for v, w in zip(vec("size", (1, 1, 1)), layer.get("size", (1, 1, 1)))
        ]
    return (
        Matrix.Translation(pos)
        @ Euler(rot, "XYZ").to_matrix().to_4x4()
        @ Matrix.Diagonal([*scale, 1])
    ), rot


peak = 0
checks = 0
sparse = 0
for frame in range(1, N + 1):
    s.frame_set(frame)
    calc = {}
    for group in ("objects", "actors"):
        for layer in r[group]:
            ident = layer["id"]
            root = channels[ident]
            placement, rot = at(layer, frame, group == "actors")
            world = (
                calc[layer["parent"]] @ placement if layer.get("parent") else placement
            )
            calc[ident] = world
            err = max(
                abs(x - y)
                for a, b in zip(world, root.matrix_world)
                for x, y in zip(a, b)
            )
            err = max(err, *[abs(x - y) for x, y in zip(rot, root.rotation_euler)])
            assert err < 4e-5, (
                frame,
                ident,
                err,
                world,
                root.matrix_world,
                rot,
                root.rotation_euler,
            )
            peak = max(peak, err)
            checks += 1
            if frame == 1 and layer.get("poses"):
                c = anim_utils.animdata_get_channelbag_for_assigned_slot(
                    root.animation_data
                ).fcurves
                assert len(c) == 9 and all(
                    len(k.keyframe_points) == len(layer["poses"]) for k in c
                )
                sparse += len(c)
assert checks == 72 and sparse == 45
assert channels["crystal"].parent == channels["deck"]
print("PLACEMENT_CHECKS", checks, "CURVES", sparse, "MAX_ERROR", peak, flush=True)

result = {
    "checks": checks,
    "curves": sparse,
    "error": peak,
    "sounds": len(bpy.data.sounds),
}
# Rebuild using the glTF importer independently. Only the GLB just emitted
# by this test may be read here. There are no external buffers or URIs.
bpy.ops.wm.read_factory_settings(use_empty=True)
bpy.context.scene.render.fps = r["fps"]
bpy.ops.import_scene.gltf(filepath=str(local("Scene.glb")))
objects = bpy.context.scene.objects
result["skins"] = sum(o.type == "ARMATURE" for o in objects)
result["cameras"] = sum(o.type == "CAMERA" for o in objects)
result["morphs"] = sum(max(0, len(k.key_blocks) - 1) for k in bpy.data.shape_keys)
result["actions"] = len(bpy.data.actions)
result["keys"] = 0
for obj in objects:
    if not obj.animation_data or not obj.animation_data.action:
        continue
    channels = anim_utils.animdata_get_channelbag_for_assigned_slot(obj.animation_data)
    if channels:
        result["keys"] += sum(len(f.keyframe_points) for f in channels.fcurves)
assert (
    result["actions"]
    and result["skins"] >= 2
    and result["cameras"] == 1
    and result["morphs"] >= 12
    and result["keys"] > 50
)
with (base / "report.json").open("x", encoding="utf8") as fp:
    json.dump(result, fp)
