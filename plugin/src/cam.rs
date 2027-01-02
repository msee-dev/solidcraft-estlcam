//! Turns one operation at a time into tool movements.

use crate::drop::{Part, Shape as Form};
use crate::geom::*;
use crate::model::{Chamfer, Feature, Kind};
use crate::sim::Stock;
use cavalier_contours::polyline::{PlineSource, PlineSourceMut, PlineVertex, Polyline};
use cavalier_contours::shape_algorithms::{Shape, ShapeOffsetOptions};
use std::collections::HashMap;
use std::f64::consts::TAU;

/// How much closer than its radius the cutter may run to a wall, so a slot as wide as the cutter
/// still has a path.
pub const FIT: f64 = 0.005;
/// How far above the material a rapid move down stops.
pub const CLEAR: f64 = 1.0;

#[derive(Clone, Debug)]
pub struct Tool {
    pub number: u32,
    pub name: String,
    /// The library's type.
    pub kind: String,
    pub form: Form,
    pub diameter: f64,
    pub rpm: u32,
    pub flute_length: f64,
    pub shank: f64,
    /// The number of cutting edges and the article number, where they are known.
    pub flutes: Option<f64>,
    pub article: String,
    /// From the tip to the collet.
    pub reach: f64,
}

impl Tool {
    /// Whether it is the same piece of metal, however fast it turns and whatever it is called.
    pub fn same_as(&self, o: &Tool) -> bool {
        let sizes = |t: &Tool| [t.diameter, t.flute_length, t.shank, t.reach];
        let flutes = self.flutes.is_none() || o.flutes.is_none() || self.flutes == o.flutes;
        let article = self.article.is_empty() || o.article.is_empty() || self.article == o.article;
        self.kind == o.kind && self.form == o.form && sizes(self) == sizes(o) && flutes && article
    }
}

/// How the cutter comes onto a wall, or leaves it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Way {
    /// Finishing takes an arc where it fits; roughing starts on the wall itself.
    Auto,
    /// On the wall itself.
    Wall,
    /// An arc of this radius over this angle.
    Arc(f64, f64),
    /// A line of this length, at this angle to the wall.
    Line(f64, f64),
    /// A line from or to this point.
    Point(P2),
}

/// Which inner corners to free, so that a sharp-edged counterpart fits.
#[derive(Clone, Debug)]
pub enum Relief {
    None,
    /// Those between these angles, in degrees.
    Between(f64, f64),
    /// Those at these points.
    At(Vec<P2>),
}

/// An inner corner that is freed: the corner of the cutter's path, and how far the cutter goes on
/// from there until its rim is at the walls' corner.
#[derive(Clone, Copy, Debug)]
pub struct Corner {
    pub at: P2,
    pub end: P2,
    /// How much it gets into either wall for each mm of that way, at most.
    pub into: f64,
    /// Where the feature starts, how high the stock stands in the corner, and how deep it was freed.
    pub from: f64,
    pub high: f64,
    pub low: f64,
}

/// How an operation cuts. Lengths in mm, feeds in mm/min.
#[derive(Clone, Debug)]
pub struct Cut {
    pub tool: Tool,
    pub feed: f64,
    pub plunge: f64,
    pub step_down: f64,
    pub step_over: f64,
    pub climb: bool,
    /// Adaptive clearing: the widest cut, and the step down where a cut is wide anyway.
    pub load: f64,
    pub slot_down: f64,
    /// Left on walls and on floors.
    pub wall_stock: f64,
    pub floor_stock: f64,
    /// Whether it clears, and whether it goes along the walls afterwards.
    pub roughs: bool,
    pub finishes: bool,
    /// What clearing leaves on the walls: this much for each of so many passes along them.
    pub finish_stock: f64,
    pub finish_passes: usize,
    pub finish_feed: f64,
    /// Their steps down; infinite: at full depth.
    pub finish_down: f64,
    /// The slope of a ramp into the material; infinite: straight down.
    pub ramp: f64,
    /// The radius of the arcs onto and off a finished wall.
    pub lead: f64,
    pub on: Way,
    pub off: Way,
    /// How far a path along a wall goes on past its start.
    pub overlap: f64,
    /// Where contours begin, and where their tabs are; without any, both are chosen.
    pub starts: Vec<P2>,
    pub tab_spots: Vec<P2>,
    pub relief: Relief,
    pub through: f64,
    pub tabs: usize,
    pub tab_width: f64,
    pub tab_height: f64,
    pub peck: f64,
    /// Where the material starts, and where rapid moves sideways are safe.
    pub top: f64,
    pub safe: f64,
}

impl Cut {
    /// What clearing leaves for finishing.
    fn extra(&self) -> f64 {
        self.finish_stock * self.finish_passes as f64
    }
    fn levels(&self, from: f64, to: f64) -> Vec<f64> {
        if self.finish_down.is_finite() { passes(from, to, self.finish_down) } else { vec![to] }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Move {
    Rapid([f64; 3]),
    Line([f64; 3], f64),
    /// To the point, around the centre, clockwise or not, at the feed. The height changes evenly.
    Arc([f64; 3], P2, bool, f64),
}

impl Move {
    pub fn to(&self) -> [f64; 3] {
        match self {
            Move::Rapid(p) | Move::Line(p, _) | Move::Arc(p, ..) => *p,
        }
    }
}

/// The arc segment that a circular move makes from `from`.
pub fn arc_seg(from: [f64; 3], to: [f64; 3], c: P2, cw: bool) -> Seg {
    let a = (from[1] - c[1]).atan2(from[0] - c[0]);
    let b = (to[1] - c[1]).atan2(to[0] - c[0]);
    let mut sweep = if cw { a - b } else { b - a };
    if sweep <= 1e-12 {
        sweep += TAU;
    }
    let bulge = (sweep / 4.0).tan();
    Seg { a: [from[0], from[1]], b: [to[0], to[1]], bulge: if cw { -bulge } else { bulge } }
}

pub struct Out<'a> {
    pub c: &'a Cut,
    pub at: [f64; 3],
    pub moves: Vec<Move>,
    /// How much of the area the cutter does not get to, in mm².
    pub left: f64,
    /// The corners to free on the walls at hand, and from which height on they still stand.
    corners: Vec<Corner>,
    high: f64,
    /// All corners of the operation, and which of the points for them had one.
    pub freed: Vec<Corner>,
    pub met: Vec<bool>,
    /// What a round cutter leaves in the freed corners at hand beyond what `corner_rest` counts:
    /// that takes all walls for straight.
    bent: f64,
    /// Corners that should be freed but are too tight for the cutter.
    pub missed: Vec<P2>,
    /// The upper edge of the highest tab.
    pub tab_top: f64,
}

impl<'a> Out<'a> {
    pub fn new(c: &'a Cut, at: P2) -> Out<'a> {
        let met = if let Relief::At(spots) = &c.relief { vec![false; spots.len()] } else { vec![] };
        Out { c, at: [at[0], at[1], c.safe], moves: Vec::new(), left: 0.0, corners: Vec::new(), high: c.top, freed: Vec::new(), met, bent: 0.0, missed: Vec::new(), tab_top: f64::MIN }
    }
    pub fn push(&mut self, m: Move) {
        self.at = m.to();
        self.moves.push(m);
    }
    fn here(&self) -> P2 {
        [self.at[0], self.at[1]]
    }
    pub fn line(&mut self, p: P2, z: f64, feed: f64) {
        if dist(p, self.here()) > 1e-6 || (z - self.at[2]).abs() > 1e-6 {
            self.push(Move::Line([p[0], p[1], z], feed));
        }
    }
    /// Along `s`, while the height goes evenly to `z`.
    pub fn seg(&mut self, s: &Seg, z: f64, feed: f64) {
        if s.is_arc() {
            self.push(Move::Arc([s.b[0], s.b[1], z], s.center(), s.bulge < 0.0, feed));
        } else {
            self.line(s.b, z, feed);
        }
    }
    pub fn retract(&mut self) {
        if self.at[2] < self.c.safe - 1e-9 {
            self.push(Move::Rapid([self.at[0], self.at[1], self.c.safe]));
        }
    }
    /// Gives what was cut since move `first` this feed for finishing.
    fn refeed(&mut self, first: usize, feed: f64) {
        for m in &mut self.moves[first..] {
            if let Move::Line(_, f) | Move::Arc(_, _, _, f) = m {
                if *f == self.c.feed {
                    *f = feed;
                }
            }
        }
    }
    /// Frees the corner that the cutter is in, if it is one of those: on into it and back. What
    /// stands there is as high as the last step along the wall, so it may take several.
    fn free(&mut self) {
        let (p, z) = (self.here(), self.at[2]);
        let Some(i) = self.corners.iter().position(|k| dist(k.at, p) < 1e-3) else { return };
        let k = self.corners[i];
        let high = self.high.max(k.high);
        if high < z + 1e-6 {
            return;
        }
        self.corners[i].high = z;
        for f in self.freed.iter_mut().filter(|f| dist(f.at, p) < 1e-3 && dist(f.end, k.end) < 1e-3) {
            f.low = f.low.min(z);
        }
        for level in passes(high, z, self.c.step_down) {
            self.line(p, level, if level > self.at[2] { self.c.feed } else { self.c.plunge });
            self.line(k.end, level, self.c.feed);
            self.line(p, level, self.c.feed);
        }
    }
    /// Over `p` at the safe height, then down to `z`; from just above `from` at the feed.
    pub fn enter(&mut self, p: P2, from: f64, z: f64) {
        self.retract();
        self.push(Move::Rapid([p[0], p[1], self.c.safe]));
        let near = (from + CLEAR).min(self.c.safe);
        self.push(Move::Rapid([p[0], p[1], near]));
        self.line(p, z, self.c.plunge);
    }
}

/// Where a contour keeps tabs: spans of its length, and their upper edge.
#[derive(Clone, Default)]
struct Tabs {
    spans: Vec<(f64, f64)>,
    top: f64,
}

/// The radius of the level part under a cutter.
fn level(tool: &Tool) -> f64 {
    tool.diameter / 2.0 - if let Form::Bull(corner) = tool.form { corner } else { 0.0 }
}

/// A closed path by its length.
struct Track {
    segs: Vec<Seg>,
    ends: Vec<f64>,
    length: f64,
    tabs: Tabs,
}

impl Track {
    fn new(l: &Loop, tabs: Tabs) -> Track {
        let mut length = 0.0;
        let ends = l.0.iter().map(|s| {
            length += s.len();
            length
        });
        let ends: Vec<f64> = ends.collect();
        Track { segs: l.0.clone(), ends, length, tabs }
    }

    /// The way from `s0` to `s1` (lengths, `s1` may pass the end) in pieces between corners and the
    /// ends of tabs: where each begins and ends, and whether a tab is there.
    fn pieces(&self, s0: f64, s1: f64) -> Vec<(f64, f64, Seg, bool)> {
        let mut stops = vec![s0, s1];
        for lap in (s0 / self.length).floor() as i64..=(s1 / self.length).floor() as i64 {
            let base = lap as f64 * self.length;
            let tabs = self.tabs.spans.iter().flat_map(|t| [t.0, t.1]);
            stops.extend(self.ends.iter().copied().chain(tabs).map(|e| base + e).filter(|e| *e > s0 + 1e-7 && *e < s1 - 1e-7));
        }
        stops.sort_by(f64::total_cmp);
        let piece = |w: &[f64]| {
            let middle = ((w[0] + w[1]) / 2.0).rem_euclid(self.length);
            let i = self.ends.iter().position(|e| middle < *e).unwrap_or(self.segs.len() - 1);
            let (seg, end) = (&self.segs[i], self.ends[i]);
            let start = end - seg.len();
            let lap = (w[0] + w[1]) / 2.0 - middle;
            let t = |s: f64| ((s - lap - start) / seg.len()).clamp(0.0, 1.0);
            (w[0], w[1], seg.part(t(w[0]), t(w[1])), self.tabs.spans.iter().any(|s| middle > s.0 && middle < s.1))
        };
        stops.windows(2).filter(|w| w[1] - w[0] > 1e-7).map(piece).collect()
    }

