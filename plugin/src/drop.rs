//! Drop-cutter: how deep a tool may stand at a point before it touches the part. Works on the
//! part's triangles, so it holds for slopes and curved faces as well as for flat floors.

use crate::geom::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    Flat,
    Ball,
    /// Flat with rounded corners of this radius.
    Bull(f64),
    /// The full angle in degrees, and the radius of the flat tip.
    Cone { angle: f64, tip: f64 },
    /// Widest at its flat end: the part's wall hangs over it. How much its radius shrinks for each mm
    /// up, how high it cuts, and the neck's radius above that.
    Under { slope: f64, height: f64, neck: f64 },
}

impl Shape {
    /// How far the cutter's surface lies above its tip, `d` away from the axis.
    #[inline]
    pub fn rise(&self, r: f64, d: f64) -> f64 {
        match self {
            Shape::Flat | Shape::Under { .. } => 0.0,
            Shape::Ball => r - (r * r - d * d).max(0.0).sqrt(),
            Shape::Bull(c) => {
                let e = (d - (r - c)).max(0.0);
                c - (c * c - e * e).max(0.0).sqrt()
            }
            Shape::Cone { angle, tip } => (d - tip).max(0.0) / (angle.to_radians() / 2.0).tan(),
        }
    }

    /// How high over its tip the cutter takes material `d` away from its axis.
    pub fn cuts(&self, r: f64, d: f64) -> f64 {
        match self {
            Shape::Under { neck, .. } if d <= *neck => f64::INFINITY,
            Shape::Under { slope, height, .. } => if *slope > 1e-9 { ((r - d) / slope).min(*height) } else { *height },
            _ => f64::INFINITY,
        }
    }

    /// How high material may still stand at `p` after the tip went straight from `a` to `b`;
    /// `None` where the cutter does not come. On a slope it is not the nearest place that cuts
    /// deepest, but one further down.
    pub fn left(&self, r: f64, a: [f64; 3], b: [f64; 3], p: P2) -> Option<f64> {
        if let Shape::Under { slope, height, neck } = self {
            // Further out it is under something.
            let away = point_seg(p, [a[0], a[1]], [b[0], b[1]]);
            let open = if *slope > 1e-9 { r - slope * height } else { *neck };
            return (away <= open).then(|| a[2].max(b[2]));
        }
        let d = [b[0] - a[0], b[1] - a[1]];
        let len = d[0].hypot(d[1]);
        if len < 1e-6 {
            let away = dist(p, [b[0], b[1]]);
            return (away <= r).then(|| a[2].min(b[2]) + self.rise(r, away));
        }
        let to = [p[0] - a[0], p[1] - a[1]];
        let along = (to[0] * d[0] + to[1] * d[1]) / len;
        let slope = (b[2] - a[2]) / len;
        if slope.abs() < 1e-9 {
            let s = along.clamp(0.0, len);
            let away = dist(p, [a[0] + d[0] * s / len, a[1] + d[1] * s / len]);
            return (away <= r).then(|| a[2] + self.rise(r, away));
        }
        let beside = (to[0] * d[1] - to[1] * d[0]).abs() / len;
        let reach = (r * r - beside * beside).max(0.0).sqrt();
        let (lo, hi) = ((along - reach).max(0.0), (along + reach).min(len));
        if beside > r || lo > hi {
            return None;
        }
        let height = |s: f64| a[2] + slope * s + self.rise(r, beside.hypot(s - along).min(r));
        let lowest = match self {
            Shape::Flat => if slope > 0.0 { lo } else { hi },
            Shape::Ball => (along - reach * slope / slope.hypot(1.0)).clamp(lo, hi),
            // The height is convex along the way.
            _ => {
                let (mut lo, mut hi) = (lo, hi);
                for _ in 0..24 {
                    let third = (hi - lo) / 3.0;
                    if height(lo + third) < height(hi - third) { hi -= third } else { lo += third }
                }
                (lo + hi) / 2.0
            }
        };
        Some(height(lowest))
    }
}

struct Tri {
    p: [[f64; 3]; 3],
    /// The upward unit normal; `None` for an upright triangle.
    n: Option<[f64; 3]>,
    top: f64,
    /// From where to where it reaches.
    x: (f64, f64),
    y: (f64, f64),
}

/// The part's triangles in square cells.
pub struct Part {
    tris: Vec<Tri>,
    cell: f64,
    origin: P2,
    nx: usize,
    ny: usize,
    cells: Vec<Vec<u32>>,
}

