//! What a program leaves uncut: the areas that no operation has finished.

use crate::cam::Move;
use crate::auto::{self, Fit};
use crate::cam::{arc_seg, corner_rest};
use crate::drop::Shape;
use crate::geom::*;
use crate::job::{title, Path, Setup};
use crate::model::{Feature, Kind};
use crate::library::{self, BALL, BULL, DRILL, END, ENGRAVER, SPOT, V};
use crate::sim::Stock;
use crate::text;
use serde_json::Value;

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
pub(crate) fn beside(contour: &Loop, by: f64) -> Vec<P2> {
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
        if points.len() < 3 {
            return 0.0;
        }
        let heights = swept.heights(&points, s.stock_top);
        // Around a small cut-out the tabs can take more than half of the way.
        let tabs = swept.paths.iter().map(|q| q.tab_top).fold(f.to, f64::max) + THIN;
        let through = heights.iter().any(|z| *z <= f.to + THIN);
        let stands = middle(heights);
        if through && stands <= tabs { 0.0 } else { stands - f.to }
    })
}

/// Whether a cutter went around the part at all, be it beside a sheet that is no larger.
fn been_around(s: &Setup, swept: &Swept, aside: f64, f: &Feature) -> bool {
    let points = beside(&f.contour, -(aside + 0.3));
    let through = swept.heights(&points, s.stock_top).iter().filter(|z| **z <= f.to + THIN).count();
    4 * through > points.len()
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
    s.model.features.iter().filter(|f| f.kind == Kind::Cutout && !s.cut_out && beside_wall(s, &swept, aside, f, 1.0)[1] > THIN).collect()
}

/// A feature that is not finished.
pub struct Gap {
    /// Its place in the model's list.
    pub feature: usize,
    /// How high material stands, and whether only at the wall.
    pub stands: f64,
    pub edge: bool,
}

/// What a program leaves standing.
pub struct Left {
    pub open: Vec<Gap>,
    /// What still covers the part's top.
    pub top: Option<f64>,
    /// How high it stands on leaning and curved faces.
    pub slopes: Option<f64>,
    /// The places of the chamfers that are missing.
    pub chamfers: Vec<usize>,
    /// The places of the undercuts that no cutter has been under.
    pub undercuts: Vec<usize>,
}

/// What is unfinished on leaning and curved faces: how high it stands on average and at most.
pub fn slopes(s: &Setup, stock: &Stock) -> Option<(f64, f64)> {
    survey(s, stock).1
}

/// What stands on the part's top, and on what is not level.
fn survey(s: &Setup, stock: &Stock) -> (f64, Option<(f64, f64)>) {
    let (top, bottom) = (s.model.top, s.model.bottom);
    let (mut level, mut slopes) = (Vec::new(), Vec::new());
    let levels: Vec<f64> = s.model.features.iter().flat_map(|f| [f.from, f.to]).chain([bottom]).collect();
    // The cone at the end of a drilled hole is no slope to finish.
    let holes: Vec<(P2, f64, f64)> = s.model.features.iter().filter(|f| f.kind == Kind::Pocket).filter_map(|f| f.contour.circle().map(|(c, r)| (c, r, f.to))).collect();
    // A broken edge is none either: `left` looks at those on their own.
    let edges: Vec<([f64; 4], f64, f64, Vec<(P2, P2)>)> = s.model.chamfers.iter().filter(|c| auto::breaks_edge(c)).map(|c| {
        let wide = (c.high - c.low) * c.angle.to_radians().tan() + stock.cell;
        let lines: Vec<(P2, P2)> = c.edge.iter().flat_map(|e| {
            let n = chords(e, 0.02);
            (0..n).map(move |i| (e.at(i as f64 / n as f64), e.at((i + 1) as f64 / n as f64)))
        }).collect();
        let ends = || lines.iter().flat_map(|l| [l.0, l.1]);
        let (min, max) = (|k: usize| ends().map(|p| p[k]).fold(f64::MAX, f64::min) - wide, |k: usize| ends().map(|p| p[k]).fold(f64::MIN, f64::max) + wide);
        ([min(0), min(1), max(0), max(1)], c.low, wide, lines)
    }).collect();
    let on_edge = |p: P2, z: f64| edges.iter().any(|(b, low, wide, lines)| z > low - 0.02 && p[0] > b[0] && p[1] > b[1] && p[0] < b[2] && p[1] < b[3] && lines.iter().any(|l| point_seg(p, l.0, l.1) < *wide));
    let every = ((stock.nx * stock.ny) as f64 / 40_000.0).sqrt().ceil().max(1.0) as usize;
    for j in (0..stock.ny).step_by(every) {
        for i in (0..stock.nx).step_by(every) {
            let p = stock.center(i, j);
            // The highest near the cell's middle, or every steep place would seem to have some left.
            let part = s.part.height(p, 0.75 * stock.cell, Shape::Flat, f64::MIN);
            let left = stock.heights[j * stock.nx + i] - part;
            if part > top - 0.02 {
                level.push(left);
            } else if part > bottom + 0.05 && levels.iter().all(|z| (part - z).abs() > 0.02) && !holes.iter().any(|(c, r, to)| part < *to && dist(p, *c) < *r) && !on_edge(p, part) {
                slopes.push(left);
            }
        }
    }
    let mut above: Vec<f64> = slopes.iter().copied().filter(|l| *l > GROOVE).collect();
    above.sort_by(f64::total_cmp);
    let high = above.len();
    // A few cells lie right at a wall, and say how high that is.
    let most = above.get(high * 9 / 10).copied().unwrap_or(0.0);
    let area = high as f64 * (every as f64 * stock.cell).powi(2);
    let rough = slopes.len() >= 12 && (high * 5 > slopes.len() || area > 100.0 && high * 10 > slopes.len());
    let mean = slopes.iter().map(|l| l.max(0.0)).sum::<f64>() / slopes.len().max(1) as f64;
    (middle(level), rough.then_some((mean, most)))
}