    /// From the current height at `s` down to `z`, there and back along the way ahead: behind a tab
    /// the material is still whole.
    fn sink(&self, out: &mut Out, s: f64, z: f64) {
        let drop = out.at[2] - z;
        let at = s.rem_euclid(self.length);
        let next = self.tabs.spans.iter().map(|t| (t.0 - at).rem_euclid(self.length)).filter(|d| *d > 1e-6).fold(self.length, f64::min);
        let way = drop / out.c.ramp;
        let leg = (way / 2.0).min(next);
        if leg < 0.3 {
            return;
        }
        let runs = ((way / leg / 2.0 - 1e-6).ceil() * 2.0).min(MOST_RUNS);
        let (whole, top) = (leg * runs, out.at[2]);
        let feed = out.c.feed.min(out.c.plunge * whole.hypot(drop) / drop);
        let there: Vec<Seg> = self.pieces(s, s + leg).into_iter().map(|p| p.2).collect();
        let back: Vec<Seg> = there.iter().rev().map(Seg::reversed).collect();
        let mut gone = 0.0;
        for k in 0..runs as usize {
            for part in if k % 2 == 0 { &there } else { &back } {
                gone += part.len();
                out.seg(part, top - drop * (gone / whole).min(1.0), feed);
            }
        }
    }

    /// Runs from `s0` to `s1` (lengths, `s1` may pass the end) while the depth goes from `z0` to `z1`.
    fn run(&self, out: &mut Out, s0: f64, s1: f64, z0: f64, z1: f64, feed: f64) {
        let level = (z0 - z1).abs() < 1e-9;
        // Corners are freed once per depth: on the level way around.
        let whole = level && s1 - s0 > self.length - 1e-6;
        let depth = |s: f64| if s1 - s0 < 1e-12 { z1 } else { z0 + (z1 - z0) * ((s - s0) / (s1 - s0)).clamp(0.0, 1.0) };
        for (from, to, part, on_tab) in self.pieces(s0, s1) {
            let w = [from, to];
            let z = |s: f64| if on_tab { depth(s).max(self.tabs.top) } else { depth(s) };
            // Up onto a tab, or down behind it.
            let below = z(w[0]) < out.at[2] - 1e-6;
            if below {
                self.sink(out, w[0], z(w[0]));
            }
            let down = if below { out.c.plunge } else { feed };
            out.line(part.a, z(w[0]), down);
            if level || !on_tab || z(w[0]) == z(w[1]) {
                // On a ramp an arc becomes part of a helix.
                out.seg(&part, z(w[1]), feed);
                if whole && to < s0 + self.length + 1e-6 {
                    out.free();
                }
            } else {
                // Down to the tab's upper edge and level from there.
                let n = chords(&part, 0.01).max(part.len().ceil() as usize);
                for k in 1..=n {
                    let f = k as f64 / n as f64;
                    out.line(part.at(f), z(w[0] + (w[1] - w[0]) * f), feed);
                }
            }
        }
    }

    /// From the current height at its start down to `z`, then once around. Returns where it stops.
    fn pass(&self, out: &mut Out, s: f64, z0: f64, z: f64) -> f64 {
        let drop = z0 - z;
        if self.length < 0.1 {
            // No room to move: straight down.
            out.line(self.segs[0].a, z, out.c.plunge);
            for s in self.segs.iter().filter(|_| !out.corners.is_empty()).copied().collect::<Vec<_>>() {
                out.seg(&s, z, out.c.feed);
                out.free();
            }
            return 0.0;
        }
        let mut at = s;
        if drop > 1e-9 {
            let ramp = (drop / out.c.ramp).min(30.0 * self.length);
            // The vertical part of the feed stays within the plunge feed.
            let feed = out.c.feed.min(out.c.plunge * ramp.hypot(drop) / drop);
            self.run(out, at, at + ramp, z0, z, feed);
            at += ramp;
        }
        self.run(out, at, at + self.length, z, z, out.c.feed);
        (at + self.length).rem_euclid(self.length)
    }
}

/// The depths of the passes from `from` down to `to`.
fn passes(from: f64, to: f64, step: f64) -> Vec<f64> {
    let n = ((from - to) / step - 1e-6).ceil().max(1.0) as usize;
    (1..=n).map(|i| from + (to - from) * i as f64 / n as f64).collect()
}

pub(crate) fn offsets(shape: &Shape<f64>, by: f64) -> Shape<f64> {
    shape.parallel_offset(by, &ShapeOffsetOptions::default())
}

pub(crate) fn loops(shape: &Shape<f64>) -> Vec<Loop> {
    let all = shape.ccw_plines.iter().chain(&shape.cw_plines);
    all.map(|p| Loop::from_pline(&p.polyline)).filter(|l| !l.0.is_empty()).collect()
}

fn area(shape: &Shape<f64>) -> f64 {
    loops(shape).iter().map(Loop::area).sum()
}

/// The angle between the segments at the end of segment `i`, positive to the left.
fn turn(l: &Loop, i: usize) -> f64 {
    let (u, v) = (l.0[i].tangent(1.0), l.0[(i + 1) % l.0.len()].tangent(0.0));
    (u[0] * v[1] - u[1] * v[0]).atan2(u[0] * v[0] + u[1] * v[1])
}

/// What a round cutter of radius `r` has to leave in the sharp corners of `l`, on the side to its
/// left.
pub fn corner_rest(l: &Loop, r: f64) -> f64 {
    (0..l.0.len()).map(|i| corner_left(turn(l, i), r)).sum()
}

/// The same for one corner between straight walls.
fn corner_left(turn: f64, r: f64) -> f64 {
    if turn < 1e-3 { 0.0 } else { r * r * ((turn / 2.0).tan() - turn / 2.0) }
}

/// What a cutter of radius `r` at `at` leaves up to the wall `rim`, whose ends it touches.
fn beside_rim(at: P2, rim: &[P2], r: f64) -> f64 {
    let cross = |a: P2, b: P2| (a[0] - at[0]) * (b[1] - at[1]) - (a[1] - at[1]) * (b[0] - at[0]);
    let dot = |a: P2, b: P2| (a[0] - at[0]) * (b[0] - at[0]) + (a[1] - at[1]) * (b[1] - at[1]);
    let whole: f64 = rim.windows(2).map(|w| cross(w[0], w[1]) / 2.0).sum();
    let (a, b) = (rim[0], rim[rim.len() - 1]);
    (whole - r * r * cross(a, b).atan2(dot(a, b)) / 2.0).max(0.0)
}

/// How large an area is that lies `keep` inside `shape`, and how much of it a cutter does not get
/// to, sharp corners aside.
fn unreached(shape: &Shape<f64>, keep: f64, r: f64) -> (f64, f64) {
    let wanted = loops(&offsets(shape, keep));
    let whole: f64 = wanted.iter().map(Loop::area).sum();
    let corners: f64 = wanted.iter().map(|l| corner_rest(l, r)).sum();
    (whole, whole - area(&offsets(&offsets(shape, keep + r), -r)) - corners)
}

/// How well a round cutter gets into a feature: what it leaves in its narrow places, and in how many
/// sharp inner corners it leaves its own roundness, both in mm². `None` where it does not fit at all.
pub struct Reach {
    pub left: f64,
    pub corners: usize,
}

pub fn reach(f: &Feature, diameter: f64) -> Option<Reach> {
    let r = diameter / 2.0 - FIT;
    let sharp = |l: &Loop| (0..l.0.len()).filter(|&i| turn(l, i) > 0.35).count();
    if matches!(f.kind, Kind::Outline | Kind::Island) {
        let line = f.contour.to_pline();
        let around = line.parallel_offset(-r);
        let back: f64 = around.iter().filter(|p| p.area() > 0.0).flat_map(|p| p.parallel_offset(r)).map(|p: Polyline<f64>| p.area()).sum();
        let inward = f.contour.reversed();
        let left = back - f.contour.area() - corner_rest(&inward, r);
        return Some(Reach { left: if left > (f.contour.area() * 0.0005).max(0.5) { left } else { 0.0 }, corners: sharp(&inward) });
    }
    let mut borders = vec![run_out(&f.contour, &f.open, diameter / 2.0 + 0.5)?];
    borders.extend(f.islands.iter().map(Loop::reversed));
    let shape = Shape::from_plines(borders.iter().map(Loop::to_pline));
    let inner = offsets(&shape, r);
    if loops(&inner).is_empty() {
        return None;
    }
    // Where a wall meets an open side there is no corner.
    let n = f.contour.0.len();
    let is_open = |i: usize| f.open.get(i % n).copied().unwrap_or(false);
    let walls = (0..n).filter(|&i| !is_open(i) && !is_open(i + 1) && turn(&f.contour, i) > 0.35).count();
    let whole = area(&shape);
    let left = whole - area(&offsets(&inner, -r)) - borders.iter().map(|b| corner_rest(b, r)).sum::<f64>();
    Some(Reach { left: if left > (whole * 0.002).max(0.5) { left } else { 0.0 }, corners: walls + borders[1..].iter().map(sharp).sum::<usize>() })
}

/// The contour with its open stretches moved out by `by`, so the cutter clears the edge.
pub(crate) fn run_out(contour: &Loop, open: &[bool], by: f64) -> Option<Loop> {
    if !open.contains(&true) {
        return Some(contour.clone());
    }
    if !open.contains(&false) {
        let grown = contour.to_pline().parallel_offset(-by);
        return grown.iter().map(Loop::from_pline).max_by(|a, b| a.area().total_cmp(&b.area()));
    }
    let n = contour.0.len();
    let first = (0..n).find(|&i| !open[i] && open[(i + 1) % n])?;
    let at = |k: usize| (contour.0[(first + k) % n], open[(first + k) % n]);
    let mut out: Vec<Seg> = Vec::new();
    let mut k = 0;
    while k < n {
        let (seg, is_open) = at(k);
        if !is_open {
            out.push(seg);
            k += 1;
            continue;
        }
        let mut stretch = Polyline::new();
        let mut end = seg.a;
        while k < n && at(k).1 {
            let s = at(k).0;
            stretch.add_vertex(PlineVertex::new(s.a[0], s.a[1], s.bulge));
            end = s.b;
            k += 1;
        }
        stretch.add_vertex(PlineVertex::new(end[0], end[1], 0.0));
        let moved: Vec<Polyline<f64>> = stretch.parallel_offset(-by);
        let [moved] = &moved[..] else { return None };
        let moved = segs_of(moved);
        out.push(Seg { a: seg.a, b: moved.first()?.a, bulge: 0.0 });
        let last = moved.last()?.b;
        out.extend(moved);
        out.push(Seg { a: last, b: end, bulge: 0.0 });
    }
    Some(Loop(out))
}

/// An area to clear: outer borders counter-clockwise, islands clockwise.
struct Region {
    borders: Vec<Loop>,
    shape: Shape<f64>,
    walls: Grid,
}

impl Region {
    fn new(borders: Vec<Loop>, reach: f64) -> Region {
        let edges = borders.iter().flat_map(|l| {
            let p = l.points(0.01);
            (0..p.len()).map(|i| (p[i], p[(i + 1) % p.len()])).collect::<Vec<_>>()
        });
        Region { shape: Shape::from_plines(borders.iter().map(Loop::to_pline)), walls: Grid::new(edges, reach), borders }
    }

