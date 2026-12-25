"""Numeric-only viewport snapshots for Studio's private set gate.

The parser validates the source before a view is constructed. Each stream is
repacked into little-endian float32 values. No source metadata, byte ranges,
texture payloads or arbitrary attributes are forwarded. A material edit does
not require rebuilding or retransmitting immutable geometry.
"""

from base64 import b64encode

if __name__ != "__main__":
    from studio_editable_set import (
        pick,
        integer,
        check,
        fields,
        SHAPE,
        Struct,
        LIGHT,
        isfinite,
        number,
        vec,
        pi,
        Rejected,
    )

VIEW_LIMIT = 24 * 1024 * 1024
RAW_LIMIT = 16 * 1024 * 1024
MAX_DRAW = 1400
MAX_NODES = 4096
MAX_STREAMS = 16384
MAX_VERTICES = 750000
MAX_TRIANGLES = 1000000


class TooDetailed(Rejected):
    """A valid set that this view cannot show. Carries numbers only."""

    def __init__(self, kind, count, limit):
        super().__init__("Viewport budget")
        self.kind, self.count, self.limit = kind, count, limit


def within(kind, count, limit):
    if count > limit:
        raise TooDetailed(kind, count, limit)


def view_packet(scene, request):
    fields(request, "clip geometry")
    clips = scene.m.get("animations", [])
    clip = integer(request["clip"], 0, max(0, len(clips) - 1))
    full = request["geometry"]
    check(type(full) is bool)
    doc = scene.m
    within("layers", len(scene.nodes), MAX_NODES)
    parts = [len(doc["meshes"][n["mesh"]]["primitives"]) for n in scene.nodes if "mesh" in n]
    within("surfaces", sum(parts), MAX_DRAW)
    data = bytearray()
    ranges = []
    sources = {}
    needed = 0

    def stream(i, attr):
        nonlocal needed
        # Repack each accessor once even if multiple instances reference it.
        if i is None:
            return -1
        a = pick(doc["accessors"], i)
        dims = SHAPE[a["type"]]
        normalized = a.get("normalized", False)
        check(type(normalized) is bool)
        scale = 1
        if attr in ("color", "weight"):
            check(dims in (3, 4) if attr == "color" else dims == 4)
            check(a["componentType"] in (5126, 5121, 5123))
            if a["componentType"] != 5126:
                check(normalized)
                scale = 255 if a["componentType"] == 5121 else 65535
        elif attr == "index":
            check(dims == 1 and not normalized)
        elif attr == "joint":
            check(dims == 4 and a["componentType"] in (5121, 5123) and not normalized)
        else:
            check(not normalized and a["componentType"] == 5126)
            check(
                dims
                in {
                    "position": (3,),
                    "normal": (3,),
                    "matrix": (16,),
                    "clock": (1,),
                    "anim": (1, 3, 4),
                }[attr]
            )
        key = i, scale
        if key in sources:
            return sources[key]
        count = a["count"]
        packer = Struct("<" + "f" * dims)
        start = len(data)
        size = count * packer.size
        check(len(ranges) < MAX_STREAMS, "Viewport stream budget")
        needed += size
        # Past the limit, keep counting so the person learns the full size.
        fits = needed <= RAW_LIMIT
        data.extend(b"\x00" * size if fits else b"")
        for j, row in enumerate(scene.rows(i) if fits else ()):
            if scale != 1:
                row = [x / scale for x in row]
            check(all(isfinite(x) and -1.0e8 <= x <= 1.0e8 for x in row))
            packer.pack_into(data, start + j * packer.size, *row)
        index = len(ranges)
        ranges.append([start // 4, count, dims])
        sources[key] = index
        return index

    roots = [s["nodes"] for s in doc["scenes"]]
    check(sum(map(len, roots)) <= 8192)
    poses, faces, surfaces, lenses, lamps, sections, binds, tracks = (
        [],
        [],
        [],
        [],
        [],
        [],
        [],
        [],
    )
    triangles = 0
    vertices = 0
    skinning = 0
    for i, node in enumerate(scene.nodes):
        if "matrix" in node:
            poses.append(node["matrix"])
        else:
            poses.append(
                [
                    *node.get("translation", [0] * 3),
                    *node.get("rotation", [0, 0, 0, 1]),
                    *node.get("scale", [1] * 3),
                ]
            )
        if "skin" in node and full:
            skin = doc["skins"][node["skin"]]
            skinning += len(skin["joints"])
            check(skinning <= 16384, "Joint budget")
            binds.append(
                [i, stream(skin.get("inverseBindMatrices"), "matrix"), *skin["joints"]]
            )
        if "mesh" in node:
            mesh = doc["meshes"][node["mesh"]]
            mcount = scene.morphs[node["mesh"]]
            if mcount:
                faces.append(
                    [i, *node.get("weights", mesh.get("weights", [0] * mcount))]
                )
            for j, part in enumerate(mesh["primitives"]):
                mat = doc["materials"][part["material"]] if "material" in part else {}
                pbr = mat.get("pbrMetallicRoughness", {})
                ext = mat.get("extensions", {})
                alpha = {"OPAQUE": 0, "MASK": 1, "BLEND": 2}[
                    mat.get("alphaMode", "OPAQUE")
                ]
                emissive = vec(mat.get("emissiveFactor", [0.0, 0.0, 0.0]), 3, 0, 1)
                brightness = number(
                    ext.get("KHR_materials_emissive_strength", {}).get(
                        "emissiveStrength", 1
                    ),
                    0,
                    10000,
                )
                two_sided = mat.get("doubleSided", False)
                check(type(two_sided) is bool)
                surfaces.append(
                    [
                        i,
                        j,
                        *pbr.get("baseColorFactor", [1] * 4),
                        pbr.get("roughnessFactor", 1),
                        pbr.get("metallicFactor", 1),
                        int("baseColorTexture" in pbr),
                        *emissive,
                        brightness,
                        alpha,
                        number(mat.get("alphaCutoff", 0.5), 0, 1),
                        int(two_sided),
                        int("KHR_materials_unlit" in ext),
                    ]
                )
                if not full:
                    continue
                a = part["attributes"]
                n = doc["accessors"][a["POSITION"]]["count"]
                vertices += n
                triangles += (
                    doc["accessors"][part["indices"]]["count"]
                    if "indices" in part
                    else n
                ) // 3
                section = [
                    i,
                    j,
                    stream(a["POSITION"], "position"),
                    stream(a.get("NORMAL"), "normal"),
                    stream(part.get("indices"), "index"),
                    stream(a.get("COLOR_0"), "color"),
                ]
                section.extend(
                    [stream(a["JOINTS_0"], "joint"), stream(a["WEIGHTS_0"], "weight")]
                    if "skin" in node
                    else [-1, -1]
                )
                for target in part.get("targets", []):
                    section.extend(
                        [
                            stream(target.get("POSITION"), "position"),
                            stream(target.get("NORMAL"), "normal"),
                        ]
                    )
                sections.append(section)
        if "camera" in node:
            camera = doc["cameras"][node["camera"]]
            if camera["type"] == "perspective":
                c = camera["perspective"]
                near = c["znear"]
                far = number(c.get("zfar", max(near * 2, 1000)), near, 1e8)
                check(far > near)
                lenses.append(
                    [
                        i,
                        1,
                        c["yfov"] * 180 / pi,
                        number(c.get("aspectRatio", 0), 0, 1000),
                        near,
                        far,
                    ]
                )
            else:
                c = camera["orthographic"]
                near = number(c["znear"], 0)
                far = number(c["zfar"], near)
                check(far > near)
                lenses.append([i, 2, c["xmag"], c["ymag"], near, far])
        if LIGHT in node.get("extensions", {}):
            lamp = scene.lights[node["extensions"][LIGHT]["light"]]
            kind = {"point": 1, "spot": 2, "directional": 3}[lamp["type"]]
            spot = lamp.get("spot", {})
            outer = number(spot.get("outerConeAngle", pi / 4), 1e-8, pi / 2)
            inner = number(spot.get("innerConeAngle", 0), 0, outer)
            lamps.append(
                [
                    i,
                    kind,
                    *lamp.get("color", [1] * 3),
                    lamp.get("intensity", 1),
                    number(lamp.get("range", 0), 0),
                    outer,
                    inner,
                ]
            )
    if clips:
        action = clips[clip]
        for channel in action["channels"]:
            samp = action["samplers"][channel["sampler"]]
            path = channel["target"]["path"]
            node = channel["target"]["node"]
            mode = {"LINEAR": 1, "STEP": 2, "CUBICSPLINE": 3}[
                samp.get("interpolation", "LINEAR")
            ]
            tracks.append(
                [
                    node,
                    {"translation": 1, "rotation": 2, "scale": 4, "weights": 8}[path],
                    mode,
                    stream(samp["input"], "clock"),
                    stream(samp["output"], "anim"),
                ]
            )
    within("vertices", vertices, MAX_VERTICES)
    within("triangles", triangles, MAX_TRIANGLES)
    within("bytes", needed, RAW_LIMIT)
    return dict(
        version=1,
        clip=clip,
        geometry=full,
        scene=doc.get("scene", 0),
        roots=roots,
        poses=poses,
        faces=faces,
        surfaces=surfaces,
        lenses=lenses,
        lamps=lamps,
        sections=sections,
        binds=binds,
        tracks=tracks,
        ranges=ranges,
        data=b64encode(data).decode("ascii"),
    )
