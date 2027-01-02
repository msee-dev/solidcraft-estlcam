//! Reads bodies through SolidCraft's read-only commands and finds what a 2.5D cut from above
//! can make: outlines, cut-outs, pockets, holes and chamfers. Slopes and curved faces stay in
//! the triangles, for the 3D operations and the collision check.

use crate::drop::{Part, Shape};
use crate::geom::*;
use cavalier_contours::polyline::PlineSource;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::f64::consts::{PI, TAU};

/// Runs one SolidCraft command. The error is the app's text.
pub type Run<'a> = dyn FnMut(&str, Value) -> Result<Value, String> + 'a;

const EPS: f64 = 1e-3;

/// The side of the model that faces the spindle, as a right-handed frame (x, y, up).
#[derive(Clone, Copy, Debug)]
pub struct Frame(pub [[f64; 3]; 3]);

impl Frame {
    pub fn facing(side: &str) -> Option<Frame> {
        let (x, y, z) = ([1., 0., 0.], [0., 1., 0.], [0., 0., 1.]);
        let neg = |v: [f64; 3]| v.map(|c: f64| -c);
        Some(Frame(match side {
            "+Z" => [x, y, z],
            "-Z" => [neg(x), y, neg(z)],
            "+X" => [y, z, x],
            "-X" => [neg(y), z, neg(x)],
            "+Y" => [neg(x), z, y],
            "-Y" => [x, z, neg(y)],
            _ => return None,
        }))
    }
    pub fn map(&self, p: [f64; 3]) -> [f64; 3] {
        self.0.map(|a| a[0] * p[0] + a[1] * p[1] + a[2] * p[2])
    }
    /// Back into the model.
    pub fn unmap(&self, p: [f64; 3]) -> [f64; 3] {
        [0, 1, 2].map(|k| (0..3).map(|i| self.0[i][k] * p[i]).sum())
    }
}

/// The material between two heights, where the cross-section stays the same.
#[derive(Debug)]
pub struct Slab {
    pub lo: f64,
    pub hi: f64,
    pub edges: Vec<(P2, P2)>,
}

impl Slab {
    pub fn solid(&self, p: P2) -> bool {
        self.edges.iter().fold(false, |inside, e| inside ^ crosses(e.0, e.1, p))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Outline,
    Cutout,
    Pocket,
    /// What stands in a pocket, to be cut around. Only made where one is picked.
    Island,
}

/// Something to cut. Heights are the model's, along the spindle axis.
#[derive(Clone, Debug)]
pub struct Feature {
    pub kind: Kind,
    /// Counter-clockwise.
    pub contour: Loop,
    /// Per segment: there is no wall, so the tool may run out over it.
    pub open: Vec<bool>,
    pub islands: Vec<Loop>,
    pub from: f64,
    pub to: f64,
}

/// A slope between two level edges, which a pointed cutter of the same angle makes in one pass.
#[derive(Clone, Debug)]
pub struct Chamfer {
    /// The lower edge, with the part on its left.
    pub edge: Vec<Seg>,
    pub closed: bool,
    pub low: f64,
    pub high: f64,
    /// Between the slope and the spindle, in degrees.
    pub angle: f64,
}

/// What bounds the floor of an undercut along one segment of its border.
#[derive(Clone, Copy, Debug)]
pub struct Side {
    /// There is no wall.
    pub open: bool,
    /// How far something hangs over the floor from here; 0 where it is free above.
    pub deep: f64,
    /// Where the hollow ends above: the upper edge of a leaning wall, or the ceiling.
    pub high: f64,
    /// Between the wall and the spindle, in degrees.
    pub angle: f64,
}

/// A floor that goes on under something: a sliding dovetail's groove, the shoulder beside its
/// tenon, or a T-slot. What is free above is a pocket among the features.
#[derive(Clone, Debug)]
pub struct Undercut {
    /// The floor's borders with the room on their left, the outer one first.
    pub borders: Vec<Loop>,
    /// For every segment of them.
    pub sides: Vec<Vec<Side>>,
    pub to: f64,
}

impl Undercut {
    /// The walls that something hangs over.
    pub fn hidden(&self) -> impl Iterator<Item = (&Seg, &Side)> {
        self.borders.iter().zip(&self.sides).flat_map(|(l, s)| l.0.iter().zip(s)).filter(|w| w.1.deep > 0.0)
    }
    /// How far something hangs over the floor, and how high the hollow is at its lowest.
    pub fn deep(&self) -> f64 {
        self.hidden().map(|w| w.1.deep).fold(0.0, f64::max)
    }
    pub fn height(&self) -> f64 {
        self.hidden().map(|w| w.1.high).fold(f64::MAX, f64::min) - self.to
    }
    /// The smallest and the largest angle of its walls.
    pub fn angles(&self) -> (f64, f64) {
        self.hidden().fold((f64::MAX, 0.0), |a, w| (a.0.min(w.1.angle), a.1.max(w.1.angle)))
    }
    pub fn contains(&self, p: P2) -> bool {
        self.borders.iter().enumerate().all(|(i, l)| l.contains(p) == (i == 0))
    }
}

#[derive(Debug)]
pub struct Model {
    pub features: Vec<Feature>,
    pub undercuts: Vec<Undercut>,
    pub chamfers: Vec<Chamfer>,
    pub triangles: Vec<[[f64; 3]; 3]>,
    pub slabs: Vec<Slab>,
    pub top: f64,
    pub bottom: f64,
    /// What could not be read, or cannot be reached from above.
    pub issues: Vec<String>,
    /// How far the cross-sections may be off.
    pub tolerance: f64,
}

struct Mesh {
    points: Vec<[f64; 3]>,
    triangles: Vec<[usize; 3]>,
}

impl Mesh {
    fn slice(&self, h: f64) -> Vec<(P2, P2)> {
        let cut = |i: usize, j: usize| {
            // Always from the lower index, so both triangles at an edge give the same point.
            let (a, b) = (self.points[i.min(j)], self.points[i.max(j)]);
            let t = (h - a[2]) / (b[2] - a[2]);
            [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
        };
        let mut out = Vec::new();
        for t in &self.triangles {
            let hits: Vec<P2> = [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])]
                .into_iter()
                .filter(|&(i, j)| (self.points[i][2] > h) != (self.points[j][2] > h))
                .map(|(i, j)| cut(i, j))
                .collect();
            if let [a, b] = hits[..] {
                out.push((a, b));
            }
        }
        out
    }

    /// Moves the mesh to where the design has `body`: where all its edges end in corners of the
    /// mesh. `None` when that is nowhere.
    fn place(&mut self, all: &[Placement], body: &str, edges: &[Value], faces: &[Value]) -> Option<()> {
        let ends: Vec<[f64; 3]> = edges.iter().flat_map(|e| [p3(&e["start"]), p3(&e["end"])]).flatten().collect();
        // What has no edges, such as a ball, has points on its faces.
        let on: Vec<[f64; 3]> = if ends.is_empty() { faces.iter().filter_map(|f| p3(&f["point"])).collect() } else { vec![] };
        if ends.is_empty() && on.is_empty() {
            return None;
        }
        let key = |p: [f64; 3]| p.map(|c| (c / 0.01).round() as i64);
        let fits = |at: &Place| {
            let points: Vec<[f64; 3]> = self.points.iter().map(|p| placed(at, *p)).collect();
            if !points.iter().flatten().all(|c| c.is_finite()) {
                return None;
            }
            let mut corners: HashMap<[i64; 3], Vec<[f64; 3]>> = HashMap::new();
            points.iter().for_each(|p| corners.entry(key(*p)).or_default().push(*p));
            let near = |p: &[f64; 3]| {
                let k = key(*p);
                (0..27).any(|n| corners.get(&[k[0] + n % 3 - 1, k[1] + n / 3 % 3 - 1, k[2] + n / 9 - 1]).into_iter().flatten().any(|q| away(*q, *p) < 1e-3))
            };
            let touches = |p: &[f64; 3]| self.triangles.iter().any(|t| off_triangle(*p, t.map(|i| points[i])) < 0.1);
            (ends.iter().all(near) && on.iter().all(touches)).then_some(points)
        };
        let named = |p: &&Placement| p.names.iter().any(|n| n.0 == body);
        let own = |p: &&Placement| !named(p) && p.names.iter().any(|n| body == n.1 || body.starts_with(&format!("{} (", n.1)) || body.starts_with(&format!("{:?}@occ[", n.1)));
        let place = all.iter().filter(named).chain(all.iter().filter(own)).find_map(|p| fits(&p.at).map(|q| (q, p.at)));
        let (points, at) = place?;
        self.points = points;
        // A mirrored placement turns the triangles round.
        let cross = [1, 2, 0].map(|i| at[0][i] * at[1][(i + 1) % 3] - at[0][(i + 1) % 3] * at[1][i]);
        if (0..3).map(|k| cross[k] * at[2][k]).sum::<f64>() < 0.0 {
            self.triangles.iter_mut().for_each(|t| t.swap(0, 1));
        }
        Some(())
    }