    /// Clears one level from `from` down to `z`, `keep` away from the walls, from the middle out.
    /// False when the cutter fits nowhere.
    /// `coarse` paths leave out corners of less than 0.01 mm.
    fn clear(&self, out: &mut Out, keep: f64, from: f64, z: f64, coarse: bool) -> bool {
        // In a sharp corner neighbouring paths are further apart: narrow the step so none is left.
        let sharp = self.borders.iter().flat_map(|l| (0..l.0.len()).map(|i| std::f64::consts::PI - turn(l, i).abs()));
        // Chords of a curve are no corners.
        let sharpest = sharp.filter(|a| *a < 2.6).fold(std::f64::consts::PI, f64::min);
        let r = out.c.tool.diameter / 2.0 - FIT;
        let reach = 0.95 * (level(&out.c.tool) - FIT).max(0.1 * r);
        let step = out.c.step_over.min(1.8 * r * (sharpest / 2.0).sin()).min(2.0 * reach).max(0.2 * r);
        let ring = |by: f64| -> Vec<Loop> {
            let all = loops(&offsets(&self.shape, by));
            if coarse { all.iter().map(straightened).filter(|l| l.0.len() > 2).collect() } else { all }
        };
        // No place is further from the walls than half the shorter side.
        let b = self.borders.iter().map(Loop::bbox).fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]);
        let deepest = (b[2] - b[0]).min(b[3] - b[1]) / 2.0;
        // New corners come up where rings from different borders meet, or a round one closes.
        let allowed = |ring: &[Loop]| {
            let turns = ring.iter().flat_map(|l| (0..l.0.len()).map(|i| std::f64::consts::PI - turn(l, i)));
            1.8 * r * (turns.filter(|a| *a < 2.6).fold(std::f64::consts::PI, f64::min) / 2.0).sin()
        };
        let mut rings: Vec<Vec<Loop>> = Vec::new();
        let mut by = r + keep;
        for _ in 0..20_000 {
            let mut next = if by > deepest { Vec::new() } else { ring(by) };
            // No further from the last ring than the cutter gets into them; within its own reach there
            // is nothing left between two rings, whatever their shape.
            let before = by - step;
            let mut wide = step;
            while !rings.is_empty() && wide > reach && !next.is_empty() {
                let most = allowed(&next).max(reach);
                if most > wide - 1e-3 {
                    break;
                }
                wide = most;
                by = before + wide;
                next = ring(by);
            }
            if let Some(last) = rings.last().filter(|_| step > reach) {
                // Where nothing follows inside a ring, its middle may be out of the cutter's reach.
                let ends: Vec<Loop> = last.iter().filter(|l| l.area() > 0.0 && !next.iter().any(|n| l.contains(n.0[0].a))).cloned().collect();
                let mut more = before + reach;
                while !ends.is_empty() && more < deepest {
                    let inner: Vec<Loop> = ring(more).into_iter().filter(|n| ends.iter().any(|l| l.contains(n.0[0].a))).collect();
                    if inner.is_empty() {
                        break;
                    }
                    rings.push(inner);
                    more += reach;
                }
            }
            if next.is_empty() {
                break;
            }
            rings.push(next);
            by += step;
        }
        let limit = r + keep - 0.02;
        let direct = |a: P2, b: P2| {
            let n = (dist(a, b) / 0.5).ceil().max(1.0) as usize;
            dist(a, b) < 4.0 * r && (0..=n).all(|i| self.walls.nearest(add(a, sub(b, a), i as f64 / n as f64), limit).is_none())
        };
        let mut down = false;
        out.high = from;
        for ring in rings.iter().rev() {
            let mut left: Vec<&Loop> = ring.iter().collect();
            while !left.is_empty() {
                let here = out.here();
                let near = |l: &Loop| l.0.iter().map(|s| dist(s.a, here)).fold(f64::MAX, f64::min);
                let i = (0..left.len()).min_by(|a, b| near(left[*a]).total_cmp(&near(left[*b]))).unwrap_or(0);
                let l = left.swap_remove(i);
                let l = if out.c.climb { l.clone() } else { l.reversed() }.started_near(here);
                let track = Track::new(&l, Tabs::default());
                let start = l.0[0].a;
                if down && direct(here, start) {
                    out.line(start, z, out.c.feed);
                    track.pass(out, 0.0, z, z);
                } else {
                    // Around a short ring a ramp takes many laps: a helix, where there is more room.
                    let short = (from - z) / out.c.ramp > 3.0 * track.length;
                    let room = if short { self.room(&l, r + keep).filter(|h| TAU * h.1 > track.length) } else { None };
                    let helix = room.map(|h| (h.0, h.1.min(0.9 * reach))).filter(|h| h.1 > 0.15);
                    if let Some((c, rho)) = helix {
                        crate::adaptive::helix(out, c, rho, from, z);
                    }
                    if helix.is_some() && direct(out.here(), start) {
                        out.line(start, z, out.c.feed);
                        track.pass(out, 0.0, z, z);
                    } else {
                        out.enter(start, from, from);
                        track.pass(out, 0.0, from, z);
                    }
                }
                down = true;
            }
        }
        !rings.is_empty()
    }

    /// The middle of a ring, and how far the cutter can move around it with `keep` to the walls.
    fn room(&self, ring: &Loop, keep: f64) -> Option<(P2, f64)> {
        let p = ring.points(0.05);
        let c = p.iter().fold([0.0, 0.0], |c, q| add(c, *q, 1.0 / p.len() as f64));
        let wall = self.borders.iter().map(|b| b.nearest(c).0).fold(f64::MAX, f64::min);
        (inside(&self.borders, c) && wall > keep).then_some((c, wall - keep))
    }

    /// Once along every wall at `z`, with arcs onto and off it, where the way is longer than `least`.
    #[allow(clippy::too_many_arguments)]
    fn finish(&self, out: &mut Out, stock: &mut Stock, keep: f64, least: f64, from: f64, z: f64, notes: &mut Vec<String>) {
        let r = out.c.tool.diameter / 2.0 - FIT + keep;
        for l in loops(&offsets(&self.shape, r)).into_iter().filter(|l| l.length() > least) {
            let l = if out.c.climb { l } else { l.reversed() };
            let free = |p: P2| self.walls.nearest(p, r - 0.02).is_none() && inside(&self.borders, p);
            finish(out, stock, &Wall { l, left: out.c.climb, free: &free, tabs: &[], outside: false, tab_top: z, start: None }, from, z, notes);
        }
    }
}

/// Goes along a wall at `z` to finish it; in steps where roughing did not get to, and the cutter
/// would be buried. What stands in a sharp corner is cut in passing, and tabs are gone over.
fn finish(out: &mut Out, stock: &mut Stock, w: &Wall, from: f64, z: f64, notes: &mut Vec<String>) {
    let c = out.c;
    let r = c.tool.diameter / 2.0;
    let way = w.l.length();
    let n = (way / 0.5_f64.max(way / 4000.0)).ceil().max(1.0) as usize;
    let step = way / n as f64;
    let tabs = tabs_on(&w.l, w, c);
    let on_tab = |s: f64| z < tabs.top && tabs.spans.iter().any(|t| s > t.0 - stock.cell && s < t.1 + stock.cell);
    let buried: Vec<bool> = (0..n).map(|k| !on_tab(k as f64 * step) && stock.engaged(w.l.along(k as f64 * step).0, r, z) > BURIED).collect();
    let mut end = 0.0;
    let corners: Vec<f64> = (0..w.l.0.len()).filter_map(|i| {
        end += w.l.0[i].len();
        // Towards the wall, which is opposite to the arcs.
        (turn(&w.l, i) * if w.left { 1.0 } else { -1.0 } > 0.3).then_some(end)
    }).collect();
    let round = |a: f64, b: f64| { let d = (a - b).abs() % way; d.min(way - d) };
    let mut highest = f64::MIN;
    for (first, long) in stretches(&buried) {
        let long_enough = long as f64 * step > r;
        for s in (first..first + long).map(|k| (k % n) as f64 * step) {
            if long_enough || !corners.iter().any(|c| round(s, *c) < r) {
                highest = highest.max(stock.highest(w.l.along(s).0, (r - 1.5 * stock.cell).max(stock.cell)));
            }
        }
    }
    let depths = if highest > z + 0.02 { passes(highest.min(from), z, c.step_down) } else { vec![z] };
    let first = out.moves.len();
    around(out, stock, w, from, &depths, true, notes);
    // In whole material no faster than otherwise.
    out.refeed(first, if depths.len() == 1 { c.finish_feed } else { c.finish_feed.min(c.feed) });
    let _ = stock.cut(&c.tool, &out.moves[first..]);
}

/// Where the runs of `true` around a ring begin, and how long they are.
fn stretches(ring: &[bool]) -> Vec<(usize, usize)> {
    let n = ring.len();
    let starts = (0..n).filter(|&k| ring[k] && !ring[(k + n - 1) % n]);
    let found: Vec<(usize, usize)> = starts.map(|k| (k, (0..n).take_while(|j| ring[(k + j) % n]).count())).collect();
    if found.is_empty() && ring.contains(&true) { vec![(0, n)] } else { found }
}

/// Whether one of the paths is long enough to ramp along it.
fn roomy(paths: &[Loop], r: f64) -> bool {
    paths.iter().any(|l| l.length() > r)
}

/// The part of the rim, as an angle, from which on a cutter counts as buried in material.
const BURIED: f64 = 2.3;

/// A path from a mesh's many short pieces, as fewer lines.
fn straightened(l: &Loop) -> Loop {
    let p = crate::model::thin(&l.points(0.005), 0.01);
    Loop((0..p.len()).map(|i| Seg { a: p[i], b: p[(i + 1) % p.len()], bulge: 0.0 }).collect())
}

fn inside(borders: &[Loop], p: P2) -> bool {
    borders.iter().fold(false, |i, l| i ^ l.contains(p))
}

/// Goes around `l` at `z` once, from its start. The arcs on and off lie on its left or right, as far as `free`
/// allows.
fn wall_pass(out: &mut Out, stock: &Stock, l: &Loop, left: bool, free: &dyn Fn(P2) -> bool, from: f64, z: f64) {
    let (p, t) = (l.0[0].a, l.0[0].tangent(0.0));
    let side = if left { 1.0 } else { -1.0 };
    let n = [-t[1] * side, t[0] * side];
    let quarter = (std::f64::consts::PI / 8.0).tan() * side;
    let arcs = |lead: f64| {
        let c = add(p, n, lead);
        (Seg { a: add(c, t, -lead), b: p, bulge: quarter }, Seg { a: p, b: add(c, t, lead), bulge: quarter })
    };
    let fits = |lead: f64| {
        let (on, off) = arcs(lead);
        (0..=8).all(|k| free(on.at(k as f64 / 8.0)) && free(off.at(k as f64 / 8.0)))
    };
    // The cutter goes straight down where the arc begins, so nothing may stand there: beside a slot
    // the arc stays within the allowance, in a pocket it begins off it.
    let clear = |p: P2| !stock.touches(p, p, out.c.tool.diameter / 2.0 - 0.75 * stock.cell - 0.05, z);
    let (own, skin) = (out.c.lead, out.c.finish_stock);
    let sizes = [own, 0.5 * own, 0.25 * own, skin + 0.2, 0.9 * skin];
    let lead = sizes.into_iter().filter(|_| own > 0.05).find(|&k| k > 0.05 && fits(k) && clear(arcs(k).0.a) && clear(arcs(k).1.b));
    out.high = from;
    if let Some((on, off)) = lead.map(arcs) {
        out.enter(on.a, from, z);
        out.seg(&on, z, out.c.feed);
        for s in &l.0 {
            out.seg(s, z, out.c.feed);
            out.free();
        }
        out.seg(&off, z, out.c.feed);
    } else {
        out.enter(p, from, from);
        Track::new(l, Tabs::default()).pass(out, 0.0, from, z);
    }
}