/// What the program leaves standing. `stock` is what is there at its end.
pub fn left(s: &Setup, paths: &[Path], stock: &Stock) -> Left {
    let swept = Swept::new(s, paths);
    let aside = aside(paths);
    let mut open = Vec::new();
    for (feature, f) in s.model.features.iter().enumerate() {
        let side = if f.kind == Kind::Outline { -1.0 } else { 1.0 };
        if s.cut_out && matches!(f.kind, Kind::Outline | Kind::Cutout) {
            continue;
        }
        let stands = match f.kind {
            Kind::Island => continue,
            Kind::Pocket => [on_floor(s, f, &swept, stock); 2],
            Kind::Cutout | Kind::Outline => beside_wall(s, &swept, aside, f, side),
        };
        let tight = || f.kind != Kind::Pocket && stretch_left(s, &swept, paths, f, side);
        if stands[0] > THIN || tight() {
            open.push(Gap { feature, stands: stands[0], edge: stands[1] <= THIN || f.kind == Kind::Outline && been_around(s, &swept, aside, f) });
        }
    }
    let (above, slopes) = survey(s, stock);
    let missing = |c: &crate::model::Chamfer| {
        let (high, slope) = (c.high - c.low, c.angle.to_radians().tan());
        // Half way up the slope, which lies on the left of its lower edge.
        let points: Vec<P2> = c.edge.iter().map(|e| {
            let v = e.tangent(0.5);
            add(e.at(0.5), [-v[1], v[0]], 0.5 * high * slope)
        }).collect();
        // From this side it may lie under something else.
        let hidden = points.iter().filter(|p| s.part.height(**p, 1e-3, Shape::Flat, f64::MIN) > c.low + 0.5 * high + 0.1).count();
        2 * hidden < points.len() && middle(swept.heights(&points, s.stock_top)) > c.low + 0.8 * high
    };
    // Another one that is not done counts as a slope.
    let low = |c: &crate::model::Chamfer| slopes.is_none() || auto::breaks_edge(c);
    let chamfers = (0..s.model.chamfers.len()).filter(|i| low(&s.model.chamfers[*i]) && missing(&s.model.chamfers[*i])).collect();
    let undercuts = (0..s.model.undercuts.len()).filter(|i| !been_under(paths, &s.model.undercuts[*i])).collect();
    Left { open, undercuts, top: Some(above).filter(|l| s.stock_top > s.model.top + 0.05 && *l > 0.05), slopes: slopes.map(|l| l.1), chamfers }
}

/// Whether a cutter went along every wall that something hangs over.
fn been_under(paths: &[Path], u: &crate::model::Undercut) -> bool {
    let mut lines: Vec<(P2, P2, f64)> = Vec::new();
    for q in paths.iter().filter(|q| matches!(q.tool.form, Shape::Under { .. })) {
        for w in q.moves.windows(2).filter(|w| !matches!(w[1], Move::Rapid(_))) {
            let (a, b) = (w[0].to(), w[1].to());
            if (a[2] - u.to).abs() > 0.05 || (b[2] - u.to).abs() > 0.05 {
                continue;
            }
            let seg = match &w[1] {
                Move::Arc(_, c, cw, _) => arc_seg(a, b, *c, *cw),
                _ => Seg { a: [a[0], a[1]], b: [b[0], b[1]], bulge: 0.0 },
            };
            let n = chords(&seg, 0.01);
            lines.extend((0..n).map(|k| (seg.at(k as f64 / n as f64), seg.at((k + 1) as f64 / n as f64), q.tool.diameter / 2.0 + q.offset + 0.1)));
        }
    }
    u.hidden().all(|w| lines.iter().any(|l| point_seg(w.0.at(0.5), l.0, l.1) < l.2))
}

