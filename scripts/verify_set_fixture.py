"""An original animated GLB for the 3D set checks. No media, network or app.

Two performers stand on a floor far larger than they are, in front of a tall
backdrop. Each has seven joints, a skinned body and a face with one morph. One
tracked prop, one camera, one lamp and two takes complete the scene.
"""

import json
from math import cos, pi, sin
from struct import pack

LIGHT = "KHR_lights_punctual"
JOINTS = ["hips", "chest", "head", "arm.L", "arm.R", "leg.L", "leg.R"]
PARENT = {"chest": "hips", "head": "chest", "arm.L": "chest", "arm.R": "chest"}
PLACE = {
    "hips": (0, 0.95, 0),
    "chest": (0, 1.2, 0),
    "head": (0, 1.52, 0),
    "arm.L": (0.24, 1.42, 0),
    "arm.R": (-0.24, 1.42, 0),
    "leg.L": (0.1, 0.9, 0),
    "leg.R": (-0.1, 0.9, 0),
}
# Center and size of the box that follows each joint.
FORM = {
    "hips": ((0, 0.97, 0), (0.34, 0.2, 0.2)),
    "chest": ((0, 1.27, 0), (0.4, 0.42, 0.22)),
    "head": ((0, 1.66, 0), (0.24, 0.28, 0.24)),
    "arm.L": ((0.27, 1.13, 0), (0.11, 0.62, 0.12)),
    "arm.R": ((-0.27, 1.13, 0), (0.11, 0.62, 0.12)),
    "leg.L": ((0.1, 0.45, 0), (0.14, 0.88, 0.16)),
    "leg.R": ((-0.1, 0.45, 0), (0.14, 0.88, 0.16)),
}


class Builder:
    def __init__(self):
        self.data = bytearray()
        self.doc = {
            "asset": {"version": "2.0", "generator": "LogicCut set check"},
            "scene": 0,
            "extensionsUsed": [LIGHT],
            "extensions": {
                LIGHT: {
                    "lights": [{"type": "point", "color": [1, 0.93, 0.84], "intensity": 34}]
                }
            },
            "bufferViews": [],
            "accessors": [],
            "nodes": [],
            "meshes": [],
            "materials": [],
            "skins": [],
            "cameras": [
                {"type": "perspective", "perspective": {"yfov": 40 * pi / 180, "znear": 0.05}}
            ],
        }

    def add(self, kind, value):
        self.doc[kind].append(value)
        return len(self.doc[kind]) - 1

    def rows(self, rows, shape, code="f", component=5126):
        flat = [v for r in rows for v in (r if isinstance(r, (tuple, list)) else (r,))]
        while len(self.data) % 4:
            self.data.append(0)
        view = self.add(
            "bufferViews",
            {"buffer": 0, "byteOffset": len(self.data), "byteLength": len(pack("<%d%s" % (len(flat), code), *flat))},
        )
        self.data += pack("<%d%s" % (len(flat), code), *flat)
        entry = {"bufferView": view, "componentType": component, "count": len(rows), "type": shape}
        if component == 5126 and shape in ("VEC3", "SCALAR"):
            columns = list(zip(*[r if isinstance(r, (tuple, list)) else (r,) for r in rows]))
            entry["min"] = [min(c) for c in columns]
            entry["max"] = [max(c) for c in columns]
        return self.add("accessors", entry)

    def paint(self, r, g, b, rough=0.7):
        return self.add(
            "materials",
            {"pbrMetallicRoughness": {"baseColorFactor": [r, g, b, 1], "roughnessFactor": rough, "metallicFactor": 0}},
        )

    def bytes(self):
        while len(self.data) % 4:
            self.data.append(0)
        self.doc["buffers"] = [{"byteLength": len(self.data)}]
        text = json.dumps(self.doc, separators=(",", ":")).encode()
        text += b" " * (-len(text) % 4)
        head = pack("<4sIII4s", b"glTF", 2, 28 + len(text) + len(self.data), len(text), b"JSON")
        return head + text + pack("<I4s", len(self.data), b"BIN\0") + bytes(self.data)


def box(center, size):
    """Flat-shaded box with 24 vertices and 12 outward triangles."""
    points, normals, faces = [], [], []
    for axis in range(3):
        for side in (-1, 1):
            u, v = [(1, 2), (2, 0), (0, 1)][axis]
            start = len(points)
            for a, b in ((-1, -1), (1, -1), (1, 1), (-1, 1)):
                p = [0, 0, 0]
                p[axis], p[u], p[v] = side, a, b
                points.append(tuple(center[i] + p[i] * size[i] / 2 for i in range(3)))
                normals.append(tuple(side if i == axis else 0 for i in range(3)))
            order = (0, 1, 2, 0, 2, 3) if side > 0 else (0, 2, 1, 0, 3, 2)
            faces += [start + k for k in order]
    return points, normals, faces


def turn(axis, degrees):
    half = degrees * pi / 360
    return [*(sin(half) * v for v in axis), cos(half)]


