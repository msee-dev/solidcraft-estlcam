//! The milling preview: the workpiece as the movements leave it, and the paths, as meshes.

use crate::cam::{arc_seg, Move, Op, OpKind};
use crate::geom::*;

#[derive(Default)]
pub struct Mesh {
    pub name: String,
    pub color: [f64; 3],
    /// x, y, z per corner.
    pub points: Vec<[f64; 3]>,
    pub triangles: Vec<[u32; 3]>,
}

impl Mesh {
    fn quad(&mut self, q: [[f64; 3]; 4]) {
        let n = self.points.len() as u32;
        self.points.extend(q);
        self.triangles.extend([[n, n + 1, n + 2], [n, n + 2, n + 3]]);
    }
}

/// The height the cutters leave in every cell of a sheet.
pub struct Stock {
    pub origin: P2,
    pub cell: f64,
    pub nx: usize,
    pub ny: usize,
    pub heights: Vec<f64>,
    pub bottom: f64,
}

impl Stock {
    /// A sheet around `bbox` with `margin`, in at most `cells` cells a side.
    pub fn new(bbox: [f64; 4], margin: f64, top: f64, bottom: f64, cells: usize) -> Stock {
        let (w, h) = (bbox[2] - bbox[0] + 2.0 * margin, bbox[3] - bbox[1] + 2.0 * margin);
        let cell = (w.max(h) / cells as f64).max(0.25);
        let (nx, ny) = ((w / cell).ceil() as usize, (h / cell).ceil() as usize);
        Stock { origin: [bbox[0] - margin, bbox[1] - margin], cell, nx, ny, heights: vec![top; nx * ny], bottom }
    }
    pub fn center(&self, i: usize, j: usize) -> P2 {
        [self.origin[0] + (i as f64 + 0.5) * self.cell, self.origin[1] + (j as f64 + 0.5) * self.cell]
    }
    fn sweep(&mut self, a: P2, b: P2, r: f64, z: f64) {
        let index = |v: f64, k: usize, max: usize| (((v - self.origin[k]) / self.cell).max(0.0) as usize).min(max);
        let (i0, i1) = (index(a[0].min(b[0]) - r, 0, self.nx), index(a[0].max(b[0]) + r + self.cell, 0, self.nx));
        let (j0, j1) = (index(a[1].min(b[1]) - r, 1, self.ny), index(a[1].max(b[1]) + r + self.cell, 1, self.ny));
        for j in j0..j1 {
            for i in i0..i1 {
                let k = j * self.nx + i;
                if self.heights[k] > z && point_seg(self.center(i, j), a, b) <= r {
                    self.heights[k] = z;
                }
            }
        }
    }
    pub fn cut(&mut self, ops: &[Op]) {
        for op in ops {
            let r = op.tool.diameter / 2.0;
            let mut at: Option<[f64; 3]> = None;
            for m in &op.moves {
                let to = m.to();
                let from = at.unwrap_or(to);
                at = Some(to);
                if matches!(m, Move::Rapid(_)) {
                    continue;
                }
                let seg = match m {
                    Move::Arc(_, c, cw, _) => arc_seg(from, to, *c, *cw),
                    _ => Seg { a: [from[0], from[1]], b: [to[0], to[1]], bulge: 0.0 },
                };
                // Along a slope, in steps; a sideways move cuts no deeper than its higher end.
                let slope = (from[2] - to[2]).abs() > 1e-6 && seg.len() > 1e-6;
                let n = chords(&seg, 0.05).max(if slope { (seg.len() / self.cell).ceil() as usize } else { 1 });
                for k in 0..n {
                    let (t0, t1) = (k as f64 / n as f64, (k + 1) as f64 / n as f64);
                    let z = |t: f64| from[2] + (to[2] - from[2]) * t;
                    let z = if seg.len() > 1e-6 { z(t0).max(z(t1)) } else { to[2] };
                    self.sweep(seg.at(t0), seg.at(t1), r, z);
                }
            }
        }
        for h in &mut self.heights {
            *h = if *h <= self.bottom + 1e-3 { self.bottom } else { (*h * 100.0).round() / 100.0 };
        }
    }

    pub fn mesh(&self, name: &str) -> Mesh {
        let mut m = Mesh { name: name.into(), color: [0.80, 0.62, 0.40], ..Mesh::default() };
        let h = |i: i64, j: i64| {
            let inside = i >= 0 && j >= 0 && i < self.nx as i64 && j < self.ny as i64;
            if inside { self.heights[j as usize * self.nx + i as usize] } else { self.bottom }
        };
        let x = |i: usize| self.origin[0] + i as f64 * self.cell;
        let y = |j: usize| self.origin[1] + j as f64 * self.cell;
        // Tops and undersides: the largest rectangles of one height, greedily.
        let mut done = vec![false; self.heights.len()];
        for j in 0..self.ny {
            for i in 0..self.nx {
                let z = self.heights[j * self.nx + i];
                if done[j * self.nx + i] || z <= self.bottom {
                    continue;
                }
                let free = |done: &[bool], i: usize, j: usize| !done[j * self.nx + i] && self.heights[j * self.nx + i] == z;
                let mut i1 = i + 1;
                while i1 < self.nx && free(&done, i1, j) {
                    i1 += 1;
                }
                let mut j1 = j + 1;
                while j1 < self.ny && (i..i1).all(|k| free(&done, k, j1)) {
                    j1 += 1;
                }
                for row in j..j1 {
                    done[row * self.nx + i..row * self.nx + i1].fill(true);
                }
                let (a, b, c, d, u) = (x(i), x(i1), y(j), y(j1), self.bottom);
                m.quad([[a, c, z], [b, c, z], [b, d, z], [a, d, z]]);
                m.quad([[a, c, u], [a, d, u], [b, d, u], [b, c, u]]);
            }
        }
        // Walls between neighbours, joined along straight runs of the same step.
        for flip in [false, true] {
            let (lines, along) = if flip { (self.ny, self.nx) } else { (self.nx, self.ny) };
            for line in 0..=lines {
                let step = |k: usize| {
                    let (l, k) = (line as i64, k as i64);
                    if flip { (h(k, l - 1), h(k, l)) } else { (h(l - 1, k), h(l, k)) }
                };
                let mut k = 0;
                while k < along {
                    let s = step(k);
                    let start = k;
                    while k < along && step(k) == s {
                        k += 1;
                    }
                    if s.0 == s.1 {
                        continue;
                    }
                    let p = |k: usize, z: f64| if flip { [x(k), y(line), z] } else { [x(line), y(k), z] };
                    let q = [p(start, s.0.min(s.1)), p(k, s.0.min(s.1)), p(k, s.0.max(s.1)), p(start, s.0.max(s.1))];
                    // Facing the lower side.
                    m.quad(if (s.0 > s.1) != flip { q } else { [q[3], q[2], q[1], q[0]] });
                }
            }
        }
        m
    }
}

