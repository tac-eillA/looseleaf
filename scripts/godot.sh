#!/usr/bin/env bash
# Build the independent Rust extension and prepare Godot's local import cache.
set -euo pipefail
cd "$(dirname "$0")/.."
project="$PWD/frontends/godot"
bridge="$PWD/frontends/godot-bridge"
engine="${GODOT:-$(command -v godot4 || command -v godot || true)}"
if [[ -z "$engine" ]] && command -v nix-build >/dev/null; then
    engine="$(nix-build '<nixpkgs>' -A godot --no-out-link)/bin/godot"
fi
if [[ -z "$engine" ]]; then
    echo 'Install Godot 4.7 or set GODOT to the engine executable.' >&2
    exit 1
fi
case "$(uname -s)" in
    Linux) lib=liblooseleaf_godot.so ;;
    Darwin) lib=liblooseleaf_godot.dylib ;;
    MINGW*|MSYS*) lib=looseleaf_godot.dll ;;
    *) echo "Unsupported desktop platform" >&2; exit 1 ;;
esac
if ! command -v make >/dev/null && command -v nix-build >/dev/null; then
    make_dir="$(nix-build '<nixpkgs>' -A gnumake --no-out-link)"
    export PATH="$make_dir/bin:$PATH"
fi
# Make already-installed Nix tools visible without fetching voice models or
# making the optional audio stack a prerequisite for editing a canvas.
if command -v nix-instantiate >/dev/null; then
    for tool in whisper-cli ffmpeg; do
        if ! command -v "$tool" >/dev/null; then
            package=$tool
            if [[ $tool == whisper-cli ]]; then package=whisper-cpp; fi
            path=$(nix-instantiate --eval --strict -E "(import <nixpkgs> {}).$package.outPath" 2>/dev/null || true)
            path=${path//\"/}
            if [[ $path == /nix/store/* && -x "$path/bin/$tool" ]]; then
                export PATH="$path/bin:$PATH"
            fi
        fi
    done
fi
cargo build --locked --manifest-path "$bridge/Cargo.toml" --target-dir "$bridge/target"
mkdir -p "$project/bin" "$project/icons"
# Replace the file atomically in case another preview still maps it.
cp "$bridge/target/debug/$lib" "$project/bin/$lib.tmp"
mv "$project/bin/$lib.tmp" "$project/bin/$lib"
worker=looseleaf-offline
if [[ $lib == *.dll ]]; then worker+=.exe; fi
cp "$bridge/target/debug/$worker" "$project/bin/$worker.tmp"
mv "$project/bin/$worker.tmp" "$project/bin/$worker"
for source in assets/icons/looseleaf-*.svg; do
    icon=${source##*looseleaf-}
    icon=${icon%.svg}
    sed 's/currentColor/#ffffff/g' "assets/icons/looseleaf-$icon.svg" > "$project/icons/$icon.svg"
done
# Register before the first import so the native extension initializes at startup.
mkdir -p "$project/.godot"
printf "%s\n" "res://looseleaf.gdextension" > "$project/.godot/extension_list.cfg"
"$engine" --path "$project" --headless --import
exec "$engine" --path "$project" "$@"