def build():
    g = Builder()
    roots = []

    def solid(name, center, size, paint, **node):
        points, normals, faces = box(center, size)
        mesh = g.add(
            "meshes",
            {"primitives": [{"attributes": {"POSITION": g.rows(points, "VEC3"), "NORMAL": g.rows(normals, "VEC3")},
                             "indices": g.rows(faces, "SCALAR", "H", 5123), "material": paint}]},
        )
        return g.add("nodes", {"name": name, "mesh": mesh, **node})

    grey = g.paint(0.2, 0.21, 0.24, 0.95)
    roots.append(solid("Private floor name", (0, -0.05, 0), (60, 0.1, 60), grey))
    roots.append(solid("Private backdrop name", (0, 9, -14), (60, 18, 0.2), grey))
    prop = solid("Tracked prop", (0, 0, 0), (0.42, 0.42, 0.42), g.paint(0.95, 0.62, 0.2, 0.35), translation=[0, 0.3, 0.75])
    roots.append(prop)

    actors = []
    for label, x, tint in (("A", -0.75, (0.26, 0.5, 0.9)), ("B", 0.75, (0.86, 0.33, 0.36))):
        bones = {}
        for joint in JOINTS:
            at, base = PLACE[joint], PLACE.get(PARENT.get(joint), (0, 0, 0))
            bones[joint] = g.add(
                "nodes",
                {"name": "Private " + joint, "translation": [at[i] - base[i] for i in range(3)]},
            )
        for joint, node in bones.items():
            kids = [bones[k] for k, p in PARENT.items() if p == joint]
            if kids:
                g.doc["nodes"][node]["children"] = kids
        points, normals, faces, joints, weights = [], [], [], [], []
        for slot, joint in enumerate(JOINTS):
            p, n, f = box(*FORM[joint])
            faces += [len(points) + k for k in f]
            points += p
            normals += n
            joints += [(slot, 0, 0, 0)] * len(p)
            weights += [(1.0, 0.0, 0.0, 0.0)] * len(p)
        inverse = [
            (1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, *(-v for v in PLACE[j]), 1) for j in JOINTS
        ]
        skin = g.add(
            "skins",
            {"joints": [bones[j] for j in JOINTS], "inverseBindMatrices": g.rows(inverse, "MAT4")},
        )
        mesh = g.add(
            "meshes",
            {"primitives": [{"attributes": {
                "POSITION": g.rows(points, "VEC3"), "NORMAL": g.rows(normals, "VEC3"),
                "JOINTS_0": g.rows(joints, "VEC4", "B", 5121), "WEIGHTS_0": g.rows(weights, "VEC4")},
                "indices": g.rows(faces, "SCALAR", "H", 5123), "material": g.paint(*tint)}]},
        )
        body = g.add("nodes", {"name": "Private body " + label, "mesh": mesh, "skin": skin})
        # A mouth on the front of the head. Its morph opens it.
        points, normals, faces = box((0, 0.09, 0.125), (0.1, 0.02, 0.02))
        opened = [(0, -0.05 if p[1] < 0.09 else 0, 0) for p in points]
        mouth = g.add(
            "meshes",
            {"weights": [0], "primitives": [{"attributes": {"POSITION": g.rows(points, "VEC3"), "NORMAL": g.rows(normals, "VEC3")},
                "targets": [{"POSITION": g.rows(opened, "VEC3")}],
                "indices": g.rows(faces, "SCALAR", "H", 5123), "material": g.paint(0.05, 0.05, 0.06)}]},
        )
        face = g.add("nodes", {"name": "Private face " + label, "mesh": mouth})
        g.doc["nodes"][bones["head"]]["children"] = [face]
        holder = g.add(
            "nodes",
            {"name": "Private performer " + label, "translation": [x, 0, 0],
             "children": [bones["hips"], bones["leg.L"], bones["leg.R"], body]},
        )
        roots.append(holder)
        actors.append({"root": holder, "bones": bones, "body": body, "face": face})

    camera = g.add(
        "nodes",
        {"name": "Private camera", "camera": 0, "translation": [0, 1.4, 6], "rotation": turn((1, 0, 0), -4)},
    )
    lamp = g.add(
        "nodes",
        {"name": "Private lamp", "translation": [1.8, 3.2, 3], "extensions": {LIGHT: {"light": 0}}},
    )
    roots += [camera, lamp]

    def take(tracks):
        channels, samplers = [], []
        for node, path, times, values in tracks:
            shape = {"translation": "VEC3", "rotation": "VEC4", "weights": "SCALAR"}[path]
            samplers.append({"input": g.rows([float(t) for t in times], "SCALAR"), "output": g.rows(values, shape)})
            channels.append({"sampler": len(samplers) - 1, "target": {"node": node, "path": path}})
        return {"channels": channels, "samplers": samplers}

    a, b = actors
    g.doc["animations"] = [
        take([
            (a["bones"]["arm.L"], "rotation", (0, 0.5, 1, 1.5, 2), [turn((0, 0, 1), d) for d in (0, 140, 110, 140, 0)]),
            (b["bones"]["chest"], "rotation", (0, 1, 2), [turn((1, 0, 0), d) for d in (0, 35, 0)]),
            (a["face"], "weights", (0, 1, 2), [0.0, 1.0, 0.0]),
            (prop, "translation", (0, 1, 2), [(0, 0.3, 0.75), (0, 0.8, 0.75), (0, 0.3, 0.75)]),
        ]),
        take([(b["bones"]["arm.R"], "rotation", (0, 1), [turn((0, 0, 1), d) for d in (0, -120)])]),
    ]
    g.doc["scenes"] = [{"nodes": roots}]
    return g.bytes(), {
        "prop": prop, "camera": camera, "lamp": lamp,
        "actors": [{**x, "bones": list(x["bones"].values())} for x in actors],
    }


if __name__ == "__main__":
    data, info = build()
    print(json.dumps({"bytes": len(data), **info}))
