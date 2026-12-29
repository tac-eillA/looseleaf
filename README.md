# aero

Connect and run reusable functions on a canvas, or turn a visual plan into a brief for your coding agent. aero is a native Rust desktop app for Linux, macOS, and Windows.

![The Linkboard starter graph in aero’s resizable editor](docs/workspace.png)

## Quick start

Install the [prerequisites for your platform](SETUP.md#requirements), then run this from the repository root.

```sh
cargo run --locked
```

With Nix, run `nix-shell --run 'cargo run --locked'`.

You can edit graphs, sketch, and export drafts without an account or a model. To run an agent, [configure Pi, OpenCode v2.5.0, or Codex](SETUP.md#agent-cli-prerequisites-pi-opencode-codex). Pi can also connect to a local model server.

## Try the starter graph

1. **Choose a trusted folder** and select a model.
2. **Edit Linkboard**, the sample URL shortener. Open **Slug generation** and describe how short links should look. Follow the wire to **Link registry** to see what depends on it.
3. **Click Build graph** to review the full prompt. Cancel to keep editing, or choose **Authorize & build** to let the agent make changes in your workspace.

For read-only questions, use **Ask** in Chat. Each **Build** requires fresh approval.

## Create a reusable node

Choose **Library → New node** on the canvas. Describe what the function should do, name its inputs and outputs, then choose **Generate code**. Review the LuaJIT source and choose **Save to library**. Open the saved node and choose **Add to canvas** to place a copy.

For a quick offline run, choose **Library → Clamp value → Add to canvas**, then **Run canvas**. The example limits 15 to the range 1 through 10 and returns `result = 10` and `changed = true`. Select the card to change its inputs.

Drag an output to another node’s input, then run again. Values appear on both ends of the wire. In the example below, the first node adds 4 and 6. Both inputs of the second node receive 10 and its output is 20. [Learn how canvas execution works](docs/user-guide.md#run-a-canvas).

![Two LuaJIT functions passing a total of 10 through two wires and returning 20](docs/canvas-run.png)

## Documentation

- [User guide](docs/user-guide.md) · [Illustrated walkthrough (PDF)](docs/design.pdf)
- [Setup and local dictation](SETUP.md) · [Desktop packaging](packaging/README.md)
- [Testing](docs/verification.md) · [Security and performance](docs/security-performance.md) · [Third-party notices](packaging/THIRD_PARTY_NOTICES.txt)
