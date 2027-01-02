//! What the movements do to the sheet, followed in small steps: no plunge into solid material,
//! nothing left standing, nothing cut off the part.

mod common;

use common::*;
use solidcraft_cnc::cam::{self, Move, Tool};
use solidcraft_cnc::drop::Shape;
use solidcraft_cnc::{geom::*, job, library, sim::Stock};
use serde_json::{json, Value};

const CELL: f64 = 0.25;

/// The largest layers that the cutter takes at once: straight down (and from which area), on its
/// way sideways, and by a rapid move.
#[derive(Debug, Default)]
struct Seen {
    plunge: (f64, f64, [f64; 3]),
    deep: (f64, [f64; 3]),
    rapid: f64,
}

/// Runs one path through the sheet.
fn follow(stock: &mut Stock, path: &job::Path) -> Seen {
    let r = path.tool.diameter / 2.0;
    let mut seen = Seen::default();
    let mut at = path.moves[0].to();
    for m in &path.moves {
        let to = m.to();
        let seg = match m {
            Move::Arc(_, c, cw, _) => cam::arc_seg(at, to, *c, *cw),
            _ => Seg { a: [at[0], at[1]], b: [to[0], to[1]], bulge: 0.0 },
        };
        let (rapid, way) = (matches!(m, Move::Rapid(_)), seg.len());
        // The rim is left out: a raster has stairs.
        let layer = |stock: &Stock, q: [f64; 3]| {
            let (mut most, mut area) = (0.0_f64, 0.0);
            let n = ((r - 0.4) / CELL) as i64;
            for (i, j) in (-n..=n).flat_map(|i| (-n..=n).map(move |j| (i, j))) {
                let d = [i as f64 * CELL, j as f64 * CELL];
                let away = dist(d, [0.0, 0.0]);
                if away < r - 0.4 {
                    let z = q[2].max(stock.bottom) + path.tool.form.rise(r, away);
                    let over = stock.highest([q[0] + d[0], q[1] + d[1]], 0.71 * CELL) - z;
                    if over > 0.05 {
                        area += CELL * CELL;
                        most = most.max(over);
                    }
                }
            }
            (most, area)
        };
        if way < 1e-6 && to[2] < at[2] {
            let (most, area) = layer(stock, to);
            if rapid {
                seen.rapid = seen.rapid.max(most);
            } else if most > seen.plunge.0 && area > 0.6 {
                seen.plunge = (most, area, to);
            }
        }
        let n = (way / 1.0).ceil().max(1.0) as usize;
        for k in 1..=n {
            let place = |k: usize| {
                let t = k as f64 / n as f64;
                let q = if way < 1e-9 { seg.b } else { seg.at(t) };
                [q[0], q[1], at[2] + (to[2] - at[2]) * t]
            };
            if way > 1e-6 {
                let most = layer(stock, place(k)).0;
                if rapid {
                    seen.rapid = seen.rapid.max(most);
                } else if most > seen.deep.0 {
                    seen.deep = (most, place(k));
                }
            }
            if !rapid {
                stock.sweep(place(k - 1), place(k), r, path.tool.form);
            }
        }
        at = to;
    }
    seen
}

fn sheet(s: &job::Setup) -> Stock {
    let side = (s.stock[2] - s.stock[0]).max(s.stock[3] - s.stock[1]);
    Stock::new(s.stock, 0.0, s.stock_top, s.model.bottom, (side / CELL) as usize)
}

fn cut(s: &job::Setup, ops: &[Value]) -> (Stock, Vec<Seen>) {
    let mut stock = sheet(s);
    let seen = job::plan_all(s, ops).into_iter().map(|(id, p)| follow(&mut stock, &p.unwrap_or_else(|e| panic!("{id}: {e}")))).collect();
    (stock, seen)
}

fn sized(kind: &str, number: i64, tool: &str, d: f64, p: Value) -> Value {
    let mut op = op(kind, number, p);
    op["tool"] = library::catalogue(tool).into_iter().find(|t| t["diameter"] == json!(d)).unwrap();
    op["tool"]["number"] = json!(77);
    op["tool"]["reach"] = json!(60);
    op["tool"]["shank"] = json!(d);
    op
}

/// How much stands above the part, `keep` away from its walls: the area and the greatest height.
fn left(s: &job::Setup, stock: &Stock, keep: f64) -> (f64, f64) {
    let (mut area, mut most) = (0.0, 0.0_f64);
    for k in 0..stock.heights.len() {
        let p = stock.center(k % stock.nx, k / stock.nx);
        if p[0] < s.size[0] || p[0] > s.size[2] || p[1] < s.size[1] || p[1] > s.size[3] {
            continue;
        }
        let over = stock.heights[k] - s.part.height(p, keep, Shape::Flat, s.model.bottom);
        if over > 0.05 {
            area += stock.cell * stock.cell;
            most = most.max(over);
        }
    }
    (area, most)
}