impl Part {
    pub fn new(triangles: impl Iterator<Item = [[f64; 3]; 3]>) -> Part {
        let mut tris = Vec::new();
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for p in triangles {
            let u = [p[1][0] - p[0][0], p[1][1] - p[0][1], p[1][2] - p[0][2]];
            let v = [p[2][0] - p[0][0], p[2][1] - p[0][1], p[2][2] - p[0][2]];
            let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
            let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            if l < 1e-12 {
                continue;
            }
            let n = (n[2].abs() / l > 1e-6).then(|| n.map(|c| c / l * n[2].signum()));
            for q in &p {
                for k in 0..2 {
                    lo[k] = lo[k].min(q[k]);
                    hi[k] = hi[k].max(q[k]);
                }
            }
            let span = |k: usize| (p[0][k].min(p[1][k]).min(p[2][k]), p[0][k].max(p[1][k]).max(p[2][k]));
            tris.push(Tri { p, n, top: span(2).1, x: span(0), y: span(1) });
        }
        let cell = ((hi[0] - lo[0]).max(hi[1] - lo[1]) / 128.0).max(0.5);
        let (nx, ny) = (((hi[0] - lo[0]) / cell) as usize + 1, ((hi[1] - lo[1]) / cell) as usize + 1);
        let mut part = Part { tris, cell, origin: lo, nx, ny, cells: vec![Vec::new(); nx * ny] };
        for (i, t) in part.tris.iter().enumerate() {
            // Long thin triangles pass by most of the cells in their box.
            let beside = |x: usize, y: usize| {
                let m = [lo[0] + (x as f64 + 0.5) * cell, lo[1] + (y as f64 + 0.5) * cell];
                (0..3).any(|k| {
                    let (a, b, o) = (t.p[k], t.p[(k + 1) % 3], t.p[(k + 2) % 3]);
                    let d = [b[0] - a[0], b[1] - a[1]];
                    let side = |p: P2| d[0] * (p[1] - a[1]) - d[1] * (p[0] - a[0]);
                    let l = d[0].hypot(d[1]);
                    let (far, own) = (0.5 * cell * (d[0].abs() + d[1].abs()) + 1e-3 * l, side([o[0], o[1]]));
                    let m = side(m);
                    l > 1e-6 && (m > far && own <= 1e-6 * l || m < -far && own >= -1e-6 * l)
                })
            };
            let at = |v: f64, k: usize, n: usize| (((v - lo[k]) / cell).max(0.0) as usize).min(n - 1);
            for y in at(t.y.0, 1, ny)..=at(t.y.1, 1, ny) {
                for x in (at(t.x.0, 0, nx)..=at(t.x.1, 0, nx)).filter(|x| !beside(*x, y)) {
                    part.cells[y * nx + x].push(i as u32);
                }
            }
        }
        // The highest first, so a search can stop early.
        let tris = &part.tris;
        for c in &mut part.cells {
            c.sort_by(|a, b| tris[*b as usize].top.total_cmp(&tris[*a as usize].top));
        }
        part
    }

    /// Where the part begins over `p`, seen from below. `None` beside it.
    pub fn lowest(&self, p: P2) -> Option<f64> {
        let index = |k: usize| ((p[k] - self.origin[k]) / self.cell).floor();
        let (x, y) = (index(0), index(1));
        if x < 0.0 || y < 0.0 || x as usize >= self.nx || y as usize >= self.ny {
            return None;
        }
        let over = |t: &&Tri| (0..3).fold(false, |i, k| {
            let (a, b) = (t.p[k], t.p[(k + 1) % 3]);
            i ^ crosses([a[0], a[1]], [b[0], b[1]], p)
        });
        let all = self.cells[y as usize * self.nx + x as usize].iter().map(|i| &self.tris[*i as usize]).filter(|t| t.n.is_some()).filter(over);
        let at = |t: &Tri| t.n.map(|n| t.p[0][2] - (n[0] * (p[0] - t.p[0][0]) + n[1] * (p[1] - t.p[0][1])) / n[2]);
        all.filter_map(at).min_by(f64::total_cmp)
    }

