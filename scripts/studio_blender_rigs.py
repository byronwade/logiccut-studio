"""Trusted Studio armature reader. This module has no model-driven imports.

The host writes this source, compiled into the release, in a fresh job folder.
Source blend files come through the native trust prompt with scripts disabled.
"""

import json
import math
import sys
from pathlib import Path
import bpy
from mathutils import Matrix, Vector

ROLES = (
    "root",
    "chest",
    "head",
    "upper.L",
    "upper.R",
    "lower.L",
    "lower.R",
    "thigh.L",
    "thigh.R",
    "shin.L",
    "shin.R",
    "hand.L",
    "hand.R",
    "foot.L",
    "foot.R",
    "antenna",
)
REQUIRED = ROLES[:11]
NAMES = {
    "root": ("hips", "pelvis", "hip", "root"),
    "chest": (
        "chest",
        "spine2",
        "spine03",
        "spine002",
        "upperchest",
        "spine1",
        "spine",
        "torso",
    ),
    "head": ("head",),
    "antenna": ("antenna",),
    "upper": ("upperarm", "arm", "upper"),
    "lower": ("forearm", "lowerarm", "elbow", "lower"),
    "thigh": ("upleg", "upperleg", "thigh"),
    "shin": ("leg", "shin", "lowerleg", "calf"),
    "hand": ("hand", "wrist"),
    "foot": ("foot", "ankle"),
}


def rig_problem(code):
    folder = Path(sys.argv[sys.argv.index("--") + 1]).resolve(strict=True)
    (folder / "problem.json").write_text(json.dumps({"code": code}), encoding="utf-8")
    raise ValueError("Character cannot be animated with this mapping.")


def plain_name(name):
    return (
        bool(name.strip()) and len(name.encode("utf-8")) <= 255 and name.isprintable()
    )


def normalize_bone(name):
    simple = name.rsplit(":", 1)[-1].casefold()
    clean = "".join(ch for ch in simple if ch.isalnum())
    for prefix in ("mixamorig", "jbip", "bip001", "bip01", "def"):
        if clean.startswith(prefix):
            clean = clean[len(prefix) :]
            break
    return clean


def suggestions(role):
    limb, _, side = role.partition(".")
    if not side:
        yield from NAMES[limb]
    else:
        for noun in NAMES[limb]:
            for tag in ("left" if side == "L" else "right", side.lower()):
                yield tag + noun
                yield noun + tag


def mapped_bones(ob, overrides=None):
    all_names = {b.name for b in ob.data.bones if plain_name(b.name)}
    aliases = {}
    for name in all_names:
        aliases.setdefault(normalize_bone(name), []).append(name)
    try:
        saved = json.loads(ob.get("LogicCut joints", "{}"))
        if not isinstance(saved, dict):
            saved = {}
    except (TypeError, ValueError, RecursionError):
        saved = {}
    found = {}
    for role in ROLES:
        if overrides is not None and role in overrides:
            value = overrides[role]
            if value:
                if value not in all_names:
                    rig_problem("mapping")
                found[role] = value
            continue
        preferred = saved.get(role)
        if isinstance(preferred, str) and preferred in all_names:
            found[role] = preferred
        elif role in all_names and (
            role != "root" or ("chest" in all_names and "upper.L" in all_names)
        ):
            found[role] = role
        else:
            for candidate in suggestions(role):
                matches = aliases.get(candidate, [])
                if len(matches) == 1:
                    found[role] = matches[0]
                    break
    return found


def is_child(ob, parent):
    while ob.parent:
        ob = ob.parent
        if ob == parent:
            return True
    return False


