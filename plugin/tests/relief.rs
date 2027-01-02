//! Freed inner corners, and the controller's outputs.

mod common;
#[path = "common/shapes.rs"]
mod shapes;

use common::*;
use solidcraft_cnc::cam::Move;
use solidcraft_cnc::{geom::*, job, sim::Stock};
use serde_json::{json, Value};
use shapes::{block, bulged, pocket, rect, window};

/// The sharp inner corners of the test part: where, the floor, and the angle.
const POCKETS: [(P2, f64, f64); 10] = [
    ([10.0, 24.0], 5.0, 90.0),
    ([60.0, 24.0], 5.0, 90.0),
    ([60.0, 64.0], 5.0, 90.0),
    ([10.0, 64.0], 5.0, 90.0),
    ([36.0, 44.0], 5.0, 90.0),
    ([120.0, 20.0], 6.0, 90.0),
    ([120.0, 40.0], 6.0, 90.0),
    ([70.0, 10.0], 7.0, 90.0),
    ([70.0, 30.0], 7.0, 60.0),
    ([104.641, 10.0], 7.0, 30.0),
];
const OUTLINE: [P2; 3] = [[100.0, 60.0], [30.0, 14.0], [46.0, 14.0]];

fn with(kind: &str, d: f64, more: Value) -> Value {
    let mut p = json!({"relief": "Alle Innenecken", "tabs": 0});
    more.as_object().unwrap().iter().for_each(|(k, v)| p[k] = v.clone());
    let mut op = op(kind, 1, p);
    for (key, value) in [("number", 77.0), ("diameter", d), ("shank", d), ("reach", 60.0), ("flute_length", 40.0), ("step_down", 2.0)] {
        op["tool"][key] = json!(value);
    }
    op
}

/// Everything that is cut, in order.
struct Cuts(Vec<job::Path>);

fn run(s: &job::Setup, before: &[Value], op: &Value) -> (job::Path, Cuts) {
    let start = job::start(s, before, op);
    let path = job::plan(s, op, &start).unwrap_or_else(|e| panic!("{}: {e}", op["p"]));
    let mut all: Vec<job::Path> = job::plan_all(s, before).into_iter().map(|(_, p)| p.unwrap()).collect();
    all.push(job::plan(s, op, &start).unwrap());
    let mut stock = Stock::new(s.stock, 0.0, s.stock_top, s.model.bottom, 1000);
    all.iter().for_each(|p| stock.cut(&p.tool, &p.moves).unwrap_or_else(|e| panic!("{}: {e}", op["p"])));
    (path, Cuts(all))
}

/// How much of the room near a corner, within the part's faces, still stands above `floor`, in mm².
fn standing(s: &job::Setup, cuts: &Cuts, corner: P2, floor: f64) -> f64 {
    const CELL: f64 = 0.05;
    let mut stock = Stock { origin: [corner[0] - 2.5, corner[1] - 2.5], cell: CELL, nx: 100, ny: 100, heights: vec![s.stock_top; 10_000], bottom: s.model.bottom, top: s.stock_top };
    // Rapid moves were looked at on the whole sheet.
    cuts.0.iter().for_each(|p| stock.cut(&p.tool, &p.moves).unwrap_or_default());
    let room = |c: P2| (0..8).all(|k| {
        let (y, x) = (f64::from(k) * std::f64::consts::FRAC_PI_4).sin_cos();
        s.part.height(add(c, [x, y], 0.75 * CELL), 1e-3, solidcraft_cnc::drop::Shape::Flat, s.model.bottom) < floor + 0.01
    });
    (0..stock.heights.len()).filter(|k| stock.heights[*k] > floor + 0.02 && room(stock.center(k % 100, k / 100))).count() as f64 * CELL * CELL
}

/// How far into the part, sideways, anything is cut, and where.
fn deepest(s: &job::Setup, path: &job::Path) -> f64 {
    path.freed.iter().map(|k| dist(k.at, k.end) * k.into).fold(0.0, f64::max).max(if path.freed.is_empty() { 0.0 } else { s.model.tolerance })
}

