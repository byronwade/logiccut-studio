"""Original colored scan fixture for the isolated Studio desktop test."""

import base64
import struct
from uuid import uuid4


def sample_scan(out):
    """A colored crystal in the same binary format as the picture scan tool."""
    vertices = [
        (0, 0, 0.5, 255, 202, 76),
        (0, 0, -0.5, 109, 179, 215),
        (-0.42, 0, 0, 242, 116, 79),
        (0, -0.42, 0, 250, 157, 63),
        (0.42, 0, 0, 108, 239, 222),
        (0, 0.42, 0, 143, 219, 87),
    ]
    faces = [
        (0, 2, 3),
        (0, 3, 4),
        (0, 4, 5),
        (0, 5, 2),
        (1, 3, 2),
        (1, 4, 3),
        (1, 5, 4),
        (1, 2, 5),
    ]
    data = bytearray(
        b"ply\nformat binary_little_endian 1.0\nelement vertex 6\n"
        b"property float x\nproperty float y\nproperty float z\n"
        b"property uchar red\nproperty uchar green\nproperty uchar blue\n"
        b"element face 8\nproperty list uchar uint vertex_indices\nend_header\n"
    )
    for row in vertices:
        data.extend(struct.pack("<fffBBB", *row))
    for row in faces:
        data.extend(struct.pack("<BIII", 3, *row))
    scan = uuid4()
    folder = out / "scans"
    folder.mkdir(exist_ok=True)
    with (folder / f"{scan}.ply").open("xb") as fp:
        fp.write(data)
    return str(scan)


def performance(asset_id):
    return {
        "name": "Mosaic",
        "subject": "objects",
        "width": 640,
        "fps": 12,
        "seconds": 1,
        "transparent": True,
        "light": "studio",
        "camera": "locked",
        "lens": 45,
        "actors": [
            {
                "id": "one",
                "name": "Shell",
                "subject": "rig3d",
                "position": [-1.13, 0, 0.015],
                "scale": 0.80,
                "color": "#00968f",
                "sequence": [
                    {
                        "id": "greet",
                        "action": "wave",
                        "start": 1,
                        "end": 12,
                        "cycles": 1,
                    }
                ],
            },
            {
                "id": "two",
                "name": "Dust",
                "subject": "rig3d",
                "position": [1.14, 0.18, 0],
                "scale": 0.77,
                "color": "#cf5734",
                "rotation": [0, 0, -11],
                "sequence": [{"id": "return", "action": "bow", "start": 1, "end": 12}],
            },
        ],
        "objects": [
            {
                "id": "deck",
                "shape": "cylinder",
                "size": [0.68, 0.68, 0.29],
                "position": [0, 0, 0.145],
                "color": "#657891",
            },
            {
                "id": "halo",
                "parent": "deck",
                "shape": "ring",
                "size": [0.91, 0.91, 0.7],
                "position": [0, 0, 0.78],
                "color": "#ffd582",
                "rotation": [90, 0, 0],
            },
            {
                "id": "crystal",
                "name": "Scan",
                "parent": "deck",
                "shape": "mesh",
                "asset": asset_id,
                "size": [0.73, 0.73, 0.73],
                "position": [0, 0, 0.78],
                "spin": [0, 0, 0.44],
            },
            {
                "id": "panel",
                "shape": "plane",
                "size": [7, 3, 1],
                "position": [0, 0.70, -0.008],
                "color": "#2a3648",
            },
        ],
    }


def imported_cast(out, call):
    key = sample_scan(out)
    model = call("import_scan", id=key)
    assert model == call("model", id=model["id"])
    assert not model["simplified"] and model["up"] == "Z"
    assert model["vertices"] == model["fullVertices"] == 6
    assert model["triangles"] == model["fullTriangles"] == 8

    def unpack(kind, fmt):
        return struct.unpack("<" + fmt, base64.b64decode(model[kind], validate=True))

    positions = unpack("positions", "18f")
    assert abs(positions[2] - 0.5) < 1e-6 and abs(positions[5] + 0.5) < 1e-6
    colors = unpack("colors", "18f")
    assert colors[0] == 1.0 and 0 < colors[2] < colors[1] < 1.0
    assert len(unpack("normals", "18f")) == 18
    assert unpack("indices", "24I")[:3] == (0, 2, 3)
    data = call("validate", recipe=performance(model["id"]))["recipe"]
    cast = call("actor_poses", recipe=data)
    assert len(cast) == 2 and len(cast[0]) == len(cast[1]) == 12
    assert cast[0][4] != cast[1][4]
    return data