/// The way onto the path at `p`, or off it, where the path goes along `t` with room towards `n`.
/// `turn` is 1 where an arc over the room goes counter-clockwise.
fn lead(way: Way, p: P2, t: P2, n: P2, turn: f64, on: bool) -> Option<Seg> {
    let back = if on { -1.0 } else { 1.0 };
    let (end, bulge) = match way {
        Way::Auto | Way::Wall => return None,
        Way::Arc(r, angle) => (add(add(p, n, r * (1.0 - angle.cos())), t, back * r * angle.sin()), (angle / 4.0).tan() * turn),
        Way::Line(l, angle) => (add(add(p, n, l * angle.sin()), t, back * l * angle.cos()), 0.0),
        Way::Point(q) => (q, 0.0),
    };
    let s = if on { Seg { a: end, b: p, bulge } } else { Seg { a: p, b: end, bulge } };
    (s.len() > 0.05).then_some(s)
}

/// A path along a wall: with the room for the ways on and off on its left or right, as far as
/// `free` allows.
struct Wall<'a> {
    l: Loop,
    left: bool,
    free: &'a dyn Fn(P2) -> bool,
    tabs: &'a [P2],
    /// Whether the path goes around the part.
    outside: bool,
    /// The upper edge of its tabs.
    tab_top: f64,
    start: Option<P2>,
}

/// Goes along a wall once per depth, on and off it as the operation says.
/// Without other wishes, finishing goes straight down beside the wall where `stock` leaves room.
fn around(out: &mut Out, stock: &Stock, w: &Wall, from: f64, depths: &[f64], finishing: bool, notes: &mut Vec<String>) {
    let c = out.c;
    // The middle of the longest straight is away from corners.
    let longest = w.l.0.iter().max_by(|a, b| a.len().total_cmp(&b.len())).map(|s| s.at(0.5)).unwrap_or_default();
    let (_, i, t) = w.l.nearest(w.start.unwrap_or(longest));
    let mut l = w.l.started_in(i, t);
    let mut tabs = tabs_on(&l, w, c);
    let plain = (c.on, c.off, c.overlap) == (Way::Auto, Way::Auto, 0.0);
    if plain && finishing && tabs.spans.is_empty() {
        let mut at = from;
        for z in depths {
            wall_pass(out, stock, &l, w.left, w.free, at, *z);
            at = *z;
        }
        out.retract();
        return;
    }
    let turn = if w.left { 1.0 } else { -1.0 };
    let ways = |l: &Loop, k: f64| {
        let own = |way: Way| match way {
            Way::Auto if finishing && c.lead > 0.05 => Way::Arc(c.lead * k, std::f64::consts::FRAC_PI_2),
            Way::Arc(r, a) => Way::Arc(r * k, a),
            Way::Line(l, a) => Way::Line(l * k, a),
            other => other,
        };
        let at = |s: f64, way: Way, on: bool| {
            let (p, t) = l.along(s);
            lead(own(way), p, t, [-t[1] * turn, t[0] * turn], turn, on)
        };
        [at(0.0, c.on, true), at(c.overlap, c.off, false)]
    };
    // At full depth, finishing has to come and go where roughing has been; the skin aside. In steps
    // it has to come and go where nothing stands higher than it starts.
    let lowest = depths.iter().copied().fold(from, f64::min);
    let (ground, skin) = if depths.len() == 1 && from - lowest > c.step_down + 0.05 { (lowest, c.finish_stock) } else { (from, 0.0) };
    let wide = c.tool.diameter / 2.0 - skin - 0.75 * stock.cell - 0.05;
    let fits = |s: &Seg| {
        let n = (s.len() / 0.3).ceil().max(8.0) as usize;
        (0..=n).map(|k| s.at(k as f64 / n as f64)).all(|p| (w.free)(p) && !(finishing && stock.touches(p, p, wide.max(stock.cell), ground)))
    };
    // A tab at the start would be cut by the way down, on or off: begin where none is.
    let reach = |l: &Loop| {
        let [on, off] = ways(l, 1.0);
        let (t0, t1) = (l.along(0.0).1, l.along(c.overlap).1);
        let far = |s: Option<Seg>, t: P2| s.map_or(0.0, |s| ((s.b[0] - s.a[0]) * t[0] + (s.b[1] - s.a[1]) * t[1]).max(0.0));
        // A tab over the start is in two parts, and between them is no place either.
        (far(on, t0).max(0.01), (c.overlap + far(off, t1)).max(0.01))
    };
    let length = l.length();
    let mut room = true;
    if !tabs.spans.is_empty() {
        let (before, after) = reach(&l);
        let clear = |s: f64| (-1..=1).all(|lap| tabs.spans.iter().all(|t| t.1 + lap as f64 * length <= s - before || t.0 + lap as f64 * length >= s + after));
        let steps = (length / 0.5) as i64;
        let place = (0..=steps).map(|k| if k % 2 == 0 { k / 2 } else { -(k + 1) / 2 } as f64 * 0.5).find(|s| clear(*s));
        match place {
            Some(s) if s != 0.0 => {
                if w.start.is_some() {
                    notes.push(format!("der Startpunkt liegt an einem Haltesteg und ist um {:.1} mm verschoben", s.abs()));
                }
                let (_, i, t) = l.nearest(l.along(s).0);
                l = l.started_in(i, t);
                tabs = tabs_on(&l, w, c);
            }
            Some(_) => {}
            None => room = false,
        }
    }
    // Too short for a ramp down on it.
    let short = |which: usize, s: &Seg| which == 0 && c.ramp.is_finite() && s.len() <= 0.3;
    let pick = |which: usize, way: Way, name: &str, notes: &mut Vec<String>| -> Option<Seg> {
        if plain {
            return None;
        }
        let whole = ways(&l, 1.0)[which]?;
        let sizes: &[f64] = if matches!(way, Way::Point(_)) { &[1.0] } else { &[1.0, 0.5, 0.25] };
        let found = sizes.iter().filter(|_| room).find_map(|k| ways(&l, *k)[which].filter(|s| fits(s) && !short(which, s)).map(|s| (*k, s)));
        if way != Way::Auto {
            match found {
                Some((k, _)) if k < 1.0 => notes.push(format!("für die {name} ist wenig Platz, sie ist auf {:.0} % verkürzt", k * 100.0)),
                None if short(which, &whole) => notes.push(format!("die {name} ist zu kurz für eine Rampe und entfällt")),
                None => notes.push(format!("für die {name} ist kein Platz, sie entfällt")),
                _ => {}
            }
        }
        found.map(|f| f.1)
    };
    let on = pick(0, c.on, "Anfahrt", notes);
    let off = pick(1, c.off, "Abfahrt", notes);
    // Where tabs are all around, not deeper than they are high.
    let top = tabs.top;
    let above = |z: f64| if room { z } else { z.max(top) };
    let track = Track::new(&l, tabs);
    let end = length + c.overlap;
    let Some(on) = on else {
        if let Some(off) = off {
            // Off the wall at every depth: only there is no more in the way than one step.
            let mut at = from;
            for &z in depths {
                out.enter(l.0[0].a, above(at), above(at));
                out.high = at;
                let s = track.pass(out, 0.0, at, z);
                if s > 1e-6 || c.overlap > 0.0 {
                    track.run(out, s, if s <= c.overlap { c.overlap } else { end }, z, z, c.feed);
                }
                out.seg(&off, z, c.feed);
                out.retract();
                at = z;
            }
            return;
        }
        out.enter(l.0[0].a, above(from), above(from));
        let (mut s, mut at) = (0.0, from);
        for z in depths {
            out.high = at;
            s = track.pass(out, s, at, *z);
            at = *z;
        }
        if c.overlap > 0.0 {
            track.run(out, s, if s <= c.overlap { c.overlap } else { end }, at, at, c.feed);
        }
        out.retract();
        return;
    };
    let mut at = from;
    for &z in depths {
        out.enter(on.a, at, at);
        // Down on the way itself, there and back as often as the slope needs.
        let runs = ((at - z) / c.ramp / on.len()).ceil().min(MOST_RUNS) as usize;
        let runs = runs + runs % 2;
        if runs > 0 && on.len() > 0.3 {
            let whole = on.len() * runs as f64;
            let feed = c.feed.min(c.plunge * whole.hypot(at - z) / (at - z));
            for k in 1..=runs {
                let s = if k % 2 == 1 { on } else { on.reversed() };
                out.seg(&s, at + (z - at) * k as f64 / runs as f64, feed);
            }
        } else {
            out.line(on.a, z, c.plunge);
        }
        out.seg(&on, z, c.feed);
        out.high = at;
        track.run(out, 0.0, end, z, z, c.feed);
        if let Some(off) = &off {
            out.seg(off, z, c.feed);
        }
        out.retract();
        at = z;
    }
}

impl Corner {
    /// Whether the cutter only goes into the corner or back there.
    pub fn holds(&self, way: &Seg) -> bool {
        !way.is_arc() && [way.a, way.b].iter().all(|p| point_seg(*p, self.at, self.end) < 2e-3)
    }
}

/// The wall from the point of it nearest to `a` on to that nearest to `b`, where it leads from the
/// direction `u` around an inner corner to `v` and nowhere else: not into a slot, not over an open
/// side, and not much longer than `most`. Also returns how far the wall turns there, apart from
/// curves that a cutter `keep` beside it follows.
fn rim(wall: &Loop, open: &[bool], (a, u): (P2, P2), (b, v): (P2, P2), most: f64, keep: f64) -> Option<(Vec<P2>, f64)> {
    let ((da, i, ta), (db, j, tb)) = (wall.nearest(a), wall.nearest(b));
    if da.max(db) > 0.03 || i == j && ta <= tb {
        return None;
    }
    let n = wall.0.len();
    let count = if i == j { n } else { (j + n - i) % n };
    let right = |a: P2, b: P2| (a[1] * b[0] - a[0] * b[1]).atan2(a[0] * b[0] + a[1] * b[1]).max(0.0);
    let (mut points, mut length, mut last, mut back, mut corner) = (Vec::new(), 0.0, u, 0.0, 0.0);
    for k in 0..=count {
        let s = wall.0[(i + k) % n].part(if k == 0 { ta } else { 0.0 }, if k == count { tb } else { 1.0 });
        if s.len() < 0.01 {
            continue;
        }
        back += right(last, s.tangent(0.0)) + if s.bulge < 0.0 { s.sweep().abs() } else { 0.0 };
        corner += right(s.tangent(0.0), last) + if s.bulge > 0.0 && s.radius() < keep { s.sweep().abs() } else { 0.0 };
        length += s.len();
        if open[(i + k) % n] || length > most {
            return None;
        }
        last = s.tangent(1.0);
        let m = chords(&s, 0.002);
        points.extend((0..=m).map(|q| s.at(q as f64 / m as f64)));
    }
    (back + right(last, v) < 0.35 && points.len() > 1).then_some((points, corner + right(v, last)))
}

