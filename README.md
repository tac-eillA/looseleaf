# Aero

NOTE THIS IS SLOP NOONE SHOULD BE USING THIS AND IS PURELY A TEST OF MODELS

Aero is an experimental Rust and GPUI desktop canvas. Connect LuaJIT functions,
sketch a workflow or review a coding agent’s instructions before it edits a
project. The canvas and local execution work without an account.

![Aero showing two completed public feeds wired into a 60-minute reading plan](docs/canvas.png)

## Try it

Install the [platform dependencies](SETUP.md) and run `cargo run --locked`.
On NixOS with Rust installed, use `nix-shell --run 'cargo run --locked'`.
The [first-run tour](docs/user-guide.md#first-launch-and-home) works offline.
Press `Ctrl/Cmd+K` to find commands or nodes and `F1` for shortcuts.

- **Run offline.** Choose **+ → Library → Clamp value → Add to canvas** and
  run the canvas. Change the input from 15 to 7 and run again to see the
  output change from 10 to 7.
- **[Debug a workflow](docs/user-guide.md#debug-and-test-a-workflow).**
  Select an executable card and open **Debug & test** below the outputs.
  Run one branch, step through nodes or capture a fixture for offline tests.
- **[Manage a project](docs/user-guide.md#project-tools).** Open **Home →
  Project tools** to save a snapshot, restore a copy or switch input profiles.
- **[Automate a task](docs/user-guide.md#automation).** Open a workspace,
  search for **Automation** and review the offline CSV example. Use a LuaJIT
  branch to transform data before writing a new file or calling an integration.
- **Plan an hour of reading.** Add **Daily reading plan** from the library.
  **Fetch & run** reads Hacker News and arXiv, then ranks papers locally.
  Edit the planner’s minutes to change the schedule.
- **[Organize a canvas](docs/user-guide.md#organize-a-canvas).** Shift-drag
  around cards, press `Ctrl/Cmd+G` to group them and `H` to fold the frame.
  Press `M` to navigate with the minimap.
- **Reuse a workflow.** Select its last node and choose **+ → Library →
  Functions → From selection**. Edit the group in its own draft. Save it
  for other projects, link a revision or export a portable JSON file.
- **Dictate locally.** Open **More → Dictate** for live English previews
  with Parakeet or multilingual speech recognition with Whisper. Review
  the transcript before choosing **Generate graph**.
- **Work with an agent.** Open a trusted folder, select a model under
  **More** and use **Chat** for read-only questions. Each Build needs
  separate authorization. Review the [permissions](docs/security.md#agent-permissions)
  before allowing commands or file edits. Use [Agent tasks](docs/user-guide.md#supervise-an-agent)
  to see tool events and usage, then review individual files under
  **Git and checkpoints**.

Press `F` to focus on the canvas, `Space` for the tool wheel and `0` to fit
the graph. The [user guide](docs/user-guide.md) covers wiring, functions,
capture, dictation, pinned actions and recovery.

## Development

- [Setup, coding agents and offline speech](SETUP.md)
- [Checks and native UI tests](docs/verification.md)
- [Release notes and verified desktop updates](docs/releases.md)
- [Development roadmap](docs/roadmap.md)
- [Security, storage and execution limits](docs/security.md)
- [Packaging](packaging/README.md) and [third-party notices](packaging/THIRD_PARTY_NOTICES.txt)
- [GPUI](vendor/gpui/README.aero.md) and [xattr](vendor/xattr/README.aero.md) patches
