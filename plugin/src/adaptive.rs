//! Adaptive clearing: the cutter peels the material in passes of limited width.
//!
//! The cutter's centre may be anywhere in an allowed area. From where it already is free, or from
//! a helix, the distance `u` along that area is measured (fast marching). Following the lines of
//! equal `u` from one to the next, the cutter never takes more than their spacing.

use crate::cam::{simplify, Grid, Out, CLEAR};
use crate::geom::*;
use crate::sim::Stock;
use std::collections::BinaryHeap;
use std::hash::{BuildHasherDefault, Hasher};

/// Feed for moves through cleared space, and how far the cutter lifts for them.
const BACK_FEED: f64 = 3000.0;
const LIFT: f64 = 0.2;
/// Most points of the raster.
const MAX_NODES: f64 = 1.5e6;
/// The longest path in mm. SolidCraft stops a plugin after 30 seconds, which is not much more.
const MAX_LENGTH: f64 = 900_000.0;

/// A quick hash for small numbers: the standard one took much of the time.
#[derive(Default)]
struct Quick(u64);
impl Hasher for Quick {
    fn finish(&self) -> u64 {
        self.0 ^ (self.0 >> 29)
    }
    fn write(&mut self, bytes: &[u8]) {
        bytes.iter().for_each(|b| self.write_u64(*b as u64));
    }
    fn write_u32(&mut self, v: u32) {
        self.write_u64(v as u64);
    }
    fn write_i32(&mut self, v: i32) {
        self.write_u64(v as u32 as u64);
    }
    fn write_u8(&mut self, v: u8) {
        self.write_u64(v as u64);
    }
    fn write_u64(&mut self, v: u64) {
        self.0 = (self.0.rotate_left(5) ^ v).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    }
}
type HashMap<K, V> = std::collections::HashMap<K, V, BuildHasherDefault<Quick>>;
type HashSet<K> = std::collections::HashSet<K, BuildHasherDefault<Quick>>;

struct Raster {
    origin: P2,
    h: f64,
    nx: usize,
    ny: usize,
}

impl Raster {
    fn at(&self, k: usize) -> P2 {
        [self.origin[0] + (k % self.nx) as f64 * self.h, self.origin[1] + (k / self.nx) as f64 * self.h]
    }
    /// A value between the points, and its slope.
    fn sample(&self, f: &[f32], p: P2) -> (f64, P2) {
        let (x, y) = ((p[0] - self.origin[0]) / self.h, (p[1] - self.origin[1]) / self.h);
        let (i, j) = ((x.max(0.0) as usize).min(self.nx - 2), (y.max(0.0) as usize).min(self.ny - 2));
        let (s, t) = ((x - i as f64).clamp(0.0, 1.0), (y - j as f64).clamp(0.0, 1.0));
        let v = |a: usize, b: usize| f[(j + b) * self.nx + i + a] as f64;
        let value = (v(0, 0) * (1.0 - s) + v(1, 0) * s) * (1.0 - t) + (v(0, 1) * (1.0 - s) + v(1, 1) * s) * t;
        let gx = (v(1, 0) - v(0, 0)) * (1.0 - t) + (v(1, 1) - v(0, 1)) * t;
        let gy = (v(0, 1) - v(0, 0)) * (1.0 - s) + (v(1, 1) - v(1, 0)) * s;
        (value, [gx / self.h, gy / self.h])
    }
}

/// How far each point lies inside the allowed area (negative: outside), at most `cap`.
fn inside_depth(g: &Raster, borders: &[Loop], keep: f64, cap: f64) -> Vec<f32> {
    let edges: Vec<(P2, P2)> = borders.iter().flat_map(|l| {
        let p = l.points(0.005);
        (0..p.len()).map(|i| (p[i], p[(i + 1) % p.len()])).collect::<Vec<_>>()
    }).collect();
    let mut hits: Vec<Vec<f64>> = vec![vec![]; g.ny];
    for (a, b) in &edges {
        let (lo, hi) = if a[1] < b[1] { (a, b) } else { (b, a) };
        let row = |y: f64| ((y - g.origin[1]) / g.h).ceil().max(0.0) as usize;
        for j in row(lo[1])..row(hi[1]).min(g.ny) {
            let y = g.origin[1] + j as f64 * g.h;
            hits[j].push(lo[0] + (hi[0] - lo[0]) * (y - lo[1]) / (hi[1] - lo[1]));
        }
    }
    hits.iter_mut().for_each(|r| r.sort_by(f64::total_cmp));
    let walls = Grid::new(edges.into_iter(), keep + cap);
    (0..g.nx * g.ny).map(|k| {
        let p = g.at(k);
        let inside = hits[k / g.nx].partition_point(|x| *x <= p[0]) % 2 == 1;
        let d = walls.nearest(p, keep + cap).unwrap_or(keep + cap);
        if inside { (d - keep) as f32 } else { -(d + keep) as f32 }
    }).collect()
}