#[test]
fn a_finishing_pass_ramps_where_roughing_did_not_get_to() {
    let s = open("keyhole").setup(json!({}));
    for (kind, p) in [("pocket", json!({"work": job::BOTH})), ("contour", json!({"work": job::BOTH, "tabs": 0, "picks": [{"type": "face", "point": [30.0, 10.0, 10.0]}]}))] {
        let seen = cut(&s, &[op(kind, 1, p)]).1.remove(0);
        assert!(seen.plunge.0 < 0.3, "{kind}: straight down {:?}", seen.plunge);
        // The starter library's cutter takes 2.4 mm at once.
        assert!(seen.deep.0 < 2.6, "{kind}: too much at once {:?}", seen.deep);
    }
}

#[test]
fn the_way_onto_a_wall_begins_in_the_open() {
    let s = open("plate").setup(json!({}));
    let wall = json!([{"type": "face", "point": [105.0, 52.0, 6.0]}]);
    for lead in [0.0, 0.3, 1.0, 5.0, 10.0] {
        let seen = cut(&s, &[op("contour", 3, json!({"work": job::BOTH, "tabs": 0, "lead": lead, "picks": wall}))]).1.remove(0);
        assert!(seen.plunge.0 < 0.3, "radius {lead}: straight down {:?}", seen.plunge);
    }
    for finish in [0.3, 1.0, 3.0] {
        let seen = cut(&s, &[op("pocket", 1, json!({"work": job::BOTH, "finish_stock": finish}))]).1.remove(0);
        // Holes as wide as the cutter have no room.
        assert!(seen.plunge.0 < 0.3 || dist([seen.plunge.2[0], seen.plunge.2[1]], [58.0, 72.0]) < 0.5, "allowance {finish}: straight down {:?}", seen.plunge);
    }
}

#[test]
fn a_finished_wall_is_still_come_to_on_an_arc() {
    let s = open("plate").setup(json!({}));
    for (kind, p) in [("pocket", json!({"work": job::BOTH, "picks": [{"type": "face", "point": [20.0, 20.0, 12.0]}]})), ("contour", json!({"work": job::BOTH, "tabs": 0}))] {
        let path = job::plan(&s, &op(kind, 1, p), &job::Start::default()).unwrap();
        // The last approach from above: down beside the wall, then an arc.
        let down = path.moves.iter().rposition(|m| matches!(m, Move::Rapid(p) if p[2] < s.safe - 1e-6)).unwrap();
        assert!(matches!(path.moves[down + 1], Move::Line(..)) && matches!(path.moves[down + 2], Move::Arc(..)), "{kind}: {:?}", &path.moves[down..down + 3]);
        let (a, b) = (path.moves[down + 1].to(), path.moves[down + 2].to());
        assert!(a[2] == b[2] && dist([a[0], a[1]], [b[0], b[1]]) > 0.2, "{kind}: {a:?} {b:?}");
    }
}

#[test]
fn no_ridge_stays_between_wide_steps() {
    for side in [5.0, 13.0, 15.0, 17.0] {
        let s = open("plate").setup(json!({"stock_top": 1.0, "stock_side": side}));
        let (stock, _) = cut(&s, &[op("face", 11, json!({}))]);
        let ridge = stock.heights.iter().filter(|h| **h > s.model.top + 0.05).count();
        assert_eq!(ridge, 0, "facing with {side} mm around leaves a ridge");
    }
    let s = open("step").setup(json!({}));
    for (kind, d, over) in [("Schaftfräser", 8.0, 75), ("Schaftfräser", 10.0, 90), ("Torusfräser", 12.0, 60)] {
        let (stock, seen) = cut(&s, &[sized("pocket", 1, kind, d, json!({"step_over": over}))]);
        assert!(seen[0].rapid < 0.1, "{kind} D{d}: a rapid move {} mm into the sheet", seen[0].rapid);
        // In the middle of the pocket, beside its hole.
        for q in [[30.0, 17.0], [17.0, 30.0], [18.0, 18.0], [30.0, 44.0], [44.0, 30.0]] {
            assert!(stock.highest(q, 3.0) < 14.05, "{kind} D{d} at {over} %: {} at {q:?}", stock.highest(q, 3.0));
        }
    }
}

