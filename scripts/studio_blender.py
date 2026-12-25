"""LogicCut's private Blender worker. Run only from the Studio shot service.

The native host validates the recipe, creates an empty job directory, starts
Blender offline with auto-execution disabled, then reads progress from disk.
The recipe describes data, never Python. Every mesh is editable in Blender.
"""

import hashlib
import json
import struct
import uuid
import math
import os
import random
import sys
import wave
from array import array
from math import cos, pi, radians, sin
from pathlib import Path

import bpy
from bpy_extras import anim_utils
from mathutils import Matrix, Vector

if not bpy.app.background or not bpy.app.version >= (5, 0, 0):
    raise RuntimeError("Use Blender 5 or later in background mode.")

BASE = Path(sys.argv[sys.argv.index("--") + 1]).resolve(strict=True)
JOB = json.loads((BASE / "request.json").read_text(encoding="utf-8"))
P = JOB["recipe"]
FPS = P.get("fps", 24)
N = FPS * P.get("seconds", 3)
WIDTH = P.get("width", 1280)
HEIGHT = WIDTH * 9 // 16
SUBJECT = P.get("subject", "rig3d")
FLAT = SUBJECT == "rig2d"
TINT = P.get("color", "#48b8b1")
ACCENT = P.get("accent", "#ffb566")
SKY = P.get("backdrop", "#242b39")
MOTION = P.get("motion", "wave")
ALPHA = P.get("transparent", True)
FRAMES = BASE / "frames"
PASSES = BASE / "passes"
FRAMES.mkdir(exist_ok=True)
if P.get("exr"):
    PASSES.mkdir(exist_ok=True)
bpy.context.preferences.filepaths.save_version = 0
bpy.context.preferences.filepaths.use_auto_save_temporary_files = False
if JOB.get("artist"):
    # Only after a separate, local trust decision from the person editing.
    # Never an option in the model or MCP recipe.
    bpy.ops.wm.open_mainfile(
        filepath=str(BASE / "artist.blend"), load_ui=False, use_scripts=False
    )
    if bpy.context.scene.camera is None and JOB.get("retarget") is None:
        rig_problem("camera")
else:
    bpy.ops.wm.read_factory_settings(use_empty=True)
    bpy.context.preferences.filepaths.save_version = 0
    bpy.context.preferences.filepaths.use_auto_save_temporary_files = False

sc = bpy.context.scene
sc.name = "Studio"
sc.frame_start = 1
sc.frame_end = N
sc.render.fps = FPS
sc.render.fps_base = 1
sc.render.filepath = str(FRAMES / "take-")
sc.render.resolution_x = WIDTH
sc.render.resolution_y = HEIGHT
sc.render.resolution_percentage = 100
sc.render.film_transparent = ALPHA
sc.render.use_border = False
sc.render.use_compositing = False
sc.render.use_sequencer = False
sc.render.use_file_extension = True
sc.render.use_persistent_data = True
sc.render.threads_mode = "FIXED"
sc.render.threads = max(1, min(JOB.get("threads", 3), 6))
sc.render.use_motion_blur = bool(P.get("blur", False))
sc.render.motion_blur_shutter = P.get("shutter", 0.45)
if hasattr(sc.render.image_settings, "media_type"):
    sc.render.image_settings.media_type = "IMAGE"
sc.render.image_settings.file_format = "PNG"
sc.render.image_settings.color_mode = "RGBA"
sc.render.image_settings.color_depth = "8"
sc.render.image_settings.compression = 12
quality = P.get("quality", "preview")
if quality == "cpu" or quality == "film":
    sc.render.engine = "CYCLES"
    sc.cycles.device = "CPU"
    sc.cycles.samples = 64 if quality == "film" else 5
    sc.cycles.max_bounces = 4 if quality == "film" else 2
    sc.cycles.use_denoising = True
    sc.cycles.seed = 38
else:
    sc.render.engine = "BLENDER_EEVEE"
    sc.eevee.taa_render_samples = 64 if quality == "high" else 5
    sc.eevee.use_shadow_jitter_viewport = False
    sc.eevee.motion_blur_steps = 2 if quality == "high" else 1
    sc.eevee.use_shadows = not FLAT

if P.get("exr"):
    vl = bpy.context.view_layer
    vl.use_pass_z = True
    vl.use_pass_normal = True
    vl.use_pass_vector = not sc.render.use_motion_blur
    vl.use_pass_cryptomatte_object = True
    vl.pass_cryptomatte_depth = 4


def color(h):
    v = [int(h[i : i + 2], 16) / 255 for i in (1, 3, 5)]
    return tuple(x / 12.92 if x < 0.04045 else ((x + 0.055) / 1.055) ** 2.4 for x in v)


def fraction(p):
    return 1 + round(min(max(0, p), 1) * (N - 1))


def phase(frame):
    return (frame - 1) / max(1, N - 1)


def key(item, attr, frame, val, index=-1):
    if index < 0:
        setattr(item, attr, val)
    else:
        getattr(item, attr)[index] = val
    item.keyframe_insert(data_path=attr, index=index, frame=frame)


def curves(owner):
    anim = owner.animation_data
    if not anim or not anim.action:
        return []
    bag = anim_utils.animdata_get_channelbag_for_assigned_slot(anim)
    return bag.fcurves if bag else []


def interpolate(owner, mode="smooth", edited=None):
    for f in curves(owner):
        for k in f.keyframe_points:
            v = (edited or {}).get((f.data_path, f.array_index, round(k.co.x)), mode)
            k.interpolation = {
                "smooth": "BEZIER",
                "hold": "CONSTANT",
                "linear": "LINEAR",
            }[v]
            if v == "smooth":
                k.handle_left_type = k.handle_right_type = "AUTO_CLAMPED"
        f.update()


def clear_selection():
    if bpy.context.object and bpy.context.object.mode != "OBJECT":
        bpy.ops.object.mode_set(mode="OBJECT")
    for item in bpy.context.selected_objects:
        item.select_set(False)


def select(ob):
    clear_selection()
    bpy.context.view_layer.objects.active = ob
    ob.select_set(True)


def progress(status, frame=0):
    # Avoid partially written state if Studio polls while a frame finishes.
    pending = BASE / "progress.tmp"
    pending.write_text(
        json.dumps({"stage": status, "frame": frame, "frames": N}), encoding="utf-8"
    )
    try:
        pending.replace(BASE / "progress.json")
    except PermissionError:
        pass


def collection(name):
    c = bpy.data.collections.new(name)
    sc.collection.children.link(c)
    return c


def parent_to_group(ob, c=None):
    if c is None:
        c = group
    for old in list(ob.users_collection):
        old.objects.unlink(ob)
    c.objects.link(ob)
    return ob


def empty(name, location=(0, 0, 0), c=None):
    ob = bpy.data.objects.new(name, None)
    (group if c is None else c).objects.link(ob)
    ob.location = location
    ob.empty_display_type = "CIRCLE"
    ob.empty_display_size = 0.13
    return ob


def point(ob, target):
    ob.rotation_euler = (
        (Vector(target) - ob.location).to_track_quat("-Z", "Y").to_euler()
    )


def material(name, tint, metal=0.0, rough=0.36, glow=0.0):
    col = color(tint) + (1,)
    m = bpy.data.materials.new(name)
    m.diffuse_color = col
    if not m.node_tree:
        m.use_nodes = True
    tree = m.node_tree
    bsdf = tree.nodes.get("Principled BSDF")
    if FLAT:
        emit = tree.nodes.new("ShaderNodeEmission")
        emit.inputs["Color"].default_value = col
        emit.location = (0, 0)
        tree.nodes.remove(bsdf)
        tree.links.new(
            emit.outputs[0], tree.nodes.get("Material Output").inputs["Surface"]
        )
    else:
        for socket, val in [
            ("Base Color", col),
            ("Metallic", metal),
            ("Roughness", rough),
            ("Coat Weight", 0.16),
            ("Coat Roughness", 0.27),
            ("Emission Color", col),
            ("Emission Strength", glow),
        ]:
            bsdf.inputs[socket].default_value = val
    return m


def finish(ob, name, mat=None, bevel=0, smooth=True):
    ob.name = name
    ob.data.name = name
    if mat:
        ob.data.materials.append(mat)
    if smooth:
        for poly in ob.data.polygons:
            poly.use_smooth = True
    if bevel:
        b = ob.modifiers.new("Soft edge", "BEVEL")
        b.width = bevel
        b.segments = 12 if quality in ("high", "film") else 6
        b.limit_method = "ANGLE"
        b.harden_normals = True
        ob.modifiers.new("Face normals", "WEIGHTED_NORMAL").keep_sharp = True
    return parent_to_group(ob)


def sphere(name, p, radius, mat, detail=32):
    if quality in ("high", "film"):
        detail = min(100, detail * 2)
    bpy.ops.mesh.primitive_uv_sphere_add(
        segments=detail, ring_count=detail // 2, radius=1, location=p
    )
    ob = bpy.context.object
    if not isinstance(radius, (list, tuple, Vector)):
        radius = (radius,) * 3
    ob.scale = radius
    bpy.ops.object.transform_apply(location=False, rotation=False, scale=True)
    return finish(ob, name, mat)