/// The distance of each point to the nearest marked one (Felzenszwalb and Huttenlocher).
fn distance(g: &Raster, marked: &[bool]) -> Vec<f32> {
    const FAR: f32 = 1e12;
    let mut d: Vec<f32> = marked.iter().map(|m| if *m { 0.0 } else { FAR }).collect();
    let longest = g.nx.max(g.ny);
    let (mut line, mut v, mut z) = (vec![0f32; longest], vec![0usize; longest], vec![0f32; longest + 1]);
    let mut pass = |d: &mut [f32], start: usize, step: usize, n: usize| {
        (0..n).for_each(|i| line[i] = d[start + i * step]);
        let cross = |q: usize, p: usize, f: &[f32]| ((f[q] + (q * q) as f32) - (f[p] + (p * p) as f32)) / (2.0 * (q - p) as f32);
        let mut k = 0;
        (v[0], z[0], z[1]) = (0, f32::MIN, f32::MAX);
        for q in 1..n {
            let mut s = cross(q, v[k], &line);
            while s <= z[k] && k > 0 {
                k -= 1;
                s = cross(q, v[k], &line);
            }
            if s > z[k] {
                k += 1;
            }
            (v[k], z[k + 1]) = (q, f32::MAX);
            z[k] = if k == 0 { f32::MIN } else { s };
        }
        k = 0;
        for q in 0..n {
            while z[k + 1] < q as f32 {
                k += 1;
            }
            let e = q.abs_diff(v[k]) as f32;
            d[start + q * step] = e * e + line[v[k]];
        }
    };
    (0..g.nx).for_each(|i| pass(&mut d, i, g.nx, g.ny));
    (0..g.ny).for_each(|j| pass(&mut d, j * g.nx, 1, g.nx));
    d.iter().map(|d| if *d >= FAR / 2.0 { 1e6 } else { d.sqrt() * g.h as f32 }).collect()
}

