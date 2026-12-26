"""Build the release programs without this computer's folder names in them.

    python scripts/build_release.py
    python scripts/build_release.py --target-dir PATH --locked --offline

Rust keeps source paths for error messages. This replaces the checkout, tool and
home folders with short neutral names, then reads both programs to prove it.
"""

import argparse
import os
from pathlib import Path
import subprocess
import sys

sys.dont_write_bytecode = True
from assemble_preview import ROOT, personal_paths

SPLIT = "\x1f"


def folders(environment, home):
    """The longest match must come last, because rustc uses the last one that fits."""
    pairs = [
        (home, "home"),
        (Path(environment.get("RUSTUP_HOME") or home / ".rustup"), "rustup"),
        (Path(environment.get("CARGO_HOME") or home / ".cargo"), "cargo"),
        (ROOT, "studio"),
    ]
    return sorted(pairs, key=lambda pair: len(str(pair[0])))


def flags(environment, home):
    # Keep flags the caller already chose. Cargo reads only one of these variables.
    given = environment.get("CARGO_ENCODED_RUSTFLAGS")
    given = given.split(SPLIT) if given else environment.get("RUSTFLAGS", "").split()
    return [f for f in given if f] + [f"--remap-path-prefix={path}={name}" for path, name in folders(environment, home)]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target-dir", type=Path, default=ROOT / "target")
    options, extra = parser.parse_known_args()
    target = options.target_dir.resolve()
    environment = {**os.environ, "CARGO_ENCODED_RUSTFLAGS": SPLIT.join(flags(os.environ, Path.home()))}
    environment.pop("RUSTFLAGS", None)
    # A shared build always holds its own pages. These two belong to scripts/dev.
    for name in ("TAURI_CONFIG", "LOGICCUT_DEV_PAGES"):
        environment.pop(name, None)
    # Tauri's development mode writes the source folder into the program. This feature is its shipping mode.
    subprocess.run(["cargo", "build", "--release", "-p", "studio-app", "-p", "logiccut-mcp",
                    "--bin", "logiccut-studio", "--bin", "logiccut-mcp", "--features", "tauri/custom-protocol",
                    "--target-dir", str(target), *extra], cwd=ROOT, env=environment, check=True)
    for name in ("logiccut-studio", "logiccut-mcp"):
        file = target / "release" / (name + (".exe" if os.name == "nt" else ""))
        found = personal_paths(file)
        if found:
            raise SystemExit(f"{file.name} still names a personal folder. Do not share this build.")
        print("Clean", file, flush=True)


if __name__ == "__main__":
    main()
