//! Tabs, ways onto walls and finishing: what they leave on the sheet, and with which feed.

mod common;

use common::*;
use solidcraft_cnc::cam::{self, Move};
use solidcraft_cnc::{geom::*, job, library, sim::Stock};
use serde_json::{json, Value};

fn sheet(s: &job::Setup) -> Stock {
    Stock::new(s.stock, 0.0, s.stock_top, s.model.bottom, 1000)
}

fn run(s: &job::Setup, op: &Value) -> (job::Path, Stock) {
    let path = job::plan(s, op, &job::Start::default()).unwrap_or_else(|e| panic!("{}: {e}", op["p"]));
    let mut stock = sheet(s);
    stock.cut(&path.tool, &path.moves).unwrap_or_else(|e| panic!("{}: {e}", op["p"]));
    (path, stock)
}

fn sized(kind: &str, tool: &str, d: f64, p: Value) -> Value {
    let mut op = op(kind, 1, p);
    op["tool"] = library::catalogue(tool).into_iter().find(|t| t["diameter"] == json!(d)).unwrap();
    for (key, value) in [("number", 77.0), ("reach", 60.0), ("flute_length", 50.0), ("shank", d)] {
        op["tool"][key] = json!(value);
    }
    op
}

fn at(p: P2, z: f64) -> Value {
    json!([{"type": "vertex", "point": [p[0], p[1], z]}])
}

fn height(stock: &Stock, p: P2) -> f64 {
    let i = |k: usize| ((p[k] - stock.origin[k]) / stock.cell) as usize;
    stock.heights[i(1) * stock.nx + i(0)]
}

/// The length cut along the wall `x`, with the finishing feed of 333 and with any other.
fn feeds(path: &job::Path, axis: usize, wall: f64, z: f64) -> (f64, f64) {
    let (mut own, mut other, mut from) = (0.0, 0.0, path.moves[0].to());
    for m in &path.moves {
        let to = m.to();
        if let Move::Line(_, f) = m {
            if (to[axis] - wall).abs() < 0.01 && (from[axis] - wall).abs() < 0.01 && to[2] < z {
                *if *f == 333.0 { &mut own } else { &mut other } += (to[1 - axis] - from[1 - axis]).abs();
            }
        }
        from = to;
    }
    (own, other)
}

#[test]
fn finishing_in_steps_comes_and_goes_where_nothing_stands() {
    // Tabs make it go down in steps, and move the start of the lower ones to where it is still whole.
    let s = open("corners").setup(json!({"stock_side": 5.0}));
    for start in [json!([]), at([19.414, 70.586], 0.0), at([20.0, 80.0], 0.0), at([100.0, 60.0], 0.0)] {
        for direction in ["Gegenlauf", "Gleichlauf"] {
            for (lead, angle) in [(1.0, 90.0), (4.0, 45.0), (4.0, 90.0), (8.0, 45.0)] {
                for (tabs, down) in [(8, 5.0), (4, 0.0), (8, 0.0), (0, 5.0)] {
                    let p = json!({"starts": start, "direction": direction, "lead": lead, "tabs": tabs, "finish_down": down, "finish_passes": 3, "offset": 0.2, "finish_stock": 0.5, "lead_out": "Bogen", "lead_out_angle": angle, "through": 1.0, "step_down": 3.0, "tab_width": 6.0, "tab_height": 2.0, "work": job::BOTH});
                    // It stops at a rapid move through material.
                    run(&s, &sized("contour", "Schaftfräser", 8.0, p));
                }
            }
        }
    }
}

#[test]
fn a_tab_is_made_wherever_its_side_was_picked() {
    // The upper edge of a chamfer lies 2 mm inside the contour.
    let s = open("chamfer").setup(json!({"stock_side": 8.0}));
    for d in [2.0, 3.0, 4.0, 6.0] {
        for tabs in [0, 4] {
            let (path, stock) = run(&s, &sized("contour", "Schaftfräser", d, json!({"tab_spots": at([25.0, 2.0], 12.0), "tabs": tabs})));
            let wide = (0..500).filter(|k| height(&stock, [*k as f64 * 0.1, -d / 2.0]) > stock.bottom + 0.1).count() as f64 * 0.1;
            assert!((5.4..7.0).contains(&wide), "D{d}, {tabs} tabs: {wide} mm wide, {:?}", path.warnings);
        }
    }
}