#[derive(PartialEq)]
struct Next(f32, u32);
impl Eq for Next {}
impl PartialOrd for Next {
    fn partial_cmp(&self, o: &Next) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Next {
    fn cmp(&self, o: &Next) -> std::cmp::Ordering {
        o.0.total_cmp(&self.0).then(o.1.cmp(&self.1))
    }
}

/// Fast marching from the points that `u` already has, through those `open`.
fn march(g: &Raster, open: &dyn Fn(usize) -> bool, u: &mut [f32], seeds: &[u32]) {
    let mut heap: BinaryHeap<Next> = seeds.iter().map(|k| Next(u[*k as usize], *k)).collect();
    let (nx, h) = (g.nx, g.h as f32);
    while let Some(Next(v, k)) = heap.pop() {
        let k = k as usize;
        if v > u[k] {
            continue;
        }
        let (i, j) = (k % nx, k / nx);
        for n in [(i > 0).then(|| k - 1), (i + 1 < nx).then(|| k + 1), (j > 0).then(|| k - nx), (j + 1 < g.ny).then(|| k + nx)].into_iter().flatten() {
            if !open(n) || u[n] <= v {
                continue;
            }
            let (i, j) = (n % nx, n / nx);
            let least = |a: Option<usize>, b: Option<usize>| a.map_or(f32::MAX, |a| u[a]).min(b.map_or(f32::MAX, |b| u[b]));
            let a = least((i > 0).then(|| n - 1), (i + 1 < nx).then(|| n + 1));
            let b = least((j > 0).then(|| n - nx), (j + 1 < g.ny).then(|| n + nx));
            let new = if (a - b).abs() >= h { a.min(b) + h } else { (a + b + (2.0 * h * h - (a - b) * (a - b)).sqrt()) / 2.0 };
            if new < u[n] - 1e-6 {
                u[n] = new;
                heap.push(Next(new, n as u32));
            }
        }
    }
}

/// The outlines of where `gate` is below `to`, with that side on their left, through `squares`
/// (named by their lowest corner). `value` tells how far a point is from the line. A line that
/// closes is marked so.
fn contours(g: &Raster, squares: &[u32], gate: &[f32], to: f32, value: &dyn Fn(usize) -> f64) -> Vec<(Vec<P2>, bool)> {
    let nx = g.nx;
    // Each side of a square is known by its lower point and direction.
    let mut next: HashMap<(u32, bool), (u32, bool)> = HashMap::default();
    for k in squares.iter().map(|k| *k as usize) {
        let neg = [gate[k] < to, gate[k + 1] < to, gate[k + nx + 1] < to, gate[k + nx] < to];
        if neg == [true; 4] || neg == [false; 4] {
            continue;
        }
        let side = |s: usize| match s {
            0 => (k as u32, false),
            1 => ((k + 1) as u32, true),
            2 => ((k + nx) as u32, false),
            _ => (k as u32, true),
        };
        // Around the square, out of the area at one side and in again at another.
        let leave: Vec<usize> = (0..4).filter(|s| neg[*s] && !neg[(s + 1) % 4]).collect();
        let enter: Vec<usize> = (0..4).filter(|s| !neg[*s] && neg[(s + 1) % 4]).collect();
        for l in &leave {
            // Two corners across: keep them apart.
            let back = (0..4).map(|d| (l + 4 - d) % 4).find(|s| enter.contains(s));
            if let Some(e) = back {
                next.insert(side(*l), side(e));
            }
        }
    }
    let point = |s: (u32, bool)| {
        let a = s.0 as usize;
        let b = if s.1 { a + nx } else { a + 1 };
        let (va, vb) = (value(a), value(b));
        let t = if va == vb { 0.5 } else { (va / (va - vb)).clamp(0.0, 1.0) };
        add(g.at(a), sub(g.at(b), g.at(a)), t)
    };
    // Open lines from their beginnings, then what is left are closed ones.
    let ends: HashSet<(u32, bool)> = next.values().copied().collect();
    let mut keys: Vec<(u32, bool)> = next.keys().copied().collect();
    keys.sort_unstable_by_key(|k| (ends.contains(k), *k));
    let mut out = Vec::new();
    for start in keys {
        let (mut at, mut line) = (start, Vec::new());
        while let Some(n) = next.remove(&at) {
            line.push(point(at));
            at = n;
        }
        let closed = at == start;
        if !closed && !line.is_empty() {
            line.push(point(at));
        }
        if line.len() > 2 {
            out.push((line, closed));
        }
    }
    out
}

/// The engaged angle at a straight wall with passes of width `ae`.
pub fn straight_angle(ae: f64, r: f64) -> f64 {
    (1.0 - ae / r).clamp(-1.0, 1.0).acos()
}

/// How far the centre may go out from a cleared circle, of which it can reach `rho`.
fn stride(rho: f64, ae: f64, r: f64) -> f64 {
    let c = straight_angle(ae, r).cos();
    // The cleared circle's edge meets the cutter's at the allowed angle.
    let rr = rho + r;
    let out = -c * r + (c * c * r * r + rr * rr - r * r).max(0.0).sqrt();
    (out - rho).clamp(0.15 * ae, ae)
}

struct Pass {
    points: Vec<P2>,
    closed: bool,
    level: usize,
    /// The distance it clears up to.
    to: f64,
    waits: Vec<usize>,
}

/// What came of clearing: passes that needed the safe height, and spots too tight to enter.
#[derive(Default, Debug)]
pub struct Report {
    pub lifts: usize,
    pub tight: usize,
}

/// Clears `borders` (outer ones counter-clockwise, islands clockwise) at `z`, `keep` away from
/// the walls. `stock` is what stands there, and is cut along.
pub fn clear(out: &mut Out, stock: &mut Stock, borders: &[Loop], keep: f64, from: f64, z: f64, load: f64) -> Result<Report, String> {
    let r = out.c.tool.diameter / 2.0;
    let mut report = Report::default();
    let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    for l in borders {
        let c = l.bbox();
        b = [b[0].min(c[0]), b[1].min(c[1]), b[2].max(c[2]), b[3].max(c[3])];
    }
    let (w, d) = (b[2] - b[0], b[3] - b[1]);
    if w < 2.0 * (r + keep) || d < 2.0 * (r + keep) {
        report.tight += 1;
        return Ok(report);
    }
    let h = (load / 3.0).clamp(0.05, 0.4).max((w * d / MAX_NODES).sqrt());
    if h > 0.7 * load {
        return Err("die Fläche ist zu groß für diese Schnittbreite, bitte einen größeren Fräser oder eine größere Schnittbreite wählen".into());
    }
    let g = Raster { origin: [b[0] - h, b[1] - h], h, nx: (w / h).ceil() as usize + 3, ny: (d / h).ceil() as usize + 3 };
    let depth = inside_depth(&g, borders, r + keep, 2.0 * h);
    let material: Vec<bool> = (0..depth.len()).map(|k| stock.stands(g.at(k), z)).collect();
    let free: Vec<f32> = distance(&g, &material).iter().map(|d| d - r as f32).collect();
    // Say so at once when it would take too long.
    let left = (0..depth.len()).filter(|k| depth[*k] >= 0.0 && free[*k] < 0.0).count() as f64 * h * h / load;
    let so_far: f64 = out.moves.windows(2).map(|w| (w[0].to(), w[1].to())).map(|(a, b)| dist([a[0], a[1]], [b[0], b[1]])).sum();
    if so_far + left > MAX_LENGTH {
        return Err(format!("der Fräsweg wäre länger als {:.0} m und lässt sich nicht berechnen. Bitte einen größeren Fräser, eine größere Schnittbreite oder eine größere Zustellung wählen, oder den Bereich verkleinern", MAX_LENGTH / 1000.0));
    }
    // How much room there is around each allowed point, for a helix.
    let walls: Vec<bool> = depth.iter().map(|d| *d < 0.0).collect();
    let room = distance(&g, &walls);
    drop((material, walls));

    let mut group = vec![0u32; depth.len()];
    let mut count = 0;
    for start in 0..depth.len() {
        if depth[start] < 0.0 || group[start] > 0 {
            continue;
        }
        count += 1;
        let (mut list, mut done) = (vec![start as u32], 0);
        group[start] = count;
        while done < list.len() {
            let k = list[done] as usize;
            done += 1;
            // The raster has a margin of points outside, so there always are neighbours.
            for n in [k - 1, k + 1, k - g.nx, k + g.nx] {
                if depth[n] >= 0.0 && group[n] == 0 {
                    group[n] = count;
                    list.push(n as u32);
                }
            }
        }
        if list.iter().all(|k| free[*k as usize] >= 0.0) {
            continue;
        }
        area(out, stock, &g, &Area { depth: &depth, free: &free, room: &room, group: &group, id: count, list: &list }, from, z, load, &mut report);
    }
    out.retract();
    Ok(report)
}

struct Area<'a> {
    depth: &'a [f32],
    free: &'a [f32],
    room: &'a [f32],
    group: &'a [u32],
    id: u32,
    list: &'a [u32],
}

