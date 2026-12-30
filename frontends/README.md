# Looseleaf with Godot

This desktop experiment shares the Rust graph model and JSON format with the GPUI editor. It starts with a disposable sound-walk example. It runs local workflows in a separate helper process using the desktop Lua runtime. It does not open the GPUI private store, contact research services or run agents.

From the repository root, with stable Rust, a C toolchain, GNU Make and Godot 4.7 installed, run

```sh
./scripts/godot.sh -- --live
```

The launcher builds the standalone Rust GDExtension, prepares local copies of the desktop icons, and imports the project. Set `GODOT` to an executable path if needed. On NixOS the launcher can fetch Godot from nixpkgs. Only Linux x86-64 has been tested. The original `cargo run --locked` still launches GPUI.

## Run a workflow

Click **Looseleaf** to start a fresh example or reopen a recent file from this session. **Library** (**L**) inserts a workflow or individual node into the current canvas. To launch directly into the offline solar research example, use `./scripts/godot.sh -- --live --starter=learn-topic`. Other example IDs are `clean-list` and `estimate-reading`.

1. Choose **Clean up a list** from the Looseleaf menu.
2. Double-click **Split lines**, paste a list with repeated entries, and apply the inputs.
3. Choose **Run canvas** (Ctrl/Cmd+Enter). Use the dropdown to inspect each step. Copy the output or add it as a note. The last result stays available until the graph changes.
4. Use **Brief** for a local text preview of the entire graph. This preview omits image payloads.

Right-click a card or long-press on touch to duplicate, disconnect, attach or view images, or edit a Lua function. Edits to Lua source keep its existing port definitions. Local functions run only on explicit request. The online Daily reading plan and live research are unavailable.

## Try the canvas

- Drag a card, double-click to edit, or press **N** to add a note. **V** selects and **Delete** removes a selected card.
- Tap Space to open the tool wheel. Ctrl/Cmd+K searches commands and cards. The graph icon opens the outline.
- **C** connects two cards in click order or by dragging between them. Choose named ports for data flow or add a dependency. Rust checks which connections are allowed.
- **B** draws. Pick a pen colour from the toolbar. **E** erases whole strokes.
- Scroll to zoom around the cursor. Drag empty space, hold Space and drag, or use **H** to pan. **F** fits the document.
- Use Ctrl/Cmd+Z and Ctrl/Cmd+Shift+Z to undo and redo.
- **Open** reads exported graph JSON. **Save as** writes a graph file. Use a copy while experimenting. There is no autosave.

The view shows abbreviated card content. Cards with linked resources are read-only for text edits. The bridge keeps the full graph, including fields the canvas cannot display. Each completed edit sends a fresh view snapshot, so large ink documents may need incremental updates.

## Iterate

With `-- --live`, save changes to `godot/canvas.gd` to reload the canvas script in the open window. Try changing the paper colour or card radius. Compatible edits keep the graph, zoom, pan, and undo stack. Syntax errors appear in the terminal. Restart for changes to the shell, script interfaces, or Rust. Use `./scripts/godot.sh --editor` to open the project in Godot.

## Verify

```sh
cargo test --locked --manifest-path frontends/godot-bridge/Cargo.toml
./scripts/godot.sh --headless --script res://smoke.gd
```

The smoke test edits notes, draws and erases, exercises undo/redo, reloads the canvas script, and checks a temporary JSON save and reopen. It also exercises searches, the tool wheel, all three offline workflows, named wiring, output notes and image attachment.