def box(name, p, size, mat, bevel=0.06):
    bpy.ops.mesh.primitive_cube_add(size=1, location=p)
    ob = bpy.context.object
    ob.scale = size
    bpy.ops.object.transform_apply(location=False, rotation=False, scale=True)
    return finish(ob, name, mat, min(bevel, min(size) * 0.49), bool(bevel))


def tube(name, a, b, r, mat, bevel=0.02):
    line = Vector(b) - Vector(a)
    center = (Vector(a) + Vector(b)) * 0.5
    bpy.ops.mesh.primitive_cylinder_add(
        vertices=72 if quality in ("high", "film") else 40,
        radius=r,
        depth=line.length,
        location=center,
    )
    ob = bpy.context.object
    ob.rotation_mode = "XYZ"
    ob.rotation_euler = line.to_track_quat("Z", "Y").to_euler()
    return finish(ob, name, mat, min(r * 0.6, bevel))


def torus(name, p, major, minor, mat, tilt=(0, 0, 0)):
    bpy.ops.mesh.primitive_torus_add(
        major_radius=major,
        minor_radius=minor,
        major_segments=72,
        minor_segments=14,
        location=p,
        rotation=tilt,
    )
    return finish(bpy.context.object, name, mat)


def label(name, text, p, max_width, mat, size=0.58, depth=0.036):
    data = bpy.data.curves.new(name, "FONT")
    ob = bpy.data.objects.new(name, data)
    group.objects.link(ob)
    data.body = text
    data.size = size
    data.align_x = "CENTER"
    data.align_y = "CENTER"
    data.extrude = depth
    data.bevel_depth = 0.006
    data.bevel_resolution = 3
    data.materials.append(mat)
    ob.location = p
    ob.rotation_euler = (pi * 0.5, 0, 0)
    bpy.context.view_layer.update()
    if ob.dimensions.x > max_width:
        data.size *= max_width / ob.dimensions.x
    return ob


def actor_materials():
    return {
        "shell": material("Enamel · primary", TINT, 0.24, 0.26),
        "stripe": material("Copper · trim", ACCENT, 0.67, 0.255, 0.025),
        "ink": material("Ink · visor", "#142332", 0.36, 0.2),
        "band": material("Rubber · joint", "#263543", 0.13, 0.5),
        "light": material("Porcelain · cover", "#fff4de", 0.03, 0.32),
        "lens": material("Glass · eye", "#d6fffa", 0.18, 0.2, 1.18),
        "lip": material("Copper · mouth", ACCENT, 0.1, 0.24, 0.8),
        "night": material("Night · badge", "#0d141e", 0.06, 0.55),
        "grey": material("Reflector · edge", "#637481", 0.3, 0.31),
    }


def skeleton():
    arm = bpy.data.armatures.new("Kite · skeleton")
    rig = bpy.data.objects.new("Kite", arm)
    group.objects.link(rig)
    rig.show_in_front = True
    arm.display_type = "OCTAHEDRAL"
    select(rig)
    bpy.ops.object.mode_set(mode="EDIT")

    def bone(name, head, tail, parent=None, link=False, deform=True):
        b = arm.edit_bones.new(name)
        b.head, b.tail = head, tail
        if parent:
            b.parent = arm.edit_bones[parent]
        b.use_connect = link
        b.use_deform = deform
        b.align_roll(Vector((0, -1, 0)))

    bone("root", (0, 0, 0.13), (0, 0, 0.78))
    bone("chest", (0, 0, 0.78), (0, 0, 1.57), "root", True)
    bone("head", (0, 0, 1.57), (0, 0, 2.26), "chest", True)
    bone("antenna", (0, 0, 2.26), (0, 0, 2.61), "head", True)
    for side, x in [("L", 1), ("R", -1)]:
        bone("upper." + side, (0.378 * x, 0, 1.345), (0.57 * x, 0, 1.01), "chest")
        bone(
            "lower." + side,
            (0.57 * x, 0, 1.01),
            (0.704 * x, 0, 0.71),
            "upper." + side,
            True,
        )
        bone(
            "hand." + side,
            (0.704 * x, 0, 0.71),
            (0.76 * x, 0, 0.59),
            "lower." + side,
            True,
        )
        bone("thigh." + side, (0.184 * x, 0, 0.78), (0.215 * x, 0, 0.48), "root")
        bone(
            "shin." + side,
            (0.215 * x, 0, 0.48),
            (0.236 * x, 0, 0.185),
            "thigh." + side,
            True,
        )
        bone(
            "foot." + side,
            (0.236 * x, 0, 0.185),
            (0.272 * x, -0.16, 0.092),
            "shin." + side,
            True,
        )
        bone(
            "target." + side,
            (0.704 * x, 0, 0.71),
            (0.704 * x, 0, 0.93),
            "root",
            False,
            False,
        )
    bpy.ops.object.mode_set(mode="OBJECT")
    for bone in rig.pose.bones:
        bone.rotation_mode = "XYZ"
    for side in ("L", "R"):
        b = rig.pose.bones["lower." + side]
        constraint = b.constraints.new("IK")
        constraint.name = "Reach"
        constraint.target = rig
        constraint.subtarget = "target." + side
        constraint.chain_count = 2
        constraint.use_stretch = False
        constraint.influence = 0
        # The FK track remains independently editable behind a keyed reach.
        reach = [k for k in P.get("reach", []) if k["side"] == side]
        if reach:
            ctl = rig.pose.bones["target." + side]
            for k in sorted(reach, key=lambda k: k["frame"]):
                offset = Vector((k["x"], k.get("y", 0), k["z"])) - ctl.bone.head_local
                offset = ctl.bone.matrix_local.to_3x3().inverted() @ offset
                key(ctl, "location", k["frame"], offset)
                key(constraint, "influence", k["frame"], k.get("mix", 1.0))
    return rig


def skin(ob, bone, blend=None):
    ob.parent = rig
    verts = ob.data.vertices
    vg = ob.vertex_groups.new(name=bone)
    if blend:
        second, lower, upper = blend
        vg2 = ob.vertex_groups.new(name=second)
        for v in verts:
            z = v.co.z + ob.location.z
            amount = min(1, max(0, (z - lower) / (upper - lower)))
            vg.add([v.index], 1 - amount, "REPLACE")
            vg2.add([v.index], amount, "REPLACE")
    else:
        vg.add(list(range(len(verts))), 1, "REPLACE")
    mod = ob.modifiers.new("Kite · weights", "ARMATURE")
    mod.object = rig
    mod.use_deform_preserve_volume = True
    return ob


def morph(ob, name, dx, dy, dz, bend=0):
    if not ob.data.shape_keys:
        ob.shape_key_add(name="Basis")
    channel = ob.shape_key_add(name=name, from_mix=False)
    x = max(0.0001, max(abs(p.co.x) for p in channel.data))
    for v in channel.data:
        u = v.co.x / x
        v.co.x *= dx
        v.co.y *= dy
        v.co.z = v.co.z * dz + bend * (u * u - 0.38)
    return channel