    /// How far a cutter that is widest below gets into the part sideways, with its tip at `z` over `c`.
    /// What its end and its upper edge only touch does not count.
    pub fn bite(&self, c: P2, z: f64, r: f64, shape: Shape) -> f64 {
        let Shape::Under { slope, height, neck } = shape else { return 0.0 };
        const TOUCH: f64 = 0.01;
        // From which height to which, and the radius at the lower end and its change upwards.
        let bands = [(z + TOUCH, z + height - TOUCH, r - slope * TOUCH, slope), (z + height - TOUCH, f64::MAX, neck, 0.0)];
        let index = |v: f64, k: usize, n: usize| (((v - self.origin[k]) / self.cell).floor().max(0.0) as usize).min(n - 1);
        let mut deepest = 0.0_f64;
        for y in index(c[1] - r, 1, self.ny)..=index(c[1] + r, 1, self.ny) {
            for x in index(c[0] - r, 0, self.nx)..=index(c[0] + r, 0, self.nx) {
                for &i in &self.cells[y * self.nx + x] {
                    let t = &self.tris[i as usize];
                    if t.top <= z + TOUCH {
                        break;
                    }
                    if t.x.0 - c[0] > r || c[0] - t.x.1 > r || t.y.0 - c[1] > r || c[1] - t.y.1 > r {
                        continue;
                    }
                    let low = t.p[0][2].min(t.p[1][2]).min(t.p[2][2]);
                    for (from, to, wide, slope) in bands {
                        let (lo, hi) = (low.max(from), t.top.min(to));
                        if lo > hi {
                            continue;
                        }
                        let room = |h: f64| level(t, h, c) - (wide - slope * (h - from));
                        // The triangle's distance at a height is convex over the heights.
                        let (mut a, mut b) = (lo, hi);
                        while b - a > 1e-3 {
                            let third = (b - a) / 3.0;
                            if room(a + third) < room(b - third) { b -= third } else { a += third }
                        }
                        deepest = deepest.max(-room((a + b) / 2.0).min(room(lo)).min(room(hi)));
                    }
                }
            }
        }
        deepest
    }

    /// The lowest height of the tool's tip over `c`, or `floor` when nothing higher is below it.
    pub fn height(&self, c: P2, r: f64, shape: Shape, floor: f64) -> f64 {
        let index = |v: f64, k: usize| ((v - self.origin[k]) / self.cell).floor() as i64;
        let mut z = floor;
        let far = r + 1e-6;
        // How far a cell is from the axis, one way.
        let away = |i: i64, k: usize| {
            let lo = self.origin[k] + i as f64 * self.cell;
            (lo - c[k]).max(c[k] - lo - self.cell).max(0.0)
        };
        let mut look = |x: i64, y: i64| {
            let d = away(x, 0).hypot(away(y, 1));
            if d > r {
                return;
            }
            // Nothing in the cell can lift the tip above its own top, less what the cutter rises on the way.
            let rise = shape.rise(r, d);
            for &i in &self.cells[y as usize * self.nx + x as usize] {
                let t = &self.tris[i as usize];
                if t.top - rise <= z {
                    break;
                }
                if t.x.0 - c[0] > far || c[0] - t.x.1 > far || t.y.0 - c[1] > far || c[1] - t.y.1 > far {
                    continue;
                }
                z = z.max(touch(t, c, r, shape, z));
            }
        };
        // The middle first: what it finds rules out most of the rest.
        let (mx, my) = (index(c[0], 0).clamp(0, self.nx as i64 - 1), index(c[1], 1).clamp(0, self.ny as i64 - 1));
        look(mx, my);
        for y in index(c[1] - r, 1).max(0)..=index(c[1] + r, 1).min(self.ny as i64 - 1) {
            for x in index(c[0] - r, 0).max(0)..=index(c[0] + r, 0).min(self.nx as i64 - 1) {
                if (x, y) != (mx, my) {
                    look(x, y);
                }
            }
        }
        z
    }
}

/// How far a triangle is from `c` at the height `h`, one of its own.
fn level(t: &Tri, h: f64, c: P2) -> f64 {
    let flat = |p: [f64; 3]| [p[0], p[1]];
    let mut at: [P2; 3] = [[0.0; 2]; 3];
    let mut n = 0;
    for k in 0..3 {
        let (a, b) = (t.p[k], t.p[(k + 1) % 3]);
        if (a[2] - h).abs() < 1e-9 {
            at[n] = flat(a);
            n += 1;
        } else if (a[2] - h) * (b[2] - h) < 0.0 && (b[2] - h).abs() >= 1e-9 {
            at[n] = add(flat(a), sub(flat(b), flat(a)), (h - a[2]) / (b[2] - a[2]));
            n += 1;
        }
    }
    match n {
        0 => f64::MAX,
        1 => dist(at[0], c),
        2 => point_seg(c, at[0], at[1]),
        _ if (0..3).fold(false, |i, k| i ^ crosses(at[k], at[(k + 1) % 3], c)) => 0.0,
        _ => (0..3).map(|k| point_seg(c, at[k], at[(k + 1) % 3])).fold(f64::MAX, f64::min),
    }
}