#[test]
fn a_tab_at_a_corner_is_as_wide_as_any() {
    let s = open("step").setup(json!({"stock_side": 15.0}));
    for d in [6.0, 8.0, 10.0, 12.0] {
        for width in [2.0, 3.0, 6.0] {
            let (path, stock) = run(&s, &sized("contour", "Schaftfräser", d, json!({"tab_height": 2.0, "tab_width": width, "tab_spots": at([80.0, 60.0], 0.0)})));
            // The narrowest place between the part and the sheet around it: how far apart the ends
            // of the cut are, less the cutter.
            let low: Vec<P2> = (0..stock.heights.len()).filter(|k| stock.heights[*k] <= stock.bottom + 0.01).map(|k| stock.center(k % stock.nx, k / stock.nx)).collect();
            let near = |p: &&P2| dist(**p, [80.0, 60.0]) < 1.5 * (d + width);
            let (below, beside): (Vec<P2>, Vec<P2>) = low.iter().filter(near).partition(|p| p[0] - 80.0 > p[1] - 60.0);
            let neck = below.iter().flat_map(|a| beside.iter().map(move |b| dist(*a, *b))).fold(f64::MAX, f64::min);
            assert!((width - 0.4..width + 1.0).contains(&neck), "D{d} width {width}: {neck:.2} mm, {:?}", path.warnings);
        }
    }
}

#[test]
fn finishing_in_steps_leaves_a_tab_at_the_start_alone() {
    let s = open("plate").setup(json!({}));
    for (tall, down) in [(2.0, 0.0), (2.0, 2.0), (2.0, 1.0), (4.0, 2.0), (4.0, 3.0), (6.0, 5.0)] {
        for spot in [[65.0, 7.0], [35.0, 7.0]] {
            for more in [json!({}), json!({"lead_in": "Bogen"}), json!({"lead_in": "Keine", "lead_out": "Keine"}), json!({"starts": at([65.0, 7.0], 2.0)}), json!({"entry": "Senkrecht"})] {
                let mut p = json!({"work": job::BOTH, "finish_down": down, "tab_height": tall, "tab_spots": at(spot, 2.0)});
                p.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
                let (_, stock) = run(&s, &op("contour", 1, p.clone()));
                let stands = (-10..=10).map(|k| height(&stock, [spot[0] + 0.2 * k as f64, 4.0])).fold(f64::MAX, f64::min) - s.model.bottom;
                assert!((stands - tall).abs() < 0.01, "{p}: {stands:.2} mm");
            }
        }
    }
}

#[test]
fn a_hole_as_wide_as_the_cutter_starts_on_what_stands() {
    let s = open("board").setup(json!({}));
    let hole = json!([{"type": "face", "point": [17.698, 23.271, 6.0]}]);
    for offset in [0.0, -0.1] {
        for kind in ["pocket", "contour", "adaptive2d"] {
            // The run refuses a rapid move into the sheet.
            run(&s, &op(kind, 3, json!({"picks": hole, "offset": offset, "tabs": 0})));
        }
    }
}

#[test]
fn adaptive_clearing_stays_off_round_walls() {
    let mut refused = Vec::new();
    for name in ["board", "plate"] {
        let s = open(name).setup(json!({}));
        for ramp in [1.0, 2.0, 3.0, 5.0] {
            for load in [15.0, 18.0, 20.0, 25.0] {
                for direction in ["Gleichlauf", "Gegenlauf"] {
                    if let Err(e) = job::plan(&s, &op("adaptive2d", 3, json!({"ramp": ramp, "load": load, "direction": direction})), &job::Start::default()) {
                        refused.push(format!("{name}, ramp {ramp}, load {load}, {direction}: {e}"));
                    }
                }
            }
        }
    }
    assert!(refused.is_empty(), "{refused:#?}");
}

#[test]
fn walls_are_finished_with_the_finishing_feed() {
    let s = open("plate").setup(json!({}));
    for (tool, tall) in [(2, 2.0), (1, 4.0), (3, 4.0)] {
        for tabs in [0, 4] {
            let mut op = op("contour", tool, json!({"work": job::BOTH, "finish_feed": 333, "tab_height": tall, "tabs": tabs}));
            op["tool"]["reach"] = json!(40);
            op["tool"]["flute_length"] = json!(30);
            let path = job::plan(&s, &op, &job::Start::default()).unwrap_or_else(|e| panic!("{e}"));
            let (own, other) = feeds(&path, 1, 7.0 - path.tool.diameter / 2.0, s.model.bottom + tall - 0.1);
            assert!(own > 60.0 && other < 0.1, "T{tool}, {tabs} tabs of {tall} mm: {own:.0} mm with it, {other:.0} mm without");
        }
    }
    let s = open("step").setup(json!({}));
    let pocket = json!([{"type": "face", "point": [10.0, 30.0, 17.0]}]);
    for tool in [1, 3] {
        for stock in [0.3, 0.5, 1.0] {
            let path = job::plan(&s, &op("pocket", tool, json!({"work": job::BOTH, "finish_feed": 333, "finish_stock": stock, "picks": pocket})), &job::Start::default()).unwrap();
            let (own, other) = feeds(&path, 0, 10.0 + path.tool.diameter / 2.0 - 0.005, f64::MAX);
            // Once along it, at full depth.
            assert!((25.0..40.0).contains(&own) && other < 0.1, "T{tool}, {stock} mm: {own:.0} mm with it, {other:.0} mm without");
        }
    }
}

