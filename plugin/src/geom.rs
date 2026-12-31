//! 2D geometry: closed loops of lines and arcs.

use cavalier_contours::polyline::{PlineSource, PlineSourceMut, PlineVertex, Polyline};
use std::collections::{BTreeMap, HashMap, HashSet};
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

/// A point on a grid of 1e-5 mm, where all signs are exact.
type Spot = [i64; 2];
const GRID: f64 = 1e5;
/// What is closer than this many steps of the grid is the same corner, and what is half as close
/// to a line lies on it. With the same for both, small triangles would be split for ever. Where
/// a hole from the side meets an upright one, its wall is thousands of slivers that cross each
/// other within the mesh's exactness: some hundredths of a millimetre take them for the line they are.
const NEAR: [i64; 6] = [10, 1000, 2000, 4000, 8000, 16000];

/// `a b - c d`. WebAssembly has no 128 bits, so they are kept for parts beyond ten metres.
fn minus(a: i64, b: i64, c: i64, d: i64) -> i128 {
    if [a, b, c, d].iter().all(|v| v.abs() < 1 << 30) { (a * b - c * d) as i128 } else { a as i128 * b as i128 - c as i128 * d as i128 }
}

fn cross(a: Spot, b: Spot, p: Spot) -> i128 {
    minus(b[0] - a[0], p[1] - a[1], b[1] - a[1], p[0] - a[0])
}

/// All corners, no two of them within `near`.
struct Spots {
    near: i64,
    all: Vec<Spot>,
    cells: HashMap<(i64, i64), Vec<usize>>,
}

impl Spots {
    fn id(&mut self, p: Spot) -> usize {
        let (x, y) = (p[0].div_euclid(self.near), p[1].div_euclid(self.near));
        let around = (-1..=1).flat_map(|i| (-1..=1).map(move |j| (x + i, y + j)));
        let off = |i: usize| (self.all[i][0] - p[0]).pow(2) + (self.all[i][1] - p[1]).pow(2);
        let near = around.filter_map(|k| self.cells.get(&k)).flatten().copied().filter(|i| off(*i) < self.near * self.near).min_by_key(|i| (off(*i), *i));
        near.unwrap_or_else(|| {
            self.all.push(p);
            self.cells.entry((x, y)).or_default().push(self.all.len() - 1);
            self.all.len() - 1
        })
    }
}

/// Edges between corners, each once, with how many more run from the first to the second than back.
type Edges = BTreeMap<(usize, usize), i64>;

fn join(edges: &mut Edges, a: usize, b: usize, n: i64) {
    if a != b {
        *edges.entry((a.min(b), a.max(b))).or_default() += if a < b { n } else { -n };
    }
}

