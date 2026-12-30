# Looseleaf architecture refactor

Base commit `75a70cc`. Keep one native, local-first desktop app. Each phase builds on the preceding tested commit. Keep the root Cargo commands, existing profiles, offline editing, worker entry points and provider choices usable throughout.

## Delivery rules

- Start by reading the preceding changes and the tests for the behavior being moved. Capture missing cases before changing ownership. Keep each commit buildable and separate mechanical moves from behavior changes where practical.
- Run focused tests for each change and `cargo check --locked --all-targets` at each handoff. Use the repository Nix shell where needed. After the workspace split, include `--workspace` for Cargo checks and tests. Check formatting of touched Rust and run `git diff --check`. Record actual commands, outcomes and residual risks in the phase handoff. Fix regressions before continuing.
- Keep GPUI handles, subscriptions, focus and rendering on the UI side. Pass owned snapshots and typed results across background boundaries. Preserve independent job identities, save authority, approval checks, cancellation, timeouts and cleanup.
- Use temporary fixtures only for storage and agent tests. Preserve user files and credentials. Keep each phase reversible by reverting its commits in reverse order on a clean branch. Never depend on reverting code to recover data already migrated.

## 1. Document and workspace sessions

Start with `src/app.rs`, `app/state.rs`, `app/graph_tab.rs`, `app/persist.rs` and `app/canvases.rs`. Build on GraphDoc and AutosaveGate. Move revision tracking, dirty state, save completion, recovery and draft ownership into a DocumentSession with explicit methods. Group active workspace identity, CanvasBook and target resolution in WorkspaceSession. Leave the live Graph in Editor. Avoid a second mutable graph or a wrapper that exposes every field.

**Exit when** the shell delegates save decisions to testable session methods. Cover edits during saves, failed saves and retries, Save As recovery, local draft transfer, and switching between two canvases without cross-writing.

## 2. Transition state machines

Move workspace switching out of `app/chat.rs`. Unify mutually exclusive workspace switches and graph replacements in a coordinator with typed destinations and pending states. Reuse the guarded background operations in `app/canvas_ops.rs`. Keep independent chat writes and canvas jobs separate. Have the shell execute explicit effects such as requesting a save or applying a loaded document.

**Exit when** tests demonstrate cancel and close during a save, a late result after switching A → B → A, dirty edits during loading, external conflicts and active-run guards. A failed switch must leave the current document recoverable.

## 3. Graph revisions and projections

Separate document persistence, canvas layout and semantic inputs through typed change information and read-only projections. Audit graph mutation paths, undo, redo, imports, image references, ink and proposal application. Trace exactly what workflow compilation, execution, agent context and visual capture consume. Keep persisted data compatible. Invalidate conservatively for unknown changes.

**Exit when** visual edits still save and undo, and at least one measured redundant compilation is avoided without changing results. Test projection output against fresh compilation, including ordering, images and mixed edits. Preserve exact-document guards for proposals and approvals.

## 4. Execution lifecycle and agent sessions

Introduce shared run identity, progress, cancellation and terminal outcomes across Lua, recipes and agent runs. Move conversation and streaming state into AgentSession and provider discovery and selection into ModelRegistry. Give workflow preparation and dispatch a clear owner. Keep provider adapters, process protocols, operation permissions, Build approvals and sandbox policies distinct. Reuse existing activity UI.

**Exit when** late events cannot update a replacement run, cancellation settles once and shutdown drains workers. Exercise node execution, automation worker, proposal, provider and lifecycle suites with local fixtures. Verify that Ask stays read-only and saved recipes convey no authorization.

## 5. Cargo workspace boundaries

Use Cargo metadata and imports to map dependencies. Extract GPUI-free domain and workflow crates first. Move storage, runtime, automation, agents, application and editor behind explicit crate boundaries where dependencies permit. Break cycles with small shared types. Retain the root desktop package and compatible library re-exports. Avoid empty crates. Document any boundaries that must remain modules and the concrete dependency behind each choice.

**Exit when** the workspace builds and tests together, headless core crates have no GPUI dependency, and root launch, integration tests, worker flags, assets, CI, packaging and the locked dependency graph remain valid. Update check scripts to cover all member tests.

## 6. Storage benchmarks and persistence

Build repeatable small, image-heavy and ink-heavy fixtures. Measure snapshot, serialization, bytes written, load and end-to-end save times over repeated runs. Compare a small edit against a full rewrite. Use the evidence to choose and implement the smallest effective improvement. Evaluate content-addressed assets and incremental saves against the existing embedded JSON baseline.

If changing storage, keep old profiles readable, use versioned migrations with recoverable originals, commit referenced assets before metadata, and retain portable self-contained export and import. Test interrupted writes, corrupt or missing assets, backup and restore, duplicate references, relocation and rollback. Never migrate a real user profile during tests.

**Exit when** benchmark commands and before/after results are recorded and round trips preserve content. Keep the existing format if measurements do not justify migration. Document the decision and any deferred optimization.

## 7. Integration and regression verification

Review the combined diff against the base commit. Fix integration issues and remove obsolete duplicate paths. Update architecture and contributor documentation with ownership, dependency direction, save and run lifecycles, storage compatibility and rollback instructions. Run `sh scripts/check-local.sh`, workspace-wide locked checks and tests, and available packaging and native UI checks. Exercise a temporary workspace through edit, save, reopen, switch, execute and cancel.

**Exit when** each earlier acceptance criterion has evidence or an explicit gap. Report commit range, tests, skipped platform checks, risks and recovery steps. Leave the branch ready for review. Publication and merging are separate decisions.
