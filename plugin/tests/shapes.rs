//! Parts that are wider higher up, that have very many holes, or that lie in components.

mod common;
use common::*;
use solidcraft_cnc::cam::{self, Move, Tool};
use solidcraft_cnc::geom::*;
use solidcraft_cnc::model::{self, Kind};
use solidcraft_cnc::{job, sim};
use serde_json::{json, Value};

/// SolidCraft as designs/make.py recorded it: each answer belongs to its command and parameters.
struct Record(Vec<Value>);

fn record(name: &str) -> Record {
    let text = match name {
        "below" => include_str!("answers/below.json"),
        "rounded" => include_str!("answers/rounded.json"),
        "crossed" => include_str!("answers/crossed.json"),
        "stool" => include_str!("answers/stool.json"),
        "holes" => include_str!("answers/holes.json"),
        "fittings" => include_str!("answers/fittings.json"),
        "flange" => include_str!("answers/flange.json"),
        "notch" => include_str!("answers/notch.json"),
        "joinery" => include_str!("answers/joinery.json"),
        "edged" => include_str!("answers/edged.json"),
        "components" => include_str!("answers/components.json"),
        _ => include_str!("answers/undercut.json"),
    };
    Record(serde_json::from_str(text).unwrap())
}

impl Record {
    fn ask(&self, command: &str, params: &Value) -> Result<Value, String> {
        let call = self.0.iter().find(|c| c["command"] == command && c["params"] == *params);
        let call = call.ok_or_else(|| format!("no answer to {command} {params}"))?;
        call["error"].as_str().map_or_else(|| Ok(call["answer"].clone()), |e| Err(e.into()))
    }
    fn setup(&self, p: Value) -> Result<job::Setup, String> {
        job::read_setup(&mut |c: &str, a: Value| self.ask(c, &a), &p)
    }
    fn change(&mut self, command: &str, by: impl Fn(&mut Value)) {
        self.0.iter_mut().filter(|c| c["command"] == command).for_each(|c| by(&mut c["answer"]));
    }
}

fn planned(s: &job::Setup, before: &[Value], op: &Value) -> Result<job::Path, String> {
    job::plan(s, op, &job::start(s, before, op))
}

/// The same with a tool that is long enough for anything.
fn long(kind: &str, number: i64, p: Value) -> Value {
    let mut op = op(kind, number, p);
    let d = op["tool"]["diameter"].clone();
    for (key, v) in [("flute_length", json!(40.0)), ("reach", json!(60.0)), ("shank", d)] {
        op["tool"][key] = v;
    }
    op
}

/// The places of a path, close together, with their heights.
fn places(moves: &[Move]) -> Vec<[f64; 3]> {
    let mut at = moves[0].to();
    let mut out = Vec::new();
    for m in moves {
        let to = m.to();
        let seg = match m {
            Move::Arc(_, c, cw, _) => cam::arc_seg(at, to, *c, *cw),
            _ => Seg { a: [at[0], at[1]], b: [to[0], to[1]], bulge: 0.0 },
        };
        let n = (seg.len() / 0.5).ceil().max(1.0) as usize;
        out.extend((1..=n).map(|k| k as f64 / n as f64).map(|t| {
            let p = seg.at(t);
            [p[0], p[1], at[2] + (to[2] - at[2]) * t]
        }));
        at = to;
    }
    out
}

/// The deepest that a cutter gets into a part, given by the height of its upper side anywhere.
fn into(path: &job::Path, top: &dyn Fn(P2) -> f64) -> f64 {
    let r = path.tool.diameter / 2.0 - 0.02;
    let around = |p: [f64; 3]| (0..96).map(move |k| add([p[0], p[1]], [(k as f64 / 96.0 * std::f64::consts::TAU).cos(), (k as f64 / 96.0 * std::f64::consts::TAU).sin()], r));
    places(&path.moves).into_iter().map(|p| around(p).map(top).fold(f64::MIN, f64::max) - p[2]).fold(f64::MIN, f64::max)
}

