//! 2D geometry: closed loops of lines and arcs.

use cavalier_contours::polyline::{PlineSource, PlineSourceMut, PlineVertex, Polyline};
use std::f64::consts::PI;

pub type P2 = [f64; 2];

pub fn sub(a: P2, b: P2) -> P2 {
    [a[0] - b[0], a[1] - b[1]]
}
pub fn add(a: P2, b: P2, k: f64) -> P2 {
    [a[0] + b[0] * k, a[1] + b[1] * k]
}
pub fn dist(a: P2, b: P2) -> f64 {
    // Not `hypot`: WebAssembly has an instruction for this one only.
    let (x, y) = (a[0] - b[0], a[1] - b[1]);
    (x * x + y * y).sqrt()
}

/// One segment: a line (bulge 0) or an arc of at most 180 degrees (bulge = tan(sweep / 4),
/// positive counter-clockwise).
#[derive(Clone, Copy, Debug)]
pub struct Seg {
    pub a: P2,
    pub b: P2,
    pub bulge: f64,
}

impl Seg {
    pub fn is_arc(&self) -> bool {
        self.bulge.abs() > 1e-9
    }
    pub fn sweep(&self) -> f64 {
        4.0 * self.bulge.atan()
    }
    pub fn radius(&self) -> f64 {
        dist(self.a, self.b) * (1.0 + self.bulge * self.bulge) / (4.0 * self.bulge.abs())
    }
    pub fn center(&self) -> P2 {
        let d = sub(self.b, self.a);
        let k = (1.0 - self.bulge * self.bulge) / (4.0 * self.bulge);
        [(self.a[0] + self.b[0]) / 2.0 - d[1] * k, (self.a[1] + self.b[1]) / 2.0 + d[0] * k]
    }
    pub fn len(&self) -> f64 {
        if self.is_arc() {
            self.radius() * self.sweep().abs()
        } else {
            dist(self.a, self.b)
        }
    }
    /// The point at fraction `t` of the length.
    pub fn at(&self, t: f64) -> P2 {
        if t <= 0.0 {
            return self.a;
        }
        if t >= 1.0 {
            return self.b;
        }
        if !self.is_arc() {
            return add(self.a, sub(self.b, self.a), t);
        }
        let c = self.center();
        let (s, k) = (self.sweep() * t).sin_cos();
        let v = sub(self.a, c);
        [c[0] + v[0] * k - v[1] * s, c[1] + v[0] * s + v[1] * k]
    }
    /// The unit tangent at fraction `t`.
    pub fn tangent(&self, t: f64) -> P2 {
        let v = if self.is_arc() {
            let r = sub(self.at(t), self.center());
            if self.bulge > 0.0 {
                [-r[1], r[0]]
            } else {
                [r[1], -r[0]]
            }
        } else {
            sub(self.b, self.a)
        };
        let l = v[0].hypot(v[1]).max(1e-12);
        [v[0] / l, v[1] / l]
    }
    /// The part between the fractions `t0` and `t1`.
    pub fn part(&self, t0: f64, t1: f64) -> Seg {
        Seg { a: self.at(t0), b: self.at(t1), bulge: (self.sweep() * (t1 - t0) / 4.0).tan() }
    }
    pub fn reversed(&self) -> Seg {
        Seg { a: self.b, b: self.a, bulge: -self.bulge }
    }
}

/// A closed loop.
#[derive(Clone, Debug, Default)]
pub struct Loop(pub Vec<Seg>);