def validate_rig(ob, found):
    # These checks are conservative. No constraint is silently disabled.
    missing = [role for role in REQUIRED if role not in found]
    failures = {}

    def reject(code, line):
        if code not in failures:
            failures[code] = line

    if len(set(found.values())) != len(found):
        reject("mapping", "Choose a different bone for every joint.")
    by_role = {r: ob.data.bones[n] for r, n in found.items()}
    relationships = [("chest", "root"), ("head", "chest")]
    for s in (".L", ".R"):
        relationships.extend(
            [
                ("upper" + s, "chest"),
                ("lower" + s, "upper" + s),
                ("hand" + s, "lower" + s),
                ("thigh" + s, "root"),
                ("shin" + s, "thigh" + s),
                ("foot" + s, "shin" + s),
            ]
        )
    for child, parent in relationships:
        if (
            child in found
            and parent in found
            and not is_child(by_role[child], by_role[parent])
        ):
            reject("mapping", "Check the parent of " + child + ".")
    if not missing:
        shoulder = by_role["upper.L"].head_local - by_role["upper.R"].head_local
        up = by_role["head"].head_local - by_role["root"].head_local
        if up.length < 1e-5 or shoulder.cross(up).length < 1e-7:
            reject("transform", "Use a character with distinct arms, head and hips.")
    scale = ob.matrix_world.to_scale()
    if (
        not all(map(math.isfinite, scale))
        or min(scale) <= 1e-7
        or max(scale) > min(scale) * 1.001
        or ob.matrix_world.to_3x3().determinant() <= 0
    ):
        reject("transform", "Apply a positive uniform armature scale.")
    active = lambda c: not c.mute and c.influence > 1e-6
    if any(active(c) for c in ob.constraints):
        reject("constraints", "Bake armature constraints to a clean rig.")
    for role, b in by_role.items():
        if not b.use_inherit_rotation or b.length < 1e-7:
            reject("transform", "Check the rest orientation of " + role + ".")
        if any(active(c) for c in ob.pose.bones[b.name].constraints):
            reject("constraints", "Bake active constraints on " + role + ".")
    ad = ob.animation_data
    if ad and (
        len(ad.drivers)
        or (ad.use_nla and any(not t.mute and t.strips for t in ad.nla_tracks))
    ):
        reject("constraints", "Bake armature drivers or NLA before mapping.")
    if ob.override_library or ob.library or ob.data.library:
        reject("packed", "Use a local copy of the armature.")
    return missing, failures


def packed_assets():
    if bpy.data.libraries:
        rig_problem("packed")
    for image in bpy.data.images:
        if (
            image.source in {"FILE", "SEQUENCE", "MOVIE", "TILED"}
            and image.filepath
            and not image.packed_file
        ):
            rig_problem("packed")
    for bank in (bpy.data.sounds, bpy.data.fonts):
        for item in bank:
            if item.filepath and item.filepath != "<builtin>" and not item.packed_file:
                rig_problem("packed")
    if bpy.data.movieclips or bpy.data.cache_files or bpy.data.volumes:
        rig_problem("packed")


def profile_for(found):
    return "studio" if all(found.get(k) == k for k in REQUIRED) else "humanoid"


def inspect_character():
    if not bpy.app.background or bpy.app.version < (5, 0, 0):
        raise RuntimeError("Use Blender 5 or later in background mode.")
    base = Path(sys.argv[sys.argv.index("--") + 1]).resolve(strict=True)
    bpy.context.preferences.filepaths.use_auto_save_temporary_files = False
    bpy.ops.wm.open_mainfile(
        filepath=str(base / "artist.blend"), load_ui=False, use_scripts=False
    )
    sc = bpy.context.scene
    packed_assets()
    rigs = [ob for ob in sc.objects if ob.type == "ARMATURE" and plain_name(ob.name)]
    result = {
        "camera": sc.camera is not None,
        "lights": sum(ob.type == "LIGHT" and not ob.hide_render for ob in sc.objects),
        "roles": ROLES,
        "required": REQUIRED,
        "rigs": [],
        "truncated": len(rigs) > 8,
    }
    cap = 64000
    for ob in rigs[:8]:
        found = mapped_bones(ob)
        missing, blocked = validate_rig(ob, found)
        choices = []
        # Keep mapped bones selectable even on very large facial rigs.
        available = dict.fromkeys(
            list(found.values())
            + sorted((b.name for b in ob.data.bones), key=str.casefold)
        )
        for name in available:
            if not plain_name(name):
                continue
            size = len(json.dumps(name, ensure_ascii=False).encode("utf-8")) + 1
            if len(choices) >= 256 or size > cap:
                result["truncated"] = True
                break
            choices.append(name)
            cap -= size
        result["rigs"].append(
            {
                "armature": ob.name,
                "preset": profile_for(found),
                "names": choices,
                "bones": found,
                "missing": missing,
                "blocked": list(blocked.values()),
                "compatible": not missing and not blocked,
                "expressions": sorted({role for _, _, role in face_channels(ob)}),
            }
        )
    payload = json.dumps(result, ensure_ascii=False, separators=(",", ":"))
    if len(payload.encode("utf-8")) > 125000:
        rig_problem("mapping")
    (base / "probe.json").write_text(payload, encoding="utf-8")