#[test]
fn every_way_of_cutting_a_wall_frees_its_corners() {
    let s = open("corners").setup(json!({}));
    for d in [3.0, 6.0] {
        for more in [
            json!({}),
            json!({"direction": "Gegenlauf"}),
            json!({"entry": "Senkrecht"}),
            json!({"work": job::BOTH}),
            json!({"work": job::BOTH, "finish_down": 3.0, "finish_passes": 2}),
            json!({"work": job::BOTH, "lead_in": "Bogen", "lead_out": "Gerade", "overlap": 4.0}),
            json!({"lead_out": "Bogen", "overlap": 1.0}),
            json!({"lead_in": "Gerade", "lead_out": "Keine"}),
            json!({"step_down": 7.0}),
        ] {
            for kind in ["pocket", "adaptive2d"] {
                let (path, stock) = run(&s, &[], &with(kind, d, more.clone()));
                for (corner, floor, angle) in POCKETS {
                    let left = standing(&s, &stock, corner, floor);
                    // 30 degrees is less than the least angle.
                    let what = format!("{kind} D{d} {more} at {corner:?}: {left} mm² stand");
                    assert!(if angle < 45.0 { left > 0.5 } else { left < 0.03 }, "{what}");
                }
                assert_eq!(path.freed.len(), POCKETS.len() - 1, "{kind} D{d} {more}");
                assert!(deepest(&s, &path) < 0.51 * d / 2.0);
            }
            let (path, stock) = run(&s, &[], &with("contour", d, more.clone()));
            for corner in OUTLINE {
                let left = standing(&s, &stock, corner, s.model.bottom);
                assert!(left < 0.03, "contour D{d} {more} at {corner:?}: {left}");
            }
            // The cutter of 3 mm gets into the corner rounded with 2 mm.
            assert_eq!(path.freed.len(), if d > 4.0 { 4 } else { 3 }, "D{d} {more}");
            let round = [20.0 - 2.0 + 2.0 * 0.5_f64.sqrt(), 70.0 + 2.0 - 2.0 * 0.5_f64.sqrt()];
            assert!(standing(&s, &stock, round, s.model.bottom) < 0.03);
        }
    }
}

#[test]
fn corners_stay_without_and_after_roughing() {
    let s = open("corners").setup(json!({}));
    for more in [json!({"relief": "Keine"}), json!({"work": job::ROUGH})] {
        for kind in ["pocket", "contour"] {
            let (path, stock) = run(&s, &[], &with(kind, 6.0, more.clone()));
            assert!(path.freed.is_empty());
            if kind == "pocket" {
                assert!(standing(&s, &stock, POCKETS[0].0, 5.0) > 1.0);
            }
        }
    }
    // Finishing with a cutter of its own frees them.
    let (path, stock) = run(&s, &[with("pocket", 6.0, json!({"work": job::ROUGH}))], &with("pocket", 4.0, json!({"work": job::FINISH})));
    assert_eq!(path.freed.len(), 9);
    assert!(standing(&s, &stock, POCKETS[1].0, 5.0) < 0.03);
}

#[test]
fn nothing_cuts_deeper_at_once_than_a_step() {
    // Finishing at full depth goes past a corner that still stands from top to bottom.
    let s = open("corners").setup(json!({}));
    for kind in ["pocket", "contour"] {
        let (path, _) = run(&s, &[], &with(kind, 6.0, json!({"work": job::BOTH})));
        let mut stock = Stock::new(s.stock, 0.0, s.stock_top, s.model.bottom, 1500);
        let (mut from, mut ways) = (path.moves[0].to(), 0);
        for m in &path.moves {
            let to = m.to();
            let on = |p: [f64; 3]| path.freed.iter().any(|k| dist(k.end, [p[0], p[1]]) < 1e-6);
            if matches!(m, Move::Line(..)) && on(to) {
                ways += 1;
                let high = stock.highest([to[0], to[1]], path.tool.diameter / 2.0 - 0.2);
                assert!(high - to[2] < 2.0 + 0.01, "{kind}: {high} down to {} at once", to[2]);
            }
            stock.cut(&path.tool, &[Move::Rapid([from[0], from[1], 50.0]), Move::Line(from, 1.0), *m]).unwrap_or_default();
            from = to;
        }
        assert!(ways >= 3 * path.freed.len(), "{kind}: {ways}");
    }
}

