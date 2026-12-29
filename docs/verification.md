# Verifying Aero

Run commands from the repository root after [setup](../SETUP.md). The
[CI workflow](../.github/workflows/ci.yml) runs on manual dispatch.

## Local checks

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
scripts/check-local.sh
python3 -m unittest discover -s tests/native_ui
```

The script checks all targets, builds the release binary and runs the locked
Rust suite. It uses the project Nix shell when available. On NixOS run
Clippy inside that shell too. Routine tests use fixture feeds and simulated
agent responses. The [RustSec record](rustsec-audit.md) documents the audit
baseline separately.

## Native Linux UI

Build with `cargo build --release --locked`. Install the
[smoke test prerequisites](../tests/native_ui/README.md) and run

```sh
AERO_NATIVE_UI_SMOKE=1 python3 tests/native_ui/run_smoke.py --binary target/release/aero
```

The runner creates a private Xvfb display, workspace and data directory.
It resizes the actual window to 520 × 420, 1000 × 720 and 1320 × 860. It
checks Shift and box selection, group movement, duplicate, paste and delete
with named wires, undo, folding, snapping, guides, alignment, distribution,
automatic layout, minimap navigation and saved views after restart. Pass
`--editor-only` for this portion. It also checks fresh setup, Home on restart,
command search and tour replay before opening an existing profile. It then
checks appearance, focus, the tool wheel, drawing and capture, canvas
persistence, reading-plan wiring, isolated function authoring, placement
and undo. A fake Pi proposes Lua and a changed output pin. The test reviews the
proposal, starts a separate sandbox test, accepts it and then saves the
definition. Real LuaJIT workers add 4 and 6,
then pass 10 to both inputs of a second node to produce 20.

### Workflow development checks

Each command creates a separate disposable workspace and Xvfb display.
The debugger check also uses ImageMagick 7 and Tesseract with English data
to read the on-screen results. See [native prerequisites](../tests/native_ui/README.md).

```sh
export AERO_NATIVE_UI_SMOKE=1
python3 tests/native_ui/run_debugger.py --binary target/release/aero
python3 tests/native_ui/run_functions.py --binary target/release/aero
python3 tests/native_ui/run_projects.py --binary target/release/aero
```

- **Debugger** steps through two LuaJIT workers at wide and narrow sizes,
  pauses at a breakpoint, compares completed runs and checks an offline fixture.
- **Functions** tests a draft, nests a pinned dependency, cancels a version
  update and applies it. Undo must restore the original graph exactly.
- **Projects** snapshots a canvas, saves a variable profile, restores a copy,
  restarts and publishes a backup containing both canvases. It searches for
  the original and selects it after resizing. The sync destination is a
  temporary local folder set in the fixture while Aero is closed.

For a manual transfer check use two disposable folders. Export a backup,
review it in the second workspace and cancel once. Import again and choose
**Add copies**. Check images, ink, wires and code, then verify both original
canvases still exist. On each OS check the native folder and file pickers.
Use **Images → Detach**, undo and verify a shared image remains on both cards.

### Automation and voice

Use a stable release build. Both scripts use the same private environment
as the debugger suite, including ImageMagick 7 and Tesseract. Automation
also needs `xclip`. The Linux tray test starts its own desktop fixtures with
`dbus-run-session`. Run the Cargo command in the project Nix shell on NixOS.

```sh
export AERO_NATIVE_UI_SMOKE=1
python3 tests/native_ui/run_automation.py --binary target/release/aero
python3 tests/native_ui/run_voice.py --binary target/release/aero
cargo test --locked --bin aero private_tray_session -- --ignored --nocapture
```

- **Automation** checks multiline editing, save, review, cancel, explicit
  approval, pause, background F9 and revocation. A disposable CSV file
  feeds two real sandboxed LuaJIT workers and a new JSON file must contain
  42. After an interrupted session the saved recipe must stay disarmed.
- **Voice** substitutes synthetic PCM and private recorder, recognizer and
  speech helper executables. It checks F8, input choice, vocabulary,
  playback via stdin, appending a description, exact undo, navigation at
  520 × 420, stopping on silence and an unsent chat draft.
- **Tray** starts a disposable watcher and notification service. It checks
  registration, the menu event and a generic failure notification. The
  regular Rust suite also covers loopback webhook authentication, file
  containment, cancellation, offline data formats, resolver and response
  policy, a fake desktop launcher and failed worker redaction.

On a physical desktop, check microphone access and device names, a local
speech model, the selected speaker, the real tray menu and notification
permissions. Use a disposable workspace and test account for separately
authorized checks of public HTTPS, RSS, GitHub and mail or browser handoff.
Review a generated .ics file before importing it. Verify on macOS and
Windows with native builds. Packaging fixtures cannot test these paths.

### Agent supervision and releases

Run the supervised build regression with Git, xclip and the same private
display and OCR prerequisites as Automation.

```sh
AERO_NATIVE_UI_SMOKE=1 python3 tests/native_ui/run_supervision.py --binary target/release/aero
```

The script uses a disposable Git repository with staged and unstaged edits.
It pins Build, restarts with a different picker model, checks Ask context,
cancels a build and approves a fresh one. A fake Pi process waits while the
test inspects live tool events, then reports 42 input tokens, 8 output tokens
and $0.125. The test reads the private clipboard to check safe log content,
inspects the branch, commit, status and both diffs, then restores one file to
its uncommitted contents. The unrelated file and index must remain unchanged.
The script opens the installed changelog without checking the network.

The locked suite also tests local model discovery and inference with a
loopback fixture, provider usage with synthetic event streams, checkpoint
limits, concurrent changes, Git filters, symlinks and failed scans. Run
`cargo test --locked --lib updates::` for the [inert release fixtures](releases.md#offline-checks).
The Linux packaging check needs `setfattr` and `getfattr` to exercise opt-in.

Before distribution, use a separate test account and installation for
authorized checks of actual provider usage, local inference through Pi,
published GitHub metadata, CDN transfer and a verified executable after
restart. Compare token counts and prices against provider records. Test
cancel and discard before a real installation. Native macOS and Windows
checks should cover Git inspection, file restore and manual update guidance.

### Additional manual checks

For manual editor checks, start the editor tutorial in Help and follow the
prompts. Try a frame header drag and a bulk title prefix at wide and narrow
sizes. Undo each change. In **Edit shortcuts**, try assigning the Build key,
confirm the conflict and assign an unused key to Align left. Restart, test
the new binding, then restore defaults. Check that a text field still owns
typing and clipboard shortcuts. A folded card should be absent from captures.

Also check these paths manually with disposable data.

1. Open a copy of an existing saved project. Check named pins, saved inputs,
   images and ink after editing, saving and reopening.
2. At narrow and wide sizes, check the toolbars, inspector, chat and model
   picker. Open **Review build** and cancel. No build should start. Verify
   that another Build requests a fresh authorization.
3. Export a function, inspect the JSON and import it into a draft. Cancel
   before saving and confirm that the canvas and library are unchanged.
   Save under a new name, place two copies, change one and undo.
4. Run the daily reader with network access. Check the date, link targets
   and total minutes, change the budget and rerun. A wire to a feed input
   should supply the data locally.
5. Test pressure and eraser behavior with real tablet hardware, microphone
   permissions with a physical device and native dialogs on each target OS.

## Optional integration tests

Use the specific filters below. Some ignored tests access the network or
write to the user’s data directory. Tests with environment switches can
return early when those switches are missing.

```sh
# Public HTTPS requests to Hacker News and arXiv
cargo test --locked --bin aero live_public_feeds -- --ignored --nocapture

