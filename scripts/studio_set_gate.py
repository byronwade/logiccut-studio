"""Fixed-input gate for the staged editable-set experiment.

Native launcher supplies the static parser plus this trusted module on stdin.
The private, single-use working directory is created by the native picker.
No model, editable field or user-selected path is ever interpreted as code.
"""

import os
from itertools import islice
from pathlib import Path
import re
import stat
import sys

if __name__ != "__main__":
    from studio_set_view import view_packet, VIEW_LIMIT, TooDetailed
    from studio_editable_set import (
        Set,
        Rejected,
        check,
        fields,
        strict_pairs,
        bad,
        LIMIT,
        LIGHT,
        pick,
        integer,
        pi,
    )
    from hashlib import sha256
    import json

SCHEMA = "logiccut/scene-gate/1"
REQUEST_BYTES = 192 * 1024
REPLY_BYTES = 1_048_576
BASENAME = re.compile(r"set-work-[0-9a-f]{32}")
SIGNATURE = re.compile(r"[0-9a-f]{64}")


def clean_file(metadata, limit):
    return (
        stat.S_ISREG(metadata.st_mode)
        and metadata.st_nlink == 1
        and 0 < metadata.st_size <= limit
        and not getattr(metadata, "st_file_attributes", 0) & 0x400
    )


def checked_input(root, leaf, expected, max_bytes):
    check(leaf in {"source.glb", "proposal.json"})
    file = root / leaf
    before = os.stat(file, follow_symlinks=False)
    check(clean_file(before, max_bytes), "Unsafe input")
    flags = os.O_RDONLY | getattr(os, "O_BINARY", 0) | getattr(os, "O_NOFOLLOW", 0)
    with os.fdopen(os.open(file, flags), "rb") as stream:
        opened = os.fstat(stream.fileno())
        check(
            clean_file(opened, max_bytes) and os.path.samestat(before, opened),
            "Changed input",
        )
        content = stream.read(max_bytes + 1)
        after = os.fstat(stream.fileno())
    check(
        opened.st_size == len(content) == after.st_size
        and opened.st_mtime_ns == after.st_mtime_ns
        and sha256(content).hexdigest() == expected,
        "Stale revision",
    )
    return content


def describe(scene):
    # Keep arbitrary source strings, asset extras and raw file identifiers away
    # from any tool reply. These indices are valid for one revision only.
    rows = []
    tracked = {}
    for _, i, slot in scene.tracks:
        tracked[i] = (
            tracked.get(i, 0)
            | {"translation": 1, "rotation": 2, "scale": 4, "weights": 8}[slot]
        )
    for i, node in enumerate(scene.nodes):
        mesh = node.get("mesh")
        role = (
            (1 if "mesh" in node else 0)
            | (2 if i in scene.joints else 0)
            | (4 if "skin" in node else 0)
        )
        role |= (
            (8 if "camera" in node else 0)
            | (16 if LIGHT in node.get("extensions", {}) else 0)
            | (32 if "matrix" in node else 0)
        )
        rows.append(
            [
                scene.parent.get(i, -1),
                role,
                tracked.get(i, 0),
                scene.morphs[mesh] if mesh is not None else 0,
                len(scene.m["meshes"][mesh]["primitives"]) if mesh is not None else 0,
            ]
        )
    clips = []
    for action in scene.m.get("animations", []):
        start = 86400
        end = 0
        used = {action["samplers"][c["sampler"]]["input"] for c in action["channels"]}
        for index in used:
            for (t,) in scene.rows(index):
                start = min(start, t)
                end = max(end, t)
        clips.append([start, end])
    return dict(counts=scene.describe(), layers=rows, clips=clips)


PAGE_KEYS = 128
SLOTS = {"translation": 1, "rotation": 2, "scale": 4, "weights": 8}


def studio_value(path, v):
    # Undo from_studio() without renormalizing or moving the production rest pose.
    if path == "weights":
        return list(v)
    if path == "rotation":
        x, y, z, w = v
        return [x, -z, y, w]
    x, y, z = v
    return [x, z if path == "scale" else -z, y]


def key_page(scene, clip, node, path, offset, n):
    i = scene.tracks.get((clip, node, path))
    if i is None:
        check(offset == 0)
        return dict(mode=0, total=0, offset=0, keys=[])
    action = scene.m["animations"][clip]
    sampler = action["samplers"][action["channels"][i]["sampler"]]
    curve = sampler.get("interpolation", "LINEAR")
    interpolation = {"LINEAR": 1, "STEP": 2, "CUBICSPLINE": 3}[curve]
    stride = 3 if interpolation == 3 else 1
    components = n if path == "weights" else 1
    total = scene.m["accessors"][sampler["input"]]["count"]
    check(offset < total)
    end = min(offset + PAGE_KEYS, total)
    times = islice(scene.rows(sampler["input"]), offset, end)
    rows = islice(
        scene.rows(sampler["output"]),
        offset * stride * components,
        end * stride * components,
    )
    keys = []
    for (t,) in times:
        section = list(islice(rows, stride * components))
        check(len(section) == stride * components)
        # Cubic-spline tangents stay in the file. Only each key's value can be inspected.
        first = components if stride == 3 else 0
        v = [x for group in section[first : first + components] for x in group]
        keys.append([t, *studio_value(path, v)])
    check(len(keys) == end - offset)
    return dict(mode=interpolation, total=total, offset=offset, keys=keys)