# The following functions run only after the native editor has requested a
# character performance. A temporary reference rig is evaluated once for
# each frame. The result remains a normal Blender action on the target.
def rest_axes(roles):
    right = roles["upper.L"].head_local - roles["upper.R"].head_local
    up = roles["head"].head_local - roles["root"].head_local
    up.normalize()
    across = right - up * right.dot(up)
    across.normalize()
    if across.length < 0.98:
        rig_problem("transform")
    return Matrix((across, up.cross(across), up)).transposed()


def linked_lengths(roles, upper, lower, end):
    first = roles[upper].head_local
    second = roles[lower].head_local
    endpos = roles[end].head_local if end in roles else roles[lower].tail_local
    if min((second - first).length, (endpos - second).length) < 1e-6:
        rig_problem("transform")
    return second - first, endpos - second


def aim(v, w):
    return v.normalized().rotation_difference(w.normalized()).to_matrix()


def preserve_contacts(rest_a, rest_b, target, pole, old_a, old_b):
    # Solve the two-link chain with the artist's actual segment lengths.
    # A pole projected off the contact line preserves knee direction.
    a, b = rest_a.length, rest_b.length
    if target.length < 1e-6:
        return old_a, old_b
    axis = target.normalized()
    dist = max(abs(a - b) + 1.0e-8, min(a + b - 1.0e-8, target.length))
    along = (dist * dist + a * a - b * b) / (2 * dist)
    f = pole - axis * axis.dot(pole)
    if f.length < 1e-7:
        return old_a, old_b
    first = axis * along + f.normalized() * math.sqrt(max(0, a * a - along * along))
    second = axis * dist - first
    return aim(old_a @ rest_a, first) @ old_a, aim(old_b @ rest_b, second) @ old_b


def rest_plan(actor, guide, names):
    src = guide.data.bones
    target = {key: actor.data.bones[name] for key, name in names.items()}
    rot = rest_axes(target)
    roles = {name: key for key, name in names.items()}
    parent = {}
    local = {}
    adjust = {}
    legs = []
    lengths = []
    rests = []
    for key, bone in target.items():
        node = bone.parent
        while node and node.name not in roles:
            node = node.parent
        parent[key] = roles[node.name] if node else None
        local[key] = bone.matrix_local.to_3x3().normalized()
    for s in (".L", ".R"):
        for joints in [("upper", "lower", "hand"), ("thigh", "shin", "foot")]:
            high, low, tip = [name + s for name in joints]
            rv, sv = linked_lengths(src, high, low, tip)
            av, bv = linked_lengths(target, high, low, tip)
            # Correct A and T rest poses and differing bone roll before
            # converting from armature orientation to local channels.
            adjust[high] = aim(rot.transposed() @ av, rv)
            adjust[low] = aim(rot.transposed() @ bv, sv)
            if joints[0] == "thigh":
                lengths.append((av.length + bv.length) / (rv.length + sv.length))
                rests.append(target[high].head_local + av + bv)
                legs.append((high, low, av, bv))
    ratio = sum(lengths) * 0.5
    floor = (rests[0] + rests[1]) * 0.5 - rot @ Vector((0, 0, 0.185 * ratio))
    stage = (rot * ratio).to_4x4()
    stage.translation = floor
    return rot, local, parent, adjust, legs, ratio, stage