def make_actor():
    # A cut-paper version shares the same joints and timings with the model.
    # Its camera is orthographic and the materials use unlit flat inks.
    m = actor_materials()
    C, A, I, B, W, L, M, D, G = [
        m[k]
        for k in (
            "shell",
            "stripe",
            "ink",
            "band",
            "light",
            "lens",
            "lip",
            "night",
            "grey",
        )
    ]

    def globe(name, bone, p, r, mat, detail=32):
        return skin(sphere(name, p, r, mat, detail), bone)

    def cube(name, bone, p, size, mat, b=0.06):
        return skin(box(name, p, size, mat, b), bone)

    def stem(name, bone, a, b, r, mat, bevel=0.02):
        return skin(tube(name, a, b, r, mat, bevel), bone)

    # Body with separately weighted waist and neck seals.
    skin(
        sphere("Hips", (0, 0, 0.787), (0.31, 0.222, 0.144), B),
        "root",
        ("chest", 0.714, 0.86),
    )
    cube("Chest plate", "chest", (0, 0, 1.18), (0.718, 0.505, 0.692), C, 0.184)
    cube("Warm inset", "chest", (0, -0.248, 1.185), (0.439, 0.07, 0.36), W, 0.035)
    globe("Battery", "chest", (0, -0.285, 1.19), (0.095, 0.018, 0.095), D)
    globe("Core", "chest", (0, -0.3, 1.19), (0.068, 0.014, 0.068), A)
    globe("Pilot lamp", "chest", (0.01, -0.313, 1.192), (0.026, 0.009, 0.026), L)
    cube("Belt", "chest", (0, -0.012, 0.893), (0.56, 0.428, 0.072), A, 0.033)
    skin(
        sphere("Gasket", (0, 0, 1.591), (0.19, 0.185, 0.147), B),
        "chest",
        ("head", 1.515, 1.645),
    )
    # Antenna, rear shell and a separate ceramic band.
    stem("Radio", "antenna", (0, 0, 2.25), (0, 0, 2.575), 0.027, B)
    globe("Radio cap", "antenna", (0, 0, 2.59), 0.075, A)
    globe("Radio glint", "antenna", (0.014, -0.065, 2.612), 0.023, L)
    cube("Helmet", "head", (0, 0, 2.003), (1.025, 0.708, 0.764), W, 0.24)
    cube("Shield", "head", (0, -0.302, 2.0), (0.895, 0.202, 0.552), I, 0.098)
    cube("Visor rim", "head", (0, -0.273, 1.994), (0.941, 0.109, 0.61), C, 0.048)
    cube("Chin", "head", (0, -0.136, 1.645), (0.45, 0.314, 0.083), A, 0.04)
    eyes = []
    for side, x in [("L", 1), ("R", -1)]:
        globe(
            "Ear." + side, "head", (0.507 * x, -0.016, 2.014), (0.102, 0.194, 0.203), A
        )
        globe(
            "Receiver." + side,
            "head",
            (0.589 * x, -0.041, 2.014),
            (0.045, 0.125, 0.119),
            C,
        )
        eye = globe(
            "Eye." + side, "head", (0.18 * x, -0.409, 2.056), (0.066, 0.019, 0.094), L
        )
        iris = globe(
            "Pupil." + side, "head", (0.18 * x, -0.427, 2.056), (0.028, 0.009, 0.054), D
        )
        glint = globe(
            "Glint." + side,
            "head",
            (0.18 * x - 0.01, -0.436, 2.081),
            (0.011, 0.006, 0.016),
            W,
            20,
        )
        eyes.append(
            (
                morph(eye, "Blink", 1, 1, 0.092),
                morph(iris, "Blink", 1, 1, 0.07),
                morph(glint, "Blink", 0.1, 1, 0.1, -0.001),
            )
        )
        for index in range(3):
            cube(
                "Vent.%s.%d" % (side, index),
                "head",
                ((0.284 + index * 0.034) * x, -0.406, 1.912),
                (0.017, 0.012, 0.063),
                G,
                0.006,
            )
        # Fine segments with a rubber joint between every two hard pieces.
        upper = "upper." + side
        lower = "lower." + side
        hand = "hand." + side
        thigh = "thigh." + side
        shin = "shin." + side
        foot = "foot." + side
        globe("Pivot." + side, upper, (0.378 * x, 0, 1.348), 0.138, A)
        stem(
            "Pauldron." + side,
            upper,
            (0.397 * x, 0, 1.306),
            (0.537 * x, 0, 1.069),
            0.116,
            C,
            0.051,
        )
        globe("Elbow." + side, lower, (0.57 * x, 0, 1.01), 0.098, B)
        stem(
            "Forearm." + side,
            lower,
            (0.592 * x, 0, 0.96),
            (0.688 * x, 0, 0.744),
            0.111,
            W,
            0.033,
        )
        stem(
            "Cuff." + side,
            lower,
            (0.67 * x, 0, 0.79),
            (0.694 * x, 0, 0.742),
            0.112,
            A,
            0.013,
        )
        globe("Mitten." + side, hand, (0.73 * x, 0, 0.654), (0.109, 0.101, 0.127), C)
        globe(
            "Thumb." + side, hand, (0.667 * x, -0.065, 0.65), (0.061, 0.062, 0.081), C
        )
        stem(
            "Thigh." + side,
            thigh,
            (0.184 * x, 0, 0.753),
            (0.21 * x, 0, 0.537),
            0.122,
            W,
            0.043,
        )
        globe("Knee." + side, shin, (0.215 * x, 0, 0.48), 0.099, B)
        stem(
            "Shin." + side,
            shin,
            (0.22 * x, 0, 0.429),
            (0.236 * x, 0, 0.203),
            0.116,
            C,
            0.048,
        )
        cube(
            "Boot." + side,
            foot,
            (0.248 * x, -0.057, 0.13),
            (0.311, 0.433, 0.226),
            W,
            0.104,
        )
        cube(
            "Sole." + side,
            foot,
            (0.248 * x, -0.054, 0.043),
            (0.322, 0.444, 0.083),
            A,
            0.041,
        )
    mouth = globe("Voice", "head", (0, -0.407, 1.88), (0.097, 0.018, 0.023), M)
    face = {
        "open": morph(mouth, "Jaw", 0.88, 1, 3.23),
        "round": morph(mouth, "Round", 0.58, 1, 1.72),
        "smile": morph(mouth, "Smile", 1.1, 1, 1, 0.043),
    }
    return eyes, face


def direct_motion(rows=None):
    # The same compact pose cache feeds WebGL and the editable action here.
    # Reconstruct the local rest-space rotation of each bone from a solved
    # armature-space segment. Parent rotations cancel exactly at the elbow.
    from mathutils import Matrix, Euler

    if rows is None:
        rows = json.loads((BASE / "poses.json").read_text(encoding="utf-8"))
    if len(rows) != N or any(len(p) != 37 for p in rows):
        raise ValueError("The motion table doesn't match the frame range.")
    matrix = Matrix.Identity(3)
    bones = rig.pose.bones
    rest = {b.name: b.matrix_local.to_3x3() for b in rig.data.bones}
    initial = {b.name: b.tail_local - b.head_local for b in rig.data.bones}
    last = {}
    custom = {}
    for k in P.get("keys", []):
        custom.setdefault((k["bone"], "xyz".index(k.get("axis", "z"))), {})[
            k["frame"]
        ] = k

    def solve(name, direction, parent):
        basis = rest[name]
        world = (
            initial[name].rotation_difference(direction).to_matrix()
            if direction is not None
            else matrix
        )
        rel = basis.transposed() @ parent.transposed() @ world @ basis
        angles = (
            rel.to_euler("XYZ", last[name]) if name in last else rel.to_euler("XYZ")
        )
        last[name] = angles
        return angles, world

    tracks = {}

    def push(name, vector):
        for axis, val in enumerate(vector):
            if (name, axis) in custom:
                continue
            # Tiny roundoff in the rest-space Euler decomposition used to
            # create different values when only later frames needed a curve.
            # Canonicalize the action data itself, before evaluating the rig.
            tracks.setdefault((name, axis), []).append(
                0.0 if abs(val) < 1.0e-6 else val
            )

    for raw in rows:
        p = [q * 0.0001 for q in raw]
        loc = Vector(p[:3])
        orientation = Euler((0, radians(p[4]), radians(p[3])), "XYZ")
        pivot = Vector((0, 0, 1.39))
        push("@location", loc + pivot - orientation.to_matrix() @ pivot)
        push("@angle", orientation)
        push("chest", (radians(p[6]), 0, radians(p[5])))
        push("head", (radians(p[8]), radians(p[9]), radians(p[7])))
        push("antenna", (0, 0, radians(p[10])))
        for i, side in enumerate("LR"):
            a = 11 + 7 * i
            elbow, wrist = Vector(p[a : a + 3]), Vector(p[a + 3 : a + 6])
            upper, lower, hand = ("upper." + side, "lower." + side, "hand." + side)
            u, top = solve(upper, elbow - rig.data.bones[upper].head_local, matrix)
            l, _ = solve(lower, wrist - elbow, top)
            push(upper, u)
            push(lower, l)
            push(hand, (0, 0, radians(p[a + 6])))
            b = 25 + 6 * i
            knee, ankle = Vector(p[b : b + 3]), Vector(p[b + 3 : b + 6])
            thigh, shin, foot = ("thigh." + side, "shin." + side, "foot." + side)
            y, top = solve(thigh, knee - rig.data.bones[thigh].head_local, matrix)
            z, bottom = solve(shin, ankle - knee, top)
            boot, _ = solve(foot, None, bottom)
            push(thigh, y)
            push(shin, z)
            push(foot, boot)
    # One operator per animated curve. Populate its samples in one bulk write
    # instead of issuing thousands of dependency-graph mutations on long takes.
    for (name, axis), values in tracks.items():
        owner = rig if name.startswith("@") else bones[name]
        attr = "location" if name == "@location" else "rotation_euler"
        if not any(values):
            getattr(owner, attr)[axis] = 0.0
            continue
        key(owner, attr, 1, values[0], axis)
        path = owner.path_from_id(attr) if owner != rig else attr
        fc = next(
            f for f in curves(rig) if f.data_path == path and f.array_index == axis
        )
        fc.keyframe_points.clear()
        fc.keyframe_points.add(len(values))
        co = [n for index, val in enumerate(values, 1) for n in (index, val)]
        fc.keyframe_points.foreach_set("co", co)
        fc.update()
    overrides = {}
    for (name, axis), edits in custom.items():
        b = bones[name]
        for f, k in sorted(edits.items()):
            key(b, "rotation_euler", f, radians(k["angle"]), axis)
            overrides[(b.path_from_id("rotation_euler"), axis, f)] = k.get(
                "curve", "smooth"
            )
    if not rig.animation_data or not rig.animation_data.action:
        key(bones["root"], "location", 1, 0, 1)
    rig.animation_data.action.name = "Kite · performance"
    interpolate(rig, "linear", overrides)
    for event in P["sequence"]:
        sc.timeline_markers.new(
            event["action"].title() + " · " + event["id"], frame=event["start"]
        )
        if "gesture" in event:
            g = event["gesture"]
            sc.timeline_markers.new(
                g["action"].title() + " · upper body",
                frame=event["start"] + g["offset"],
            )


