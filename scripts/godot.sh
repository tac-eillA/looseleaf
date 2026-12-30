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
cargo build --locked --manifest-path "$bridge/Cargo.toml" --target-dir "$bridge/target"
mkdir -p "$project/bin" "$project/icons"
# Replace the file atomically in case another preview still maps it.
cp "$bridge/target/debug/$lib" "$project/bin/$lib.tmp"
mv "$project/bin/$lib.tmp" "$project/bin/$lib"
worker=looseleaf-offline
if [[ $lib == *.dll ]]; then worker+=.exe; fi
cp "$bridge/target/debug/$worker" "$project/bin/$worker.tmp"
mv "$project/bin/$worker.tmp" "$project/bin/$worker"
for icon in image graph box play keyboard code mark note select pen eraser link fit save file-plus; do
    sed 's/currentColor/#ffffff/g' "assets/icons/looseleaf-$icon.svg" > "$project/icons/$icon.svg"
done
# Register before the first import so the native extension initializes at startup.
mkdir -p "$project/.godot"
printf "%s\n" "res://looseleaf.gdextension" > "$project/.godot/extension_list.cfg"
"$engine" --path "$project" --headless --import
exec "$engine" --path "$project" "$@"