fn rounded(p: P2, b: [f64; 4], r: f64) -> bool {
    let d = [(b[0] + r - p[0]).max(p[0] - b[2] + r).max(0.0), (b[1] + r - p[1]).max(p[1] - b[3] + r).max(0.0)];
    p[0] > b[0] && p[0] < b[2] && p[1] > b[1] && p[1] < b[3] && d[0].hypot(d[1]) < r.max(1e-9)
}

fn outline(s: &job::Setup) -> &Loop {
    let all: Vec<_> = s.model.features.iter().filter(|f| f.kind == Kind::Outline).collect();
    assert_eq!(all.len(), 1);
    &all[0].contour
}

fn close(a: f64, b: f64, by: f64) {
    assert!((a - b).abs() < by, "{a} and not {b}");
}

/// How high the block with chamfers on both sides is, seen from above.
fn below(p: P2) -> f64 {
    let open = dist(p, [30.0, 40.0]) < 8.0 || dist(p, [105.0, 40.0]) < 4.0 || rounded(p, [60.0, 30.0, 90.0, 50.0], 0.0);
    if rounded(p, [0.0, 0.0, 120.0, 80.0], 10.0) && !open { 19.0 } else { f64::MIN }
}

#[test]
fn a_part_chamfered_on_both_sides_is_cut_out() {
    let s = record("below").setup(json!({})).unwrap();
    // The outline is that of the middle, from the edges themselves: four lines and four arcs.
    let l = outline(&s);
    assert_eq!((l.0.len(), l.0.iter().filter(|s| s.is_arc()).count()), (8, 4));
    close(l.area(), 9600.0 - (4.0 - std::f64::consts::PI) * 100.0, 1e-3);
    assert!(s.model.issues.iter().any(|i| i.contains("nicht gefräst")), "{:?}", s.model.issues);
    for tabs in [0, 4] {
        let path = planned(&s, &[], &long("contour", 1, json!({"tabs": tabs, "tab_height": 2.0}))).unwrap();
        assert!(into(&path, &below) < 0.01);
        // Close along the wall, all around.
        let away = places(&path.moves).into_iter().filter(|p| p[2] < 0.0).map(|p| l.nearest([p[0], p[1]]).0).fold(0.0, f64::max);
        close(away, 3.0, 0.02);
        // Below the chamfer a tab would hold nothing.
        let high: Vec<f64> = places(&path.moves).windows(2).filter(|w| w[0][2] < 0.0 && w[1][2] > 0.5 && w[1][2] < 15.0).map(|w| w[1][2]).collect();
        assert_eq!(high.len(), tabs, "{high:?}");
        assert!(high.iter().all(|z| *z > 2.8 && *z < 3.1), "{high:?}");
        assert_eq!(path.warnings.iter().any(|w| w.contains("Haltestege sind deshalb 2.8 mm hoch") || w.contains("Haltestege sind deshalb 2.9 mm hoch")), tabs > 0, "{:?}", path.warnings);
    }
}

#[test]
fn picks_on_what_stands_back_below_mean_the_outline() {
    let s = record("below").setup(json!({})).unwrap();
    let whole = planned(&s, &[], &long("contour", 1, json!({"tabs": 0}))).unwrap().moves.len();
    // The lower edge, the chamfer, the edge above it, the wall, and the upper edge of the wall.
    for p in [[60.0, 1.0, 0.0], [60.0, 0.5, 0.5], [60.0, 0.0, 1.0], [0.0, 30.0, 9.0], [60.0, 0.0, 19.0], [110.0 + 9.0 * 0.6, 70.0 + 9.0 * 0.8, 0.0]] {
        let path = planned(&s, &[], &long("contour", 1, json!({"tabs": 0, "picks": [{"point": p}]}))).unwrap_or_else(|e| panic!("{p:?}: {e}"));
        assert_eq!(path.moves.len(), whole, "{p:?}");
    }
    // The slot and the holes the same way, each by its lower edge.
    for (p, c, size) in [([39.0, 40.0, 0.0], [30.0, 40.0], 8.0), ([75.0, 29.0, 0.0], [75.0, 40.0], 18.1), ([112.0, 40.0, 0.0], [105.0, 40.0], 4.0)] {
        let path = planned(&s, &[], &long("contour", 1, json!({"tabs": 0, "picks": [{"point": p}]}))).unwrap_or_else(|e| panic!("{p:?}: {e}"));
        assert!(into(&path, &below) < 0.01);
        assert!(places(&path.moves).iter().filter(|q| q[2] < 10.0).all(|q| dist([q[0], q[1]], c) < size));
    }
    // Where nothing is over it a wall is not the outline's.
    let s = record("stool").setup(json!({})).unwrap();
    let low = |p: [f64; 3]| places(&planned(&s, &[], &long("contour", 1, json!({"tabs": 0, "picks": [{"point": p}]}))).unwrap().moves).iter().map(|p| p[2]).fold(f64::MAX, f64::min);
    close(low([20.0, 40.0, 26.0]), 20.0, 1e-6);
    close(low([10.0, 40.0, 5.0]), -0.2, 1e-6);
}