#[test]
fn an_operation_starts_on_what_still_stands() {
    let s = open("step").setup(json!({}));
    for kind in ["pocket", "adaptive2d"] {
        for floor in [0.5, 0.9, 1.5] {
            let seen = cut(&s, &[op(kind, 1, json!({"floor_stock": floor, "ramp": 3.0}))]).1.remove(0);
            assert!(seen.rapid < 0.1 && seen.plunge.0 < 0.3, "{kind} with {floor} mm on the floor: {seen:?}");
        }
    }
    // The hole first, the pocket above it not yet cut.
    let hole = json!([{"type": "face", "point": [39.0, 30.0, 5.0]}]);
    for (kind, p) in [("pocket", json!({"picks": hole})), ("contour", json!({"picks": hole, "tabs": 0})), ("adaptive2d", json!({"picks": hole}))] {
        let seen = cut(&s, &[op(kind, 1, p)]).1.remove(0);
        assert!(seen.rapid < 0.1 && seen.plunge.0 < 0.3, "{kind} before the pocket: {seen:?}");
    }
    let s = open("chamfer").setup(json!({"stock_top": 3.0, "stock_side": 0.0}));
    let seen = cut(&s, &[op("chamfer", 6, json!({}))]).1.remove(0);
    assert!(seen.rapid < 0.1, "a chamfer under an uncut surface: {seen:?}");
}

