# Graph changes and read-only views

The editor owns the live graph. Every committed `EditorEvent::Changed` reaches the same document edit, autosave and pending-preview invalidation path. The change kind governs only reuse of a completed Build brief. Document revisions, editor identity, saved snapshots and full graph comparisons still guard persistence, transitions, proposals and approval. Replacing the editor drops the cache. No revision, projection or cache entry is serialized.

## Which changes affect a brief?

- Drag, cancel, nudge and arrange change positions. Without ink the brief orders nodes by dependencies and breaks ties by creation order. With ink it also prints world and sketch coordinates, so moving a node changes the brief.
- Frames, collapse and bookmarks are saved and undoable. They don't enter the brief. Batch operations, undo and redo compare the snapshots in both directions through `Graph::brief_inputs`.
- Text, instructions, nodes, ports, dependencies, blueprint edits, input values, links, image attachment and removal, and ink edits invalidate conservatively. Ink includes erase, clear and removal of a capture marquee. Pasting, importing a function and applying a proposal can change several inputs at once. Unknown changes use `GraphChange::Inputs`.
- Pan, zoom, selection, hover and uncommitted ink previews are transient. Saving a bookmark explicitly changes the document.

## Consumers

| Consumer | Inputs and scope |
| --- | --- |
| Build preview in `app/graph_tab.rs` | The worker validates the graph and compares ordered nodes, edges, image references and stored image data, instruction and drawing. Ink shares a copy-on-write allocation across snapshots. Separate ink allocations conservatively miss. The worker rechecks image budgets and prepares attachments and thumbnails on every request. |
| Saved actions in `crates/workflow/src/lib.rs` | The whole canvas or one Function and its incoming prerequisites, in stable order. Selected titles, bodies, definitions, named wires, ordered images, template values and Ask/Build access shape the result. Only whole-canvas scope includes the instruction and drawing. No Build brief is reused. |
| Lua in `execution.rs` | Scope, executable definitions, dependency order, named wires, fallback literals, variables and feed permissions. Node runs and resume can use earlier results. Breakpoints and stepping affect scheduling. Canvas coordinates and ink do not supply Lua inputs. |
| Agent context | Chat renders guidance, memory, conversation history and the user prompt. Build uses guidance, memory, the brief and extra instructions. Actions prefix their prepared prompt with guidance and memory. Build and actions use no prior chat history. Attachments travel separately. No request, permission or approval is cached. |
| Capture and proposals | Rasterization uses the region and scale, visible cards and their positions, folded frames, wires, text, pin geometry, image previews and ink. Proposal placement uses card positions, kinds and ink bounds. Acceptance still compares the full base document. |

The one-entry cache retains a worker snapshot and compiled brief. Image bytes and stroke vectors share storage with graph clones. The cache trades retained text and any rendered sketch for fewer compilations. It moves into the single worker and returns only on a successful, current preview. A cancellation, stale completion or failure can cause another compilation.

The regression test `brief_cache_reuses_layout_edits_but_preserves_order_images_and_ink` counts one compiler call across three preview requests and compares the results to fresh compilation. It then changes dependency order, image references, ink, positions with ink and the instruction. This measures calls, not elapsed time.
