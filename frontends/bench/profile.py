#!/usr/bin/env python3
"""Profile an already staged desktop extension without starting the app."""
import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import uuid

HERE = Path(__file__).resolve().parent
PROJECT = HERE.parent / "godot"
LIB = {"linux": "liblooseleaf_godot.so", "darwin": "liblooseleaf_godot.dylib",
       "win32": "looseleaf_godot.dll"}


def fixture(n, wired, samples):
    cols = math.ceil(math.sqrt(n))
    nodes = [dict(id=str(uuid.UUID(int=i + 1, version=4)), kind="note",
                  title=f"Note {i}", body="Synthetic benchmark text. " * 4,
                  x=i % cols * 300, y=i // cols * 180, image_ids=[]) for i in range(n)]
    edges = [dict(id=str(uuid.UUID(int=n + i, version=4)),
                  **{"from": nodes[i-1]["id"], "to": nodes[i]["id"]})
             for i in range(1, n)] if wired else []
    strokes = []
    for start in range(0, samples, 128):
        node = nodes[(start // 128 * 37) % n]
        points = [dict(x=node["x"] + j, y=node["y"] + 150 + round(9 * math.sin(j / 8)),
                       pressure=(j % 16 + 1) / 16) for j in range(min(128, samples - start))]
        strokes.append(dict(points=points, color=0x9BE4C3, width=4))
    return dict(version=1, nodes=nodes, edges=edges, strokes=strokes, images=[])


def stage(root):
    # Copy only the renderer, resources and native library. No main scene or helpers.
    project = root / "project"
    project.mkdir()
    for filename in ("project.godot", "canvas.gd", "looseleaf.gdextension"):
        shutil.copyfile(PROJECT / filename, project / filename)
    for filename in ("profile.gd", "timed_canvas.gd"):
        shutil.copyfile(HERE / filename, project / filename)
    for folder in ("icons", ".godot/imported"):
        shutil.copytree(PROJECT / folder, project / folder)
    (project / ".godot/extension_list.cfg").write_text("res://looseleaf.gdextension\n")
    (project / "bin").mkdir()
    lib = project / "bin" / LIB[sys.platform]
    shutil.copyfile(PROJECT / "bin" / lib.name, lib)
    return project, lib


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--godot", default=os.getenv("GODOT") or shutil.which("godot4")
                        or shutil.which("godot"), required=False)
    parser.add_argument("--nodes", nargs="+", type=int, default=[100, 1000, 4000])
    parser.add_argument("--points", type=int, default=65536)
    parser.add_argument("--runs", type=int, default=7)
    args = parser.parse_args()
    if not args.godot or sys.platform not in LIB:
        parser.error("set GODOT to a desktop Godot executable on Linux, macOS or Windows")
    if not all(1 <= n <= 8192 for n in args.nodes) or not 1 <= args.points <= 131072 or args.runs < 1:
        parser.error("expected 1..8192 nodes, 1..131072 points, runs >= 1")
    with tempfile.TemporaryDirectory(prefix="looseleaf-bench-") as tmp:
        root = Path(tmp)
        project, lib = stage(root)
        env = os.environ.copy()
        for key in ("HOME", "USERPROFILE", "APPDATA", "LOCALAPPDATA", "XDG_DATA_HOME",
                    "XDG_CONFIG_HOME", "XDG_CACHE_HOME", "XDG_STATE_HOME", "TMPDIR", "TMP", "TEMP"):
            env[key] = tmp
        for key in ("DISPLAY", "WAYLAND_DISPLAY"):
            env.pop(key, None)
        metadata = {"runs": args.runs, "platform": sys.platform}
        for path in (lib, project / "canvas.gd"):
            with path.open("rb") as f:
                metadata[path.name] = hashlib.file_digest(f, "sha256").hexdigest()
        print(json.dumps(metadata), flush=True)
        for n in args.nodes:
            for wired, samples in ((False, 0), (True, 0), (True, args.points)):
                data = fixture(n, wired, samples)
                with (project / "synthetic.json").open("w") as f:
                    json.dump(data, f, separators=(",", ":"))
                proc = subprocess.run([args.godot, "--headless", "--path", str(project),
                                       "--script", "res://profile.gd", "--", str(args.runs)],
                                      env=env, cwd=root, text=True, capture_output=True, timeout=180)
                rows = [line[6:] for line in proc.stdout.splitlines() if line.startswith("BENCH ")]
                if proc.returncode or "ERROR:" in proc.stderr or len(rows) != 1:
                    sys.exit(proc.stdout + proc.stderr + f"\nGodot exited {proc.returncode}")
                row = json.loads(rows[0])
                if (row["nodes"], row["edges"], row["points"]) != (n, len(data["edges"]), samples):
                    sys.exit("snapshot did not match fixture")
                print(rows[0], flush=True)


if __name__ == "__main__":
    main()
