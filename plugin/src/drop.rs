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
}

impl Shape {
    /// How far the cutter's surface lies above its tip, `d` away from the axis.
    pub fn rise(&self, r: f64, d: f64) -> f64 {
        match self {
            Shape::Flat => 0.0,
            Shape::Ball => r - (r * r - d * d).max(0.0).sqrt(),
            Shape::Bull(c) => {
                let e = (d - (r - c)).max(0.0);
                c - (c * c - e * e).max(0.0).sqrt()
            }
            Shape::Cone { angle, tip } => (d - tip).max(0.0) / (angle.to_radians() / 2.0).tan(),
        }
    }
}

struct Tri {
    p: [[f64; 3]; 3],
    /// The upward unit normal; `None` for an upright triangle.
    n: Option<[f64; 3]>,
    top: f64,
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
            tris.push(Tri { p, n, top: p[0][2].max(p[1][2]).max(p[2][2]) });
        }
        let cell = ((hi[0] - lo[0]).max(hi[1] - lo[1]) / 128.0).max(0.5);
        let (nx, ny) = (((hi[0] - lo[0]) / cell) as usize + 1, ((hi[1] - lo[1]) / cell) as usize + 1);
        let mut part = Part { tris, cell, origin: lo, nx, ny, cells: vec![Vec::new(); nx * ny] };
        for (i, t) in part.tris.iter().enumerate() {
            let min = |k: usize| t.p[0][k].min(t.p[1][k]).min(t.p[2][k]);
            let max = |k: usize| t.p[0][k].max(t.p[1][k]).max(t.p[2][k]);
            let at = |v: f64, k: usize, n: usize| (((v - lo[k]) / cell).max(0.0) as usize).min(n - 1);
            for y in at(min(1), 1, ny)..=at(max(1), 1, ny) {
                for x in at(min(0), 0, nx)..=at(max(0), 0, nx) {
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

    /// The lowest height of the tool's tip over `c`, or `floor` when nothing higher is below it.
    pub fn height(&self, c: P2, r: f64, shape: Shape, floor: f64) -> f64 {
        let index = |v: f64, k: usize| ((v - self.origin[k]) / self.cell).floor() as i64;
        let mut z = floor;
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
            Shape::Flat => if flat > 1e-9 { r } else { 0.0 },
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
        Shape::Flat => if slope > 0.0 { hi } else { lo },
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
