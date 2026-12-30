# Looseleaf

Looseleaf is a desktop canvas for working through an idea, on your own or
with an agent. Sketch a seating plan, collect research, or put a diagram
next to the code it describes. You can draw, take notes, and run local
workflows offline without an account.

> Looseleaf is an experiment in testing AI models. Please don’t use it for
> work you depend on.

![The Learn a topic canvas with a solar panel sketch, editable notes, and seven connected research nodes](assets/canvas.png)

See the [Godot canvas prototype](frontends/README.md) to try the same graph format in a separate frontend.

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

## Run the checks

Run `sh scripts/check-local.sh` for the locked Rust checks, release build,
tests and display-free UI assertions. The assertions use Python 3 with
Pillow (`python3-pil` on Ubuntu, included in the Nix shell). Select
**Run the Linux desktop suites** when dispatching CI to exercise the
seven native UI runners and X11 hook on private virtual displays.

To measure Graph and Chat switching and node dragging on Linux, run
`python3 tests/native_ui/bench_interaction.py target/debug/looseleaf` after
building. It uses a private Xvfb display and requires Pillow, xauth, xdotool,
libX11 and Mesa lavapipe. Compare medians on the same idle machine.

The opt-in speech tests use a 16 kHz mono PCM16 WAV of the note-taking
phrase in [the speech-to-graph test](tests/speech_graph.rs). Set
`LOOSELEAF_NATIVE_SPEECH_WAV` for a local GGUF model or
`LOOSELEAF_STT_TEST_WAV` for the Whisper CLI test.

## Start a canvas

Press **B** to draw, **V** to select, and **Space** to open the tool wheel.
**Ctrl/Cmd+K** finds commands. Press **F1** and choose **Start tutorial**
for a guided tour.

![The tool wheel open on the solar notebook with pen, eraser, capture, fit, note, and select tools](assets/tool-wheel.png)

### Learn a topic

Open **+ → Library** and choose **Learn a topic**.

![The Library showing four starter workflows and the Basic nodes section](assets/library.png)

Choose **Run canvas** to try the solar example offline.
Open the cited sources from the brief, edit the notes, and use
**B** to extend the sketch or **E** to erase a stroke. The drawing stays on
your canvas when you change topics.

![The offline solar learning brief with numbered citations and review questions](assets/learning-brief.png)

For live research, select **Enter topic**, enter a few keywords in **topic**,
and choose **Live search** under **mode**. **Search & run** sends that topic
to Wikipedia, Crossref and DataCite. The brief collects source excerpts and
links. For a synthesis, **Draft in Ask** prepares a message in an empty Chat
composer for you to review and send.

**Clean up a list** and **Reading time estimator** also run offline. Select
their first node to replace the sample text and run again.

### Try the Daily reading plan

Open **+ → Library** and choose **Daily reading plan**.

Choose **Fetch & run** to load stories from Hacker News and papers from arXiv.
Change the minutes and run it again to fit your schedule.

## Work with an agent

Install and sign in to Codex, Claude Code, Pi, or OpenCode 2.5.0 or newer. Open a
trusted folder, choose a model under **More**, then open **Chat**.

Use **Ask** for read-only questions. A **Build** can run commands and edit
files. Review the context sent to your provider and approve each build
individually.

Looseleaf saves your work locally. Use **Project tools** to back up your
canvases. If you used Aero, Looseleaf opens your existing profile in place
unless a separate Looseleaf profile already exists.

## License

Looseleaf is licensed under the [MIT License](LICENSE).

Third-party code and assets retain their own licenses. See the
[third-party notices](packaging/THIRD_PARTY_NOTICES.txt) for details.