#[test]
fn openings_narrower_higher_up_are_cut_as_narrow() {
    let s = record("below").setup(json!({})).unwrap();
    let mut open: Vec<f64> = s.model.features.iter().filter(|f| f.kind == Kind::Cutout).map(|f| f.contour.area()).collect();
    open.sort_by(f64::total_cmp);
    let pi = std::f64::consts::PI;
    assert_eq!(open.len(), 3, "{open:?}");
    for (a, b) in open.iter().zip([16.0 * pi, 64.0 * pi, 600.0]) {
        close(*a, b, 0.01);
    }
    let round = s.model.features.iter().filter(|f| f.kind == Kind::Cutout && f.contour.circle().is_some()).count();
    assert_eq!(round, 2);
    for number in [1, 2] {
        let path = planned(&s, &[], &long("pocket", number, json!({"picks": [{"point": [30.0 + 8.0, 40.0, 9.0]}, {"point": [60.0, 40.0, 9.0]}]}))).unwrap();
        assert!(into(&path, &below) < 0.01);
    }
    // The hole that is stepped below is drilled through.
    let path = planned(&s, &[], &long("drill", 9, json!({}))).unwrap();
    assert!(path.moves.iter().any(|m| m.to()[2] < 0.0));
}

#[test]
fn a_part_rounded_below_is_cut_out() {
    let s = record("rounded").setup(json!({})).unwrap();
    let l = outline(&s);
    assert_eq!(l.0.len(), 4);
    close(l.area(), 9600.0, 1e-3);
    let path = planned(&s, &[], &long("contour", 1, json!({"tabs": 4}))).unwrap();
    assert!(into(&path, &|p| if rounded(p, [0.0, 0.0, 120.0, 80.0], 0.0) { 20.0 } else { f64::MIN }) < 0.01);
    let high = places(&path.moves).windows(2).filter(|w| w[0][2] < 0.0 && w[1][2] > 0.5 && w[1][2] < 15.0).map(|w| w[1][2]).fold(f64::MAX, f64::min);
    // 0.15 mm from the wall the rounding is 2.06 mm high; the tab stands 2 mm above that.
    close(high, 4.06, 0.05);
}

/// The two crossing boards, one with a round end and the other with a slanting one.
fn crossed(p: P2) -> f64 {
    let round = p[0] > -18.0 || (p[1] > 52.0 && p[1] < 68.0) || dist(p, [-18.0, if p[1] < 60.0 { 52.0 } else { 68.0 }]) < 12.0;
    if rounded(p, [-30.0, 40.0, 70.0, 80.0], 0.0) && round { 20.0 } else if rounded(p, [0.0, 0.0, 40.0, 120.0], 0.0) { 10.0 } else { f64::MIN }
}

#[test]
fn no_cross_section_is_as_large_as_the_whole() {
    let s = record("crossed").setup(json!({})).unwrap();
    let l = outline(&s);
    close(l.area(), 4800.0 + 4000.0 - 1600.0 - (4.0 - std::f64::consts::PI) * 72.0, 1e-3);
    assert_eq!(l.0.iter().filter(|s| s.is_arc()).count(), 2);
    assert!((0..60).all(|i| (0..70).all(|k| {
        let p = [-40.0 + 2.01 * i as f64, -10.0 + 2.01 * k as f64];
        l.nearest(p).0 < 0.01 || l.contains(p) == (crossed(p) > 0.0)
    })));
    let path = planned(&s, &[], &long("contour", 1, json!({"tabs": 0}))).unwrap();
    assert!(into(&path, &crossed) < 0.01);
}