def orig_basis(actor):
    basis = actor.matrix_basis.copy()
    # Reopening a baked Studio action must not apply its first-frame
    # translation twice. Keep edits an artist made since the last take.
    try:
        for key in ("LogicCut base", "LogicCut start"):
            if len(actor[key]) != 16:
                raise ValueError()
            if not all(math.isfinite(v) for v in actor[key]):
                raise ValueError()

        def mat(key):
            v = tuple(actor[key])
            return Matrix(tuple(v[i : i + 4] for i in range(0, 16, 4)))

        basis = basis @ mat("LogicCut start").inverted() @ mat("LogicCut base")
    except (ValueError, TypeError, KeyError):
        pass
    return basis


def track_samples(actor, guide, names):
    rot, local, parent, adjust, legs, ratio, stage = rest_plan(actor, guide, names)
    rt = rot.transposed()
    identity = Matrix.Identity(3)
    offsets = {
        k: b.matrix_local.to_3x3().normalized().transposed()
        for k, b in guide.data.bones.items()
    }
    out = {k: [] for k in names}
    out["@orientation"] = []
    out["@position"] = []

    def push(name, matrix):
        q = matrix.to_quaternion()
        q.normalize()
        track = out[name]
        if track and track[-1].dot(q) < 0:
            q.negate()
        track.append(q)

    sc.frame_set(1)
    original = orig_basis(actor)
    world = actor.matrix_world @ actor.matrix_basis.inverted() @ original
    placement = world @ stage
    transform = original @ stage
    inverse_stage = stage.inverted()
    for f in range(1, N + 1):
        if f in (1, N) or f % 10 == 0:
            progress("Matching joints", f)
        sc.frame_set(f)
        native = guide.pose.bones
        values = {k: native[k].matrix.to_3x3().normalized() @ offsets[k] for k in names}
        body = {
            k: rot @ value @ adjust.get(k, identity) @ rt for k, value in values.items()
        }
        for high, low, av, bv in legs:
            # Convert guide contacts through the common leg scale, not the
            # arm length. A differently proportioned rig keeps planted feet.
            ankle = rot @ (native[low].tail - native[high].head) * ratio
            pole = rot @ (native[high].tail - native[high].head) * ratio
            body[high], body[low] = preserve_contacts(
                av, bv, ankle, pole, body[high], body[low]
            )
        for s in (".L", ".R"):
            hand, elbow = "hand" + s, "lower" + s
            if hand in names:
                body[hand] = (
                    body[elbow] @ rot @ values[elbow].transposed() @ values[hand] @ rt
                )
        for key, basis in local.items():
            inherited = body.get(parent[key], identity)
            push(key, basis.transposed() @ inherited.transposed() @ body[key] @ basis)
        # Convert guide-space root motion to the character's local origin,
        # preserving its object parent and original size.
        motion = transform @ guide.matrix_basis @ inverse_stage
        push("@orientation", motion.to_3x3().normalized())
        out["@position"].append(motion.translation.copy())
    sc.frame_set(1)
    return out, original, placement


def matrix_values(m):
    return [v for row in m for v in row]


def duplicate_action(actor):
    # Copy an existing action to retain finger animation and custom controls.
    # Delete only the channels we replace, and preserve the complete original.
    anim = actor.animation_data
    if not anim or not anim.action:
        return
    old = anim.action
    old.use_fake_user = True
    slot = anim.action_slot.identifier if anim.action_slot else None
    anim.action = old.copy()
    if slot:
        target = next((s for s in anim.action.slots if s.identifier == slot), None)
        if target:
            anim.action_slot = target


def preserve_action(actor, roles):
    duplicate_action(actor)
    channels = (
        "location",
        "scale",
        "rotation_euler",
        "rotation_axis_angle",
        "rotation_quaternion",
    )
    replaced = set(channels)
    for b in roles.values():
        for key in channels:
            replaced.add(b.path_from_id(key))
    bag = curves(actor)
    for fc in list(bag):
        if fc.data_path in replaced:
            bag.remove(fc)


