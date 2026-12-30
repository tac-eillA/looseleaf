# Godot prototype performance and target checks

## Reproduce the canvas benchmark

Use Python 3.11+, Godot 4.7 and an already staged native extension with imported icons in `frontends/godot`. Run from the repository root with `GODOT` set to an absolute engine path or with `godot4` or `godot` on PATH.

```sh
python3 frontends/bench/profile.py --runs 9
python3 frontends/bench/profile.py --nodes 8192 --points 131072 --runs 1
```

The runner copies the project settings, canvas, extension, icons and import cache into a temporary project. It redirects home, XDG and temporary directories there, removes display variables, and runs a headless SceneTree script. There is no main scene, workflow executable or user document in the copy. The only bridge commands are open on generated schema-v1 JSON and move. Each case gets a fresh process. A failed move, mismatched graph counts, script error or missing draw callback fails the run.

Each square grid of notes is tested alone, with a dependency chain, and with the chain plus pressure-varying ink in 128-point strokes spread across the grid. Each iteration moves the first note one unit between positions, redraws at 1× from the top left, tests misses outside the graph and fits the entire drawing. The viewport is 1320 × 860. The first iteration warms caches and is discarded. The first JSON line identifies the staged library and canvas by SHA-256. Subsequent lines give a single open time and pairs of nearest-rank median and p95 in microseconds. With nine repetitions p95 is the maximum. Use more repetitions for tail estimates.

## Linux baseline

[Raw results](bench/linux.jsonl) from Godot 4.7.2 headless on Linux x86-64, Ryzen AI 9 HX 370, staged development library, nine measured moves per case. These are medians in milliseconds. The last two columns time the canvas draw callback, including CPU draw submission. They exclude GPU rendering, frame scheduling and presentation. Edit includes the Rust command, snapshot, JSON parsing and canvas set_graph. It excludes draw, sidebar and other application callbacks. Each column is summarized independently.

| Notes | Wires | Ink points | Move | Snapshot | Parse | Set graph | Edit total | Draw 1× | Draw fitted |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 100 | 99 | 0 | 0.1 | 1.7 | 0.6 | 0.4 | 2.7 | 6.6 | 6.8 |
| 1,000 | 0 | 0 | 0.2 | 11.7 | 4.0 | 2.6 | 18.7 | 7.0 | 13.6 |
| 1,000 | 999 | 0 | 0.2 | 17.9 | 6.4 | 4.8 | 30.2 | 17.1 | 23.6 |
| 1,000 | 999 | 65,536 | 0.5 | 70.6 | 20.7 | 10.6 | 103.6 | 143.7 | 155.3 |
| 4,000 | 0 | 0 | 0.4 | 48.7 | 16.7 | 10.6 | 75.9 | 11.3 | 46.7 |
| 4,000 | 3,999 | 0 | 0.5 | 70.2 | 24.5 | 18.1 | 113.2 | 50.8 | 82.0 |
| 4,000 | 3,999 | 65,536 | 1.2 | 124.3 | 37.5 | 24.7 | 187.8 | 175.8 | 210.2 |

The separate one-iteration boundary check opened and moved a note with 8,192 notes, 8,191 wires and 131,072 points. Use that case for correctness. The measured development build and headless renderer cannot establish release FPS or mobile performance. Recheck the same fixtures with optimized binaries and capture real frame times separately before setting performance budgets.

### Follow-up after viewport culling

A [second run](bench/linux-culling.jsonl) used the same staged library and a newer canvas with stroke and Bézier bounds checks, frame support and selection changes. With 4,000 notes, 3,999 wires and 65,536 ink points, median 1× draw fell from **175.8 to 37.8 ms**. The same case without ink fell from 50.8 to 34.9 ms. This comparison includes all concurrent canvas changes. It cannot isolate the contribution of each change.

The fitted ink case still took 215.0 ms to draw. Full edit refresh took 200.5 ms, including 122.9 ms for snapshot and 31.8 ms for set_graph, which now recomputes stroke bounds. The harness deliberately exercises a single move directly through the bridge. It excludes selection gestures and the navigation overlay.

### Integrated move path

The desktop controller now updates shared card coordinates after a successful Rust move or multi-card move. Undo, redo and structural edits still reload the graph. The benchmark above deliberately measures the cost of a full refresh.

A separate headless integration check loaded the same 4,000-card ink fixture in the main scene and alternated the first card between x positions 1 and 2 at y = 42. After one warm-up, the median of nine move calls was **1.12 ms**. Taking a fresh snapshot, parsing it, checking the moved node against both views and rebuilding the canvas took an additional **185.14 ms** per iteration at the median. These timings exclude rendering and disk autosave. The smoke test exercises shared coordinates and history on a smaller graph.

