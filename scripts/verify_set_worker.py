"""Run the exact 3D set worker the app embeds, on an original animated GLB.

Give --python to check another runtime, such as a portable build's own Python.
"""

import argparse
from hashlib import sha256
import json
from pathlib import Path
from struct import pack
import subprocess
import sys
import tempfile
import uuid

sys.dont_write_bytecode = True
from studio_editable_set import Set
from verify_set_fixture import build

HERE = Path(__file__).resolve().parent
WORKER = b"\n".join(
    (HERE / name).read_bytes()
    for name in ("studio_editable_set.py", "studio_set_view.py", "studio_set_gate.py")
)


def ask(python, glb, operation, changes):
    with tempfile.TemporaryDirectory() as parent:
        folder = Path(parent).resolve() / ("set-work-" + uuid.uuid4().hex)
        folder.mkdir()
        request = json.dumps(
            {"schema": "logiccut/scene-gate/1", "operation": operation, "changes": changes}
        ).encode()
        (folder / "source.glb").write_bytes(glb)
        (folder / "proposal.json").write_bytes(request)
        done = subprocess.run(
            [python, "-I", "-S", "-B", "-X", "utf8", "-", sha256(glb).hexdigest(), sha256(request).hexdigest()],
            cwd=folder, input=WORKER, capture_output=True, timeout=60,
        )
        reply = json.loads(done.stdout) if done.stdout else {}
        branch = folder / "branch.glb"
        return reply, branch.read_bytes() if branch.exists() else None


def heavy(layers=1, side=0):
    """A valid scene with many layers, or one dense sheet of side x side points."""
    from array import array

    points = array("f", [0, 0, 0, 1, 0, 0, 0, 1, 0])
    index = array("I", [0, 1, 2])
    if side:
        points = array("f", (v for y in range(side) for x in range(side) for v in (x * 0.01, 0.0, y * 0.01)))
        index = array("I", (v for y in range(side - 1) for x in range(side - 1)
                            for a in (y * side + x,) for v in (a, a + side, a + 1, a + 1, a + side, a + side + 1)))
    count, body = len(points) // 3, points.tobytes() + index.tobytes()
    last = (side - 1) * 0.01 if side else 1
    doc = {
        "asset": {"version": "2.0"}, "scene": 0, "scenes": [{"nodes": list(range(layers))}],
        "nodes": [{"mesh": 0}] + [{} for _ in range(layers - 1)],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "indices": 1}]}],
        "buffers": [{"byteLength": len(body)}],
        "bufferViews": [{"buffer": 0, "byteLength": len(points) * 4},
                        {"buffer": 0, "byteOffset": len(points) * 4, "byteLength": len(index) * 4}],
        "accessors": [{"bufferView": 0, "componentType": 5126, "count": count, "type": "VEC3",
                       "min": [0, 0, 0], "max": [last, 0 if side else 1, last if side else 0]},
                      {"bufferView": 1, "componentType": 5125, "count": len(index), "type": "SCALAR"}],
    }
    head = json.dumps(doc).encode()
    head += b" " * (-len(head) % 4)
    return (b"glTF" + pack("<II", 2, 28 + len(head) + len(body)) + pack("<I", len(head)) + b"JSON" + head
            + pack("<I", len(body)) + b"BIN\0" + body)


def main(python):
    glb, info = build()
    source = Set(glb)
    reply, _ = ask(python, glb, "inspect", [])
    assert reply["ok"] is True and reply["counts"]["clips"] == 2 and reply["counts"]["joints"] == 14
    view, _ = ask(python, glb, "view", {"clip": 0, "geometry": True})
    assert view["ok"] is True and len(view["view"]["lamps"]) == 1
    assert "Private" not in json.dumps([reply, view]), "A scene name left the worker."

    def edit(changes):
        done, branch = ask(python, glb, "revise", changes)
        return done, branch

    change = {"node": info["lamp"], "kind": "light", "rgb": [1, 0.5, 0.25], "intensity": 12}
    done, branch = edit([change])
    assert done.get("ok") is True and branch, done
    after = Set(branch)
    assert after.lights[0]["intensity"] == 12
    for part in ("nodes", "skins", "meshes", "cameras", "scenes"):
        assert after.m[part] == source.m[part], part
    # Every animation value survives, whichever accessor holds it now.
    for clip in range(2):
        for a, b in zip(source.m["animations"][clip]["samplers"], after.m["animations"][clip]["samplers"], strict=True):
            for key in ("input", "output"):
                assert list(source.rows(a[key])) == list(after.rows(b[key]))
    for bad in (
        [{**change, "node": 9999}],
        [{**change, "intensity": -1}],
        [{**change, "path": "C:/other.glb"}],
    ):
        done, branch = edit(bad)
        assert done.get("ok") is not True and branch is None, bad
    for broken in (glb[:-8], glb.replace(b"glTF", b"glTX", 1)):
        reply, _ = ask(python, broken, "inspect", [])
        assert reply.get("ok") is not True
    # A valid set that is too big says so with numbers. A damaged one does not.
    look = {"clip": 0, "geometry": True}
    cases = [(heavy(layers=5000), "layers", 5000, 4096), (heavy(side=700), "bytes", None, 16 * 1024**2)]
    for big, kind, count, limit in cases:
        assert ask(python, big, "inspect", [])[0]["ok"] is True, kind
        reply, _ = ask(python, big, "view", look)
        assert set(reply) == {"ok", "code", "kind", "count", "limit"}, reply
        assert (reply["code"], reply["kind"], reply["limit"]) == ("set_too_detailed", kind, limit), reply
        assert reply["count"] == count if count else reply["count"] == 700 * 700 * 12 + 699 * 699 * 24, reply
    assert ask(python, heavy(layers=4096), "view", look)[0]["ok"] is True
    assert ask(python, glb[:-8], "view", look)[0] == {"ok": False, "code": "set_unavailable"}
    print(json.dumps({"ok": True, "python": subprocess.run(
        [python, "-V"], capture_output=True, text=True).stdout.strip()}))


if __name__ == "__main__":
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--python", default=sys.executable)
    main(ap.parse_args().python)
