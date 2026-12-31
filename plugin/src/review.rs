//! What a program leaves uncut: the areas that no operation has finished.

use crate::cam::Move;
use crate::cam::{arc_seg, corner_rest};
use crate::drop::Shape;
use crate::geom::*;
use crate::job::{title, Path, Setup};
use crate::model::{Feature, Kind};
use crate::sim::Stock;

/// Thinner than this is an allowance on a floor or the picture's rounding.
const THIN: f64 = 0.1;

/// So much on a slope is more than the grooves that finishing leaves.
const GROOVE: f64 = 0.35;

/// The movements that cut, and which of them come near a place.
struct Swept<'a> {
    paths: &'a [Path],
    origin: P2,
    cell: f64,
    nx: usize,
    ny: usize,
    /// For each square the path and the place in it.
    cells: Vec<Vec<(u16, u32)>>,
}

/// One movement: from where, what, the cutter's radius and form.
struct Cut<'a> {
    from: [f64; 3],
    by: &'a Move,
    r: f64,
    form: Shape,
}

impl Cut<'_> {
    /// The square that the cutter covers: `[min x, min y, max x, max y]`.
    fn bbox(&self) -> [f64; 4] {
        let (a, b) = (self.from, self.by.to());
        let mut out = [a[0].min(b[0]), a[1].min(b[1]), a[0].max(b[0]), a[1].max(b[1])];
        if let Move::Arc(_, c, ..) = self.by {
            let r = dist([a[0], a[1]], *c);
            out = [c[0] - r, c[1] - r, c[0] + r, c[1] + r];
        }
        [out[0] - self.r, out[1] - self.r, out[2] + self.r, out[3] + self.r]
    }
    /// How high material may still stand at `p` after it.
    fn left(&self, p: P2) -> Option<f64> {
        let (from, to) = (self.from, self.by.to());
        let Move::Arc(_, c, cw, _) = self.by else { return self.form.left(self.r, from, to, p) };
        let seg = arc_seg(from, to, *c, *cw);
        let n = chords(&seg, 0.05);
        let at = |k: usize| {
            let t = k as f64 / n as f64;
            let q = seg.at(t);
            [q[0], q[1], from[2] + (to[2] - from[2]) * t]
        };
        (0..n).filter_map(|k| self.form.left(self.r, at(k), at(k + 1), p)).min_by(f64::total_cmp)
    }
}

impl<'a> Swept<'a> {
    fn new(s: &Setup, paths: &'a [Path]) -> Swept<'a> {
        let (w, h) = (s.stock[2] - s.stock[0], s.stock[3] - s.stock[1]);
        let cell = (w.max(h) / 100.0).max(2.0);
        let (nx, ny) = ((w / cell) as usize + 1, (h / cell) as usize + 1);
        let mut swept = Swept { paths, origin: [s.stock[0], s.stock[1]], cell, nx, ny, cells: vec![vec![]; nx * ny] };
        for (q, path) in paths.iter().enumerate() {
            for i in 0..path.moves.len() {
                let Some(cut) = swept.cut(q as u16, i as u32) else { continue };
                let b = cut.bbox();
                let (x0, y0) = swept.square([b[0], b[1]]);
                let (x1, y1) = swept.square([b[2], b[3]]);
                for y in y0..=y1 {
                    for x in x0..=x1 {
                        swept.cells[y * nx + x].push((q as u16, i as u32));
                    }
                }
            }
        }
        swept
    }
    /// The nearest square of the grid.
    fn square(&self, p: P2) -> (usize, usize) {
        let index = |k: usize, n: usize| (((p[k] - self.origin[k]) / self.cell).max(0.0) as usize).min(n - 1);
        (index(0, self.nx), index(1, self.ny))
    }
    fn cut(&self, q: u16, i: u32) -> Option<Cut<'a>> {
        let (path, i) = (&self.paths[q as usize], i as usize);
        let by = &path.moves[i];
        let from = if i > 0 { path.moves[i - 1].to() } else { by.to() };
        (!matches!(by, Move::Rapid(_))).then(|| Cut { from, by, r: path.tool.diameter / 2.0, form: path.tool.form })
    }
    /// The cuts that come into the square with `p` in it; `p` may lie beside all of them.
    fn near(&self, p: P2) -> impl Iterator<Item = Cut<'a>> + '_ {
        let (x, y) = self.square(p);
        self.cells[y * self.nx + x].iter().rev().filter_map(|(q, i)| self.cut(*q, *i))
    }
    /// How high material still stands at each of these points.
    fn heights(&self, points: &[P2], top: f64) -> Vec<f64> {
        points.iter().map(|p| {
            let over = |b: [f64; 4]| p[0] >= b[0] && p[0] <= b[2] && p[1] >= b[1] && p[1] <= b[3];
            let mut z = top;
            // The last cuts are mostly the deepest, and leave the others nothing to do.
            for c in self.near(*p) {
                if c.from[2].min(c.by.to()[2]) < z && over(c.bbox()) {
                    z = z.min(c.left(*p).unwrap_or(z));
                }
            }
            z
        }).collect()
    }
}