def bake_character(actor, guide, names):
    tracks, original, placement = track_samples(actor, guide, names)
    roles = {key: actor.pose.bones[name] for key, name in names.items()}
    preserve_action(actor, roles)
    actor.rotation_mode = "QUATERNION"
    actor.matrix_basis = original
    for bone in roles.values():
        bone.rotation_mode = "QUATERNION"
        bone.matrix_basis = Matrix.Identity(4)
    for role, values in tracks.items():
        owner = actor if role.startswith("@") else roles[role]
        attr = "location" if role == "@position" else "rotation_quaternion"
        setattr(owner, attr, values[0])
        owner.keyframe_insert(data_path=attr, frame=1)
        path = attr if owner == actor else owner.path_from_id(attr)
        for fc in [c for c in curves(actor) if c.data_path == path]:
            i = fc.array_index
            fc.keyframe_points.clear()
            fc.keyframe_points.add(N)
            points = [x for f, v in enumerate(values, 1) for x in (f, v[i])]
            fc.keyframe_points.foreach_set("co", points)
            for k in fc.keyframe_points:
                k.interpolation = "LINEAR"
            fc.update()
    actor.animation_data.action.name = "Studio · " + P.get("name", "Performance")
    actor["LogicCut joints"] = json.dumps(names, ensure_ascii=False)
    sc.frame_set(1)
    actor["LogicCut base"] = matrix_values(original)
    actor["LogicCut start"] = matrix_values(actor.matrix_basis)
    return placement


def framing_for_actor(placement):
    # Parent only the freshly built stage. Preserve all artist lights and
    # cameras on the source and keep them editable on the new take.
    original = set(sc.objects)
    for ob in original:
        if ob.type == "LIGHT":
            ob.hide_render = True
    environment()
    parts = [ob for ob in sc.objects if ob not in original]
    space = empty("Studio · stage origin", c=collection("Studio · placement"))
    space.matrix_world = placement
    size = placement.to_scale().x
    for ob in parts:
        if not ob.parent:
            ob.parent = space
        if ob.type == "LIGHT":
            ob.data.energy *= size * size
        if ob.type == "CAMERA":
            ob.data.clip_start = max(0.0001, 0.01 * size)
            ob.data.clip_end = max(1000.0, 120 * size)
            if ob.data.type == "ORTHO":
                ob.data.ortho_scale *= size


EXPRESSION_NAMES = {
    "open": ("jawopen", "jaw", "mouthopen", "moutha", "aa", "visemeaa"),
    "round": ("mouthfunnel", "mouthpucker", "round", "mouthround", "visemeo"),
    "smile": ("mouthsmile", "smile", "lipsmile"),
    "blink": ("eyeblink", "blink", "eyesclosed"),
}


def expression_role(name):
    token = normalize_bone(name)
    for role, aliases in EXPRESSION_NAMES.items():
        if token in aliases:
            return role
        for side in ("l", "r", "left", "right"):
            if any(token in (a + side, side + a) for a in aliases):
                return role
    return None


def face_channels(actor):
    # Only meshes bound to this armature. Skip shared geometry, absolute
    # shape sequences, driven values and NLA to protect existing controls.
    seen = set()
    for ob in bpy.context.scene.objects:
        if ob.type != "MESH" or ob.data.users != 1 or ob.data.library:
            continue
        skin = any(m.type == "ARMATURE" and m.object == actor for m in ob.modifiers)
        if not skin and ob.parent != actor:
            continue
        keys = ob.data.shape_keys
        if not keys or keys in seen or not keys.use_relative or keys.library:
            continue
        seen.add(keys)
        ad = keys.animation_data
        if ad and ad.use_nla and any(not t.mute and t.strips for t in ad.nla_tracks):
            continue
        driven = {d.data_path for d in ad.drivers} if ad else set()
        for channel in keys.key_blocks:
            if channel == keys.reference_key or channel.mute:
                continue
            role = expression_role(channel.name)
            if role and channel.path_from_id("value") not in driven:
                yield keys, channel, role


