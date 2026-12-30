# Graph persistence measurements

From the repository Nix shell, run

```sh
export CARGO_BUILD_JOBS=6 CMAKE_BUILD_PARALLEL_LEVEL=4 TMPDIR=/tmp
cargo run --release --locked -p looseleaf-storage --example graph_save
```

The example creates a temporary profile and workspace per row. It never opens
the default store. Each row seeds an existing canvas, warms up once, then
reports independent medians of 11 alternating saves and immediate reopens.
Every iteration checks the file length and compares the entire reopened graph
with the source. Keep the filesystem and build profile fixed when comparing.

- Small uses the starter graph with short titles.
- Image adds two seeded 1024 × 1024 RGB noise PNGs, each referenced twice.
  Image IDs are fresh UUIDs with fixed encoded length.
- Ink adds 100 strokes of 1,000 pressure samples each.
- Full switches all titles and replaces the PNGs or shifts every stroke.
  Edit switches a single character in one title with all other data unchanged.
  Both exercise the same full-file writer. Fixture creation and editing happen
  outside the timer.

Snapshot measures the editor-style graph clone. Serialization includes validation,
size accounting, encoding and the newline. Save spans both stages through
`CanvasGraph::commit`, including revision and membership checks, sync, atomic
replacement and byte verification. It excludes UI debounce and task scheduling.
Load measures `open_canvas_graph` including lock, revision, parsing and validation
with a warm filesystem cache. Bytes count the primary JSON payload written to
the replacement file, excluding filesystem metadata and device write amplification.
Optional rolling recovery is off by default.

## Results

Linux x86-64, Ryzen AI Max+ 395, ext4 under /tmp, release builds in the Nix
shell. Each cell shows before → after, taking the median of three runs per
binary, alternating baseline then updated. To reproduce the baseline, run
the same example against commit `357df5d` with the example source copied in.
Times are in microseconds, rounded. These are local observations, not CI limits.

| Fixture | Change | Bytes | Snapshot µs | Serialize µs | Save µs | Load µs |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Small | Full | 3,363 → 3,363 | 0.27 → 0.81 | 8 → 15 | 5,137 → 5,631 | 18 → 48 |
| Small | Edit | 3,363 → 3,363 | 0.65 → 0.54 | 13 → 8 | 5,872 → 5,868 | 32 → 25 |
| Image | Full | 8,396,089 → 8,396,089 | 2.41 → 2.36 | 3,687 → 4,390 | 21,083 → 21,674 | 6,961 → 8,586 |
| Image | Edit | 8,396,089 → 8,396,089 | 2.40 → 2.37 | 3,936 → 3,755 | 20,647 → 20,542 | 6,964 → 7,048 |
| Ink | Full | 9,189,882 → 3,785,382 | 2.14 → 0.93 | 22,440 → 12,858 | 40,575 → 24,951 | 18,842 → 13,866 |
| Ink | Edit | 9,189,882 → 3,785,382 | 1.93 → 0.73 | 22,428 → 12,909 | 39,826 → 22,245 | 18,769 → 13,859 |

The ink edit wrote 59% fewer bytes and saved 44% faster. Small and image
files showed no consistent speedup. Both full replacements were slightly
slower, and image full load rose by 1.6 ms. Timing includes host contention
and sync variability. Snapshot and load paths were unchanged. A one-character
edit still writes exactly as much as replacing the corresponding fixture.

## Decision

Retain self-contained version 1 JSON. The serializer reuses the fresh compact
length from validation, reserves the final newline in the original allocation,
and uses the existing compact encoding when pretty formatting would add over
1 MiB or exceed the file limit. The threshold bounds formatting cost while
keeping small hand-inspectable documents readable. It measures whitespace,
so a large base64 payload alone does not switch formats. The first two changes
alone showed no consistent end-to-end gain in an exploratory run.

There is no migration or startup rewrite. An explicit save or autosave of a
large drawing can change whitespace and therefore its exact byte revision.
Existing conflict checks still compare the original bytes before replacement.
Older readers already accept compact files. Reverting this commit requires no
data conversion. Snapshots, standalone files and project transfers retain
all image bytes, references and editable points.

- Content-addressed assets could avoid rewriting about 8.39 MB of base64 on
  each image title edit after initial ingestion. Equal images already share
  one record within a graph. External blobs would require asset-first durable
  commits, lifetime tracking across history and backups, and repacking exports.
  They would do little for the larger ink fixture.
- A delta log could encode a title edit in far fewer bytes, but would require
  replay limits, crash recovery, compaction and conflict detection across files.
  In-place patches would lose atomic replacement. Keep full writes until
  workloads show the remaining cost warrants that complexity. Revisit with
  near-limit files, slow disks and rolling history enabled before migrating.