def controls(scene, q):
    fields(q, "node primitive clip path offset")
    ident = integer(q["node"], 0, len(scene.nodes) - 1)
    clip = integer(q["clip"], 0, min(63, len(scene.m.get("animations", []))))
    primitive = integer(q["primitive"], 0, 8191)
    offset = integer(q["offset"], 0, 999999)
    path = q["path"]
    check(path in SLOTS)
    node = scene.nodes[ident]
    locked = 0
    translation = rotation = scale = weights = material = lens = light = []
    if "matrix" in node:
        locked = 15
    else:
        translation = studio_value("translation", node.get("translation", [0] * 3))
        rotation = studio_value("rotation", node.get("rotation", [0, 0, 0, 1]))
        scale = studio_value("scale", node.get("scale", [1] * 3))
        if ident in scene.joints:
            locked |= 7
        for _, i, channel in scene.tracks:
            if ident == i:
                locked |= SLOTS[channel] & 7
    if "mesh" in node:
        mesh = scene.m["meshes"][node["mesh"]]
        part = pick(mesh["primitives"], primitive)
        n = scene.morphs[node["mesh"]]
        weights = list(node.get("weights", mesh.get("weights", [0] * n)))
        mat = scene.m["materials"][part["material"]] if "material" in part else {}
        pbr = mat.get("pbrMetallicRoughness", {})
        material = [
            *pbr.get("baseColorFactor", [1] * 4),
            pbr.get("roughnessFactor", 1),
            pbr.get("metallicFactor", 1),
            int("baseColorTexture" in pbr),
        ]
    else:
        check(primitive == 0)
    if "camera" in node:
        camera = scene.m["cameras"][node["camera"]]
        if camera["type"] == "perspective":
            lens = [camera["perspective"]["yfov"] * 180 / pi]
    if LIGHT in node.get("extensions", {}):
        lamp = scene.lights[node["extensions"][LIGHT]["light"]]
        typ = {"point": 1, "spot": 2, "directional": 3}[lamp["type"]]
        light = [*lamp.get("color", [1] * 3), lamp.get("intensity", 1), typ]
    check(path != "weights" or weights)
    track = key_page(scene, clip, ident, path, offset, len(weights))
    if (
        track["mode"] == 3
        or track["total"] > 120000
        or track["total"] * (len(weights) if path == "weights" else 1) >= 500000
    ):
        locked |= 8
    return dict(
        node=ident,
        primitive=primitive,
        clip=clip,
        channel=SLOTS[path],
        locked=locked,
        translation=translation,
        rotation=rotation,
        scale=scale,
        weights=weights,
        material=material,
        lens=lens,
        light=light,
        track=track,
    )


def run(root, source_hash, request_hash):
    check(SIGNATURE.fullmatch(source_hash) and SIGNATURE.fullmatch(request_hash))
    check(
        root.is_absolute()
        and BASENAME.fullmatch(root.name)
        and root.resolve(strict=True) == root
    )
    parent = os.stat(root, follow_symlinks=False)
    check(
        stat.S_ISDIR(parent.st_mode)
        and not getattr(parent, "st_file_attributes", 0) & 0x400
    )
    check(
        {item.name for item in root.iterdir()} == {"source.glb", "proposal.json"},
        "Expected a new work folder",
    )
    raw = checked_input(root, "proposal.json", request_hash, REQUEST_BYTES)
    proposal = json.loads(
        raw.decode("utf8"), object_pairs_hook=strict_pairs, parse_constant=bad
    )
    fields(proposal, "schema operation changes")
    check(
        proposal["schema"] == SCHEMA
        and proposal["operation"] in ("inspect", "revise", "controls", "view")
    )
    operation = proposal["operation"]
    changes = proposal["changes"]
    if operation == "controls":
        fields(changes, "node primitive clip path offset")
    elif operation == "view":
        fields(changes, "clip geometry")
    else:
        check(
            isinstance(changes, list)
            and (
                (operation == "inspect" and not changes)
                or (operation == "revise" and 1 <= len(changes) <= 128)
            )
        )
    original = Set(checked_input(root, "source.glb", source_hash, LIMIT))
    result = (
        original.edit(bytes.fromhex(source_hash), changes)
        if operation == "revise"
        else original
    )
    summary = describe(result)
    if operation == "controls":
        summary["controls"] = controls(original, changes)
    elif operation == "view":
        summary["view"] = view_packet(original, changes)
    data = result.bytes()
    reply = dict(
        ok=True, schema=SCHEMA, sha256=result.revision.hex(), size=len(data), **summary
    )
    text = json.dumps(reply, separators=(",", ":"), allow_nan=False)
    check(
        len(text) <= (VIEW_LIMIT if operation == "view" else REPLY_BYTES),
        "Layer index budget",
    )
    check(os.path.samestat(parent, os.stat(root, follow_symlinks=False)))
    if operation == "revise":
        with (root / "branch.glb").open("xb") as output:
            check(output.write(data) == len(data))
            output.flush()
            os.fsync(output.fileno())
    return text


def serve(args):
    try:
        check(len(args) == 2)
        return run(Path.cwd(), args[0], args[1])
    except TooDetailed as over:
        return json.dumps(
            dict(
                ok=False,
                code="set_too_detailed",
                kind=over.kind,
                count=over.count,
                limit=over.limit,
            )
        )
    except (
        Rejected,
        OSError,
        ValueError,
        TypeError,
        IndexError,
        KeyError,
        RecursionError,
        MemoryError,
        OverflowError,
        AttributeError,
    ):
        return '{"ok":false,"code":"set_unavailable"}'


if __name__ == "__main__":
    sys.stdout.write(serve(sys.argv[1:]))
