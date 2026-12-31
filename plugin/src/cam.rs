//! Turns one operation at a time into tool movements.

use crate::drop::{Part, Shape as Form};
use crate::geom::*;
use crate::model::{Chamfer, Feature, Kind};
use crate::sim::Stock;
use cavalier_contours::polyline::{PlineSource, PlineSourceMut, PlineVertex, Polyline};
use cavalier_contours::shape_algorithms::{Shape, ShapeOffsetOptions};
use std::collections::HashMap;

/// How much closer than its radius the cutter may run to a wall, so a slot as wide as the cutter
/// still has a path.
const FIT: f64 = 0.005;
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
    /// From the tip to the collet.
    pub reach: f64,
}

impl Tool {
    /// Whether it is the same piece of metal, however fast it turns and whatever it is called.
    pub fn same_as(&self, o: &Tool) -> bool {
        let sizes = |t: &Tool| [t.diameter, t.flute_length, t.shank, t.reach];
        self.kind == o.kind && self.form == o.form && sizes(self) == sizes(o)
    }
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
    /// Rough with this on the walls, then take it off in one pass at full depth.
    pub finish: Option<f64>,
    /// The slope of a ramp into the material.
    pub ramp: f64,
    /// The radius of the arcs onto and off a finished wall.
    pub lead: f64,
    pub through: f64,
    pub tabs: usize,
    pub tab_width: f64,
    pub tab_height: f64,
    pub peck: f64,
    /// Where the material starts, and where rapid moves sideways are safe.
    pub top: f64,
    pub safe: f64,
}

#[derive(Clone, Copy, Debug)]
pub enum Move {
    Rapid([f64; 3]),
    Line([f64; 3], f64),
    /// To the point, around the centre, clockwise or not, at the feed.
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
        sweep += std::f64::consts::TAU;
    }
    let bulge = (sweep / 4.0).tan();
    Seg { a: [from[0], from[1]], b: [to[0], to[1]], bulge: if cw { -bulge } else { bulge } }
}

pub struct Out<'a> {
    pub c: &'a Cut,
    pub at: [f64; 3],
    pub moves: Vec<Move>,
}