/// The cutter that an undercut needs, in words.
fn under_tool(u: &crate::model::Undercut) -> String {
    let (flat, steep) = u.angles();
    let (wide, high) = (crate::under::width(u), u.height());
    let most = if wide < 59.0 { format!(", höchstens {wide:.1} mm Durchmesser") } else { String::new() };
    match () {
        _ if steep - flat > 0.2 => "Ihre Wände haben verschiedene Winkel, das fräst kein Schritt".into(),
        _ if steep > 0.0 => format!("Dafür fehlt dir ein Schwalbenschwanzfräser mit {steep:.0}° je Seite{most} und mindestens {high:.1} mm Schneide"),
        _ => format!("Dafür fehlt dir ein T-Nutfräser{most}, höchstens {high:.1} mm hoch, der {:.1} mm über seinen Hals hinausragt", u.deep()),
    }
}

/// The names of the entries that mend something.
const REWORK: &str = "\"Reste fräsen\"";

fn named(t: &Value) -> String {
    format!("T{} ({} mm)", t["number"], t["diameter"])
}

/// Why a feature is not finished, and what helps. `own` are the tools the user has.
fn remedy(s: &Setup, paths: &[Path], f: &Feature, gap: &Gap, own: &[Value]) -> String {
    let used: Vec<&crate::cam::Tool> = paths.iter().map(|q| &q.tool).filter(|t| [END, BULL].contains(&t.kind.as_str())).collect();
    let mills = auto::mills(own);
    let does = |t: &&Value| matches!(auto::suits(s, f, t), Fit::Whole | Fit::Short);
    let drills = own.iter().filter(|t| text(t, "kind", "") == DRILL);
    let helper = mills.iter().copied().chain(drills).find(does);
    let thick = used.iter().filter(|t| crate::cam::reach(f, t.diameter).is_none_or(|r| r.left > 0.0)).map(|t| t.diameter).fold(f64::MAX, f64::min);
    let fits = used.iter().any(|t| crate::cam::reach(f, t.diameter).is_some_and(|r| r.left == 0.0));
    let why = match () {
        _ if fits && gap.edge => return "Dort lässt ein Schritt ein Aufmaß oder einen Versatz stehen".into(),
        _ if fits || thick == f64::MAX => "Noch kein Schritt fräst das".to_string(),
        _ => format!("Der {thick}-mm-Fräser passt dort nicht überall hin"),
    };
    if let Some(t) = helper {
        return format!("{why}. {REWORK} macht es mit {} fertig", named(t));
    }
    let drills = own.iter().filter(|t| text(t, "kind", "") == DRILL);
    let wide_enough = |t: &Value| text(t, "kind", "") == DRILL || crate::cam::reach(f, t["diameter"].as_f64().unwrap_or(0.0)).is_some_and(|r| r.left == 0.0);
    if let Some(t) = mills.iter().copied().chain(drills).find(|t| auto::suits(s, f, t) == Fit::Stubby && wide_enough(t)) {
        let limit = if auto::length(t) < t["reach"].as_f64().unwrap_or(f64::MAX) { "Seine Schneide ist nur" } else { "Er ist nur" };
        let end = if limit.starts_with("Er") { "ausgespannt" } else { "lang und der Schaft dicker" };
        return format!("{why}, und {} ist zu kurz: {limit} {:.1} mm {end}, nötig sind {:.1} mm", named(t), auto::length(t), auto::needs(s, f, t));
    }
    let drill = f.contour.circle().map(|(_, r)| format!("ein Bohrer mit {:.1} mm oder ", 2.0 * r)).unwrap_or_default();
    match auto::needed(f) {
        0.0 => format!("{why}. Die Stelle ist zu eng zum Fräsen"),
        d => format!("{why}. Dafür fehlt dir {drill}ein Fräser mit höchstens {d} mm"),
    }
}

/// What the program leaves standing, for people: what, why, and what helps.
pub fn unfinished(s: &Setup, paths: &[Path], stock: &Stock, own: &[Value]) -> Vec<String> {
    told(s, paths, &left(s, paths, stock), own)
}

