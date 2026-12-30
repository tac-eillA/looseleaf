//! Saved views and atomic ink edits. A complete eraser drag is one undo step.
use anyhow::{Result, ensure};
use looseleaf_domain::graph::{Bookmark, Graph, InkPoint, Stroke};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Action {
    AddBookmark { x: f32, y: f32, zoom: f32 },
    RemoveBookmark { index: usize },
    ClearInk,
    Cut { path: Vec<[f64; 2]>, radius: f64 },
}

pub(super) fn apply(graph: &mut Graph, action: Action) -> Result<()> {
    match action {
        Action::AddBookmark { x, y, zoom } => graph.add_bookmark(Bookmark { x, y, zoom }),
        Action::RemoveBookmark { index } => graph.remove_bookmark(index),
        Action::ClearInk => {
            graph.clear_strokes();
            Ok(())
        }
        Action::Cut { path, radius } => {
            ensure!(
                (1..=32768).contains(&path.len())
                    && path.iter().flatten().all(|v| v.is_finite())
                    && radius.is_finite()
                    && radius > 0.,
                "Invalid eraser path"
            );
            // Index consecutive batches of sweeps to cheaply reject distant ink.
            let batches: Vec<_> = (0..path.len().saturating_sub(1).max(1))
                .step_by(32)
                .map(|i| Batch::new(&path[i..(i + 33).min(path.len())], radius))
                .collect();
            let mut output = Vec::new();
            let mut intervals = Vec::new();
            for stroke in graph.strokes() {
                cut(stroke, &batches, radius, &mut intervals, &mut output)?;
            }
            graph.replace_strokes(output)
        }
    }
}

struct Batch<'a> {
    path: &'a [[f64; 2]],
    min: [f64; 2],
    max: [f64; 2],
}

impl<'a> Batch<'a> {
    fn new(path: &'a [[f64; 2]], radius: f64) -> Self {
        let mut min = path[0];
        let mut max = path[0];
        for p in path {
            for axis in 0..2 {
                min[axis] = min[axis].min(p[axis] - radius);
                max[axis] = max[axis].max(p[axis] + radius);
            }
        }
        Self { path, min, max }
    }

    fn overlaps(&self, a: InkPoint, b: InkPoint) -> bool {
        (a.x.min(b.x) as f64) <= self.max[0]
            && (a.x.max(b.x) as f64) >= self.min[0]
            && (a.y.min(b.y) as f64) <= self.max[1]
            && (a.y.max(b.y) as f64) >= self.min[1]
    }
}

// Intersect a stroke edge with the capsule swept by a single pointer motion.
// Work in the eraser's local coordinates. The rectangle and round ends form
// one convex shape, so their union on this edge is a single interval.
fn intersection(
    a: InkPoint,
    b: InkPoint,
    from: [f64; 2],
    to: [f64; 2],
    r: f64,
) -> Option<(f64, f64)> {
    let (ax, ay) = (a.x as f64, a.y as f64);
    let (bx, by) = (b.x as f64, b.y as f64);
    if ax.min(bx) > from[0].max(to[0]) + r
        || ax.max(bx) < from[0].min(to[0]) - r
        || ay.min(by) > from[1].max(to[1]) + r
        || ay.max(by) < from[1].min(to[1]) - r
    {
        return None;
    }
    let (dx, dy) = (bx - ax, by - ay);
    let (ex, ey) = (to[0] - from[0], to[1] - from[1]);
    let length = ex.hypot(ey);
    let mut lo: f64 = 1.;
    let mut hi: f64 = 0.;
    let norm = dx * dx + dy * dy;
    for [cx, cy] in [from, to] {
        let (x, y) = (cx - ax, cy - ay);
        if norm == 0. {
            if x * x + y * y <= r * r {
                return Some((0., 1.));
            }
            continue;
        }
        let center = (x * dx + y * dy) / norm;
        let half_squared = (r * r - (x * dy - y * dx).powi(2) / norm) / norm;
        if half_squared > 0. {
            let half = half_squared.sqrt();
            lo = lo.min(center - half);
            hi = hi.max(center + half);
        }
    }
    if length > 0. {
        let (x, y) = (ax - from[0], ay - from[1]);
        let (mut start, mut end) = (0_f64, 1_f64);
        for (offset, slope, min, max) in [
            (x * ex + y * ey, dx * ex + dy * ey, 0., length * length),
            (x * ey - y * ex, dx * ey - dy * ex, -r * length, r * length),
        ] {
            if slope == 0. {
                if offset < min || offset > max {
                    end = 0.;
                    break;
                }
            } else {
                let t = (min - offset) / slope;
                let u = (max - offset) / slope;
                start = start.max(t.min(u));
                end = end.min(t.max(u));
            }
        }
        if start < end {
            lo = lo.min(start);
            hi = hi.max(end);
        }
    }
    let (lo, hi) = (lo.max(0.), hi.min(1.));
    (lo < hi).then_some((lo, hi))
}