#[test]
fn picked_corners_alone_and_whatever_their_angle() {
    let s = open("corners").setup(json!({}));
    let pick = |p: P2, z: f64| json!({"type": "edge", "point": [p[0], p[1], z]});
    let chosen = |spots: Vec<Value>| with("pocket", 3.0, json!({"relief": "Gewählte Ecken", "relief_at": spots}));
    let (path, stock) = run(&s, &[], &chosen(vec![pick([104.641, 10.0], 9.0), pick([60.0, 64.0], 8.0)]));
    assert_eq!((path.freed.len(), path.warnings.len()), (2, 0), "{:?}", path.warnings);
    for (corner, floor, _) in POCKETS {
        let free = corner[0] == 60.0 && corner[1] == 64.0 || corner[0] > 104.0 && corner[0] < 105.0;
        assert_eq!(standing(&s, &stock, corner, floor) < 0.03, free, "{corner:?}");
    }
    // An outer corner, and one that belongs to the outline.
    let (path, _) = run(&s, &[], &chosen(vec![pick([45.0, 52.0], 9.0), pick([100.0, 60.0], 9.0), pick([60.0, 24.0], 9.0)]));
    assert_eq!(path.freed.len(), 1);
    assert!(path.warnings.iter().any(|w| w.starts_with("2 gewählte Ecke(n)")), "{:?}", path.warnings);
    let none = job::plan(&s, &chosen(vec![]), &job::Start::default()).err().unwrap();
    assert!(none.contains("keine Ecke gewählt"), "{none}");
    let wrong = with("pocket", 3.0, json!({"relief_min": 100, "relief_max": 60}));
    assert!(job::plan(&s, &wrong, &job::Start::default()).err().unwrap().contains("kleinste Winkel"));
}

#[test]
fn a_tab_in_a_corner_stays() {
    let s = open("corners").setup(json!({}));
    for work in [job::TO_SIZE, job::BOTH] {
        let spot = json!([{"type": "vertex", "point": [100.0, 60.0, 0.0]}]);
        let (path, stock) = run(&s, &[], &with("contour", 6.0, json!({"work": work, "tabs": 4, "tab_height": 3.0, "tab_spots": spot})));
        assert_eq!(path.freed.len(), 4);
        assert!(standing(&s, &stock, [100.0, 60.0], 3.0) < 0.03);
        assert!(standing(&s, &stock, [100.0, 60.0], 2.9) > 1.0, "{work}: the tab is gone");
        assert!(standing(&s, &stock, [30.0, 14.0], 0.0) < 0.03);
    }
}

#[test]
fn a_smaller_cutter_frees_what_a_larger_one_left() {
    let s = open("corners").setup(json!({}));
    let before = with("pocket", 10.0, json!({"relief": "Keine"}));
    let (path, stock) = run(&s, &[before], &with("pocket", 3.0, json!({"rest": true})));
    for (corner, floor, _) in &POCKETS[..9] {
        let left = standing(&s, &stock, *corner, *floor);
        assert!(left < 0.03, "{corner:?}: {left}");
    }
    assert!(path.moves.iter().all(|m| m.to()[2] >= 5.0 - 1e-6));
    // The same cutter once more finds only the corners.
    let before = with("adaptive2d", 6.0, json!({"relief": "Keine"}));
    let (_, stock) = run(&s, &[before], &with("adaptive2d", 6.0, json!({})));
    assert!(standing(&s, &stock, POCKETS[0].0, 5.0) < 0.03);
}

#[test]
fn corners_too_tight_for_the_cutter_are_named() {
    let s = open("corners").setup(json!({}));
    let warned = |d: f64, more: Value| {
        let (path, _) = run(&s, &[], &with("contour", d, more));
        path.warnings.iter().filter(|w| w.contains("Innenecke(n) werden nicht freigefräst")).cloned().collect::<Vec<_>>()
    };
    // The notch is 16 mm wide.
    assert_eq!(warned(20.0, json!({})), ["2 Innenecke(n) werden nicht freigefräst: Der Fräser ist dafür zu groß"]);
    assert!(warned(20.0, json!({"relief": "Keine"})).is_empty());
    assert!(warned(20.0, json!({"relief_max": 80})).is_empty());
    for d in [3.0, 6.0, 14.0] {
        assert!(warned(d, json!({})).is_empty(), "{d}");
        assert!(warned(d, json!({"relief_min": 20, "relief_max": 170, "work": job::BOTH, "finish_passes": 2})).is_empty(), "{d}");
    }
}