/// Clears one connected area.
#[allow(clippy::too_many_arguments)]
fn area(out: &mut Out, stock: &mut Stock, g: &Raster, a: &Area, from: f64, z: f64, load: f64, report: &mut Report) {
    let (r, h) = (out.c.tool.diameter / 2.0, g.h);
    let mut u = vec![f32::MAX; a.depth.len()];
    let mut seeds: Vec<u32> = Vec::new();
    let widest = a.list.iter().map(|k| a.free[*k as usize]).fold(f32::MIN, f32::max) as f64;
    let mut rho;
    if widest > 0.05 * r {
        // The cutter already has a free place.
        rho = widest;
        for k in a.list {
            let free = a.free[*k as usize];
            if free > -1.5 * h as f32 {
                u[*k as usize] = (-free).max(0.0);
                seeds.push(*k);
            }
        }
    } else {
        let best = a.list.iter().copied().max_by(|p, q| a.room[*p as usize].total_cmp(&a.room[*q as usize])).unwrap_or(0) as usize;
        rho = (a.room[best] as f64 - h).min(0.9 * r);
        if rho < 0.15 {
            report.tight += 1;
            return;
        }
        let c = g.at(best);
        helix(out, c, rho, from, z);
        stock.disc(c, rho + r, z);
        for k in a.list {
            let away = dist(g.at(*k as usize), c) - rho;
            if away < 1.5 * h {
                u[*k as usize] = away.max(0.0) as f32;
                seeds.push(*k);
            }
        }
    }
    march(g, &|k| a.group[k] == a.id, &mut u, &seeds);
    let last = a.list.iter().map(|k| u[*k as usize]).filter(|u| *u < f32::MAX).fold(0.0, f32::max) as f64;
    // Just outside the area the distance goes on, so lines run up to the walls.
    for _ in 0..2 {
        let old = u.clone();
        for k in g.nx + 1..u.len() - g.nx - 1 {
            if old[k] == f32::MAX {
                let near = [k - 1, k + 1, k - g.nx, k + g.nx, k - g.nx - 1, k - g.nx + 1, k + g.nx - 1, k + g.nx + 1].map(|n| old[n]);
                let (n, sum) = near.iter().filter(|v| **v < f32::MAX).fold((0, 0.0), |s, v| (s.0 + 1, s.1 + v));
                if n > 0 {
                    u[k] = sum / n as f32;
                }
            }
        }
    }

    let gate: Vec<f32> = (0..u.len()).map(|k| if a.group[k] == a.id && a.depth[k] > 0.0 { u[k] } else { f32::MAX }).collect();
    // The squares each level's line may cross, by when the first of their corners is reached.
    let corners = |k: usize| [gate[k], gate[k + 1], gate[k + g.nx], gate[k + g.nx + 1]];
    let least = |k: usize| corners(k).into_iter().fold(f32::MAX, f32::min);
    let mut squares: Vec<(f32, u32)> = (0..gate.len() - g.nx - 1).filter(|k| k % g.nx + 1 < g.nx).map(|k| (least(k), k as u32)).filter(|s| s.0 < f32::MAX).collect();
    squares.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let mut coming = squares.into_iter().map(|s| s.1).peekable();
    let mut active: Vec<u32> = Vec::new();
    let mut passes: Vec<Pass> = Vec::new();
    let mut near: HashMap<(i32, i32), Vec<usize>> = HashMap::default();
    let cell = |p: P2| ((p[0] / load).floor() as i32, (p[1] / load).floor() as i32);
    let (mut done, mut level) = (0.0, 0);
    while done < last {
        let step = stride(rho, load, r);
        let to = done + step;
        rho += step;
        level += 1;
        let f = |k: usize| {
            if a.group[k] != a.id && a.depth[k] >= 0.0 {
                return h;
            }
            (if u[k] == f32::MAX { h } else { u[k] as f64 - to }).max(-a.depth[k] as f64).clamp(-2.0 * h, 2.0 * h)
        };
        let first = passes.len();
        while let Some(k) = coming.next_if(|k| least(*k as usize) < to as f32) {
            active.push(k);
        }
        // Along walls a square stays until the level is well past it.
        let past = (done - 2.0 * h) as f32;
        active.retain(|k| {
            let c = corners(*k as usize);
            c.iter().any(|v| *v >= to as f32) && c.iter().any(|v| *v >= past && *v < f32::MAX)
        });
        for (mut line, closed) in contours(g, &active, &gate, to as f32, &f) {
            // Between the points of the raster the line may cut a corner of the wall.
            for p in &mut line {
                for _ in 0..3 {
                    let (inside, slope) = g.sample(a.depth, *p);
                    let l = dist(slope, [0.0, 0.0]);
                    if inside >= 0.0 || l < 0.2 {
                        break;
                    }
                    *p = add(*p, slope, -inside / (l * l));
                }
            }
            let n = line.len();
            let fresh: Vec<bool> = line.iter().map(|p| g.sample(&u, *p).0 > done + 0.1 * step).collect();
            if closed && fresh.iter().all(|f| *f) {
                passes.push(Pass { points: line, closed: true, level, to, waits: vec![] });
                continue;
            }
            let start = if closed { (0..n).find(|i| !fresh[*i]).unwrap_or(0) } else { 0 };
            let mut run: Vec<P2> = Vec::new();
            for k in 0..=n {
                let i = (start + k) % n;
                if !closed && k == n {
                    if !run.is_empty() {
                        passes.push(Pass { points: std::mem::take(&mut run), closed: false, level, to, waits: vec![] });
                    }
                } else if fresh[i] {
                    if run.is_empty() && (closed || i > 0) {
                        run.push(line[(i + n - 1) % n]);
                    }
                    run.push(line[i]);
                } else if !run.is_empty() {
                    run.push(line[i]);
                    passes.push(Pass { points: std::mem::take(&mut run), closed: false, level, to, waits: vec![] });
                }
            }
        }
        for i in first..passes.len() {
            let mut waits: Vec<usize> = Vec::new();
            // The points lie closer than the cells are wide.
            for p in passes[i].points.iter().step_by(3) {
                let c = cell(*p);
                for x in c.0 - 2..=c.0 + 2 {
                    for y in c.1 - 2..=c.1 + 2 {
                        waits.extend(near.get(&(x, y)).into_iter().flatten().filter(|j| passes[**j].level + 1 == level));
                    }
                }
                if waits.len() > 64 {
                    waits.sort_unstable();
                    waits.dedup();
                }
            }
            waits.sort_unstable();
            waits.dedup();
            passes[i].waits = waits;
        }
        for (i, p) in passes.iter().enumerate().skip(first) {
            for q in p.points.iter().step_by(2) {
                let list = near.entry(cell(*q)).or_default();
                if list.last() != Some(&i) {
                    list.push(i);
                }
            }
        }
        done = to;
    }

    let mut ground = Ground { g, depth: a.depth, u: &u, open: u.iter().zip(a.depth).map(|(u, d)| *u <= 0.0 && *d >= 0.0).collect() };
    // Always the nearest pass whose material lies open.
    let mut cut = vec![false; passes.len()];
    let mut opens: Vec<Vec<usize>> = vec![vec![]; passes.len()];
    let mut left: Vec<usize> = passes.iter().map(|p| p.waits.len()).collect();
    passes.iter().enumerate().for_each(|(i, p)| p.waits.iter().for_each(|w| opens[*w].push(i)));
    let mut ready: Vec<usize> = (0..passes.len()).filter(|i| left[*i] == 0).collect();
    while !ready.is_empty() {
        let here = [out.at[0], out.at[1]];
        let gap = |i: usize| {
            let p = &passes[i];
            if p.closed { p.points.iter().map(|q| dist(*q, here)).fold(f64::MAX, f64::min) } else { dist(if out.c.climb { p.points[0] } else { p.points[p.points.len() - 1] }, here) }
        };
        let k = (0..ready.len()).min_by(|a, b| gap(ready[*a]).total_cmp(&gap(ready[*b]))).unwrap_or(0);
        let i = ready.swap_remove(k);
        cut[i] = true;
        for n in std::mem::take(&mut opens[i]) {
            left[n] -= 1;
            if left[n] == 0 && !cut[n] {
                ready.push(n);
            }
        }
        follow(out, stock, &mut ground, &passes[i], from, z, load, report);
    }
}

