//! The simulation: the workpiece as the movements leave it, and the paths, as meshes.

use crate::cam::{arc_seg, Move, Tool};
use crate::drop::Shape;
use crate::geom::*;

#[derive(Default)]
pub struct Mesh {
    pub name: String,
    pub color: [f64; 3],
    /// x, y, z per corner.
    pub points: Vec<[f64; 3]>,
    pub triangles: Vec<[u32; 3]>,
    /// Edges drawn without a line.
    pub plain: Vec<[u32; 2]>,
}

impl Mesh {
    /// A quad drawn without its outline: the app leaves out a marked edge only between exactly two
    /// triangles, so the quad gets a back, split along the other diagonal.
    fn clean_quad(&mut self, q: [[f64; 3]; 4]) {
        let n = self.points.len() as u32;
        self.quad(q);
        self.triangles.extend([[n, n + 3, n + 1], [n + 1, n + 3, n + 2]]);
        self.plain.extend([[n, n + 1], [n + 1, n + 2], [n + 2, n + 3], [n + 3, n]]);
    }
    /// Whether it is small enough for one call to the host: about what the numbers take as text.
    fn fits(&self) -> bool {
        self.points.len() * 24 + self.triangles.len() * 21 + self.plain.len() * 14 < 950_000
    }
    /// Adds a sheet without lines along its edges.
    fn add_closed(&mut self, stock: &Stock) {
        let m = crate::smooth::mesh(stock, "", false).unwrap_or_else(|| stock.mesh(""));
        let n = self.points.len() as u32;
        self.points.extend(m.points);
        self.triangles.extend(m.triangles.iter().map(|t| t.map(|k| k + n)));
        self.plain.extend(m.plain.iter().map(|e| e.map(|k| k + n)));
    }
    fn quad(&mut self, q: [[f64; 3]; 4]) {
        let n = self.points.len() as u32;
        self.points.extend(q);
        self.triangles.extend([[n, n + 1, n + 2], [n, n + 2, n + 3]]);
    }
}

/// The height the cutters leave in every cell of a sheet.
#[derive(Clone)]
pub struct Stock {
    pub origin: P2,
    pub cell: f64,
    pub nx: usize,
    pub ny: usize,
    pub heights: Vec<f64>,
    pub bottom: f64,
    pub top: f64,
}