    /// A free-form edge as the mesh's own corners along it.
    fn trace(&self, a: P2, m: P2, b: P2, z: f64, len: f64) -> Option<Vec<Seg>> {
        let on = |i: usize| (self.points[i][2] - z).abs() < 1e-5;
        let flat = |i: usize| [self.points[i][0], self.points[i][1]];
        let mut next: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for t in &self.triangles {
            for k in 0..3 {
                let (i, j, o) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
                if on(i) && on(j) && !on(o) {
                    for (p, q) in [(i, j), (j, i)] {
                        let list = next.entry(p).or_default();
                        if !list.contains(&q) {
                            list.push(q);
                        }
                    }
                }
            }
        }
        let start = *next.keys().find(|&&i| dist(flat(i), a) < EPS)?;
        for &second in &next[&start] {
            let (mut prev, mut at) = (start, second);
            let mut path = vec![a, flat(second)];
            let mut length = dist(a, flat(second));
            while dist(flat(at), b) > EPS && length < len * 1.02 {
                let Some(&n) = next[&at].iter().find(|&&n| n != prev) else { break };
                length += dist(flat(at), flat(n));
                (prev, at) = (at, n);
                path.push(flat(n));
            }
            let through_middle = path.windows(2).any(|w| point_seg(m, w[0], w[1]) < 0.2);
            if dist(flat(at), b) <= EPS && (length - len).abs() < 0.02 * len + 0.01 && through_middle {
                *path.last_mut()? = b;
                return Some(path.windows(2).map(|w| Seg { a: w[0], b: w[1], bulge: 0.0 }).collect());
            }
        }
        None
    }
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or(f64::NAN)
}
fn p3(v: &Value) -> Option<[f64; 3]> {
    let a = v.as_array()?;
    let p = [num(a.first()?), num(a.get(1)?), num(a.get(2)?)];
    p.iter().all(|c| c.is_finite()).then_some(p)
}
fn list(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn away(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt()
}
/// The distance of a point from a triangle.
fn off_triangle(p: [f64; 3], t: [[f64; 3]; 3]) -> f64 {
    let line = |a: [f64; 3], b: [f64; 3]| {
        let d = [0, 1, 2].map(|k| b[k] - a[k]);
        let t = ((0..3).map(|k| (p[k] - a[k]) * d[k]).sum::<f64>() / d.iter().map(|c| c * c).sum::<f64>().max(1e-18)).clamp(0.0, 1.0);
        away(p, [0, 1, 2].map(|k| a[k] + d[k] * t))
    };
    let edges = line(t[0], t[1]).min(line(t[1], t[2])).min(line(t[2], t[0]));
    let n = normal(&t);
    // Over the triangle, the distance is that from its plane.
    let over = (0..3).all(|k| {
        let (a, b) = (t[k], t[(k + 1) % 3]);
        let c = normal(&[a, b, p]);
        (0..3).map(|k| c[k] * n[k]).sum::<f64>() >= 0.0
    });
    if over { (0..3).map(|k| (p[k] - t[0][k]) * n[k]).sum::<f64>().abs() } else { edges }
}
/// The unit normal of a triangle; zero without an area.
fn normal(t: &[[f64; 3]; 3]) -> [f64; 3] {
    let (u, v) = ([0, 1, 2].map(|k| t[1][k] - t[0][k]), [0, 1, 2].map(|k| t[2][k] - t[0][k]));
    let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
    let l = n.iter().map(|c| c * c).sum::<f64>().sqrt();
    if l > 1e-12 { n.map(|c| c / l) } else { [0.0; 3] }
}
fn flat(p: [f64; 3]) -> P2 {
    [p[0], p[1]]
}

/// The names of the visible bodies.
pub fn visible_bodies(run: &mut Run) -> Result<Vec<String>, String> {
    let doc = run("document.inspect", json!({"timeline": false}))?;
    let shown = list(&doc["bodies"]).iter().filter(|b| b["visible"] == true);
    Ok(shown.filter_map(|b| b["name"].as_str().map(String::from)).collect())
}

/// Reads all `bodies` as parts cut from one sheet.
pub fn read(run: &mut Run, bodies: &[String], frame: Frame) -> Result<Model, String> {
    let mut all: Option<Model> = None;
    let mut placements = None;
    for body in bodies {
        let m = read_body(run, body, frame, &mut placements)?;
        all = Some(match all {
            None => m,
            Some(mut a) => {
                if (a.top - m.top).abs() > 0.01 || (a.bottom - m.bottom).abs() > 0.01 {
                    return Err(format!("\"{body}\" liegt auf einer anderen Höhe oder ist anders dick als die übrigen Körper. Gemeinsam gefräste Teile müssen aus einer Platte kommen; sonst einzeln auswählen"));
                }
                a.features.extend(m.features);
                a.undercuts.extend(m.undercuts);
                a.chamfers.extend(m.chamfers);
                a.triangles.extend(m.triangles);
                a.slabs.extend(m.slabs);
                a.issues.extend(m.issues);
                a.tolerance = a.tolerance.max(m.tolerance);
                a
            }
        });
    }
    all.ok_or_else(|| "Es gibt keinen sichtbaren Körper zum Fräsen".into())
}

/// Where the design shows the bodies of a component: the names it gives them there, or else their
/// own, and the component's axes and origin in the design.
struct Placement {
    names: Vec<(String, String)>,
    at: Place,
}

/// Three axes and the origin.
type Place = [[f64; 3]; 4];

fn placed(at: &Place, p: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|k| at[3][k] + (0..3).map(|i| at[i][k] * p[i]).sum::<f64>())
}

/// All placements of all components. A design without any may not know the command.
fn read_placements(run: &mut Run) -> Vec<Placement> {
    let Ok(said) = run("component.list", json!({"compact": true, "bodies": true})) else { return vec![] };
    let nodes = list(&said["components"]);
    let id = |v: &Value| v.as_u64().unwrap_or(0);
    // The occurrences by the component they are in: their own id, component, name and place.
    let mut within: BTreeMap<u64, Vec<(u64, usize, &str, Place)>> = BTreeMap::new();
    for (i, node) in nodes.iter().enumerate() {
        for o in list(&node["occurrences"]) {
            let mut at: Place = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.0; 3]];
            // Column by column; left out where it is none.
            for (axis, column) in at.iter_mut().zip(list(&o["transform"])) {
                *axis = p3(column).unwrap_or([f64::NAN; 3]);
            }
            within.entry(id(&o["parent"])).or_default().push((id(&o["id"]), i, o["name"].as_str().unwrap_or_default(), at));
        }
    }
    // A component's bodies have their plain names in its first placement, and those of its parents.
    let first = |mut node: usize| {
        let mut path = Vec::new();
        while let Some(o) = list(&nodes[node]["occurrences"]).first().filter(|_| path.len() < DEEPEST) {
            path.insert(0, id(&o["id"]));
            let Some(up) = nodes.iter().position(|n| id(&n["id"]) == id(&o["parent"])) else { break };
            node = up;
        }
        path
    };
    let mut out = Vec::new();
    let root: Place = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.0; 3]];
    let mut open: Vec<(u64, Vec<u64>, Vec<&str>, Place)> = vec![(0, vec![], vec![], root)];
    while let Some((inside, path, names, at)) = open.pop().filter(|_| out.len() < MOST_PLACEMENTS) {
        for (own, node, name, place) in within.get(&inside).into_iter().flatten().filter(|_| path.len() < DEEPEST) {
            let turned = |v: [f64; 3]| [0, 1, 2].map(|k| (0..3).map(|i| at[i][k] * v[i]).sum::<f64>());
            let place = [turned(place[0]), turned(place[1]), turned(place[2]), placed(&at, place[3])];
            let (path, names) = ([&path[..], &[*own]].concat(), [&names[..], &[*name]].concat());
            let plain = path == first(*node);
            let named = |b: &Value| b.as_str().map(|b| (if plain { b.to_string() } else { format!("{b} ({})", names.join("/")) }, b.to_string()));
            out.push(Placement { names: list(&nodes[*node]["bodies"]).iter().filter_map(named).collect(), at: place });
            open.push((id(&nodes[*node]["id"]), path, names, place));
        }
    }
    out
}

/// How deep components are followed into each other, and how many placements are read.
const DEEPEST: usize = 64;
const MOST_PLACEMENTS: usize = 4096;

/// The mesh in its component's own frame, its tolerance, and whether that is a component.
fn read_mesh(run: &mut Run, body: &str, placements: &mut Option<Vec<Placement>>) -> Result<(Mesh, f64, bool), String> {
    let mut last = String::new();
    let mut source = body.to_string();
    let mut k = 0;
    while let Some(&tolerance) = TOLERANCES.get(k) {
        match run("model.mesh", json!({"body": source, "tolerance": tolerance})) {
            Ok(m) => {
                let points: Vec<_> = list(&m["positions"]).iter().filter_map(p3).collect();
                let corner = |t: &Value, k: usize| t[k].as_u64().unwrap_or(u64::MAX) as usize;
                let triangles: Vec<_> = list(&m["triangles"]).iter().map(|t| [0, 1, 2].map(|k| corner(t, k))).collect();
                if points.is_empty() || triangles.iter().flatten().any(|&i| i >= points.len()) {
                    return Err(format!("\"{body}\": SolidCraft lieferte kein gültiges Netz"));
                }
                return Ok((Mesh { points, triangles }, tolerance, m["component"].as_u64().is_some_and(|c| c > 0)));
            }
            Err(e) => last = e,
        }
        if k == 0 && !last.contains("budget") {
            // `model.mesh` knows a copy only by the name of the body it is of.
            let known = placements.get_or_insert_with(|| read_placements(run)).iter().flat_map(|p| &p.names);
            let own = known.filter(|n| n.1 != body && (n.0 == body || body.contains("@occ[") && body.starts_with(&format!("{:?}@occ[", n.1)))).map(|n| n.1.clone()).next();
            if let Some(own) = own.filter(|_| source == body) {
                source = own;
                continue;
            }
        }
        k += 1;
    }
    Err(if last.contains("budget") { too_much(body) } else { format!("\"{body}\" lässt sich nicht für die Kollisionsprüfung vernetzen: {last}") })
}

/// The chord tolerances to read a mesh with: SolidCraft gives no more than 16384 triangles. From
/// `COARSE` on, `refine` has to make up for it.
const TOLERANCES: [f64; 6] = [0.01, 0.03, 0.08, 0.15, 0.5, 2.0];
const COARSE: f64 = 0.1;

fn too_much(body: &str) -> String {
    format!("\"{body}\" hat zu viele Rundungen: SolidCraft gibt höchstens 16384 Dreiecke heraus, für ein so grobes Netz ist die Kollisionsprüfung zu ungenau. Bitte im Modell Bohrungen oder Verrundungen unterdrücken, die nicht gefräst werden, oder das Teil in mehrere Körper teilen")
}

/// An upright cylinder or cone: its axis, its radius at height 0 and how that grows with the
/// height, the area of its faces, and into how many facets it is divided.
struct Round {
    c: P2,
    r: f64,
    k: f64,
    area: f64,
    n: usize,
}

/// How far `refine` lets its chords leave a curve.
const SAGITTA: f64 = 0.02;

