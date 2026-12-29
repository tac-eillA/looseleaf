# Aero development roadmap

The [user guide](user-guide.md) describes features available today. The
remaining phases below describe planned work. Each phase should preserve
older saved graphs, offline editing, runnable LuaJIT dataflow, resize behavior
and explicit approval for agent actions. Test changes against the
[verification guide](verification.md) and document any platform gaps.

## 1. Application foundation — implemented

- Skippable first-run setup, privacy guidance and a choice of Home or Canvas.
- Home with recent workspaces, graph preview and examples. Settings for
  appearance, startup and access to model, speech and memory controls.
- Searchable commands, shortcuts, Help, session Activity and local diagnostics.
  Checks report installed tools and files. They cannot verify account access.

## 2. Editor maturity — implemented

- [Multi-node editing](user-guide.md#organize-a-canvas) with Shift-click,
  box selection, group movement, bulk title prefixes, duplication, deletion
  and an in-app clipboard. Copies preserve internal wires and named pins.
- Flat collapsible frames, alignment, distribution, optional grid snapping
  and guides, and undoable dependency-based layout.
- Clickable minimap and up to 32 saved views per graph. Frames and bookmarks
  use optional graph fields. Older graphs remain readable.
- Commands and Help share 27 remappable canvas actions. The interactive
  tutorial walks through selection, movement and minimap navigation.
  Text editing, drawing, panning, the tool wheel and focus mode remain
  available with their own input handling.

## 3. Workflow development

- Run a node or branch, step through a workflow, set breakpoints and inspect
  data, errors and timings. Add opt-in history, comparison, retention controls,
  test fixtures and expected outputs. Keep sensitive values out of logs.
- Support versioned, linked functions alongside editable copies. Show changes
  before updating instances. Support nested dependencies, exposed inputs and
  outputs, draft tests, folders, tags and favorites.
- Distinguish planning nodes from executable nodes. Let users review and
  test proposed Lua and pin changes before accepting them. Never run a
  generated proposal automatically.
- Add revisions, snapshots, recovery, backups and portable project transfers.
  Include workspace variables, settings and profiles, search across projects,
  chats and functions, attachment management and optional sync.

## 4. Real-world automation

- Introduce scoped workflow permissions and secure credential references.
  Keep secrets out of graphs, exports and logs. Keep Lua sandboxed.
- Add native file, HTTP, RSS, JSON, CSV and database operations, followed
  by GitHub, mail, calendar and application integrations. Support branches,
  conditions, loops, retries and delays with execution limits.
- Add scheduled, file, webhook and shortcut triggers, background jobs,
  tray controls, restart recovery and notifications for tasks and errors.
- Extend speech with push-to-talk, chat and node dictation, voice navigation,
  input selection, noise suppression, silence detection, vocabulary, model
  removal and optional local speech output. Preserve user review and approval.

## 5. Agent supervision

- Route models by role and discover and test local inference. Show the
  context being sent, live tasks, tool calls and usage, including token
  counts and costs when available.
- Show Git status, branches, commits and diffs. Add checkpoints before
  authorized builds, change review and selective rollback that protects
  unrelated work. Keep each build subject to explicit approval.
- Extend troubleshooting with safe logs. Add release discovery, changelogs
  and user-controlled verified updates for supported installations.