impl Stock {
    /// A sheet around `bbox` with `margin`, in at most `cells` cells a side.
    pub fn new(bbox: [f64; 4], margin: f64, top: f64, bottom: f64, cells: usize) -> Stock {
        let (w, h) = (bbox[2] - bbox[0] + 2.0 * margin, bbox[3] - bbox[1] + 2.0 * margin);
        let cell = (w.max(h) / cells as f64).max(0.25);
        let (nx, ny) = ((w / cell).ceil() as usize, (h / cell).ceil() as usize);
        Stock { origin: [bbox[0] - margin, bbox[1] - margin], cell, nx, ny, heights: vec![top; nx * ny], bottom, top }
    }
    pub fn center(&self, i: usize, j: usize) -> P2 {
        [self.origin[0] + (i as f64 + 0.5) * self.cell, self.origin[1] + (j as f64 + 0.5) * self.cell]
    }
    pub fn cells(&self, lo: P2, hi: P2) -> impl Iterator<Item = (usize, P2)> + '_ {
        let index = |v: f64, k: usize, max: usize| (((v - self.origin[k]) / self.cell).max(0.0) as usize).min(max);
        let (i0, i1) = (index(lo[0], 0, self.nx), index(hi[0] + self.cell, 0, self.nx));
        let (j0, j1) = (index(lo[1], 1, self.ny), index(hi[1] + self.cell, 1, self.ny));
        (j0..j1).flat_map(move |j| (i0..i1).map(move |i| (j * self.nx + i, self.center(i, j))))
    }
    /// Whether material stands above `z` at a point. Below the part there is none to care for.
    pub fn stands(&self, p: P2, z: f64) -> bool {
        let (x, y) = ((p[0] - self.origin[0]) / self.cell, (p[1] - self.origin[1]) / self.cell);
        x >= 0.0 && y >= 0.0 && (x as usize) < self.nx && (y as usize) < self.ny && self.heights[y as usize * self.nx + x as usize] > z.max(self.bottom) + 0.02
    }
    /// Whether a flat cutter would cut something on its way from `a` to `b`.
    pub fn touches(&self, a: P2, b: P2, r: f64, z: f64) -> bool {
        let floor = z.max(self.bottom) + 0.02;
        let index = |v: f64, k: usize, max: usize| (((v - self.origin[k]) / self.cell).max(0.0) as usize).min(max);
        let (j0, j1) = (index(a[1].min(b[1]) - r, 1, self.ny), index(a[1].max(b[1]) + r + self.cell, 1, self.ny));
        let rise = b[1] - a[1];
        (j0..j1).any(|j| {
            // The part of the way that is near this row.
            let y = self.center(0, j)[1] - a[1];
            let (t0, t1) = if rise.abs() < 1e-9 { (0.0, 1.0) } else { (((y - r) / rise).clamp(0.0, 1.0), ((y + r) / rise).clamp(0.0, 1.0)) };
            let (x0, x1) = (a[0] + (b[0] - a[0]) * t0, a[0] + (b[0] - a[0]) * t1);
            let (i0, i1) = (index(x0.min(x1) - r, 0, self.nx), index(x0.max(x1) + r + self.cell, 0, self.nx));
            let row = &self.heights[j * self.nx + i0..j * self.nx + i1.max(i0)];
            row.iter().enumerate().any(|(i, height)| *height > floor && point_seg(self.center(i0 + i, j), a, b) <= r)
        })
    }
    /// The same for any cutter and sloping moves, leaving out what is thinner than 0.05 mm.
    pub fn takes(&self, a: [f64; 3], b: [f64; 3], r: f64, shape: Shape) -> bool {
        let d = [b[0] - a[0], b[1] - a[1]];
        let l2 = d[0] * d[0] + d[1] * d[1];
        self.cells([a[0].min(b[0]) - r, a[1].min(b[1]) - r], [a[0].max(b[0]) + r, a[1].max(b[1]) + r]).any(|(k, p)| {
            let t = if l2 < 1e-12 { 1.0 } else { (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / l2).clamp(0.0, 1.0) };
            let away = dist(p, [a[0] + d[0] * t, a[1] + d[1] * t]);
            let z = if l2 < 1e-12 { a[2].min(b[2]) } else { a[2] + (b[2] - a[2]) * t };
            away <= r && self.heights[k] > (z + shape.rise(r, away)).max(self.bottom) + 0.05
        })
    }
    /// Whether a tool's length can be taken by touching the stock at this height: a level square
    /// of 4 mm is there.
    pub fn offers(&self, z: f64) -> bool {
        let wanted = (4.0 / self.cell).ceil() as usize;
        // The side of the largest level square that ends in each cell of a row.
        let mut above = vec![0; self.nx];
        for row in self.heights.chunks(self.nx) {
            let (mut left, mut corner) = (0, 0);
            for (height, above) in row.iter().zip(&mut above) {
                let side = if (height - z).abs() < 0.02 { 1 + left.min(corner).min(*above) } else { 0 };
                if side >= wanted {
                    return true;
                }
                corner = std::mem::replace(above, side);
                left = side;
            }
        }
        false
    }
    /// The highest material under a cutter.
    pub fn highest(&self, c: P2, r: f64) -> f64 {
        let under = self.cells([c[0] - r, c[1] - r], [c[0] + r, c[1] + r]).filter(|(_, p)| dist(*p, c) <= r);
        under.map(|(k, _)| self.heights[k]).fold(f64::MIN, f64::max)
    }
    /// The angle of a flat cutter's rim that is in material.
    pub fn engaged(&self, c: P2, r: f64, z: f64) -> f64 {
        const N: usize = 72;
        static RIM: std::sync::OnceLock<Vec<(f64, f64)>> = std::sync::OnceLock::new();
        let points = RIM.get_or_init(|| (0..N).map(|k| (k as f64 / N as f64 * std::f64::consts::TAU).sin_cos()).collect());
        let rim = r - 0.5 * self.cell;
        points.iter().filter(|(s, k)| self.stands([c[0] + rim * k, c[1] + rim * s], z)).count() as f64 / N as f64 * std::f64::consts::TAU
    }
    /// Cuts a level slot, and a round hole.
    pub fn slot(&mut self, a: P2, b: P2, r: f64, z: f64) {
        self.sweep([a[0], a[1], z], [b[0], b[1], z], r, Shape::Flat);
    }
    pub fn disc(&mut self, c: P2, r: f64, z: f64) {
        self.slot(c, c, r, z);
    }
    pub fn sweep(&mut self, a: [f64; 3], b: [f64; 3], r: f64, shape: Shape) {
        let index = |v: f64, k: usize, max: usize| (((v - self.origin[k]) / self.cell).max(0.0) as usize).min(max);
        let (i0, i1) = (index(a[0].min(b[0]) - r, 0, self.nx), index(a[0].max(b[0]) + r + self.cell, 0, self.nx));
        let (j0, j1) = (index(a[1].min(b[1]) - r, 1, self.ny), index(a[1].max(b[1]) + r + self.cell, 1, self.ny));
        let low = a[2].min(b[2]);
        if let Shape::Under { .. } = shape {
            // What hangs over it stays, and only its upper side is known here.
            for (k, p) in (j0..j1).flat_map(|j| (i0..i1).map(move |i| (j, i))).map(|(j, i)| (j * self.nx + i, self.center(i, j))).collect::<Vec<_>>() {
                let away = point_seg(p, [a[0], a[1]], [b[0], b[1]]);
                if away <= r && self.heights[k] > low && self.heights[k] <= low + shape.cuts(r, away) + 0.01 {
                    self.heights[k] = low;
                }
            }
            return;
        }
        for j in j0..j1 {
            for i in i0..i1 {
                let k = j * self.nx + i;
                if self.heights[k] <= low {
                    continue;
                }
                if let Some(z) = shape.left(r, a, b, self.center(i, j)) {
                    self.heights[k] = self.heights[k].min(z);
                }
            }
        }
    }

    /// Cuts with one tool. The error is a rapid move that would hit material.
    pub fn cut(&mut self, tool: &Tool, moves: &[Move]) -> Result<(), String> {
        let r = tool.diameter / 2.0;
        let mut at: Option<[f64; 3]> = None;
        let mut hit = None;
        for m in moves {
            let to = m.to();
            let from = at.unwrap_or(to);
            at = Some(to);
            if matches!(m, Move::Rapid(_)) {
                // Straight up the tool leaves the way it came.
                if to[2] >= from[2] && dist([from[0], from[1]], [to[0], to[1]]) < 1e-9 {
                    continue;
                }
                // A cell's middle may lie beside a pointed tip.
                let slack = 0.05 + tool.form.rise(r, (0.71 * self.cell).min(r));
                let n = (dist([from[0], from[1]], [to[0], to[1]]) / self.cell).ceil().max(1.0) as usize;
                for k in 0..=n {
                    let p = [0, 1, 2].map(|c| from[c] + (to[c] - from[c]) * k as f64 / n as f64);
                    let c = |v: f64, k: usize| ((v - self.origin[k]) / self.cell).floor();
                    let (i, j) = (c(p[0], 0), c(p[1], 1));
                    let on = i >= 0.0 && j >= 0.0 && (i as usize) < self.nx && (j as usize) < self.ny;
                    // The whole cutter, less a cell for the raster's stairs.
                    let wide = r - self.cell;
                    let beside = || {
                        let near = self.cells([p[0] - wide, p[1] - wide], [p[0] + wide, p[1] + wide]).map(|(k, q)| (k, dist(q, [p[0], p[1]])));
                        near.filter(|n| n.1 <= wide).any(|(k, away)| self.heights[k] > p[2] + tool.form.rise(r, away) + slack)
                    };
                    if on && self.heights[j as usize * self.nx + i as usize] > p[2] + slack || p[2] < self.top && wide > 0.0 && beside() {
                        hit.get_or_insert(p);
                    }
                }
                continue;
            }
            if from[2].min(to[2]) >= self.top {
                continue;
            }
            let seg = match m {
                Move::Arc(_, c, cw, _) => arc_seg(from, to, *c, *cw),
                _ => Seg { a: [from[0], from[1]], b: [to[0], to[1]], bulge: 0.0 },
            };
            let n = chords(&seg, 0.05);
            let p = |k: usize| {
                let t = k as f64 / n as f64;
                let q = seg.at(t);
                [q[0], q[1], from[2] + (to[2] - from[2]) * t]
            };
            (0..n).for_each(|k| self.sweep(p(k), p(k + 1), r, tool.form));
        }
        match hit {
            Some(p) => Err(format!("Eilgang durch Material bei X{:.2} Y{:.2} Z{:.2} (Modell)", p[0], p[1], p[2])),
            None => Ok(()),
        }
    }

    /// Heights for the picture: small steps, as on ramps, join the nearest large level.
    pub fn rounded(&self) -> Stock {
        let mut count = std::collections::BTreeMap::<i64, usize>::new();
        let key = |h: f64| (h.max(self.bottom) * 100.0).round() as i64;
        self.heights.iter().for_each(|h| *count.entry(key(*h)).or_default() += 1);
        let levels: Vec<i64> = count.into_iter().filter(|c| c.1 * 200 > self.heights.len()).map(|c| c.0).collect();
        let round = |h: &f64| {
            let k = key(*h);
            let near = levels.iter().copied().min_by_key(|l| (l - k).abs()).filter(|l| (l - k).abs() <= 30);
            if *h <= self.bottom + 1e-3 { self.bottom } else { near.unwrap_or((k + 12) / 25 * 25) as f64 / 100.0 }
        };
        Stock { heights: self.heights.iter().map(round).collect(), ..*self }
    }

    /// The same heights in larger cells.
    pub fn coarser(&self, factor: f64) -> Stock {
        let cell = self.cell * factor;
        let (nx, ny) = ((self.nx as f64 / factor).ceil() as usize, (self.ny as f64 / factor).ceil() as usize);
        let from = |k: usize, max: usize| (((k as f64 + 0.5) * factor) as usize).min(max - 1);
        let heights = (0..nx * ny).map(|k| self.heights[from(k / nx, self.ny) * self.nx + from(k % nx, self.nx)]).collect();
        Stock { cell, nx, ny, heights, ..*self }
    }

    /// A mesh for the picture, as fine as fits into one call to the host.
    pub fn picture(&self, name: &str) -> Mesh {
        let mut stock = self.rounded();
        loop {
            let m = crate::smooth::mesh(&stock, name, true).unwrap_or_else(|| stock.mesh(name));
            if m.fits() {
                return m;
            }
            stock = stock.coarser(1.25);
        }
    }

    /// The same where cutters went under what still stands: what hangs over there is a second mesh.
    pub fn pictures(&self, name: &str, cuts: &[(&Tool, &[Move])]) -> Vec<Mesh> {
        let mut hollow: Vec<Option<(f64, f64)>> = vec![None; self.heights.len()];
        for (tool, moves) in cuts.iter().filter(|c| matches!(c.0.form, Shape::Under { .. })) {
            let r = tool.diameter / 2.0;
            for w in moves.windows(2).filter(|w| !matches!(w[1], Move::Rapid(_))) {
                let (a, b) = (w[0].to(), w[1].to());
                let seg = match &w[1] {
                    Move::Arc(_, c, cw, _) => arc_seg(a, b, *c, *cw),
                    _ => Seg { a: [a[0], a[1]], b: [b[0], b[1]], bulge: 0.0 },
                };
                let (n, z) = (chords(&seg, 0.05), a[2].min(b[2]));
                for (p, q) in (0..n).map(|k| (seg.at(k as f64 / n as f64), seg.at((k + 1) as f64 / n as f64))) {
                    for (k, c) in self.cells([p[0].min(q[0]) - r, p[1].min(q[1]) - r], [p[0].max(q[0]) + r, p[1].max(q[1]) + r]) {
                        let away = point_seg(c, p, q);
                        // To half a millimetre, or a leaning wall takes too many faces.
                        let high = z + ((tool.form.cuts(r, away) * 2.0).round() / 2.0).min(1e3);
                        if away <= r && high > z && self.heights[k] > high {
                            let old = hollow[k].unwrap_or((z, high));
                            hollow[k] = Some((old.0.min(z), old.1.max(high)));
                        }
                    }
                }
            }
        }
        if hollow.iter().all(Option::is_none) {
            return vec![self.picture(name)];
        }
        let lower = Stock { heights: self.heights.iter().zip(&hollow).map(|(h, o)| o.map_or(*h, |o| o.0.min(*h))).collect(), ..*self };
        let mut out = vec![lower.picture(name)];
        // What hangs over the hollow, by its upper side: a sheet upside down.
        let mut lids = Mesh { name: format!("{name} oben"), color: out[0].color, ..Mesh::default() };
        let mut tops: Vec<f64> = self.heights.iter().zip(&hollow).filter(|c| c.1.is_some()).map(|c| *c.0).collect();
        tops.sort_by(f64::total_cmp);
        tops.dedup();
        for top in tops {
            let heights = self.heights.iter().zip(&hollow).map(|(h, o)| o.filter(|_| *h == top).map_or(0.0, |o| top - o.1)).collect();
            let first = (lids.points.len(), lids.triangles.len());
            lids.add_closed(&Stock { heights, bottom: 0.0, ..*self });
            lids.points[first.0..].iter_mut().for_each(|p| p[2] = top - p[2]);
            lids.triangles[first.1..].iter_mut().for_each(|t| t.swap(1, 2));
        }
        // As much as fits into one call to the host; a very fine hollow is left closed.
        if lids.fits() { out.push(lids) } else { out[0] = self.picture(name) }
        out
    }

    /// A thin coloured skin at a height for each cell, for the picture; `None` has none.
    pub fn skin(&self, name: &str, color: [f64; 3], heights: &[Option<f64>]) -> Mesh {
        let mut stock = Stock { heights: heights.iter().map(|h| h.unwrap_or(f64::MIN)).collect(), ..*self }.rounded();
        loop {
            let mut m = Mesh { name: name.into(), color, ..Mesh::default() };
            let mut levels: Vec<f64> = stock.heights.iter().copied().filter(|h| *h > stock.bottom).collect();
            levels.sort_by(f64::total_cmp);
            levels.dedup();
            for z in levels {
                // Just off the surface, or the two would flicker.
                let (low, high) = (z + 0.03, z + 0.06);
                let heights = stock.heights.iter().map(|h| if *h == z { high } else { low }).collect();
                m.add_closed(&Stock { heights, bottom: low, ..stock });
            }
            if m.fits() {
                return m;
            }
            stock = stock.coarser(1.25);
        }
    }

    /// The largest rectangles of one height above the bottom, greedily: `[x, y, x, y]` and height.
    fn level_areas(&self) -> Vec<([f64; 4], f64)> {
        let mut out = Vec::new();
        let at = |k: usize, i: usize| self.origin[k] + i as f64 * self.cell;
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
                out.push(([at(0, i), at(1, j), at(0, i1), at(1, j1)], z));
            }
        }
        out
    }

    pub fn mesh(&self, name: &str) -> Mesh {
        let mut m = Mesh { name: name.into(), color: [0.80, 0.62, 0.40], ..Mesh::default() };
        let h = |i: i64, j: i64| {
            let inside = i >= 0 && j >= 0 && i < self.nx as i64 && j < self.ny as i64;
            if inside { self.heights[j as usize * self.nx + i as usize] } else { self.bottom }
        };
        let x = |i: usize| self.origin[0] + i as f64 * self.cell;
        let y = |j: usize| self.origin[1] + j as f64 * self.cell;
        // Tops and undersides.
        for ([a, c, b, d], z) in self.level_areas() {
            let u = self.bottom;
            m.clean_quad([[a, c, z], [b, c, z], [b, d, z], [a, d, z]]);
            m.clean_quad([[a, c, u], [a, d, u], [b, d, u], [b, c, u]]);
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
                    let q = if (s.0 > s.1) != flip { q } else { [q[3], q[2], q[1], q[0]] };
                    if (s.0 - s.1).abs() < 0.6 { m.clean_quad(q) } else { m.quad(q) }
                }
            }
        }
        m
    }
}

