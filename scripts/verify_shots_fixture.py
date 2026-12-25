"""Create an original T-pose rig in a new test directory. No downloaded assets."""

from pathlib import Path
from math import radians
import sys

import bpy
from mathutils import Matrix, Vector

if not bpy.app.background:
    raise RuntimeError("Run the fixture only in headless Blender")
root = Path(sys.argv[sys.argv.index("--") + 1]).resolve(strict=True)
source = root / "shot.blend"
if source.exists() or any(root.iterdir()):
    raise ValueError("Choose an empty fixture directory")
bpy.ops.wm.read_factory_settings(use_empty=True)
sc = bpy.context.scene
sc.name = "Mica"
sc.frame_start = 1
sc.frame_end = 24
sc.render.fps = 12
arm = bpy.data.armatures.new("Mica · deformers")
actor = bpy.data.objects.new("Mica", arm)
sc.collection.objects.link(actor)
actor.select_set(True)
bpy.context.view_layer.objects.active = actor
bpy.ops.object.mode_set(mode="EDIT")
rot = Matrix.Rotation(radians(-90), 3, "X")


def joint(key, p, q, parent=None, tilt=0):
    b = arm.edit_bones.new("mixamorig:" + key)
    b.head = rot @ Vector(p)
    b.tail = rot @ Vector(q)
    b.roll = radians(tilt)
    if parent:
        b.parent = arm.edit_bones["mixamorig:" + parent]


joint("Hips", (0, 0, 0.84), (0, 0, 1.12), tilt=11)
joint("Spine2", (0, 0, 1.12), (0, 0, 1.65), "Hips", -16)
joint("Head", (0, 0, 1.65), (0, 0, 2.16), "Spine2", 31)
joint("Receiver", (0, 0, 2.16), (0, 0, 2.55), "Head", 36)
for s, d in [("Left", 1), ("Right", -1)]:
    joint(s + "Arm", (0.37 * d, 0, 1.47), (0.75 * d, 0, 1.47), "Spine2", 18 * d)
    joint(s + "ForeArm", (0.75 * d, 0, 1.47), (1.07 * d, 0, 1.47), s + "Arm", 66 * d)
    joint(s + "Hand", (1.07 * d, 0, 1.47), (1.21 * d, 0, 1.47), s + "ForeArm", 0)
    joint(s + "UpLeg", (0.18 * d, 0, 0.84), (0.19 * d, 0, 0.5), "Hips", 35 * d)
    joint(s + "Leg", (0.19 * d, 0, 0.5), (0.20 * d, 0, 0.18), s + "UpLeg", -23 * d)
    joint(s + "Foot", (0.20 * d, 0, 0.18), (0.20 * d, -0.14, 0.08), s + "Leg")
bpy.ops.object.mode_set(mode="OBJECT")


def mat(label, color, metallic=0.05):
    m = bpy.data.materials.new(label)
    m.diffuse_color = (*color, 1.0)
    m.metallic = metallic
    m.roughness = 0.34
    if not m.node_tree:
        m.use_nodes = True
    shader = m.node_tree.nodes.get("Principled BSDF")
    shader.inputs["Base Color"].default_value = (*color, 1.0)
    shader.inputs["Metallic"].default_value = metallic
    shader.inputs["Roughness"].default_value = 0.34
    if label in {"Ice", "Lamp"}:
        shader.inputs["Emission Color"].default_value = (*color, 1.0)
        shader.inputs["Emission Strength"].default_value = 0.9
    return m


ivory = mat("Porcelain", (0.91, 0.88, 0.78))
coral = mat("Signal", (0.87, 0.16, 0.073), 0.35)
black = mat("Graphite", (0.02, 0.025, 0.037), 0.28)
teal = mat("Ice", (0.24, 0.95, 0.89))
gold = mat("Lamp", (0.99, 0.5, 0.04), 0.4)


def part(name, joint, center, dim, color, roundness=0.06):
    bpy.ops.mesh.primitive_cube_add()
    ob = bpy.context.object
    ob.name = name
    for v in ob.data.vertices:
        v.co = rot @ (
            Vector(center) + Vector([v.co[i] * dim[i] * 0.5 for i in range(3)])
        )
    ob.data.materials.append(color)
    if joint:
        ob.parent = actor
        group = ob.vertex_groups.new(name="mixamorig:" + joint)
        group.add(list(range(len(ob.data.vertices))), 1.0, "REPLACE")
        skin = ob.modifiers.new("Binding", "ARMATURE")
        skin.object = actor
    bevel = ob.modifiers.new("Edge", "BEVEL")
    bevel.width = roundness
    bevel.segments = 4
    ob.modifiers.new("Normals", "WEIGHTED_NORMAL")
    return ob