impl<'a> Out<'a> {
    pub fn new(c: &'a Cut, at: P2) -> Out<'a> {
        Out { c, at: [at[0], at[1], c.safe], moves: Vec::new() }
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
    fn seg(&mut self, s: &Seg, z: f64, feed: f64) {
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

    /// Runs from `s0` to `s1` (lengths, `s1` may pass the end) while the depth goes from `z0` to `z1`.
    fn run(&self, out: &mut Out, s0: f64, s1: f64, z0: f64, z1: f64, feed: f64) {
        let level = (z0 - z1).abs() < 1e-9;
        let depth = |s: f64| if s1 - s0 < 1e-12 { z1 } else { z0 + (z1 - z0) * ((s - s0) / (s1 - s0)).clamp(0.0, 1.0) };
        // Corners, and both ends of each tab, on every lap it covers.
        let mut stops = vec![s0, s1];
        for lap in (s0 / self.length).floor() as i64..=(s1 / self.length).floor() as i64 {
            let base = lap as f64 * self.length;
            let tabs = self.tabs.spans.iter().flat_map(|t| [t.0, t.1]);
            stops.extend(self.ends.iter().copied().chain(tabs).map(|e| base + e).filter(|e| *e > s0 + 1e-7 && *e < s1 - 1e-7));
        }
        stops.sort_by(f64::total_cmp);
        for w in stops.windows(2).filter(|w| w[1] - w[0] > 1e-7) {
            let middle = ((w[0] + w[1]) / 2.0).rem_euclid(self.length);
            let i = self.ends.iter().position(|e| middle < *e).unwrap_or(self.segs.len() - 1);
            let (seg, end) = (&self.segs[i], self.ends[i]);
            let start = end - seg.len();
            let lap = (w[0] + w[1]) / 2.0 - middle;
            let t = |s: f64| ((s - lap - start) / seg.len()).clamp(0.0, 1.0);
            let part = seg.part(t(w[0]), t(w[1]));
            let on_tab = self.tabs.spans.iter().any(|s| middle > s.0 && middle < s.1);
            let z = |s: f64| if on_tab { depth(s).max(self.tabs.top) } else { depth(s) };
            // Up onto a tab, or down behind it at the plunge feed.
            let down = if z(w[0]) < out.at[2] - 1e-6 { out.c.plunge } else { feed };
            out.line(part.a, z(w[0]), down);
            if level || on_tab && z(w[0]) == z(w[1]) {
                out.seg(&part, z(w[1]), feed);
            } else {
                // Estlcam's arcs are level, so a ramp is made of short lines.
                let n = chords(&part, 0.01).max(if on_tab { part.len().ceil() as usize } else { 1 });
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
            return 0.0;
        }
        let mut at = s;
        if drop > 1e-9 {
            let ramp = (drop / out.c.ramp).min(5.0 * self.length);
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

fn offsets(shape: &Shape<f64>, by: f64) -> Shape<f64> {
    shape.parallel_offset(by, &ShapeOffsetOptions::default())
}

fn loops(shape: &Shape<f64>) -> Vec<Loop> {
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
fn corner_rest(l: &Loop, r: f64) -> f64 {
    let rest = |i: usize| {
        let turn = turn(l, i);
        if turn < 1e-3 { 0.0 } else { r * r * ((turn / 2.0).tan() - turn / 2.0) }
    };
    (0..l.0.len()).map(rest).sum()
}

/// The contour with its open stretches moved out by `by`, so the cutter clears the edge.
fn run_out(contour: &Loop, open: &[bool], by: f64) -> Option<Loop> {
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
        let step = out.c.step_over.min(1.8 * r * (sharpest / 2.0).sin()).max(0.2 * r);
        let mut rings = Vec::new();
        for k in 0..20_000 {
            let mut next = loops(&offsets(&self.shape, r + keep + step * k as f64));
            if coarse {
                next = next.iter().map(straightened).filter(|l| l.0.len() > 2).collect();
            }
            if next.is_empty() {
                break;
            }
            rings.push(next);
        }
        let limit = r + keep - 0.02;
        let direct = |a: P2, b: P2| {
            let n = (dist(a, b) / 0.5).ceil().max(1.0) as usize;
            dist(a, b) < 4.0 * r && (0..=n).all(|i| self.walls.nearest(add(a, sub(b, a), i as f64 / n as f64), limit).is_none())
        };
        let mut down = false;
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
                    out.enter(start, from, from);
                    track.pass(out, 0.0, from, z);
                }
                down = true;
            }
        }
        !rings.is_empty()
    }

    /// Once along every wall at `z`, with arcs onto and off it.
    fn finish(&self, out: &mut Out, keep: f64, from: f64, z: f64) {
        let r = out.c.tool.diameter / 2.0 - FIT + keep;
        for l in loops(&offsets(&self.shape, r)) {
            let l = if out.c.climb { l } else { l.reversed() };
            let free = |p: P2| self.walls.nearest(p, r - 0.02).is_none() && inside(&self.borders, p);
            wall_pass(out, &l, out.c.climb, &free, from, z);
        }
    }
}

/// A path from a mesh's many short pieces, as fewer lines.
fn straightened(l: &Loop) -> Loop {
    let p = crate::model::thin(&l.points(0.005), 0.01);
    Loop((0..p.len()).map(|i| Seg { a: p[i], b: p[(i + 1) % p.len()], bulge: 0.0 }).collect())
}

fn inside(borders: &[Loop], p: P2) -> bool {
    borders.iter().fold(false, |i, l| i ^ l.contains(p))
}

/// Goes around `l` at `z` once. The arcs on and off lie on its left or right, as far as `free`
/// allows.
fn wall_pass(out: &mut Out, l: &Loop, left: bool, free: &dyn Fn(P2) -> bool, from: f64, z: f64) {
    let longest = l.0.iter().max_by(|a, b| a.len().total_cmp(&b.len())).map(|s| s.at(0.5)).unwrap_or_default();
    let l = l.started_near(longest);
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
    let lead = [1.0, 0.5, 0.25].iter().map(|k| k * out.c.lead).find(|&k| k > 0.05 && fits(k));
    if let Some((on, off)) = lead.map(arcs) {
        out.enter(on.a, from, z);
        out.seg(&on, z, out.c.feed);
        l.0.iter().for_each(|s| out.seg(s, z, out.c.feed));
        out.seg(&off, z, out.c.feed);
    } else {
        out.enter(p, from, from);
        Track::new(&l, Tabs::default()).pass(out, 0.0, from, z);
    }
}

/// Clears a pocket or a cut-out whole. Returns what stays standing.
pub fn pocket(out: &mut Out, f: &Feature, from: f64, bottom: f64) -> Result<Vec<String>, String> {
    let c = out.c;
    let through = f.kind == Kind::Cutout;
    let to = if through { bottom - c.through } else { f.to + c.floor_stock };
    if to >= from - 1e-6 {
        return Ok(vec![]);
    }
    let r = c.tool.diameter / 2.0 - FIT;
    let contour = run_out(&f.contour, &f.open, c.tool.diameter / 2.0 + 0.5).ok_or("eine zum Rand offene Tasche ist zu verwinkelt")?;
    let mut borders = vec![contour];
    borders.extend(f.islands.iter().map(Loop::reversed));
    let corners: f64 = borders.iter().map(|b| corner_rest(b, r)).sum();
    let region = Region::new(borders, c.tool.diameter / 2.0 + c.wall_stock + c.finish.unwrap_or(0.0));
    let first = offsets(&region.shape, r + c.wall_stock);
    if loops(&first).is_empty() {
        return Err("der Fräser passt nicht hinein".into());
    }
    let mut warnings = Vec::new();
    if c.wall_stock == 0.0 {
        let whole = area(&region.shape);
        let rest = whole - area(&offsets(&first, -r)) - corners;
        if rest > (whole * 0.002).max(0.5) {
            warnings.push(format!("der Fräser kommt nicht in alle Engstellen, etwa {rest:.0} mm² bleiben stehen"));
        }
    }
    let rough = c.wall_stock + c.finish.unwrap_or(0.0);
    // Too tight for the allowance: rough to the wall instead.
    let rough = if loops(&offsets(&region.shape, r + rough)).is_empty() { c.wall_stock } else { rough };
    let mut at = from;
    for z in passes(from, to, c.step_down) {
        region.clear(out, rough, at, z, false);
        at = z;
    }
    if rough > c.wall_stock {
        region.finish(out, c.wall_stock, from, to);
    }
    out.retract();
    Ok(warnings)
}

/// What adaptive clearing leaves for the pass along the wall.
const SKIN: f64 = 0.2;
/// Kept from slopes besides the allowance: 0.02 for thinned lines, 0.04 for the final check, and
/// some for the raster.
const SPARE: f64 = 0.08;

/// Once along every wall. Where the cutter is buried, in several passes.
fn walls(out: &mut Out, stock: &mut Stock, region: &Region, keep: f64, from: f64, z: f64) {
    let r = out.c.tool.diameter / 2.0;
    for l in loops(&offsets(&region.shape, r - FIT + keep)) {
        let p = l.points(0.05);
        let next = |i: usize| p[(i + 1) % p.len()];
        if !(0..p.len()).any(|i| stock.touches(p[i], next(i), r - 0.05, z)) {
            continue;
        }
        let mut buried = false;
        for i in 0..p.len() {
            let n = (dist(p[i], next(i)) / 1.0_f64.min(r)).ceil().max(1.0) as usize;
            for k in 0..n {
                let q = |k: usize| add(p[i], sub(next(i), p[i]), k as f64 / n as f64);
                buried |= stock.engaged(q(k + 1), r, z) > 2.3;
                stock.slot(q(k), q(k + 1), r, z);
            }
        }
        let l = if out.c.climb { l } else { l.reversed() };
        if buried {
            let l = l.started_near(out.here());
            let track = Track::new(&l, Tabs::default());
            out.enter(l.0[0].a, from, from);
            let (mut s, mut z0) = (0.0, from);
            for z in passes(from, z, out.c.slot_down) {
                s = track.pass(out, s, z0, z);
                z0 = z;
            }
        } else {
            let free = |p: P2| region.walls.nearest(p, r - FIT + keep - 0.02).is_none() && inside(&region.borders, p);
            wall_pass(out, &l, out.c.climb, &free, from, z);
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
    let region = Region::new(borders, c.tool.diameter / 2.0 + c.wall_stock + SKIN);
    let first = offsets(&region.shape, r + c.wall_stock);
    if loops(&first).is_empty() {
        return Err("der Fräser passt nicht hinein".into());
    }
    let mut warnings = Vec::new();
    if c.wall_stock == 0.0 {
        let whole = area(&region.shape);
        let rest = whole - area(&offsets(&first, -r)) - corners;
        if rest > (whole * 0.002).max(0.5) {
            warnings.push(format!("der Fräser kommt nicht in alle Engstellen, etwa {rest:.0} mm² bleiben stehen"));
        }
    }
    let mut at = from;
    for z in passes(from, to, c.step_down) {
        crate::adaptive::clear(out, stock, &region.borders, c.wall_stock + SKIN, at, z, c.load)?;
        walls(out, stock, &region, c.wall_stock, at, z);
        at = z;
    }
    out.retract();
    Ok(warnings)
}

/// Roughs a part adaptively. After each deep step, slopes are cut in steps of `slot_down` on the
/// way up.
pub fn adaptive_rough(out: &mut Out, stock: &mut Stock, triangles: &[[[f64; 3]; 3]], border: &Loop, around: bool, from: f64, to: f64, floors: &[f64]) -> Result<Vec<String>, String> {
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
                borders.extend(crate::model::section(triangles, level - c.floor_stock)?.iter().map(Loop::reversed));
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

/// The middles of a contour's tabs.
fn tab_places(l: &Loop, c: &Cut) -> Vec<P2> {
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

/// The tabs around `places` on a loop near them.
fn tabs_on(l: &Loop, places: &[P2], c: &Cut, bottom: f64) -> Tabs {
    let (length, half) = (l.length(), (c.tab_width + c.tool.diameter) / 2.0);
    let mut spans = Vec::new();
    for p in places {
        let (mut best, mut sum) = ((f64::MAX, 0.0), 0.0);
        for s in &l.0 {
            let n = (s.len() / 0.2).ceil().max(1.0) as usize;
            for k in 0..n {
                let t = k as f64 / n as f64;
                let d = dist(s.at(t), *p);
                if d < best.0 {
                    best = (d, sum + t * s.len());
                }
            }
            sum += s.len();
        }
        let (a, b) = (best.1 - half, best.1 + half);
        spans.push((a.max(0.0), b.min(length)));
        // Over the loop's start.
        if a < 0.0 {
            spans.push((length + a, length));
        }
        if b > length {
            spans.push((0.0, b - length));
        }
    }
    Tabs { spans, top: bottom + c.tab_height }
}

/// Follows a contour, outside an outline and inside anything else.
pub fn contour(out: &mut Out, f: &Feature, from: f64, bottom: f64, part: &Part) -> Result<Vec<String>, String> {
    let c = out.c;
    let outside = f.kind == Kind::Outline;
    let to = if f.kind == Kind::Pocket { f.to + c.floor_stock } else { bottom - c.through };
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
        return Err("der Fräser passt nicht hinein".into());
    }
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
        let rest = side * (f.contour.area() - back) - corner_rest(corners, r);
        if rest > (f.contour.area() * 0.0005).max(0.5) {
            warnings.push(format!("der Fräser kommt nicht in alle Engstellen, etwa {rest:.0} mm² bleiben stehen"));
        }
    }
    let through = f.kind != Kind::Pocket;
    let extra = c.finish.unwrap_or(0.0);
    let rough = if extra > 0.0 { paths(c.wall_stock + extra) } else { Vec::new() };
    let finish = !rough.is_empty();
    let mut places: Vec<P2> = Vec::new();
    for l in if finish { &rough } else { &last } {
        // Start in the middle of the longest straight, away from corners.
        let longest = l.0.iter().max_by(|a, b| a.len().total_cmp(&b.len())).map(|s| s.at(0.5)).unwrap_or_default();
        let l = l.started_near(longest);
        let mine = if through { tab_places(&l, c) } else { vec![] };
        let tabs = tabs_on(&l, &mine, c, bottom);
        places.extend(mine);
        if through && tabs.spans.is_empty() && c.tabs > 0 {
            warnings.push("die Kontur ist zu kurz für Haltestege, das Teil löst sich beim letzten Durchgang".into());
        }
        let track = Track::new(&l, tabs);
        out.enter(l.0[0].a, from, from);
        let (mut s, mut z0) = (0.0, from);
        for z in passes(from, to, c.step_down) {
            s = track.pass(out, s, z0, z);
            z0 = z;
        }
        out.retract();
    }
    if finish {
        for l in &last {
            // The tabs roughing left stay.
            let near = |p: &&P2| l.points(0.05).iter().zip(l.points(0.05).iter().cycle().skip(1)).any(|(a, b)| point_seg(**p, *a, *b) < extra + 0.1);
            let mine: Vec<P2> = places.iter().filter(near).copied().collect();
            let tabs = tabs_on(l, &mine, c, bottom);
            // Outside, arcs and part are on opposite sides of the path.
            let left = l.area() > 0.0;
            let left = if outside { !left } else { left };
            if tabs.spans.is_empty() {
                let free = |p: P2| part.height(p, r + c.wall_stock - 0.03, c.tool.form, f64::MIN) <= to + 1e-3;
                wall_pass(out, l, left, &free, from, to);
            } else {
                let track = Track::new(l, tabs);
                out.enter(l.0[0].a, from, from);
                track.pass(out, 0.0, from, to);
            }
            out.retract();
        }
    }
    Ok(warnings)
}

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
            out.enter(centre, f.high, f.low - (r - tip) / slope);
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
        out.enter(segs[0].a, f.high, z);
        segs.iter().for_each(|s| out.seg(s, z, c.feed));
        out.retract();
    }
    Ok(())
}

/// Roughs in level steps around the part's cross-sections, from `from` down to `to`.
pub fn rough(out: &mut Out, triangles: &[[[f64; 3]; 3]], border: &Loop, around: bool, from: f64, to: f64, floors: &[f64]) -> Result<(), String> {
    let c = out.c;
    let border = if around { run_out(border, &vec![true; border.0.len()], c.tool.diameter / 2.0 + 0.5).ok_or("Rohteil nicht lesbar")? } else { border.clone() };
    // Stop at every flat floor, so each is cut to its height.
    let mut stops: Vec<f64> = floors.iter().map(|f| f + c.floor_stock).filter(|f| *f < from - 1e-3 && *f > to + 1e-3).collect();
    stops.push(to);
    stops.sort_by(|a, b| b.total_cmp(a));
    stops.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
    let (mut at, mut cut) = (from, false);
    for stop in stops {
        for z in passes(at, stop, c.step_down) {
            let mut borders = vec![border.clone()];
            borders.extend(crate::model::section(triangles, z - c.floor_stock)?.iter().map(Loop::reversed));
            let region = Region::new(borders, c.tool.diameter / 2.0 + c.wall_stock);
            cut |= region.clear(out, c.wall_stock, at, z, true);
            at = z;
        }
    }
    out.retract();
    if cut { Ok(()) } else { Err("der Fräser findet nichts zu räumen".into()) }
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
            let z = part.height(p, r, c.tool.form, floor) + c.floor_stock;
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
            let run = simplify(&run, 0.003);
            let first = run[0];
            let start = [first[0], first[1]];
            let gap = dist(out.here(), start);
            // Along the surface to the next line, when it is right beside.
            let n = (gap / step).ceil().max(1.0) as usize;
            let from = out.here();
            if any && out.at[2] < c.safe && gap < 3.0 * c.step_over + step {
                for j in 1..=n {
                    let p = add(from, sub(start, from), j as f64 / n as f64);
                    let z = part.height(p, r, c.tool.form, floor) + c.floor_stock;
                    out.line(p, z, c.feed);
                }
            } else {
                // The stock may still be whole here.
                out.enter(start, c.top.max(first[2]), first[2]);
            }
            for p in &run[1..] {
                out.line([p[0], p[1]], p[2], c.feed);
            }
            any = true;
        }
    }
    out.retract();
    if any { Ok(()) } else { Err("es gibt keine geneigten Flächen im gewählten Bereich".into()) }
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
/// `tolerance` sideways or down. It asks the part's triangles, not the contours the paths came from.
pub fn check(name: &str, tool: &Tool, moves: &[Move], part: &Part, top: f64, tolerance: f64) -> Result<(), String> {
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
        let n = (seg.len() / 0.5_f64.min(r / 4.0)).ceil().max(1.0) as usize;
        for k in 0..=n {
            let t = k as f64 / n as f64;
            let p = if seg.len() < 1e-9 { seg.b } else { seg.at(t) };
            let z = from[2] + (to[2] - from[2]) * t;
            // A pointed or round cutter leaning on a slope is off by the same amount in height.
            let slack = match tool.form {
                Form::Flat => 2e-3,
                Form::Ball | Form::Bull(_) => side,
                Form::Cone { angle, .. } => side * (1.0 + 1.0 / (angle.to_radians() / 2.0).tan()),
            };
            let shrink = if matches!(tool.form, Form::Flat | Form::Bull(_)) { side } else { 0.0 };
            let floor = part.height(p, (r - shrink).max(0.01), tool.form, f64::MIN);
            if floor > z + slack {
                return Err(format!("Kollisionsprüfung: \"{name}\" würde bei X{:.2} Y{:.2} Z{z:.2} (Modell) {:.2} mm tief ins Teil schneiden", p[0], p[1], floor - z));
            }
            // Above its flutes the tool is as thick as its shank.
            if tool.shank > tool.diameter + 0.01 {
                let wide = part.height(p, tool.shank / 2.0 - side, Form::Flat, f64::MIN);
                if wide > z + tool.flute_length {
                    return Err(format!("Kollisionsprüfung: Bei \"{name}\" streift der Schaft (D{:.2}) das Teil bei X{:.2} Y{:.2} Z{z:.2} (Modell). Ein Fräser mit längerer Schneide hilft", tool.shank, p[0], p[1]));
                }
            }
        }
    }
    Ok(())
}