#[test]
fn clearing_enters_on_a_helix_where_there_is_room() {
    let mut bad = Vec::new();
    for (name, holes) in [("plate", vec![[20.0, 72.0], [40.0, 72.0], [58.0, 72.0]]), ("step", vec![]), ("keyhole", vec![])] {
        let s = open(name).setup(json!({}));
        for d in [3.0, 4.0, 5.0, 6.0, 8.0, 10.0] {
            for kind in ["pocket", "rough"] {
                let op = sized(kind, 1, "Schaftfräser", d, json!({}));
                let path = job::plan(&s, &op, &job::Start::default()).unwrap_or_else(|e| panic!("{name} {kind} D{d}: {e}"));
                let seen = follow(&mut sheet(&s), &path);
                let hole = holes.iter().any(|h| dist(*h, [seen.plunge.2[0], seen.plunge.2[1]]) < 1.0);
                if seen.plunge.0 > 0.3 && !hole {
                    bad.push(format!("{name} {kind} D{d}: {:.2} mm straight down at {:.2?}", seen.plunge.0, seen.plunge.2));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn adaptive_clearing_goes_around_corners() {
    let mut refused = Vec::new();
    for name in ["plate", "step", "keyhole"] {
        for side in [0.0, 5.0] {
            let s = open(name).setup(json!({"stock_side": side}));
            for d in [6.0, 10.0, 12.0] {
                for walls in [0.0, 0.5] {
                    let op = sized("adaptive3d", 1, "Schaftfräser", d, json!({"wall_stock": walls}));
                    if let Err(e) = job::plan(&s, &op, &job::Start::default()) {
                        refused.push(format!("{name} side {side} D{d} allowance {walls}: {e}"));
                    }
                }
            }
        }
    }
    assert!(refused.is_empty(), "{refused:#?}");
}

/// By how much a ball would have to shrink to clear the part between the ends of its moves.
fn into_walls(s: &job::Setup, path: &job::Path) -> (f64, [f64; 3]) {
    let r = path.tool.diameter / 2.0;
    let (mut most, mut place, mut at) = (0.0, [0.0; 3], path.moves[0].to());
    for m in &path.moves {
        let to = m.to();
        if !matches!(m, Move::Rapid(_)) && (to[2] - at[2]).abs() > 0.3 {
            let n = (dist([at[0], at[1]], [to[0], to[1]]).max((to[2] - at[2]).abs()) / 0.03).ceil() as usize;
            for k in 0..=n {
                let q = [0, 1, 2].map(|c| at[c] + (to[c] - at[c]) * k as f64 / n as f64);
                while most < r - 0.1 && s.part.height([q[0], q[1]], r - most, Shape::Ball, f64::MIN) > q[2] + most + 0.002 {
                    most += 0.005;
                    place = q;
                }
            }
        }
        at = to;
    }
    (most, place)
}

#[test]
fn parallel_lines_do_not_notch_walls() {
    for name in ["plate", "curved", "step"] {
        let s = open(name).setup(json!({}));
        for d in [6.0, 10.0] {
            let mut op = sized("parallel", 4, "Kugelfräser", d, json!({"area": "Ganzes Modell", "step_over": 15}));
            // Long enough to do without roughing.
            op["tool"]["flute_length"] = json!(40.0);
            let path = job::plan(&s, &op, &job::Start::default()).unwrap();
            let (deep, place) = into_walls(&s, &path);
            assert!(deep < 0.035, "{name} D{d}: {deep:.3} mm into a wall at {place:.2?}");
        }
    }
}

#[test]
fn the_final_check_sees_steep_moves() {
    let s = open("step").setup(json!({}));
    let tool = library::read(&library::catalogue("Kugelfräser").into_iter().find(|t| t["diameter"] == json!(6.0)).unwrap()).unwrap();
    // From the pocket's floor to over its rim in a straight line: through the wall.
    let moves = [Move::Rapid([14.0, 30.0, 30.0]), Move::Line([13.1, 30.0, 14.0], 100.0), Move::Line([12.6, 30.0, 20.0], 100.0)];
    let refused = |t: &Tool| cam::check("x", t, &moves, &s.part, s.model.top, 0.01, 0.0, &[]).is_err();
    assert!(refused(&tool));
}

#[test]
fn slopes_are_finished_to_the_part_s_edge() {
    for (name, side) in [("wedge", 0.0), ("wedge", 5.0), ("chamfer", 0.0)] {
        let s = open(name).setup(json!({"stock_side": side}));
        for d in [6.0, 12.0] {
            for area in ["Geneigte Flächen", "Ganzes Modell"] {
                let (stock, _) = cut(&s, &[sized("parallel", 4, "Kugelfräser", d, json!({"area": area, "step_over": 10}))]);
                // On the slope itself; elsewhere the raw sheet may stand.
                let mut most = (0.0_f64, [0.0; 2]);
                for k in 0..stock.heights.len() {
                    let p = stock.center(k % stock.nx, k / stock.nx);
                    let on = s.slopes.iter().any(|(t, _)| (0..3).fold(false, |f, k| f ^ crosses([t[k][0], t[k][1]], [t[(k + 1) % 3][0], t[(k + 1) % 3][1]], p)));
                    let edge = (p[0] - s.size[0]).min(s.size[2] - p[0]).min(p[1] - s.size[1]).min(s.size[3] - p[1]);
                    let over = stock.heights[k] - s.part.height(p, 0.2, Shape::Flat, s.model.bottom);
                    if on && edge > 0.2 && over > most.0 {
                        most = (over, p);
                    }
                }
                assert!(most.0 < 0.1, "{name} side {side} D{d} {area}: {:.2} mm too high at {:.2?}", most.0, most.1);
            }
        }
    }
}

#[test]
fn behind_a_tab_the_cutter_ramps_down() {
    let s = open("plate").setup(json!({}));
    for (tool, p) in [(1, json!({"tabs": 4})), (3, json!({"tabs": 4, "tab_height": 6.0, "step_down": 9.0})), (1, json!({"tabs": 12, "tab_height": 5.0})), (1, json!({"tabs": 4, "work": job::BOTH}))] {
        let (stock, seen) = cut(&s, &[op("contour", tool, p.clone())]);
        assert!(seen[0].plunge.0 < 0.3, "{p}: straight down {:?}", seen[0].plunge);
        assert!(stock.heights.contains(&stock.bottom) || stock.heights.iter().any(|h| *h <= stock.bottom));
    }
}

#[test]
fn rest_machining_does_not_dive_below_the_sheet() {
    for name in ["step", "plate"] {
        let s = open(name).setup(json!({}));
        for through in [0.2, 1.5, 2.0, 3.0] {
            for kind in ["pocket", "contour"] {
                for down in [2.0, 3.0] {
                    let path = job::plan(&s, &op(kind, 1, json!({"rest": true, "through": through, "tabs": 0, "step_down": down})), &job::Start::default()).unwrap();
                    let low = path.moves.iter().filter(|m| matches!(m, Move::Rapid(_))).map(|m| m.to()[2]).fold(f64::MAX, f64::min);
                    assert!(low > s.model.bottom, "{name} {kind} {through} mm through: a rapid move down to {low}");
                    sheet(&s).cut(&path.tool, &path.moves).unwrap_or_else(|e| panic!("{name} {kind} {through} {down}: {e}"));
                }
            }
        }
    }
}

#[test]
fn a_pocket_is_cleared_whole() {
    for (name, d) in [("step", 6.0), ("keyhole", 6.0), ("step", 10.0)] {
        let s = open(name).setup(json!({}));
        for work in [job::TO_SIZE, job::BOTH] {
            let (stock, _) = cut(&s, &[sized("pocket", 1, "Schaftfräser", d, json!({"work": work})), sized("contour", 1, "Schaftfräser", d, json!({"tabs": 0}))]);
            // Sharp corners keep what a round cutter leaves.
            let (area, most) = left(&s, &stock, 0.5 * d);
            assert!(area < 0.5, "{name} D{d} {work}: {area} mm² up to {most} mm");
        }
    }
}