/// One operation's paths as thin bars: rapid moves, moves down or on a slope, and cuts. Beyond
/// `limit` bars only the deepest of passes above each other are drawn; the flag says so.
pub fn paths(moves: &[Move], width: f64, limit: usize) -> (Vec<Mesh>, bool) {
    type Bar = ([f64; 3], [f64; 3]);
    let place = |a: [f64; 3], b: [f64; 3]| [a[0], a[1], b[0], b[1]].map(|v| (v * 10.0).round() as i32);
    let mut deepest = std::collections::HashMap::new();
    for w in moves.windows(2) {
        let (a, b) = (w[0].to(), w[1].to());
        let z = deepest.entry(place(a, b)).or_insert(f64::MAX);
        *z = a[2].min(b[2]).min(*z);
    }
    let collect = |all: bool| {
        let mut groups: [(&str, [f64; 3], Vec<Bar>); 3] =
            [("Eilgang", [0.95, 0.80, 0.10], vec![]), ("Eintauchen", [0.85, 0.15, 0.15], vec![]), ("Schnitt", [0.10, 0.40, 0.95], vec![])];
        let mut at: Option<[f64; 3]> = None;
        for m in moves {
            let to = m.to();
            let from = at.unwrap_or(to);
            at = Some(to);
            let group = match m {
                Move::Rapid(_) => 0,
                _ if from[2] - to[2] > 1e-6 => 1,
                _ => 2,
            };
            if !all && deepest.get(&place(from, to)).is_some_and(|z| from[2].min(to[2]) > z + 1e-3) {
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
                    groups[group].2.push(bar);
                }
            }
        }
        groups
    };
    let size = |g: &[(&str, [f64; 3], Vec<Bar>); 3]| g.iter().map(|g| g.2.len()).sum::<usize>();
    let mut groups = collect(true);
    let reduced = size(&groups) > limit;
    if reduced {
        groups = collect(false);
        // Still too many: every n-th, evenly.
        let every = size(&groups).div_ceil(limit).max(1);
        if every > 1 {
            groups.iter_mut().for_each(|g| g.2 = g.2.iter().step_by(every).copied().collect());
        }
    }
    let mut out = Vec::new();
    for (name, color, bars) in groups {
        // Small enough for one call each.
        for (i, chunk) in bars.chunks(2500).enumerate() {
            let name = if i == 0 { name.to_string() } else { format!("{name} {}", i + 1) };
            let mut m = Mesh { name, color, ..Mesh::default() };
            chunk.iter().for_each(|(a, b)| bar(&mut m, *a, *b, width));
            out.push(m);
        }
    }
    (out, reduced)
}