/// Finds the corners to free on `paths`, which run `keep` beside `walls`, given with their open
/// sides. The room is on the left of either. The feature starts at `from`; `stock` is what stands.
fn free_corners(out: &mut Out, stock: &Stock, paths: &[Loop], walls: &[(Loop, Vec<bool>)], keep: f64, from: f64) {
    out.corners.clear();
    out.bent = 0.0;
    if matches!(out.c.relief, Relief::None) {
        return;
    }
    let mut found: Vec<(Corner, Vec<P2>, f64)> = Vec::new();
    for (l, i) in paths.iter().flat_map(|l| (0..l.0.len()).map(move |i| (l, i))) {
        let turn = turn(l, i);
        if !(0.1..3.0).contains(&turn) {
            continue;
        }
        let (at, u, v) = (l.0[i].b, l.0[i].tangent(1.0), l.0[(i + 1) % l.0.len()].tangent(0.0));
        let beside = |t: P2| (add(at, [t[1], -t[0]], keep), t);
        let most = 3.0 * keep * (turn / 2.0).tan() + 0.1;
        let Some((rim, corner)) = walls.iter().find_map(|(w, open)| rim(w, open, beside(u), beside(v), most, keep)) else { continue };
        let d = sub(u, v);
        let d = [d[0] / d[0].hypot(d[1]), d[1] / d[0].hypot(d[1])];
        // As far as it takes to pass over every point of the wall between.
        let reach = |q: &P2| {
            let w = sub(*q, at);
            let (ahead, aside) = (w[0] * d[0] + w[1] * d[1], w[0] * d[1] - w[1] * d[0]);
            ahead - (keep * keep - aside * aside).max(0.0).sqrt()
        };
        let way = rim.iter().map(reach).fold(0.0, f64::max);
        if way > 0.02 {
            let end = add(at, d, way);
            // Beside a curved wall it gets further in than beside a straight one.
            let near = rim.windows(2).map(|w| point_seg(end, w[0], w[1])).fold(f64::MAX, f64::min);
            let into = (turn / 2.0).cos().max((keep - near) / way);
            // Walls of a feature above this one may be in the way too.
            let high = stock.highest(end, out.c.tool.diameter / 2.0 + stock.cell).min(out.c.top);
            found.push((Corner { at, end, into, from, high, low: f64::MAX }, rim, 180.0 - corner.to_degrees()));
        }
    }
    out.corners = match &out.c.relief {
        Relief::None => vec![],
        Relief::Between(least, most) => found.iter().filter(|f| f.2 > least - 0.05 && f.2 < most + 0.05).map(|f| f.0).collect(),
        Relief::At(spots) => {
            let mut chosen: Vec<usize> = Vec::new();
            for (k, q) in spots.iter().enumerate() {
                let on = |f: &(Corner, Vec<P2>, f64)| f.1.windows(2).any(|w| point_seg(*q, w[0], w[1]) < ON_CORNER);
                let near = (0..found.len()).filter(|i| on(&found[*i])).min_by(|a, b| dist(found[*a].0.end, *q).total_cmp(&dist(found[*b].0.end, *q)));
                if let Some(i) = near {
                    out.met[k] = true;
                    if !chosen.contains(&i) {
                        chosen.push(i);
                    }
                }
            }
            chosen.into_iter().map(|i| found[i].0).collect()
        }
    };
    out.freed.extend(&out.corners);
    for (corner, rim, _) in found.iter().filter(|f| out.corners.iter().any(|k| dist(k.at, f.0.at) < 1e-6 && dist(k.end, f.0.end) < 1e-6)) {
        // Between the wall and the cutter that is in the path's corner.
        out.bent += beside_rim(corner.at, rim, keep);
        out.bent -= walls.iter().flat_map(|(w, _)| (0..w.0.len()).map(move |i| (w.0[i].b, corner_left(turn(w, i), keep)))).filter(|(q, _)| rim.windows(2).any(|s| point_seg(*q, s[0], s[1]) < 0.01)).map(|k| k.1).sum::<f64>();
    }
    let Relief::Between(least, most) = out.c.relief else { return };
    // What is still an inner corner of the walls, but not of the path.
    for (w, open) in walls {
        let n = w.0.len();
        let sharp = (0..n).filter(|i| !open[*i] && !open[(i + 1) % n]).map(|i| (w.0[i].b, turn(w, i)));
        let rounded = (0..n).filter(|i| !open[*i] && w.0[*i].bulge > 0.0 && w.0[*i].radius() < keep).map(|i| (w.0[i].at(0.5), w.0[i].sweep().abs()));
        for (q, turn) in sharp.chain(rounded) {
            let angle = 180.0 - turn.to_degrees();
            let on = |f: &(Corner, Vec<P2>, f64)| f.1.windows(2).any(|s| point_seg(q, s[0], s[1]) < 0.05);
            let freed = || found.iter().any(|f| on(f) && out.corners.iter().any(|k| dist(k.at, f.0.at) < 1e-6));
            let reached = || paths.iter().any(|l| l.nearest(q).0 < keep + 0.05);
            if angle > least - 0.05 && angle < most + 0.05 && !reached() && !freed() && !out.missed.iter().any(|o| dist(*o, q) < 0.05) {
                out.missed.push(q);
            }
        }
    }
}

/// Where freeing corners cuts more of the part than the walls beside them.
pub enum Harm {
    /// Through a wall so thin that nothing of it is left.
    Through(P2),
    /// Into what stands above the feature.
    Above(P2),
}

/// Looks at the corners freed by a cutter of radius `r` in `part`, whose lower side is
/// at `bottom`. `others` were freed before, each by a cutter of the radius given.
pub fn harm(freed: &[Corner], r: f64, others: &[(Corner, f64)], part: &Part, bottom: f64) -> Vec<Harm> {
    /// The thinnest wall that counts as one.
    const LEFT: f64 = 0.1;
    let height = |p: P2| part.height(p, 1e-3, Form::Flat, f64::MIN);
    let all: Vec<(Corner, f64)> = freed.iter().map(|k| (*k, r)).chain(others.iter().copied()).filter(|k| k.0.low < f64::MAX).collect();
    let mut out = Vec::new();
    for (i, (k, _)) in all.iter().enumerate().take_while(|(i, _)| *i < freed.len()) {
        let z = k.low.max(bottom) + 0.05;
        let near: Vec<&(Corner, f64)> = all.iter().enumerate().filter(|(j, o)| *j != i && dist(o.0.end, k.end) < r + o.1 + LEFT).map(|(_, o)| o).collect();
        // Corners of one room may overlap; between those of two there is a wall.
        let apart = |o: &Corner| {
            let n = (dist(k.at, o.at) / 0.1).ceil() as usize;
            (0..n).any(|m| height(add(k.at, sub(o.at, k.at), (m as f64 + 0.5) / n as f64)) > z.max(o.low + 0.05))
        };
        let beyond: Vec<&&(Corner, f64)> = near.iter().filter(|o| apart(&o.0)).collect();
        let n = (std::f64::consts::TAU * r / 0.15).ceil() as usize;
        let rim = |m: usize, r: f64| {
            let (y, x) = (m as f64 / n as f64 * std::f64::consts::TAU).sin_cos();
            add(k.end, [x, y], r)
        };
        let gone = |p: P2| height(p) <= z || beyond.iter().any(|o| dist(p, o.0.end) < o.1);
        let covered = |p: P2| near.iter().any(|o| dist(p, o.0.end) < o.1 + 0.02);
        if let Some(m) = (0..n).find(|m| height(rim(*m, r)) > z && gone(rim(*m, r + LEFT))) {
            out.push(Harm::Through(rim(m, r)));
        } else if let Some(m) = (0..n).find(|m| height(rim(*m, r - 0.05)) > k.from + 0.05 && !covered(rim(*m, r - 0.05))) {
            out.push(Harm::Above(rim(m, r)));
        }
    }
    out
}

/// How far beside a corner's walls a picked point may lie.
const ON_CORNER: f64 = 0.3;

/// The walls of a pocket or cut-out, the room on their left.
fn sides(f: &Feature) -> Vec<(Loop, Vec<bool>)> {
    let island = |l: &Loop| (l.reversed(), vec![false; l.0.len()]);
    std::iter::once((f.contour.clone(), f.open.clone())).chain(f.islands.iter().map(island)).collect()
}

/// How often a ramp goes along a short way at most; it is steeper then, at the plunge feed.
const MOST_RUNS: f64 = 60.0;

/// Clears a pocket or a cut-out whole, its open sides moved out by at least `open_by`. Returns what
/// stays standing.
pub fn pocket(out: &mut Out, stock: &mut Stock, f: &Feature, from: f64, bottom: f64, open_by: f64) -> Result<Vec<String>, String> {
    let c = out.c;
    let through = f.kind == Kind::Cutout;
    let to = if through { bottom - c.through } else { f.to + c.floor_stock };
    if to >= from - 1e-6 {
        return Ok(vec![]);
    }
    let r = c.tool.diameter / 2.0 - FIT;
    let contour = run_out(&f.contour, &f.open, open_by.max(c.tool.diameter / 2.0 + 0.5)).ok_or("eine zum Rand offene Tasche ist zu verwinkelt")?;
    let mut borders = vec![contour];
    borders.extend(f.islands.iter().map(Loop::reversed));
    let corners: f64 = borders.iter().map(|b| corner_rest(b, r)).sum();
    let region = Region::new(borders, c.tool.diameter / 2.0 + c.wall_stock.max(0.0) + c.extra());
    let first = offsets(&region.shape, r + c.wall_stock);
    if loops(&first).is_empty() {
        out.left += area(&region.shape);
        return Err("der Fräser passt nicht hinein".into());
    }
    free_corners(out, stock, &loops(&first), &sides(f), r + c.wall_stock, from);
    let mut warnings = Vec::new();
    if c.wall_stock == 0.0 {
        let whole = area(&region.shape);
        let rest = whole - area(&offsets(&first, -r)) - corners - out.bent;
        if rest > (whole * 0.002).max(0.5) {
            out.left += rest;
            warnings.push(format!("der Fräser kommt nicht in alle Engstellen, etwa {rest:.0} mm² bleiben stehen"));
        }
    }
    let rough = c.wall_stock + c.extra();
    // Too tight for the allowance: rough to the wall instead.
    let rough = if roomy(&loops(&offsets(&region.shape, r + rough)), r) { rough } else { c.wall_stock };
    let mut at = from;
    let first = out.moves.len();
    for z in passes(from, to, c.step_down).into_iter().filter(|_| c.roughs) {
        region.clear(out, rough, at, z, false);
        at = z;
    }
    out.retract();
    let _ = stock.cut(&c.tool, &out.moves[first..]);
    if c.finishes && (rough > c.wall_stock || !c.roughs) {
        let mut at = from;
        for z in c.levels(from, to) {
            for k in (0..c.finish_passes).rev() {
                // Before the last, no pass that is only a point: the next one has room for a ramp.
                region.finish(out, stock, c.wall_stock + c.finish_stock * k as f64, if k > 0 { r } else { 0.0 }, at, z, &mut warnings);
            }
            at = z;
        }
    }
    out.retract();
    warnings.dedup();
    Ok(warnings)
}

/// What adaptive clearing leaves for the pass along the wall.
const SKIN: f64 = 0.2;
/// Kept from slopes besides the allowance: 0.02 for thinned lines, 0.04 for the final check, and
/// some for the raster.
const SPARE: f64 = 0.08;