fn middle(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v.get(v.len() / 2).copied().unwrap_or(0.0)
}

/// Points beside a contour at even distances, `by` to its left, where a counter-clockwise one has
/// its inside.
fn beside(contour: &Loop, by: f64) -> Vec<P2> {
    let whole = contour.length();
    let n = whole.clamp(24.0, 600.0) as usize;
    (0..n).map(|k| {
        let (p, v) = contour.along(whole * (k as f64 + 0.5) / n as f64);
        add(p, [-v[1], v[0]], by)
    }).collect()
}

/// Whether a drill of the hole's size went down to its floor. Its point leaves a cone there.
fn drilled(f: &Feature, swept: &Swept) -> bool {
    f.contour.circle().is_some_and(|(c, r)| swept.near(c).any(|q| {
        let point = matches!(q.form, Shape::Cone { angle, .. } if angle > 100.0);
        let to = q.by.to();
        point && q.r > 0.9 * r && dist([q.from[0], q.from[1]], [to[0], to[1]]) < 1e-6 && dist([to[0], to[1]], c) < 0.05 && q.from[2].min(to[2]) < f.to + THIN
    }))
}

/// How high material stands on a pocket's floor, or 0 where it is done. Strips along the walls,
/// where the cutter does not reach into the corners or leaves an allowance, do not count.
fn on_floor(s: &Setup, f: &Feature, swept: &Swept, stock: &Stock) -> f64 {
    if drilled(f, swept) {
        return 0.0;
    }
    let b = f.contour.bbox();
    let area = (b[2] - b[0]) * (b[3] - b[1]);
    // A coarse picture of the stock is good for large floors only; small ones are looked at exactly.
    let mut step = (area / 4000.0).sqrt();
    let coarse = step >= stock.cell;
    if !coarse {
        step = (area / 1000.0).sqrt().max(0.02);
    }
    let (nx, ny) = (((b[2] - b[0]) / step).ceil() as usize, ((b[3] - b[1]) / step).ceil() as usize);
    let mut points: Vec<(P2, f64)> = Vec::new();
    let edges = || std::iter::once(&f.contour).chain(&f.islands);
    for k in 0..nx * ny {
        let mut p = [b[0] + ((k % nx) as f64 + 0.5) * step, b[1] + ((k / nx) as f64 + 0.5) * step];
        if coarse {
            let index = |v: f64, k: usize, n: usize| (((v - stock.origin[k]) / stock.cell).max(0.0) as usize).min(n - 1);
            p = stock.center(index(p[0], 0, stock.nx), index(p[1], 1, stock.ny));
        }
        // Deeper pockets and holes in this one are looked at on their own.
        let floor = (s.part.height(p, 1e-3, Shape::Flat, s.model.bottom) - f.to).abs() < 0.05;
        if floor && f.contour.contains(p) && !f.islands.iter().any(|i| i.contains(p)) {
            points.push((p, edges().map(|e| e.nearest(p).0).fold(f64::MAX, f64::min)));
        }
    }
    // The widest cutter that came down to the floor, as seen at a few places of it.
    let some = points.iter().step_by((points.len() / 100).max(1));
    let widest = some.flat_map(|p| swept.near(p.0)).filter(|q| q.from[2].min(q.by.to()[2]) < f.to + THIN).map(|q| q.r).fold(0.0, f64::max);
    let far = points.iter().map(|p| p.1).fold(0.0, f64::max);
    let strip = (0.3 * widest + 0.3).min(0.5 * far);
    points.retain(|p| p.1 >= strip);
    let places: Vec<P2> = points.iter().map(|p| p.0).collect();
    let heights: Vec<f64> = if coarse {
        places.iter().map(|p| stock.heights[((p[1] - stock.origin[1]) / stock.cell) as usize * stock.nx + ((p[0] - stock.origin[0]) / stock.cell) as usize]).collect()
    } else {
        swept.heights(&places, s.stock_top)
    };
    let stands: Vec<f64> = heights.iter().map(|z| z - f.to).filter(|h| *h > THIN).collect();
    // What it has to leave in sharp corners does not count, whichever points happen to lie in it.
    let corners: f64 = corner_rest(&f.contour, widest) + f.islands.iter().map(|i| corner_rest(&i.reversed(), widest)).sum::<f64>();
    let enough = ((widest * widest + 1.5 * corners) / (step * step) + if corners > 1.5 * widest * widest { 3.0 } else { 0.0 }).min(0.25 * places.len() as f64);
    if stands.len() as f64 > enough { middle(stands) } else { 0.0 }
}