/// A tool as a solid with its tip at `at`.
pub fn tool_mesh(tool: &Tool, at: [f64; 3], length: f64) -> Mesh {
    let mut m = Mesh { name: "Werkzeug".into(), color: [0.75, 0.75, 0.80], ..Mesh::default() };
    const N: u32 = 24;
    let r = tool.diameter / 2.0;
    let mut profile: Vec<(f64, f64)> = match tool.form {
        Shape::Flat => vec![(r, 0.0)],
        Shape::Ball => (1..=8).map(|k| (r * (k as f64 / 8.0 * std::f64::consts::FRAC_PI_2).sin(), 0.0)).map(|(d, _)| (d, tool.form.rise(r, d))).collect(),
        Shape::Bull(c) => std::iter::once((r - c, 0.0)).chain((1..=6).map(|k| r - c + c * (k as f64 / 6.0 * std::f64::consts::FRAC_PI_2).sin()).map(|d| (d, tool.form.rise(r, d)))).collect(),
        Shape::Cone { tip, .. } => vec![(tip, 0.0), (r, tool.form.rise(r, r))],
        Shape::Under { slope, height, neck } => vec![(r, 0.0), (r - slope * height, height), (neck, height)],
    };
    profile.retain(|p| p.0 > 1e-6);
    let flutes = tool.flute_length.min(length).max(profile[profile.len() - 1].1);
    match tool.form {
        Shape::Under { neck, .. } => profile.push((neck, length.max(flutes + 0.1))),
        _ => profile.push((r, flutes)),
    }
    if length > flutes + 0.1 && !matches!(tool.form, Shape::Under { .. }) {
        profile.extend([(tool.shank / 2.0, flutes), (tool.shank / 2.0, length)]);
    }
    m.points.push(at);
    for (d, z) in &profile {
        for k in 0..N {
            let (s, c) = (k as f64 / N as f64 * std::f64::consts::TAU).sin_cos();
            m.points.push([at[0] + d * c, at[1] + d * s, at[2] + z]);
        }
    }
    let rings = profile.len() as u32;
    for k in 0..N {
        let n = (k + 1) % N;
        m.triangles.push([0, 1 + n, 1 + k]);
        for ring in 0..rings - 1 {
            let (a, b) = (1 + ring * N, 1 + (ring + 1) * N);
            m.triangles.extend([[a + k, a + n, b + n], [a + k, b + n, b + k]]);
        }
    }
    let lid = m.points.len() as u32;
    m.points.push([at[0], at[1], at[2] + length]);
    let last = 1 + (rings - 1) * N;
    (0..N).for_each(|k| m.triangles.push([lid, last + k, last + (k + 1) % N]));
    m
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
    for k in 0..3 {
        let next = (k + 1) % 3;
        m.plain.extend([[n + k, n + next], [n + 3 + k, n + 3 + next], [n + k, n + 3 + k]]);
    }
}