impl Round {
    fn radius(&self, z: f64) -> f64 {
        self.r + self.k * z
    }
    fn on(&self, p: [f64; 3]) -> bool {
        (dist(flat(p), self.c) - self.radius(p[2])).abs() < 2e-5
    }
    /// The point at a division, at height `z`.
    fn at(&self, i: i64, z: f64) -> [f64; 3] {
        let (y, x) = (i.rem_euclid(self.n as i64) as f64 / self.n as f64 * TAU).sin_cos();
        [self.c[0] + self.radius(z) * x, self.c[1] + self.radius(z) * y, z]
    }
    /// The angle of a point, in divisions, near a division on it.
    fn angle(&self, p: [f64; 3]) -> f64 {
        let v = sub(flat(p), self.c);
        let a = v[1].atan2(v[0]) / TAU * self.n as f64;
        if (a - a.round()).abs() < 1e-5 { a.round() } else { a }
    }
    /// The division points strictly between two points, the shorter way around, at their heights.
    fn between(&self, p: [f64; 3], q: [f64; 3]) -> Option<Vec<[f64; 3]>> {
        let n = self.n as f64;
        let a = self.angle(p);
        let d = (self.angle(q) - a + n / 2.0).rem_euclid(n) - n / 2.0;
        if d.abs() > 0.499 * n {
            return None;
        }
        // Straight up the wall, or up a cone.
        if d.abs() < 1e-9 {
            return Some(vec![]);
        }
        let z = |i: i64| p[2] + (q[2] - p[2]) * (i as f64 - a) / d;
        let (first, last) = if d > 0.0 { ((a + 1e-6).floor() as i64 + 1, (a + d - 1e-6).ceil() as i64 - 1) } else { ((a - 1e-6).ceil() as i64 - 1, (a + d + 1e-6).floor() as i64 + 1) };
        let steps = ((last - first) * d.signum() as i64 + 1).max(0);
        Some((0..steps).map(|k| first + k * d.signum() as i64).map(|i| self.at(i, z(i))).collect())
    }
    /// A facet as many. Points on an edge do not depend on the facet, so neighbours still meet.
    fn split(&self, t: [[f64; 3]; 3]) -> Option<Vec<[[f64; 3]; 3]>> {
        // Around the tip of a drill point.
        if let Some(k) = (0..3).find(|k| dist(flat(t[*k]), self.c) < 1e-6) {
            let (tip, a, b) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
            let rim: Vec<_> = std::iter::once(a).chain(self.between(a, b)?).chain([b]).collect();
            return Some(rim.windows(2).map(|w| [tip, w[0], w[1]]).collect());
        }
        let n = self.n as f64;
        let first = self.angle(t[0]);
        let near = |p: [f64; 3]| first + (self.angle(p) - first + n / 2.0).rem_euclid(n) - n / 2.0;
        let mut rim: Vec<(f64, [f64; 3])> = Vec::new();
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            rim.push((near(a), a));
            // From the same end either way.
            let turned = (a[2], a[0], a[1]) > (b[2], b[0], b[1]);
            let mut way = if turned { self.between(b, a)? } else { self.between(a, b)? };
            if turned {
                way.reverse();
            }
            rim.extend(way.into_iter().map(|p| (near(p), p)));
        }
        let (lo, hi) = rim.iter().fold((f64::MAX, f64::MIN), |m, p| (m.0.min(p.0), m.1.max(p.0)));
        if hi - lo > 0.499 * n {
            return None;
        }
        // One strip for each division: what is left of the rim there is convex.
        let mut out = Vec::new();
        for i in (lo + 1e-6).floor() as i64..=(hi - 1e-6).floor() as i64 {
            let strip: Vec<[f64; 3]> = rim.iter().filter(|p| p.0 > i as f64 - 1e-6 && p.0 < i as f64 + 1.0 + 1e-6).map(|p| p.1).collect();
            out.extend((2..strip.len()).map(|k| [strip[0], strip[k - 1], strip[k]]));
        }
        Some(out)
    }
}

/// Follows upright round walls, bevels around them and the flat faces beside them more finely than
/// the few chords of a coarse mesh do, from the exact faces and edges. Returns how far the mesh is
/// off then: what is round in another way stays as it is. `None` when that does not work out.
fn refine(mesh: &mut Mesh, faces: &[Value], edges: &[Edge], frame: Frame, tolerance: f64) -> Option<f64> {
    let mut rounds: Vec<Round> = Vec::new();
    // Flat faces square to the spindle by height and whether they look up; others by their plane.
    let mut levels: Vec<(f64, bool, f64)> = Vec::new();
    let mut planes: Vec<([f64; 3], f64, f64)> = Vec::new();
    let point = |v: &Value| p3(v).map(|p| frame.map(p));
    for f in faces {
        let area = num(&f["area"]);
        if let Some(n) = point(&f["plane_normal"]) {
            let p = point(&f["point"]).or_else(|| point(&f["centroid"]))?;
            let d = (0..3).map(|k| n[k] * p[k]).sum::<f64>();
            if n[2].abs() > 1.0 - 1e-7 {
                match levels.iter_mut().find(|l| (l.0 - p[2]).abs() < EPS && l.1 == (n[2] > 0.0)) {
                    Some(l) => l.2 += area,
                    None => levels.push((p[2], n[2] > 0.0, area)),
                }
            } else {
                match planes.iter_mut().find(|q| away(q.0, n) < 1e-6 && (q.1 - d).abs() < 1e-5) {
                    Some(q) => q.2 += area,
                    None => planes.push((n, d, area)),
                }
            }
            continue;
        }
        let round = if point(&f["cylinder"]["axis"]).is_some_and(|a| a[2].abs() > 1.0 - 1e-7) {
            (flat(point(&f["cylinder"]["origin"])?), num(&f["cylinder"]["radius"]), 0.0)
        } else if let Some(a) = point(&f["cone"]["axis"]).filter(|a| a[2].abs() > 1.0 - 1e-7) {
            // It opens from its apex along its axis.
            let (tip, k) = (point(&f["cone"]["apex"])?, num(&f["cone"]["half_angle_deg"]).to_radians().tan() * a[2].signum());
            (flat(tip), -k * tip[2], k)
        } else {
            continue;
        };
        let near = |q: &&mut Round| dist(q.c, round.0) < 1e-5 && (q.r - round.1).abs() < 1e-5 && (q.k - round.2).abs() < 1e-7;
        match rounds.iter_mut().find(near) {
            Some(q) => q.area += area,
            None => rounds.push(Round { c: round.0, r: round.1, k: round.2, area, n: 0 }),
        }
    }
    let points = std::mem::take(&mut mesh.points);
    let all: Vec<[[f64; 3]; 3]> = mesh.triangles.iter().map(|t| t.map(|i| points[i])).collect();
    // Which triangles lie on which round face, and how wide that gets.
    let level = |t: &[[f64; 3]; 3]| (t[0][2] - t[1][2]).abs().max((t[0][2] - t[2][2]).abs()) < 1e-6;
    let mut mine: Vec<Vec<usize>> = rounds.iter().map(|_| Vec::new()).collect();
    let mut out: Vec<[[f64; 3]; 3]> = Vec::new();
    let mut flats: Vec<Vec<usize>> = levels.iter().map(|_| Vec::new()).collect();
    let mut plain = vec![0.0; planes.len()];
    let size = |t: &[[f64; 3]; 3]| {
        let (u, v) = ([0, 1, 2].map(|k| t[1][k] - t[0][k]), [0, 1, 2].map(|k| t[2][k] - t[0][k]));
        let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        n.iter().map(|c| c * c).sum::<f64>().sqrt() / 2.0
    };
    let mut off = SAGITTA;
    for (i, t) in all.iter().enumerate() {
        let n = normal(t);
        if n == [0.0; 3] {
            continue;
        }
        if level(t) {
            let l = levels.iter().position(|l| (l.0 - t[0][2]).abs() < EPS && l.1 == (n[2] > 0.0))?;
            flats[l].push(i);
        } else if let Some(k) = planes.iter().position(|p| away(p.0, n) < 1e-5 && t.iter().all(|q| ((0..3).map(|k| p.0[k] * q[k]).sum::<f64>() - p.1).abs() < 1e-5)) {
            plain[k] += size(t);
            out.push(*t);
        } else if let Some(k) = rounds.iter().position(|r| t.iter().all(|p| r.on(*p))) {
            mine[k].push(i);
        } else {
            off = off.max(bulge(t, faces, frame).unwrap_or(tolerance));
            out.push(*t);
        }
    }
    let same = |got: f64, want: f64, slack: f64| (got - want).abs() < slack + 1e-4 * want + 1e-3;
    // The flat end of a hole in a side is a circle with few corners in the mesh. How far those are
    // from the hole's wall is in `off`.
    if !planes.iter().zip(&plain).all(|(p, got)| same(*got, p.2, (0.12 * p.2).min(0.02 * p.2 + 60.0))) {
        return None;
    }
    for (round, mine) in rounds.iter_mut().zip(&mine) {
        // Where something else than an upright wall or a flat face joins, the two would come apart.
        let mut leaning: BTreeMap<(usize, usize), usize> = BTreeMap::new();
        for t in mine.iter().map(|i| mesh.triangles[*i]) {
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                let (p, q) = (points[a], points[b]);
                if (p[2] - q[2]).abs() > 1e-6 && dist(flat(p), flat(q)) > (p[2] - q[2]).abs() * round.k.abs() + 1e-6 {
                    *leaning.entry((a.min(b), a.max(b))).or_default() += 1;
                }
            }
        }
        if leaning.values().any(|n| *n != 2) {
            return None;
        }
        let widest = mine.iter().flat_map(|i| all[*i]).map(|p| round.radius(p[2])).fold(0.0, f64::max);
        let half = (1.0 - (SAGITTA / widest.max(SAGITTA)).min(0.5)).acos();
        // A multiple of eight, so that the ends of an axis' quarters are divisions.
        round.n = ((PI / half / 8.0).ceil() as usize).clamp(1, 512) * 8;
        let first = out.len();
        for i in mine {
            out.extend(round.split(all[*i])?);
        }
        if !same(out[first..].iter().map(size).sum(), round.area, 0.02 * round.area) {
            return None;
        }
    }
    for (l, flats) in levels.iter().zip(flats) {
        let first = out.len();
        let slack = flat_area(l.0, &flats, &mesh.triangles, &all, edges, &rounds, &mut out)?;
        if !same(out[first..].iter().map(size).sum(), l.2, slack) {
            return None;
        }
    }
    let mut index: HashMap<[u64; 3], usize> = HashMap::new();
    mesh.triangles.clear();
    for t in out {
        let t = t.map(|p| *index.entry(p.map(|c| (c + 0.0).to_bits())).or_insert_with(|| {
            mesh.points.push(p);
            mesh.points.len() - 1
        }));
        mesh.triangles.push(t);
    }
    // Every cross-section still has to close.
    let mut heights: Vec<f64> = mesh.points.iter().map(|p| p[2]).collect();
    heights.sort_by(f64::total_cmp);
    heights.dedup_by(|a, b| *a - *b < 0.01);
    let whole: Vec<[[f64; 3]; 3]> = mesh.triangles.iter().map(|t| t.map(|i| mesh.points[i])).collect();
    let few = heights.len().div_ceil(12);
    let closed = |w: &[f64]| section(&whole, (w[0] + w[1]) / 2.0).is_ok();
    heights.windows(2).step_by(few).all(closed).then_some(off)
}