fn stool(p: P2) -> f64 {
    if rounded(p, [20.0, 15.0, 60.0, 45.0], 0.0) { 28.0 } else if rounded(p, [0.0, 0.0, 80.0, 60.0], 0.0) { 20.0 } else { f64::MIN }
}

#[test]
fn roughing_goes_past_an_undercut() {
    for (name, down, top) in [("stool", -20.0, &stool as &dyn Fn(P2) -> f64), ("undercut", -12.0, &|p| if rounded(p, [0.0, 0.0, 50.0, 30.0], 0.0) { 12.0 } else { f64::MIN })] {
        let s = record(name).setup(json!({"stock_top": 1.0})).unwrap();
        for kind in ["rough", "adaptive3d"] {
            let path = planned(&s, &[], &long(kind, 1, json!({"bottom": down, "wall_stock": 0.0, "floor_stock": 0.0}))).unwrap_or_else(|e| panic!("{name} {kind}: {e}"));
            assert!(into(&path, top) < 0.01, "{name} {kind}");
            // Down to the lower side, and next to the widest place.
            let low: Vec<f64> = places(&path.moves).into_iter().filter(|p| p[2] < 0.1).map(|p| outline(&s).nearest([p[0], p[1]]).0).collect();
            assert!(!low.is_empty() && low.iter().copied().fold(f64::MAX, f64::min) < 3.2, "{name} {kind}");
            let mut stock = sim::Stock::new(s.stock, 0.0, s.stock_top, s.model.bottom, 500);
            stock.cut(&path.tool, &path.moves).unwrap();
        }
    }
}

/// The plate with many holes: which of them is at a point, if any.
fn hole(p: P2) -> Option<P2> {
    let near = |first: P2, count: [f64; 2], from: f64| {
        let at = |k: usize, step: f64| ((p[k] - first[k]) / step).round().clamp(from, count[k] - 1.0);
        let c = [first[0] + 30.0 * at(0, 30.0), first[1] + 26.7 * at(1, 26.7)];
        (dist(p, c) < 4.0).then_some(c)
    };
    let corner = |c: &P2| (c[0] < 20.0 || c[0] > 580.0) && (c[1] < 20.0 || c[1] > 380.0);
    near([15.0, 13.0], [20.0, 15.0], 0.0).filter(|c| !corner(c)).or_else(|| near([30.0, 26.35], [4.0, 4.0], 2.0))
}

fn holes(p: P2) -> f64 {
    if !rounded(p, [0.0, 0.0, 600.0, 400.0], 20.0) || hole(p).is_some() { f64::MIN } else if rounded(p, [560.0, 100.0, 601.0, 300.0], 0.0) { 10.0 } else { 18.0 }
}

#[test]
fn a_plate_with_three_hundred_holes() {
    let s = record("holes").setup(json!({})).unwrap();
    assert!(s.model.issues.is_empty(), "{:?}", s.model.issues);
    assert!(s.model.tolerance <= 0.03);
    let round: Vec<(P2, f64)> = s.model.features.iter().filter(|f| f.kind == Kind::Cutout).filter_map(|f| f.contour.circle()).collect();
    assert_eq!(round.len(), 300);
    assert!(round.iter().all(|(c, r)| (r - 4.0).abs() < 1e-6 && hole(*c).is_some_and(|h| dist(h, *c) < 1e-6)));
    // The mesh the check uses is the plate itself, everywhere.
    let mut wrong = 0;
    for i in 0..2000 {
        for k in 0..60 {
            let p = [0.1 + 0.2999 * i as f64, 1.03 + 6.67 * k as f64 + 0.0031 * i as f64];
            let near = (0..8).any(|a| holes(add(p, [(a as f64 * 0.785).cos(), (a as f64 * 0.785).sin()], 0.03)) != holes(p));
            wrong += usize::from(!near && (s.part.height(p, 1e-3, solidcraft_cnc::drop::Shape::Flat, f64::MIN) - holes(p)).abs() > 1e-6);
        }
    }
    assert_eq!(wrong, 0);
    for (kind, number, p) in [("pocket", 1, json!({})), ("contour", 1, json!({"tabs": 4})), ("contour", 2, json!({"tabs": 0, "picks": [{"point": [15.0, 13.0 + 26.7 + 4.0, 5.0]}]}))] {
        let path = planned(&s, &[], &long(kind, number, p)).unwrap();
        assert!(into(&path, &holes) < 0.01, "{kind}");
    }
    let mut drill = long("drill", 9, json!({}));
    drill["tool"]["diameter"] = json!(8.0);
    assert_eq!(planned(&s, &[], &drill).unwrap().moves.iter().filter(|m| m.to()[2] < 0.0).count(), 300);
}

