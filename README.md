# Looseleaf

Looseleaf is a desktop canvas for working through an idea, on your own or
with an agent. Sketch a seating plan, collect research, or put a diagram
next to the code it describes. You can draw, take notes, and run local
workflows offline without an account.

> Looseleaf is an experiment in testing AI models. Please don’t use it for
> work you depend on.

![Looseleaf combining Hacker News stories and arXiv papers into an hour of reading](assets/canvas.png)

## Run from source

Install stable Rust and the build tools for your platform, then run this
from the project folder.

```sh
cargo run --locked
```

<details>
<summary>Platform setup</summary>

**NixOS** — With Rust installed, use `nix-shell --run 'cargo run --locked'`
to load the native dependencies.

**Debian / Ubuntu** — Use a desktop session with a Vulkan driver. Install
the build dependencies with

```sh
sudo apt install build-essential pkg-config cmake clang perl libvulkan-dev glslc \
  libfreetype-dev libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev libxcb-xkb-dev
```

**macOS 15+** — Install Xcode with the Metal toolchain and CMake. Run
`export MACOSX_DEPLOYMENT_TARGET=15.0` in your build shell.

**Windows x64** — Install the Rust MSVC toolchain, Visual Studio 2022 C++
Build Tools, the Windows 11 SDK, CMake, and NASM.

</details>

## Start a canvas

Press **B** to draw, **V** to select, and **Space** to open the tool wheel.
**Ctrl/Cmd+K** finds commands. Press **F1** and choose **Start tutorial**
for a guided tour.

To try the example above, open **+ → Library**, find **Daily reading plan**,
and choose **Add to canvas**. **Fetch & run** loads both public feeds.
Change the minutes and run it again to fit your schedule.

## Work with an agent

Install and sign in to Codex, Claude Code, Pi, or OpenCode 2.5.0. Open a
trusted folder, choose a model under **More**, then open **Chat**.

Use **Ask** for read-only questions. A **Build** can run commands and edit
files. Review the context sent to your provider and approve each build
individually.

Looseleaf saves your work locally. Use **Project tools** to back up your
canvases. If you used Aero, Looseleaf opens your existing profile in place
unless a separate Looseleaf profile already exists.