/// Once along every wall. Where the cutter is buried, in several passes.
fn walls(out: &mut Out, stock: &mut Stock, region: &Region, keep: f64, from: f64, z: f64, notes: &mut Vec<String>) {
    let r = out.c.tool.diameter / 2.0;
    for l in loops(&offsets(&region.shape, r - FIT + keep)) {
        let p = l.points(0.05);
        let next = |i: usize| p[(i + 1) % p.len()];
        let mine: Vec<Corner> = out.corners.iter().filter(|k| l.0.iter().any(|s| dist(s.a, k.at) < 1e-3)).copied().collect();
        if !(0..p.len()).any(|i| stock.touches(p[i], next(i), r - 0.05, z)) && !mine.iter().any(|k| stock.touches(k.at, k.end, r - 0.05, z)) {
            continue;
        }
        let mut buried = false;
        for i in 0..p.len() {
            let n = (dist(p[i], next(i)) / 1.0_f64.min(r)).ceil().max(1.0) as usize;
            for k in 0..n {
                let q = |k: usize| add(p[i], sub(next(i), p[i]), k as f64 / n as f64);
                buried |= stock.engaged(q(k + 1), r, z) > BURIED;
                stock.slot(q(k), q(k + 1), r, z);
            }
        }
        mine.iter().for_each(|k| stock.slot(k.at, k.end, r, z));
        let l = if out.c.climb { l } else { l.reversed() };
        if buried {
            let l = l.started_near(out.here());
            let track = Track::new(&l, Tabs::default());
            out.enter(l.0[0].a, from, from);
            let (mut s, mut z0) = (0.0, from);
            for z in passes(from, z, out.c.slot_down) {
                out.high = z0;
                s = track.pass(out, s, z0, z);
                z0 = z;
            }
        } else {
            let free = |p: P2| region.walls.nearest(p, r - FIT + keep - 0.02).is_none() && inside(&region.borders, p);
            around(out, stock, &Wall { l, left: out.c.climb, free: &free, tabs: &[], outside: false, tab_top: z, start: None }, from, &[z], true, notes);
        }
        out.retract();
    }
}

/// Clears a pocket or a cut-out adaptively: with a narrow cut, but deep. `stock` is what stands.
pub fn adaptive_pocket(out: &mut Out, stock: &mut Stock, f: &Feature, from: f64, bottom: f64, open_by: f64) -> Result<Vec<String>, String> {
    let c = out.c;
    let to = if f.kind == Kind::Cutout { bottom - c.through } else { f.to + c.floor_stock };
    if to >= from - 1e-6 {
        return Ok(vec![]);
    }
    let r = c.tool.diameter / 2.0 - FIT;
    let least = c.tool.diameter / 2.0 + 0.5;
    let contour = run_out(&f.contour, &f.open, open_by.max(least)).or_else(|| run_out(&f.contour, &f.open, least)).ok_or("eine zum Rand offene Tasche ist zu verwinkelt")?;
    let mut borders = vec![contour];
    borders.extend(f.islands.iter().map(Loop::reversed));
    let corners: f64 = borders.iter().map(|b| corner_rest(b, r)).sum();
    let region = Region::new(borders, c.tool.diameter / 2.0 + c.wall_stock.max(0.0) + SKIN);
    let first = offsets(&region.shape, r + c.wall_stock);
    if loops(&first).is_empty() {
        out.left += area(&region.shape);
        return Err("der Fräser passt nicht hinein".into());
    }
    free_corners(out, stock, &loops(&first), &sides(f), r + c.wall_stock, from);
    let mut warnings = Vec::new();
    if c.wall_stock == 0.0 {
        let whole = area(&region.shape);
        let rest = whole - area(&offsets(&first, -r)) - corners - out.bent;
        if rest > (whole * 0.002).max(0.5) {
            out.left += rest;
            warnings.push(format!("der Fräser kommt nicht in alle Engstellen, etwa {rest:.0} mm² bleiben stehen"));
        }
    }
    let mut at = from;
    for z in passes(from, to, c.step_down) {
        crate::adaptive::clear(out, stock, &region.borders, c.wall_stock.max(0.0) + SKIN, at, z, c.load)?;
        walls(out, stock, &region, c.wall_stock, at, z, &mut warnings);
        at = z;
    }
    out.retract();
    warnings.dedup();
    Ok(warnings)
}

/// The part as a cutter from above meets it.
pub struct Body<'a> {
    triangles: &'a [[[f64; 3]; 3]],
    /// Whether some of it stands over a hollow, such as a dowel hole in an edge.
    hollow: bool,
    /// Its lower side.
    bottom: f64,
    /// How exact the mesh is.
    tolerance: f64,
}