#[test]
fn the_check_of_a_plate_with_many_holes_is_not_blind() {
    let s = record("holes").setup(json!({})).unwrap();
    let t: Tool = solidcraft_cnc::library::read(&tool(1)).unwrap();
    let c = [15.0, 39.7];
    // Around in a hole with a 6 mm cutter, by its rim's distance from the axis.
    let around = |rim: f64| -> Result<(), String> {
        let at = |k: usize| add(c, [(k as f64 * 0.0873).cos(), (k as f64 * 0.0873).sin()], rim - 3.0);
        let mut moves = vec![Move::Rapid([at(0)[0], at(0)[1], 25.0])];
        moves.extend((0..=72).map(|k| Move::Line([at(k)[0], at(k)[1], -0.2], 500.0)));
        cam::check("Loch", &t, &moves, &s.part, s.model.top, s.model.tolerance, 0.0, &[])
    };
    around(4.0).unwrap();
    assert!(around(4.1).is_err());
}

#[test]
fn curved_surfaces_read_less_finely_are_named() {
    let s = record("edged").setup(json!({})).unwrap();
    assert!(s.model.tolerance > 0.03 && s.model.tolerance <= 0.1);
    assert!(s.model.issues.iter().any(|i| i.contains("0.08 mm genau")), "{:?}", s.model.issues);
    // The rounded edge itself, 6 mm wide, as high as it is.
    let top = |p: P2| {
        let d = p[0].min(300.0 - p[0]).min(p[1]).min(300.0 - p[1]);
        let near = [0, 1].map(|k| ((p[k] - 17.0) / 38.0).round().clamp(0.0, 7.0) * 38.0 + 17.0);
        if d < 0.0 || dist(p, near) < 4.0 { f64::MIN } else if d < 6.0 { 12.0 + (36.0 - (6.0 - d).powi(2)).sqrt() } else { 18.0 }
    };
    for (kind, number) in [("pocket", 1), ("contour", 1)] {
        let path = planned(&s, &[], &long(kind, number, json!({"tabs": 0}))).unwrap();
        assert!(into(&path, &top) < 0.01, "{kind}");
    }
}

#[test]
fn what_no_mesh_is_fine_enough_for_is_refused() {
    let mut r = record("holes");
    // As if one of the holes were round in a way that only the mesh describes.
    r.change("model.faces", |f| {
        let faces = f["faces"].as_array_mut().unwrap();
        let hole = faces.iter_mut().find(|f| f["surface_type"] == "cylinder" && f["cylinder"]["radius"] == 4.0).unwrap();
        hole["surface_type"] = json!("spline");
        hole["cylinder"] = Value::Null;
    });
    let why = r.setup(json!({})).err().unwrap();
    assert!(why.contains("unterdrücken") && why.contains("teilen"), "{why}");
    let mut r = record("holes");
    r.0.retain(|c| c["command"] != "model.mesh" || c["error"].is_string());
    r.0.iter_mut().filter(|c| c["command"] == "model.mesh").for_each(|c| c["params"]["tolerance"] = json!(9.0));
    let bad = json!("error: invalid parameters for `model.mesh`: mesh exceeds the plugin transfer budget: 99999 triangles, at most 16384");
    for t in [0.01, 0.03, 0.08, 0.15, 0.5, 2.0] {
        r.0.push(json!({"command": "model.mesh", "params": {"body": "Lochplatte", "tolerance": t}, "error": bad}));
    }
    let why = r.setup(json!({})).err().unwrap();
    assert!(why.contains("unterdrücken") && why.contains("teilen"), "{why}");
}