/// How far a triangle of the mesh is off the face it lies on, when that is a cylinder, a cone, a
/// ball or a ring.
fn bulge(t: &[[f64; 3]; 3], faces: &[Value], frame: Frame) -> Option<f64> {
    let point = |v: &Value| p3(v).map(|p| frame.map(p));
    // Along the axis from a point on it, and off it.
    let split = |p: [f64; 3], o: [f64; 3], a: [f64; 3]| {
        let v = [0, 1, 2].map(|k| p[k] - o[k]);
        let h = (0..3).map(|k| v[k] * a[k]).sum::<f64>();
        (h, (v.iter().map(|c| c * c).sum::<f64>() - h * h).max(0.0).sqrt())
    };
    let gap = |f: &Value, p: [f64; 3]| -> Option<f64> {
        if let Some(a) = point(&f["cylinder"]["axis"]) {
            Some((split(p, point(&f["cylinder"]["origin"])?, a).1 - num(&f["cylinder"]["radius"])).abs())
        } else if let Some(c) = point(&f["sphere"]["center"]) {
            Some((away(p, c) - num(&f["sphere"]["radius"])).abs())
        } else if let Some(a) = point(&f["cone"]["axis"]) {
            let (h, r) = split(p, point(&f["cone"]["apex"])?, a);
            let (s, c) = num(&f["cone"]["half_angle_deg"]).to_radians().sin_cos();
            Some((r * c - h * s).abs())
        } else if let Some(a) = point(&f["torus"]["axis"]) {
            let (h, r) = split(p, point(&f["torus"]["center"])?, a);
            Some(((r - num(&f["torus"]["major"])).hypot(h) - num(&f["torus"]["minor"])).abs())
        } else {
            None
        }
    };
    let mean = |w: [f64; 3]| [0, 1, 2].map(|k| (0..3).map(|i| w[i] * t[i][k]).sum::<f64>());
    let between = [[0.5, 0.5, 0.0], [0.0, 0.5, 0.5], [0.5, 0.0, 0.5], [1.0 / 3.0; 3]].map(mean);
    let on = |f: &&Value| t.iter().all(|p| gap(f, *p).is_some_and(|g| g < 1e-4));
    let worst = |f: &Value| between.iter().filter_map(|p| gap(f, *p)).fold(0.0, f64::max);
    faces.iter().filter(on).map(worst).max_by(f64::total_cmp)
}

/// Puts the triangles of the flat faces at height `z` into `out`, with true arcs instead of their
/// chords. Returns how much the area may still be off, or `None` where another edge is between a
/// chord and its arc.
fn flat_area(z: f64, flats: &[usize], index: &[[usize; 3]], all: &[[[f64; 3]; 3]], edges: &[Edge], rounds: &[Round], out: &mut Vec<[[f64; 3]; 3]>) -> Option<f64> {
    let arcs: Vec<(P2, f64, Loop)> = edges.iter().filter(|e| (e.3 - z).abs() < EPS).filter_map(|e| edge_segs(e.0, e.1, e.2, e.4)).filter(|s| s[0].is_arc()).map(|s| (s[0].center(), s[0].radius(), Loop(s))).collect();
    let straight: Vec<Seg> = edges.iter().filter(|e| (e.3 - z).abs() < EPS).filter_map(|e| edge_segs(e.0, e.1, e.2, e.4)).filter(|s| s.len() == 1 && !s[0].is_arc()).map(|s| s[0]).collect();
    let marks: Vec<P2> = edges.iter().filter(|e| (e.3 - z).abs() < EPS).filter_map(|e| edge_segs(e.0, e.1, e.2, e.4)).flatten().flat_map(|s| {
        let n = if s.is_arc() { 16 } else { (s.len() as usize).clamp(4, 64) };
        (0..=n).map(move |k| s.at(k as f64 / n as f64))
    }).collect();
    // All counter-clockwise as seen from above, with the group of joined triangles each is in.
    let mut group: Vec<usize> = (0..flats.len()).collect();
    fn root(g: &mut [usize], mut i: usize) -> usize {
        while g[i] != i {
            g[i] = g[g[i]];
            i = g[i];
        }
        i
    }
    let mut borders: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    let mut spot: HashMap<usize, P2> = HashMap::new();
    for (n, i) in flats.iter().enumerate() {
        let t = index[*i];
        (0..3).for_each(|k| { spot.insert(t[k], flat(all[*i][k])); });
        let t = if normal(&all[*i])[2] > 0.0 { t } else { [t[0], t[2], t[1]] };
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            if let Some(o) = borders.remove(&(b, a)) {
                let (p, q) = (root(&mut group, o), root(&mut group, n));
                group[p] = q;
            } else {
                borders.insert((a, b), n);
            }
        }
    }
    let cross = |a: P2, b: P2, p: P2| (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
    let (mut less, mut more): (Vec<(usize, Vec<P2>)>, Vec<Vec<P2>>) = (Vec::new(), Vec::new());
    let span = |p: &[P2]| p.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |m, p| [m[0].min(p[0]), m[1].min(p[1]), m[2].max(p[0]), m[3].max(p[1])]);
    let mut slack = 0.0;
    for ((i, j), n) in &borders {
        let (a, b) = (spot[i], spot[j]);
        let m = add(a, sub(b, a), 0.5);
        // An edge that is straight in the part, as where a round recess is open to the side.
        if straight.iter().any(|s| point_seg(a, s.a, s.b) < 1e-4 && point_seg(b, s.a, s.b) < 1e-4) {
            continue;
        }
        let on = |k: &&(P2, f64, Loop)| {
            let d = sub(m, k.0);
            let l = d[0].hypot(d[1]);
            (dist(a, k.0) - k.1).abs() < 2e-5 && (dist(b, k.0) - k.1).abs() < 2e-5 && l > 1e-3 * k.1 && k.2.nearest(add(k.0, d, k.1 / l)).0 < 1e-4
        };
        let Some((c, r, _)) = arcs.iter().find(on) else {
            // A chord through the middle has two arcs.
            if arcs.iter().any(|k| dist(m, k.0) < 1e-3 * k.1 && (dist(a, k.0) - k.1).abs() < 2e-5) {
                return None;
            }
            continue;
        };
        // The same points as on the wall.
        let whole = Round { c: *c, r: *r, k: 0.0, area: 0.0, n: 0 };
        let n_of = rounds.iter().filter(|q| dist(q.c, *c) < 1e-4 && (q.radius(z) - r).abs() < 1e-4).map(|q| q.n).max();
        let whole = Round { n: n_of.unwrap_or(((PI / (1.0 - (SAGITTA / r).min(0.5)).acos() / 8.0).ceil() as usize).clamp(1, 512) * 8), ..whole };
        let arc: Vec<P2> = whole.between([a[0], a[1], z], [b[0], b[1], z])?.into_iter().map(flat).collect();
        slack += SAGITTA * dist(a, b) * 1.6;
        if arc.is_empty() {
            continue;
        }
        let mut lens = vec![a];
        lens.extend(&arc);
        lens.push(b);
        let hollow = cross(a, b, *c) < 0.0;
        if hollow {
            lens.reverse();
        }
        let b4 = span(&lens);
        let within = |p: &P2| p[0] > b4[0] && p[0] < b4[2] && p[1] > b4[1] && p[1] < b4[3] && (0..lens.len()).all(|k| {
            let (u, v) = (lens[k], lens[(k + 1) % lens.len()]);
            cross(u, v, *p) > 1e-3 * dist(u, v)
        });
        if marks.iter().any(within) {
            return None;
        }
        if hollow {
            less.push((root(&mut group, *n), lens));
        } else {
            more.push(lens);
        }
    }
    let height = |p: P2| [p[0], p[1], z];
    let up = flats.first().is_none_or(|i| normal(&all[*i])[2] > 0.0);
    let mut give = |t: [P2; 3]| {
        let t = t.map(height);
        out.push(if up { t } else { [t[0], t[2], t[1]] });
    };
    for lens in more {
        (2..lens.len()).for_each(|k| give([lens[0], lens[k - 1], lens[k]]));
    }
    let mut holes: HashMap<usize, Vec<([f64; 4], Vec<P2>)>> = HashMap::new();
    less.into_iter().for_each(|(g, l)| holes.entry(g).or_default().push((span(&l), l)));
    for (n, i) in flats.iter().enumerate() {
        let t = all[*i];
        let mut parts = vec![if up { t.map(flat).to_vec() } else { vec![flat(t[0]), flat(t[2]), flat(t[1])] }];
        let (g, b) = (root(&mut group, n), span(&parts[0]));
        for (_, lens) in holes.get(&g).into_iter().flatten().filter(|(o, _)| o[0] < b[2] && o[2] > b[0] && o[1] < b[3] && o[3] > b[1]) {
            parts = parts.into_iter().flat_map(|p| without(p, lens)).collect();
        }
        parts.iter().for_each(|p| (2..p.len()).for_each(|k| give([p[0], p[k - 1], p[k]])));
    }
    Some(slack)
}