#[test]
fn finishing_after_roughing_does_not_take_corners_for_solid_material() {
    let s = open("corners").setup(json!({}));
    let triangle = json!([{"type": "face", "point": [75.0, 14.0, 7.0]}]);
    let op = |work: &str| with("pocket", 8.0, json!({"work": work, "picks": triangle, "step_down": 0.5}));
    let solid = |before: &[Value]| run(&s, before, &op(job::FINISH)).0.warnings.iter().any(|w| w.contains("volles Material"));
    assert!(!solid(&[op(job::ROUGH)]));
    assert!(solid(&[]));
}

/// A pick on a floor.
fn floor(x: f64, y: f64, z: f64) -> Value {
    json!([{"type": "face", "point": [x, y, z]}])
}

#[test]
fn corners_at_curved_walls_are_freed_by_their_own_angle() {
    // Segments of a circle, their straight side `h` radii above the middle.
    for (radius, h, d) in [(5.0, 0.6, 6.0), (10.0, 0.0, 6.0), (10.0, 0.0, 9.0), (20.0, 0.0, 8.0), (15.0, -0.4, 4.0), (15.0, -0.4, 6.0), (30.0, -0.4, 12.0)] {
        let half = (1.0_f64 - h * h).sqrt() * radius;
        let bulge = ((std::f64::consts::PI - f64::acos(h)) / 4.0).tan();
        let contour = bulged(&[([40.0 + half, 40.0 + h * radius], 0.0), ([40.0 - half, 40.0 + h * radius], bulge), ([40.0, 40.0 - radius], bulge)]);
        let s = block([80.0, 80.0, 12.0], vec![pocket(contour, 12.0, 6.0)]);
        for kind in ["pocket", "adaptive2d", "contour"] {
            let op = with(kind, d, json!({"picks": floor(40.0, 40.0 + h * radius - 0.5, 6.0)}));
            let what = format!("{kind} R{radius} {h} D{d}");
            let path = job::plan(&s, &op, &job::Start::default()).unwrap_or_else(|e| panic!("{what}: {e}"));
            assert_eq!((path.freed.len(), &path.warnings), (2, &vec![]), "{what}");
            for x in [40.0 - half, 40.0 + half] {
                let left = standing(&s, &Cuts(vec![job::plan(&s, &op, &job::Start::default()).unwrap()]), [x, 40.0 + h * radius], 6.0);
                assert!(left < 0.03, "{what}: {left} mm² stand");
            }
        }
    }
}

#[test]
fn a_wall_too_thin_for_two_freed_corners_is_named() {
    for (d, web, whole) in [(3.0, 0.8, false), (6.0, 1.5, false), (6.0, 2.0, true), (12.0, 3.0, false), (12.0, 4.0, true)] {
        let s = block([70.0, 50.0, 12.0], vec![pocket(rect(8.0, 8.0, 22.0, 25.0), 12.0, 2.0), pocket(rect(30.0 + web, 8.0, 25.0, 25.0), 12.0, 2.0)]);
        let one = |x: f64| with("pocket", d, json!({"picks": floor(x, 20.0, 2.0)}));
        let both = with("pocket", d, json!({"picks": [floor(20.0, 20.0, 2.0)[0], floor(45.0, 20.0, 2.0)[0]]}));
        // In one operation, and in two.
        for (before, op) in [(vec![], both), (vec![one(20.0)], one(45.0))] {
            let (path, cuts) = run(&s, &before, &op);
            let mut stock = window(&s, [29.5, 8.5], [30.5 + web, 32.5]);
            cuts.0.iter().for_each(|p| stock.cut(&p.tool, &p.moves).unwrap());
            let highest = |row: &[f64]| row.iter().copied().fold(f64::MIN, f64::max);
            assert_eq!(stock.heights.chunks(stock.nx).all(|row| highest(row) > 11.9), whole, "D{d}, {web} mm");
            assert_eq!(path.warnings.iter().any(|w| w.contains("dünne Wand")), !whole, "D{d}, {web} mm: {:?}", path.warnings);
        }
    }
    // The part's own edge.
    for (wall, whole) in [(0.8, false), (1.2, true)] {
        let s = block([70.0, 50.0, 12.0], vec![pocket(rect(8.0, 8.0, 62.0 - wall, 25.0), 12.0, 2.0)]);
        let (path, _) = run(&s, &[], &with("pocket", 6.0, json!({"picks": floor(20.0, 20.0, 2.0)})));
        assert_eq!(path.warnings.is_empty(), whole, "{wall} mm: {:?}", path.warnings);
    }
}