/// Splits edges where they meet until none crosses another or passes a corner. Whether it did,
/// without getting very many.
fn split(spots: &mut Spots, edges: &mut Edges) -> bool {
    let near = spots.near;
    let most = 4 * edges.len() + 4000;
    // Two edges that are both older than the last round have been compared.
    let mut fresh: Option<HashSet<(usize, usize)>> = None;
    for _ in 0..20 {
        edges.retain(|_, n| *n != 0);
        let all: Vec<(usize, usize)> = edges.keys().copied().collect();
        let (mut low, mut high) = ([i64::MAX; 2], [i64::MIN; 2]);
        for p in all.iter().flat_map(|e| [spots.all[e.0], spots.all[e.1]]) {
            (low, high) = ([low[0].min(p[0]), low[1].min(p[1])], [high[0].max(p[0]), high[1].max(p[1])]);
        }
        let Some(wide) = all.first().map(|_| (high[0] - low[0]).max(high[1] - low[1])) else { return true };
        let size = (wide as f64 / (all.len() as f64).sqrt().clamp(8.0, 160.0)) as i64 + 100;
        let nx = (high[0] - low[0]) / size + 1;
        let mut cells: HashMap<i64, Vec<u32>> = HashMap::new();
        let cells_of = |a: Spot, b: Spot| -> Vec<i64> {
            let at = |v: i64, k: usize| (v - low[k]).max(0) / size;
            let (x, y) = ((at(a[0].min(b[0]) - near, 0), at(a[0].max(b[0]) + near, 0)), (at(a[1].min(b[1]) - near, 1), at(a[1].max(b[1]) + near, 1)));
            let far = (0.75 * size as f64 + near as f64) * (((b[0] - a[0]) as f64).hypot((b[1] - a[1]) as f64) + 1.0);
            let middle = |i: i64, k: usize| low[k] + i * size + size / 2;
            (y.0..=y.1).flat_map(|j| (x.0..=x.1).map(move |i| (i, j))).filter(|(i, j)| x.0 == x.1 || y.0 == y.1 || (cross(a, b, [middle(*i, 0), middle(*j, 1)]) as f64).abs() < far).map(|(i, j)| j * nx + i).collect()
        };
        let mine: Vec<Vec<i64>> = all.iter().map(|e| cells_of(spots.all[e.0], spots.all[e.1])).collect();
        for (i, c) in mine.iter().enumerate() {
            c.iter().for_each(|c| cells.entry(*c).or_default().push(i as u32));
        }
        let new: Vec<bool> = all.iter().map(|e| fresh.as_ref().is_none_or(|f| f.contains(e))).collect();
        let boxes: Vec<[i64; 4]> = all.iter().map(|e| {
            let (a, b) = (spots.all[e.0], spots.all[e.1]);
            [a[0].min(b[0]), a[1].min(b[1]), a[0].max(b[0]), a[1].max(b[1])]
        }).collect();
        let mut made = HashSet::new();
        let (mut others, mut done) = (Vec::new(), true);
        for (i, e) in all.iter().enumerate() {
            let (a, b) = (spots.all[e.0], spots.all[e.1]);
            let d = [b[0] - a[0], b[1] - a[1]];
            let along = |p: Spot| minus(p[0] - a[0], d[0], p[1] - a[1], -d[1]);
            let long = along(b);
            let mut stops: Vec<(i128, usize)> = Vec::new();
            others.clear();
            others.extend(mine[i].iter().filter_map(|c| cells.get(c)).flatten().copied().filter(|o| {
                let (o, m) = (*o as usize, &boxes[i]);
                let n = &boxes[o];
                o != i && (new[i] || new[o]) && n[0] <= m[2] + near && m[0] <= n[2] + near && n[1] <= m[3] + near && m[1] <= n[3] + near
            }));
            others.sort_unstable();
            others.dedup();
            for o in others.iter().map(|o| all[*o as usize]) {
                let (p, q) = (spots.all[o.0], spots.all[o.1]);
                let (s, t) = (cross(a, b, p), cross(a, b, q));
                for (id, p, s) in [(o.0, p, s), (o.1, q, t)] {
                    let on = along(p) > 0 && along(p) < long && 4 * s * s < (near * near) as i128 * long;
                    if on && id != e.0 && id != e.1 {
                        stops.push((along(p), id));
                    }
                }
                let (u, v) = (cross(p, q, a), cross(p, q, b));
                if s.signum() * t.signum() < 0 && u.signum() * v.signum() < 0 {
                    // From the same edge either way, so that both get the same point.
                    let (a, b, t) = if *e < o { (a, b, u as f64 / (u - v) as f64) } else { (p, q, s as f64 / (s - t) as f64) };
                    let m = [0, 1].map(|k| a[k] + ((b[k] - a[k]) as f64 * t).round() as i64);
                    let id = spots.id(m);
                    if id != e.0 && id != e.1 {
                        stops.push((along(spots.all[id]), id));
                    }
                }
            }
            if !stops.is_empty() {
                done = false;
                stops.sort_unstable();
                stops.dedup();
                let n = edges.remove(e).unwrap_or(0);
                let way: Vec<usize> = [e.0].into_iter().chain(stops.iter().map(|s| s.1)).chain([e.1]).collect();
                way.windows(2).for_each(|w| {
                    join(edges, w[0], w[1], n);
                    made.insert((w[0].min(w[1]), w[0].max(w[1])));
                });
                if edges.len() > most {
                    return false;
                }
            }
        }
        if done {
            return true;
        }
        fresh = Some(made);
    }
    false
}

/// The borders of what counter-clockwise `triangles` cover together, with the covered area on
/// their left, and how exact they are. `None` where that cannot be told.
pub fn shadow(triangles: &[[P2; 3]]) -> Option<(Vec<Loop>, f64)> {
    NEAR.iter().find_map(|near| {
        let exact = *near as f64 / GRID;
        shadow_by(triangles, *near).filter(|l| *near == NEAR[0] || covers(l, triangles, exact)).map(|l| (l, exact))
    })
}

/// Whether the borders have the larger triangles inside, with their middles and near their corners.
/// Coarsely a border might be lost.
fn covers(borders: &[Loop], triangles: &[[P2; 3]], near: f64) -> bool {
    // The edges that a ray to the right may cross, by the row they are in.
    let edges = || borders.iter().flat_map(|l| l.0.iter());
    let (low, high) = edges().fold((f64::MAX, f64::MIN), |m, s| (m.0.min(s.a[1]), m.1.max(s.a[1])));
    let row = |y: f64| ((y - low) / (high - low).max(1e-9) * 200.0).clamp(0.0, 200.0) as usize;
    let mut rows: Vec<Vec<&Seg>> = vec![Vec::new(); 201];
    edges().for_each(|s| (row(s.a[1].min(s.b[1]))..=row(s.a[1].max(s.b[1]))).for_each(|r| rows[r].push(s)));
    let inside = |p: P2| p[1] > low && p[1] < high && rows[row(p[1])].iter().fold(false, |i, s| i ^ crosses(s.a, s.b, p));
    triangles.iter().all(|t| {
        let middle = [0, 1].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
        // How far the point is from the triangle's sides.
        let room = |p: P2| (0..3).map(|k| point_seg(p, t[k], t[(k + 1) % 3])).fold(f64::MAX, f64::min);
        let corners = t.iter().map(|c| add(middle, sub(*c, middle), 0.8));
        [middle].into_iter().chain(corners).all(|p| room(p) < 3.0 * near || inside(p))
    })
}

