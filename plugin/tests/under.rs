//! Sliding dovetails and T-slots, compared with what the cutters take out of the sheet in space.

use solidcraft_cnc::cam::{self, Move};
use solidcraft_cnc::geom::*;
use solidcraft_cnc::{auto, job, library, review};
use serde_json::{json, Value};

fn setup(name: &str, p: Value) -> job::Setup {
    let text = match name {
        "grooves" => include_str!("answers/grooves.json"),
        "batten" => include_str!("answers/batten.json"),
        _ => include_str!("answers/hanger.json"),
    };
    let calls: Vec<Value> = serde_json::from_str(text).unwrap();
    let ask = |command: &str, params: Value| {
        let call = calls.iter().find(|c| c["command"] == command && c["params"] == params).ok_or(format!("no answer to {command} {params}"))?;
        call["error"].as_str().map_or_else(|| Ok(call["answer"].clone()), |e| Err(e.to_string()))
    };
    job::read_setup(&mut |c: &str, a: Value| ask(c, a), &p).unwrap()
}

/// A tool of the catalogue by the start of its name, long enough for these parts.
fn own(number: u32, name: &str, change: Value) -> Value {
    let mut t = library::KINDS.iter().flat_map(|k| library::catalogue(k)).find(|t| t["name"].as_str().unwrap().starts_with(name)).unwrap_or_else(|| panic!("{name}"));
    t["number"] = json!(number);
    for (k, v) in change.as_object().unwrap() {
        t[k] = v.clone();
    }
    t
}

fn mill(number: u32, d: f64) -> Value {
    own(number, "Schaftfräser 6 mm", json!({"name": format!("F{d}"), "diameter": d, "flute_length": 32.0, "shank": d, "reach": 45.0}))
}

/// The cutter's radius at a height over its tip, worked out from the library's own fields; nothing
/// cuts above its edges, but what is there must be free.
fn radius(t: &Value, h: f64) -> Option<f64> {
    let (r, high) = (t["diameter"].as_f64().unwrap() / 2.0, t["flute_length"].as_f64().unwrap());
    match t["kind"].as_str().unwrap() {
        "Schwalbenschwanzfräser" if h <= high => Some(r - h * t["side"].as_f64().unwrap().to_radians().tan()),
        "T-Nutfräser" if h <= high => Some(r),
        "Schwalbenschwanzfräser" | "T-Nutfräser" => t["neck"].as_f64().map(|n| n / 2.0),
        _ => Some(r),
    }
}

/// Whether a program gets to a point.
fn taken(lines: &[(Value, Vec<([f64; 3], [f64; 3])>)], p: [f64; 3], more: f64) -> bool {
    lines.iter().any(|(t, all)| all.iter().any(|(a, b)| {
        let low = a[2].min(b[2]);
        if p[2] < low || (a[2] - b[2]).abs() > 1e-6 && dist([a[0], a[1]], [b[0], b[1]]) > 1e-6 && p[2] < a[2].max(b[2]) {
            return false;
        }
        radius(t, p[2] - low).is_some_and(|r| point_seg([p[0], p[1]], [a[0], a[1]], [b[0], b[1]]) < r + more)
    }))
}

/// Every cutting movement as short lines, with its tool.
fn lines(s: &job::Setup, plan: &auto::Plan) -> Vec<(Value, Vec<([f64; 3], [f64; 3])>)> {
    plan.ops.iter().zip(&plan.paths).map(|(op, path)| {
        let mut at = path.moves[0].to();
        let mut out = Vec::new();
        for m in &path.moves {
            let to = m.to();
            let seg = match m {
                Move::Arc(_, c, cw, _) => cam::arc_seg(at, to, *c, *cw),
                _ => Seg { a: [at[0], at[1]], b: [to[0], to[1]], bulge: 0.0 },
            };
            let n = chords(&seg, 0.002);
            let p = |k: usize| {
                let t = k as f64 / n as f64;
                let q = seg.at(t);
                [q[0], q[1], at[2] + (to[2] - at[2]) * t]
            };
            if at[2].min(to[2]) < s.stock_top {
                out.extend((0..n).map(|k| (p(k), p(k + 1))));
            }
            at = to;
        }
        (op["tool"].clone(), out)
    }).collect()
}

/// Compares a program with the part: `inside` says how deep a point is in the part, or with a
/// negative number in what has to go. Gives how many points were looked at on both sides.
fn compare(s: &job::Setup, plan: &auto::Plan, points: &[[f64; 3]], inside: &dyn Fn([f64; 3]) -> f64) -> (usize, usize) {
    let all = lines(s, plan);
    let (mut kept, mut gone) = (0, 0);
    for p in points {
        let d = inside(*p);
        if d > 0.08 {
            assert!(!taken(&all, *p, 0.0), "cut into the part at {p:?}, {d:.2} deep");
            kept += 1;
        } else if d < -0.08 {
            assert!(taken(&all, *p, 0.0), "still stands at {p:?}, {:.2} from the part", -d);
            gone += 1;
        }
    }
    (kept, gone)
}