def rig_motion():
    # Each authored joint gets its own curve. A user key replaces the
    # automatic track on that axis only, leaving other controls intact.
    custom = {}
    for k in P.get("keys", []):
        axis = "xyz".index(k.get("axis", "z"))
        custom.setdefault((k["bone"], axis), {})[k["frame"]] = k
    bones = rig.pose.bones
    keys = {}

    def set_rotation(name, frame, angle, axis=2):
        if (name, axis) not in custom:
            key(bones[name], "rotation_euler", frame, radians(angle), axis)

    seq = 24 if N > 24 else N - 1
    for step in range(seq + 1):
        t = step / seq
        f = fraction(t)
        q = 2 * pi * t
        breath = sin(q)
        up = 0.016 * (1 - cos(q))
        chest = 2.4 * breath
        head = 4.7 * sin(q + 0.5)
        antenna = -9 * breath
        neck = 0
        lift = 0
        arms = [(0, 0, 0), (0, 0, 0)]
        legs = [(0, 0), (0, 0)]
        if MOTION == "still":
            up = chest = head = antenna = 0
        elif MOTION == "wave":
            height = max(0, min(1, min(t, 1 - t) * 5))
            height = height * height * (3 - 2 * height)
            wave = sin(q * 3)
            arms = [
                (67 * height, (63 + 24 * wave) * height, 16 * height * wave),
                (-4 * breath, -11, 3),
            ]
            chest = 5 * height
            head = -11 * height + 3 * breath
        elif MOTION == "walk":
            arc = sin(q * 2)
            up = 0.036 * (1 - cos(q * 4))
            chest = 3 * arc
            head = -5 * arc
            for i, d in [(0, 1), (1, -1)]:
                if FLAT:
                    arms[i] = (d * 18 * arc, d * 8, d * 5)
                    legs[i] = (-d * 21 * arc, d * max(0, 26 * arc))
                else:
                    axis = 0
                    side = "LR"[i]
                    set_rotation("thigh." + side, f, 27 * d * arc, axis)
                    set_rotation("shin." + side, f, -27 * max(0, d * cos(q * 2)), axis)
                    set_rotation("upper." + side, f, -23 * d * arc, axis)
                    set_rotation("lower." + side, f, 28, axis)
                    set_rotation("foot." + side, f, -9 * d * arc, axis)
        elif MOTION == "bow":
            b = (1 - cos(q)) * 0.5
            chest = 0
            head = 9 * b
            neck = 15 * b
            if FLAT:
                chest = -22 * b
            else:
                set_rotation("chest", f, 27 * b, 0)
            arms = [(0, 19 * b, 0), (0, -19 * b, 0)]
        elif MOTION == "jump":
            peak = max(0, 1 - ((t - 0.5) * 3.1) ** 2)
            lift = 0.378 * peak
            arms = [(98 * peak, 30 * peak, 0), (-98 * peak, -30 * peak, 0)]
            legs = [(27 * peak, -39 * peak), (-27 * peak, 39 * peak)]
            head = -9 * peak
        elif MOTION == "spin":
            set_rotation("root", f, 360 * t, 2 if FLAT else 1)
            if FLAT:
                # Rotate about the middle of the drawing.
                key(rig, "location", f, (-1.39 * sin(q), 0, 1.39 * (1 - cos(q))))
        set_rotation("chest", f, chest)
        set_rotation("head", f, head)
        set_rotation("head", f, neck, 0)
        set_rotation("antenna", f, antenna)
        key(bones["root"], "location", f, up + lift, 1)
        for i, side in enumerate("LR"):
            for name, val in zip(("upper.", "lower.", "hand."), arms[i]):
                set_rotation(name + side, f, val)
            for name, val in zip(("thigh.", "shin."), legs[i]):
                set_rotation(name + side, f, val)
    for (name, axis), edits in custom.items():
        pb = bones[name]
        for frame, k in sorted(edits.items()):
            key(pb, "rotation_euler", frame, radians(k["angle"]), axis)
            keys[(pb.path_from_id("rotation_euler"), axis, frame)] = k.get(
                "curve", "smooth"
            )
    rig.animation_data.action.name = "Kite · " + MOTION.title()
    interpolate(rig, "linear" if MOTION == "spin" else "smooth", keys)


def dialogue_source():
    actor = P.get("_actor")
    if actor:
        for index, stem in enumerate(JOB.get("stems", ())):
            if stem["actor"] == actor:
                if not actor.isascii() or not all(
                    c.isalnum() or c == "-" for c in actor
                ):
                    raise ValueError("Invalid actor ID")
                return (
                    BASE / ("actor-" + actor + ".wav"),
                    index + 2,
                    "Guide · " + actor,
                    not stem["audible"],
                )
    return BASE / "dialogue.wav", 1, "Guide · speech", not JOB.get("audible", False)