/// Down along a helix onto a circle of radius `rho`.
pub fn helix(out: &mut Out, c: P2, rho: f64, from: f64, z: f64) {
    let turn = if out.c.climb { 1.0 } else { -1.0 };
    let at = |angle: f64| {
        let (s, k) = (angle * turn).sin_cos();
        [c[0] + rho * k, c[1] + rho * s]
    };
    out.enter(at(0.0), from, from);
    let down = (from - z) / (rho * out.c.ramp);
    let feed = out.c.feed.min(out.c.plunge * (1.0 + 1.0 / (out.c.ramp * out.c.ramp)).sqrt());
    // In thirds of a turn, down and then once around level.
    const THIRD: f64 = std::f64::consts::TAU / 3.0;
    let steps = (down / THIRD).ceil().max(1.0) as usize;
    let arc = |a: f64, by: f64| Seg { a: at(a), b: at(a + by), bulge: (by / 4.0).tan() * turn };
    for k in 0..steps {
        let by = down / steps as f64;
        out.seg(&arc(by * k as f64, by), from + (z - from) * (k + 1) as f64 / steps as f64, feed);
    }
    (0..3).for_each(|k| out.seg(&arc(down + THIRD * k as f64, THIRD), z, feed));
}

/// Cuts one pass: gets there through cleared space, and slows down where more than the allowed
/// width is engaged.
#[allow(clippy::too_many_arguments)]
fn follow(out: &mut Out, stock: &mut Stock, ground: &mut Ground, pass: &Pass, from: f64, z: f64, load: f64, report: &mut Report) {
    let r = out.c.tool.diameter / 2.0;
    let flat = |p: &[P2], tol: f64| {
        let line: Vec<[f64; 3]> = p.iter().map(|q| [q[0], q[1], z]).collect();
        simplify(&line, tol).iter().map(|q| [q[0], q[1]]).collect::<Vec<P2>>()
    };
    let mut p = pass.points.clone();
    if pass.closed {
        p = flat(&p, 0.02);
        if !out.c.climb {
            p.reverse();
        }
        let here = [out.at[0], out.at[1]];
        let near = (0..p.len()).min_by(|a, b| dist(p[*a], here).total_cmp(&dist(p[*b], here))).unwrap_or(0);
        p.rotate_left(near);
        // Back from the line into cleared space, then onto it a little further along.
        let mut start = p[0];
        for _ in 0..200 {
            let (_, slope) = ground.g.sample(ground.u, start);
            let l = dist(slope, [0.0, 0.0]);
            if l < 0.2 || !stock.touches(start, start, r - 0.1, z) {
                break;
            }
            let back = add(start, slope, -0.5 * ground.g.h / l);
            // Right at a wall the field may lead out of the area.
            if ground.g.sample(ground.depth, back).0 < ground.g.sample(ground.depth, start).0.min(0.0) - 1e-6 {
                break;
            }
            start = back;
        }
        let mut length = 0.0;
        let mut on = 0;
        while on + 1 < p.len() && length < 0.7 * r {
            length += dist(p[on], p[on + 1]);
            on += 1;
        }
        // Not across a corner of the part.
        while on > 0 && !ground.inside(start, p[on]) {
            on -= 1;
        }
        let mut path = vec![start];
        path.extend(&p[on..]);
        path.extend(&p[..=on]);
        p = path;
    } else {
        if !out.c.climb {
            p.reverse();
        }
        p = flat(&p, 0.02);
    }
    if !p.windows(2).any(|w| stock.touches(w[0], w[1], r - 0.05, z)) {
        return;
    }
    // Begin beside the material, not in it.
    if stock.touches(p[0], p[0], r - 0.1, z) {
        let g = ground.g;
        let free = ground.around(p[0]).into_iter().take(40).find(|n| {
            let q = g.at(*n);
            !stock.touches(q, q, r - 0.1, z) && ground.inside(q, p[0])
        });
        if let Some(n) = free {
            p.insert(0, g.at(n));
        }
    }
    let here = [out.at[0], out.at[1]];
    let gap = dist(here, p[0]);
    if gap > 1e-6 || out.at[2] > z + 1e-6 {
        // Lifting out costs the way up and down, and the last millimetre at the plunge feed.
        let worth = 2.0 * (out.c.safe - z) + gap + 20.0;
        let way = if (out.at[2] - z).abs() < 1e-6 { ground.way(stock, here, p[0], r, z, worth) } else { None };
        match way {
            Some(way) if gap > 2.0 => {
                out.line(here, z + LIFT, BACK_FEED);
                way.iter().for_each(|q| out.line(*q, z + LIFT, BACK_FEED));
                out.line(p[0], z, out.c.plunge);
            }
            Some(way) => way.iter().for_each(|q| out.line(*q, z, out.c.feed)),
            None => {
                report.lifts += 1;
                let open = !stock.touches(p[0], p[0], r - 0.1, z);
                out.enter(p[0], if open { z } else { from }, z);
            }
        }
    }
    ground.reached(&p, load, pass.to);
    let most = straight_angle(load, r);
    for w in p.windows(2) {
        let n = (dist(w[0], w[1]) / (0.5 * r).min(2.0)).ceil().max(1.0) as usize;
        let mut last = 0.0;
        for k in 0..n {
            let (a, b) = (add(w[0], sub(w[1], w[0]), k as f64 / n as f64), add(w[0], sub(w[1], w[0]), (k + 1) as f64 / n as f64));
            let angle = stock.engaged(b, r, z);
            let feed = out.c.feed * if angle <= 1.35 * most { 1.0 } else if angle <= 1.9 * most { 0.7 } else { 0.45 };
            if k > 0 && feed != last {
                out.line(a, z, last);
            }
            last = feed;
            stock.slot(a, b, r, z);
        }
        out.line(w[1], z, last);
    }
}

