# Looseleaf with Godot

This desktop experiment shares the Rust graph model and JSON format with the GPUI editor. It starts with a disposable sound-walk example. It does not open the desktop app’s private store or run workflows and agents.

From the repository root, with stable Rust and Godot 4.7 installed, run

```sh
./scripts/godot.sh -- --live
```

The launcher builds the standalone Rust GDExtension, prepares local copies of the desktop icons, and imports the project. Set `GODOT` to an executable path if needed. On NixOS the launcher can fetch Godot from nixpkgs. Only Linux x86-64 has been tested. The original `cargo run --locked` still launches GPUI.

## Try the canvas

- Drag a card, double-click to edit, or press **N** to add a note. **V** selects and **Delete** removes a selected card.
- **C** connects two cards in click order. Rust checks which connections are allowed.
- **B** draws. Pick a pen colour from the toolbar. **E** erases whole strokes.
- Scroll to zoom around the cursor. Drag empty space, hold Space and drag, or use **H** to pan. **F** fits the document.
- Use Ctrl/Cmd+Z and Ctrl/Cmd+Shift+Z to undo and redo.
- **Open** reads exported graph JSON. **Save as** writes a graph file. Use a copy while experimenting. There is no autosave. Click the Looseleaf logo to return to the example.

The view shows abbreviated card content. Cards with linked resources are read-only for text edits. The bridge keeps the full graph, including fields the canvas cannot display. Each completed edit sends a fresh view snapshot, so large ink documents may need incremental updates.

## Iterate

With `-- --live`, save changes to `godot/canvas.gd` to reload the canvas script in the open window. Try changing the paper colour or card radius. Compatible edits keep the graph, zoom, pan, and undo stack. Syntax errors appear in the terminal. Restart for changes to the shell, script interfaces, or Rust. Use `./scripts/godot.sh --editor` to open the project in Godot.

## Verify

```sh
cargo test --locked --manifest-path frontends/godot-bridge/Cargo.toml
./scripts/godot.sh --headless --script res://smoke.gd
```

The smoke test edits notes, draws and erases, exercises undo/redo, reloads the canvas script, and checks a temporary JSON save and reopen.