#[test]
fn corners_behind_a_narrow_ledge_are_freed_in_steps() {
    for (d, ledge, grooves) in [(6.0, 0.5, true), (6.0, 1.0, false), (8.0, 1.0, true), (12.0, 1.5, true)] {
        let lower = rect(10.0 + ledge, 10.0 + ledge, 40.0 - 2.0 * ledge, 40.0 - 2.0 * ledge);
        let s = block([70.0, 60.0, 18.0], vec![pocket(rect(10.0, 10.0, 40.0, 40.0), 18.0, 14.0), pocket(lower, 14.0, 4.0)]);
        let above = |relief: &str| with("pocket", d, json!({"relief": relief, "picks": floor(10.0 + ledge / 2.0, 30.0, 14.0)}));
        let op = with("pocket", d, json!({"picks": floor(30.0, 30.0, 4.0)}));
        let (path, _) = run(&s, &[above("Keine")], &op);
        let mut stock = Stock::new(s.stock, 0.0, s.stock_top, 0.0, 600);
        let before = job::plan_all(&s, &[above("Keine")]).remove(0).1.unwrap();
        stock.cut(&before.tool, &before.moves).unwrap();
        let mut at = path.moves[0].to();
        for m in &path.moves {
            let to = m.to();
            for k in path.freed.iter().filter(|k| dist([to[0], to[1]], k.end) < 1e-3) {
                let high = stock.highest(k.end, d / 2.0 - 0.2);
                assert!(high - to[2] < 2.05, "D{d}, {ledge} mm: {:.2} mm at once", high - to[2]);
            }
            stock.cut(&path.tool, &[Move::Line(at, 1.0), *m]).unwrap();
            at = to;
        }
        let named = |p: &job::Path| p.warnings.iter().any(|w| w.contains("Wand darüber"));
        assert_eq!(named(&path), grooves, "D{d}, {ledge} mm: {:?}", path.warnings);
        // Where the corners above were freed, the wall there is cut already.
        assert!(!named(&run(&s, &[above("Alle Innenecken")], &op).0), "D{d}, {ledge} mm");
    }
}

#[test]
fn rest_machining_frees_corners_on_a_large_sheet_too() {
    for (length, d) in [(1000.0, 2.0), (2000.0, 3.0)] {
        for k in 0..4 {
            let (x, y) = (10.0 + 0.37 * f64::from(k), 10.0 + 0.53 * f64::from(k));
            let s = block([length, 300.0, 12.0], vec![pocket(rect(x, y, 40.0, 30.0), 12.0, 6.0)]);
            let op = |more: Value| {
                let mut p = json!({"picks": floor(25.0, 25.0, 6.0)});
                more.as_object().unwrap().iter().for_each(|(k, v)| p[k] = v.clone());
                with("pocket", d, p)
            };
            let (path, cuts) = run(&s, &[op(json!({"relief": "Keine"}))], &op(json!({"rest": true})));
            assert_eq!(path.freed.len(), 4);
            for corner in [[x, y], [x + 40.0, y], [x + 40.0, y + 30.0], [x, y + 30.0]] {
                let left = standing(&s, &cuts, corner, 6.0);
                assert!(left < 0.03, "{length} mm, D{d}, {k}: {left} mm² stand at {corner:?}");
            }
        }
    }
}

#[test]
fn a_manual_offset_moves_the_freed_corner_along() {
    let s = open("corners").setup(json!({}));
    for offset in [-0.2, 0.3] {
        let (path, stock) = run(&s, &[], &with("pocket", 6.0, json!({"offset": offset})));
        assert_eq!(path.freed.len(), 9, "{offset}");
        let left = standing(&s, &stock, POCKETS[0].0, 5.0);
        assert!(if offset < 0.0 { left < 0.03 } else { left > 0.04 }, "{offset}: {left}");
    }
}