pub fn told(s: &Setup, paths: &[Path], left: &Left, own: &[Value]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    // Those with the same remedy are told together.
    let mut groups: Vec<(String, Vec<String>)> = Vec::new();
    for g in &left.open {
        let f = &s.model.features[g.feature];
        if f.kind == Kind::Outline {
            let long = auto::mills(own).iter().any(|t| auto::reaches(t, auto::depth(s, f)));
            out.push(if g.edge { "An der Außenkontur bleibt etwas stehen, ein Aufmaß oder zu enge Stellen. \"Ansehen\" zeigt es orange".into() } else { "Die Außenkontur wird nicht bis unten gefräst, das Teil bleibt im Rohteil. ".to_string() + &if long { "Dafür gibt es \"Ausschneiden\"".into() } else { format!("Dafür fehlt dir ein Schaftfräser, der {:.1} mm tief kommt", auto::depth(s, f)) } });
            continue;
        }
        let how = if g.edge { "an der Wand bleibt etwas stehen".into() } else { format!("{:.1} mm stehen noch", g.stands) };
        let (name, help) = (format!("{} ({how})", title(f, s.model.top)), remedy(s, paths, f, g, own));
        match groups.iter_mut().find(|o| o.0 == help) {
            Some(o) => o.1.push(name),
            None => groups.push((help, vec![name])),
        }
    }
    out.dedup();
    for (k, (help, mut names)) in groups.into_iter().enumerate() {
        const SHOWN: usize = 4;
        let more = if names.len() > SHOWN { format!(" und {} weitere", names.len() - SHOWN) } else { String::new() };
        names.truncate(SHOWN);
        out.insert(k, format!("Nicht fertig gefräst: {}{more}. {help}", names.join("; ")));
    }
    for i in &left.undercuts {
        let u = &s.model.undercuts[*i];
        let fits = |t: &&Value| library::read(t).is_ok_and(|t| crate::under::fits(u, t.diameter / 2.0, t.form).is_ok());
        let help = own.iter().find(fits).map_or_else(|| under_tool(u), |t| format!("Dafür gibt es \"Grat- und T-Nut\" mit {}", named(t)));
        let line = format!("Unter dem Rand nicht gefräst: {}. {help}", crate::under::title(u, s.model.top));
        if !out.contains(&line) {
            out.push(line);
        }
    }
    if let Some(l) = left.top {
        out.push(format!("Das Aufmaß oben steht noch ({l:.2} mm). Dafür gibt es \"Oberfläche fräsen\""));
    }
    if let Some(most) = left.slopes {
        let help = match () {
            _ if paths.iter().any(|q| q.tool.kind == BALL) => "Ein kleinerer Bahnabstand oder Kugelfräser lässt weniger stehen",
            _ if own.iter().any(|t| text(t, "kind", "") == BALL) => "Dafür gibt es \"Form fein fräsen\"",
            _ => "Dafür fehlt dir ein Kugelfräser",
        };
        out.push(format!("Geneigte oder gewölbte Flächen sind nicht fertig (bis {most:.1} mm stehen noch). {help}"));
    }
    if let Some(i) = left.chamfers.first() {
        let whole = 2.0 * s.model.chamfers[*i].angle;
        let has = own.iter().any(|t| [V, ENGRAVER, SPOT].contains(&text(t, "kind", "")) && t["angle"].as_f64().is_some_and(|a| (a - whole).abs() < 0.2));
        let ball = own.iter().any(|t| text(t, "kind", "") == BALL);
        let help = match (has, ball) {
            (true, _) => "Dafür gibt es \"Kante anfasen\"".to_string(),
            (_, true) => format!("Dafür fehlt dir ein V-Fräser mit {whole:.0}°. Mit deinem Kugelfräser geht es auch, mit \"Form fein fräsen\""),
            _ => format!("Dafür fehlt dir ein V-Fräser mit {whole:.0}°"),
        };
        out.push(format!("{} Fase(n) oder Senkung(en) sind nicht gefräst. {help}", left.chamfers.len()));
    }
    out
}

/// Inner corners that stay round because of the cutter, and the one that gets further, if there is one.
pub fn rounded(s: &Setup, paths: &[Path], own: &[Value]) -> Option<String> {
    let (t, n, r) = auto::sharper(s, paths, own)?;
    let corners = if n == 1 { "1 Innenecke bleibt".to_string() } else { format!("{n} Innenecken bleiben") };
    Some(format!("{corners} rund (Radius {r} mm), weil der {}-mm-Fräser nicht weiter hineinkommt. {REWORK} macht sie mit {} enger", 2.0 * r, named(t)))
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