# Installed Pi and OpenCode CLIs with isolated profiles and loopback model fixtures
AERO_PI_E2E=1 cargo test --locked --test pi_graph --test canvas_workflow --test proposal_flow -- --ignored --nocapture
AERO_OPENCODE_E2E=1 cargo test --locked --lib agent::opencode::tests::real_cli_e2e::real_opencode_isolated_policy_regression -- --ignored --nocapture

# Installed argument parsers only, with empty profiles and --help
AERO_CODEX_E2E=1 AERO_CLAUDE_E2E=1 cargo test --locked --lib accepts_each_command_plan_offline -- --ignored --nocapture

# Installed native Parakeet model with a spoken English 16 kHz mono PCM16 WAV
AERO_NATIVE_SPEECH_WAV=/absolute/path/to/speech.wav cargo test --locked --lib native_model_recognizes_local_speech -- --ignored --nocapture

# Local Whisper CLI model and synthetic speech, with a fake Pi
AERO_SPEECH_GRAPH_E2E=1 nix-shell --run 'cargo test --locked --test speech_graph -- --ignored --nocapture'

# Set DISPLAY to a private Xvfb server first
AERO_TABLET_X11_LIVE_TEST=1 cargo test --locked live_x11_hook_installs_refcounts_and_tears_down_immediately -- --nocapture
```

Pi and OpenCode tests resolve the executables from absolute PATH entries or
the [CLI overrides](../SETUP.md#coding-agents). OpenCode requires 2.5.0.
Use the outer test above to isolate its child process.

The native test exercises batch recognition and Parakeet live updates.
Set `AERO_TEST_STT_CPU=1` to force CPU or `AERO_TEST_GGUF_WHISPER=1` for
native Whisper batch recognition. Set `AERO_TEST_INSTALL_SPEECH=1` only
when you want to download the selected model into app data. For UI checks,
open Dictate without a graph model, start a take and edit the transcript
while the preview updates. Stop and confirm both the edits and speech
remain. Cancel a second take and check that no preview text was inserted.
Check both a wide window and 520 × 420. Choosing a graph model must return
to the editor without running a proposal.

The Whisper CLI speech test needs
a provisioned model or `AERO_WHISPER_MODEL`. The separate ignored
`provision_real_default_model` test downloads about 574 MB into app data.

## Packaging

```sh
sh scripts/check-linux-packaging.sh target/release/aero
bash scripts/test-package-macos.sh
pwsh -NoProfile -NonInteractive -File tests/package-windows.Tests.ps1
```

The Linux test stages an install and removal and checks bundled notices.
The other suites use fixtures. Check the actual app bundle, signature,
shader loading, optional speech helpers and executable on each native OS
using the [packaging guide](../packaging/README.md).