for s, d in [("Left", 1), ("Right", -1)]:
    part(
        "Upper sleeve " + s,
        s + "Arm",
        (0.535 * d, 0, 1.47),
        (0.345, 0.202, 0.208),
        ivory,
    )
    part("Elbow " + s, s + "ForeArm", (0.75 * d, 0, 1.47), (0.18, 0.184, 0.184), black)
    part("Glove " + s, s + "ForeArm", (0.94 * d, 0, 1.47), (0.25, 0.216, 0.225), coral)
    part("Palm " + s, s + "Hand", (1.142 * d, 0, 1.47), (0.154, 0.168, 0.198), ivory)
    part(
        "Upper leg " + s, s + "UpLeg", (0.19 * d, 0, 0.68), (0.196, 0.218, 0.31), black
    )
    part("Greave " + s, s + "Leg", (0.197 * d, 0, 0.34), (0.224, 0.24, 0.33), ivory)
    part(
        "Boot " + s,
        s + "Foot",
        (0.201 * d, -0.048, 0.117),
        (0.297, 0.398, 0.221),
        coral,
    )
part("Belt", "Hips", (0, 0, 0.92), (0.584, 0.375, 0.252), black)
part("Core", "Spine2", (0, 0, 1.29), (0.63, 0.41, 0.565), ivory, 0.102)
part("Service hatch", "Spine2", (0, -0.21, 1.295), (0.41, 0.05, 0.271), coral, 0.024)
part("Chest lamp", "Spine2", (0, -0.234, 1.295), (0.17, 0.024, 0.062), teal, 0.01)
part("Neck", "Head", (0, 0, 1.63), (0.211, 0.24, 0.278), black)
part("Dome", "Head", (0, 0, 1.97), (0.86, 0.55, 0.56), coral, 0.13)
part("Visor", "Head", (0, -0.233, 1.968), (0.746, 0.147, 0.414), black, 0.068)


def expression(mesh, name, change):
    if not mesh.data.shape_keys:
        mesh.shape_key_add(name="Basis")
    shape = mesh.shape_key_add(name=name, from_mix=False)
    for v in shape.data:
        v.co = rot @ Vector(change(*(rot.transposed() @ v.co)))
    return shape


for x, label in [(-0.14, "Right"), (0.14, "Left")]:
    eye = part("Eye", "Head", (x, -0.309, 1.989), (0.129, 0.032, 0.085), teal, 0.015)
    expression(
        eye, "eyeBlink" + label, lambda x, y, z: (x, y, 1.989 + (z - 1.989) * 0.04)
    )
mouth = part("Voice", "Head", (0, -0.309, 1.878), (0.164, 0.026, 0.023), teal, 0.009)
expression(mouth, "jawOpen", lambda x, y, z: (x, y, 1.878 + (z - 1.878) * 3.7))
expression(
    mouth, "mouthSmile", lambda x, y, z: (x * 1.35, y, 1.878 + (z - 1.878) - 0.01)
)
expression(mouth, "mouthFunnel", lambda x, y, z: (x * 0.43, y, z))
signal = expression(mouth, "Radio", lambda x, y, z: (x, y - 0.005, z))
for frame, value in [(1, 0.0), (6, 0.63), (12, 0.0)]:
    signal.value = value
    signal.keyframe_insert(data_path="value", frame=frame)
part("Whisker", "Receiver", (0, 0, 2.31), (0.05, 0.05, 0.24), black, 0.024)
part("Beacon", "Receiver", (0, 0, 2.46), (0.161, 0.161, 0.151), gold, 0.070)
part("Torch · held prop", "LeftHand", (1.15, 0, 1.575), (0.06, 0.1, 0.148), gold, 0.032)
orb = part(
    "Companion · animated prop", None, (0, 0, 0), (0.22, 0.20, 0.24), gold, 0.089
)
for frame, z in [(1, 1.20), (6, 1.55), (12, 1.20)]:
    orb.location = (1.80, 0.1, z)
    orb.keyframe_insert(data_path="location", frame=frame)
# Exercise retained, unrelated motion inside the same source action.
extra = actor.pose.bones["mixamorig:Receiver"]
extra.rotation_mode = "XYZ"
for f, z in [(1, -0.2), (6, 0.2), (12, -0.2)]:
    extra.rotation_euler[2] = z
    extra.keyframe_insert(data_path="rotation_euler", index=2, frame=f)
actor.animation_data.action.name = "Mica · signal"
actor.rotation_mode = "XYZ"
actor.rotation_euler = (radians(90), 0, 0)
actor.scale = (0.873, 0.873, 0.873)
sc.frame_set(1)
bpy.ops.wm.save_as_mainfile(filepath=str(source), compress=True)
