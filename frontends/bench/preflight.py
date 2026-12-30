#!/usr/bin/env python3
"""Offline Rust bridge checks. Does not stage binaries or invoke Godot."""
import argparse
import configparser
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

FRONTENDS = Path(__file__).resolve().parents[1]
MANIFEST = FRONTENDS / "godot-bridge/Cargo.toml"
PROJECT = FRONTENDS / "godot"
TARGETS = {
    "linux": ("x86_64-unknown-linux-gnu", "linux.x86_64"),
    "linux-arm": ("aarch64-unknown-linux-gnu", "linux.arm64"),
    "mac": ("aarch64-apple-darwin", "macos"),
    "windows": ("x86_64-pc-windows-msvc", "windows.x86_64"),
    "android": ("aarch64-linux-android", "android.arm64"),
    "ios": ("aarch64-apple-ios", "ios"),
    "web": ("wasm32-unknown-emscripten", "web"),
}


def probe(name, selectors, build):
    triple, selector = TARGETS[name]
    print(f"\n{name} ({triple})", flush=True)
    flags = ["--locked", "--offline", "--manifest-path", str(MANIFEST), "--target", triple]
    libdir = subprocess.check_output(
        ["rustc", "--print", "target-libdir", "--target", triple], text=True).strip()
    std = any(Path(libdir).glob("libstd-*.rlib"))
    print("  Rust std:", "present" if std else "missing")
    tree = subprocess.run(["cargo", "tree", *flags, "--prefix", "none", "--edges", "normal,build"],
                          capture_output=True, text=True)
    if tree.returncode:
        print("  dependency resolution failed:", tree.stderr.strip())
    else:
        deps = {"godot", "luajit-src", "mlua", "looseleaf-agents", "looseleaf-runtime"}
        print("  resolved:", ", ".join(sorted({" ".join(line.split()[:2])
              for line in tree.stdout.splitlines() if line and line.split()[0] in deps})))
    # Check the prototype's exact keys, not Godot's full feature matching rules.
    print(f"  {selector}:", selectors.get(selector, "missing"))
    if name == "android":
        ndk = os.getenv("ANDROID_NDK_HOME") or os.getenv("ANDROID_NDK_ROOT")
        print("  NDK via environment:", "found" if ndk and
              (Path(ndk) / "toolchains/llvm/prebuilt").is_dir() else "unconfirmed")
    if name in ("mac", "ios", "web"):
        tool = "emcc" if name == "web" else "xcrun"
        print(f"  {tool}:", shutil.which(tool) or "missing")
    if build:
        if not std or tree.returncode:
            print("  skipping build due to missing prerequisites")
            return False
        with tempfile.TemporaryDirectory(prefix="looseleaf-build-") as tmp:
            args = ["cargo", "build", *flags, "--lib", "--target-dir", tmp]
            if name not in ("android", "ios", "web"):
                args.extend(["--bin", "looseleaf-offline"])
            if subprocess.run(args).returncode:
                return False
            print("  build passed (scratch artifacts discarded)")
    return std and not tree.returncode and selector in selectors


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("targets", nargs="*", metavar="TARGET", help=", ".join(TARGETS))
    parser.add_argument("--build", action="store_true", help="compile in a temporary target directory")
    args = parser.parse_args()
    if set(args.targets) - TARGETS.keys() or (args.build and not args.targets):
        parser.error("specify valid targets explicitly for --build")
    for tool in ("rustc", "cargo"):
        if not shutil.which(tool):
            parser.error(f"{tool} missing")
    config = configparser.ConfigParser(interpolation=None)
    config.read(PROJECT / "looseleaf.gdextension")
    print("Godot export presets:", "present" if (PROJECT / "export_presets.cfg").is_file() else "missing")
    print("make:", shutil.which("make") or "missing")
    results = [probe(name, config["libraries"], args.build) for name in args.targets or TARGETS]
    return 0 if all(results) else 1


if __name__ == "__main__":
    sys.exit(main())
