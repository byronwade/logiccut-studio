"""Data-only experiment for immutable, editable GLB sets, outside Studio.

All entry points take bytes, numbers and enumerated JSON fields. The local test
runner supplies generated files. This model deliberately opens no filesystem
path and never loads a plugin, engine project, shader, script or network URL.
It is a reference for a native importer, not a production file decoder.
"""

from bisect import bisect_left
from copy import deepcopy
from hashlib import sha256
from math import isfinite, sqrt, pi
from struct import Struct, pack, unpack_from
import json


class Rejected(ValueError):
    pass


def check(condition, reason="Invalid scene data"):
    if not condition:
        raise Rejected(reason)


def integer(n, lo=0, hi=2**31 - 1):
    check(type(n) is int and lo <= n <= hi, "Index or count out of range")
    return n


def number(n, lo=-1e8, hi=1e8):
    check(
        type(n) in (int, float) and lo <= n <= hi and isfinite(n),
        "Value outside supported range",
    )
    return n


def vec(value, dims, lo=-1e5, hi=1e5):
    check(isinstance(value, list) and len(value) == dims, "Wrong number of components")
    return [number(n, lo, hi) for n in value]


def pick(rows, i):
    return rows[integer(i, 0, len(rows) - 1)]


def strict_pairs(pairs):
    data = {}
    for key, value in pairs:
        check(key not in data, "Duplicate JSON key")
        data[key] = value
    return data


def fields(o, names):
    check(
        isinstance(o, dict) and set(o) == set(names.split()), "Wrong operation fields"
    )


def bad(_):
    raise Rejected("Non-finite number")


LIMIT = 128 * 1024 * 1024
MAX_JSON = 8 * 1024 * 1024
SUPPORTED = {
    "KHR_lights_punctual",
    "KHR_materials_clearcoat",
    "KHR_materials_emissive_strength",
    "KHR_materials_unlit",
    "KHR_texture_transform",
}
SHAPE = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4, "MAT4": 16}
CODE = {5120: "b", 5121: "B", 5122: "h", 5123: "H", 5125: "I", 5126: "f"}
CHANNEL = {
    "translation": "VEC3",
    "rotation": "VEC4",
    "scale": "VEC3",
    "weights": "SCALAR",
}
LIGHT = "KHR_lights_punctual"


def metadata(x, depth=0):
    check(depth <= 40, "Scene metadata is nested too deeply")
    if isinstance(x, dict):
        if "extensions" in x:
            check(
                isinstance(x["extensions"], dict) and set(x["extensions"]) <= SUPPORTED,
                "Unsupported extension",
            )
        if "extras" in x:
            extras = x["extras"]
            check(
                isinstance(extras, dict)
                and set(extras) == {"targetNames"}
                and isinstance(extras["targetNames"], list)
                and all(isinstance(t, str) for t in extras["targetNames"]),
                "Custom scene metadata is unsupported",
            )
        for key, item in x.items():
            check(
                key.lower()
                not in {
                    "uri",
                    "url",
                    "script",
                    "scripts",
                    "sourcepath",
                    "filepath",
                    "code",
                    "shader",
                },
                "External content or scripts are unsupported",
            )
            metadata(item, depth + 1)
    elif isinstance(x, list):
        for item in x:
            metadata(item, depth + 1)
    elif isinstance(x, str):
        check(len(x) <= 512 and not any(ord(c) < 32 for c in x), "Invalid label")
    elif type(x) in (int, float):
        number(x, -1e36, 1e36)


def padded(data, pad=b"\0"):
    return data + pad * (-len(data) % 4)


def assemble(meta, binary):
    document = padded(
        json.dumps(meta, separators=(",", ":"), allow_nan=False).encode("utf8"), b" "
    )
    payload = padded(bytes(binary))
    length = 28 + len(document) + len(payload)
    check(
        length <= LIMIT and len(document) <= MAX_JSON,
        "Set exceeds the local model budget",
    )
    return (
        pack("<4sIII4s", b"glTF", 2, length, len(document), b"JSON")
        + document
        + pack("<I4s", len(payload), b"BIN\0")
        + payload
    )


