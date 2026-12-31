//! Reads bodies through SolidCraft's read-only commands and finds what a 2.5D cut from above
//! can make: outlines, cut-outs, pockets, holes and chamfers. Slopes and curved faces stay in
//! the triangles, for the 3D operations and the collision check.

use crate::geom::*;
use serde_json::{json, Value};
use std::collections::BTreeMap;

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

#[derive(Debug)]
pub struct Model {
    pub features: Vec<Feature>,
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
    for body in bodies {
        let m = read_body(run, body, frame)?;
        all = Some(match all {
            None => m,
            Some(mut a) => {
                if (a.top - m.top).abs() > 0.01 || (a.bottom - m.bottom).abs() > 0.01 {
                    return Err(format!("\"{body}\" liegt auf einer anderen Höhe oder ist anders dick als die übrigen Körper. Gemeinsam gefräste Teile müssen aus einer Platte kommen; sonst einzeln auswählen"));
                }
                a.features.extend(m.features);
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

fn read_mesh(run: &mut Run, body: &str, frame: Frame) -> Result<(Mesh, f64), String> {
    let mut last = String::new();
    for tolerance in [0.01, 0.03, 0.08] {
        match run("model.mesh", json!({"body": body, "tolerance": tolerance})) {
            Ok(m) => {
                let points: Vec<_> = list(&m["positions"]).iter().filter_map(p3).map(|p| frame.map(p)).collect();
                let corner = |t: &Value, k: usize| t[k].as_u64().unwrap_or(u64::MAX) as usize;
                let triangles: Vec<_> = list(&m["triangles"]).iter().map(|t| [0, 1, 2].map(|k| corner(t, k))).collect();
                if points.is_empty() || triangles.iter().flatten().any(|&i| i >= points.len()) {
                    return Err(format!("\"{body}\": SolidCraft lieferte kein gültiges Netz"));
                }
                return Ok((Mesh { points, triangles }, tolerance));
            }
            Err(e) => last = e,
        }
    }
    Err(format!("\"{body}\" lässt sich nicht für die Kollisionsprüfung vernetzen: {last}"))
}

/// A flat edge of the body: start, middle, end, height, length.
struct Edge(P2, P2, P2, f64, f64, String);

fn read_body(run: &mut Run, body: &str, frame: Frame) -> Result<Model, String> {
    let (mesh, tolerance) = read_mesh(run, body, frame)?;
    let faces = run("model.faces", json!({"body": body}))?;
    let edges = run("model.edges", json!({"body": body}))?;
    let holes = run("inspect.holes", json!({"body": body})).unwrap_or(Value::Null);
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
    for e in list(&edges["edges"]) {
        let (Some(a), Some(m), Some(b)) = (p3(&e["start"]), p3(&e["mid"]), p3(&e["end"])) else { continue };
        let (a, m, b) = (frame.map(a), frame.map(m), frame.map(b));
        for p in [a, m, b] {
            in_frame &= (0..3).all(|k| p[k] > mesh_box.0[k] - 0.1 && p[k] < mesh_box.1[k] + 0.1);
        }
        if (a[2] - b[2]).abs() < EPS && (a[2] - m[2]).abs() < EPS {
            flat_edges.push(Edge(flat(a), flat(m), flat(b), a[2], num(&e["length"]), e["name"].as_str().unwrap_or_default().to_string()));
        }
    }
    if !in_frame {
        // `model.mesh` answers in the component's own frame.
        return Err(format!("\"{body}\" liegt in einer verschobenen Komponente. Bitte die Komponente selbst öffnen und dort fräsen"));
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

    let probe = (3.0 * tolerance).max(0.05);
    // A point to the left of a segment, or with a negative distance to the right.
    let beside = |s: &Seg, by: f64| {
        let t = s.tangent(0.5);
        add(s.at(0.5), [-t[1], t[0]], by)
    };
    // Whether each slab, from below, has material there, in the middle of its height.
    let column = |p: P2| slabs.iter().map(|s| s.solid(p)).collect::<Vec<_>>();

    let mut features: Vec<Feature> = Vec::new();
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
        for contour in loops {
            let Some(longest) = contour.0.iter().max_by(|a, b| a.len().total_cmp(&b.len())) else { continue };
            let by = reach(longest, true).unwrap_or(probe);
            let inside = column(beside(longest, by));
            let (over, under) = near(beside(longest, by));
            let mut feature = Feature { kind: Kind::Pocket, open: vec![false; contour.0.len()], islands: vec![], from: top, to: z, contour };
            if l == 0 && over {
                if feature.contour.0.iter().any(|s| column(beside(s, -reach(s, true).unwrap_or(probe))).contains(&true)) {
                    issue("der Körper ist oben breiter als unten (Hinterschnitt)".into());
                }
                feature.kind = Kind::Outline;
                found.push(feature);
            } else if l == 0 && inside.contains(&true) {
                issue("eine Vertiefung auf der Unterseite ist von oben nicht fräsbar".into());
            } else if l == 0 {
                feature.kind = Kind::Cutout;
                found.push(feature);
            } else if over {
                islands.push(feature.contour);
            } else if !under {
                rims.push((z, feature.contour));
            } else if inside[l..].contains(&true) {
                issue(format!("eine Fläche auf Höhe {z:.2} mm liegt unter Material (Hinterschnitt)"));
            } else {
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
        features.extend(found);
    }
    if !features.iter().any(|f| f.kind == Kind::Outline) {
        issue("unten ist keine ebene Fläche, von der eine Außenkontur ausgeht".into());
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
        let known = |f: &Feature| f.contour.circle().is_some_and(|(k, q)| dist(k, flat(c)) < 0.01 && (q - r).abs() < 0.01);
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
    Ok(Model { features, chamfers, triangles, slabs, top, bottom, issues, tolerance })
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
