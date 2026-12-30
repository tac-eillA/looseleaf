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

## Verification

Run `cargo check --workspace --locked --all-targets` and
`cargo test --workspace --locked` to include member unit tests. To test just one
member, use e.g. `cargo test --locked -p looseleaf-domain`.
`sh scripts/check-headless.sh` checks the active platform's dependency trees for
GPUI, including build and test dependencies. CI runs it on each desktop OS.
The release build and packaging scripts continue to use the root binary and
the single version in `[workspace.package]`.
