# Set up Aero

[Linux](#linux) · [macOS](#macos) · [Windows](#windows-msvc) · [Agents](#coding-agents) · [Dictation](#offline-local-speech)

## Requirements

Install current stable Rust and Cargo. Aero uses Rust 2024 and builds its
bundled LuaJIT through Cargo. Python 3 is needed for the native UI tests.

Commands below run from the repository root. After installing the platform
dependencies, start the app with `cargo run --locked`. To create a release
binary, run `cargo build --release --locked` before the platform packaging
command. The [packaging guide](packaging/README.md) covers signing, staging,
installation paths and optional speech files.

### Linux

On x86-64 Linux, the [Nix shell](shell.nix) supplies Clang,
native libraries and Whisper. Install Rust separately and run

```sh
nix-shell --run 'cargo run --locked'
```

On Debian or Ubuntu without Nix, install the build packages below.

```sh
sudo apt-get update
sudo apt-get install -y --no-install-recommends \
  build-essential python3 pkg-config cmake clang perl \
  libfreetype-dev libxkbcommon-dev libxkbcommon-x11-dev \
  libxcb1-dev libxcb-xkb-dev
```

Run `scripts/install-desktop.sh` to install a release build for the current
user, or `scripts/uninstall-desktop.sh` to remove it. Keep `~/.local/bin` on
`PATH`. The installer does not retain Nix store dependencies. If you install
a Nix-built binary, keep its store paths alive across garbage collection.

### Runtime on Linux (Wayland or X11)

Launch from a Wayland or X11 desktop session. GPUI needs a Vulkan driver,
fontconfig, a sans-serif font and the xkbcommon libraries, including the X11
backend on Wayland. Native file dialogs need a D-Bus session and an XDG
desktop portal. For a typical Debian or Ubuntu desktop, install the following
and choose the portal backend and Vulkan driver for your system.

```sh
sudo apt-get install -y \
  libfreetype6 libfontconfig1 fonts-dejavu-core \
  libxkbcommon0 libxkbcommon-x11-0 libxcb1 libxcb-xkb1 \
  libwayland-client0 libvulkan1 mesa-vulkan-drivers \
  xdg-desktop-portal xdg-desktop-portal-gtk
```

If the renderer fails to start, check `vulkaninfo --summary` from
`vulkan-tools`. Mesa’s lavapipe provides a software fallback.

### macOS

Target **macOS 15 or later**. Install full Xcode and launch it once to install
the components. GPUI compiles Metal shaders during the build. Check the
selected Xcode installation and set the deployment target in your build shell.

```sh
xcodebuild -version
xcrun --find metal
xcrun --find metallib
export MACOSX_DEPLOYMENT_TARGET=15.0
```

Run `scripts/package-macos.sh` after the release build to create
`dist/aero.app`. The default signature is ad hoc. The script skips
notarization.

### Windows (MSVC)

Install the Visual Studio 2022 Build Tools with **Desktop development with C++**,
the Windows 11 SDK and CMake. Use the Rust `stable-x86_64-pc-windows-msvc`
toolchain. Install NASM or set `AWS_LC_SYS_PREBUILT_NASM=1`.

The Windows SDK supplies `rc.exe` for the application manifest and `fxc.exe`
for release shaders. If the build cannot find the latter, point `GPUI_FXC_PATH`
at the full path to the SDK’s `x64\fxc.exe`. After the release build, package
the app in PowerShell.

```powershell
powershell -ExecutionPolicy Bypass -File scripts\package-windows.ps1
```

Extract the portable zip from `dist` and run `aero.exe`. The target
PC needs Direct3D 11 and the [Microsoft Visual C++ 2015–2022 Redistributable
(x64)](https://aka.ms/vs/17/release/vc_redist.x64.exe). The package is unsigned
and does not install the runtime.

## Coding agents

Drawing, editing and local LuaJIT runs work offline. The daily reading plan
needs internet access for its two public feeds. To use Chat or generate
a proposal, install one of the following CLIs. Aero uses the environment
of the desktop process. If a terminal can find a CLI and the launcher cannot,
start the app from that terminal or set the corresponding absolute executable
path in the launcher’s environment.

| Harness | Set up and check | Path override |
| --- | --- | --- |
| Codex | Run `codex login` using a ChatGPT subscription. The sole status line from `codex login status` must be `Logged in using ChatGPT`. API-key logins are rejected. | `AERO_CODEX_CLI` |
| Pi | Install with `npm install -g @earendil-works/pi-coding-agent`, configure your provider and run `pi --list-models`. Pi 1.10.0 was tested with a local model fixture. | `AERO_PI_CLI` |
| OpenCode | Install **2.5.0** and run `opencode auth login`. Aero checks `opencode --version` and refuses other versions. | `AERO_OPENCODE_CLI` |
| Claude Code | Install the [Claude Code CLI](https://code.claude.com/docs/en/cli-reference) with `--safe-mode` and `--restricted` support. Run `claude auth login`, then `claude auth status`. | `AERO_CLAUDE_CLI` |

Use the model picker under **More** to choose a source, refresh the list and
apply a model. For **Local via Pi**, install Pi and start an OpenAI-compatible
server. Enter the API base including `/v1`, such as
`http://127.0.0.1:11434/v1`. If authentication is required, enter the **name**
of a non-empty environment variable visible to the app. Leave it blank for
an unauthenticated server. Never paste an API key into this field.

For sketches and image attachments, pick a specific vision-capable model.
Read the [provider boundaries](docs/user-guide.md#defaults-model-routes-and-provider-boundaries)
before sending workspace content.

## Offline local speech

You can type into **Dictate** without installing speech tools. For audio,
install `whisper-cli` from whisper.cpp and a local model. The speech engine
runs locally. Choosing **Generate graph** sends the reviewed text to your
selected model.

- **Linux** uses the first available recorder on `PATH` from `pw-record`
  (PipeWire), `parec` (PulseAudio) or `arecord` (ALSA). Install at least one
  and select a default microphone.
- **macOS** uses CoreAudio. Allow microphone access in **System Settings →
  Privacy & Security → Microphone** and restart the app if needed.
- **Windows** uses WASAPI. Turn on desktop microphone access under
  **Settings → Privacy & security → Microphone**.
- **Imported audio** must be a 16 kHz mono 16-bit PCM WAV. Convert another
  format with `ffmpeg -i input -ar 16000 -ac 1 -c:a pcm_s16le output.wav`.

### Whisper executable and model

Set `AERO_WHISPER_CLI` to the executable path to override discovery. Otherwise
Aero looks in the package, the Nix build path, `PATH` and Nix profile
or store locations. The [packaging guide](packaging/README.md) describes how
to bundle the helper, libraries and optional model on macOS and Windows.

The default **Whisper large-v3-turbo Q5_0** model is
`ggml-large-v3-turbo-q5_0.bin`. Start the download from Dictate or copy it to
the `models` folder in your [data directory](#data-directory) for offline use.
The download checks the exact size of 574,041,195 bytes and SHA-256 digest
`394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2`.
Set `AERO_WHISPER_MODEL` to a readable local model file to skip the download
and reuse an existing model.

## Data directory

| Platform | Location |
| --- | --- |
| Linux | `$XDG_DATA_HOME/aero` or `~/.local/share/aero` |
| macOS | `~/Library/Application Support/aero` |
| Windows | `%LOCALAPPDATA%\aero` |

Aero retains existing settings, chat history, workspace memory, canvases,
node templates, the local draft and speech models here. Multi-node functions
use a separate `functions.json` library. Back up the directory before moving it.

For build details, see the [GPUI](vendor/gpui/README.aero.md) and
[xattr](vendor/xattr/README.aero.md) patch notes, [third-party notices](packaging/THIRD_PARTY_NOTICES.txt)
and [verification guide](docs/verification.md).
