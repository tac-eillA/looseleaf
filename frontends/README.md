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
7. Shift-click cards or Shift-drag across them. Ctrl/Cmd+C, V and D copy, paste and duplicate connected selections. Ctrl/Cmd+G groups them and Ctrl/Cmd+Shift+G ungroups them. H folds or unfolds a selected frame. Use **… → Canvas editing** for alignment and distribution.
8. Press **M** for the minimap, **P** to save a view, **J** or **Shift+J** to cycle bookmarks, **G** to toggle snapping and **Shift+G** for guides. The eraser shelf switches between whole strokes and segments.
9. Open **Settings** with Ctrl/Cmd+comma for appearance, startup, shortcut changes, diagnostics and tutorial replay. Press **F1** for help.

## Files and drafts

The left sidebar creates named canvases and reopens local drafts. Desktop edits autosave to Godot’s `user://godot-drafts`. Opening a regular JSON file and editing it creates a separate draft. Use **Save as** to export a graph. The Workspace menu also lists recently opened files for this session. The app does not automatically reopen the previous canvas on launch.

Without a starter argument the sound-walk demo opens. Other starter IDs are `clean-list`, `estimate-reading` and `daily-reading-plan`. Opening a starter never runs its nodes.

The sidebar searches drafts and their cards. Moves autosave after a 400 ms pause. A changed draft on disk causes the editor to save a separate copy. **Recovery** shows automatic and manual snapshots. **Transfer** exports canvases including embedded images and inputs. Import reviews the archive before adding copies. History, saved functions, jobs and settings stay separate. Search and backup can pause the UI on large projects.

## Saved functions and automation

Use **Library → Functions** to save selected cards, upstream dependencies or a whole canvas. Review imported functions before inserting a copy. Changes to the saved function do not propagate into placed copies.

**… → Automation** saves a snapshot with its inputs. Review the code and inputs before approving an offline run or interval. Only one schedule can run at once. Approval ends on failure, stop, exit or after 100 runs. External triggers are unavailable.

## Network and agents

The Daily reading plan and live topic search show the services and query for review before fetching. The plan uses Hacker News and arXiv. Live topics use Wikipedia, Crossref and DataCite. Cards with linked resources restrict editing.

For read-only Ask, use the chat icon, explicitly choose a trusted folder, select an installed and authenticated Codex, Claude Code, Pi or OpenCode CLI, and enter its model ID. The agent can read files in that folder. Including the canvas brief adds compiled text to that question. Review the draft before sending. Conversation history stays in memory. Closing chat stops an active response.

**Preview Build** requests workspace write access for one reviewed prompt. Check the folder, provider, model and text before approving. Git review shows changes and checkpoints. Restore is per file and excludes JSON and other protected paths. Model discovery depends on the installed provider. Conversations and custom endpoint settings are not persisted.

## Voice and screenshots

**… → Voice and capture** can add text as a note or an unsent Ask draft. Local transcription requires FFmpeg, whisper-cli and a user-selected whisper.cpp model. Recording is opt-in and limited to three minutes. Review display captures or imported screenshots before attaching them. Device permissions and screenshot support vary by desktop.

See [platform checks and measurements](PLATFORMS.md) for remaining large-graph costs and mobile export requirements. There is no tested iOS or iPadOS export yet.

## Iterate and verify

With `-- --live`, save compatible changes to `godot/canvas.gd` to reload the canvas view while keeping the graph, viewport and undo stack. Restart for changes to other scripts, script interfaces or Rust. Use `./scripts/godot.sh --editor` to open the project in Godot.

```sh
cargo test --locked --manifest-path frontends/godot-bridge/Cargo.toml
./scripts/godot.sh --headless --script res://smoke.gd
```

The headless smoke test exercises note and stroke editing, history, script reload, file round trips, commands, themes, library creation, the three offline workflows, named wiring, output notes, images, network review and unsent Ask drafts. It also checks remapped wheel shortcuts, grouped movement, bookmarks, transcript notes, function insertion and offline jobs. It does not send provider requests or write desktop drafts.