fn grid(x: (f64, f64), y: (f64, f64), z: (f64, f64), step: [f64; 3]) -> Vec<[f64; 3]> {
    let axis = |r: (f64, f64), d: f64| (0..).map(move |k| r.0 + d * k as f64).take_while(move |v| *v <= r.1).collect::<Vec<_>>();
    let (x, y, z) = (axis(x, step[0]), axis(y, step[1]), axis(z, step[2]));
    x.iter().flat_map(|x| y.iter().flat_map(|y| z.iter().map(|z| [*x, *y, *z])).collect::<Vec<_>>()).collect()
}

/// How deep a point is in the walls or the floor of a groove along y, in the middle `m`.
fn groove(p: [f64; 3], m: f64, wide: f64, floor: f64, lean: f64) -> f64 {
    let t = lean.to_radians();
    let beside = ((p[0] - m).abs() - wide / 2.0 + (p[2] - floor) * t.tan()) * t.cos();
    beside.max(floor - p[2])
}

fn plan(s: &job::Setup, tools: &[Value]) -> auto::Plan {
    auto::plan(s, tools, 4, &mut || false).unwrap()
}

fn kinds(p: &auto::Plan) -> Vec<&str> {
    p.ops.iter().map(|o| o["kind"].as_str().unwrap()).collect()
}