/// A pocket's floor as an undercut, and what of it is free above, when a cutter that is widest at its
/// end can get under all that hangs over it.
fn undercut(f: &Feature, all: &[[[f64; 3]; 3]], part: &Part, known: &[Seg], tolerance: f64) -> Option<(Undercut, Vec<Feature>)> {
    /// How far a cutter may have to reach under something, in mm.
    const MOST: f64 = 40.0;
    const LEANS: f64 = 1.0;
    let z = f.to;
    let covered = |p: P2| part.height(p, 1e-3, Shape::Flat, z) > z + 0.02;
    let borders: Vec<Loop> = std::iter::once(f.contour.clone()).chain(f.islands.iter().map(Loop::reversed)).collect();
    let inward = |s: &Seg, t: f64, by: f64| {
        let v = s.tangent(t);
        add(s.at(t), [-v[1], v[0]], by)
    };
    let places = [0.1, 0.5, 0.9];
    let start = 0.05 + tolerance;
    if !borders.iter().flat_map(|l| &l.0).any(|s| places.iter().any(|t| covered(inward(s, *t, start)))) {
        return None;
    }
    let b = f.contour.bbox();
    let near = |t: &&[[f64; 3]; 3]| (0..2).all(|k| t.iter().any(|p| p[k] > b[k] - 0.1) && t.iter().any(|p| p[k] < b[k + 2] + 0.1));
    let down: Vec<&[[f64; 3]; 3]> = all.iter().filter(near).filter(|t| t.iter().any(|p| p[2] > z + 0.02) && normal(t)[2] < -0.01).collect();
    // The height of what faces down over `p`.
    let ceiling = |p: P2| {
        let over = down.iter().filter(|t| (0..3).fold(false, |i, k| i ^ crosses(flat(t[k]), flat(t[(k + 1) % 3]), p)));
        over.map(|t| {
            let n = normal(t);
            t[0][2] - (n[0] * (p[0] - t[0][0]) + n[1] * (p[1] - t[0][1])) / n[2]
        }).filter(|h| *h > z + 1e-3).min_by(f64::total_cmp)
    };
    // The wall that leans over the floor from a place on its border: its upper edge and its angle.
    let leaning = |p: P2| -> Option<(f64, f64)> {
        let foot = down.iter().find(|t| (0..3).any(|k| {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            (a[2] - z).abs() < EPS && (b[2] - z).abs() < EPS && point_seg(p, flat(a), flat(b)) < 0.01 + tolerance
        }))?;
        let n = normal(foot);
        // The same flat face, from triangle to triangle.
        let mut corners: Vec<[f64; 3]> = foot.to_vec();
        loop {
            let had = corners.len();
            for t in down.iter().filter(|t| (0..3).all(|k| (normal(t)[k] - n[k]).abs() < 1e-4)) {
                if t.iter().any(|p| corners.contains(p)) {
                    corners.extend(t.iter().filter(|p| !corners.contains(p)).copied().collect::<Vec<_>>());
                }
            }
            if corners.len() == had {
                break;
            }
        }
        Some((corners.iter().map(|p| p[2]).fold(z, f64::max), (-n[2]).clamp(0.0, 1.0).asin().to_degrees()))
    };
    // What hangs over one place of the border. `None` where no cutter gets under it.
    let hangs = |s: &Seg, t: f64| -> Option<Side> {
        let (high, angle) = leaning(s.at(t)).filter(|l| l.1 > LEANS).or_else(|| ceiling(inward(s, t, start)).map(|h| (h, 0.0)))?;
        let free = (1..).map(|k| start + 0.1 * k as f64).take_while(|d| *d < MOST).find(|d| !covered(inward(s, t, *d)))?;
        let (mut lo, mut hi) = (free - 0.1, free);
        for _ in 0..12 {
            let m = (lo + hi) / 2.0;
            if covered(inward(s, t, m)) { lo = m } else { hi = m }
        }
        if angle > 0.0 && ((high - z) * angle.to_radians().tan() - hi).abs() > 0.05 + 2.0 * tolerance {
            return None;
        }
        // A ceiling has to be level.
        if angle == 0.0 && ![0.3, 0.6, 0.95].iter().all(|k| ceiling(inward(s, t, hi * k)).is_some_and(|h| (h - high).abs() < 0.02)) {
            return None;
        }
        Some(Side { open: false, deep: hi, high, angle })
    };
    let side = |s: &Seg, open: bool| -> Option<Side> {
        // Near its ends a wall lies under what hangs over its neighbours.
        if open || !covered(inward(s, 0.5, start)) {
            return Some(Side { open, deep: 0.0, high: f64::MAX, angle: 0.0 });
        }
        let all = places.iter().filter(|t| covered(inward(s, **t, start))).filter_map(|t| hangs(s, *t));
        Some(all.fold(hangs(s, 0.5)?, |a, b| Side { open, deep: a.deep.max(b.deep), high: a.high.min(b.high), angle: a.angle.max(b.angle) }))
    };
    let mut sides: Vec<Vec<Side>> = Vec::new();
    for (i, l) in borders.iter().enumerate() {
        sides.push(l.0.iter().enumerate().map(|(k, s)| side(s, i == 0 && f.open[k])).collect::<Option<_>>()?);
    }
    let u = Undercut { borders, sides, to: z };
    let inside = |p: P2| u.contains(p);
    // What is free above: the floor's triangles without all that lies over them.
    let middle = |t: &[[f64; 3]; 3]| [0, 1].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
    let floor: Vec<Vec<P2>> = all.iter().filter(|t| t.iter().all(|p| (p[2] - z).abs() < EPS) && seen_from_above(t) && inside(middle(t))).map(|t| t.map(flat).to_vec()).collect();
    let over: Vec<Vec<P2>> = all.iter().filter(near).filter(|t| t.iter().any(|p| p[2] > z + 0.02) && seen_from_above(t)).map(|t| t.map(flat).to_vec()).collect();
    if floor.is_empty() || floor.len() * over.len() > 4_000_000 {
        return None;
    }
    let mut pieces: Vec<[P2; 3]> = Vec::new();
    for t in floor {
        let mut left = vec![t];
        for hole in &over {
            left = left.into_iter().flat_map(|p| without(p, hole)).collect();
        }
        pieces.extend(left.iter().flat_map(|p| (2..p.len()).map(|k| [p[0], p[k - 1], p[k]])));
    }
    let (free, _) = shadow(&pieces)?;
    let mut out: Vec<Feature> = Vec::new();
    for l in free.iter().filter(|l| l.area() > 0.5) {
        let contour = follow(&l.reversed(), known, tolerance).reversed();
        // Beside it is the part, or something over the floor.
        let wall = |s: &Seg| {
            let p = inward(s, 0.5, -start);
            covered(p)
        };
        let open = contour.0.iter().map(|s| !wall(s)).collect();
        out.push(Feature { kind: Kind::Pocket, open, islands: vec![], from: f.from, to: z, contour });
    }
    for l in free.iter().filter(|l| l.area() < 0.0) {
        let owner = out.iter_mut().filter(|f| f.contour.contains(l.0[0].a)).min_by(|a, b| a.contour.area().total_cmp(&b.contour.area()));
        if let Some(f) = owner {
            f.islands.push(follow(&l.reversed(), known, tolerance));
        }
    }
    (!out.is_empty()).then_some((u, out))
}

/// A convex area without another, in convex pieces.
fn without(area: Vec<P2>, hole: &[P2]) -> Vec<Vec<P2>> {
    let span = |p: &[P2], k: usize| p.iter().fold((f64::MAX, f64::MIN), |m, p| (m.0.min(p[k]), m.1.max(p[k])));
    let apart = |k: usize| {
        let (a, b) = (span(&area, k), span(hole, k));
        a.1 <= b.0 + 1e-9 || b.1 <= a.0 + 1e-9
    };
    if apart(0) || apart(1) {
        return vec![area];
    }
    // Both sides of a line.
    let cut = |p: &[P2], a: P2, b: P2| {
        let l = dist(a, b);
        let side = |q: P2| {
            let s = ((b[0] - a[0]) * (q[1] - a[1]) - (b[1] - a[1]) * (q[0] - a[0])) / l;
            if s.abs() < 1e-7 { 0.0 } else { s }
        };
        let (mut left, mut right) = (Vec::new(), Vec::new());
        for i in 0..p.len() {
            let (u, v) = (p[i], p[(i + 1) % p.len()]);
            let (s, t) = (side(u), side(v));
            if s >= 0.0 {
                left.push(u);
            }
            if s <= 0.0 {
                right.push(u);
            }
            if s * t < 0.0 {
                let m = add(u, sub(v, u), s / (s - t));
                left.push(m);
                right.push(m);
            }
        }
        let real = |p: &Vec<P2>| p.len() > 2 && (2..p.len()).map(|k| (p[k - 1][0] - p[0][0]) * (p[k][1] - p[0][1]) - (p[k - 1][1] - p[0][1]) * (p[k][0] - p[0][0])).sum::<f64>() > 1e-10;
        (Some(left).filter(real), Some(right).filter(real))
    };
    let (mut out, mut rest) = (Vec::new(), area.clone());
    for k in 0..hole.len() {
        let (left, right) = cut(&rest, hole[k], hole[(k + 1) % hole.len()]);
        out.extend(right);
        let Some(left) = left else { return vec![area] };
        rest = left;
    }
    out
}

/// A flat edge of the body: start, middle, end, height, length.
struct Edge(P2, P2, P2, f64, f64, String);