### Implementation priorities

1. **Reuse ink bounds.** The newer canvas already rejects offscreen strokes. Avoid rebuilding the bounds for unchanged ink and reuse them for fit and erase. An erase miss took 11.1 ms. For fit, where culling cannot help much, cache pressure-aware geometry or simplify in screen space while preserving original points for saving.
2. **Cache wire geometry.** Adding 3,999 wires still costs about 23 ms per 1× redraw on the newer canvas. Keep the bounds check including both Bézier control points. Checking endpoints alone loses crossings. Cache curves by endpoint geometry and reduce samples when zoomed out. Consider a spatial index for hover once drawing is cheaper. A card miss in the largest nine-run ink case took 6 ms.

## Offline build checks

```sh
python3 frontends/bench/preflight.py linux
python3 frontends/bench/preflight.py linux --build
python3 frontends/bench/preflight.py android ios web
```

With no arguments the probe checks every listed target. It checks Rust standard library files, locked offline Cargo dependency resolution and exact keys in the current GDExtension descriptor. Missing requirements produce exit 1. SDK hints, make and export preset presence are informational. A passing probe alone does not verify a linker, binary architecture, export templates or packaging. With explicit targets, `--build` also attempts a debug build in a disposable Cargo target directory, including the desktop helper on desktop targets. Nothing is staged or launched. Use a configured toolchain with cached dependencies and a host C compiler. The vendored LuaJIT Unix build invokes make.

| Target | Observed on the Linux host | Next verification |
|---|---|---|
| Linux x86-64 | Rust std, offline tree and descriptor present. Clean offline debug build of library and helper passed with GNU make on PATH. The separately staged .so loaded in all benchmark processes. | Verify exported helper path and executable permissions in a packaged build. |
| Linux ARM64 | Offline tree resolved, Rust std absent. Both Linux selectors point to the same .so. | Stage separate per-architecture builds or give each ABI a distinct path. |
| macOS ARM64 | Offline tree resolved, Rust std and xcrun absent. Generic macos selector names a dylib. | Build on macOS and check the dylib and helper slices and signing together. |
| Windows x64 MSVC | DLL mapping exists. Rust std absent and winx 0.36.5 missing from the offline cache. | Repeat with cached Windows dependencies and MSVC, including the .exe helper. |
| Android ARM64 | Offline tree resolved. No Rust std, android.arm64 mapping or confirmed NDK via environment. | Configure NDK compiler and linker, build the library, map the ABI and inspect an exported package. |
| iOS ARM64 | Offline tree resolved. No Rust std, ios mapping or xcrun. | Validate library linkage and registration in an Xcode export on macOS, then test device and simulator separately. |
| Web Emscripten | Offline tree resolved. No Rust std, web mapping or emcc. | The locked godot 0.5.6 source rejects wasm without experimental-wasm and rejects non-Emscripten wasm. Resolve native dependencies before attempting export. |

No export_presets.cfg was present during the check. Missing local SDKs and offline cache entries are host observations. No cross-target binaries or signed packages were tested.

### Smallest useful mobile build

Start with editing, ink, undo, save and reopen. Keep [the domain crate](../crates/domain/Cargo.toml) and make desktop capabilities optional in [the bridge](godot-bridge/Cargo.toml). Exclude the corresponding registrations and GDScript references together. Check that an editor-only Cargo tree drops both agents and LuaJIT. Then exercise touch selection, pinch, stylus pressure, safe areas, suspend/resume and app-private file round trips before adding document import/export.

- [The library](godot-bridge/src/library.rs) imports runtime templates and the bridge validates source. Gating only the Run button leaves [runtime](../crates/runtime/Cargo.toml) and vendored LuaJIT in the build. Separate template data from execution or gate those commands too. All three mobile/web dependency trees resolved mlua 0.11.6 and luajit-src 210.6.6+707c12b. Resolution says nothing about cross-compiling their native code.
- [Workflow launch](godot-bridge/src/run.rs) looks up a physical executable under res://bin and spawns it. [The worker](../crates/runtime/src/execution/worker.rs) starts a new process for evaluation. Even desktop exports need a separately accessible executable. Keep execution unavailable on platforms without a verified isolation mechanism. Running arbitrary Lua on the UI thread would lose the process boundary.
- [Chat](godot-bridge/src/ask.rs) uses local providers, trusted workspace paths and Git supervision. Keep this desktop-only until there is a platform-specific model for workspace access and provider execution. Test an editor-only build without provider discovery, helper binaries or network access.