/// A turn by `angle` degrees, then a move by `by`.
fn moved(p: P2, angle: f64, by: P2) -> P2 {
    let (s, c) = angle.to_radians().sin_cos();
    [c * p[0] - s * p[1] + by[0], s * p[0] + c * p[1] + by[1]]
}

#[test]
fn bodies_in_components_are_milled_where_they_lie() {
    let r = record("components");
    let lies = [
        ("Winkel", 30.0, [100.0, 20.0]),
        ("Winkel (Teil:2)", 30.0, [100.0, 140.0]),
        ("Winkel (Teil:3)", 120.0, [220.0, 20.0]),
        ("Klotz", 30.0, [100.0, 20.0]),
        ("Klotz (Teil:2/Klotz:1)", 30.0, [100.0, 140.0]),
        ("Klotz (Teil:3/Klotz:1)", 120.0, [220.0, 20.0]),
        // Turned on its place.
        ("Platz", 90.0, [-80.0, -80.0]),
        ("Lose", 0.0, [0.0, 0.0]),
    ];
    for (name, angle, by) in lies {
        let s = r.setup(json!({"parts": [{"type": "body", "name": name}]})).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(s.model.issues.is_empty(), "{:?}", s.model.issues);
        let own = |p: P2| moved([p[0] - by[0], p[1] - by[1]], -angle, [0.0, 0.0]);
        let (part, pocket, floor): ([f64; 4], [f64; 4], f64) = match name.split(' ').next().unwrap() {
            "Winkel" => ([0.0, 0.0, 60.0, 40.0], [5.0, 5.0, 25.0, 17.0], 6.0),
            "Klotz" => ([0.0, 50.0, 20.0, 64.0], [2.0, 52.0, 8.0, 58.0], 8.0),
            "Platz" => ([-20.0, -100.0, 20.0, -60.0], [-15.0, -95.0, -3.0, -87.0], 6.0),
            _ => ([200.0, -100.0, 220.0, -80.0], [0.0; 4], 0.0),
        };
        let top = |p: P2| {
            let q = own(p);
            if !rounded(q, part, 0.0) || part[2] == 60.0 && dist(q, [50.0, 30.0]) < 4.0 { f64::MIN } else if rounded(q, pocket, 0.0) { floor } else { 12.0 }
        };
        let path = planned(&s, &[], &long("contour", 1, json!({"tabs": 0}))).unwrap();
        assert!(into(&path, &top) < 0.01, "{name}");
        let middle = moved([(part[0] + part[2]) / 2.0, (part[1] + part[3]) / 2.0], angle, by);
        let b = outline(&s).bbox();
        assert!(dist([(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0], middle) < 0.01, "{name}");
        if pocket[2] != 0.0 {
            let path = planned(&s, &[], &long("pocket", 2, json!({}))).unwrap();
            assert!(into(&path, &top) < 0.01, "{name}");
            assert!(s.model.features.iter().any(|f| f.kind == Kind::Pocket && (f.contour.area() - (pocket[2] - pocket[0]) * (pocket[3] - pocket[1])).abs() < 1e-3), "{name}");
        }
    }
    // All of them on one sheet.
    let s = r.setup(json!({})).unwrap();
    assert_eq!(s.model.features.iter().filter(|f| f.kind == Kind::Outline).count(), 8);
    assert_eq!(s.model.features.iter().filter(|f| f.kind == Kind::Pocket).count(), 7);
}

#[test]
fn a_place_that_does_not_fit_is_refused() {
    let part = || json!({"parts": [{"type": "body", "name": "Platz"}]});
    let mut r = record("components");
    // The component as if it had not been turned: its box is the same.
    r.change("component.list", |a| {
        for c in a["components"].as_array_mut().unwrap() {
            for o in c["occurrences"].as_array_mut().unwrap() {
                o.as_object_mut().unwrap().remove("transform");
            }
        }
    });
    let why = r.setup(part()).err().unwrap();
    assert!(why.contains("Komponente") && why.contains("Kanten"), "{why}");
    // Without the list nothing is known about it.
    r.0.retain(|c| c["command"] != "component.list");
    assert!(r.setup(part()).err().unwrap().contains("Komponente"));
    assert!(r.setup(json!({"parts": [{"type": "body", "name": "Winkel (Teil:2)"}]})).is_err());
    // A design without components is never asked for them.
    let r = record("below");
    let mut asked = Vec::new();
    let run = &mut |c: &str, a: Value| {
        asked.push(c.to_string());
        r.ask(c, &a)
    };
    model::read(run, &["Beidseitig".to_string()], model::Frame::facing("+Z").unwrap()).unwrap();
    assert!(!asked.iter().any(|c| c == "component.list"));
}

#[test]
fn borders_of_what_triangles_cover() {
    // Two squares side by side, one in the hole of a frame, and a corner that touches only.
    let square = |x: f64, y: f64, s: f64| [[[x, y], [x + s, y], [x + s, y + s]], [[x, y], [x + s, y + s], [x, y + s]]];
    let mut t: Vec<[P2; 3]> = Vec::new();
    for (x, y) in [(0.0, 0.0), (1.0, 0.0), (2.0, 0.0), (0.0, 1.0), (2.0, 1.0), (0.0, 2.0), (1.0, 2.0), (2.0, 2.0)] {
        t.extend(square(x, y, 1.0));
    }
    t.extend(square(1.25, 1.25, 0.5));
    t.extend(square(3.0, 3.0, 1.0));
    // Over an edge, halfway.
    t.extend(square(2.5, 0.25, 1.0));
    let (l, _) = shadow(&t).unwrap();
    let mut areas: Vec<f64> = l.iter().map(Loop::area).collect();
    areas.sort_by(f64::total_cmp);
    assert_eq!(areas.len(), 4, "{areas:?}");
    for (a, b) in areas.iter().zip([-1.0, 0.25, 1.0, 9.5]) {
        close(*a, b, 1e-6);
    }
}

#[test]
fn what_lies_above_can_be_read_at_any_height() {
    for name in ["plate", "board", "curved", "corners"] {
        for side in ["+Z", "-Z", "-Y"] {
            let s = open(name).setup(json!({"side": side}));
            let (b, t) = (s.model.bottom, s.model.top);
            let mut last = 0.0;
            for k in 1..=60 {
                let z = t - (t - b) * k as f64 / 60.0;
                let l = model::above(&s.model.triangles, z, s.model.tolerance).unwrap_or_else(|e| panic!("{name} {side}: {e}"));
                let area: f64 = l.iter().map(Loop::area).sum();
                // Going down it only grows.
                assert!(area > last - 0.02 * l.iter().map(Loop::length).sum::<f64>(), "{name} {side} {z}: {last} {area}");
                last = area;
            }
        }
    }
}

/// The joiner's plate from above.
fn joinery(p: P2) -> f64 {
    if !rounded(p, [0.0, 0.0, 300.0, 240.0], 15.0) {
        return f64::MIN;
    }
    let near = |k: usize, most: f64| 25.0 + 27.0 * ((p[k] - 25.0) / 27.0).round().clamp(0.0, most);
    let d = dist(p, [near(0, 8.0), near(1, 7.0)]);
    if dist(p, [300.0, 90.0]) < 20.0 {
        9.0
    } else if dist(p, [308.0, 180.0]) < 24.0 {
        12.0
    } else if d < 4.0 {
        f64::MIN
    } else {
        13.0 + d.min(5.0)
    }
}

#[test]
fn a_plate_with_many_chamfered_holes_dowel_holes_and_round_recesses_is_read() {
    let s = record("joinery").setup(json!({})).unwrap();
    assert_eq!(s.model.features.iter().filter(|f| f.kind == Kind::Cutout && f.contour.circle().is_some()).count(), 72);
    assert_eq!(s.model.chamfers.len(), 72);
    assert!(s.model.tolerance <= 0.1);
    let (mut looked, mut wrong) = (0, Vec::new());
    for k in 0..60_000 {
        let p = [(k % 300) as f64 + 0.37, (k / 300) as f64 * 1.2 + 0.41];
        let want = joinery(p);
        // Not where an edge is within the mesh's exactness.
        if [[0.05, 0.0], [-0.05, 0.0], [0.0, 0.05], [0.0, -0.05]].iter().any(|d| (joinery(add(p, *d, 1.0)) - want).abs() > 0.06) {
            continue;
        }
        looked += 1;
        let got = s.part.height(p, 1e-3, solidcraft_cnc::drop::Shape::Flat, f64::MIN);
        if (got - want).abs() > 0.03 {
            wrong.push((p, got, want));
        }
    }
    assert!(looked > 55_000 && wrong.is_empty(), "{looked} {} {:?}", wrong.len(), &wrong[..wrong.len().min(4)]);
    // It can be milled as well.
    for op in [long("pocket", 1, json!({})), long("contour", 1, json!({}))] {
        assert!(into(&planned(&s, &[], &op).unwrap(), &joinery) < 0.05);
    }
}

#[test]
fn upright_holes_that_meet_holes_from_the_side_are_read() {
    let start = std::time::Instant::now();
    let holes = [([40.0, 40.0], 5.0), ([160.0, 50.0], 10.0), ([200.0, 50.0], 2.5)];
    let s = record("fittings").setup(json!({})).unwrap();
    assert!(s.model.issues.is_empty(), "{:?}", s.model.issues);
    assert_eq!(outline(&s).0.len(), 4);
    for (c, r) in holes {
        assert!(s.model.features.iter().any(|f| f.kind == Kind::Cutout && f.contour.circle().is_some_and(|(k, q)| dist(k, c) < 1e-6 && (q - r).abs() < 1e-6)), "{c:?}");
    }
    let top = |p: P2| {
        let blind = [([80.0, 40.0], 5.0), ([120.0, 34.0], 7.5)].iter().any(|(c, r)| dist(p, *c) < *r);
        if !rounded(p, [0.0, 0.0, 240.0, 100.0], 0.0) || holes.iter().any(|(c, r)| dist(p, *c) < *r) { f64::MIN } else if blind { 6.0 } else { 19.0 }
    };
    for op in [long("contour", 1, json!({})), long("pocket", 1, json!({})), long("rough", 1, json!({})), long("adaptive3d", 1, json!({}))] {
        assert!(into(&planned(&s, &[], &op).unwrap(), &top) < 0.02, "{}", op["kind"]);
    }
    // From the side that the bolts come from.
    let s = record("fittings").setup(json!({"side": "-Y"})).unwrap();
    assert!(s.model.issues.iter().all(|i| !i.contains("Umriss")), "{:?}", s.model.issues);
    let s = record("flange").setup(json!({})).unwrap();
    assert!(s.model.issues.is_empty(), "{:?}", s.model.issues);
    assert!(outline(&s).circle().is_some_and(|(_, r)| (r - 40.0).abs() < 1e-6));
    assert!(start.elapsed().as_secs() < 60);
}

#[test]
fn a_small_notch_in_a_large_plate_and_a_chamfered_slot_are_followed() {
    let s = record("notch").setup(json!({})).unwrap();
    assert_eq!(outline(&s).0.len(), 4);
    assert!(s.model.issues.iter().any(|i| i.contains("unten schmaler")), "{:?}", s.model.issues);
    let slots: Vec<_> = s.model.features.iter().filter(|f| f.kind == Kind::Cutout).collect();
    assert_eq!(slots.len(), 2);
    for f in slots {
        let b = f.contour.bbox();
        close(b[3] - b[1], 12.0, 1e-6);
        assert!(f.contour.0.len() <= 6, "{}", f.contour.0.len());
    }
    let slot = |p: P2| [100.0, 200.0].iter().any(|y| dist(p, [p[0].clamp(100.0, 140.0), *y]) < 6.0);
    let top = |p: P2| if !rounded(p, [0.0, 0.0, 500.0, 300.0], 0.0) || slot(p) { f64::MIN } else { 18.0 };
    // A cutter as wide as the slots.
    let mut wide = long("pocket", 1, json!({"picks": [{"type": "edge", "body": "Kerbe", "index": 0, "point": [120.0, 94.0, 18.0]}]}));
    wide["tool"]["diameter"] = json!(12.0);
    for op in [long("contour", 1, json!({})), wide] {
        assert!(into(&planned(&s, &[], &op).unwrap(), &top) < 0.01);
    }
}