/// An offset leaves something at the walls on purpose.
fn aside(paths: &[Path]) -> f64 {
    paths.iter().map(|q| q.offset).fold(0.0, f64::max)
}

/// How high material stands beside a contour, right at it and a little away from it. `side` is 1
/// inside and -1 outside.
fn beside_wall(s: &Setup, swept: &Swept, aside: f64, f: &Feature, side: f64) -> [f64; 2] {
    let b = f.contour.bbox();
    let most = 0.45 * (b[2] - b[0]).min(b[3] - b[1]);
    [0.3, 2.4].map(|by| {
        let by = if side > 0.0 { (aside + by).min(most) } else { aside + by };
        let mut points = beside(&f.contour, side * by);
        // Where the sheet ends at the part there is nothing to cut.
        points.retain(|p| p[0] > s.stock[0] && p[0] < s.stock[2] && p[1] > s.stock[1] && p[1] < s.stock[3]);
        if points.len() < 3 { 0.0 } else { middle(swept.heights(&points, s.stock_top)) - f.to }
    })
}

/// Whether a longer stretch of a wall was not reached, as in a slot that is narrower than the
/// cutter. Inner corners are shorter, and tabs are lower.
fn stretch_left(s: &Setup, swept: &Swept, paths: &[Path], f: &Feature, side: f64) -> bool {
    let by = aside(paths) + 0.3;
    let points = beside(&f.contour, side * by);
    let tabs = paths.iter().map(|q| q.tab_top).fold(f.to, f64::max) + THIN;
    let inside = |p: &P2| p[0] > s.stock[0] && p[0] < s.stock[2] && p[1] > s.stock[1] && p[1] < s.stock[3];
    let open: Vec<bool> = points.iter().zip(swept.heights(&points, s.stock_top)).map(|(p, z)| z > tabs && inside(p)).collect();
    let widest = points.iter().step_by(1 + points.len() / 100).flat_map(|p| swept.near(*p)).filter(|q| q.from[2].min(q.by.to()[2]) < f.to + THIN).map(|q| q.r).fold(0.0, f64::max);
    let (mut run, mut most) = (0, 0);
    // Twice around, as one may go over the contour's start.
    for o in open.iter().chain(&open) {
        run = if *o { run + 1 } else { 0 };
        most = most.max(run);
    }
    most.min(open.len()) as f64 * f.contour.length() / open.len() as f64 > 5.0 * widest
}

/// The cut-outs that nothing cuts free.
pub fn forgotten<'a>(s: &'a Setup, paths: &[Path]) -> Vec<&'a Feature> {
    let (swept, aside) = (Swept::new(s, paths), aside(paths));
    s.model.features.iter().filter(|f| f.kind == Kind::Cutout && beside_wall(s, &swept, aside, f, 1.0)[1] > THIN).collect()
}

