//! Clearing whole areas: no ridges between the paths, and no path that the final check refuses.

mod common;

use common::*;
use solidcraft_cnc::cam::{self, Move};
use solidcraft_cnc::{geom::*, job, library, sim::Stock};
use serde_json::{json, Value};

fn sized(kind: &str, tool: &str, d: f64, p: Value) -> Value {
    let mut op = op(kind, 1, p);
    op["tool"] = library::catalogue(tool).into_iter().find(|t| t["diameter"] == json!(d)).unwrap();
    for (key, value) in [("number", 77.0), ("reach", 80.0), ("flute_length", 60.0), ("shank", d)] {
        op["tool"][key] = json!(value);
    }
    op
}

/// Follows a path and returns the deepest cut that is not a ramp. Panics at a rapid move into the sheet.
fn deepest(s: &job::Setup, path: &job::Path, what: &str) -> (f64, Stock) {
    let mut stock = Stock::new(s.stock, 0.0, s.stock_top, s.model.bottom, 1000);
    let (r, mut most) = (path.tool.diameter / 2.0, 0.0_f64);
    for w in path.moves.windows(2) {
        let (a, b) = (w[0].to(), w[1].to());
        if !matches!(w[1], Move::Rapid(_)) && (a[2] - b[2]).abs() < 1e-6 && b[2] < s.stock_top {
            let seg = match w[1] {
                Move::Arc(_, c, cw, _) => cam::arc_seg(a, b, c, cw),
                _ => Seg { a: [a[0], a[1]], b: [b[0], b[1]], bulge: 0.0 },
            };
            let n = seg.len().ceil() as usize;
            for k in 1..=n {
                most = most.max(stock.highest(seg.at(k as f64 / n as f64), r - 0.4) - b[2]);
            }
        }
        stock.cut(&path.tool, w).unwrap_or_else(|e| panic!("{what}: {e}"));
    }
    (most, stock)
}

#[test]
fn wide_steps_leave_no_ridges_around_a_part() {
    for (name, setup, more) in [("curved", json!({}), json!({"wall_stock": 0.5, "floor_stock": 0.3})), ("plate", json!({"stock_side": 0.0, "stock_top": 2.5}), json!({"bottom": -5.0})), ("wedge", json!({}), json!({"bottom": -5.0}))] {
        let s = open(name).setup(setup);
        for over in [50, 60, 75, 90] {
            let mut p = more.clone();
            p["step_over"] = json!(over);
            p["step_down"] = json!(2.4);
            let path = job::plan(&s, &sized("rough", "Schaftfräser", 6.0, p), &job::Start::default()).unwrap_or_else(|e| panic!("{name} {over} %: {e}"));
            let (most, _) = deepest(&s, &path, &format!("{name} {over} %"));
            assert!(most < 2.5, "{name} {over} %: {most:.2} mm at once");
        }
    }
}

#[test]
fn facing_leaves_no_posts() {
    let s = open("plate").setup(json!({"stock_top": 2.0}));
    for (tool, d) in [("Schaftfräser", 6.0), ("Schaftfräser", 8.0), ("Planfräser", 22.0), ("Planfräser", 40.0), ("Planfräser", 50.0)] {
        for over in [40, 70, 90] {
            let path = job::plan(&s, &sized("face", tool, d, json!({"step_over": over})), &job::Start::default()).unwrap_or_else(|e| panic!("D{d} {over} %: {e}"));
            let (_, stock) = deepest(&s, &path, &format!("D{d} {over} %"));
            let left = stock.heights.iter().filter(|h| **h > s.model.top + 0.01).count() as f64 * stock.cell * stock.cell;
            assert!(left < 0.01, "D{d} {over} %: {left:.1} mm² left");
        }
    }
}

#[test]
fn roughing_goes_down_to_the_part_s_lower_side() {
    for name in ["step", "plate", "keyhole", "wedge"] {
        let s = open(name).setup(json!({}));
        for kind in ["rough", "adaptive3d"] {
            let path = job::plan(&s, &sized(kind, "Schaftfräser", 6.0, json!({"wall_stock": 0.5, "floor_stock": 0.3, "bottom": -500})), &job::Start::default());
            let path = path.unwrap_or_else(|e| panic!("{name} {kind}: {e}"));
            let low = path.moves.iter().map(|m| m.to()[2]).fold(f64::MAX, f64::min);
            assert!((low - s.model.bottom).abs() < 1e-6, "{name} {kind}: down to {low}");
        }
    }
}

#[test]
fn adaptive_clearing_without_an_allowance_stays_off_the_part() {
    let (plate, bare) = (open("plate").setup(json!({})), open("plate").setup(json!({"stock_side": 0.0, "stock_top": 2.5})));
    let cases = [
        (&plate, 6.0, 35, "Gleichlauf", 0.0), (&plate, 6.0, 40, "Gegenlauf", 0.0), (&plate, 3.0, 25, "Gleichlauf", 0.0), (&plate, 3.0, 25, "Gegenlauf", 0.0),
        (&plate, 3.0, 45, "Gleichlauf", 0.0), (&plate, 8.0, 45, "Gegenlauf", -5.0), (&bare, 8.0, 10, "Gegenlauf", 0.0), (&bare, 8.0, 35, "Gleichlauf", 0.0),
        (&bare, 8.0, 35, "Gegenlauf", 0.0), (&bare, 6.0, 45, "Gleichlauf", 0.0), (&bare, 6.0, 45, "Gegenlauf", 0.0),
    ];
    let mut refused = Vec::new();
    for (s, d, load, direction, bottom) in cases {
        let p = json!({"wall_stock": 0.0, "floor_stock": 0.0, "load": load, "direction": direction, "bottom": bottom});
        if let Err(e) = job::plan(s, &sized("adaptive3d", "Schaftfräser", d, p), &job::Start::default()) {
            refused.push(format!("D{d} load {load} {direction}: {e}"));
        }
    }
    assert!(refused.is_empty(), "{refused:#?}");
}