fn shadow_by(triangles: &[[P2; 3]], near: i64) -> Option<Vec<Loop>> {
    let mut spots = Spots { near, all: Vec::new(), cells: HashMap::new() };
    let mut edges = Edges::new();
    for t in triangles {
        let id = t.map(|p| spots.id(p.map(|v| (v * GRID).round().clamp(-1e13, 1e13) as i64)));
        (0..3).for_each(|k| join(&mut edges, id[k], id[(k + 1) % 3], 1));
    }
    if !split(&mut spots, &mut edges) {
        return None;
    }
    // How many triangles lie over a point is told by the edges that a ray from it crosses. Those
    // that cross a ray to the right are found by the row they are in, those above by the column.
    let all: Vec<((usize, usize), i64)> = edges.into_iter().filter(|e| e.1 != 0).collect();
    // Twice as fine, for the middle of an edge.
    let ends = |e: (usize, usize)| [spots.all[e.0], spots.all[e.1]].map(|p| p.map(|v| 2 * v));
    let size = |k: usize| {
        let v = || all.iter().flat_map(|e| ends(e.0)).map(|p| p[k]);
        (v().max().unwrap_or(0) - v().min().unwrap_or(0)) / 400 + 100
    };
    let sizes = [size(0), size(1)];
    let mut rows: [HashMap<i64, Vec<u32>>; 2] = Default::default();
    for (i, e) in all.iter().enumerate() {
        let [a, b] = ends(e.0);
        for k in 0..2 {
            (a[k].min(b[k]).div_euclid(sizes[k])..=a[k].max(b[k]).div_euclid(sizes[k])).for_each(|r| rows[k].entry(r).or_default().push(i as u32));
        }
    }
    let mut next: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (i, (e, n)) in all.iter().enumerate() {
        let [a, b] = ends(*e);
        let m = [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2];
        // The ray goes right, or up from a level edge; `k` is the coordinate that it keeps.
        let k = usize::from(a[1] != b[1]);
        let mut over = 0;
        for o in rows[k].get(&m[k].div_euclid(sizes[k])).into_iter().flatten().filter(|o| **o != i as u32) {
            let (o, n) = all[*o as usize];
            let [p, q] = ends(o);
            if (p[k] > m[k]) != (q[k] > m[k]) {
                // Upwards with the point on its left, or leftwards above it.
                let first = (q[k] > p[k]) == (k == 1);
                let left = cross(p, q, m) > 0;
                if left == first {
                    over += if first { n } else { -n };
                }
            }
        }
        // That is on the right of an edge going up, and on the left of one going right.
        let (left, right) = if (b[k] > a[k]) == (k == 1) { (over + n, over) } else { (over, over - n) };
        if left > 0 && right <= 0 {
            next.entry(e.0).or_default().push(e.1);
        } else if right > 0 && left <= 0 {
            next.entry(e.1).or_default().push(e.0);
        }
    }
    let at = |i: usize| spots.all[i].map(|v| v as f64 / GRID);
    let mut out = Vec::new();
    while let Some(start) = next.keys().next().copied() {
        let mut path = vec![start];
        loop {
            let here = path[path.len() - 1];
            // Of several ways on, the one furthest to the left stays with the same area.
            let list = next.get_mut(&here)?;
            let back = if path.len() > 1 { sub(at(path[path.len() - 2]), at(here)) } else { [0.0; 2] };
            let turn = |k: usize| {
                let d = sub(at(k), at(here));
                let a = (back[0] * d[1] - back[1] * d[0]).atan2(back[0] * d[0] + back[1] * d[1]);
                if a >= -1e-9 { a - 2.0 * PI } else { a }
            };
            let best = (0..list.len()).max_by(|a, b| turn(list[*a]).total_cmp(&turn(list[*b])))?;
            let to = list.swap_remove(best);
            if list.is_empty() {
                next.remove(&here);
            }
            if to == start {
                break;
            }
            path.push(to);
        }
        let p: Vec<P2> = path.into_iter().map(at).collect();
        let l = Loop((0..p.len()).map(|i| Seg { a: p[i], b: p[(i + 1) % p.len()], bulge: 0.0 }).collect());
        // A sliver borders nothing.
        if p.len() > 2 && l.area().abs() > (0.5 * near as f64 / GRID).max(2e-3) * l.length() {
            out.push(l);
        }
    }
    Some(out)
}