/// Paths by kind of cut and rapid moves, as thin bars. Beyond `limit` bars only the deepest pass
/// of each cut is drawn; the flag says so.
pub fn paths(ops: &[Op], width: f64, limit: usize) -> (Vec<Mesh>, bool) {
    type Bar = ([f64; 3], [f64; 3]);
    let collect = |deepest_only: bool| {
        let mut groups: Vec<(&str, [f64; 3], Vec<Bar>)> = vec![
            ("Eilgang", [0.95, 0.80, 0.10], vec![]),
            ("Bohren", [0.80, 0.20, 0.80], vec![]),
            ("Taschen", [0.10, 0.45, 0.95], vec![]),
            ("Ausschnitte", [0.95, 0.45, 0.10], vec![]),
            ("Aussenkontur", [0.10, 0.70, 0.30], vec![]),
        ];
        let mut at: Option<[f64; 3]> = None;
        for op in ops {
            let deepest = op.moves.iter().map(|m| m.to()[2]).fold(f64::MAX, f64::min);
            let group = match op.kind {
                OpKind::Drill => 1,
                OpKind::Pocket => 2,
                OpKind::Cutout => 3,
                OpKind::Outline => 4,
            };
            for m in &op.moves {
                let to = m.to();
                let from = at.unwrap_or(to);
                at = Some(to);
                let cut = !matches!(m, Move::Rapid(_));
                if deepest_only && cut && op.kind != OpKind::Drill && from[2].min(to[2]) > deepest + 1e-3 {
                    continue;
                }
                let seg = match m {
                    Move::Arc(_, c, cw, _) => arc_seg(from, to, *c, *cw),
                    _ => Seg { a: [from[0], from[1]], b: [to[0], to[1]], bulge: 0.0 },
                };
                let count = chords(&seg, 0.08);
                for k in 0..count {
                    let p = |t: f64| {
                        let q = seg.at(t);
                        [q[0], q[1], from[2] + (to[2] - from[2]) * t]
                    };
                    let bar = (p(k as f64 / count as f64), p((k + 1) as f64 / count as f64));
                    if (0..3).any(|i| (bar.0[i] - bar.1[i]).abs() > 1e-4) {
                        groups[if cut { group } else { 0 }].2.push(bar);
                    }
                }
            }
        }
        groups
    };
    let size = |g: &[(&str, [f64; 3], Vec<Bar>)]| g.iter().map(|g| g.2.len()).sum::<usize>();
    let mut groups = collect(false);
    let reduced = size(&groups) > limit;
    if reduced {
        groups = collect(true);
        let mut left = limit;
        for g in groups.iter_mut().rev() {
            g.2.truncate(left);
            left -= g.2.len();
        }
    }
    let mut out = Vec::new();
    for (name, color, bars) in groups {
        // Small enough for one call each.
        for (i, chunk) in bars.chunks(2500).enumerate() {
            let name = if i == 0 { name.to_string() } else { format!("{name} {}", i + 1) };
            let mut m = Mesh { name, color, ..Mesh::default() };
            for (a, b) in chunk {
                bar(&mut m, *a, *b, width);
            }
            out.push(m);
        }
    }
    (out, reduced)
}

/// A closed three-sided bar.
fn bar(m: &mut Mesh, a: [f64; 3], b: [f64; 3], width: f64) {
    let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let flat = d[0].hypot(d[1]);
    // Two directions square to the bar.
    let (u, v) = if flat < 1e-6 {
        ([1.0, 0.0, 0.0], [0.0, d[2].signum(), 0.0])
    } else {
        let l = flat.hypot(d[2]);
        let u = [-d[1] / flat, d[0] / flat, 0.0];
        (u, [-d[0] * d[2] / (flat * l), -d[1] * d[2] / (flat * l), flat / l])
    };
    let n = m.points.len() as u32;
    for p in [a, b] {
        for (s, t) in [(-0.5, -0.29), (0.5, -0.29), (0.0, 0.58)] {
            m.points.push([0, 1, 2].map(|k| p[k] + width * (u[k] * s + v[k] * t)));
        }
    }
    for k in 0..3 {
        let (i, j) = (n + k, n + (k + 1) % 3);
        m.triangles.extend([[i, j, j + 3], [i, j + 3, i + 3]]);
    }
    m.triangles.extend([[n, n + 2, n + 1], [n + 3, n + 4, n + 5]]);
}