fn cut(
    stroke: &Stroke,
    batches: &[Batch<'_>],
    radius: f64,
    intervals: &mut Vec<(f64, f64)>,
    output: &mut Vec<Stroke>,
) -> Result<()> {
    let mut run = Vec::new();
    let flush = |points: &mut Vec<InkPoint>, output: &mut Vec<Stroke>| {
        if points.len() >= 2 {
            output.push(Stroke {
                points: std::mem::take(points),
                width: stroke.width,
                color: stroke.color,
            });
        } else {
            points.clear();
        }
    };
    // A one-sample stroke is a dot. Treat taps as zero-length sweeps too.
    for i in 1..stroke.points.len().max(2) {
        let a = stroke.points[i - 1];
        let b = *stroke.points.get(i).unwrap_or(&a);
        intervals.clear();
        'sweep: for batch in batches {
            if !batch.overlaps(a, b) {
                continue;
            }
            let path = batch.path;
            for j in 1..path.len().max(2) {
                let from = path[j - 1];
                if let Some(interval) =
                    intersection(a, b, from, *path.get(j).unwrap_or(&from), radius)
                {
                    intervals.push(interval);
                    if interval == (0., 1.) {
                        break 'sweep;
                    }
                }
            }
        }
        intervals.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        if stroke.points.len() == 1 {
            if intervals.is_empty() {
                output.push(stroke.clone());
            }
            return Ok(());
        }
        let sample = |t: f64| {
            let mix = |x: f32, y: f32| (x as f64 * (1. - t) + y as f64 * t) as f32;
            InkPoint {
                x: mix(a.x, b.x),
                y: mix(a.y, b.y),
                pressure: mix(a.pressure, b.pressure),
            }
        };
        let mut cursor = 0_f64;
        for &(lo, hi) in intervals.iter() {
            if lo > cursor {
                if run.is_empty() {
                    run.push(sample(cursor));
                }
                run.push(sample(lo));
            }
            flush(&mut run, output);
            // Bound intermediate output too, before the graph validates its final ink budget.
            ensure!(
                output.len() <= 4096,
                "Too many ink fragments. Try a shorter cut."
            );
            cursor = cursor.max(hi);
        }
        if cursor < 1. {
            if run.is_empty() {
                run.push(sample(cursor));
            }
            run.push(b);
        }
    }
    flush(&mut run, output);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn line() -> Stroke {
        Stroke {
            color: 0x123456,
            width: 3.,
            points: vec![
                InkPoint {
                    x: -100.,
                    y: 0.,
                    pressure: 0.,
                },
                InkPoint {
                    x: 100.,
                    y: 0.,
                    pressure: 1.,
                },
            ],
        }
    }

    #[test]
    fn saved_views_and_clear_are_independent() -> Result<()> {
        let mut graph = Graph::new();
        graph.add_stroke(line())?;
        apply(
            &mut graph,
            serde_json::from_str(r#"{"kind":"add_bookmark","x":-17,"y":90,"zoom":0.75}"#)?,
        )?;
        let before = graph.clone();
        assert!(apply(&mut graph, Action::RemoveBookmark { index: 1 }).is_err());
        assert_eq!(graph, before);
        apply(&mut graph, Action::ClearInk)?;
        assert!(graph.strokes().is_empty());
        assert_eq!(graph.bookmarks()[0].x, -17.);
        apply(&mut graph, Action::RemoveBookmark { index: 0 })?;
        assert!(graph.bookmarks().is_empty());
        Ok(())
    }

    #[test]
    fn crossing_drag_cuts_sparse_edges_and_interpolates_pressure() -> Result<()> {
        let mut graph = Graph::new();
        graph.add_stroke(line())?;
        apply(
            &mut graph,
            Action::Cut {
                path: vec![[0., -80.], [0., 80.]],
                radius: 10.,
            },
        )?;
        let pieces = graph.strokes();
        assert_eq!(pieces.len(), 2);
        assert_eq!(
            pieces[0].points[1],
            InkPoint {
                x: -10.,
                y: 0.,
                pressure: 0.45
            }
        );
        assert_eq!(
            pieces[1].points[0],
            InkPoint {
                x: 10.,
                y: 0.,
                pressure: 0.55
            }
        );
        assert_eq!(pieces[1].color, line().color);
        assert_eq!(pieces[0].width, line().width);
        Ok(())
    }

    #[test]
    fn taps_remove_dots_and_misses_leave_graph_intact() -> Result<()> {
        let mut graph = Graph::new();
        let mut dot = line();
        dot.points.truncate(1);
        graph.add_stroke(dot)?;
        let before = graph.clone();
        for x in [0., -100.] {
            apply(
                &mut graph,
                Action::Cut {
                    path: vec![[x, 0.]],
                    radius: 8.,
                },
            )?;
            if x == 0. {
                assert_eq!(graph, before);
            }
        }
        assert!(graph.strokes().is_empty());
        Ok(())
    }

    #[test]
    fn path_with_two_crossings_is_one_undoable_command() -> Result<()> {
        let mut session = super::super::Session::default();
        session.graph.add_stroke(line())?;
        session.command(
            r#"{"op":"navigation","action":{"kind":"add_bookmark","x":3,"y":-6,"zoom":1.5}}"#,
        )?;
        let snapshot: serde_json::Value = serde_json::from_str(&session.snapshot())?;
        assert_eq!(snapshot["bookmarks"][0]["y"], -6.);
        let before = session.graph.clone();
        session.command(r#"{"op":"navigation","action":{"kind":"cut","path":[[-50,-30],[-50,30],[50,30],[50,-30]],"radius":5}}"#)?;
        assert_eq!(session.graph.strokes().len(), 3);
        assert_eq!(session.graph.strokes()[1].points[0].x, -45.);
        assert_eq!(session.graph.strokes()[1].points[1].x, 45.);
        session.command(r#"{"op":"undo"}"#)?;
        assert_eq!(session.graph, before);
        session.command(
            r#"{"op":"navigation","action":{"kind":"cut","path":[[200,100]],"radius":5}}"#,
        )?;
        session.command(r#"{"op":"redo"}"#)?;
        assert_eq!(session.graph.strokes().len(), 3);
        Ok(())
    }

    #[test]
    fn sweep_between_batches_is_not_skipped() -> Result<()> {
        let mut graph = Graph::new();
        graph.add_stroke(line())?;
        let mut path = vec![[0., -40.]; 33];
        path.push([0., 40.]);
        apply(&mut graph, Action::Cut { path, radius: 8. })?;
        assert_eq!(graph.strokes().len(), 2);
        Ok(())
    }
}