#[test]
fn rest_machining_cuts_through_where_a_step_ends_at_the_lower_side() {
    let s = open("corners").setup(json!({}));
    for (down, through) in [(1.0, 1.0), (4.0, 4.0), (2.0, 0.2)] {
        let rest = |more: Value| with("contour", 6.0, json!({"rest": true, "through": through, "step_down": down, "relief": more}));
        let (path, _) = run(&s, &[], &rest(json!("Alle Innenecken")));
        let deepest = |p: P2| path.moves.iter().map(Move::to).filter(|m| dist([m[0], m[1]], p) < 1e-3).map(|m| m[2]).fold(f64::MAX, f64::min);
        for k in &path.freed {
            assert!((deepest(k.at) + through).abs() < 1e-6 && (deepest(k.end) + through).abs() < 1e-6, "{down}: {}", deepest(k.end));
        }
        // Once more there is nothing left.
        let start = job::start(&s, &[rest(json!("Alle Innenecken"))], &rest(json!("Alle Innenecken")));
        assert!(job::plan(&s, &rest(json!("Alle Innenecken")), &start).is_err());
    }
}

/// The program's M words in order, S and names aside.
fn words(text: &str) -> Vec<&str> {
    text.lines().filter(|l| l.starts_with('M')).map(|l| &l[..3]).collect()
}

#[test]
fn outputs_are_on_only_while_their_operations_cut() {
    let mut h = open("plate");
    h.go("setup", json!({"stock_top": 1.0, "out1": "Beim Fräsen", "name": "a"}));
    h.go("face", json!({"tool": "1"}));
    h.go("pocket", json!({"tool": "1", "out2": "An"}));
    h.go("drill", json!({"tool": "9", "out1": "Aus"}));
    h.go("contour", json!({"tool": "1", "out1": "An"}));
    h.go("post", json!({}));
    let text = &h.files["a.nc"];
    let wanted = "M05 M06 M03 M08 M10 M09 M11 M05 M06 M03 M05 M06 M03 M08 M09 M05";
    assert_eq!(words(text).join(" "), wanted);
    for (k, line) in text.lines().enumerate().filter(|(_, l)| ["M08", "M09", "M10", "M11"].iter().any(|m| l.contains(m))) {
        assert_eq!(line.len(), 3, "line {k}: {line}");
    }
    let page = &h.files["a.html"];
    assert!(page.contains("Ausgang 1 (M08 an, M09 aus)") && page.contains("Ausgang 2 (M10 an, M11 aus)"));
    // Operations of the same name are told apart.
    let beside: Vec<&str> = page.lines().filter(|l| l.contains("</td><td>T")).filter_map(|l| l.split("<td>").nth(3)?.split('<').next()).collect();
    assert_eq!(beside, ["1", "1, 2", "keine", "1"], "{page}");
    // Each file switches off what it has switched on.
    h.go("post", json!({"file": "k", "split": "Je Werkzeug eine Datei"}));
    assert_eq!(words(&h.files["k_1_T1.nc"]).join(" "), "M05 M06 M03 M08 M10 M09 M11 M05");
    assert_eq!(words(&h.files["k_2_T9.nc"]).join(" "), "M05 M06 M03 M05");
    // Without them nothing changes.
    let mut h = open("plate");
    h.go("setup", json!({"name": "b"}));
    h.go("pocket", json!({"tool": "1"}));
    h.go("post", json!({}));
    assert_eq!(words(&h.files["b.nc"]).join(" "), "M05 M06 M03 M05");
    assert!(!h.files["b.html"].contains("Ausgang"));
}

#[test]
fn the_simulation_does_not_take_freed_corners_for_mistakes() {
    let mut h = open("corners");
    h.go("setup", json!({}));
    h.go("pocket", json!({"tool": "1", "relief": "Alle Innenecken"}));
    let seen = h.go("simulate", json!({}));
    assert_eq!(seen["cells_below_part_mm2"], 0.0, "{seen}");
}
