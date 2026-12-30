//! Benchmark saves and reopens in a disposable workspace.
//! Run with `cargo run --release --locked -p looseleaf-storage --example graph_save`.
use std::io::Cursor;
use std::time::{Duration, Instant};

use anyhow::{Result, ensure};
use image::{ImageFormat, Rgb, RgbImage};
use looseleaf_domain::graph::{Graph, InkPoint, NodeEdit, Stroke};
use looseleaf_storage::{canvases::CanvasBook, store::Store};

const RUNS: usize = 11;

fn fixture(kind: &str, variant: u32) -> Result<Graph> {
    let mut graph = Graph::starter();
    for i in 0..graph.node_count() {
        graph.edit_node(
            graph.nodes()[i].id,
            NodeEdit {
                title: Some(format!("Card {i}-{variant}")),
                ..Default::default()
            },
        )?;
    }
    match kind {
        "small" => {}
        "image" => {
            let mut seed = 12345 + variant;
            for i in 0..2 {
                let pixels = RgbImage::from_fn(1024, 1024, |_, _| {
                    Rgb(std::array::from_fn(|_| {
                        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                        (seed >> 24) as u8
                    }))
                });
                let mut png = Cursor::new(Vec::new());
                pixels.write_to(&mut png, ImageFormat::Png)?;
                for n in [i, i + 1] {
                    graph.attach_image_bytes(graph.nodes()[n].id, None, png.get_ref())?;
                }
            }
            assert_eq!(graph.image_count(), 2);
        }
        "ink" => {
            graph.replace_strokes(
                (0..100)
                    .map(|row| Stroke {
                        points: (0..1000)
                            .map(|x| InkPoint {
                                x: x as f32 + variant as f32,
                                y: (row * 10 + x % 7) as f32,
                                pressure: 0.75,
                            })
                            .collect(),
                        width: 2.0,
                        color: 0x123456,
                    })
                    .collect(),
            )?;
        }
        _ => unreachable!(),
    }
    Ok(graph)
}

fn measure(kind: &str, full: bool) -> Result<()> {
    let a = fixture(kind, 1)?;
    let b = if full {
        fixture(kind, 2)?
    } else {
        let mut edited = a.clone();
        edited.edit_node(
            a.nodes()[0].id,
            NodeEdit {
                title: Some("Card 0-2".into()),
                ..Default::default()
            },
        )?;
        edited
    };
    let dir = tempfile::tempdir()?;
    let workspace = dir.path().join("workspace");
    std::fs::create_dir(&workspace)?;
    let store = Store::open_at(dir.path().join("profile"))?;
    let book = CanvasBook::open(&store, &workspace)?;
    let id = book.active_id();
    let handle = book.graph_handle(id)?;
    handle.commit(a.to_json()?.as_bytes())?;
    let mut samples = [[Duration::ZERO; RUNS]; 4];
    let mut sizes = [0; RUNS];
    for i in 0..=RUNS {
        let graph = if i % 2 == 0 { &b } else { &a };
        let start = Instant::now();
        let snapshot = graph.clone();
        let cloned = Instant::now();
        let json = snapshot.to_json()?;
        let serialized = Instant::now();
        let report = handle.commit(json.as_bytes())?;
        let saved = Instant::now();
        ensure!(report.durability_warning().is_none(), "{report:?}");
        let before_load = Instant::now();
        let loaded = book.open_canvas_graph(id)?;
        let load = before_load.elapsed();
        assert_eq!(loaded.graph.as_ref(), Some(graph));
        let bytes = std::fs::metadata(handle.path())?.len();
        assert_eq!(bytes, json.len() as u64);
        if i > 0 {
            sizes[i - 1] = bytes;
            for (series, time) in
                samples
                    .iter_mut()
                    .zip([cloned - start, serialized - cloned, saved - start, load])
            {
                series[i - 1] = time;
            }
        }
    }
    let mode = if full { "full" } else { "edit" };
    sizes.sort_unstable();
    print!("{kind} {mode} {}", sizes[RUNS / 2]);
    for mut series in samples {
        series.sort_unstable();
        print!(" {:.3}", series[RUNS / 2].as_secs_f64() * 1e6);
    }
    println!();
    Ok(())
}

fn main() -> Result<()> {
    println!("fixture change bytes snapshot_us serialize_us save_us load_us");
    for kind in ["small", "image", "ink"] {
        for full in [true, false] {
            measure(kind, full)?;
        }
    }
    Ok(())
}