impl<'a> Body<'a> {
    pub fn new(triangles: &'a [[[f64; 3]; 3]], bottom: f64, tolerance: f64) -> Body<'a> {
        let down = |t: &[[f64; 3]; 3]| {
            let area = (t[1][0] - t[0][0]) * (t[2][1] - t[0][1]) - (t[1][1] - t[0][1]) * (t[2][0] - t[0][0]);
            // Facets of an upright round wall lean by as much as the mesh is off.
            let wide = (0..3).map(|k| (t[k][0] - t[(k + 1) % 3][0]).hypot(t[k][1] - t[(k + 1) % 3][1])).fold(0.0, f64::max);
            area < -tolerance * wide && t.iter().any(|p| p[2] > bottom + 0.01)
        };
        Body { triangles, hollow: triangles.iter().any(down), bottom, tolerance }
    }
    /// Its outlines at a height, together with all that stands over them higher up: the cutter
    /// cannot pass through that. Below the part they are those of its lower side.
    fn section(&self, z: f64) -> Result<Vec<Loop>, String> {
        let z = z.max(self.bottom);
        if self.hollow { crate::model::above(self.triangles, z, self.tolerance) } else { crate::model::section(self.triangles, z) }
    }
}

/// Roughs a part adaptively. After each deep step, slopes are cut in steps of `slot_down` on the
/// way up.
pub fn adaptive_rough(out: &mut Out, stock: &mut Stock, body: &Body, border: &Loop, around: bool, from: f64, to: f64, floors: &[f64]) -> Result<Vec<String>, String> {
    let c = out.c;
    // Room beside the sheet, to come in from outside.
    let border = if around { run_out(border, &vec![true; border.0.len()], c.tool.diameter + 1.0).ok_or("Rohteil nicht lesbar")? } else { border.clone() };
    let mut stops: Vec<f64> = floors.iter().map(|f| f + c.floor_stock).filter(|f| *f < from - 1e-3 && *f > to + 1e-3).collect();
    stops.push(to);
    stops.sort_by(|a, b| b.total_cmp(a));
    stops.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
    let mut at = from;
    let mut tight = 0;
    for stop in stops {
        for z in passes(at, stop, c.step_down) {
            let mut last = f64::NAN;
            for level in std::iter::once(z).chain(passes(at, z, c.slot_down).into_iter().rev().skip(1)) {
                let mut borders = vec![border.clone()];
                borders.extend(body.section(level - c.floor_stock)?.iter().map(Loop::reversed));
                let size: f64 = borders.iter().map(Loop::area).sum();
                if (size - last).abs() < 0.5 {
                    continue;
                }
                last = size;
                tight += crate::adaptive::clear(out, stock, &borders, c.wall_stock + SPARE, at, level, c.load)?.tight;
            }
            at = z;
        }
    }
    out.retract();
    out.left += tight as f64;
    Ok(if tight > 0 { vec!["Engstellen sind für diesen Fräser zu schmal und bleiben stehen".into()] } else { vec![] })
}

/// Clears everything above `to` inside `border`.
pub fn face(out: &mut Out, border: Loop, from: f64, to: f64) {
    let grown = run_out(&border, &vec![true; border.0.len()], out.c.step_over.max(0.5)).unwrap_or(border);
    let region = Region::new(vec![grown], out.c.tool.diameter);
    let mut at = from;
    for z in passes(from, to, out.c.step_down) {
        region.clear(out, 0.0, at, z, false);
        at = z;
    }
    out.retract();
}

/// The middles of a contour's tabs, on the part's edge: there they are the same for every cutter.
fn tab_places(edge: &Loop, c: &Cut) -> Vec<P2> {
    let longest = edge.0.iter().max_by(|a, b| a.len().total_cmp(&b.len())).map(|s| s.at(0.5)).unwrap_or_default();
    let l = edge.started_near(longest);
    let length = l.length();
    // The cutter's own width comes off both ends.
    let span = c.tab_width + c.tool.diameter;
    let count = c.tabs.min((length / (2.0 * span)) as usize);
    let place = |i: usize| {
        let mut left = (i as f64 + 0.5) / count as f64 * length;
        for s in &l.0 {
            let len = s.len();
            if left <= len {
                // Off a corner, when the straight it is on has the room.
                let at = if !s.is_arc() && len >= span { left.clamp(span / 2.0, len - span / 2.0) } else { left };
                return s.at(at / len);
            }
            left -= len;
        }
        l.0[0].a
    };
    (0..count).map(place).collect()
}

/// The tabs of a wall on `l`, which is its path from any start.
fn tabs_on(l: &Loop, w: &Wall, c: &Cut) -> Tabs {
    let (length, half) = (l.length(), (c.tab_width + c.tool.diameter) / 2.0);
    let mut spans = Vec::new();
    for p in w.tabs {
        let (mut away, mut sum) = (Vec::new(), 0.0);
        for s in &l.0 {
            let n = (s.len() / 0.2).ceil().max(1.0) as usize;
            for k in 0..n {
                let t = k as f64 / n as f64;
                away.push((dist(s.at(t), *p), sum + t * s.len()));
            }
            sum += s.len();
        }
        let least = away.iter().map(|a| a.0).fold(f64::MAX, f64::min);
        // Around a corner a whole arc is equally near: its middle.
        let near: Vec<bool> = away.iter().map(|a| a.0 < least + 1e-3).collect();
        let Some((first, long)) = stretches(&near).into_iter().max_by_key(|s| s.1) else { continue };
        let (start, last) = (away[first].1, away[(first + long - 1) % away.len()].1);
        let middle = start + (last - start).rem_euclid(length) / 2.0;
        // In a bend the ends are nearer to each other than along the path.
        let across = |h: f64| dist(l.along(middle - h).0, l.along(middle + h).0);
        let most = (2.0 * half).min(length / 4.0).max(half);
        let mut tries = (0..=40).map(|k| half + (most - half) * k as f64 / 40.0);
        let half = tries.find(|h| across(*h) >= 2.0 * half - 1e-3).unwrap_or(if w.outside { most } else { half });
        let (a, b) = (middle.rem_euclid(length) - half, middle.rem_euclid(length) + half);
        spans.push((a.max(0.0), b.min(length)));
        // Over the loop's start.
        if a < 0.0 {
            spans.push((length + a, length));
        }
        if b > length {
            spans.push((0.0, b - length));
        }
    }
    Tabs { spans, top: w.tab_top }
}

/// Follows a contour, outside an outline and inside anything else.
pub fn contour(out: &mut Out, stock: &mut Stock, f: &Feature, from: f64, bottom: f64, part: &Part) -> Result<Vec<String>, String> {
    let c = out.c;
    let outside = matches!(f.kind, Kind::Outline | Kind::Island);
    let through = matches!(f.kind, Kind::Outline | Kind::Cutout);
    let to = if !through { f.to + c.floor_stock } else { bottom - c.through };
    if to >= from - 1e-6 {
        return Ok(vec![]);
    }
    let fit = if outside { 0.0 } else { FIT };
    let r = c.tool.diameter / 2.0 - fit;
    let side = if outside { -1.0 } else { 1.0 };
    let line = f.contour.to_pline();
    let paths = |keep: f64| -> Vec<Loop> {
        let all: Vec<Polyline<f64>> = line.parallel_offset(side * (r + keep));
        // Climb milling with a clockwise spindle keeps the part on the right.
        let turned = |l: Loop| if outside == c.climb { l.reversed() } else { l };
        all.iter().filter(|p| p.area() > 0.0).map(|p| turned(Loop::from_pline(p))).collect()
    };
    let last = paths(c.wall_stock);
    if last.is_empty() {
        out.left += f.contour.area();
        return Err("der Fräser passt nicht hinein".into());
    }
    let wall = if outside { (f.contour.reversed(), f.open.iter().rev().copied().collect()) } else { (f.contour.clone(), f.open.clone()) };
    let along_it: Vec<Loop> = last.iter().map(|l| if (l.area() < 0.0) == outside { l.clone() } else { l.reversed() }).collect();
    free_corners(out, stock, &along_it, &[wall], r + c.wall_stock, from);
    let mut warnings = Vec::new();
    if c.wall_stock == 0.0 {
        let reversed;
        let corners = if outside {
            reversed = f.contour.reversed();
            &reversed
        } else {
            &f.contour
        };
        let back: f64 = last.iter().flat_map(|p| {
            let p = if p.area() < 0.0 { p.reversed() } else { p.clone() };
            p.to_pline().parallel_offset(-side * r)
        }).map(|p: Polyline<f64>| p.area()).sum();
        let rest = side * (f.contour.area() - back) - corner_rest(corners, r) - out.bent;
        if rest > (f.contour.area() * 0.0005).max(0.5) {
            out.left += rest;
            warnings.push(format!("der Fräser kommt nicht in alle Engstellen, etwa {rest:.0} mm² bleiben stehen"));
        }
    }
    let extra = c.extra();
    let rough = if extra > 0.0 { paths(c.wall_stock + extra) } else { Vec::new() };
    // Too tight for the allowance: rough to the wall instead.
    let (rough, extra) = if roomy(&rough, r) { (rough, extra) } else { (last.clone(), 0.0) };
    let mine = |all: &[P2]| -> Vec<P2> { all.iter().filter(|p| f.contour.nearest(**p).0 < ON_CONTOUR).copied().collect() };
    let start = mine(&c.starts).first().copied();
    // On the part's lower edge, however far beside it they were picked.
    let spots: Vec<P2> = mine(&c.tab_spots).into_iter().map(|p| { let (_, i, t) = f.contour.nearest(p); f.contour.0[i].at(t) }).collect();
    let picked = !spots.is_empty();
    let places = if !through { vec![] } else if picked { spots } else { tab_places(&f.contour, c) };
    if picked && !through {
        warnings.push("Haltestege gibt es nur an Konturen, die durch das Teil gehen".into());
    }
    let lost = places.iter().filter(|p| last.iter().all(|l| l.nearest(**p).0 >= 1.5 * (r + c.wall_stock) + 0.5)).count();
    if picked && lost > 0 {
        warnings.push(format!("{lost} gewählte(r) Haltesteg(e) liegen dort, wo der Fräser nicht hinkommt, und fehlen"));
    }
    // Where the part stands back below, by a chamfer or an undercut, tabs go up to where it begins.
    let start_of = |p: &P2| {
        let (_, i, t) = f.contour.nearest(*p);
        let (at, d) = (f.contour.0[i].at(t), f.contour.0[i].tangent(t));
        // Into the part; at a corner one of the places beside it is in it as well.
        let n = if outside { [-d[1], d[0]] } else { [d[1], -d[0]] };
        [-0.35, 0.0, 0.35].iter().filter_map(|k| part.lowest(add(add(at, d, k * c.tab_width), n, 0.15))).fold(bottom, f64::max)
    };
    let begins = places.iter().map(start_of).fold(bottom, f64::max);
    let begins = if begins > bottom + 0.05 { begins } else { bottom };
    let mut tab_top = begins + c.tab_height;
    if begins > bottom {
        // Not above the way over the stock.
        tab_top = tab_top.min(from + 0.5).min(c.safe);
        let what = if tab_top > from - 1e-6 { "an den Haltestegen bleibt deshalb die ganze Höhe stehen".into() } else { format!("die Haltestege sind deshalb {:.1} mm hoch", tab_top - bottom) };
        warnings.push(format!("das Teil steht unten zurück und beginnt an der Kontur erst {:.1} mm über der Unterseite, {what}", begins - bottom));
    }
    if !places.is_empty() {
        out.tab_top = out.tab_top.max(tab_top);
    }
    let along = |out: &mut Out, stock: &mut Stock, paths: &[Loop], keep: f64, from: f64, depths: &[f64], finishing: bool, warnings: &mut Vec<String>| {
        for (k, l) in paths.iter().enumerate() {
            // Each tab belongs to the path next to it.
            let near = |p: &&P2| {
                let far = |l: &Loop| l.nearest(**p).0;
                far(l) < 1.5 * (r + keep) + 0.5 && paths.iter().enumerate().all(|(i, o)| i == k || far(o) >= far(l))
            };
            let tabs: Vec<P2> = places.iter().filter(near).copied().collect();
            if through && tabs.is_empty() && c.tabs > 0 {
                warnings.push("die Kontur ist zu kurz für Haltestege, das Teil löst sich beim letzten Durchgang".into());
            }
            // Outside, arcs and part are on opposite sides of the path.
            let left = if outside { l.area() < 0.0 } else { l.area() > 0.0 };
            let free = |p: P2| part.height(p, r + keep - 0.03, c.tool.form, f64::MIN) <= to + 1e-3;
            let wall = Wall { l: l.clone(), left, free: &free, tabs: &tabs, outside, tab_top, start };
            if finishing {
                finish(out, stock, &wall, from, depths[0], warnings);
            } else {
                let first = out.moves.len();
                around(out, stock, &wall, from, depths, false, warnings);
                let _ = stock.cut(&c.tool, &out.moves[first..]);
            }
        }
    };
    if c.roughs {
        along(out, stock, &rough, c.wall_stock + extra, from, &passes(from, to, c.step_down), false, &mut warnings);
    }
    if c.finishes && (extra > 0.0 || !c.roughs) {
        let mut at = from;
        for z in c.levels(from, to) {
            for k in (0..c.finish_passes).rev() {
                let keep = c.wall_stock + c.finish_stock * k as f64;
                let mut ways = paths(keep);
                ways.retain(|l| k == 0 || l.length() > r);
                along(out, stock, &ways, keep, at, &[z], true, &mut warnings);
            }
            at = z;
        }
    }
    let mut seen = Vec::new();
    warnings.retain(|w| !seen.contains(w) && { seen.push(w.clone()); true });
    Ok(warnings)
}

/// How far from a contour a picked point may lie and still mean it.
pub const ON_CONTOUR: f64 = 5.0;

/// Drills one hole from `top` down to `to`, lifting out after each `peck`.
pub fn drill(out: &mut Out, at: P2, top: f64, to: f64) {
    let near = (top + CLEAR).min(out.c.safe);
    out.retract();
    out.push(Move::Rapid([at[0], at[1], out.c.safe]));
    out.push(Move::Rapid([at[0], at[1], near]));
    let mut last = top;
    for z in passes(top, to, out.c.peck) {
        if last < top {
            // Clear the chips, then back down to just above the ground.
            out.push(Move::Rapid([at[0], at[1], near]));
            out.push(Move::Rapid([at[0], at[1], (last + 0.5).min(near)]));
        }
        out.push(Move::Line([at[0], at[1], z], out.c.plunge));
        last = z;
    }
    out.retract();
}

/// Runs a pointed cutter along a chamfer, its tip `below` the lower edge.
pub fn chamfer(out: &mut Out, f: &Chamfer, below: f64) -> Result<(), String> {
    let c = out.c;
    let Form::Cone { angle, tip } = c.tool.form else { return Err("eine Fase braucht einen V-Fräser".into()) };
    if (angle / 2.0 - f.angle).abs() > 0.1 {
        return Err(format!("Fase mit {:.1}° zur Spindel, der Fräser hat {:.1}°", f.angle, angle / 2.0));
    }
    let slope = f.angle.to_radians().tan();
    // What was to be cut above the chamfer may still be there.
    let start = c.top.max(f.high);
    if tip + (f.high - f.low - 1e-6) * slope > c.tool.diameter / 2.0 {
        return Err(format!("der Fräser ist zu klein für {:.2} mm hohe Fasen", f.high - f.low));
    }
    let below = below.min((c.tool.diameter / 2.0 - tip) / slope - (f.high - f.low)).max(0.0);
    // The axis stands off the lower edge by the cutter's radius at that height.
    let away = tip + below * slope;
    let line = Loop(f.edge.clone());
    // A countersink narrower than the offset is made by plunging.
    if let (true, Some((centre, r))) = (f.closed, line.circle()) {
        if line.area() < 0.0 && r <= away + 1e-6 {
            if r < tip {
                return Err("die Spitze des Fräsers ist breiter als das Loch".into());
            }
            out.enter(centre, start, f.low - (r - tip) / slope);
            out.retract();
            return Ok(());
        }
    }
    let mut p = if f.closed { line.to_pline() } else { Polyline::new() };
    if !f.closed {
        f.edge.iter().for_each(|s| p.add_vertex(PlineVertex::new(s.a[0], s.a[1], s.bulge)));
        let end = f.edge[f.edge.len() - 1].b;
        p.add_vertex(PlineVertex::new(end[0], end[1], 0.0));
    }
    // The part is on the left of the edge, the tool goes on the right.
    let paths: Vec<Polyline<f64>> = if away > 1e-6 { p.parallel_offset(-away) } else { vec![p] };
    if paths.is_empty() {
        return Err("der Fräser passt nicht in die Fase".into());
    }
    for p in &paths {
        let mut segs: Vec<Seg> = segs_of(p).into_iter().filter(|s| s.len() > 1e-7).collect();
        if c.climb {
            segs = segs.iter().rev().map(Seg::reversed).collect();
        }
        let z = f.low - below;
        out.enter(segs[0].a, start, z);
        segs.iter().for_each(|s| out.seg(s, z, c.feed));
        out.retract();
    }
    Ok(())
}

/// Roughs in level steps around the part's cross-sections, from `from` down to `to`.
pub fn rough(out: &mut Out, body: &Body, border: &Loop, beyond: Option<f64>, from: f64, to: f64, floors: &[f64]) -> Result<Vec<String>, String> {
    let c = out.c;
    let border = if let Some(by) = beyond { run_out(border, &vec![true; border.0.len()], by).ok_or("Rohteil nicht lesbar")? } else { border.clone() };
    // Stop at every flat floor, so each is cut to its height.
    let mut stops: Vec<f64> = floors.iter().map(|f| f + c.floor_stock).filter(|f| *f < from - 1e-3 && *f > to + 1e-3).collect();
    stops.push(to);
    stops.sort_by(|a, b| b.total_cmp(a));
    stops.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
    let (mut at, mut cut, mut most) = (from, false, 0.0_f64);
    for stop in stops {
        for z in passes(at, stop, c.step_down) {
            let mut borders = vec![border.clone()];
            borders.extend(body.section(z - c.floor_stock)?.iter().map(Loop::reversed));
            let region = Region::new(borders, c.tool.diameter / 2.0 + c.wall_stock);
            cut |= region.clear(out, c.wall_stock, at, z, true);
            let (whole, rest) = unreached(&region.shape, c.wall_stock, c.tool.diameter / 2.0 - FIT);
            if rest > (whole * 0.002).max(0.5) {
                most = most.max(rest);
            }
            at = z;
        }
    }
    out.retract();
    out.left += most;
    let tight = format!("der Fräser kommt nicht in alle Engstellen, etwa {most:.0} mm² bleiben stehen");
    if cut { Ok(if most > 0.0 { vec![tight] } else { vec![] }) } else { Err("der Fräser findet nichts zu räumen".into()) }
}

/// Finishes slopes and curved faces with parallel lines, `angle` radians from X. Only where
/// `wanted`, and no deeper than `floor`.
pub fn parallel(out: &mut Out, part: &Part, box_: [f64; 4], angle: f64, wanted: &dyn Fn(P2) -> bool, floor: f64) -> Result<(), String> {
    let c = out.c;
    let r = c.tool.diameter / 2.0;
    let (s, k) = angle.sin_cos();
    let (u, v) = ([k, s], [-s, k]);
    let dot = |a: P2, b: P2| a[0] * b[0] + a[1] * b[1];
    let corners = [[box_[0], box_[1]], [box_[2], box_[1]], [box_[2], box_[3]], [box_[0], box_[3]]];
    let range = |d: P2| corners.iter().map(|p| dot(*p, d)).fold((f64::MAX, f64::MIN), |m, x| (m.0.min(x), m.1.max(x)));
    let ((u0, u1), (v0, v1)) = (range(u), range(v));
    let rows = ((v1 - v0) / c.step_over).ceil().max(1.0) as usize;
    let step = (r / 8.0).clamp(0.05, 0.4);
    let count = ((u1 - u0) / step).ceil().max(1.0) as usize;
    let surface = |p: P2| part.height(p, r, c.tool.form, floor) + c.floor_stock;
    // Down a wall no faster than the cutter plunges.
    let go = |out: &mut Out, p: [f64; 3]| {
        let (w, down) = (dist(out.here(), [p[0], p[1]]), out.at[2] - p[2]);
        let feed = if down > 3.0 * w { c.feed.min(c.plunge * w.hypot(down) / down) } else { c.feed };
        out.line([p[0], p[1]], p[2], feed);
    };
    let mut any = false;
    for row in 0..=rows {
        let y = v0 + (v1 - v0) * row as f64 / rows as f64;
        let mut runs: Vec<Vec<[f64; 3]>> = Vec::new();
        let mut open = false;
        for i in 0..=count {
            let x = u0 + (u1 - u0) * i as f64 / count as f64;
            let p = [u[0] * x + v[0] * y, u[1] * x + v[1] * y];
            if !wanted(p) {
                open = false;
                continue;
            }
            let z = surface(p);
            if !open {
                runs.push(Vec::new());
                open = true;
            }
            if let Some(run) = runs.last_mut() {
                run.push([p[0], p[1], z]);
            }
        }
        // There and back.
        if row % 2 == 1 {
            runs.reverse();
            runs.iter_mut().for_each(|r| r.reverse());
        }
        for run in runs {
            let mut whole = vec![run[0]];
            run.windows(2).for_each(|w| along_surface(&surface, w[0], w[1], &mut whole));
            let run = simplify(&whole, 0.003);
            let first = run[0];
            let start = [first[0], first[1]];
            let gap = dist(out.here(), start);
            // Along the surface to the next line, when it is right beside.
            let n = (gap / step).ceil().max(1.0) as usize;
            let (from, z) = (out.here(), out.at[2]);
            if any && out.at[2] < c.safe && gap < 3.0 * c.step_over + step {
                let mut way = vec![[from[0], from[1], z]];
                for j in 1..=n {
                    let p = add(from, sub(start, from), j as f64 / n as f64);
                    along_surface(&surface, way[way.len() - 1], [p[0], p[1], surface(p)], &mut way);
                }
                way.iter().for_each(|p| go(out, *p));
            } else {
                // The stock may still be whole here.
                out.enter(start, c.top.max(first[2]), first[2]);
            }
            run[1..].iter().for_each(|p| go(out, *p));
            any = true;
        }
    }
    out.retract();
    if any { Ok(()) } else { Err("es gibt keine geneigten Flächen im gewählten Bereich".into()) }
}

/// Adds the points after `a` up to `b` between which straight lines follow the surface. A wall is
/// climbed, and left, straight.
fn along_surface(surface: &dyn Fn(P2) -> f64, a: [f64; 3], b: [f64; 3], out: &mut Vec<[f64; 3]>) {
    let (w, rise) = (dist([a[0], a[1]], [b[0], b[1]]), b[2] - a[2]);
    if w > 0.02 {
        let m = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
        let z = surface(m);
        if (z - (a[2] + b[2]) / 2.0).abs() > 0.004 {
            along_surface(surface, a, [m[0], m[1], z], out);
            along_surface(surface, [m[0], m[1], z], b, out);
            return;
        }
    } else if rise.abs() > 0.02_f64.max(2.0 * w) {
        out.push(if rise > 0.0 { [a[0], a[1], b[2]] } else { [b[0], b[1], a[2]] });
    }
    out.push(b);
}

/// Leaves out points within `tol` of the line past them.
pub fn simplify(p: &[[f64; 3]], tol: f64) -> Vec<[f64; 3]> {
    let mut out = vec![p[0]];
    let mut from = 0;
    while from + 1 < p.len() {
        // The furthest end reached in doubling steps, then narrowed down.
        let fits = |to: usize| {
            let (a, b) = (p[from], p[to]);
            let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let l2 = d.iter().map(|c| c * c).sum::<f64>().max(1e-18);
            p[from + 1..to].iter().all(|q| {
                let t = (0..3).map(|k| (q[k] - a[k]) * d[k]).sum::<f64>() / l2;
                (0..3).map(|k| (a[k] + d[k] * t - q[k]).powi(2)).sum::<f64>() <= tol * tol
            })
        };
        let (mut good, mut step) = (from + 1, 1);
        while good + step < p.len() && step < 256 && fits(good + step) {
            good += step;
            step *= 2;
        }
        while step > 0 {
            if good + step < p.len() && fits(good + step) {
                good += step;
            }
            step /= 2;
        }
        out.push(p[good]);
        from = good;
    }
    out
}

/// Edges in square cells, to find those near a point.
pub struct Grid {
    cell: f64,
    edges: Vec<(P2, P2)>,
    cells: HashMap<(i32, i32), Vec<u32>>,
}

impl Grid {
    pub fn new(edges: impl Iterator<Item = (P2, P2)>, reach: f64) -> Grid {
        let mut g = Grid { cell: reach.max(4.0), edges: edges.collect(), cells: HashMap::new() };
        for (i, (a, b)) in g.edges.iter().enumerate() {
            let c = |v: f64| (v / g.cell).floor() as i32;
            for x in c(a[0].min(b[0]) - reach)..=c(a[0].max(b[0]) + reach) {
                for y in c(a[1].min(b[1]) - reach)..=c(a[1].max(b[1]) + reach) {
                    // Only cells the edge can reach, so a long diagonal does not fill its box.
                    let middle = [(x as f64 + 0.5) * g.cell, (y as f64 + 0.5) * g.cell];
                    if point_seg(middle, *a, *b) <= reach + 0.71 * g.cell {
                        g.cells.entry((x, y)).or_default().push(i as u32);
                    }
                }
            }
        }
        g
    }
    /// The distance to the nearest edge, if it is below `limit` (at most the grid's reach).
    pub fn nearest(&self, p: P2, limit: f64) -> Option<f64> {
        let key = ((p[0] / self.cell).floor() as i32, (p[1] / self.cell).floor() as i32);
        let near = self.cells.get(&key)?.iter().map(|&i| &self.edges[i as usize]);
        let d = near.map(|e| point_seg(p, e.0, e.1)).fold(f64::MAX, f64::min);
        (d < limit).then_some(d)
    }
}

/// Follows every movement and refuses one that would cut into the part, by more than
/// `tolerance` sideways or down, or by `inward` sideways where that is wanted; on the way into one
/// of the `freed` corners by what that takes. It asks the part's triangles, not the contours the paths came from.
#[allow(clippy::too_many_arguments)]
pub fn check(name: &str, tool: &Tool, moves: &[Move], part: &Part, top: f64, tolerance: f64, inward: f64, freed: &[Corner]) -> Result<(), String> {
    let r = tool.diameter / 2.0;
    let side = 0.03 + tolerance;
    let mut at: Option<[f64; 3]> = None;
    for m in moves {
        let to = m.to();
        let from = at.unwrap_or([to[0], to[1], to[2].max(top)]);
        at = Some(to);
        if from[2].min(to[2]) >= top - 1e-6 {
            continue;
        }
        let seg = match m {
            Move::Arc(_, c, cw, _) => arc_seg(from, to, *c, *cw),
            _ => Seg { a: [from[0], from[1]], b: [to[0], to[1]], bulge: 0.0 },
        };
        let corner = freed.iter().find(|k| k.holds(&seg));
        // Steep moves in steps of their height too: they may pass through a wall.
        let steep = if seg.len() > 1e-6 { (to[2] - from[2]).abs() / 0.5 } else { 0.0 };
        let n = (seg.len() / 0.5_f64.min(r / 4.0)).max(steep).ceil().max(1.0) as usize;
        for k in 0..=n {
            let t = k as f64 / n as f64;
            let p = if seg.len() < 1e-9 { seg.b } else { seg.at(t) };
            let z = from[2] + (to[2] - from[2]) * t;
            if let Form::Under { .. } = tool.form {
                let bite = part.bite(p, z, r, tool.form);
                if bite > side + inward {
                    return Err(format!("Kollisionsprüfung: \"{name}\" würde bei X{:.2} Y{:.2} Z{z:.2} (Modell) {bite:.2} mm seitlich ins Teil schneiden", p[0], p[1]));
                }
                let low = part.height(p, (r - side - inward).max(0.01), Form::Flat, f64::MIN);
                if seg.len() < 1e-6 && low > from[2].min(to[2]) + 0.02 {
                    return Err(format!("Kollisionsprüfung: \"{name}\" würde bei X{:.2} Y{:.2} (Modell) von oben ins Teil fahren", p[0], p[1]));
                }
                continue;
            }
            let inward = inward + corner.map_or(0.0, |k| k.into * dist(p, k.at));
            // A pointed or round cutter leaning on a slope is off by the same amount in height.
            let slack = match tool.form {
                Form::Flat | Form::Under { .. } => 2e-3,
                Form::Ball | Form::Bull(_) => side,
                Form::Cone { angle, .. } => side * (1.0 + 1.0 / (angle.to_radians() / 2.0).tan()),
            };
            let shrink = if matches!(tool.form, Form::Flat | Form::Bull(_)) { side + inward } else { 0.0 };
            // A flat cutter sits at least as high as any other and is quicker to work out.
            // What lies lower need not be looked at.
            let mut floor = part.height(p, (r - shrink).max(0.01), Form::Flat, z);
            if floor > z + slack && tool.form != Form::Flat {
                floor = part.height(p, (r - shrink).max(0.01), tool.form, z);
            }
            if floor > z + slack {
                return Err(format!("Kollisionsprüfung: \"{name}\" würde bei X{:.2} Y{:.2} Z{z:.2} (Modell) {:.2} mm tief ins Teil schneiden", p[0], p[1], floor - z));
            }
            // Above its flutes the tool is as thick as its shank.
            if tool.shank > tool.diameter + 0.01 {
                let wide = part.height(p, tool.shank / 2.0 - side - inward, Form::Flat, z);
                if wide > z + tool.flute_length {
                    return Err(format!("Kollisionsprüfung: Bei \"{name}\" streift der Schaft (D{:.2}) das Teil bei X{:.2} Y{:.2} Z{z:.2} (Modell). Ein Fräser mit längerer Schneide hilft", tool.shank, p[0], p[1]));
                }
            }
        }
    }
    Ok(())
}