fn read_body(run: &mut Run, body: &str, frame: Frame, placements: &mut Option<Vec<Placement>>) -> Result<Model, String> {
    let (mut mesh, mut tolerance, component) = read_mesh(run, body, placements)?;
    let faces = run("model.faces", json!({"body": body}))?;
    let edges = run("model.edges", json!({"body": body}))?;
    let holes = run("inspect.holes", json!({"body": body})).unwrap_or(Value::Null);
    if component {
        // `model.mesh` answers in the component's own frame, the others in the design's.
        let all = placements.get_or_insert_with(|| read_placements(run));
        mesh.place(all, body, list(&edges["edges"]), list(&faces["faces"])).ok_or_else(|| format!("\"{body}\" liegt in einer Komponente, deren Lage sich nicht sicher lesen lässt: Netz und Kanten passen nicht aufeinander. Bitte die Komponente einzeln öffnen und dort fräsen"))?;
    }
    mesh.points.iter_mut().for_each(|p| *p = frame.map(*p));
    let mut issues: Vec<String> = Vec::new();
    let mut issue = |text: String| {
        let text = format!("{body}: {text}");
        if !issues.contains(&text) {
            issues.push(text);
        }
    };

    // Levels: the heights of the flat faces square to the spindle.
    let (mut up, mut down) = (Vec::new(), Vec::new());
    // Faces that may run smoothly into a floor.
    let mut curved: Vec<String> = Vec::new();
    // Slopes: the face's name, and its angle to the spindle.
    let mut slopes: Vec<(String, f64)> = Vec::new();
    let upright = |v: &Value| p3(v).map(|a| frame.map(a)).is_some_and(|a| a[2].abs() > 1.0 - 1e-7);
    for f in list(&faces["faces"]) {
        let name = f["name"].as_str().unwrap_or_default().to_string();
        if f["surface_type"] != "plane" && !upright(&f["cylinder"]["axis"]) && !upright(&f["cone"]["axis"]) {
            curved.push(name.clone());
        }
        if let Some(n) = p3(&f["plane_normal"]).map(|n| frame.map(n)) {
            let at = p3(&f["point"]).or_else(|| p3(&f["centroid"])).map(|p| frame.map(p)[2]);
            match at {
                Some(z) if n[2] > 1.0 - 1e-7 => up.push(z),
                Some(z) if n[2] < -1.0 + 1e-7 => down.push(z),
                _ if n[2] > 1e-4 => slopes.push((name, n[2].min(1.0).asin().to_degrees())),
                _ => {}
            }
        } else if f["surface_type"] == "cone" && upright(&f["cone"]["axis"]) {
            slopes.push((name, num(&f["cone"]["half_angle_deg"])));
        }
    }
    let mut mesh_box = ([f64::MAX; 3], [f64::MIN; 3]);
    for p in &mesh.points {
        for k in 0..3 {
            mesh_box.0[k] = mesh_box.0[k].min(p[k]);
            mesh_box.1[k] = mesh_box.1[k].max(p[k]);
        }
    }
    let (bottom, top) = (mesh_box.0[2], mesh_box.1[2]);
    if top - bottom < 0.01 {
        return Err(format!("\"{body}\" hat in Fräsrichtung keine Dicke"));
    }
    let mut flat_edges = Vec::new();
    let mut in_frame = true;
    // All edges that are exactly known as seen from above.
    let mut known: Vec<Seg> = Vec::new();
    for e in list(&edges["edges"]) {
        let (Some(a), Some(m), Some(b)) = (p3(&e["start"]), p3(&e["mid"]), p3(&e["end"])) else { continue };
        let (a, m, b) = (frame.map(a), frame.map(m), frame.map(b));
        for p in [a, m, b] {
            in_frame &= (0..3).all(|k| p[k] > mesh_box.0[k] - 0.1 && p[k] < mesh_box.1[k] + 0.1);
        }
        if (a[2] - b[2]).abs() < EPS && (a[2] - m[2]).abs() < EPS {
            flat_edges.push(Edge(flat(a), flat(m), flat(b), a[2], num(&e["length"]), e["name"].as_str().unwrap_or_default().to_string()));
            known.extend(edge_segs(flat(a), flat(m), flat(b), num(&e["length"])).unwrap_or_default());
        } else if dist(flat(a), flat(b)) > EPS && (dist(flat(a), flat(b)).hypot(a[2] - b[2]) - num(&e["length"])).abs() < 1e-6 {
            known.push(Seg { a: flat(a), b: flat(b), bulge: 0.0 });
        }
    }
    if !in_frame {
        return Err(format!("\"{body}\": Netz und Kanten liegen nicht am selben Ort. Bitte den Körper einzeln öffnen und dort fräsen"));
    }
    let curved_top = |mesh: &Mesh| !curved.is_empty() && mesh.triangles.iter().any(|t| {
        let t = t.map(|i| mesh.points[i]);
        seen_from_above(&t) && (t[0][2] - t[1][2]).abs().max((t[0][2] - t[2][2]).abs()) > 1e-4
    });
    if tolerance > COARSE {
        tolerance = refine(&mut mesh, list(&faces["faces"]), &flat_edges, frame, tolerance).filter(|t| *t <= COARSE).ok_or_else(|| too_much(body))?;
    }
    if tolerance > 0.03 && curved_top(&mesh) {
        issue(format!("das Modell hat so viele Rundungen, dass gewölbte Flächen nur auf {tolerance:.2} mm genau gelesen werden"));
    }
    let mut levels: Vec<f64> = up.iter().chain(&down).copied().collect();
    // A domed top or bottom has no flat face there.
    for end in [bottom, top] {
        if !levels.iter().any(|l| (l - end).abs() < 0.02) {
            levels.push(end);
        }
    }
    levels.sort_by(f64::total_cmp);
    levels.dedup_by(|a, b| (*a - *b).abs() < EPS);
    let slab = |w: &[f64]| Slab { lo: w[0], hi: w[1], edges: mesh.slice((w[0] + w[1]) / 2.0) };
    let slabs: Vec<Slab> = levels.windows(2).map(slab).collect();
    // The part as the spindle sees it: its largest outline, and what goes through it everywhere.
    let seen = mesh.triangles.iter().map(|t| t.map(|i| mesh.points[i])).filter(seen_from_above).map(|t| t.map(flat));
    let mut seen: Option<Vec<(Loop, bool)>> = shadow(&seen.collect::<Vec<_>>()).map(|(all, _)| all.into_iter().map(|l| (l, false)).collect());

    let probe = (3.0 * tolerance).max(0.05);
    // A point to the left of a segment, or with a negative distance to the right.
    let beside = |s: &Seg, by: f64| {
        let t = s.tangent(0.5);
        add(s.at(0.5), [-t[1], t[0]], by)
    };
    // Whether each slab, from below, has material there, in the middle of its height.
    let column = |p: P2| slabs.iter().map(|s| s.solid(p)).collect::<Vec<_>>();

    let mut features: Vec<Feature> = Vec::new();
    let mut undercuts: Vec<Undercut> = Vec::new();
    // Only built where something faces down over a floor.
    let facing_down = mesh.triangles.iter().any(|t| {
        let t = t.map(|i| mesh.points[i]);
        normal(&t)[2] < -0.02 && t.iter().any(|p| p[2] > bottom + 0.02)
    });
    let solid: Option<(Vec<[[f64; 3]; 3]>, Part)> = facing_down.then(|| {
        let all: Vec<_> = mesh.triangles.iter().map(|t| t.map(|i| mesh.points[i])).collect();
        let part = Part::new(all.iter().copied());
        (all, part)
    });
    // Where deeper features enter a floor: (height, loop).
    let mut rims: Vec<(f64, Loop)> = Vec::new();
    for (l, &z) in levels.iter().enumerate().take(levels.len() - 1) {
        // Just above and just below the level: further away a chamfer or a rounding may have moved
        // the walls.
        let close = |s: &Slab| 0.02_f64.min((s.hi - s.lo) / 2.0);
        let above = Slab { lo: z, hi: z, edges: mesh.slice(z + close(&slabs[l])) };
        let below = l.checked_sub(1).map(|k| Slab { lo: z, hi: z, edges: mesh.slice(z - close(&slabs[k])) });
        let near = |p: P2| (above.solid(p), below.as_ref().is_some_and(|b| b.solid(p)));
        // How far from the edge its two sides differ. A rounding rises slowly from its floor.
        let reach = |s: &Seg, curved: bool| {
            let mut tries = [probe, 0.3, 0.6, 1.2].into_iter().take(if curved { 4 } else { 1 });
            tries.find(|d| near(beside(s, *d)) != near(beside(s, -d)))
        };
        let mut pieces: Vec<Vec<Seg>> = Vec::new();
        for Edge(a, m, b, at, len, name) in flat_edges.iter().filter(|e| (e.3 - z).abs() < EPS) {
            let Some(segs) = edge_segs(*a, *m, *b, *len).or_else(|| mesh.trace(*a, *m, *b, *at, *len)) else {
                issue(format!("eine Kontur auf Höhe {z:.2} mm konnte nicht gelesen werden"));
                continue;
            };
            // An edge inside one flat area separates nothing.
            let s = &segs[segs.len() / 2];
            let own = |c: &String| faces_of(name).iter().any(|f| f == c || f.strip_prefix(c.as_str()).is_some_and(|r| r.starts_with([' ', '#'])));
            if reach(s, curved.iter().any(own)).is_some() {
                pieces.push(segs);
            }
        }
        let (loops, broken) = chain(pieces);
        if broken {
            issue(format!("auf Höhe {z:.2} mm ist eine Kontur nicht geschlossen"));
        }
        let mut found: Vec<Feature> = Vec::new();
        let mut islands: Vec<Loop> = Vec::new();
        // Floors with something over them in the middle of their longest side.
        let mut covered: Vec<P2> = Vec::new();
        for contour in loops {
            let Some(longest) = contour.0.iter().max_by(|a, b| a.len().total_cmp(&b.len())) else { continue };
            let by = reach(longest, true).unwrap_or(probe);
            let inside = column(beside(longest, by));
            let (over, under) = near(beside(longest, by));
            let mut feature = Feature { kind: Kind::Pocket, open: vec![false; contour.0.len()], islands: vec![], from: top, to: z, contour };
            if l == 0 && over {
                feature.kind = Kind::Outline;
                found.push(feature);
            } else if l == 0 && inside.contains(&true) {
                let opens = seen.iter().flatten().any(|(s, _)| s.area() < 0.0 && feature.contour.contains(s.0[0].a));
                issue(if opens { WIDER_BELOW } else { "eine Vertiefung auf der Unterseite ist von oben nicht fräsbar" }.into());
            } else if l == 0 {
                feature.kind = Kind::Cutout;
                found.push(feature);
            } else if over {
                islands.push(feature.contour);
            } else if !under {
                rims.push((z, feature.contour));
            } else {
                if inside[l..].contains(&true) {
                    covered.push(feature.contour.0[0].a);
                }
                feature.open = feature.contour.0.iter().map(|s| !near(beside(s, -reach(s, true).unwrap_or(probe))).0).collect();
                found.push(feature);
            }
        }
        for island in islands {
            // The smallest floor around it owns it.
            let p = island.0[0].a;
            let owners = found.iter_mut().filter(|f| f.kind == Kind::Pocket && f.contour.contains(p));
            if let Some(f) = owners.min_by(|a, b| a.contour.area().total_cmp(&b.contour.area())) {
                f.islands.push(island);
            }
        }
        for f in found {
            let under = solid.as_ref().filter(|_| f.kind == Kind::Pocket).and_then(|(all, part)| undercut(&f, all, part, &known, tolerance));
            match under {
                Some((u, free)) => {
                    undercuts.push(u);
                    features.extend(free);
                }
                None if f.kind == Kind::Pocket && covered.contains(&f.contour.0[0].a) => issue(format!("eine Fläche auf Höhe {z:.2} mm liegt unter Material (Hinterschnitt)")),
                None => features.push(f),
            }
        }
    }

    // Blind holes with a drill point have no flat floor, and a chamfer at the lower end hides a
    // through hole: they come from the hole list.
    for h in list(&holes["holes"]) {
        let (Some(c), Some(axis)) = (p3(&h["center"]), p3(&h["axis"])) else { continue };
        let (c, axis) = (frame.map(c), frame.map(axis));
        let (r, depth) = (num(&h["diameter"]) / 2.0, num(&h["depth"]));
        let through = h["through"] == true;
        if (if through { axis[2].abs() } else { -axis[2] }) < 1.0 - 1e-7 || !(r > 0.0 && depth > 0.0) {
            continue;
        }
        // One that a hole from the side cuts open below is not round all the way.
        let known = |f: &Feature| f.contour.0.iter().any(|s| s.is_arc() && dist(s.center(), flat(c)) < 0.01 && (s.radius() - r).abs() < 0.01);
        if features.iter().any(known) {
            continue;
        }
        let (a, b) = ([c[0] - r, c[1]], [c[0] + r, c[1]]);
        let contour = Loop(vec![Seg { a, b, bulge: 1.0 }, Seg { a: b, b: a, bulge: 1.0 }]);
        if through && contour.points(0.1).iter().any(|p| column(add(flat(c), sub(*p, flat(c)), 1.0 - probe / r)).contains(&true)) {
            issue(format!("ein Loch D{:.2} ist von oben nicht frei", 2.0 * r));
            continue;
        }
        let (kind, to) = if through { (Kind::Cutout, bottom) } else { (Kind::Pocket, c[2] - depth) };
        features.push(Feature { kind, open: vec![false; 2], islands: vec![], from: top, to, contour });
    }
    // What goes through the part follows its narrowest place, not what is lowest: a chamfer, a
    // rounding or an undercut below stays under material.
    if let Some(seen) = &mut seen {
        let ways = |f: &Feature| matches!(f.kind, Kind::Outline | Kind::Cutout);
        let reach = tolerance + 0.02;
        let mut fits: Vec<bool> = features.iter().map(|f| !ways(f)).collect();
        for (border, met) in seen.iter_mut() {
            let outer = border.area() > 0.0;
            let same = |f: &Feature| ways(f) && (f.kind == Kind::Outline) == outer && border.0.iter().all(|s| f.contour.nearest(s.a).0 < reach) && f.contour.0.iter().all(|s| [0.0, 0.25, 0.5, 0.75].iter().all(|t| border.nearest(s.at(*t)).0 < reach));
            if let Some(i) = features.iter().position(same) {
                (fits[i], *met) = (true, true);
            }
        }
        let gone = |i: &usize| !fits[*i];
        let place = (0..features.len()).filter(|i| features[*i].kind == Kind::Outline).find(gone).unwrap_or(features.len());
        let place = place - (0..place).filter(gone).count();
        let mut keep = fits.iter();
        features.retain(|_| keep.next() != Some(&false));
        let missing: Vec<&Loop> = seen.iter().filter(|s| !s.1).map(|s| &s.0).collect();
        if !missing.is_empty() {
            for Edge(a, m, b, at, len, _) in &flat_edges {
                if edge_segs(*a, *m, *b, *len).is_none() {
                    known.extend(mesh.trace(*a, *m, *b, *at, *len).unwrap_or_default());
                }
            }
        }
        for border in missing {
            let contour = follow(border, &known, tolerance);
            let outer = contour.area() > 0.0;
            issue(if outer { "das Teil ist unten schmaler als weiter oben (Fase, Rundung, Absatz oder Hinterschnitt). \"Ausschneiden\" folgt dem größten Umriss, was darunter zurücksteht, wird von dieser Seite nicht gefräst" } else { WIDER_BELOW }.into());
            let contour = if outer { contour } else { contour.reversed() };
            let feature = Feature { kind: if outer { Kind::Outline } else { Kind::Cutout }, open: vec![false; contour.0.len()], islands: vec![], from: top, to: bottom, contour };
            features.insert(if outer { place } else { features.len() }, feature);
        }
    } else {
        issue("der größte Umriss ist nicht lesbar. \"Ausschneiden\" folgt der Unterseite".into());
    }
    if !features.iter().any(|f| f.kind == Kind::Outline) {
        issue("eine Außenkontur ist nicht lesbar".into());
    }
    let mut chamfers: Vec<Chamfer> = Vec::new();
    // Neighbouring slopes of one height and angle make one chamfer.
    let mut groups: Vec<(f64, f64, f64, Vec<Vec<Seg>>)> = Vec::new();
    for (name, angle) in slopes.iter().filter(|s| !s.0.is_empty()) {
        // Only its own edges; the numbering of repeated names comes after a space or hash.
        let own = |e: &&Edge| faces_of(&e.5).iter().any(|f| *f == name || f.strip_prefix(name.as_str()).is_some_and(|r| r.starts_with([' ', '#'])));
        let mine: Vec<&Edge> = flat_edges.iter().filter(own).collect();
        let low = mine.iter().map(|e| e.3).fold(f64::MAX, f64::min);
        let high = mine.iter().map(|e| e.3).fold(f64::MIN, f64::max);
        if high - low < 0.01 {
            continue;
        }
        let away = (high - low) * angle.to_radians().tan();
        for Edge(a, m, b, _, len, _) in mine.iter().filter(|e| (e.3 - low).abs() < EPS) {
            let Some(mut segs) = edge_segs(*a, *m, *b, *len) else { continue };
            // The upper edge lies over the part: turn the lower one so it is on the left.
            let (at, t) = (segs[0].at(0.5), segs[0].tangent(0.5));
            let over = |k: f64| {
                let p = add(at, [-t[1], t[0]], k * away * 0.5);
                slabs.iter().any(|s| s.lo < low + (high - low) * 0.5 && s.hi > low + EPS && s.solid(p))
            };
            match (over(1.0), over(-1.0)) {
                (true, false) => {}
                (false, true) => segs = segs.iter().rev().map(Seg::reversed).collect(),
                _ => continue,
            }
            let same = |g: &&mut (f64, f64, f64, Vec<Vec<Seg>>)| (g.0 - low).abs() < EPS && (g.1 - high).abs() < EPS && (g.2 - angle).abs() < 0.05;
            match groups.iter_mut().find(same) {
                Some(g) => g.3.push(segs),
                None => groups.push((low, high, *angle, vec![segs])),
            }
        }
    }
    for (low, high, angle, mut pieces) in groups {
        while let Some(mut edge) = pieces.pop() {
            loop {
                let (start, end) = (edge[0].a, edge[edge.len() - 1].b);
                if dist(start, end) < EPS {
                    break;
                }
                if let Some(i) = pieces.iter().position(|p| dist(p[0].a, end) < EPS) {
                    edge.extend(pieces.swap_remove(i));
                } else if let Some(i) = pieces.iter().position(|p| dist(p[p.len() - 1].b, start) < EPS) {
                    let mut first = pieces.swap_remove(i);
                    first.extend(edge);
                    edge = first;
                } else {
                    break;
                }
            }
            let closed = dist(edge[0].a, edge[edge.len() - 1].b) < EPS;
            chamfers.push(Chamfer { edge, closed, low, high, angle });
        }
    }

    // A feature entered through another one's floor starts there.
    for f in features.iter_mut().filter(|f| f.kind != Kind::Outline) {
        let (area, b) = (f.contour.area(), f.contour.bbox());
        let above = rims.iter().filter(|(z, rim)| {
            let rb = rim.bbox();
            *z > f.to + EPS && (rim.area() - area).abs() < 0.02 + area * 1e-4 && (0..4).all(|k| (rb[k] - b[k]).abs() < 0.02)
        });
        f.from = above.map(|r| r.0).fold(f64::MIN, f64::max);
        if f.from == f64::MIN {
            f.from = top;
        }
    }
    let triangles = mesh.triangles.iter().map(|t| t.map(|i| mesh.points[i])).collect();
    Ok(Model { features, undercuts, chamfers, triangles, slabs, top, bottom, issues, tolerance })
}

