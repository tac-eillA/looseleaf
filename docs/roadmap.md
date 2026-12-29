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

## 3. Workflow development — implemented

- [Debug and test](user-guide.md#debug-and-test-a-workflow) a node, branch
  or canvas with stepping, breakpoints, resolved values, errors and timings.
  Optional in-memory history compares 5 or 20 runs without logging pin values.
  Capture one fixture at a time or transfer inputs and expectations as JSON.
- [Functions](user-guide.md#reusable-functions) support independent copies
  and linked snapshots, reviewed updates, nested dependencies, exposed free
  pins, draft tests, folders, tags and favorites. The library keeps the latest
  revision. Existing linked instances keep their pinned graphs offline.
- Planning cards and executable LuaJIT cards have distinct labels. Generated
  [Lua and pins](user-guide.md#make-a-reusable-node) open for review. Testing,
  accepting and saving are separate actions. Generation never starts a run.
- [Project tools](user-guide.md#project-tools) includes snapshots, opt-in
  rolling revisions, recovery into new canvases, workspace profiles and
  variables, image management and local search across workspaces, chats and
  functions. Portable backups include all canvases and embedded data. Folder
  sync uses explicit publish and receive actions. Private profiles, chats,
  library records and permissions stay local.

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
