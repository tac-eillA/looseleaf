# Aero development roadmap

All five phases are implemented in the Rust and GPUI desktop app.
The [user guide](user-guide.md) covers everyday use. The
[verification guide](verification.md) lists the offline regressions and
remaining checks on real services, devices and platforms.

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

## 4. Real-world automation — implemented

- [Automation](user-guide.md#automation) adds one private JSON recipe per
  workspace canvas. Review fixed operations, both branches, credential
  references and a trigger before approving. Tokens last for one approval.
  A recipe can use the existing offline LuaJIT branch runner. Loading a
  project, saving a recipe and restarting never grant access.
- Bounded operations cover file reads and new files, HTTPS GET and POST,
  RSS and Atom, JSON, CSV, SQLite snapshots, GitHub issue lists, mail
  drafts, calendar files and browser handoff. Conditions, loops, retries
  and delays share time, step and data limits.
- [Background jobs](user-guide.md#triggers-and-background-jobs) run while
  Aero is open. Use interval, file, loopback webhook or F9 triggers. Stop
  and revoke from the app or a supported tray. Notifications are optional.
  Recovery exposes interrupted work for review without replaying it.
- [Voice tools](user-guide.md#use-voice-tools) add F8 push-to-talk, reviewed
  chat and node dictation, navigation, microphone selection, noise filtering,
  silence detection, vocabulary, verified download removal and local playback.
- Linux verification uses a private display, a test desktop bus and disposable
  files and audio. Live services, physical devices and native macOS and
  Windows behavior remain [manual checks](verification.md#automation-and-voice).

## 5. Agent supervision — implemented

- [Model routing](user-guide.md#choose-models-by-role) pins Chat, Build,
  Proposals and Generation independently. Discover and test compatible
  loopback servers on demand. Actual local requests still run through Pi.
- Review the outgoing chat context. Every Build requires fresh approval.
  [Agent tasks](user-guide.md#supervise-an-agent) shows active tools,
  elapsed time and provider-reported usage and costs. The copyable session
  log omits prompts, paths, commands and raw errors.
- [Git and checkpoints](user-guide.md#git-and-checkpoints) shows status,
  branches, recent commits and staged and unstaged diffs. Builds snapshot
  eligible files before dispatch. Review and confirm individual restores
  while the checkpoint is in memory. Later edits and Git changes can
  prevent a restore.
- [Releases](releases.md) provides a bundled changelog and manual stable
  release checks. Opted-in Linux desktop copies support verified binary
  replacement on normal exit. Other installations use manual updates.
- The [Linux regression](verification.md#agent-supervision-and-releases)
  uses fake provider events and a disposable Git repository. Published
  releases, live providers, physical devices and native Windows and macOS
  behavior remain manual checks.
