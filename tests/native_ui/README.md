# Native Linux GPUI smoke regression (opt-in)

A focused end-to-end smoke test that drives an **unmodified, real `aero` binary**
through its installed Linux GPUI UI on a private Xvfb display. It checks saved
graphs, canvas persistence and the captured PNG payload.
The test resizes the window to 520 × 420 and 1000 × 720, then restores
1320 × 860 for pointer input. The canvas opens at full width. Later stages
open the 222 px sidebar and use the floating inspector beside each node.
The test also cycles through Dark, Light and System using keyboard navigation
in the More menu and checks the saved preference after each change.

It is intentionally opt-in and lives outside `cargo test`. It needs a graphical
X server and synthetic input, so it only runs when `AERO_NATIVE_UI_SMOKE=1` is set.

## Agent supervision

The separate [supervision regression](../../docs/verification.md#agent-supervision-and-releases)
requires Git, xclip, ImageMagick 7 and Tesseract. It creates a local repository
in the test sandbox. Its private fake Pi launcher writes exactly one fixture
file after approval. No live model or release service is contacted.

```sh
AERO_NATIVE_UI_SMOKE=1 python3 tests/native_ui/run_supervision.py --binary target/release/aero
```

## What it covers

The editor regression starts with a separate local draft and places the daily
reading example without fetching feeds. It starts the editor tutorial, then
uses Shift-click and Shift-drag to select cards, moves a pair together,
duplicates, deletes and pastes cards, and compares saved snapshots after
undo. It checks that only the internal named wire is copied. It groups two
sources, collapses, expands and ungroups their frame, then checks grid and
guide snapping, alignment, equal spacing and undoable auto-layout. Finally
it clicks the minimap and restores the bookmarked view after a restart.

Next, an empty profile selects Home, skips setup in a narrow window and
restarts. Command search adds Clamp to the starter graph. The test verifies
that replaying setup preserves preferences, nodes and wires and that no
prompt was sent. The remaining checks use a separate existing profile.

1. **Draw.** Clicks the pen in the floating toolbar, moves the brush shelf to
   the right, chooses Broad and draws in focus mode. Waits for autosave and
   checks for exactly one 8 px stroke, no stray toolbar ink and the correct shape,
   direction and bounds inside the later capture region.
2. **Capture marquee.** Clicks Capture in the floating toolbar and
   drags a precise region. Asserts no ink was added and no model was called.
3. **Single tap vs double tap.** One tap inside the marquee sends nothing and
   leaves the graph unchanged. A double tap opens the captured-region
   selection page and, for the ready vision model, automatically sends exactly
   **one** proposal. The selection page shows the submitted crop and proposed
   nodes/wires but does not mutate the graph until Append.
4. **Payload boundary.** Fake `AERO_PI_CLI` asserts the proposal used
   `--offline --no-session --no-tools --exclude-tools * --no-approve` with an
   empty appended system prompt, targeted the fake vision model, ran in an
   empty temporary cwd under the isolated `TMPDIR`, and received isolated
   `HOME`, `XDG_*`, `PATH`, `DISPLAY` and `XAUTHORITY`. It also asserts no
   credential-like or live-provider environment variables, exactly one valid
   model-visible PNG attachment under the isolated temporary directory, saved
   byte-for-byte by the fake CLI inside the artifacts directory, matching the
   dragged region's aspect and uniform scale within the 2400 px and 4
   megapixel bounds (and not the whole window), and no workspace path or prior
   node titles in the prompt.
5. **Append, Undo and Redo.** Clicks Append on the selection page; the saved
   graph gains the four proposed nodes and three wires while preserving the
   drawn stroke and baseline ids. Undo restores the exact baseline graph. Redo
   restores the exact appended graph. Exactly one proposal invocation exists
   across the whole run.
6. **Canvases and persistence.** Opens the rail's New canvas dialog via Add,
   cancels once with Esc (book and graph unchanged, no stale modal), then
   creates a second named canvas with a blank graph, switches between both
   canvases via the rail tabs, closes via `WM_DELETE_WINDOW` with exit 0,
   reopens the same private profile, verifies the persisted active canvas and
   saved graphs and that no stale selection re-fires, then switches back and
   closes cleanly again.
7. **Tool wheel.** Opens the wheel in focus mode, adds a note, checks the
   saved document and undoes the edit to restore the blank canvas.
8. **Daily reading plan.** Places all three cards without requesting public
   feeds. Checks the saved source markers, time budget and named wires.
   Undo, redo and undo again must restore the exact saved graphs.
9. **Function library.** Creates a three-node function inside the library,
   verifies the active canvas was untouched, places a copy with fresh node
   and wire IDs and restores the canvas with one undo.
10. **Node library.** Opens the library from the **+** menu, generates an
   addition function with the fake Pi CLI, tests the proposed code and pin
   change locally and checks the library and canvas stay unchanged until
   explicit save. Verifies the saved source and updated pin names.
   Places two independent copies and wires one output to both inputs using
   click and drag.
11. **Run canvas.** Starts with missing values, enters 4 and 6, runs the real
   LuaJIT workers and copies the second node’s output. Checks that the value
   is 20, the run leaves saved data unchanged, no additional generation
   request was made and the other canvas is unchanged.

It does not check pixel-level appearance, overview zoom capture, model picking,
Dictate, canvas rename or duplicate or delete dialogs, rejection states, real
pen input, real microphones or a real provider.

## Requirements

- Linux X11 support with `Xvfb`, `xauth`, `xdotool` and `libX11.so.6`. Missing
  commands or libX11 fail before launch with a clear message.
- Mesa **lavapipe** software Vulkan for headless rendering. If needed, set
  `AERO_NATIVE_UI_VK_ICD` to the absolute path of an existing
  `lvp_icd.x86_64.json`. A missing or rejected ICD fails at app startup.
- Python 3.7 or newer, standard library only.
- A built or installed `aero` binary. The default is `<repo>/target/debug/aero`.

The test creates a fresh private sandbox with empty `HOME`, `XDG_*` and `TMPDIR`,
an empty temporary workspace, seed-only settings selecting the fake Pi model, a
private Xvfb with its own display number and Xauthority, and absolute private
overrides for all four provider CLIs. `AERO_PI_CLI` points to the scripted
`fake_pi.py` launcher. OpenCode, Codex and Claude Code use separate fail-closed
dummy launchers that write a private invocation marker and exit nonzero.
The smoke test asserts that the marker stays empty, including during status
and model discovery. The app can resolve unset overrides outside `PATH`.
Its inherited `PATH` is the private fixture `bin` directory. Every launcher
embeds an absolute Python shebang, so no ambient tool or profile directory
is added.
It never uses the network, your real profiles, real provider CLIs,
microphone, devices or credentials.

`test_smoke_assertions.py` runs the smoke assertions against synthetic capture
records and mutates isolated fields to verify unsafe `PATH`, environment,
provider-key, missing/cross-wired provider overrides, unexpected dummy-provider
markers, tool-flag, crop-geometry/attachment states fail without launching the
app.

## Usage

From the repository root:

```sh
cargo build --locked
AERO_NATIVE_UI_SMOKE=1 python3 tests/native_ui/run_smoke.py \
  --binary target/debug/aero
```

You can pass an installed binary with `--binary` instead. On NixOS, if `xdotool`
is not on your PATH, run it inside a shell that provides it:

```sh
nix-shell -p xdotool --run \
  'AERO_NATIVE_UI_SMOKE=1 python3 tests/native_ui/run_smoke.py \
     --binary target/debug/aero --artifacts /tmp/aero-native-ui-smoke-artifacts'
```

Options:

- `--binary PATH` points to the unmodified aero binary to drive.
  `AERO_NATIVE_UI_BIN` also works.
- `--artifacts DIR` writes and retains logs, graph snapshots, the fake-Pi log
  and the received PNG in `DIR` on success too.
- `--editor-only` runs just the editor regression on a disposable draft.
- `--keep` keeps the temporary sandbox, profile and workspace on success.
- `-h`, `--help` prints usage without opting in.

## Debugger regression

The separate debugger test uses ImageMagick 7 (`magick` and `import`) and
Tesseract with English recognition data in addition to the tools above. It
checks the visible results because the debugger keeps run data in memory.
Run it against a stable release binary.

```sh
AERO_NATIVE_UI_SMOKE=1 python3 tests/native_ui/run_debugger.py \
  --binary target/release/aero --artifacts /tmp/aero-debugger-results
```

It steps a pair of wired LuaJIT nodes at 1320 × 860, resizes to 520 × 420,
finishes the run and checks for 20. A second run must stop at the breakpoint.
The test resumes it, checks the history comparison and verifies a captured
fixture offline. It also checks that the saved graph stayed unchanged and
that no provider generated anything. If a label check fails, compare the
PNG and recognized text in the artifacts directory.

## Function and project regressions

The following checks use the same opt-in, display and private environment as
the main smoke suite. Both support `--artifacts` and use disposable data.

```sh
AERO_NATIVE_UI_SMOKE=1 python3 tests/native_ui/run_functions.py --binary target/release/aero
AERO_NATIVE_UI_SMOKE=1 python3 tests/native_ui/run_projects.py --binary target/release/aero
```

The first exercises linked placement, a nested draft, review, cancellation,
update and exact undo. The second exercises snapshot recovery, profile
persistence, explicit publishing to a local fixture directory and search
across a window resize. Neither needs an account or a running sync service.

## Automation and voice regressions

Both checks use the debugger OCR tools. Automation also needs `xclip` on
the test runner’s PATH for pasting a JSON recipe on the private display.

```sh
export AERO_NATIVE_UI_SMOKE=1
python3 tests/native_ui/run_automation.py --binary target/release/aero
python3 tests/native_ui/run_voice.py --binary target/release/aero
```

Automation reads a temporary CSV, checks the Lua sandbox in a running
branch, writes one new result and verifies approval, keyboard and restart
behavior. Voice uses synthetic PCM, a fake Whisper CLI and a local playback
stub. It checks node undo, navigation and chat drafting without sending
text to a provider. Both accept `--artifacts DIR`. Compare the PNG files
and OCR output if a visible label changes.

## Failure handling

Every wait is bounded. On failure the script stops the app and Xvfb, keeps the
sandbox and artifacts, writes `failure.txt`, snapshots the current
`failure-graph.json` / `failure-canvases.json` when present, and prints the
failed stage, last observations, fake-Pi invocation kinds, artifact paths and
app stderr. On success the temporary sandbox is removed unless `--keep` is
set. Artifacts are retained only when `--artifacts DIR` or `--keep` is used.
`run-info.json` records the driven binary's SHA-256 and byte count. If builds
are running concurrently, pass a stable copy to `--binary`. Replacing the
executable while the test is running can prevent the LuaJIT worker from
starting because it launches a new process from the current executable.

The fixture is `fake_pi.py`, a scripted Pi JSONL stand-in with no network.
Inspect `fake-pi.jsonl` and `graph-after-*.json` in the artifacts directory for
the exact payload and persisted state from a run.
