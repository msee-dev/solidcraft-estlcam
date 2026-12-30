//! Turns features into tool movements and checks them against the model.

use crate::geom::*;
use crate::model::{Feature, Kind, Model};
use cavalier_contours::polyline::{PlineSource, PlineSourceMut, PlineVertex, Polyline};
use cavalier_contours::shape_algorithms::{Shape, ShapeOffsetOptions};
use std::collections::HashMap;

/// How much closer than its radius the cutter may run to a wall, so a slot as wide as the cutter
/// still has a path.
const FIT: f64 = 0.005;
/// The slope of a ramp into the material: 3 degrees.
const RAMP: f64 = 0.0524;
/// How far above the workpiece a rapid move down stops.
const CLEAR: f64 = 1.0;

#[derive(Clone, Debug)]
pub struct Settings {
    pub tool: u32,
    pub diameter: f64,
    pub rpm: u32,
    pub feed: f64,
    pub plunge: f64,
    pub step_down: f64,
    /// Fraction of the diameter.
    pub step_over: f64,
    pub climb: bool,
    /// How far below the workpiece a cut goes through.
    pub through: f64,
    pub safe: f64,
    pub tabs: usize,
    pub tab_width: f64,
    pub tab_height: f64,
    /// Drill holes up to this diameter with drills instead of milling them.
    pub drill_max: Option<f64>,
    pub drill_tool: u32,
    pub drill_rpm: u32,
    pub drill_feed: f64,
    pub drill_peck: f64,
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

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OpKind {
    Drill,
    Pocket,
    Cutout,
    Outline,
}

#[derive(Clone, Debug)]
pub struct Tool {
    pub number: u32,
    pub diameter: f64,
    pub rpm: u32,
    pub drill: bool,
}

#[derive(Clone, Debug)]
pub struct Op {
    pub kind: OpKind,
    pub name: String,
    pub tool: Tool,
    pub moves: Vec<Move>,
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

struct Out<'a> {
    s: &'a Settings,
    top: f64,
    at: [f64; 3],
    moves: Vec<Move>,
}

impl Out<'_> {
    fn push(&mut self, m: Move) {
        self.at = m.to();
        self.moves.push(m);
    }
    fn line(&mut self, p: P2, z: f64, feed: f64) {
        if dist(p, [self.at[0], self.at[1]]) > 1e-6 || (z - self.at[2]).abs() > 1e-6 {
            self.push(Move::Line([p[0], p[1], z], feed));
        }
    }
    fn retract(&mut self) {
        self.push(Move::Rapid([self.at[0], self.at[1], self.top + self.s.safe]));
    }
    /// Over `p` at the safe height, then down to `z`; from just above the workpiece at the feed.
    fn enter(&mut self, p: P2, z: f64) {
        self.push(Move::Rapid([p[0], p[1], self.top + self.s.safe]));
        self.push(Move::Rapid([p[0], p[1], self.top + CLEAR.min(self.s.safe)]));
        self.line(p, z, self.s.plunge);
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
        let laps = (s0 / self.length).floor() as i64..=(s1 / self.length).floor() as i64;
        for lap in laps {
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
            // Up onto a tab or down behind it.
            out.line(part.a, z(w[0]), self_feed(out, z(w[0]), feed));
            if level || on_tab && z(w[0]) == z(w[1]) {
                if part.is_arc() {
                    let to = [part.b[0], part.b[1], z(w[1])];
                    out.push(Move::Arc(to, part.center(), part.bulge < 0.0, feed));
                } else {
                    out.line(part.b, z(w[1]), feed);
                }
            } else {
                // Estlcam's arcs are level, so a ramp is made of short lines.
                let n = chords(&part, 0.01).max(if on_tab { (part.len()).ceil() as usize } else { 1 });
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
            out.line(self.segs[0].a, z, out.s.plunge);
            return 0.0;
        }
        let mut at = s;
        if drop > 1e-9 {
            let ramp = (drop / RAMP).min(5.0 * self.length);
            // The vertical part of the feed stays within the plunge feed.
            let feed = out.s.feed.min(out.s.plunge * ramp.hypot(drop) / drop);
            self.run(out, at, at + ramp, z0, z, feed);
            at += ramp;
        }
        self.run(out, at, at + self.length, z, z, out.s.feed);
        (at + self.length).rem_euclid(self.length)
    }
}

/// A vertical move uses the plunge feed.
fn self_feed(out: &Out, z: f64, feed: f64) -> f64 {
    if z < out.at[2] - 1e-6 {
        out.s.plunge
    } else {
        feed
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

/// What a round cutter of radius `r` has to leave in the sharp corners of `l`, on the side to its
/// left.
fn corner_rest(l: &Loop, r: f64) -> f64 {
    let n = l.0.len();
    (0..n)
        .map(|i| {
            let (u, v) = (l.0[i].tangent(1.0), l.0[(i + 1) % n].tangent(0.0));
            let turn = (u[0] * v[1] - u[1] * v[0]).atan2(u[0] * v[0] + u[1] * v[1]);
            if turn < 1e-3 {
                return 0.0;
            }
            r * r * ((turn / 2.0).tan() - turn / 2.0)
        })
        .sum()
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

fn label(f: &Feature, top: f64) -> String {
    let b = f.contour.bbox();
    let size = match f.contour.circle() {
        Some((_, r)) => format!("D{:.2}", 2.0 * r),
        None => format!("{:.1} x {:.1}", b[2] - b[0], b[3] - b[1]),
    };
    format!("{size}, Tiefe {:.2}", top - f.to)
}

fn clear_pocket(out: &mut Out, f: &Feature, to: f64) -> Result<Vec<String>, String> {
    let r = out.s.diameter / 2.0 - FIT;
    let contour = run_out(&f.contour, &f.open, out.s.diameter / 2.0 + 0.5)
        .ok_or("eine zum Rand offene Tasche ist zu verwinkelt")?;
    let mut borders = vec![contour];
    borders.extend(f.islands.iter().map(Loop::reversed));
    let region = Shape::from_plines(borders.iter().map(Loop::to_pline));
    let first = offsets(&region, r);
    let mut warnings = Vec::new();
    if loops(&first).is_empty() {
        return Err("der Fräser passt nicht hinein".into());
    }
    let rest = area(&region) - area(&offsets(&first, -r)) - borders.iter().map(|b| corner_rest(b, r)).sum::<f64>();
    if rest > (area(&region) * 0.002).max(0.5) {
        warnings.push(format!("der Fräser kommt nicht in alle Engstellen, etwa {rest:.0} mm² bleiben stehen"));
    }
    // In a sharp corner neighbouring paths are further apart: narrow the step so none is left.
    let sharpest = borders.iter().flat_map(|l| {
        (0..l.0.len()).map(|i| {
            let (u, v) = (l.0[i].tangent(1.0), l.0[(i + 1) % l.0.len()].tangent(0.0));
            std::f64::consts::PI - (u[0] * v[1] - u[1] * v[0]).atan2(u[0] * v[0] + u[1] * v[1]).abs()
        })
    });
    let sharpest = sharpest.fold(std::f64::consts::PI, f64::min);
    let step = (out.s.diameter * out.s.step_over).min(1.8 * r * (sharpest / 2.0).sin()).max(0.2 * r);
    let mut rings = vec![loops(&first)];
    for k in 1..20_000 {
        let next = loops(&offsets(&region, r + step * k as f64));
        if next.is_empty() {
            break;
        }
        rings.push(next);
    }
    let walls: Vec<(P2, P2)> = borders
        .iter()
        .flat_map(|l| {
            let p = l.points(0.01);
            (0..p.len()).map(|i| (p[i], p[(i + 1) % p.len()])).collect::<Vec<_>>()
        })
        .collect();
    let walls = Grid::new(walls.into_iter(), r);
    let direct = |a: P2, b: P2| {
        let n = (dist(a, b) / 0.5).ceil().max(1.0) as usize;
        (0..=n).all(|i| walls.nearest(add(a, sub(b, a), i as f64 / n as f64), r - 0.02).is_none())
    };
    let mut from = f.from;
    for z in passes(f.from, to, out.s.step_down) {
        let mut down = false;
        // From the middle out.
        for ring in rings.iter().rev() {
            let mut left: Vec<&Loop> = ring.iter().collect();
            while !left.is_empty() {
                let here = [out.at[0], out.at[1]];
                let near = |l: &Loop| l.points(0.1).iter().map(|p| dist(*p, here)).fold(f64::MAX, f64::min);
                let i = (0..left.len()).min_by(|a, b| near(left[*a]).total_cmp(&near(left[*b]))).unwrap_or(0);
                let l = left.swap_remove(i);
                let l = if out.s.climb { l.clone() } else { l.reversed() }.started_near(here);
                let track = Track::new(&l, Tabs::default());
                let start = l.0[0].a;
                if down && direct(here, start) {
                    out.line(start, z, out.s.feed);
                    track.pass(out, 0.0, z, z);
                } else {
                    out.retract();
                    out.enter(start, from);
                    track.pass(out, 0.0, from, z);
                }
                down = true;
            }
        }
        from = z;
    }
    out.retract();
    Ok(warnings)
}

fn place_tabs(l: &Loop, s: &Settings, bottom: f64) -> Tabs {
    let length = l.length();
    // The cutter's own width comes off both ends.
    let span = s.tab_width + s.diameter;
    let count = s.tabs.min((length / (2.0 * span)) as usize);
    let mut spans = Vec::new();
    let mut ends = Vec::new();
    let mut sum = 0.0;
    for seg in &l.0 {
        ends.push((sum, sum + seg.len(), seg.is_arc()));
        sum += seg.len();
    }
    for i in 0..count {
        let mut at = (i as f64 + 0.5) / count as f64 * length;
        // Off a corner, when the straight it is on has the room.
        if let Some(e) = ends.iter().find(|e| at >= e.0 && at < e.1 && !e.2 && e.1 - e.0 >= span) {
            at = at.clamp(e.0 + span / 2.0, e.1 - span / 2.0);
        }
        spans.push(((at - span / 2.0).max(0.0), (at + span / 2.0).min(length)));
    }
    Tabs { spans, top: bottom + s.tab_height }
}

fn follow(out: &mut Out, contour: &Loop, outside: bool, from: f64, to: f64, bottom: f64) -> Result<Vec<String>, String> {
    let r = out.s.diameter / 2.0 - if outside { 0.0 } else { FIT };
    let side = if outside { -1.0 } else { 1.0 };
    let paths: Vec<Polyline<f64>> = contour.to_pline().parallel_offset(side * r);
    let paths: Vec<&Polyline<f64>> = paths.iter().filter(|p| p.area() > 0.0).collect();
    if paths.is_empty() {
        return Err("der Fräser passt nicht hinein".into());
    }
    let mut warnings = Vec::new();
    let back: f64 = paths.iter().flat_map(|p| PlineSource::parallel_offset(*p, -side * r)).map(|p: Polyline<f64>| p.area()).sum();
    let corners = if outside { &contour.reversed() } else { contour };
    let rest = side * (contour.area() - back) - corner_rest(corners, r);
    if rest > (contour.area() * 0.0005).max(0.5) {
        warnings.push(format!("der Fräser kommt nicht in alle Engstellen, etwa {rest:.0} mm² bleiben stehen"));
    }
    for p in paths {
        // Climb milling with a clockwise spindle keeps the part on the right.
        let l = Loop::from_pline(p);
        let l = if outside == out.s.climb { l.reversed() } else { l };
        // Start in the middle of the longest straight, away from corners.
        let longest = l.0.iter().max_by(|a, b| a.len().total_cmp(&b.len())).map(|s| s.at(0.5)).unwrap_or_default();
        let l = l.started_near(longest);
        let tabs = place_tabs(&l, out.s, bottom);
        if tabs.spans.is_empty() && out.s.tabs > 0 {
            warnings.push("die Kontur ist zu kurz für Haltestege, das Teil löst sich beim letzten Durchgang".into());
        }
        let track = Track::new(&l, tabs);
        out.enter(l.0[0].a, from);
        let (mut s, mut z0) = (0.0, from);
        for z in passes(from, to, out.s.step_down) {
            s = track.pass(out, s, z0, z);
            z0 = z;
        }
        out.retract();
    }
    Ok(warnings)
}

fn drill(out: &mut Out, at: P2, to: f64) {
    let top = out.top;
    out.push(Move::Rapid([at[0], at[1], top + out.s.safe]));
    out.push(Move::Rapid([at[0], at[1], top + CLEAR.min(out.s.safe)]));
    let mut last = top;
    for z in passes(top, to, out.s.drill_peck) {
        if last < top {
            // Clear the chips, then back down to just above the ground.
            out.push(Move::Rapid([at[0], at[1], top + CLEAR.min(out.s.safe)]));
            out.push(Move::Rapid([at[0], at[1], (last + 0.5).min(top + CLEAR.min(out.s.safe))]));
        }
        out.push(Move::Line([at[0], at[1], z], out.s.drill_feed));
        last = z;
    }
    out.retract();
}

pub struct Plan {
    pub ops: Vec<Op>,
    /// What stays uncut.
    pub warnings: Vec<String>,
}

/// Plans all cuts: drilling first, then pockets from the top down, cut-outs, and outlines last.
pub fn plan(model: &Model, s: &Settings) -> Result<Plan, String> {
    let mill = Tool { number: s.tool, diameter: s.diameter, rpm: s.rpm, drill: false };
    let (mut ops, mut warnings): (Vec<Op>, Vec<String>) = (Vec::new(), Vec::new());
    let (top, bottom) = (model.top, model.bottom);
    let fresh = |at: [f64; 3]| Out { s, top, at, moves: Vec::new() };

    let hole = |f: &Feature| match (s.drill_max, f.contour.circle()) {
        (Some(max), Some((c, r))) if f.kind != Kind::Outline && f.islands.is_empty() && !f.open.contains(&true) && 2.0 * r <= max + 1e-6 => Some((c, r)),
        _ => None,
    };
    let mut drills: Vec<(f64, Vec<(P2, f64)>)> = Vec::new();
    let mut milled: Vec<&Feature> = Vec::new();
    for f in &model.features {
        let Some((c, r)) = hole(f) else {
            milled.push(f);
            continue;
        };
        // A drill's point (118 degrees) is 0.3 diameters long.
        let to = if f.to <= bottom + 1e-3 { bottom - s.through - 0.6 * r } else { f.to };
        match drills.iter_mut().find(|d| (d.0 - 2.0 * r).abs() < 0.01) {
            Some(d) => d.1.push((c, to)),
            None => drills.push((2.0 * r, vec![(c, to)])),
        }
    }
    drills.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut number = s.drill_tool;
    for (diameter, mut holes) in drills {
        while number == s.tool {
            number += 1;
        }
        let tool = Tool { number, diameter, rpm: s.drill_rpm, drill: true };
        number += 1;
        let mut out = fresh([0.0, 0.0, top + s.safe]);
        let count = holes.len();
        while !holes.is_empty() {
            let here = [out.at[0], out.at[1]];
            let i = (0..holes.len()).min_by(|a, b| dist(holes[*a].0, here).total_cmp(&dist(holes[*b].0, here))).unwrap_or(0);
            let (at, to) = holes.swap_remove(i);
            drill(&mut out, at, to);
        }
        ops.push(Op { kind: OpKind::Drill, name: format!("{count} x Bohrung D{diameter:.2}"), tool, moves: out.moves });
    }

    let rank = |f: &Feature| match f.kind {
        Kind::Pocket => 0,
        Kind::Cutout => 1,
        Kind::Outline => 2,
    };
    let mut at = [0.0, 0.0, top + s.safe];
    while !milled.is_empty() {
        // Within a group, floors that others start from come first; then the nearest.
        let order = |f: &&Feature| (rank(f), (-f.from * 1e3).round() as i64);
        let group = milled.iter().map(|f| order(f)).min().unwrap_or_default();
        let gap = |f: &Feature| {
            let b = f.contour.bbox();
            dist([(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0], [at[0], at[1]])
        };
        let candidates = (0..milled.len()).filter(|&i| order(&milled[i]) == group);
        let i = candidates.min_by(|a, b| gap(milled[*a]).total_cmp(&gap(milled[*b]))).unwrap_or(0);
        let f = milled.swap_remove(i);
        let mut out = fresh(at);
        let b = f.contour.bbox();
        let deep = bottom - s.through;
        let (kind, title, done) = match f.kind {
            Kind::Pocket => (OpKind::Pocket, "Tasche", clear_pocket(&mut out, f, f.to)),
            // A small cut-out is cleared whole, so no loose piece meets the cutter.
            Kind::Cutout if (b[2] - b[0]).min(b[3] - b[1]) <= 3.0 * s.diameter => {
                (OpKind::Cutout, "Durchbruch", clear_pocket(&mut out, f, deep))
            }
            Kind::Cutout => (OpKind::Cutout, "Ausschnitt", follow(&mut out, &f.contour, false, f.from, deep, bottom)),
            Kind::Outline => (OpKind::Outline, "Aussenkontur", follow(&mut out, &f.contour, true, f.from, deep, bottom)),
        };
        let name = format!("{title} {}", label(f, top));
        match done {
            Ok(w) => warnings.extend(w.into_iter().map(|w| format!("{name}: {w}"))),
            Err(e) => {
                warnings.push(format!("{name}: {e} (Fräser D{:.2})", s.diameter));
                continue;
            }
        }
        at = out.at;
        ops.push(Op { kind, name, tool: mill.clone(), moves: out.moves });
    }
    if ops.is_empty() {
        return Err(format!("Es gibt nichts zu fräsen. {}", warnings.join("; ")));
    }
    Ok(Plan { ops, warnings })
}

/// Edges in square cells, to find those near a point.
struct Grid {
    cell: f64,
    edges: Vec<(P2, P2)>,
    cells: HashMap<(i32, i32), Vec<u32>>,
}

impl Grid {
    fn new(edges: impl Iterator<Item = (P2, P2)>, reach: f64) -> Grid {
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
    fn nearest(&self, p: P2, limit: f64) -> Option<f64> {
        let key = ((p[0] / self.cell).floor() as i32, (p[1] / self.cell).floor() as i32);
        let near = self.cells.get(&key)?.iter().map(|&i| &self.edges[i as usize]);
        let d = near.map(|e| point_seg(p, e.0, e.1)).fold(f64::MAX, f64::min);
        (d < limit).then_some(d)
    }
}

/// Follows every movement below the top of the workpiece and refuses one that would cut into a
/// part. It uses the model's cross-sections, not the contours the paths were made from.
pub fn check(model: &Model, ops: &[Op]) -> Result<(), String> {
    let mut grids: HashMap<u64, Vec<Grid>> = HashMap::new();
    for op in ops {
        let r = op.tool.diameter / 2.0;
        let grids = grids.entry(r.to_bits()).or_insert_with(|| model.slabs.iter().map(|s| Grid::new(s.edges.iter().copied(), r)).collect());
        let limit = r - 0.03 - model.tolerance;
        let test = |p: P2, z: f64, inside: bool| -> Result<(), String> {
            for (slab, grid) in model.slabs.iter().zip(grids.iter()).filter(|(s, _)| s.hi > z + 2e-3) {
                let hit = grid.nearest(p, limit).map(|d| r - d);
                if hit.is_some() || inside && slab.solid(p) {
                    return Err(format!(
                        "Kollisionsprüfung: \"{}\" würde bei X{:.2} Y{:.2} (Modellkoordinaten der Ansicht) {:.2} mm tief ins Teil schneiden. Es wurde kein G-Code erzeugt",
                        op.name, p[0], p[1], hit.unwrap_or(r)
                    ));
                }
            }
            Ok(())
        };
        let mut at: Option<[f64; 3]> = None;
        for m in &op.moves {
            let to = m.to();
            let from = at.unwrap_or([to[0], to[1], model.top + 1.0]);
            at = Some(to);
            let z = from[2].min(to[2]);
            if z >= model.top - 1e-6 {
                continue;
            }
            let seg = match m {
                Move::Arc(_, c, cw, _) => arc_seg(from, to, *c, *cw),
                _ => Seg { a: [from[0], from[1]], b: [to[0], to[1]], bulge: 0.0 },
            };
            test(seg.a, z, true)?;
            let n = (seg.len() / 0.5_f64.min(r / 4.0)).ceil() as usize;
            for k in 1..=n {
                test(seg.at(k as f64 / n as f64), z, false)?;
            }
        }
    }
    Ok(())
}