/// What the program leaves standing, for people. `stock` is what is there at its end.
pub fn unfinished(s: &Setup, paths: &[Path], stock: &Stock) -> Vec<String> {
    let swept = Swept::new(s, paths);
    let (top, bottom) = (s.model.top, s.model.bottom);
    let mut out = Vec::new();
    let aside = aside(paths);
    let mut open: Vec<String> = Vec::new();
    for f in &s.model.features {
        let stands = match f.kind {
            Kind::Island => continue,
            Kind::Pocket => [on_floor(s, f, &swept, stock); 2],
            Kind::Cutout => beside_wall(s, &swept, aside, f, 1.0),
            Kind::Outline => beside_wall(s, &swept, aside, f, -1.0),
        };
        let side = if f.kind == Kind::Outline { -1.0 } else { 1.0 };
        let tight = || f.kind != Kind::Pocket && stretch_left(s, &swept, paths, f, side);
        match (stands[0] > THIN || tight(), stands[1] > THIN, f.kind) {
            (false, ..) => {}
            (_, true, Kind::Outline) => out.push("Die Außenkontur wird nicht bis unten gefräst, das Teil bleibt im Rohteil".into()),
            (_, false, Kind::Outline) => out.push("An der Außenkontur bleibt etwas stehen, ein Aufmaß oder zu enge Stellen".into()),
            (_, true, _) => open.push(format!("{} ({:.1} mm stehen noch)", title(f, top), stands[0])),
            (_, false, _) => open.push(format!("{} (an der Wand bleibt etwas stehen)", title(f, top))),
        }
    }
    out.dedup();
    if !open.is_empty() {
        const SHOWN: usize = 4;
        let more = if open.len() > SHOWN { format!(" und {} weitere", open.len() - SHOWN) } else { String::new() };
        open.truncate(SHOWN);
        out.insert(0, format!("Nicht fertig gefräst: {}{more}", open.join("; ")));
    }
    // The top, and what is not level.
    let (mut level, mut slopes) = (Vec::new(), Vec::new());
    let levels: Vec<f64> = s.model.features.iter().flat_map(|f| [f.from, f.to]).chain([bottom]).collect();
    // The cone at the end of a drilled hole is no slope to finish.
    let holes: Vec<(P2, f64, f64)> = s.model.features.iter().filter(|f| f.kind == Kind::Pocket).filter_map(|f| f.contour.circle().map(|(c, r)| (c, r, f.to))).collect();
    let every = ((stock.nx * stock.ny) as f64 / 40_000.0).sqrt().ceil().max(1.0) as usize;
    for j in (0..stock.ny).step_by(every) {
        for i in (0..stock.nx).step_by(every) {
            let p = stock.center(i, j);
            // The highest near the cell's middle, or every steep place would seem to have some left.
            let part = s.part.height(p, 0.75 * stock.cell, Shape::Flat, f64::MIN);
            let left = stock.heights[j * stock.nx + i] - part;
            if part > top - 0.02 {
                level.push(left);
            } else if part > bottom + 0.05 && levels.iter().all(|z| (part - z).abs() > 0.02) && !holes.iter().any(|(c, r, to)| part < *to && dist(p, *c) < *r) {
                slopes.push(left);
            }
        }
    }
    let left = middle(level);
    if s.stock_top > top + 0.05 && left > 0.05 {
        out.push(format!("Das Aufmaß oben steht noch ({left:.2} mm)"));
    }
    let most = slopes.iter().copied().fold(0.0, f64::max);
    let high = slopes.iter().filter(|l| **l > GROOVE).count();
    let area = high as f64 * (every as f64 * stock.cell).powi(2);
    if slopes.len() >= 12 && (high * 5 > slopes.len() || area > 100.0 && high * 10 > slopes.len()) {
        out.push(format!("Geneigte oder gewölbte Flächen sind nicht fertig (bis {most:.1} mm stehen noch)"));
    } else {
        let missing = |c: &&crate::model::Chamfer| {
            let (high, slope) = (c.high - c.low, c.angle.to_radians().tan());
            // Half way up the slope, which lies on the left of its lower edge.
            let points: Vec<P2> = c.edge.iter().map(|e| {
                let v = e.tangent(0.5);
                add(e.at(0.5), [-v[1], v[0]], 0.5 * high * slope)
            }).collect();
            middle(swept.heights(&points, s.stock_top)) > c.low + 0.8 * high
        };
        let n = s.model.chamfers.iter().filter(missing).count();
        if n > 0 {
            out.push(format!("{n} Fase(n) oder Senkung(en) sind nicht gefräst"));
        }
    }
    out
}

/// How deep the cutter's middle runs in solid material over a longer way, or 0. A finishing cut or
/// a chamfer has no steps down, so the material has to be gone already. `most` is how high it may
/// still stand at a place over a cutter with its tip at a height.
pub fn plunges_in(moves: &[Move], stock: &Stock, r: f64, most: &dyn Fn(P2, f64) -> f64) -> f64 {
    let (mut way, mut deepest) = (0.0, 0.0_f64);
    let mut at = moves.first().map(Move::to).unwrap_or_default();
    for m in moves {
        let to = m.to();
        let from = std::mem::replace(&mut at, to);
        let seg = match m {
            Move::Rapid(_) => continue,
            Move::Arc(_, c, cw, _) => arc_seg(from, to, *c, *cw),
            Move::Line(..) => Seg { a: [from[0], from[1]], b: [to[0], to[1]], bulge: 0.0 },
        };
        let n = (seg.len() / stock.cell.max(0.5)).ceil().max(1.0) as usize;
        for k in 0..n {
            let t = (k as f64 + 0.5) / n as f64;
            let z = (from[2] + (to[2] - from[2]) * t).max(stock.bottom);
            let stands = stock.highest(seg.at(t), (0.3 * r).max(0.75 * stock.cell));
            if stands > most(seg.at(t), z) {
                way += seg.len() / n as f64;
                deepest = deepest.max(stands - z);
            }
        }
    }
    if way > 4.0 * r { deepest } else { 0.0 }
}
