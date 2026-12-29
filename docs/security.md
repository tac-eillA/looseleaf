# Security and limits

## Shared functions

Portable function files contain the complete node definitions, Lua source,
input values (including fallbacks hidden by wires), file names and embedded
images. Check them for secrets before sharing. The local library lives in
`functions.json` in the [application data directory](../SETUP.md#data-directory). It holds
up to 4,096 functions and 256 MiB in total. A portable file can contain a
128 MiB graph plus up to 128 KiB of encoded metadata.

Import opens a private draft. The file reader checks the format, graph
limits, images and wiring before the editor receives the function. Saving
requires an explicit action. Review untrusted code and data before running
a placed copy or including it in a build.

## Local execution

Opening, saving and compiling a graph do not execute custom code. **Run canvas** starts each LuaJIT function in a fresh worker process with a cleared environment and private temporary working directory. The parent passes only its definition and resolved inputs. The VM accepts text source and exposes selected base, math, string, table and bit functions. It omits file, network, OS, FFI, debug and module loading APIs. LuaJIT runs with trace compilation off so the instruction hook can interrupt loops. These restrictions and process separation do not constitute an operating-system sandbox. Review code from untrusted sources.

Each node has an 8 MiB Lua heap budget, a million-instruction limit and a three-second wall timeout. The parent can terminate the worker. Input and output tables each allow up to 64 KiB of JSON, 4,096 values and 24 nested levels. The run stops at 30 seconds or 4 MiB of cumulative results. Inputs are stored as ordinary graph data, including values temporarily overridden by wires. Results stay in memory unless copied. Agent briefs include custom source and wiring and omit local input values and runtime results.

### Public feeds

**Fetch & run** resolves two reserved values on nodes with a single unwired
input named `feed`. This applies to imported graphs too. The values
`@today/hacker-news` and `@today/arxiv-cs` request data from `hn.algolia.com`
and `rss.arxiv.org` respectively. A wire overrides the marker. Opening a graph
does not make a feed request.

The host makes fixed HTTPS requests without redirects, with an 11-second
timeout per request. Neither request includes graph data, credentials or
workspace content. The host passes up to 20 KiB of news and 40 KiB of paper
data into the existing worker limits. LuaJIT has no network access. Feed data
and results stay in memory. Treat titles and destinations as untrusted.
Article and discussion links open in the browser only when selected.

## Agent permissions

Use a trusted workspace and review each request. Ask is read-only. Each Build
message, pinned Build action and graph build requires separate authorization.
Stop keeps partial output and cannot reverse commands or edits. A detached
process can outlive cancellation, particularly on macOS.

- **Pi** runs with your user privileges and uses `--no-session`. Local via Pi
  uses a temporary provider configuration. Choose a loopback endpoint for
  on-device inference.
- **OpenCode** requires 2.5.0. Ask checks the effective permissions, rejects
  unsafe plugin grants and limits tools to read, glob, grep and list where
  available. Blocking direct reads of environment files cannot prevent search
  from returning their contents. Model discovery can use trusted global plugins.
  OpenCode can keep its own session history. Authorized Build can execute shell
  commands outside the workspace with your privileges.
- **Codex** requires a ChatGPT login. Aero strips key and endpoint
  overrides and requests read-only or workspace-write sandboxing. Proposals
  are blocked when `AGENTS.md` or `AGENTS.override.md` exists in the Codex home
  directory or its absence cannot be verified. The CLI manages credentials.
- **Claude Code** runs with `--safe-mode`, `--restricted` and session persistence
  disabled. Ask allows Read, Glob and Grep. An authorized Build also allows
  Edit, Write and Bash without per-tool confirmation. These run with your user
  privileges and have no OS sandbox. Proposals use an empty temporary
  directory with tools disabled. The CLI may supply the model, OS, date and
  working directory as context. Managed organization policies still apply.

Code generation, dictation and capture proposals run without tools in a
temporary workspace. Aero validates responses and rejects reported tool
use. See the [user guide](user-guide.md) for what each action shares.
Treat responses as untrusted. Hosted providers control their retention policies.

## Run data and project transfers

Debugging uses the same worker limits as a canvas run. Time spent paused
is excluded. Proposal tests, fixtures and function draft tests never
request external feeds. Run history is opt-in and memory-only. It stores
timings, statuses and session-specific output fingerprints for comparison.
The inspector can display input values, output values and errors. **Copy JSON**
places actual fixture inputs and expectations on the system clipboard.

Project profiles contain ordinary plain-text inputs. Keep credentials out of
profiles, graphs, test data and attachments. Local snapshots and project
backups contain saved graph data, including embedded images and Lua.
Project exports exclude profile values, settings, chats, memory, action
grants and run results. A synced folder may be visible to other users or
a cloud service. Publishing is manual. Receiving a file stages a review
and adding copies grants no build authorization.

## Data and recovery

Aero stores drafts, canvases, chat history, memory, settings and libraries in
the [private data directory](../SETUP.md#data-directory). On Unix it creates
directories with mode 0700 and files with mode 0600. Backups, exported
functions and Save As copies may contain private text, source and images.

- Managed writes use sibling temporary files and atomic replacement. A
  directory-sync warning means the replacement reached disk but durability
  is uncertain. Retry the save. Malformed files stay intact.
- Conflicting canvas and local draft revisions keep your edits in memory.
  Use **Save As** outside managed storage. A rescue copy must still match
  the current graph on disk before closing.
- Chat appends, continuations and deletions use the directory selected when
  the lock was acquired. Switching a workspace symlink during a write cannot
  redirect the transcript. A full conversation continues in a fresh chat.
  Oversized turns that cannot fit even there get a unique recovery file in
  `recovered-turns/`. Unsaved workspace memory drafts survive switching
  workspaces only while Aero is running.
- For local inference, Aero saves the endpoint and the **name** of the
  environment variable holding a key. Diagnostic redaction is best effort.
  User messages and assistant replies can contain secrets verbatim.
- The node clipboard stays in Aero memory across workspace changes until
  you copy other nodes or quit. Pasting can transfer source, literal inputs
  and attached images to the destination graph. Text fields continue to use
  the operating system clipboard.
- A collapsed frame hides cards on screen. The graph, exports, runs and
  builds still include those nodes. Region captures omit folded cards and
  incident wires. Captures render graph content only. A double tap inside a selection sends
  the crop to the chosen vision model. Dictation transcribes audio locally.
  Live hypotheses stay separate from the editable transcript. Only
  **Generate graph** sends the reviewed text to the selected graph model.
  Microphone recordings stop at three minutes. The built-in engines read
  local audio and keep one model in memory between takes. Explicit model
  downloads use HTTPS and check [size and SHA-256](../SETUP.md#offline-local-speech)
  before installation. Choosing Whisper CLI runs a separate local executable.
  Only set the CLI and model overrides to files you trust.

## Resource limits

| Resource | Limit |
| --- | --- |
| Saved graph | 128 MiB, 8,192 nodes, 16,384 wires, 4,096 images |
| Ink | 4,096 strokes, 32,768 points per stroke, 131,072 total points |
| Image | 20 MiB encoded, 40 megapixels |
| Build | 8 MiB brief, 16 attachments totalling 64 MiB including ink. OpenCode allows 10 MiB per attachment. |
| Capture | 2,400 pixels per side, 4 megapixels, 512 visible nodes, 4,096 visible wires |
| Proposal | 512 KiB, 64 nodes, 192 wires |
| Workspace | 1,024 canvases, 4,096 pinned actions, 1 MiB memory |
| Chat | 64 MiB per conversation, up to 8 MiB of events per ordinary response |

See the [verification guide](verification.md) and [RustSec audit record](rustsec-audit.md).