/// Where the cutter's centre has already been able to go.
struct Ground<'a> {
    g: &'a Raster,
    depth: &'a [f32],
    u: &'a [f32],
    open: Vec<bool>,
}

impl Ground<'_> {
    fn node(&self, p: P2) -> usize {
        let i = ((p[0] - self.g.origin[0]) / self.g.h).round().clamp(1.0, self.g.nx as f64 - 2.0) as usize;
        let j = ((p[1] - self.g.origin[1]) / self.g.h).round().clamp(1.0, self.g.ny as f64 - 2.0) as usize;
        j * self.g.nx + i
    }

    /// A pass along `p` has cleared everything beside it up to the distance `to`.
    fn reached(&mut self, p: &[P2], load: f64, to: f64) {
        let n = (1.5 * load / self.g.h).ceil() as isize;
        for w in p.windows(2) {
            let steps = (dist(w[0], w[1]) / (0.7 * load)).ceil().max(1.0) as usize;
            for k in 0..=steps {
                let c = self.node(add(w[0], sub(w[1], w[0]), k as f64 / steps as f64));
                let (i, j) = ((c % self.g.nx) as isize, (c / self.g.nx) as isize);
                for y in (j - n).max(0)..=(j + n).min(self.g.ny as isize - 1) {
                    for x in (i - n).max(0)..=(i + n).min(self.g.nx as isize - 1) {
                        let k = y as usize * self.g.nx + x as usize;
                        self.open[k] |= self.depth[k] >= 0.0 && self.u[k] as f64 <= to;
                    }
                }
            }
        }
    }

    fn inside(&self, a: P2, b: P2) -> bool {
        let n = (dist(a, b) / self.g.h).ceil().max(1.0) as usize;
        // Both ends are on paths, which may run right along a wall.
        (1..n).all(|k| self.g.sample(self.depth, add(a, sub(b, a), k as f64 / n as f64)).0 > -0.02)
    }

    fn straight(&self, stock: &Stock, a: P2, b: P2, r: f64, z: f64) -> bool {
        self.inside(a, b) && !stock.touches(a, b, r - 0.1, z)
    }

    /// The open points of the raster next to `p`, nearest first.
    fn around(&self, p: P2) -> Vec<usize> {
        const N: usize = 5;
        let k = self.node(p);
        let (i, j) = (k % self.g.nx, k / self.g.nx);
        let mut near: Vec<usize> = Vec::new();
        for y in j.saturating_sub(N).max(1)..=(j + N).min(self.g.ny - 2) {
            near.extend((i.saturating_sub(N).max(1)..=(i + N).min(self.g.nx - 2)).map(|x| y * self.g.nx + x).filter(|n| self.open[*n]));
        }
        near.sort_by(|a, b| dist(self.g.at(*a), p).total_cmp(&dist(self.g.at(*b), p)));
        near
    }

    /// The nearest open point that can be reached straight from `p`, which may lie right along a
    /// wall.
    fn door(&self, stock: &Stock, p: P2, r: f64, z: f64) -> Option<usize> {
        self.around(p).into_iter().take(12).find(|n| self.straight(stock, p, self.g.at(*n), r, z))
    }

    /// The points of a way from `a` to `b` through cleared space, no longer than `most`.
    fn way(&self, stock: &Stock, a: P2, b: P2, r: f64, z: f64, most: f64) -> Option<Vec<P2>> {
        if dist(a, b) <= most && self.straight(stock, a, b, r, z) {
            return Some(vec![b]);
        }
        let (from, to) = (self.door(stock, a, r, z)?, self.door(stock, b, r, z)?);
        let nx = self.g.nx;
        let mut best: HashMap<u32, (f32, u32)> = [(from as u32, (0.0, from as u32))].into_iter().collect();
        let guess = |k: usize| (dist(self.g.at(k), b) / self.g.h) as f32;
        let mut heap = BinaryHeap::from([Next(guess(from), from as u32)]);
        while let Some(Next(total, k)) = heap.pop() {
            let k = k as usize;
            if k == to || total as f64 * self.g.h > most {
                break;
            }
            let so_far = best[&(k as u32)].0;
            for (n, cost) in [(k - 1, 1.0), (k + 1, 1.0), (k - nx, 1.0), (k + nx, 1.0), (k - nx - 1, 1.4143), (k - nx + 1, 1.4143), (k + nx - 1, 1.4143), (k + nx + 1, 1.4143)] {
                let border = n % nx == 0 || n % nx == nx - 1 || n < nx || n >= nx * (self.g.ny - 1);
                if border || !self.open[n] {
                    continue;
                }
                let sum = so_far + cost;
                if best.get(&(n as u32)).is_none_or(|b| sum < b.0 - 1e-4) {
                    best.insert(n as u32, (sum, k as u32));
                    heap.push(Next(sum + guess(n), n as u32));
                }
            }
        }
        best.get(&(to as u32))?;
        let mut nodes = vec![b, self.g.at(to)];
        let mut k = to as u32;
        while k as usize != from {
            k = best[&k].1;
            nodes.push(self.g.at(k as usize));
        }
        nodes.push(a);
        nodes.reverse();
        // Straight on as far as possible.
        let (mut way, mut i) = (Vec::new(), 0);
        while i + 1 < nodes.len() {
            let mut step = nodes.len() - 1 - i;
            while step > 1 && !self.straight(stock, nodes[i], nodes[i + step], r, z) {
                step /= 2;
            }
            if step == 1 && stock.touches(nodes[i], nodes[i + 1], r - 0.15, z) {
                return None;
            }
            i += step;
            way.push(nodes[i]);
        }
        Some(way)
    }
}