def animate_face(actor):
    curves_to_write = {name: {} for name in EXPRESSION_NAMES}
    spoken = analyse_dialogue()
    for row in spoken + P.get("face", []):
        for name, track in curves_to_write.items():
            if name in row:
                track[row["frame"]] = row[name]
    requested = {role for role, track in curves_to_write.items() if track}
    detected = set()
    applied = set()
    animated = 0
    replaced = set()
    for keys, channel, role in face_channels(actor):
        detected.add(role)
        track = curves_to_write[role]
        if not track:
            continue
        if keys not in replaced:
            duplicate_action(keys)
            replaced.add(keys)
        path = channel.path_from_id("value")
        bag = curves(keys)
        old = next((fc for fc in bag if fc.data_path == path), None)
        if old and (old.modifiers or old.lock):
            continue
        # Hold the original facial expression at the edges unless directed.
        points = {f: old.evaluate(f) if old else channel.value for f in (1, N)}
        points.update(track)
        if old:
            for i in range(len(old.keyframe_points) - 1, -1, -1):
                keyframe = old.keyframe_points[i]
                if 1 <= keyframe.co[0] <= N:
                    old.keyframe_points.remove(keyframe, fast=True)
        for frame, amount in sorted(points.items()):
            key(
                channel,
                "value",
                frame,
                min(channel.slider_max, max(channel.slider_min, amount)),
            )
        fc = next((c for c in curves(keys) if c.data_path == path), None)
        if fc:
            for point in fc.keyframe_points:
                if 1 <= point.co[0] <= N:
                    point.interpolation = "BEZIER"
                    point.handle_left_type = point.handle_right_type = "AUTO_CLAMPED"
            fc.update()
            animated += 1
            applied.add(role)
    if spoken:
        seq = sc.sequence_editor_create()
        taken = {item.channel for item in seq.strips}
        channel = next((i for i in range(1, 129) if i not in taken), None)
        if channel:
            seq.strips.new_sound(
                "Studio · dialogue", str(BASE / "dialogue.wav"), channel, 1
            )
    sc.frame_set(1)
    return {
        "available": sorted(detected),
        "applied": sorted(applied),
        "unmatched": sorted(requested - applied),
        "channels": animated,
        "guide": bool(spoken),
    }


def directed_artist():
    global rig, group
    packed_assets()
    options = JOB["retarget"]
    candidates = [
        o
        for o in sc.objects
        if o.type == "ARMATURE"
        and (not options.get("armature") or o.name == options["armature"])
    ]
    if len(candidates) != 1:
        rig_problem("ambiguous")
    actor = candidates[0]
    names = mapped_bones(actor, options.get("bones"))
    missing, blocked = validate_rig(actor, names)
    if missing:
        rig_problem("mapping")
    if blocked:
        rig_problem(next(iter(blocked)))
    if options.get("preset") == "studio" and profile_for(names) != "studio":
        rig_problem("mapping")
    sc.frame_set(1)
    group = collection("Reference · temporary")
    rig = skeleton()
    direct_motion()
    placement = bake_character(actor, rig, names)
    guide_mesh = rig.data
    guide_action = rig.animation_data.action
    bpy.data.objects.remove(rig, do_unlink=True)
    if not guide_mesh.users:
        bpy.data.armatures.remove(guide_mesh)
    if not guide_action.users:
        bpy.data.actions.remove(guide_action)
    bpy.data.collections.remove(group)
    rig = actor
    framing = options.get("framing", "scene")
    if framing == "studio" or not sc.camera:
        framing = "studio"
        framing_for_actor(placement)
    sc.frame_set(1)
    if actor.name in bpy.context.view_layer.objects and not actor.hide_select:
        select(actor)
    return {
        "preset": profile_for(names),
        "armature": actor.name,
        "bones": names,
        "framing": framing,
    }