class Set:
    def __init__(self, raw):
        check(
            isinstance(raw, bytes) and 28 <= len(raw) <= LIMIT,
            "Choose a self-contained GLB up to 128 MiB",
        )
        magic, version, total, n, tag = unpack_from("<4sIII4s", raw)
        check(
            (magic, version, total, tag) == (b"glTF", 2, len(raw), b"JSON")
            and 0 < n <= MAX_JSON
            and n % 4 == 0
            and 28 + n <= total,
            "Expected GLB 2.0",
        )
        span, tag = unpack_from("<I4s", raw, 20 + n)
        check(
            tag == b"BIN\0" and span % 4 == 0 and span == total - 28 - n,
            "Exactly one embedded binary buffer is required",
        )
        self.original = raw
        self.revision = sha256(raw).digest()
        try:
            self.m = json.loads(
                raw[20 : 20 + n].decode("utf8"),
                object_pairs_hook=strict_pairs,
                parse_constant=bad,
            )
            metadata(self.m)
            m = self.m
            check(m["asset"]["version"] == "2.0" and len(m["buffers"]) == 1)
            check(
                set(m.get("extensionsRequired", []))
                <= set(m.get("extensionsUsed", []))
                <= SUPPORTED,
                "Unsupported required extension",
            )
            used = integer(m["buffers"][0]["byteLength"], 1, LIMIT)
            check(
                0 <= span - used <= 3 and not any(raw[28 + n + used :]),
                "Bad binary alignment",
            )
            self.binary = raw[28 + n : 28 + n + used]
            self.check_document()
        except (
            KeyError,
            TypeError,
            IndexError,
            UnicodeError,
            RecursionError,
            OverflowError,
            ValueError,
        ) as exc:
            if isinstance(exc, Rejected):
                raise
            raise Rejected("Malformed GLB metadata") from None

    def view(self, i):
        view = pick(self.m["bufferViews"], i)
        a = integer(view.get("byteOffset", 0))
        b = a + integer(view["byteLength"], 1, LIMIT)
        check(integer(view["buffer"]) == 0 and b <= len(self.binary), "Bad view bounds")
        if "byteStride" in view:
            check(integer(view["byteStride"], 4, 252) % 4 == 0)
        return memoryview(self.binary)[a:b], view

    def layout(self, a):
        width = SHAPE[a["type"]]
        fmt = CODE[a["componentType"]]
        n = integer(a["count"], 1, 9_000_000)
        row = Struct("<" + width * fmt)
        offset = integer(a.get("byteOffset", 0))
        if "bufferView" not in a:
            check(offset == 0 and "sparse" in a, "Unbacked accessor")
            return None, row, 0, row.size, n
        data, view = self.view(a["bufferView"])
        stride = view.get("byteStride", row.size)
        check(
            offset % (row.size // width) == 0
            and row.size <= stride
            and offset + (n - 1) * stride + row.size <= len(data),
            "Bad accessor bounds",
        )
        return data, row, offset, stride, n

    def rows(self, index):
        a = pick(self.m["accessors"], index)
        data, row, offset, stride, n = self.layout(a)
        if "sparse" not in a:
            return (row.unpack_from(data, offset + i * stride) for i in range(n))
        s = a["sparse"]
        count = integer(s["count"], 1, n)
        ids, vals = s["indices"], s["values"]
        check(ids["componentType"] in (5121, 5123, 5125), "Invalid sparse index")
        cell = Struct("<" + CODE[ids["componentType"]])

        def slices(info, width, item_size):
            block, view = self.view(info["bufferView"])
            start = integer(info.get("byteOffset", 0))
            check(
                start % item_size == 0
                and "byteStride" not in view
                and start + count * width <= len(block),
                "Invalid sparse layout",
            )
            return block[start : start + count * width]

        positions = slices(ids, cell.size, cell.size)
        overrides = slices(vals, row.size, row.size // SHAPE[a["type"]])
        zeros = (0,) * SHAPE[a["type"]]

        def merge():
            cursor = 0
            for i in range(count):
                target = cell.unpack_from(positions, i * cell.size)[0]
                check(cursor <= target < n, "Unsorted sparse indices")
                for k in range(cursor, target):
                    yield (
                        row.unpack_from(data, offset + k * stride)
                        if data is not None
                        else zeros
                    )
                yield row.unpack_from(overrides, i * row.size)
                cursor = target + 1
            for k in range(cursor, n):
                yield (
                    row.unpack_from(data, offset + k * stride)
                    if data is not None
                    else zeros
                )

        return merge()

    def check_document(self):
        m = self.m
        for group, minimum, limit in (
            ("nodes", 1, 8192),
            ("scenes", 1, 64),
            ("meshes", 1, 4096),
            ("materials", 0, 2048),
            ("animations", 0, 64),
            ("skins", 0, 128),
            ("cameras", 0, 256),
            ("images", 0, 128),
            ("textures", 0, 256),
            ("samplers", 0, 256),
            ("accessors", 1, 65536),
            ("bufferViews", 1, 65536),
        ):
            rows = m.get(group, [])
            check(
                isinstance(rows, list)
                and minimum <= len(rows) <= limit
                and all(isinstance(e, dict) for e in rows),
                "Invalid collection",
            )
        for i in range(len(m["bufferViews"])):
            self.view(i)
        budget = 36_000_000
        for i, accessor in enumerate(m["accessors"]):
            self.layout(accessor)
            budget -= SHAPE[accessor["type"]] * accessor["count"]
            check(budget >= 0, "Expanded accessor limit")
            if accessor["componentType"] == 5126 or "sparse" in accessor:
                check(
                    all(
                        isfinite(x) and abs(x) < 1e20
                        for row in self.rows(i)
                        for x in row
                    ),
                    "Bad floating point data",
                )
        for image in m.get("images", []):
            view, _ = self.view(image["bufferView"])
            fmt = image["mimeType"]
            check(len(view) <= 16 * 1024 * 1024)
            if fmt == "image/png":
                check(
                    len(view) >= 33
                    and bytes(view[:8]) == b"\x89PNG\r\n\x1a\n"
                    and bytes(view[12:16]) == b"IHDR",
                    "Invalid image header",
                )
                w, h = unpack_from(">II", view, 16)
                check(
                    0 < w <= 8192 and 0 < h <= 8192 and w * h <= 16_777_216,
                    "Texture dimensions",
                )
            else:
                check(
                    fmt == "image/jpeg"
                    and bytes(view[:3]) == b"\xff\xd8\xff"
                    and bytes(view[-2:]) == b"\xff\xd9",
                    "Use an embedded PNG or JPEG",
                )
        for texture in m.get("textures", []):
            pick(m["images"], texture["source"])
            if "sampler" in texture:
                pick(m["samplers"], texture["sampler"])
        for mat in m.get("materials", []):
            pbr = mat.get("pbrMetallicRoughness", {})
            vec(pbr.get("baseColorFactor", [1, 1, 1, 1]), 4, 0, 1)
            for slot in ("metallicFactor", "roughnessFactor"):
                number(pbr.get(slot, 1), 0, 1)
            for fields_ in (
                mat,
                pbr,
                mat.get("extensions", {}).get("KHR_materials_clearcoat", {}),
            ):
                for key, tex in fields_.items():
                    if key.endswith("Texture"):
                        pick(m["textures"], tex["index"])
        access = m["accessors"]
        vertex_limit = 1_500_000
        index_limit = 9_000_000
        self.morphs = []
        for mesh in m["meshes"]:
            target_count = None
            check(mesh["primitives"])
            for prim in mesh["primitives"]:
                check(
                    prim.get("mode", 4) == 4, "Only triangle mesh scenes are supported"
                )
                attrs = prim["attributes"]
                position = pick(access, attrs["POSITION"])
                count = position["count"]
                check(position["type"] == "VEC3" and position["componentType"] == 5126)
                vertex_limit -= count
                check(vertex_limit >= 0)
                for index in attrs.values():
                    check(
                        pick(access, index)["count"] == count,
                        "Mismatched vertex counts",
                    )
                num = count
                if "indices" in prim:
                    ref = prim["indices"]
                    a = pick(access, ref)
                    check(
                        a["type"] == "SCALAR"
                        and a["componentType"] in (5121, 5123, 5125)
                    )
                    num = a["count"]
                index_limit -= num
                check(num % 3 == 0 and index_limit >= 0)
                if "indices" in prim:
                    check(
                        all(row[0] < count for row in self.rows(ref)),
                        "Triangle references a missing vertex",
                    )
                if "material" in prim:
                    pick(m["materials"], prim["material"])
                targets = prim.get("targets", [])
                check(
                    len(targets) <= 64
                    and (target_count is None or len(targets) == target_count)
                )
                target_count = len(targets)
                for target in targets:
                    for key, index in target.items():
                        a = pick(access, index)
                        check(
                            key in ("POSITION", "NORMAL", "TANGENT")
                            and a["count"] == count
                            and a["type"] == "VEC3"
                        )
            if "weights" in mesh:
                vec(mesh["weights"], target_count, -4, 4)
            self.morphs.append(target_count)
        self.nodes = m["nodes"]
        self.parent = {}
        self.joints = set()
        self.lights = m.get("extensions", {}).get(LIGHT, {}).get("lights", [])
        check(len(self.lights) <= 256)
        for c in m.get("cameras", []):
            if c["type"] == "perspective":
                number(c["perspective"]["yfov"], 1e-6, pi - 1e-6)
                number(c["perspective"]["znear"], 1e-6)
            else:
                check(c["type"] == "orthographic")
                number(c["orthographic"]["xmag"], 1e-6)
                number(c["orthographic"]["ymag"], 1e-6)
        for light in self.lights:
            check(light["type"] in ("spot", "point", "directional"))
            vec(light.get("color", [1, 1, 1]), 3, 0, 1)
            number(light.get("intensity", 1), 0)
        for skin in m.get("skins", []):
            joints = skin["joints"]
            check(0 < len(joints) <= 512 and len(set(joints)) == len(joints))
            for j in joints:
                pick(self.nodes, j)
                self.joints.add(j)
            if "skeleton" in skin:
                pick(self.nodes, skin["skeleton"])
            if "inverseBindMatrices" in skin:
                a = pick(access, skin["inverseBindMatrices"])
                check(
                    a["type"] == "MAT4"
                    and a["componentType"] == 5126
                    and a["count"] >= len(joints)
                )
        checked_skins = set()
        skin_budget = 1_500_000
        for i, node in enumerate(self.nodes):
            for j in node.get("children", []):
                pick(self.nodes, j)
                check(j not in self.parent, "A layer has two parents")
                self.parent[j] = i
            for name, group in (
                ("mesh", "meshes"),
                ("skin", "skins"),
                ("camera", "cameras"),
            ):
                if name in node:
                    pick(m[group], node[name])
            if "skin" in node:
                pair = (node["mesh"], node["skin"])
                if pair not in checked_skins:
                    checked_skins.add(pair)
                    palette = len(m["skins"][node["skin"]]["joints"])
                    for part in m["meshes"][node["mesh"]]["primitives"]:
                        attrs = part["attributes"]
                        keys = {
                            k for k in attrs if k.startswith(("JOINTS_", "WEIGHTS_"))
                        }
                        check(
                            keys == {"JOINTS_0", "WEIGHTS_0"},
                            "This profile supports up to four influences per vertex",
                        )
                        ids = pick(access, attrs["JOINTS_0"])
                        weights = pick(access, attrs["WEIGHTS_0"])
                        check(
                            ids["type"] == "VEC4"
                            and ids["componentType"] in (5121, 5123)
                            and not ids.get("normalized")
                        )
                        check(weights["type"] == "VEC4")
                        unit = {5126: 1, 5121: 255, 5123: 65535}[
                            weights["componentType"]
                        ]
                        check((unit == 1) != bool(weights.get("normalized", False)))
                        skin_budget -= ids["count"]
                        check(skin_budget >= 0, "Expanded skin budget")
                        for joints, amount in zip(
                            self.rows(attrs["JOINTS_0"]), self.rows(attrs["WEIGHTS_0"])
                        ):
                            check(
                                max(joints) < palette,
                                "Weight references a missing joint",
                            )
                            check(
                                min(amount) >= 0
                                and abs(sum(amount) / unit - 1) < 0.005,
                                "Invalid skin weight sum",
                            )
            if "weights" in node:
                vec(node["weights"], self.morphs[node["mesh"]], -4, 4)
            if LIGHT in node.get("extensions", {}):
                pick(self.lights, node["extensions"][LIGHT]["light"])
            if "matrix" in node:
                check(not {"translation", "rotation", "scale"}.intersection(node))
                vec(node["matrix"], 16)
            else:
                vec(node.get("translation", [0] * 3), 3)
                vec(node.get("scale", [1] * 3), 3)
                q = vec(node.get("rotation", [0, 0, 0, 1]), 4, -1.001, 1.001)
                check(abs(sum(x * x for x in q) - 1) < 0.003)
        roots = set()
        for scene in m["scenes"]:
            nodes = scene["nodes"]
            check(nodes and len(set(nodes)) == len(nodes))
            for ref in nodes:
                pick(self.nodes, ref)
                check(ref not in self.parent, "A scene root is also a child")
                roots.add(ref)
        pick(m["scenes"], m.get("scene", 0))
        for index in range(len(self.nodes)):
            seen = set()
            while index in self.parent:
                check(
                    index not in seen and len(seen) < 96, "Circular or deep hierarchy"
                )
                seen.add(index)
                index = self.parent[index]
            check(index in roots, "Unreachable object")
        self.tracks = {}
        remaining = 1_000_000
        for clip, anim in enumerate(m.get("animations", [])):
            check(0 < len(anim["channels"]) <= 4096)
            for index, c in enumerate(anim["channels"]):
                sampler = pick(anim["samplers"], c["sampler"])
                node, path = c["target"]["node"], c["target"]["path"]
                obj = pick(self.nodes, node)
                check(
                    path in CHANNEL
                    and "matrix" not in obj
                    and (clip, node, path) not in self.tracks,
                    "Ambiguous animation channel",
                )
                self.tracks[clip, node, path] = index
                times = pick(access, sampler["input"])
                values = pick(access, sampler["output"])
                mode = sampler.get("interpolation", "LINEAR")
                check(mode in ("STEP", "LINEAR", "CUBICSPLINE"))
                stride = self.morphs[obj["mesh"]] if path == "weights" else 1
                check(
                    stride > 0
                    and times["type"] == "SCALAR"
                    and times["componentType"] == 5126
                )
                check(
                    values["type"] == CHANNEL[path] and values["componentType"] == 5126
                )
                check(
                    values["count"]
                    == times["count"] * stride * (3 if mode == "CUBICSPLINE" else 1),
                    "Incomplete animation",
                )
                remaining -= values["count"]
                check(remaining >= 0, "Animation key budget")
                if path == "rotation":
                    for key, row in enumerate(self.rows(sampler["output"])):
                        if mode != "CUBICSPLINE" or key % 3 == 1:
                            check(
                                abs(sum(x * x for x in row) - 1) < 0.003,
                                "Unnormalized rotation key",
                            )
                t = -1
                for row in self.rows(sampler["input"]):
                    check(
                        0 <= row[0] <= 86400 and row[0] > t,
                        "Non-increasing animation time",
                    )
                    t = row[0]

    def describe(self):
        return {
            "nodes": len(self.nodes),
            "layers": len(self.nodes) - len(self.joints),
            "roots": sum(i not in self.parent for i in range(len(self.nodes))),
            "joints": len(self.joints),
            "meshes": len(self.m["meshes"]),
            "morphs": sum(self.morphs),
            "clips": len(self.m.get("animations", [])),
            "tracks": len(self.tracks),
            "cameras": len(self.m.get("cameras", [])),
            "lights": len(self.lights),
            "textures": len(self.m.get("images", [])),
        }

    def track(self, clip, node, path):
        index = self.tracks.get((clip, node, path))
        if index is None:
            return None
        a = self.m["animations"][clip]
        sampler = a["samplers"][a["channels"][index]["sampler"]]
        mode = sampler.get("interpolation", "LINEAR")
        check(
            mode != "CUBICSPLINE",
            "Preserve the original tangents or bake an editable copy first",
        )
        times = [row[0] for row in self.rows(sampler["input"])]
        check(len(times) <= 120_000, "Shorten this clip before editing individual keys")
        out = list(self.rows(sampler["output"]))
        if path == "weights":
            n = self.morphs[self.nodes[node]["mesh"]]
            out = [[v[0] for v in out[k : k + n]] for k in range(0, len(out), n)]
        else:
            out = [list(row) for row in out]
        return mode, times, out

    def edit(self, expected_revision, operations):
        check(expected_revision == self.revision, "The set changed after the proposal")
        check(
            isinstance(operations, list) and 1 <= len(operations) <= 128,
            "Use up to 128 edits",
        )
        m = deepcopy(self.m)
        updated = {}
        changed = {}
        used = 0

        def unique(node_id, slot, group):
            index = m["nodes"][node_id][slot]
            if sum(o.get(slot) == index for o in m["nodes"]) > 1:
                m[group].append(deepcopy(m[group][index]))
                m["nodes"][node_id][slot] = index = len(m[group]) - 1
            return m[group][index]

        try:
            for op in operations:
                kind = op["kind"]
                node_id = integer(op["node"])
                node = pick(m["nodes"], node_id)
                if kind == "transform":
                    fields(op, "kind node path value")
                    path = op["path"]
                    check(
                        path in ("translation", "rotation", "scale")
                        and node_id not in self.joints
                        and "matrix" not in node,
                        "Edit a local TRS object or use a bone key",
                    )
                    check(
                        not any(
                            ident == node_id and prop == path
                            for _, ident, prop in self.tracks
                        )
                        and not any(
                            ident == node_id and prop == path
                            for _, ident, prop in updated
                        ),
                        "This property has a motion track",
                    )
                    node[path] = from_studio(path, op["value"], 0)
                    changed[node_id, path] = True
                elif kind == "material":
                    fields(op, "kind node primitive rgba roughness metallic")
                    mesh = unique(node_id, "mesh", "meshes")
                    part = pick(mesh["primitives"], op["primitive"])
                    group = m.setdefault("materials", [])
                    if "material" not in part:
                        part["material"] = len(group)
                        group.append({})
                    index = part["material"]
                    if (
                        sum(
                            p.get("material") == index
                            for obj in m["meshes"]
                            for p in obj["primitives"]
                        )
                        > 1
                    ):
                        group.append(deepcopy(group[index]))
                        part["material"] = index = len(group) - 1
                    pbr = group[index].setdefault("pbrMetallicRoughness", {})
                    pbr.update(
                        baseColorFactor=vec(op["rgba"], 4, 0, 1),
                        roughnessFactor=number(op["roughness"], 0, 1),
                        metallicFactor=number(op["metallic"], 0, 1),
                    )
                elif kind == "lens":
                    fields(op, "kind node vertical_fov")
                    camera = unique(node_id, "camera", "cameras")
                    check(
                        camera["type"] == "perspective", "Choose a perspective camera"
                    )
                    camera["perspective"]["yfov"] = (
                        number(op["vertical_fov"], 1, 179) * pi / 180
                    )
                elif kind == "light":
                    fields(op, "kind node rgb intensity")
                    light = node["extensions"][LIGHT]
                    index = light["light"]
                    lamps = m["extensions"][LIGHT]["lights"]
                    if (
                        sum(
                            o.get("extensions", {}).get(LIGHT, {}).get("light") == index
                            for o in m["nodes"]
                        )
                        > 1
                    ):
                        lamps.append(deepcopy(lamps[index]))
                        light["light"] = index = len(lamps) - 1
                    lamps[index].update(
                        color=vec(op["rgb"], 3, 0, 1),
                        intensity=number(op["intensity"], 0, 1e7),
                    )
                elif kind == "key":
                    fields(op, "kind node clip path seconds value")
                    path = op["path"]
                    check(
                        path in CHANNEL
                        and "matrix" not in node
                        and (node_id, path) not in changed,
                        "Use a local key on a TRS node",
                    )
                    clip = integer(op["clip"])
                    animations = m.setdefault("animations", [])
                    if clip == len(animations):
                        animations.append(
                            {"name": f"Take {clip + 1}", "samplers": [], "channels": []}
                        )
                    pick(animations, clip)
                    n = (
                        self.morphs[self.nodes[node_id]["mesh"]]
                        if path == "weights"
                        else 0
                    )
                    entry = from_studio(path, op["value"], n)
                    key = clip, node_id, path
                    if key not in updated:
                        if key in self.tracks:
                            actual = self.m["animations"][clip]
                            sampler = actual["samplers"][
                                actual["channels"][self.tracks[key]]["sampler"]
                            ]
                            used += self.m["accessors"][sampler["output"]]["count"]
                        check(
                            used < 500_000,
                            "Split this operation into smaller revisions",
                        )
                        updated[key] = self.track(*key) or ("LINEAR", [], [])
                    _, times, rows = updated[key]
                    seconds = number(op["seconds"], 0, 86400)
                    t = unpack_from("<f", pack("<f", seconds))[0]
                    at = bisect_left(times, t)
                    if at < len(times) and times[at] == t:
                        rows[at] = entry
                    else:
                        times.insert(at, t)
                        rows.insert(at, entry)
                else:
                    raise Rejected("Unknown edit type")
            updated_binary = bytearray(self.binary)

            def put(rows, shape, clock=False):
                first = len(updated_binary)
                align = (-first) % 4
                row = Struct("<" + SHAPE[shape] * "f")
                check(
                    first + align + row.size * len(rows) <= LIMIT,
                    "Motion edit exceeds the set budget",
                )
                updated_binary.extend(b"\0" * align)
                start = len(updated_binary)
                for values in rows:
                    updated_binary.extend(row.pack(*values))
                m["bufferViews"].append(
                    {
                        "buffer": 0,
                        "byteOffset": start,
                        "byteLength": len(updated_binary) - start,
                    }
                )
                acc = {
                    "bufferView": len(m["bufferViews"]) - 1,
                    "componentType": 5126,
                    "count": len(rows),
                    "type": shape,
                }
                if clock:
                    acc.update(min=[rows[0][0]], max=[rows[-1][0]])
                m["accessors"].append(acc)
                return len(m["accessors"]) - 1

            for key, (mode, times, rows) in updated.items():
                clip, node, path = key
                anim = m["animations"][clip]
                tin = put([(t,) for t in times], "SCALAR", True)
                if path == "weights":
                    rows = [(x,) for group in rows for x in group]
                tout = put(rows, CHANNEL[path])
                ref = len(anim["samplers"])
                anim["samplers"].append(
                    {"input": tin, "output": tout, "interpolation": mode}
                )
                if key in self.tracks:
                    anim["channels"][self.tracks[key]]["sampler"] = ref
                else:
                    anim["channels"].append(
                        {"sampler": ref, "target": {"node": node, "path": path}}
                    )
            return Set(compact(m, updated_binary))
        except (IndexError, KeyError, TypeError, OverflowError) as exc:
            raise Rejected("This set cannot apply that operation") from None

    def bytes(self):
        return self.original


def from_studio(path, value, morphs):
    # Studio is Z up (X right, +Y to the stage). glTF is Y up.
    if path == "weights":
        check(morphs > 0, "No facial targets on this mesh")
        return vec(value, morphs, -4, 4)
    if path == "rotation":
        x, y, z, w = vec(value, 4, -1, 1)
        n = sqrt(x * x + y * y + z * z + w * w)
        check(abs(n - 1) < 0.001, "Supply a normalized XYZW quaternion")
        return [x / n, z / n, -y / n, w / n]
    if path == "scale":
        x, y, z = vec(value, 3, 1e-4, 1000)
        return [x, z, y]
    check(path == "translation")
    x, y, z = vec(value, 3, -1e4, 1e4)
    return [x, z, -y]


def compact(m, binary):
    # Remove superseded tracks and detached arrays. Shared materials, mesh
    # instances, samplers and interleaved binary views remain independent.
    def remap(rows, refs):
        selected = sorted(set(obj[field] for obj, field in refs))
        mapping = {k: j for j, k in enumerate(selected)}
        for holder, attr in refs:
            holder[attr] = mapping[holder[attr]]
        return [rows[i] for i in selected]

    refs = []
    for mesh in m["meshes"]:
        for primitive in mesh["primitives"]:
            if "indices" in primitive:
                refs.append((primitive, "indices"))
            for obj in [primitive["attributes"], *primitive.get("targets", [])]:
                refs.extend((obj, k) for k in obj)
    refs.extend(
        (skin, "inverseBindMatrices")
        for skin in m.get("skins", [])
        if "inverseBindMatrices" in skin
    )
    for anim in m.get("animations", []):
        anim["samplers"] = remap(
            anim["samplers"], [(c, "sampler") for c in anim["channels"]]
        )
        for slot in anim["samplers"]:
            refs.extend(((slot, "input"), (slot, "output")))
    m["accessors"] = remap(m["accessors"], refs)
    refs = [
        (obj, "bufferView")
        for obj in [*m["accessors"], *m.get("images", [])]
        if "bufferView" in obj
    ]
    for a in m["accessors"]:
        if "sparse" in a:
            refs.extend(
                (a["sparse"][name], "bufferView") for name in ("indices", "values")
            )
    m["bufferViews"] = remap(m["bufferViews"], refs)
    output = bytearray()
    for item in m["bufferViews"]:
        start = item.get("byteOffset", 0)
        size = item["byteLength"]
        check(len(output) + (-len(output)) % 4 + size <= LIMIT, "Expanded model budget")
        output.extend(b"\0" * ((-len(output)) % 4))
        item["byteOffset"] = len(output)
        output.extend(memoryview(binary)[start : start + size])
    m["buffers"][0]["byteLength"] = len(output)
    return assemble(m, output)