const WIDER_BELOW: &str = "ein Durchbruch ist unten weiter als oben (Fase, Rundung oder Absatz). Gefräst wird seine engste Stelle, was darunter weiter ist, nicht von dieser Seite";

/// A border of the part as seen from above, along the edges themselves instead of the mesh's
/// chords. Where it follows no known edge, it stays off the part by the mesh's tolerance.
fn follow(border: &Loop, known: &[Seg], tolerance: f64) -> Loop {
    /// A straight line through two points, or a circle and whether it is followed counter-clockwise.
    #[derive(Clone, Copy, PartialEq)]
    enum On {
        Line(usize),
        Circle(usize, bool),
        Nothing,
    }
    let mut circles: Vec<(P2, f64, Vec<Seg>)> = Vec::new();
    for s in known.iter().filter(|s| s.is_arc()) {
        let (c, r) = (s.center(), s.radius());
        match circles.iter_mut().find(|k| dist(k.0, c) < EPS && (k.1 - r).abs() < EPS) {
            Some(k) => k.2.push(*s),
            None => circles.push((c, r, vec![*s])),
        }
    }
    let loose = 1.5 * tolerance + EPS;
    let on = |s: &Seg| {
        let m = s.at(0.5);
        if let Some(i) = known.iter().position(|k| !k.is_arc() && [s.a, m, s.b].iter().all(|p| point_seg(*p, k.a, k.b) < 2e-4)) {
            return On::Line(i);
        }
        let off = |k: &(P2, f64, Vec<Seg>)| [s.a, m, s.b].iter().map(|p| (dist(*p, k.0) - k.1).abs()).fold(0.0, f64::max);
        let there = |k: &(P2, f64, Vec<Seg>)| off(k) < loose && [s.a, m, s.b].iter().all(|p| k.2.iter().any(|a| Loop(vec![*a]).nearest(*p).0 < loose));
        match (0..circles.len()).filter(|i| there(&circles[*i])).min_by(|a, b| off(&circles[*a]).total_cmp(&off(&circles[*b]))) {
            Some(i) => {
                let (u, v) = (sub(s.a, circles[i].0), sub(s.b, circles[i].0));
                On::Circle(i, u[0] * v[1] - u[1] * v[0] > 0.0)
            }
            None => On::Nothing,
        }
    };
    let straight = |s: &Seg, t: &Seg| point_seg(s.b, s.a, t.b) < 1e-6;
    let mut runs: Vec<(On, Seg)> = Vec::new();
    for s in &border.0 {
        let o = on(s);
        match runs.last_mut().filter(|r| r.0 == o && (o != On::Nothing || straight(&r.1, s))) {
            Some(r) => r.1.b = s.b,
            None => runs.push((o, *s)),
        }
    }
    if let (true, Some(last)) = (runs.len() > 1, runs.last().copied()) {
        if last.0 == runs[0].0 && (last.0 != On::Nothing || straight(&last.1, &runs[0].1)) {
            runs[0].1.a = last.1.a;
            runs.pop();
        }
    }
    let raw = || border.clone();
    let made = if let [(On::Circle(i, left), _)] = runs[..] {
        let (c, r) = (circles[i].0, circles[i].1);
        let (a, b, bulge) = ([c[0] - r, c[1]], [c[0] + r, c[1]], if left { 1.0 } else { -1.0 });
        Loop(vec![Seg { a, b, bulge }, Seg { a: b, b: a, bulge }])
    } else {
        // Where one meets the next, both hold.
        let onto = |o: On, p: P2| match o {
            On::Line(i) => {
                let (k, d) = (&known[i], known[i].tangent(0.0));
                let v = sub(p, k.a);
                add(k.a, d, v[0] * d[0] + v[1] * d[1])
            }
            On::Circle(i, _) => {
                let v = sub(p, circles[i].0);
                add(circles[i].0, v, circles[i].1 / v[0].hypot(v[1]).max(1e-9))
            }
            On::Nothing => p,
        };
        let n = runs.len();
        let corner = |i: usize| {
            let (first, then, p) = (runs[(i + n - 1) % n].0, runs[i].0, runs[i].1.a);
            let mut q = p;
            for _ in 0..200 {
                q = onto(then, onto(first, q));
            }
            if dist(p, onto(first, p)).max(dist(p, onto(then, p))) > 1e-5 && dist(q, onto(first, q)) < 1e-5 && dist(p, q) < 4.0 * loose { q } else { p }
        };
        let corners: Vec<P2> = (0..n).map(corner).collect();
        let mut out = Vec::new();
        for (i, (o, _)) in runs.iter().enumerate() {
            let (a, b) = (corners[i], corners[(i + 1) % n]);
            if dist(a, b) < 1e-6 {
                continue;
            }
            let On::Circle(k, left) = *o else {
                out.push(Seg { a, b, bulge: 0.0 });
                continue;
            };
            let (u, v) = (sub(a, circles[k].0), sub(b, circles[k].0));
            let turn = (u[0] * v[1] - u[1] * v[0]).atan2(u[0] * v[0] + u[1] * v[1]) * if left { 1.0 } else { -1.0 };
            let turn = turn.rem_euclid(TAU) * if left { 1.0 } else { -1.0 };
            let whole = Seg { a, b, bulge: (turn / 4.0).tan() };
            if turn.abs() > 0.999 * PI {
                out.extend([whole.part(0.0, 0.5), whole.part(0.5, 1.0)]);
            } else {
                out.push(whole);
            }
        }
        Loop(out)
    };
    // Nothing of what the mesh shows may lie beyond it. Its chords cross within its tolerance of an
    // arc where walls above each other are divided differently.
    let beyond = |l: &Loop| {
        let (outer, pts) = (border.area() > 0.0, l.points(EPS));
        let inside = |p: P2| (0..pts.len()).fold(false, |i, k| i ^ crosses(pts[k], pts[(k + 1) % pts.len()], p));
        border.0.iter().any(|s| inside(s.a) != outer && {
            let (d, i, _) = l.nearest(s.a);
            d > 2.0 * EPS + if l.0[i].is_arc() { tolerance } else { 0.0 }
        })
    };
    let (l, exact) = if made.0.len() < 2 || beyond(&made) { (raw(), false) } else { (made, runs.iter().all(|r| r.0 != On::Nothing || r.1.len() < 0.02)) };
    if exact {
        return l;
    }
    // Many small bends in a row confuse the offsets.
    let l = if l.0.iter().any(Seg::is_arc) { l } else {
        let kept = thin(&l.0.iter().map(|s| s.a).collect::<Vec<_>>(), 0.5 * tolerance);
        let m = kept.len();
        if m < 3 { l } else { Loop((0..m).map(|i| Seg { a: kept[i], b: kept[(i + 1) % m], bulge: 0.0 }).collect()) }
    };
    let grown = l.to_pline().parallel_offset(-1.5 * tolerance);
    grown.iter().map(Loop::from_pline).max_by(|a, b| a.area().abs().total_cmp(&b.area().abs())).unwrap_or(l)
}

