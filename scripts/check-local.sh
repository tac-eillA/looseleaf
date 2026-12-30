#!/bin/sh
# Local verification gate matching CI: locked Cargo gates and display-free UI assertions.
# On NixOS (or any host with nix-shell and shell.nix) it runs inside the
# project shell; elsewhere, or with LOOSELEAF_NO_NIX=1, it runs cargo directly.
set -eu

SCRIPT_DIR=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd -P)
cd "$SCRIPT_DIR/.."

if [ "${LOOSELEAF_NO_NIX-${AERO_NO_NIX:-0}}" != "1" ] && [ -z "${IN_NIX_SHELL:-}" ] && [ -f shell.nix ] && command -v nix-shell >/dev/null 2>&1; then
  exec nix-shell --run 'LOOSELEAF_NO_NIX=1 sh scripts/check-local.sh'
fi

cargo check --workspace --locked --all-targets
sh scripts/check-headless.sh
cargo build --release --locked
cargo test --workspace --locked
python3 -m unittest discover -s tests/native_ui