/// `known` is a height already found: what cannot be higher is not worked out.
fn touch(t: &Tri, c: P2, r: f64, shape: Shape, known: f64) -> f64 {
    let mut z = f64::MIN;
    for k in 0..3 {
        let (a, b) = (t.p[k], t.p[(k + 1) % 3]);
        let d = dist([a[0], a[1]], c);
        if d <= r {
            z = z.max(a[2] - shape.rise(r, d));
        }
        z = z.max(edge(a, b, c, r, shape, known));
    }
    if let Some(n) = t.n {
        // The point where the tool's surface has the triangle's slope.
        let flat = n[0].hypot(n[1]);
        let away = match shape {
            Shape::Ball => r * flat,
            Shape::Flat | Shape::Under { .. } => if flat > 1e-9 { r } else { 0.0 },
            Shape::Bull(c) => if flat > 1e-9 { r - c + c * flat } else { 0.0 },
            // On a slope flatter than the cone the tip touches, otherwise its rim.
            Shape::Cone { angle, tip } => {
                let steep = flat / n[2] > 1.0 / (angle.to_radians() / 2.0).tan();
                if steep { r } else if flat > 1e-9 { tip } else { 0.0 }
            }
        };
        let dir = if flat > 1e-9 { [n[0] / flat, n[1] / flat] } else { [0.0, 0.0] };
        let p = add(c, dir, -away);
        let inside = (0..3).fold(false, |i, k| {
            let (a, b) = (t.p[k], t.p[(k + 1) % 3]);
            i ^ crosses([a[0], a[1]], [b[0], b[1]], p)
        });
        if inside {
            let q = t.p[0];
            let h = q[2] - (n[0] * (p[0] - q[0]) + n[1] * (p[1] - q[1])) / n[2];
            z = z.max(h - shape.rise(r, away));
        }
    }
    z
}

/// The tip's height when the tool touches the edge between its ends. The height over the edge is
/// concave for every shape here, so it has one maximum.
fn edge(a: [f64; 3], b: [f64; 3], c: P2, r: f64, shape: Shape, known: f64) -> f64 {
    let d = [b[0] - a[0], b[1] - a[1]];
    let l2 = d[0] * d[0] + d[1] * d[1];
    if l2 < 1e-18 {
        return f64::MIN;
    }
    let near = ((c[0] - a[0]) * d[0] + (c[1] - a[1]) * d[1]) / l2;
    let off = dist(add([a[0], a[1]], d, near), c);
    if off > r {
        return f64::MIN;
    }
    let half = ((r * r - off * off) / l2).sqrt();
    let (lo, hi) = ((near - half).max(0.0), (near + half).min(1.0));
    if lo > hi {
        return f64::MIN;
    }
    let slope = b[2] - a[2];
    let l = l2.sqrt();
    let at = |t: f64| {
        let e = (((t - near) * l).powi(2) + off * off).sqrt().min(r);
        a[2] + slope * t - shape.rise(r, e)
    };
    // The lowest place of the cutter over the highest of the edge: it gets no higher.
    let nearest = near.clamp(lo, hi);
    if (a[2] + slope * if slope > 0.0 { hi } else { lo }) - a[2] - slope * nearest + at(nearest) <= known {
        return f64::MIN;
    }
    if slope == 0.0 {
        return at(nearest);
    }
    // Steepness along the edge, per unit of length.
    let s = slope / l;
    let best = match shape {
        Shape::Flat | Shape::Under { .. } => if slope > 0.0 { hi } else { lo },
        Shape::Ball => {
            // Slope of the circle cut out of the ball by the edge's upright plane.
            let cut = (r * r - off * off).sqrt();
            near + cut * s / (1.0 + s * s).sqrt() / l
        }
        Shape::Cone { .. } | Shape::Bull(_) => {
            // Narrow down on the maximum.
            let (mut p, mut q) = (lo, hi);
            for _ in 0..30 {
                let (m, n) = (p + (q - p) * 0.382, p + (q - p) * 0.618);
                if at(m) < at(n) { p = m } else { q = n }
            }
            return at((p + q) / 2.0).max(at(lo)).max(at(hi));
        }
    };
    at(best.clamp(lo, hi))
}
