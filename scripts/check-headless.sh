#!/bin/sh
# Include new workspace members by default. Only the shell and editor own GPUI.
set -eu
tree=$(cargo tree --locked --workspace --exclude looseleaf --exclude looseleaf-editor \
    --edges normal,build,dev --prefix none)
if printf '%s\n' "$tree" | grep -E '^gpui(-[^ ]*)? v'; then
    echo "GPUI dependency found outside the desktop and editor packages" >&2
    exit 1
fi