def analyse_dialogue():
    # A local jaw guide based on activity and zero crossings. The speaker
    # can revise every viseme in Blender or override timed openings in Studio.
    wav = dialogue_source()[0]
    if not wav.is_file():
        return []
    with wave.open(str(wav), "rb") as src:
        rate = src.getframerate()
        if (src.getnchannels(), src.getsampwidth()) != (1, 2) or rate not in (
            16000,
            48000,
        ):
            raise ValueError("Expected a mono dialogue guide.")
        track = array("h", src.readframes(rate * N // FPS))
    levels = []
    for i in range(N):
        buf = track[rate * i // FPS : rate * (i + 1) // FPS]
        energy = math.sqrt(sum(x * x for x in buf) / max(1, len(buf)))
        zc = (
            sum((a < 0) != (b < 0) for a, b in zip(buf, buf[1:]))
            * rate
            / (16000 * max(1, len(buf)))
        )
        levels.append((energy, zc))
    top = max(16, sorted(a for a, _ in levels)[int(len(levels) * 0.91)])
    out = []
    previous = 0
    for frame, (rms, cross) in enumerate(levels, start=1):
        shape = min(1, max(0, (rms / top - 0.045) * 1.15))
        shape = previous * 0.24 + 0.76 * shape
        previous = shape
        out.append(
            {
                "frame": frame,
                "open": shape,
                "round": max(0, 1 - cross * 14) * shape * 0.71,
            }
        )
    return out


def expressions(eyes, face):
    strength = P.get("smile", 0.75)
    base = {"smile": strength, "open": 0.0, "round": 0.0, "blink": 0.0}
    track = {name: {1: v, N: v} for name, v in base.items()}
    for center in (0.33, 0.84):
        f = fraction(center)
        step = max(1, round(FPS * 0.065))
        track["blink"].update({f - step: 0.0, f: 1.0, min(N, f + step): 0.0})
    wav, lane, label, muted = dialogue_source()
    samples = analyse_dialogue() if lane > 1 or P.get("_voice", True) else []
    for k in samples + P.get("face", []):
        for name in base:
            if name in k:
                track[name][k["frame"]] = k[name]
    for name, values in track.items():
        targets = (
            [ch for eye in eyes for ch in eye] if name == "blink" else [face[name]]
        )
        for target in targets:
            for f, val in sorted(values.items()):
                key(target, "value", f, val)
            interpolate(target.id_data, "smooth")
    if samples:
        # The dialogue strip stays editable when the source project reopens.
        seq = sc.sequence_editor_create()
        if not seq.strips.get(label):
            strip = seq.strips.new_sound(label, str(wav), lane, 1)
            strip.mute = muted


def animate_placement(root, item, actor=False):
    """Author sparse local keys on an empty shared by geometry and children."""
    controls = item.get("poses", [])
    root.rotation_mode = "XYZ"
    if not controls:
        return
    # Model dimensions are already baked into the geometry. The local scale
    # changes relative to that shape, including any child objects it carries.
    size = item.get("size", (1.0, 1.0, 1.0))
    values = {
        "location": [p["position"] for p in controls],
        "rotation_euler": [tuple(map(radians, p["rotation"])) for p in controls],
        "scale": [
            (p["scale"],) * 3
            if actor
            else tuple(p["size"][j] / size[j] for j in range(3))
            for p in controls
        ],
    }
    times = [p["frame"] for p in controls]
    modes = {"hold": "CONSTANT", "smooth": "BEZIER", "linear": "LINEAR"}
    for channel, rows in values.items():
        key(root, channel, times[0], rows[0])
    root["LogicCut placement keys"] = len(controls)
    root.animation_data.action.name = root.name + " · movement"
    for channel in curves(root):
        rows = values[channel.data_path]
        axis = channel.array_index
        points = channel.keyframe_points
        if len(times) > 1:
            points.add(len(times) - 1)
        coords = array(
            "f", (x for i, t in enumerate(times) for x in (t, rows[i][axis]))
        )
        points.foreach_set("co", coords)
        # Equal one-third time handles make x(t) linear. Flat handles in
        # value space give exactly t*t*(3-2*t) without Blender auto overshoot.
        for i, p in enumerate(points):
            t = times[i]
            value = rows[i][axis]
            left = t - times[i - 1] if i else 1
            right = times[i + 1] - t if i + 1 < len(times) else 1
            p.interpolation = modes[controls[i].get("curve", "smooth")]
            p.handle_left_type = p.handle_right_type = "FREE"
            p.handle_left = (t - left / 3, value)
            p.handle_right = (t + right / 3, value)
        channel.extrapolation = "CONSTANT"
        channel.update()
        if channel.data_path == "rotation_euler":
            turns = item.get("spin", (0.0, 0.0, 0.0))[axis]
            if turns:
                # Keep spin independent even on a held or single-key pose.
                rate = 2 * pi * turns / max(1, N - 1)
                spin = channel.modifiers.new(type="GENERATOR")
                spin.mode = "POLYNOMIAL"
                spin.poly_order = 1
                spin.use_additive = True
                spin.coefficients = (-rate, rate)


def cast_members():
    global group, rig, P, FLAT, TINT, ACCENT, MOTION
    if not P.get("actors"):
        return
    frames = json.loads((BASE / "cast.json").read_text(encoding="utf-8"))
    old = group, rig, P, FLAT, TINT, ACCENT, MOTION
    shot = P
    for i, member in enumerate(shot["actors"]):
        label = member.get("name") or "Character " + str(i + 1)
        P = {**member, "_actor": member["id"], "_voice": member.get("voice", False)}
        group = collection("Character · " + label)
        FLAT = member.get("subject", "rig3d") == "rig2d"
        TINT = member.get("color", old[4])
        ACCENT = member.get("accent", old[5])
        MOTION = member.get("motion", "idle")
        root = empty(label + " · placement")
        root["LogicCut ID"] = member["id"]
        root.location = member.get("position", [0, 0, 0])
        root.rotation_euler = [radians(x) for x in member.get("rotation", [0, 0, 0])]
        root.scale = (member.get("scale", 1),) * 3
        animate_placement(root, member, actor=True)
        rig = skeleton()
        rig.parent = root
        rig.name = label
        rig.data.name = label + " · skeleton"
        eyes, face = make_actor()
        if member.get("sequence"):
            direct_motion(frames[i])
        else:
            rig_motion()
        expressions(eyes, face)
        if rig.animation_data and rig.animation_data.action:
            rig.animation_data.action.name = label + " · performance"
        sc.frame_set(1)
        rig["LogicCut base"] = [v for row in Matrix.Identity(4) for v in row]
        rig["LogicCut start"] = [v for row in rig.matrix_basis for v in row]
    group, rig, P, FLAT, TINT, ACCENT, MOTION = old


def scan_material(mat, point_cloud):
    tree = mat.node_tree
    field = tree.nodes.new("ShaderNodeAttribute")
    field.attribute_name = "Scan color"
    tint = tree.nodes.new("ShaderNodeMixRGB")
    tint.blend_type = "MULTIPLY"
    tint.inputs[0].default_value = 1.0
    tint.inputs[2].default_value = mat.diffuse_color
    field.location = (-670, 140)
    tint.location = (-440, 140)
    tree.links.new(field.outputs["Color"], tint.inputs[1])
    surface = next(n for n in tree.nodes if n.type in ("BSDF_PRINCIPLED", "EMISSION"))
    tree.links.new(tint.outputs[0], surface.inputs["Color" if FLAT else "Base Color"])


def scan_points(ob, material, radius):
    tree = bpy.data.node_groups.new(ob.name + " · scan points", "GeometryNodeTree")
    tree.interface.new_socket(
        name="Geometry", in_out="INPUT", socket_type="NodeSocketGeometry"
    )
    tree.interface.new_socket(
        name="Geometry", in_out="OUTPUT", socket_type="NodeSocketGeometry"
    )
    start = tree.nodes.new("NodeGroupInput")
    convert = tree.nodes.new("GeometryNodeMeshToPoints")
    convert.mode = "VERTICES"
    convert.inputs["Radius"].default_value = radius
    assign = tree.nodes.new("GeometryNodeSetMaterial")
    assign.inputs["Material"].default_value = material
    end = tree.nodes.new("NodeGroupOutput")
    for i, node in enumerate((start, convert, assign, end)):
        node.location = (-400 + i * 220, 0)
    tree.links.new(start.outputs[0], convert.inputs["Mesh"])
    tree.links.new(convert.outputs["Points"], assign.inputs["Geometry"])
    tree.links.new(assign.outputs["Geometry"], end.inputs[0])
    ob.modifiers.new("Scan density", "NODES").node_group = tree


def texture_coords(tree, settings, texture):
    # Blender stores UV origin at the lower left. The per-loop layer below
    # already accounts for glTF's upper-left image convention.
    source = tree.nodes.new("ShaderNodeUVMap")
    source.uv_map = "GLB UV"
    source.location = (-1250, -130)
    modes = [settings[k] for k in ("wrapS", "wrapT")]
    if modes[0] == modes[1] and modes[0] in (10497, 33071):
        texture.extension = "REPEAT" if modes[0] == 10497 else "EXTEND"
        tree.links.new(source.outputs["UV"], texture.inputs["Vector"])
        return
    texture.extension = "EXTEND"
    split = tree.nodes.new("ShaderNodeSeparateXYZ")
    join = tree.nodes.new("ShaderNodeCombineXYZ")
    split.location = (-1090, -140)
    join.location = (-750, -160)
    tree.links.new(source.outputs["UV"], split.inputs[0])
    for axis, wrap in enumerate(modes):
        number = tree.nodes.new("ShaderNodeMath")
        number.location = (-930, -140 - axis * 180)
        number.operation = {10497: "FRACT", 33071: "ADD", 33648: "PINGPONG"}[wrap]
        number.inputs[1].default_value = 1.0 if wrap == 33648 else 0.0
        number.use_clamp = wrap == 33071
        tree.links.new(split.outputs[axis], number.inputs[0])
        tree.links.new(number.outputs[0], join.inputs[axis])
    tree.links.new(join.outputs[0], texture.inputs["Vector"])


def apply_texture(mat, item, settings, images):
    tree = mat.node_tree
    surface = next(n for n in tree.nodes if n.type in ("BSDF_PRINCIPLED", "EMISSION"))
    if surface.type == "BSDF_PRINCIPLED":
        surface.inputs["Metallic"].default_value = item.get("metal", settings["metal"])
        surface.inputs["Roughness"].default_value = item.get(
            "roughness", settings["roughness"]
        )
    if hasattr(mat, "use_backface_culling"):
        mat.use_backface_culling = not settings["doubleSided"]
    slot = settings["image"]
    if slot is None:
        return
    if not isinstance(slot, int) or not 0 <= slot < len(images):
        raise ValueError("Unknown texture slot.")
    image = tree.nodes.new("ShaderNodeTexImage")
    image.image = images[slot]
    image.location = (-570, -130)
    texture_coords(tree, settings, image)
    color_input = surface.inputs[
        "Color" if surface.type == "EMISSION" else "Base Color"
    ]
    tint = color_input.links[0].from_socket
    mix = tree.nodes.new("ShaderNodeMixRGB")
    mix.blend_type = "MULTIPLY"
    mix.location = (-210, 160)
    mix.inputs[0].default_value = 1.0
    tree.links.new(tint, mix.inputs[1])
    tree.links.new(image.outputs["Color"], mix.inputs[2])
    tree.links.new(mix.outputs[0], color_input)


def scan_appearance(key, mesh, item, template, indices):
    import numpy as np

    stem = "asset-" + key
    spec = BASE / (stem + ".surface.json")
    if not spec.is_file():
        return False
    if spec.stat().st_size > 256 * 1024:
        raise ValueError("Invalid texture description.")
    layers = json.loads(spec.read_text("utf-8"))
    groups = layers["groups"]
    if not 0 < len(layers["images"]) <= 16 or not 0 < len(groups) <= 96:
        raise ValueError("Too many textures.")
    path = BASE / (stem + ".uv")
    if path.stat().st_size != len(mesh.vertices) * 8:
        raise ValueError("Incomplete texture coordinates.")
    uv = np.fromfile(path, dtype="<f4").reshape((-1, 2))
    if not np.isfinite(uv).all():
        raise ValueError("Invalid texture coordinates.")
    uv[:, 1] = 1.0 - uv[:, 1]
    layer = mesh.uv_layers.new(name="GLB UV")
    coords = uv[indices.ravel()].ravel()
    if hasattr(layer, "uv"):
        layer.uv.foreach_set("vector", coords)
    else:
        layer.data.foreach_set("uv", coords)
    images = []
    for i, spec in enumerate(layers["images"]):
        ext = {"image/png": "png", "image/jpeg": "jpg"}[spec["mime"]]
        file = BASE / (stem + "." + str(i) + "." + ext)
        if file.stat().st_size > 8 * 1024 * 1024:
            raise ValueError("Texture is too large.")
        image = bpy.data.images.load(str(file), check_existing=True)
        if tuple(image.size) != (spec["width"], spec["height"]):
            raise ValueError("Texture dimensions changed.")
        image.colorspace_settings.name = "sRGB"
        images.append(image)
    assigned = np.empty(len(indices), dtype=np.int32)
    materials = [template] + [template.copy() for _ in groups[1:]]
    expected = 0
    for i, (material, props) in enumerate(zip(materials, groups)):
        start = props["start"]
        count = props["count"]
        if (
            start != expected
            or count <= 0
            or count % 3
            or start + count > len(indices) * 3
        ):
            raise ValueError("Invalid material ranges.")
        expected += count
        assigned[start // 3 : expected // 3] = i
        scan_material(material, False)
        apply_texture(material, item, props, images)
        mesh.materials.append(material)
    if expected != len(indices) * 3:
        raise ValueError("Missing material section.")
    mesh.polygons.foreach_set("material_index", assigned)
    mesh.update()
    return True


def scan_model(item, name, mat, p, size):
    # Only the normalized numeric buffers prepared by Studio, never a scene
    # supplied importer, file reference, material script or external texture.
    import numpy as np

    key = str(uuid.UUID(item["asset"]))
    file = BASE / ("asset-" + key + ".lcm")
    with file.open("rb") as src:
        tag, n, count = struct.unpack("<8sII", src.read(16))
        if tag != b"LCMESH01" or n < 3 or n > 1500000 or count > 3000000:
            raise ValueError("Invalid imported geometry.")
        if file.stat().st_size != 16 + 36 * n + 12 * count:
            raise ValueError("Incomplete imported geometry.")

        def triples(length, kind):
            return np.fromfile(src, dtype=kind, count=3 * length).reshape((-1, 3))

        pos = triples(n, "<f4")
        norm = triples(n, "<f4")
        rgb = triples(n, "<f4")
        ids = triples(count, "<u4")
    if not (
        np.isfinite(pos).all() and np.isfinite(norm).all() and np.isfinite(rgb).all()
    ):
        raise ValueError("Invalid mesh attributes.")
    if count and ids.max() >= n:
        raise ValueError("Invalid triangle.")
    pos *= np.asarray(size, dtype=np.float32)
    norm /= np.asarray(size, dtype=np.float32)
    norm /= np.maximum(np.linalg.norm(norm, axis=1)[:, None], 1.0e-9)
    mesh = bpy.data.meshes.new(name)
    mesh.vertices.add(n)
    mesh.vertices.foreach_set("co", pos.ravel())
    if count:
        mesh.loops.add(count * 3)
        mesh.loops.foreach_set("vertex_index", ids.astype(np.int32, copy=False).ravel())
        mesh.polygons.add(count)
        mesh.polygons.foreach_set("loop_start", np.arange(count, dtype=np.int32) * 3)
        mesh.polygons.foreach_set("use_smooth", np.ones(count, dtype=bool))
    mesh.update(calc_edges=True)
    if count:
        mesh.normals_split_custom_set_from_vertices(norm)
    rgba = np.ones((n, 4), dtype=np.float32)
    rgba[:, :3] = rgb
    layer = mesh.color_attributes.new(
        name="Scan color", type="FLOAT_COLOR", domain="POINT"
    )
    layer.data.foreach_set("color", rgba.ravel())
    ob = bpy.data.objects.new(name, mesh)
    ob["LogicCut model"] = key
    group.objects.link(ob)
    ob.location = p
    if count and scan_appearance(key, mesh, item, mat, ids):
        ob["LogicCut textures"] = True
    else:
        scan_material(mat, not count)
        mesh.materials.append(mat)
    if not count:
        scan_points(ob, mat, max(size) * 0.58 / math.sqrt(n))
    return ob


def primitives():
    anchors = {}
    for i, item in enumerate(P.get("objects", [])):
        name = item.get("name") or "Form %02d" % (i + 1)
        kind = item["shape"]
        p = item.get("position", [0, 0, 1.36])
        size = item.get("size", [1, 1, 1])
        rot = [radians(x) for x in item.get("rotation", [0, 0, 0])]
        mat = material(
            name,
            item.get("color", "#ffffff" if kind == "mesh" else TINT),
            item.get("metal", 0.2),
            item.get("roughness", 0.33),
        )
        bevel = item.get("bevel", 0.065)
        if kind == "mesh":
            ob = scan_model(item, name, mat, p, size)
        elif kind == "box":
            ob = box(name, p, size, mat, bevel)
        elif kind == "sphere":
            ob = sphere(name, p, [x * 0.5 for x in size], mat, 48)
        elif kind == "text":
            ob = label(
                name,
                item.get("text") or P.get("title", "Studio"),
                p,
                size[0],
                mat,
                size[2],
                0.04 * size[1],
            )
            # Text orientation belongs to the geometry, below the placement.
        else:
            if kind == "ring":
                bpy.ops.mesh.primitive_torus_add(
                    major_radius=0.459,
                    minor_radius=0.041,
                    major_segments=80,
                    minor_segments=16,
                    location=p,
                )
                bevel = 0
            elif kind == "gem":
                bpy.ops.mesh.primitive_ico_sphere_add(
                    subdivisions=1, radius=0.5, location=p
                )
                bevel = 0
            elif kind == "plane":
                bpy.ops.mesh.primitive_plane_add(size=1, location=p)
                bevel = 0
            elif kind in ("tube", "cylinder"):
                bpy.ops.mesh.primitive_cylinder_add(
                    vertices=56, radius=0.5, depth=1, location=p
                )
            else:
                bpy.ops.mesh.primitive_cone_add(
                    vertices=56, radius1=0.5, radius2=0.014, depth=1, location=p
                )
            ob = bpy.context.object
            ob.scale = size
            bpy.ops.object.transform_apply(location=False, rotation=False, scale=True)
            finish(ob, name, mat, min(min(size) * 0.19, bevel), kind != "gem")
        # A placement and its geometry have distinct local transforms. Text
        # faces the camera without making children inherit a 90-degree tilt.
        root = empty(name + " · placement", p)
        if item.get("parent"):
            root.parent = anchors[item["parent"]]
        if item.get("id"):
            root["LogicCut ID"] = item["id"]
            anchors[item["id"]] = root
        root.rotation_euler = rot
        ob.parent = root
        ob.location = (0.0, 0.0, 0.0)
        ob.rotation_euler = (pi * 0.5 if kind == "text" else 0.0, 0.0, 0.0)
        if item.get("poses"):
            animate_placement(root, item)
        elif any(item.get("spin", [])):
            key(root, "rotation_euler", 1, rot)
            end = [v + turn * 2 * pi for v, turn in zip(rot, item["spin"])]
            key(root, "rotation_euler", N, end)
            interpolate(root, "linear")


def orrery():
    materials = actor_materials()
    body = materials["shell"]
    edge = materials["stripe"]
    core = materials["light"]
    center = (0, 0, 1.4)
    sphere("North", center, 0.544, body, 56)
    torus("Meridian", center, 0.55, 0.014, core, (pi / 3, 0, -pi / 8))
    for i in range(3):
        link = empty("Orbit %d" % (i + 1), center)
        link.rotation_euler = (pi * 0.28 + i * 0.35, i * 0.74, pi * i / 3)
        radius = 0.76 + 0.202 * i
        band = torus(
            "Band %d" % (i + 1),
            (0, 0, 0),
            radius,
            0.039 if i == 0 else 0.019,
            edge if i != 1 else core,
        )
        band.parent = link
        point = sphere(
            "Moon %d" % (i + 1),
            (radius, 0, 0),
            0.096 + 0.018 * i,
            edge if i != 2 else body,
        )
        point.parent = link
        if MOTION != "still":
            rot = link.rotation_euler.copy()
            key(link, "rotation_euler", 1, rot)
            rot.z += 2 * pi * (1 if i % 2 == 0 else -1)
            key(link, "rotation_euler", N, rot)
            interpolate(link, "linear")
    if P.get("title"):
        label("Legend", P["title"], (0, -1.34, 0.408), 3.52, core, 0.31)


def title_shot():
    mat = material("Letterpress", TINT, 0.65, 0.28, 0.035)
    trim = material("Gilt", ACCENT, 0.65, 0.26, 0.025)
    ob = label(
        "Main title", P.get("title", "STUDIO"), (0, 0, 1.42), 4.38, mat, 0.84, 0.095
    )
    l = min(2, ob.dimensions.x * 0.48)
    line = box("Underline", (0, 0.015, 0.968), (l * 2, 0.036, 0.036), trim, 0.017)
    if MOTION != "still":
        for t, angle, z, x in [
            (0, -pi * 0.35, 1.258, 0.03),
            (0.31, 0.085, 1.442, 1.0),
            (0.52, 0, 1.42, 1),
            (1, 0.018, 1.42, 1),
        ]:
            f = fraction(t)
            key(ob, "rotation_euler", f, pi * 0.5 + angle, 0)
            key(ob, "location", f, z, 2)
            key(line, "scale", f, x, 0)
        interpolate(ob)
        interpolate(line)


def physical():
    mats = actor_materials()
    plate = box("Catch tray", (0, 0, -0.076), (4.15, 1.54, 0.152), mats["band"], 0.061)

    def register(ob, kind, shape):
        select(ob)
        bpy.ops.rigidbody.object_add()
        rigid = ob.rigid_body
        rigid.type = kind
        rigid.collision_shape = shape
        rigid.friction = 0.58
        rigid.restitution = P.get("restitution", 0.592)
        rigid.collision_margin = 0.001
        rigid.use_margin = True

    register(plate, "PASSIVE", "BOX")
    for x in (-1.987, 1.987):
        register(
            box("End", (x, 0, 0.18), (0.078, 1.4, 0.36), mats["stripe"], 0.037),
            "PASSIVE",
            "BOX",
        )
    # Low edges are behind and in front. The camera sees the collision bed.
    for y in (0.675, -0.675):
        register(
            box("Rim", (0, y, 0.061), (3.96, 0.06, 0.122), mats["stripe"], 0.026),
            "PASSIVE",
            "BOX",
        )
    rng = random.Random(2719)
    for row in range(3):
        for col in range(5):
            p = (
                (col - 2) * 0.65 + rng.uniform(-0.043, 0.043),
                rng.uniform(-0.163, 0.163),
                1.05 + row * 0.556 + rng.uniform(-0.047, 0.047),
            )
            m = mats[["shell", "stripe", "light"][(row + col) % 3]]
            if (row * 5 + col) % 2:
                ob = box(
                    "Die %d" % (row * 5 + col + 1), p, (0.322, 0.322, 0.322), m, 0.049
                )
                ob.rotation_euler = (
                    rng.uniform(-0.23, 0.23),
                    rng.uniform(-0.28, 0.28),
                    rng.uniform(-0.28, 0.28),
                )
                register(ob, "ACTIVE", "BOX")
            else:
                ob = sphere("Pearl %d" % (row * 5 + col + 1), p, 0.185, m)
                register(ob, "ACTIVE", "SPHERE")
    sc.gravity = (0, 0, -P.get("gravity", 9.81))
    rb = sc.rigidbody_world
    rb.substeps_per_frame = 14
    rb.solver_iterations = 20
    rb.point_cache.frame_start = 1
    rb.point_cache.frame_end = N
    sc.frame_set(1)
    bpy.ops.ptcache.bake_all(bake=True)
    if not rb.point_cache.is_baked:
        raise ValueError("Physics did not finish baking.")


def environment():
    sc.world = bpy.data.worlds.new("Studio world")
    if not sc.world.node_tree:
        sc.world.use_nodes = True
    world = sc.world.node_tree.nodes.get("Background")
    world.inputs["Color"].default_value = color(SKY) + (1,)
    world.inputs["Strength"].default_value = 1 if FLAT else 0.76
    sc.view_settings.view_transform = "Standard" if FLAT else "AgX"
    sc.view_settings.exposure = P.get("exposure", 0)
    sc.unit_settings.system = "METRIC"
    sc.unit_settings.scale_length = 1
    env = collection("Stage · lighting")
    if not FLAT and not ALPHA:
        base = material("Cyclorama", SKY, 0.03, 0.8)
        verts = []
        for x in (-20, 20):
            verts.extend([(x, -28, -0.005), (x, 2.2, -0.005)])
            for step in range(1, 13):
                a = step * pi / 24
                verts.append((x, 2.2 + 2 * sin(a), 1.995 - 2 * cos(a)))
            verts.append((x, 4.2, 18))
        count = len(verts) // 2
        mesh = bpy.data.meshes.new("Sweep")
        mesh.from_pydata(
            verts, [], [(i, i + count, i + count + 1, i + 1) for i in range(count - 1)]
        )
        for poly in mesh.polygons:
            poly.use_smooth = True
        cyc = bpy.data.objects.new("Sweep", mesh)
        env.objects.link(cyc)
        mesh.materials.append(base)
    themes = {
        "studio": ("#fff5ec", "#def2ff", "#fce8bc", 1),
        "moon": ("#9fcaff", "#c39bea", "#86faff", 0.79),
        "daybreak": ("#ffc290", "#fff4db", "#ff9352", 1.1),
        "noir": ("#efeaff", "#526fb0", "#e6edff", 0.76),
    }
    primary, fill, rim, level = themes[P.get("light", "studio")]
    power = level * P.get("intensity", 1)
    for name, p, tint, watts, size in [
        ("Key", (-3.1, -4.7, 5.4), primary, 670, 3.8),
        ("Softbox", (3.1, -2, 2.9), fill, 231, 2.8),
        ("Kicker", (1.44, 2.4, 3.65), rim, 815, 1.76),
        ("Bounce", (-0.13, -2.8, 0.25), primary, 34, 1.89),
    ]:
        data = bpy.data.lights.new(name, "AREA")
        ob = bpy.data.objects.new(name, data)
        env.objects.link(ob)
        ob.location = p
        point(ob, (0, 0, 1.37))
        data.color = color(tint)
        data.energy = watts * power
        data.shape = "DISK"
        data.size = size
        if hasattr(data, "use_shadow_jitter"):
            data.use_shadow_jitter = quality == "high"
    cameras = collection("Stage · framing")
    cam = bpy.data.cameras.new("Studio lens")
    lens = P.get("lens", 54)
    cam.lens = lens
    ob = bpy.data.objects.new("Camera", cam)
    cameras.objects.link(ob)
    sc.camera = ob
    distance = lens / 36 * 5.95
    if FLAT:
        cam.type = "ORTHO"
        cam.ortho_scale = 5.8
    focus = empty("Focus", (0, 0, 1.36), cameras)
    centre = P.get("target", [0, 0, 1.36])
    focus.location = centre
    pitch = 0 if FLAT else 0.096
    motion = P.get("camera", "locked")
    pan = radians(P.get("yaw", 0))

    def pose(t):
        arc = pan + ((t - 0.5) * 0.92 if motion == "arc" else 0)
        zoom = 1.2 - 0.215 * t if motion == "push" else 1
        elev = pitch + 0.29 * (1 - t) if motion == "tilt" else pitch
        r = distance * zoom
        xyz = (sin(arc) * r * cos(elev), -cos(arc) * r * cos(elev), r * sin(elev))
        return tuple(a + b for a, b in zip(xyz, centre))

    if motion == "locked":
        ob.location = pose(0)
    else:
        for i in range(11):
            t = i * 0.1
            key(ob, "location", fraction(t), pose(t))
            if FLAT:
                key(
                    cam,
                    "ortho_scale",
                    fraction(t),
                    5.8 * (1.2 - 0.215 * t) if motion == "push" else 5.8,
                )
        interpolate(ob, "linear")
    follow = P.get("track", [])
    if follow:
        for k in follow:
            key(focus, "location", k["frame"], k["target"])
        interpolate(focus)
    tracking = ob.constraints.new("DAMPED_TRACK")
    tracking.target = focus
    tracking.track_axis = "TRACK_NEGATIVE_Z"
    cam.dof.focus_object = focus
    cam.dof.use_dof = bool(P.get("depth", False)) and not FLAT
    cam.dof.aperture_fstop = P.get("aperture", 2.8)
    cam.dof.aperture_blades = 8


def configure_workspace():
    for screen in bpy.data.screens:
        for area in screen.areas:
            if area.type == "VIEW_3D":
                space = area.spaces.active
                space.region_3d.view_perspective = "CAMERA"
                space.shading.color_type = "MATERIAL"
                space.overlay.show_floor = False
                space.overlay.show_axis_x = False
                space.overlay.show_axis_y = False
                space.overlay.show_cursor = False
                space.clip_end = 1000
    sc.frame_set(1)
    if rig:
        select(rig)
    else:
        select(sc.camera)


def inspect():
    return {
        "blender": bpy.app.version_string,
        "frames": N,
        "engine": sc.render.engine,
        "source": "artist" if JOB.get("artist") else "studio",
        "dimensions": [WIDTH, HEIGHT],
        "subject": SUBJECT,
        "actors": sum(o.type == "ARMATURE" for o in sc.objects),
        "imports": sum("LogicCut model" in o for o in sc.objects),
        "textured": sum("LogicCut textures" in o for o in sc.objects),
        "objects": len(sc.objects),
        "meshes": len(bpy.data.meshes),
        "materials": len(bpy.data.materials),
        "bones": sum(len(a.bones) for a in bpy.data.armatures),
        "poses": sum(len(curves(ob)) for ob in sc.objects if ob.type == "ARMATURE"),
        "placements": sum("LogicCut placement keys" in ob for ob in sc.objects),
        "shapes": sum(max(0, len(k.key_blocks) - 1) for k in bpy.data.shape_keys),
        "rigid": sum(
            bool(ob.rigid_body) and ob.rigid_body.type == "ACTIVE" for ob in sc.objects
        ),
        "baked": bool(sc.rigidbody_world and sc.rigidbody_world.point_cache.is_baked),
        "alpha": ALPHA,
        "motionBlur": sc.render.use_motion_blur,
        "passes": ["Combined", "Z", "Normal", "CryptoObject"]
        + ([] if sc.render.use_motion_blur else ["Vector"])
        if P.get("exr")
        else [],
    }


def exr(frame):
    settings = sc.render.image_settings
    if hasattr(settings, "media_type"):
        settings.media_type = "MULTI_LAYER_IMAGE"
    settings.file_format = "OPEN_EXR_MULTILAYER"
    settings.color_depth = "16"
    settings.exr_codec = "ZIP"
    bpy.data.images["Render Result"].save_render(
        str(PASSES / ("take-%05d.exr" % frame)), scene=sc
    )
    if hasattr(settings, "media_type"):
        settings.media_type = "IMAGE"
    settings.file_format = "PNG"
    settings.color_depth = "8"
    settings.color_mode = "RGBA"


def regular(base, path, folder=False):
    # Parent directories and archive entries are fixed local names. A cache
    # is never followed across a symbolic link, reparse point or user path.
    return (
        not path.is_symlink()
        and not (hasattr(path, "is_junction") and path.is_junction())
        and (path.is_dir() if folder else path.is_file())
        and path.resolve(strict=True).parent == base.resolve(strict=True)
    )


class Reuse:
    def __init__(self):
        self.index = {}
        self.blob = None
        self.checkpoint = None
        self.hits = []
        self.misses = []
        self.enable = bool(
            JOB.get("cache")
            and not JOB.get("artist")
            and not P.get("exr")
            and not P.get("blur")
            and SUBJECT != "simulation"
        )
        self.log = (BASE / "frame-log.jsonl").open("w", encoding="utf-8")
        if not self.enable:
            return
        # Static scene/integrator changes invalidate every frame. Dynamic
        # controls are represented by Blender's evaluated state below.
        static = {
            k: v
            for k, v in P.items()
            if k not in {"sequence", "keys", "face", "reach", "track", "name"}
        }
        if "actors" in static:
            static["actors"] = [
                {
                    k: v
                    for k, v in a.items()
                    if k not in {"sequence", "keys", "face", "reach", "poses"}
                }
                for a in P["actors"]
            ]
        if "objects" in static:
            static["objects"] = [
                {k: v for k, v in o.items() if k not in {"poses", "spin"}}
                for o in P["objects"]
            ]
        identity = {
            "worker": JOB.get("worker"),
            "blender": bpy.app.version_string,
            "build": bpy.app.build_hash.decode("ascii", "replace"),
            "engine": sc.render.engine,
            "recipe": static,
        }
        self.stamp = hashlib.sha256(
            json.dumps(identity, sort_keys=True).encode("utf-8")
        )
        try:
            self.find_prior()
        except (
            OSError,
            ValueError,
            KeyError,
            IndexError,
            TypeError,
            AttributeError,
            RecursionError,
        ):
            self.index = {}
            if self.blob:
                self.blob.close()
            self.blob = None
            self.checkpoint = None

    def find_prior(self):
        parent = JOB.get("prior")
        if not parent:
            return
        key = str(uuid.UUID(parent["id"]))
        root = BASE.parent / key
        if key == BASE.name or not regular(BASE.parent, root, True):
            return
        if parent.get("resume"):
            # Incomplete writes are absent from the append-only checkpoint.
            file = root / "frame-log.jsonl"
            if not regular(root, file) or file.stat().st_size > 1024 * 1024:
                return
            frames = root / "frames"
            if not regular(root, frames, True):
                return
            self.checkpoint = frames
            for line in file.read_text(encoding="utf-8").splitlines():
                try:
                    f, size, stamp, digest = json.loads(line)
                    self.index[f] = (0, size, stamp, digest)
                except (ValueError, TypeError):
                    break
        else:
            index = root / "preview-index.json"
            data = root / "preview-frames.lcc"
            if not regular(root, index) or index.stat().st_size > 128 * 1024:
                return
            if not regular(root, data) or data.stat().st_size > 512 * 1024 * 1024:
                return
            manifest = json.loads(index.read_text(encoding="utf-8"))
            if (
                manifest.get("format") != "logiccut/shot-cache/1"
                or manifest.get("id") != key
                or data.stat().st_size != manifest["bytes"]
            ):
                return
            for f, offset, size, stamp, digest in manifest["frames"]:
                self.index[f] = (offset, size, stamp, digest)
            self.blob = data.open("rb")

    def state(self, f):
        if not self.enable:
            return ""
        # Matrix hashing catches constrained and interpolated changes,
        # including camera focus, auxiliary props and the full IK chain.
        h = self.stamp.copy()
        h.update(struct.pack("<I", f))
        graph = bpy.context.evaluated_depsgraph_get()

        def matrix(m):
            h.update(struct.pack("<16f", *(x for row in m for x in row)))

        for original in sorted(sc.objects, key=lambda ob: ob.name):
            ob = original.evaluated_get(graph)
            matrix(ob.matrix_world)
            if ob.type == "ARMATURE":
                for bone in ob.pose.bones:
                    matrix(bone.matrix)
            elif ob.type == "MESH" and ob.data.shape_keys:
                for shape in ob.data.shape_keys.key_blocks:
                    h.update(struct.pack("<f", shape.value))
            elif ob.type == "CAMERA":
                h.update(struct.pack("<2f", ob.data.lens, ob.data.ortho_scale))
        # Read the named shape channels too. Some dependency graphs bake the
        # deformation directly into an evaluated mesh and omit shape_keys.
        for keys in sorted(bpy.data.shape_keys, key=lambda k: k.name):
            for channel in keys.key_blocks:
                h.update(struct.pack("<f", channel.value))
        return h.hexdigest()

    def restore(self, f, file, sig):
        if f not in self.index:
            return False
        offset, size, stamp, digest = self.index[f]
        if stamp != sig:
            return False
        if not isinstance(size, int) or not (64 <= size <= 40 * 1024 * 1024):
            return False
        if not isinstance(offset, int) or not (0 <= offset <= 512 * 1024 * 1024):
            return False
        try:
            if self.checkpoint is not None:
                source = self.checkpoint / ("take-%05d.png" % f)
                if (
                    not regular(self.checkpoint, source)
                    or source.stat().st_size != size
                ):
                    return False
                with source.open("rb") as handle:
                    data = handle.read(size)
            elif self.blob is not None:
                self.blob.seek(offset)
                data = self.blob.read(size)
            else:
                return False
            if (
                len(data) != size
                or hashlib.sha256(data).hexdigest() != digest
                or not data.startswith(b"\x89PNG\r\n\x1a\n")
                or data[16:24] != struct.pack(">II", WIDTH, HEIGHT)
                or not data.endswith(b"IEND\xaeB\x60\x82")
            ):
                self.misses.append(f)
                return False
            with file.open("xb") as out:
                out.write(data)
            self.hits.append(f)
            return True
        except OSError:
            return False

    def record(self, f, file, sig):
        if not self.log:
            return
        with file.open("rb") as src:
            digest = hashlib.file_digest(src, "sha256").hexdigest()
        self.log.write(
            json.dumps([f, file.stat().st_size, sig, digest], separators=(",", ":"))
            + "\n"
        )
        self.log.flush()

    def close(self):
        if self.blob:
            self.blob.close()
        if self.log:
            self.log.close()


def portable_source():
    """Keep only packed media and local relative names in generated scenes."""
    if bpy.data.libraries or bpy.data.texts:
        return False
    for i, image in enumerate(bpy.data.images):
        if image.source != "FILE" or image.type in {"RENDER_RESULT", "COMPOSITING"}:
            continue
        if not image.packed_file:
            return False
        name = f"//Textures/Texture-{i + 1}" + Path(image.filepath).suffix.lower()
        image.filepath_raw = name
        for entry in image.packed_files:
            if hasattr(entry, "filepath") and not entry.is_property_readonly(
                "filepath"
            ):
                entry.filepath = name
    for i, sound in enumerate(bpy.data.sounds):
        if not sound.packed_file:
            return False
        sound.filepath = f"//Dialogue/Guide-{i + 1}.wav"
        if not sound.packed_file:
            return False
    return True


def allow_glb():
    models = [o for o in sc.objects if "LogicCut model" in o]
    return (
        all(len(o.data.polygons) > 0 for o in models)
        and sum(len(o.data.vertices) for o in models) <= 1500000
        and sum(len(o.data.polygons) for o in models) <= 3000000
    )


def main():
    global group, rig
    rig = None
    mapping = None
    facial = None
    progress("Building")
    if not JOB.get("artist"):
        group = collection("Subject · " + P.get("name", "Shot"))
        if SUBJECT in ("rig3d", "rig2d"):
            rig = skeleton()
            eyes, face = make_actor()
            if P.get("sequence"):
                direct_motion()
            else:
                rig_motion()
            expressions(eyes, face)
        elif SUBJECT == "orbit":
            orrery()
        elif SUBJECT == "type":
            title_shot()
        elif SUBJECT == "simulation":
            progress("Baking")
            physical()
        cast_members()
        if P.get("objects"):
            group = collection("Objects")
            primitives()
        environment()
        configure_workspace()
        if rig:
            rig["LogicCut base"] = [v for row in Matrix.Identity(4) for v in row]
            rig["LogicCut start"] = [v for row in rig.matrix_basis for v in row]
    elif JOB.get("retarget") is not None:
        mapping = directed_artist()
        facial = animate_face(rig)
    else:
        # Never enable the artist file's compositor or sequencer in Studio.
        # Leave custom source settings outside this render unchanged.
        sc.frame_set(1)
    if JOB.get("exchange") and not JOB.get("artist"):
        export_scene_glb()
        return
    portable = False
    if not JOB.get("artist") or mapping is not None:
        sc["LogicCut"] = json.dumps(P, ensure_ascii=False)
        # A portable source includes dialogue, actions, camera and materials.
        bpy.ops.file.pack_all()
        if not JOB.get("artist"):
            portable = portable_source()
        sc.render.filepath = "//frames/take-"
        bpy.ops.wm.save_as_mainfile(
            filepath=str(BASE / "shot.blend"),
            compress=True,
            relative_remap=not portable,
        )
    details = inspect()
    details.update(
        {
            "portable": portable,
            "packedAudio": len(bpy.data.sounds) if portable else 0,
            "glb": portable and allow_glb(),
        }
    )
    if mapping is not None:
        details["retarget"] = mapping
        details["expressionTracks"] = facial
    (BASE / "scene.json").write_text(json.dumps(details), encoding="utf-8")
    print("LOGICCUT", json.dumps(details), flush=True)
    cache = Reuse()
    progress("Rendering")
    for frame in JOB.get("frames", range(1, N + 1)):
        sc.frame_set(frame)
        file = FRAMES / ("take-%05d.png" % frame)
        signature = cache.state(frame)
        reused = cache.restore(frame, file, signature)
        if not reused:
            sc.render.filepath = str(file)
            bpy.ops.render.render(write_still=True, use_viewport=False)
            if P.get("exr"):
                exr(frame)
        if not file.is_file() or file.stat().st_size < 64:
            raise ValueError("Blender did not write the frame.")
        cache.record(frame, file, signature)
        progress("Reusing" if reused else "Rendering", frame)
    cache.close()
    details.update(
        {
            "reused": len(cache.hits),
            "cachedFrames": cache.hits,
            "invalidCache": cache.misses,
            "cacheable": cache.enable,
        }
    )
    (BASE / "scene.json").write_text(json.dumps(details), encoding="utf-8")
    progress("Rendered", N)


main()