#[test]
fn a_very_short_way_on_does_not_replace_the_ramp() {
    let s = open("curved").setup(json!({"stock_side": 12.0}));
    for (way, size, angle) in [("Bogen", 3, 5), ("Bogen", 1, 15), ("Gerade", 0, 90), ("Bogen", 3, 10)] {
        let size = if size == 0 { 0.3 } else { size as f64 };
        let (path, _) = run(&s, &op("contour", 1, json!({"tabs": 0, "lead_in": way, "lead_in_size": size, "lead_in_angle": angle})));
        let mut from = path.moves[0].to();
        for m in &path.moves {
            let to = m.to();
            let straight = !matches!(m, Move::Rapid(_)) && dist([from[0], from[1]], [to[0], to[1]]) < 1e-6 && to[2] < s.stock_top - 1e-6;
            assert!(!straight || from[2] - to[2] < cam::CLEAR + 0.01, "{way} {size} {angle}°: straight down from {from:?} to {to:?}");
            from = to;
        }
    }
}

#[test]
fn a_finishing_allowance_is_at_most_the_cutter_s_radius() {
    let s = open("plate").setup(json!({}));
    let picks = json!([{"type": "face", "point": [20.0, 20.0, 12.0]}]);
    let plan = |stock: f64| job::plan(&s, &op("pocket", 2, json!({"work": job::BOTH, "finish_stock": stock, "picks": picks})), &job::Start::default());
    assert!(plan(1.5).is_ok());
    assert!(plan(4.0).err().is_some_and(|e| e.contains("Schlichtaufmaß")));
}

#[test]
fn a_cutter_with_rounded_corners_is_checked_quickly() {
    let s = open("step").setup(json!({}));
    let begun = std::time::Instant::now();
    run(&s, &sized("pocket", "Torusfräser", 10.0, json!({"work": job::BOTH, "finish_passes": 2, "step_down": 1.0})));
    // It took 25 s, four times as long where tests are not optimized.
    assert!(begun.elapsed().as_secs_f64() < 10.0, "{:?}", begun.elapsed());
}

#[test]
fn finishing_a_narrow_hole_goes_down_a_ramp() {
    let s = open("board").setup(json!({"stock_side": 0.0}));
    let hole = json!([{"type": "face", "point": [17.698, 23.271, 6.0]}]);
    for kind in ["pocket", "contour"] {
        let (path, _) = run(&s, &op(kind, 1, json!({"picks": hole, "work": job::FINISH, "finish_passes": 3, "finish_stock": 1.0, "finish_down": 2.0, "tabs": 0})));
        let mut from = path.moves[0].to();
        for m in &path.moves {
            let to = m.to();
            let straight = !matches!(m, Move::Rapid(_)) && dist([from[0], from[1]], [to[0], to[1]]) < 1e-6;
            assert!(!straight || from[2] - to[2] < cam::CLEAR + 0.01, "{kind}: straight down from {from:?} to {to:?}");
            from = to;
        }
    }
}

#[test]
fn a_way_off_alone_cuts_no_deeper_than_a_step() {
    let s = open("plate").setup(json!({}));
    for (tool, step) in [(1, 2.4), (2, 1.2)] {
        for work in [job::TO_SIZE, job::BOTH] {
            for more in [json!({"lead_out": "Bogen"}), json!({"lead_out": "Gerade", "lead_out_size": 8, "overlap": 5}), json!({"lead_out": "Bogen", "lead_in": "Bogen", "lead_in_size": 0.1, "lead_in_angle": 5, "overlap": 3}), json!({"lead_out": "Bogen", "tabs": 4}), json!({"lead_in": "Bogen", "tabs": 4})] {
                let mut p = json!({"work": work, "tabs": 0});
                p.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
                let mut op = op("contour", tool, p);
                op["tool"]["reach"] = json!(60);
                op["tool"]["flute_length"] = json!(50);
                let path = job::plan(&s, &op, &job::Start::default()).unwrap();
                let (mut stock, mut most) = (sheet(&s), 0.0_f64);
                for w in path.moves.windows(2) {
                    let (a, b) = (w[0].to(), w[1].to());
                    if !matches!(w[1], Move::Rapid(_)) && dist([a[0], a[1]], [b[0], b[1]]) > 1e-6 {
                        let seg = match w[1] {
                            Move::Arc(_, c, cw, _) => cam::arc_seg(a, b, c, cw),
                            _ => Seg { a: [a[0], a[1]], b: [b[0], b[1]], bulge: 0.0 },
                        };
                        let n = (seg.len() / 0.5).ceil();
                        for k in 1..=n as usize {
                            let t = k as f64 / n;
                            // The skin on the wall is left out.
                            let wide = stock.highest(seg.at(t), path.tool.diameter / 2.0 - 0.7);
                            most = most.max(wide - (a[2] + (b[2] - a[2]) * t).max(stock.bottom));
                        }
                    }
                    stock.cut(&path.tool, w).unwrap_or_else(|e| panic!("{}: {e}", op["p"]));
                }
                assert!(most < step + 0.05, "T{tool} {}: {most:.2} mm at once", op["p"]);
            }
        }
    }
}