impl Loop {
    pub fn area(&self) -> f64 {
        let part = |s: &Seg| {
            let chord = (s.a[0] * s.b[1] - s.b[0] * s.a[1]) / 2.0;
            if !s.is_arc() {
                return chord;
            }
            let (r, w) = (s.radius(), s.sweep());
            chord + r * r * (w - w.sin()) / 2.0
        };
        self.0.iter().map(part).sum()
    }
    pub fn length(&self) -> f64 {
        self.0.iter().map(Seg::len).sum()
    }
    pub fn reversed(&self) -> Loop {
        Loop(self.0.iter().rev().map(Seg::reversed).collect())
    }
    /// `[min x, min y, max x, max y]`
    pub fn bbox(&self) -> [f64; 4] {
        self.points(0.002).iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| {
            [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]
        })
    }
    /// Tessellated corners, within `sagitta` of the arcs.
    pub fn points(&self, sagitta: f64) -> Vec<P2> {
        let mut out = Vec::new();
        for s in &self.0 {
            let n = chords(s, sagitta);
            out.extend((0..n).map(|i| s.at(i as f64 / n as f64)));
        }
        out
    }
    pub fn contains(&self, p: P2) -> bool {
        let pts = self.points(0.005);
        (0..pts.len()).fold(false, |inside, i| inside ^ crosses(pts[i], pts[(i + 1) % pts.len()], p))
    }
    /// The centre and radius when every segment is an arc of one circle.
    pub fn circle(&self) -> Option<(P2, f64)> {
        let first = self.0.first().filter(|s| s.is_arc())?;
        let (c, r) = (first.center(), first.radius());
        let same = |s: &Seg| s.is_arc() && dist(s.center(), c) < 2e-3 && (s.radius() - r).abs() < 2e-3;
        self.0.iter().all(same).then_some((c, r))
    }
    pub fn to_pline(&self) -> Polyline<f64> {
        let mut p = Polyline::new_closed();
        for s in &self.0 {
            p.add_vertex(PlineVertex::new(s.a[0], s.a[1], s.bulge));
        }
        p
    }
    pub fn from_pline(p: &Polyline<f64>) -> Loop {
        Loop(segs_of(p).into_iter().filter(|s| s.len() > 1e-7).collect())
    }
    /// The point nearest to `p`: its distance, its segment and the fraction of it.
    pub fn nearest(&self, p: P2) -> (f64, usize, f64) {
        let mut best = (f64::MAX, 0, 0.0);
        for (i, s) in self.0.iter().enumerate() {
            let t = if s.is_arc() {
                let (u, v) = (sub(s.a, s.center()), sub(p, s.center()));
                let turned = (u[0] * v[1] - u[1] * v[0]).atan2(u[0] * v[0] + u[1] * v[1]) * s.bulge.signum();
                let t = turned.rem_euclid(2.0 * PI) / s.sweep().abs();
                // Beyond the arc its nearer end counts.
                if t <= 1.0 { t } else if dist(p, s.a) < dist(p, s.b) { 0.0 } else { 1.0 }
            } else {
                let d = sub(s.b, s.a);
                let v = sub(p, s.a);
                ((v[0] * d[0] + v[1] * d[1]) / (d[0] * d[0] + d[1] * d[1]).max(1e-18)).clamp(0.0, 1.0)
            };
            let d = dist(s.at(t), p);
            if d < best.0 - 1e-9 {
                best = (d, i, t);
            }
        }
        best
    }
    /// The point at length `s` along the loop, and the direction there.
    pub fn along(&self, s: f64) -> (P2, P2) {
        let mut left = s.rem_euclid(self.length().max(1e-9));
        for g in &self.0 {
            let len = g.len();
            if left <= len {
                return (g.at(left / len), g.tangent(left / len));
            }
            left -= len;
        }
        (self.0[0].a, self.0[0].tangent(0.0))
    }
    /// The same loop, started in segment `i` at fraction `t`.
    pub fn started_in(&self, i: usize, t: f64) -> Loop {
        let (i, t) = if t > 1.0 - 1e-9 { ((i + 1) % self.0.len(), 0.0) } else { (i, t.max(0.0)) };
        let mut out = vec![self.0[i].part(t, 1.0)];
        out.extend(self.0[i + 1..].iter().chain(&self.0[..i]).copied());
        if t > 1e-9 {
            out.push(self.0[i].part(0.0, t));
        }
        Loop(out)
    }
    /// The same loop, started at about the point nearest to `p`.
    pub fn started_near(&self, p: P2) -> Loop {
        let mut best = (f64::MAX, 0, 0.0);
        for (i, s) in self.0.iter().enumerate() {
            let n = (s.len() / 2.0).ceil().clamp(1.0, 64.0) as usize;
            for k in 0..n {
                let t = k as f64 / n as f64;
                let d = dist(s.at(t), p);
                if d < best.0 - 1e-9 {
                    best = (d, i, t);
                }
            }
        }
        self.started_in(best.1, best.2)
    }
}

/// How many chords keep within `sagitta` of a segment.
pub fn chords(s: &Seg, sagitta: f64) -> usize {
    if !s.is_arc() {
        return 1;
    }
    let step = 2.0 * (1.0 - (sagitta / s.radius()).min(1.0)).acos();
    (s.sweep().abs() / step.clamp(1e-3, PI / 4.0)).ceil().max(1.0) as usize
}

/// Whether the ray from `p` along +X crosses the edge `a`-`b` (half-open, so a shared corner
/// counts once).
pub fn crosses(a: P2, b: P2, p: P2) -> bool {
    (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
}

pub fn segs_of(p: &Polyline<f64>) -> Vec<Seg> {
    let n = p.vertex_count();
    let count = if p.is_closed() { n } else { n.saturating_sub(1) };
    let seg = |i: usize| {
        let (a, b) = (p.at(i), p.at((i + 1) % n));
        Seg { a: [a.x, a.y], b: [b.x, b.y], bulge: a.bulge }
    };
    (0..count).map(seg).collect()
}

pub fn point_seg(p: P2, a: P2, b: P2) -> f64 {
    let d = sub(b, a);
    let l2 = d[0] * d[0] + d[1] * d[1];
    let t = if l2 < 1e-18 { 0.0 } else { (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / l2).clamp(0.0, 1.0) };
    dist(p, add(a, d, t))
}

/// The line, arc or circle through an edge's start, middle and end that has the edge's exact
/// length; `None` for any other curve.
pub fn edge_segs(a: P2, m: P2, b: P2, len: f64) -> Option<Vec<Seg>> {
    let tol = 2e-4 + len * 1e-6;
    let chord = dist(a, b);
    if chord < 1e-6 {
        // Closed: a full circle has its middle opposite its start.
        if (PI * dist(a, m) - len).abs() > tol {
            return None;
        }
        return Some(vec![Seg { a, b: m, bulge: 1.0 }, Seg { a: m, b: a, bulge: 1.0 }]);
    }
    if (chord - len).abs() < 1e-6 + len * 1e-8 {
        return Some(vec![Seg { a, b, bulge: 0.0 }]);
    }
    let d = sub(b, a);
    let v = sub(m, [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]);
    // The middle of an arc lies on the chord's perpendicular bisector.
    if ((v[0] * d[0] + v[1] * d[1]) / chord).abs() > tol {
        return None;
    }
    // Bulge = sagitta / half chord; positive when the arc bends to the right of the chord.
    let bulge = 2.0 * (v[0] * d[1] - v[1] * d[0]) / (chord * chord);
    let whole = Seg { a, b, bulge };
    if !whole.is_arc() || (whole.len() - len).abs() > tol {
        return None;
    }
    Some(if bulge.abs() > 0.999 { vec![whole.part(0.0, 0.5), whole.part(0.5, 1.0)] } else { vec![whole] })
}
