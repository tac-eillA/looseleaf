# Looseleaf with Godot

The desktop prototype uses the same graph format, illustrated starter workflows, Lua runtime and Ask adapters as the GPUI app. It keeps local drafts separate from the GPUI profile. The original `cargo run --locked` still launches GPUI.

With stable Rust, a C toolchain, GNU Make and Godot 4.7, run this from the repository root.

```sh
./scripts/godot.sh -- --live --starter=learn-topic
```

The launcher builds the Rust GDExtension and workflow worker, copies the desktop icons and imports the project. Set `GODOT` to an executable path if needed. The launcher uses nixpkgs for missing Godot and Make on NixOS. Only Linux x86-64 has been tested.

## Walk through a notebook

1. Run the illustrated solar notebook with **Run canvas**. Its default sample runs offline. Open the learning brief, follow the sources, add a result as a note or choose **Draft in Ask** to review the text.
2. Select a card and open the inspector beside the bottom-right fit button. Edit fields, inspect wires and attach images. With no selection, edit the build instruction or arrange the cards. Arrangement leaves ink in place and skips grouped canvases.
3. Tap **Space** for the tool wheel. Hold Space and drag to pan. Scroll to zoom, press **F** to fit, **B** for the pen, **E** to erase strokes, **V** to select or **R** to export a canvas region as PNG.
4. Press **+ → Library** or **L** to insert a workflow or function into this graph. **New node** lets you define a Lua function and its named ports. Source is checked on placement. Execution requires an explicit run.
5. Drag between ports to wire values. **C** connects cards using a picker. Double-click to edit, or right-click for duplication, connection removal and images. Undo with Ctrl/Cmd+Z and redo with Ctrl/Cmd+Shift+Z.
6. Search cards and commands with **Ctrl/Cmd+K**. The top-right **…** menu includes appearance, focus mode, outline, recent results and the compiled text brief. Escape restores hidden controls.

## Files and drafts

The left sidebar creates named canvases and reopens local drafts. Desktop edits autosave to Godot’s `user://godot-drafts`. Opening a regular JSON file and editing it creates a separate draft. Use **Save as** to export a graph. The Workspace menu also lists recently opened files for this session. The app does not automatically reopen the previous canvas on launch.

Without a starter argument the sound-walk demo opens. Other starter IDs are `clean-list`, `estimate-reading` and `daily-reading-plan`. Opening a starter never runs its nodes.

## Network and agents

The Daily reading plan and live topic search show the services and query for review before fetching. The plan uses Hacker News and arXiv. Live topics use Wikipedia, Crossref and DataCite. Cards with linked resources restrict editing.

For read-only Ask, use the chat icon, explicitly choose a trusted folder, select an installed and authenticated Codex, Claude Code, Pi or OpenCode CLI, and enter its model ID. The agent can read files in that folder. Including the canvas brief adds compiled text to that question. Review the draft before sending. Conversation history stays in memory. Closing chat stops an active response.

Supervised Build, Git review, automation, dictation, full desktop capture, and mobile packaging remain outside this prototype. Large graphs still send a complete view snapshot per committed edit.

## Iterate and verify

With `-- --live`, save compatible changes to `godot/canvas.gd` to reload the canvas view while keeping the graph, viewport and undo stack. Restart for changes to other scripts, script interfaces or Rust. Use `./scripts/godot.sh --editor` to open the project in Godot.

```sh
cargo test --locked --manifest-path frontends/godot-bridge/Cargo.toml
./scripts/godot.sh --headless --script res://smoke.gd
```

The headless smoke test exercises note and stroke editing, history, script reload, file round trips, commands, themes, library creation, the three offline workflows, named wiring, output notes, images, network review and unsent Ask drafts. It does not send provider requests or write desktop drafts.