/// Leaves out of `moves` what cuts nothing any more, and cuts the rest from `stock`. Ways into
/// `freed` corners that are too short for the raster stay.
pub fn rest(moves: &[crate::cam::Move], freed: &[crate::cam::Corner], stock: &mut Stock, tool: &crate::cam::Tool, safe: f64, plunge: f64) -> Vec<crate::cam::Move> {
    use crate::cam::{arc_seg, Move};
    /// Kept before and after material, and the longest way through air between two cuts.
    const MARGIN: f64 = 1.5;
    let r = tool.diameter / 2.0;
    struct Piece {
        a: [f64; 3],
        b: [f64; 3],
        of: usize,
        length: f64,
        cuts: bool,
        /// What stands under the cutter at `a`.
        above: f64,
    }
    let mut out: Vec<Move> = Vec::new();
    let mut run: Vec<Piece> = Vec::new();
    // Cutting through goes on below the sheet, also where a step ends just at its lower side.
    let under = stock.bottom;
    stock.bottom = moves.iter().map(|m| m.to()[2]).fold(under, f64::min);
    let mut at = moves.first().map(Move::to).unwrap_or_default();
    let flush = |run: &mut Vec<Piece>, out: &mut Vec<Move>| {
        let mut keep = vec![false; run.len()];
        for ahead in [true, false] {
            let mut left = 0.0;
            for k in 0..run.len() {
                let i = if ahead { k } else { run.len() - 1 - k };
                if run[i].cuts {
                    left = MARGIN + tool.diameter;
                }
                keep[i] |= run[i].cuts || left > if ahead { tool.diameter } else { 0.0 };
                left -= run[i].length;
            }
        }
        let mut open = false;
        for (i, p) in run.iter().enumerate() {
            if !keep[i] {
                open = false;
                continue;
            }
            if !open {
                out.push(Move::Rapid([p.a[0], p.a[1], safe]));
                let near = (p.above.max(p.a[2]) + CLEAR).min(safe);
                out.push(Move::Rapid([p.a[0], p.a[1], near]));
                if near > p.a[2] {
                    out.push(Move::Line(p.a, plunge));
                }
            } else if run[i - 1].of == p.of {
                out.pop();
            }
            out.push(match moves[p.of] {
                Move::Arc(_, c, cw, f) => Move::Arc(p.b, c, cw, f),
                Move::Line(_, f) => Move::Line(p.b, f),
                Move::Rapid(_) => Move::Line(p.b, plunge),
            });
            open = true;
            if i + 1 == run.len() || !keep[i + 1] {
                out.push(Move::Rapid([p.b[0], p.b[1], safe]));
            }
        }
        run.clear();
    };
    for (of, m) in moves.iter().enumerate() {
        let to = m.to();
        if let Move::Rapid(_) = m {
            flush(&mut run, &mut out);
            at = to;
            continue;
        }
        let seg = match m {
            Move::Arc(_, c, cw, _) => arc_seg(at, to, *c, *cw),
            _ => Seg { a: [at[0], at[1]], b: [to[0], to[1]], bulge: 0.0 },
        };
        let unseen = freed.iter().any(|k| dist(k.at, k.end) < 1.5 * stock.cell && k.holds(&seg));
        let n = (seg.len() / 1.0_f64.min(r)).ceil().max(1.0) as usize;
        let p = |k: usize| {
            let t = k as f64 / n as f64;
            let q = if k == n { [to[0], to[1]] } else if seg.len() < 1e-9 { seg.a } else { seg.at(t) };
            [q[0], q[1], at[2] + (to[2] - at[2]) * t]
        };
        for k in 0..n {
            let (a, b) = (p(k), p(k + 1));
            // Under the part there is nothing to know of, so no rapid move goes there.
            let above = stock.highest([a[0], a[1]], r).max(under);
            let cuts = unseen || stock.takes(a, b, r - 0.05, tool.form);
            stock.sweep(a, b, r, tool.form);
            let length = dist([a[0], a[1]], [b[0], b[1]]).max((a[2] - b[2]).abs());
            run.push(Piece { a, b, of, length, cuts, above });
        }
        at = to;
    }
    flush(&mut run, &mut out);
    stock.bottom = under;
    out
}