#[test]
fn grooves_come_out_as_modelled() {
    let s = setup("grooves", json!({}));
    assert!(s.model.issues.is_empty(), "{:?}", s.model.issues);
    assert_eq!(s.model.undercuts.len(), 3);
    let tools = [mill(1, 6.0), own(2, "Schwalbenschwanzfräser 14 x 14", json!({})), own(3, "T-Nutfräser 16", json!({}))];
    let p = plan(&s, &tools);
    assert!(p.problems.is_empty(), "{:?}", p.problems);
    assert_eq!(kinds(&p).iter().filter(|k| **k == "undercut").count(), 2, "{:?}", kinds(&p));
    let inside = |q: [f64; 3]| {
        // The hollow and the opening are free, each to its own walls.
        let beside = (q[0] - 149.0).abs();
        let t_slot = (beside - 8.3).max(9.0 - q[2]).max(q[2] - 17.0).min((beside - 4.0).max(9.0 - q[2]));
        [groove(q, 40.0, 20.0, 13.0, 15.0), groove(q, 90.0, 14.0, 15.0, 15.0), t_slot].into_iter().fold(f64::MAX, f64::min)
    };
    // In front of the stopped one's end, which the cutter leaves round.
    let (kept, gone) = compare(&s, &p, &grid((26.0, 168.0), (0.5, 72.0), (8.05, 24.95), [0.23, 7.9, 0.7]), &inside);
    assert!(kept > 20_000 && gone > 2_000, "{kept} {gone}");
    // Behind its end the part is whole.
    let (kept, _) = compare(&s, &p, &grid((82.0, 98.0), (80.2, 90.0), (14.0, 24.9), [0.5, 0.9, 0.9]), &|_| 1.0);
    assert!(kept > 1000);
    let mut stock = job::whole_stock(&s);
    p.paths.iter().for_each(|q| stock.cut(&q.tool, &q.moves).unwrap());
    let left = review::unfinished(&s, &p.paths, &stock, &tools);
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn a_batten_gets_its_tenon() {
    let s = setup("batten", json!({}));
    assert!(s.model.issues.is_empty(), "{:?}", s.model.issues);
    assert_eq!(s.model.undercuts.len(), 2);
    let tools = [mill(1, 6.0), own(2, "Schwalbenschwanzfräser 14 x 14", json!({}))];
    let p = plan(&s, &tools);
    assert!(p.problems.is_empty(), "{:?}", p.problems);
    let foot = 20.0 - 24.0 * 15f64.to_radians().tan();
    let inside = |q: [f64; 3]| {
        let t = 15f64.to_radians();
        let beside = (foot / 2.0 + (q[2] - 18.0) * t.tan() - (q[1] - 20.0).abs()) * t.cos();
        if q[2] > 18.0 { beside.max(-(q[2] - 18.0)) .max(if beside < 0.0 { beside } else { 0.0 }) } else { (18.0 - q[2]).min(1.0) }
    };
    let (kept, gone) = compare(&s, &p, &grid((1.0, 179.0), (0.3, 39.7), (17.0, 29.95), [13.0, 0.23, 0.45]), &|q| if (q[2] - 18.0).abs() < 0.1 { 0.0 } else { inside(q) });
    assert!(kept > 20_000 / 4 && gone > 5_000, "{kept} {gone}");
}

#[test]
fn a_tight_fit_is_an_offset() {
    let s = setup("batten", json!({}));
    let tools = [mill(1, 6.0), own(2, "Schwalbenschwanzfräser 14 x 14", json!({}))];
    let p = plan(&s, &tools);
    let k = p.ops.iter().position(|o| o["kind"] == "undercut").unwrap();
    let mut op = p.ops[k].clone();
    op["p"]["offset"] = json!(-0.1);
    let path = job::plan(&s, &op, &job::start(&s, &p.ops[..k], &op)).unwrap();
    let near = |q: &job::Path| q.moves.iter().map(|m| m.to()).filter(|p| p[2] < 18.1).map(|p| (p[1] - 20.0).abs()).fold(f64::MAX, f64::min);
    assert!((near(&p.paths[k]) - near(&path) - 0.1).abs() < 1e-3);
}

#[test]
fn a_keyhole_is_entered_through_its_hole() {
    let s = setup("hanger", json!({}));
    assert_eq!(s.model.undercuts.len(), 1, "{:?}", s.model.issues);
    let tools = [mill(1, 5.0), own(2, "T-Nutfräser 12,5", json!({"name": "T-Nutfräser 13", "diameter": 13.0, "flute_length": 5.0}))];
    let p = plan(&s, &tools);
    assert!(p.problems.is_empty(), "{:?}", p.problems);
    let k = p.ops.iter().position(|o| o["kind"] == "undercut").expect("a step for it");
    // Down and up only in the hole.
    let mut at = p.paths[k].moves[0].to();
    for m in &p.paths[k].moves {
        let to = m.to();
        if (to[2] - at[2]).abs() > 1e-6 && to[2].min(at[2]) < 17.9 {
            assert!(dist([to[0], to[1]], [40.0, 15.0]) < 0.52, "{to:?}");
        }
        at = to;
    }
    let inside = |q: [f64; 3]| {
        let to_line = point_seg([q[0], q[1]], [40.0, 15.0], [40.0, 40.0]);
        let hole = dist([q[0], q[1]], [40.0, 15.0]) - 7.0;
        if q[2] < 13.0 { hole.min(to_line - 6.5) } else { hole.min(to_line - 3.0) }
    };
    let (kept, gone) = compare(&s, &p, &grid((30.0, 50.0), (6.0, 49.0), (8.1, 17.9), [0.37, 0.41, 0.99]), &inside);
    assert!(kept > 5_000 && gone > 5_000, "{kept} {gone}");
}

#[test]
fn what_does_not_fit_is_said() {
    let s = setup("grooves", json!({}));
    let only = |t: Value| {
        let op = json!({"id": "u", "kind": "undercut", "name": "Nut", "on": true, "p": {}, "tool": t});
        let pockets = op_with("pocket", mill(1, 6.0));
        job::plan(&s, &op, &job::start(&s, std::slice::from_ref(&pockets), &op))
    };
    // The wrong angle, too short, too wide.
    assert!(only(own(2, "Schwalbenschwanzfräser 12,7", json!({}))).err().unwrap().contains("Flanken haben 15.0°"));
    assert!(only(own(2, "Schwalbenschwanzfräser 14 x 14", json!({"flute_length": 9.0}))).err().unwrap().contains("nur 9.0 mm lang"));
    let wide = only(own(2, "T-Nutfräser 21", json!({}))).err().unwrap();
    assert!(wide.contains("die Schneide 9.0 mm"), "{wide}");
    assert!(only(own(2, "T-Nutfräser 18", json!({"neck": 10.0}))).err().unwrap().contains("Hals"));
    // A T-slot without its opening, where the neck would break.
    let op = op_with("undercut", own(2, "T-Nutfräser 16", json!({})));
    let e = job::plan(&s, &op, &job::start(&s, &[], &op)).err().unwrap();
    assert!(e.contains("im Weg des Halses"), "{e}");
    // Without the cutters the plan says which ones are missing.
    let p = plan(&s, &[mill(1, 6.0)]);
    let mut stock = job::whole_stock(&s);
    p.paths.iter().for_each(|q| stock.cut(&q.tool, &q.moves).unwrap());
    let left = review::unfinished(&s, &p.paths, &stock, &[mill(1, 6.0)]);
    assert_eq!(left.len(), 3, "{left:?}");
    assert!(left.iter().any(|l| l.contains("Schwalbenschwanzfräser mit 15° je Seite, höchstens 20.0 mm Durchmesser und mindestens 12.0 mm Schneide")), "{left:?}");
}

fn op_with(kind: &str, t: Value) -> Value {
    json!({"id": kind, "kind": kind, "name": kind, "on": true, "p": {}, "tool": t})
}

#[test]
fn a_cutter_beside_the_model_is_stopped() {
    let s = setup("grooves", json!({}));
    let t = library::read(&own(2, "Schwalbenschwanzfräser 14 x 14", json!({}))).unwrap();
    let way = |x: f64, z: f64| [Move::Rapid([x, -20.0, 40.0]), Move::Line([x, -20.0, z], 200.0), Move::Line([x, 140.0, z], 200.0), Move::Rapid([x, 140.0, 40.0])];
    let check = |x: f64, z: f64| cam::check("Nut", &t, &way(x, z), &s.part, s.model.top, s.model.tolerance, 0.0, &[]);
    for x in [37.02, 40.0, 42.98] {
        check(x, 13.0).unwrap();
    }
    assert!(check(36.8, 13.0).is_err() && check(43.2, 13.0).is_err() && check(40.0, 12.9).is_err() && check(37.02, 14.0).is_err());
}
