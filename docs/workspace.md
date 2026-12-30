# Cargo workspace

Run `cargo run --locked` from the repository root. The default package is
`looseleaf`. Its binary owns the GPUI application, window sessions, transitions,
approval UI, shutdown deadline and worker argument dispatch. Its library keeps
the existing `looseleaf::graph`, `looseleaf::agent`, `looseleaf::store` and other
public module paths through re-exports. Updates stay here because they install
the desktop executable and embed its distribution notices.

| Package | Workspace dependencies | Responsibilities |
| --- | --- | --- |
| domain | none | Graph, projections, gestures, shared Access and Attachment values, private files and atomic writes |
| workflow | domain | Deterministic prompt and attachment preparation |
| agents | domain | Providers, subprocess supervision, Git history and proposal parsing and merging |
| runtime | domain | Lua worker, NodeTemplate validation, reading feeds and shared lifecycle tracking |
| automation | domain, runtime | Recipe review, triggers, tray, journal and operation worker |
| storage | domain, agents, runtime | Canvas books, profiles, conversation history, recordings and speech |
| editor | domain, runtime, storage | Live graph editor, rail, visual capture, design, input actions and tablet adapters |
| looseleaf | all seven | Desktop application, compatibility library and integration tests |

Member names have the `looseleaf-` prefix. Cargo resolves one runtime library
for the application, editor and recipes so they share the same worker registry.
The binary dispatches `--looseleaf-lua-worker` and `--looseleaf-operation-worker`
before GPUI startup. Recipes reuse the runtime's bounded child exchange and Lua
runner. Each worker retains its own validation and permission checks.

## Boundaries inside packages

- Graph path I/O calls the atomic disk writer directly. Both stay in domain so
  graph persistence never depends on profile storage. Storage tests alone request
  the domain's `test-faults` feature to inject directory sync failures.
- Supervised agent runs carry Git history, and Git invokes the agent process
  supervisor. They share a package. The workflow compiler only needs the request
  values shared through domain.
- Store persists typed speech settings and voice preferences. Speech uses the
  store's profile resolution and owns cleanup markers shared with recording.
  These modules stay together. Speech also uses the agents' managed child and
  executable discovery. Saved templates use the runtime's Lua validation.
- The editor and rail use each other's types and layout constants. Capture
  produces GPUI render images and shares card metrics with the editor. Shared
  controls own the component theme and Escape action, so the editor has no
  dependency on the application. The shell binds that action and owns routing.
- The application is the root binary crate. Its panels share the window entity,
  subscriptions and focus handles. The root library has no dependency on that
  binary. Icons and the tray embed assets from the repository's assets directory.

## From an edit to a durable save

1. The GPUI editor owns the live graph. The shell owns the window, focus,
   subscriptions and task callbacks. Every committed change advances
   `DocumentSession` in `src/app/session.rs`, including undo, redo and layout
   edits. [Graph projections](graph-projections.md) govern brief reuse only.
2. `WorkspaceSession` resolves the active canvas through its book, or the
   profile's local draft when no workspace is open. The shell sends an owned
   snapshot to a worker. `AutosaveGate` in `src/app/persist.rs` checks write
   authority. A canvas commit checks membership and the expected on-disk
   revision under lock before replacing the file.
3. Only the matching outstanding write can settle. A successful older snapshot
   leaves newer edits dirty. A failed write leaves the document available for
   retry. On a conflict, preserve the external file and use Save As to a new
   location. The rescue copy must still match the current graph and its saved
   bytes. Exporting does not mark the managed slot clean.
4. Interactive workspace switches and graph replacements share the coordinator
   in `src/app/transition.rs`. A later load supersedes an earlier one, even on
   a return to the same path. Saving and draft transfer are exclusive.
   `src/app/workspace.rs` checks the origin, active reply and UI state before
   applying the destination. Cancelling a switch drops the destination. An
   outstanding write still needs to settle. A carried draft is retired only
   after durable save and only if the original revision still matches.
   Startup restore and close can flush synchronously. Chat writes and canvas
   operations keep independent job identities.

## From review to completion

The workflow crate prepares prompts and attachments. The shell freezes inputs
for review and rechecks the document and workspace before dispatch. Preserve
exact-document checks for proposals and Build approval even when the brief
is reusable. Ask stays read-only. A saved recipe must be reviewed and armed
again after restart. Keep operation permissions and sandbox checks in their
respective workers.

`ModelRegistry` owns the committed selection and cancels superseded discovery.
`AgentSession` owns conversations and streaming, validates requested access
and hands the turn to the provider supervisor. Lua, recipes and agent turns
use `Lifecycle` in `crates/runtime/src/lifecycle.rs`. Route progress and
completion by run ID. Stop signals cancellation and a run settles once.
A replaced run cannot update its successor. At exit the shell signals agent
and runtime workers, then drains speech, agent reapers and Lua or recipe
workers within one five-second deadline. Check stderr for cleanup timeouts.

## Compatibility and rollback

Graphs remain self-contained schema 1 JSON, including image bytes and ink.
A save may change whitespace and the exact byte revision. There is no profile
migration. See [measurements and format decision](storage-benchmarks.md).

Close all windows before changing builds. Keep a separate copy of the profile
and any external graph files. For a binary rollback, rebuild the pre-refactor
revision `75a70cc` with its own lockfile. To undo the series in source, start
on a clean branch at the end of phase 7, inspect `git log --oneline 75a70cc..HEAD`
and revert the listed commits newest first. Exclude unrelated later work.
No conversion is required. Test reopening copies with a disposable profile
before resuming work. If recovering an older snapshot, restore to a separate
file and compare it with the current canvas before replacing anything.

## Verification

Run `cargo check --workspace --locked --all-targets` and
`cargo test --workspace --locked` to include member unit tests. To test just one
member, use e.g. `cargo test --locked -p looseleaf-domain`.
`sh scripts/check-headless.sh` checks the active platform's dependency trees for
GPUI, including build and test dependencies. CI runs it on each desktop OS.
The release build and packaging scripts continue to use the root binary and
the single version in `[workspace.package]`.

For a local release check, run `sh scripts/check-local.sh`. On Linux, follow
the native UI job in [CI](../.github/workflows/ci.yml) for prerequisites.
Use a software Vulkan ICD if the virtual display has no GPU. The runners
create private displays, profiles, fixture providers and workspaces.
Finish builds before starting the runners. Lua and operation workers launch
the running executable again, so relinking it mid-test can break worker startup.

```sh
cargo build --locked
export LOOSELEAF_NATIVE_UI_SMOKE=1
for suite in smoke functions projects voice automation debugger supervision; do
    python3 "tests/native_ui/run_$suite.py" --binary target/debug/looseleaf || exit 1
done
```

The full smoke runner edits and saves a graph, switches between two canvases,
reopens the profile, executes two connected Lua nodes and stops a live Ask
request. It checks the provider's exit, persisted transcript and both graphs.
The voice runner uses fixtures. It does not validate a physical microphone.