/// A closed polygon with fewer corners, all left out ones within `tol` of it.
pub fn thin(points: &[P2], tol: f64) -> Vec<P2> {
    let n = points.len();
    let mut kept: Vec<P2> = Vec::new();
    let mut i = 0;
    while i < n {
        kept.push(points[i]);
        let fits = |j: usize| (i + 1..j).all(|k| point_seg(points[k], points[i], points[j % n]) < tol);
        let mut j = i + 1;
        while j < n && fits(j + 1) {
            j += 1;
        }
        i = j;
    }
    kept
}

/// The part's cross-section just above `z`, as loops with the material on their left.
pub fn section(triangles: &[[[f64; 3]; 3]], z: f64) -> Result<Vec<Loop>, String> {
    // Off any corner, so no triangle is cut through one.
    let h = z + 1.37e-4;
    let key = |p: P2| ((p[0] * 1e5).round() as i64, (p[1] * 1e5).round() as i64);
    let mut next: BTreeMap<(i64, i64), Vec<(P2, P2)>> = BTreeMap::new();
    for t in triangles {
        let cut = |a: [f64; 3], b: [f64; 3]| {
            let (a, b) = if (a[0], a[1], a[2]) < (b[0], b[1], b[2]) { (a, b) } else { (b, a) };
            let k = (h - a[2]) / (b[2] - a[2]);
            [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k]
        };
        let (mut enter, mut leave) = (None, None);
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            if a[2] <= h && b[2] > h {
                enter = Some(cut(a, b));
            } else if a[2] > h && b[2] <= h {
                leave = Some(cut(a, b));
            }
        }
        // Triangles run counter-clockwise seen from outside.
        if let (Some(a), Some(b)) = (leave, enter) {
            if key(a) != key(b) {
                next.entry(key(a)).or_default().push((a, b));
            }
        }
    }
    let mut out = Vec::new();
    while let Some(start) = next.keys().next().copied() {
        let mut points: Vec<P2> = Vec::new();
        let mut at = start;
        while let Some(list) = next.get_mut(&at) {
            let Some((a, b)) = list.pop() else { break };
            if list.is_empty() {
                next.remove(&at);
            }
            points.push(a);
            at = key(b);
        }
        if at != start {
            return Err(format!("Der Querschnitt bei Z{z:.2} (Modell) ist nicht geschlossen"));
        }
        let kept = thin(&points, 0.01);
        if kept.len() >= 3 {
            let m = kept.len();
            out.push(Loop((0..m).map(|i| Seg { a: kept[i], b: kept[(i + 1) % m], bulge: 0.0 }).collect()));
        }
    }
    Ok(out)
}

/// What of the part lies above `z`, seen from the spindle: the outlines of all its cross-sections
/// from there up together, with the material on their left. The mesh is exact to `tolerance`.
pub fn above(triangles: &[[[f64; 3]; 3]], z: f64, tolerance: f64) -> Result<Vec<Loop>, String> {
    // As in `section`.
    let h = z + 1.37e-4;
    let mut seen: Vec<[P2; 3]> = Vec::new();
    for t in triangles.iter().filter(|t| t.iter().any(|p| p[2] > h) && seen_from_above(t)) {
        let mut p: Vec<P2> = Vec::new();
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            if a[2] > h {
                p.push(flat(a));
            }
            if (a[2] > h) != (b[2] > h) {
                let (a, b) = if (a[0], a[1], a[2]) < (b[0], b[1], b[2]) { (a, b) } else { (b, a) };
                p.push(add(flat(a), sub(flat(b), flat(a)), (h - a[2]) / (b[2] - a[2])));
            }
        }
        seen.extend((2..p.len()).map(|k| [p[0], p[k - 1], p[k]]));
    }
    let (all, exact) = shadow(&seen).ok_or_else(|| format!("Der Umriss über Z{z:.2} (Modell) ist nicht lesbar"))?;
    let line = |l: Loop| {
        // Walls above each other make teeth as small as the mesh is inexact, which confuse the
        // offsets.
        let kept = thin(&l.0.iter().map(|s| s.a).collect::<Vec<_>>(), exact.max(0.5 * tolerance).max(0.01));
        let m = kept.len();
        (m >= 3).then(|| Loop((0..m).map(|i| Seg { a: kept[i], b: kept[(i + 1) % m], bulge: 0.0 }).collect()))
    };
    Ok(all.into_iter().filter_map(line).collect())
}

/// Whether a triangle is seen from the spindle.
fn seen_from_above(t: &[[f64; 3]; 3]) -> bool {
    (t[1][0] - t[0][0]) * (t[2][1] - t[0][1]) - (t[1][1] - t[0][1]) * (t[2][0] - t[0][0]) > 1e-9
}

/// The two faces in an edge's name. A face made from others has their names in brackets.
fn faces_of(edge: &str) -> Vec<&str> {
    let (mut depth, mut start, mut out) = (0, 0, Vec::new());
    for (i, c) in edge.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            '|' if depth == 0 => {
                out.push(&edge[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(&edge[start..]);
    out
}

/// Joins edges end to end into counter-clockwise loops. The flag says that something stayed open.
fn chain(mut pieces: Vec<Vec<Seg>>) -> (Vec<Loop>, bool) {
    let (mut loops, mut broken) = (Vec::new(), false);
    while let Some(mut path) = pieces.pop() {
        loop {
            let last = path.len() - 1;
            let (start, end) = (path[0].a, path[last].b);
            if dist(start, end) < EPS {
                path[last].b = start;
                let l = Loop(path);
                loops.push(if l.area() < 0.0 { l.reversed() } else { l });
                break;
            }
            let joins = |p: &Vec<Seg>| dist(p[0].a, end) < EPS || dist(p[p.len() - 1].b, end) < EPS;
            let Some(i) = pieces.iter().position(joins) else {
                broken = true;
                break;
            };
            let mut next = pieces.swap_remove(i);
            if dist(next[0].a, end) >= EPS {
                next = next.iter().rev().map(Seg::reversed).collect();
            }
            next[0].a = end;
            path.extend(next);
        }
    }
    (loops, broken)
}
