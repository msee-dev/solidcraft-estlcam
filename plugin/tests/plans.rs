//! What "Teil fräsen" and its repeats must not lose: tabs, the user's settings, and the cutters' limits.

mod common;
#[allow(dead_code)]
#[path = "common/shapes.rs"]
mod shapes;
use common::*;
use solidcraft_cnc::geom::*;
use solidcraft_cnc::model::{Feature, Kind};
use solidcraft_cnc::{app, auto, job, library, review, sim};
use serde_json::{json, Value};
use shapes::*;

fn starter() -> Vec<Value> {
    library::owned(&library::starter())
}

fn only(numbers: &[i64]) -> Vec<Value> {
    numbers.iter().map(|n| tool(*n)).collect()
}

fn cutout(l: Loop, top: f64) -> Feature {
    Feature { kind: Kind::Cutout, ..pocket(l, top, 0.0) }
}

fn polygon(p: &[P2]) -> Loop {
    bulged(&p.iter().map(|q| (*q, 0.0)).collect::<Vec<_>>())
}

fn circle(c: P2, r: f64) -> Loop {
    bulged(&[([c[0] - r, c[1]], 1.0), ([c[0] + r, c[1]], 1.0)])
}

/// A sheet with a margin around the part.
fn in_sheet(mut s: job::Setup, by: f64) -> job::Setup {
    // A cut-out has no floor, and the part has an underside.
    s.model.triangles.retain(|t| t.iter().any(|q| q[2] > 1e-6));
    let below: Vec<_> = s.model.triangles.iter().map(|t| [2, 1, 0].map(|k| [t[k][0], t[k][1], 0.0])).collect();
    s.model.triangles.extend(below);
    s.part = solidcraft_cnc::drop::Part::new(s.model.triangles.iter().copied());
    s.stock = [s.size[0] - by, s.size[1] - by, s.size[2] + by, s.size[3] + by];
    s.zero = [s.stock[0], s.stock[1], s.stock_top];
    s.material = "Hartholz".into();
    s
}

fn sheet_after(s: &job::Setup, paths: &[job::Path]) -> sim::Stock {
    let mut stock = job::whole_stock(s);
    paths.iter().for_each(|q| stock.cut(&q.tool, &q.moves).unwrap());
    stock
}

/// Whether what stands at `p` still hangs on the sheet's edge.
fn held(s: &job::Setup, paths: &[job::Path], p: P2) -> bool {
    let mut st = sim::Stock::new(s.stock, 0.0, s.stock_top, s.model.bottom, 1200);
    paths.iter().for_each(|q| st.cut(&q.tool, &q.moves).unwrap());
    let up = |i: usize| st.heights[i] > s.model.bottom + 0.05;
    let at = ((p[1] - st.origin[1]) / st.cell) as usize * st.nx + ((p[0] - st.origin[0]) / st.cell) as usize;
    assert!(up(at), "nothing stands at {p:?}");
    let (mut seen, mut todo) = (vec![false; st.heights.len()], vec![at]);
    while let Some(i) = todo.pop() {
        if seen[i] || !up(i) {
            continue;
        }
        seen[i] = true;
        let (x, y) = (i % st.nx, i / st.nx);
        if x == 0 || y == 0 || x + 1 == st.nx || y + 1 == st.ny {
            return true;
        }
        todo.extend([i - 1, i + 1, i - st.nx, i + st.nx]);
    }
    false
}

/// The plan, and the same once the left corners and slots are done too.
fn twice(s: &job::Setup, own: &[Value]) -> (Vec<job::Path>, Vec<job::Path>) {
    let plan = auto::plan(s, own, 4, &mut || false).unwrap();
    let left = review::left(s, &plan.paths, &sheet_after(s, &plan.paths));
    let mut ops = plan.ops.clone();
    for (i, o) in auto::rework(s, &plan.ops, &plan.paths, &left, own).unwrap().into_iter().rev() {
        ops.insert(i, o);
    }
    let again = job::plan_all(s, &ops).into_iter().map(|d| d.1.unwrap()).collect();
    (plan.paths, again)
}

#[test]
fn what_is_cut_out_stays_held_through_all_steps() {
    // A window with a narrow slot at its side, and a plain one: a thinner cutter goes around both.
    let window = polygon(&[[40., 40.], [100., 40.], [100., 67.], [130., 67.], [130., 72.], [100., 72.], [100., 100.], [40., 100.]]);
    for l in [window, rect(40., 40., 60., 60.)] {
        let s = in_sheet(block([200., 150., 10.], vec![cutout(l, 10.)]), 10.);
        let (first, again) = twice(&s, &starter());
        assert!(again.len() > first.len() || first.iter().any(|q| q.tool.number != first[0].tool.number), "a second cutter is needed");
        for paths in [first, again] {
            for k in 1..=paths.len() {
                assert!(held(&s, &paths[..k], [70., 70.]), "the piece is loose after {}", paths[k - 1].name);
                assert!(held(&s, &paths[..k], [20., 20.]), "the part is loose after {}", paths[k - 1].name);
            }
        }
    }
}

#[test]
fn a_step_for_leftovers_keeps_the_tabs_somebody_placed() {
    let mut h = open("step");
    h.go("part", json!({"tabs": 0}));
    let i = array_of(&h.doc["setups"][0]["ops"]).len() - 1;
    let spots = json!([{"type": "edge", "point": [0, 30, 0]}]);
    h.doc["setups"][0]["ops"][i]["p"]["tab_spots"] = spots.clone();
    h.go("finish", json!({}));
    let ops = array_of(&h.doc["setups"][0]["ops"]);
    for o in ops.iter().filter(|o| o["kind"] == "contour" && o["p"]["what"] == "Nur außen") {
        assert_eq!(o["p"]["tab_spots"], spots, "{}", o["name"]);
    }
}

#[test]
fn leftovers_do_not_pile_up() {
    // With nothing but the cutter that was there already, there is nothing more to do.
    let mut h = open("slots");
    h.go("part", json!({"tool": "3"}));
    let before = h.doc.clone();
    for n in [1, 2, 4, 5, 6, 7, 8, 9, 10, 11] {
        h.go("toggle", json!({"panel": "tools", "row": n.to_string()}));
    }
    assert_eq!(h.go("finish", json!({}))["added"], json!([]));
    assert_eq!(h.doc, before);
    // However often it is pressed, every step can be calculated.
    for name in ["slots", "step", "plate", "corners", "levels"] {
        let mut h = open(name);
        h.go("part", json!({"tool": "3"}));
        let mut last = usize::MAX;
        for _ in 0..4 {
            last = array_of(&h.go("finish", json!({}))["added"]).len();
            let bad: Vec<Value> = array_of(&h.doc["setups"][0]["ops"]).into_iter().filter(|o| o["error"].is_string()).collect();
            assert!(bad.is_empty(), "{name}: {bad:?}");
        }
        assert_eq!(last, 0, "{name}: the fourth time there is still something");
        h.go("post", json!({"file": name}));
    }
}

#[test]
fn a_drill_does_only_the_holes_it_reaches() {
    let hole = |x: f64, to: f64| pocket(circle([x, 20.], 2.5), 50., to);
    let s = in_sheet(block([100., 60., 50.], vec![hole(20., 40.), hole(50., 38.), cutout(circle([70., 30.], 2.5), 50.)]), 10.);
    let mut own = only(&[3, 8]);
    (own[0]["flute_length"], own[0]["reach"]) = (json!(55), json!(60));
    let plan = auto::plan(&s, &own, 4, &mut || false).unwrap();
    assert_eq!(plan.problems, Vec::<String>::new());
    let drilled = plan.paths.iter().find(|q| q.tool.number == 8).expect("the flat holes are drilled");
    let deepest = drilled.moves.iter().map(|m| m.to()[2]).fold(f64::MAX, f64::min);
    assert!((deepest - 38.0).abs() < 1e-6, "{deepest}");
    // The one it does not reach is named with the length it takes.
    let told = review::unfinished(&s, &plan.paths, &sheet_after(&s, &plan.paths), &own);
    assert!(told.len() == 1 && told[0].contains("T8") && told[0].contains("zu kurz") && told[0].contains("51.7 mm"), "{told:?}");
}

#[test]
fn a_cutter_as_long_as_the_part_is_deep_is_long_enough() {
    let s = in_sheet(block([100., 60., 10.], vec![pocket(rect(20., 20., 40., 20.), 10., 4.)]), 10.);
    let mut t = tool(1);
    (t["flute_length"], t["reach"]) = (json!(6), json!(6));
    // What turning the model leaves of a depth of 6 mm.
    let mut f = s.model.features.iter().find(|f| f.kind == Kind::Pocket).unwrap().clone();
    f.to = 4.0 - 1e-9;
    assert_eq!(auto::suits(&s, &f, &t), auto::Fit::Whole);
    f.to = 3.9;
    assert_eq!(auto::suits(&s, &f, &t), auto::Fit::Stubby);
}

#[test]
fn a_short_main_cutter_leaves_the_roughing_to_a_longer_one() {
    let mut h = open("curved");
    let s = h.setup(json!({"material": "Hartholz"}));
    let mut own = only(&[1, 3, 4]);
    (own[1]["flute_length"], own[1]["reach"]) = (json!(8), json!(8));
    (own[0]["flute_length"], own[0]["reach"]) = (json!(40), json!(45));
    let plan = auto::plan(&s, &own, 4, &mut || false).unwrap();
    let rough = plan.paths.iter().zip(&plan.ops).find(|o| o.1["kind"] == "rough").unwrap().0;
    assert_eq!(rough.tool.number, 1, "{:?}", plan.problems);
    assert!(!plan.problems.iter().any(|p| p.contains("ins Volle")), "{:?}", plan.problems);
}

#[test]
fn a_sheet_as_large_as_the_part_is_cut_to_shape_too() {
    for (name, around) in [("plate", true), ("curved", true), ("spline", true), ("step", false), ("wedge", false)] {
        let mut h = open(name);
        let done = h.go("part", json!({"stock_side": 0}));
        assert_eq!(done["found"], json!([]), "{name}");
        assert_eq!(array_of(&done["steps"]).contains(&json!("Ausschneiden")), around, "{name}: {done}");
        h.go("post", json!({"file": name}));
    }
}

#[test]
fn planning_again_keeps_what_the_form_does_not_ask() {
    let mut h = open("plate");
    h.go("part", json!({"stock_top": 1, "stock_side": 8, "tabs": 2, "material": "Aluminium"}));
    let id = h.doc["setups"][0]["id"].clone();
    // Somebody sets a height above the clamps, and a zero of their own.
    h.go("edit", json!({"row": id}));
    let mut p = h.forms.pop().unwrap().1;
    (p["safe"], p["zero"], p["zero_z"]) = (json!(35), json!("Modellursprung"), json!("Unterseite"));
    h.go("setup", p);
    assert_eq!(h.doc["setups"][0]["p"]["made_by"], "part");
    let form = app::choices(&mut h, "part", &json!({})).unwrap();
    assert_eq!((&form["setup"]["default"], &form["origin"]["visible"], &form["tabs"]["default"], &form["stock_side"]["default"]), (&id, &json!(false), &json!(2), &json!(8)));
    assert!(form["setup"]["hint"].as_str().unwrap().contains("Modellursprung"));
    h.go("part", json!({"setup": id, "material": "Aluminium", "stock_top": 1, "stock_side": 8}));
    let s = &h.doc["setups"][0];
    assert_eq!((&s["p"]["safe"], &s["p"]["zero"], &s["p"]["zero_z"]), (&json!(35), &json!("Modellursprung"), &json!("Unterseite")));
    assert_eq!(array_of(&s["ops"]).last().unwrap()["p"]["tabs"], 2);
    // Of another setup the form shows that one's answers; for a new one the sheet is faced already.
    h.go("part", json!({"setup": "new", "stock_top": 0, "tabs": 5, "material": "Weichholz"}));
    let of = |h: &mut Fake, id: &Value| app::choices(h, "part", &json!({"setup": id})).unwrap();
    assert_eq!((&of(&mut h, &id)["material"]["default"], &of(&mut h, &id)["tabs"]["default"], &of(&mut h, &id)["stock_top"]["default"]), (&json!("Aluminium"), &json!(2), &json!(1)));
    assert_eq!(of(&mut h, &json!("new"))["stock_top"]["default"], 0);
}

#[test]
fn the_chosen_side_and_bodies_stay_when_planned_again() {
    let mut h = open("plate");
    let id = h.go("part", json!({}))["setup"].clone();
    // The fixture knows only the part as it lies: what was asked for shows in what is asked again.
    h.doc["setups"][0]["p"]["side"] = json!("+Z");
    h.go("part", json!({"setup": id}));
    assert_eq!(h.doc["setups"][0]["p"]["side"], "+Z");
    h.doc["setups"][0]["p"]["side"] = json!("-Z");
    assert_eq!(app::choices(&mut h, "part", &json!({})).unwrap()["side"]["default"], "-Z");
}

#[test]
fn the_tabs_of_a_plan_are_those_that_hold_the_part() {
    let mut h = open("plate");
    let id = h.go("part", json!({"tabs": 6}))["setup"].clone();
    // One along a wall needs none, and comes last.
    h.go("contour", json!({"tool": "1", "tabs": 0, "picks": [{"type": "face", "point": [43.5, 72, 10]}]}));
    h.go("part", json!({"setup": id}));
    assert_eq!(array_of(&h.doc["setups"][0]["ops"]).last().unwrap()["p"]["tabs"], 6);
    // Cut-outs alone, in a sheet as large as the part.
    let mut h = open("leftover");
    let id = h.go("part", json!({"stock_side": 0, "tabs": 6}))["setup"].clone();
    h.go("part", json!({"setup": "new", "tabs": 0}));
    h.go("part", json!({"setup": id, "stock_side": 0}));
    assert_eq!(array_of(&h.doc["setups"][0]["ops"]).last().unwrap()["p"]["tabs"], 6);
}

#[test]
fn a_zero_of_one_setup_is_not_what_the_next_part_gets() {
    let mut h = open("plate");
    let id = h.go("part", json!({"origin": "Mitte, Unterseite"}))["setup"].clone();
    h.go("setup", json!({"op": id, "zero": "Modellursprung", "zero_z": "Unterseite"}));
    // The host sends a field that is hidden this way as it was.
    h.go("part", json!({"setup": id, "origin": "Vorne links, Oberseite"}));
    assert_eq!((&h.doc["setups"][0]["p"]["zero"], &h.user["part"]["origin"]), (&json!("Modellursprung"), &json!("Mitte, Unterseite")));
}

#[test]
fn a_part_that_is_cut_out_is_not_cut_out_again_from_below() {
    let mut h = open("board");
    h.go("part", json!({}));
    let done = h.go("part", json!({"setup": "new", "stock_side": 0, "side": "-Z"}));
    assert_eq!(done["steps"], json!(["Kante anfasen"]));
    assert!(done["hint"].to_string().contains("Setup 1") && !done["found"].to_string().contains("nicht gefräst"), "{done}");
    let told = h.go("post", json!({"file": "b", "setup": done["setup"]}))["warnings"].to_string();
    assert!(!told.contains("Außenkontur") && !told.contains("gefräst"), "{told}");
    // Edited as it is, it stays so; a part of its own is cut out.
    saved_again(&mut h, done["setup"].as_str().unwrap());
    assert_eq!(h.doc["setups"][1]["p"]["cut_out"], true);
    let mut h = open("plate");
    h.go("part", json!({}));
    let why = h.refuse("part", json!({"setup": "new", "stock_side": 0, "side": "-Z"}));
    assert!(why.contains("schon in \"Setup 1\""), "{why}");
    let mut h = open("plate");
    assert!(h.go("part", json!({"stock_side": 0, "side": "-Z"}))["steps"].to_string().contains("Ausschneiden"));
}

#[test]
fn leftovers_of_cut_outs_come_after_a_step_for_those_alone() {
    let mut h = open("slots");
    h.go("setup", json!({}));
    h.go("pocket", json!({"tool": "3"}));
    h.go("contour", json!({"tool": "3", "what": "Nur Ausschnitte", "tabs": 0}));
    h.go("contour", json!({"tool": "3", "what": "Nur außen"}));
    let added = h.go("finish", json!({}))["added"].to_string();
    assert!(added.contains("Ausschnitte (Rest) mit T2") && added.contains("Außenkontur (Rest) mit T2"), "{added}");
    assert_eq!(h.go("simulate", json!({}))["found"], json!([]));
    // Notches in the outline of a sheet as large as the part.
    for side in [0, 2] {
        let mut h = open("slots");
        let done = h.go("part", json!({"tool": "3", "stock_side": side}));
        assert!(!done["found"].to_string().contains("bleibt im Rohteil"), "{done}");
        assert!(h.go("finish", json!({}))["added"].to_string().contains("Außenkontur (Rest) mit T2"));
        assert_eq!(h.go("simulate", json!({}))["found"], json!([]), "{side}");
    }
}

#[test]
fn a_hole_in_a_pocket_is_not_the_pocket() {
    // A neck that no cutter of the user's gets into, and only the hole is done.
    let neck = polygon(&[[20., 20.], [60., 20.], [60., 37.], [80., 37.], [80., 42.], [60., 42.], [60., 60.], [20., 60.]]);
    let mut hole = cutout(circle([40., 40.], 8.), 5.);
    hole.from = 5.;
    let s = in_sheet(block([120., 80., 10.], vec![pocket(neck, 10., 5.), hole]), 10.);
    let own = only(&[1]);
    let ops = vec![json!({"id": "o1", "kind": "contour", "name": "a", "on": true, "tool": tool(1), "p": {"tool": "1", "what": "Alles", "tabs": 4}})];
    let paths: Vec<job::Path> = job::plan_all(&s, &ops).into_iter().map(|d| d.1.unwrap()).collect();
    let left = review::left(&s, &paths, &sheet_after(&s, &paths));
    let steps = auto::rework(&s, &ops, &paths, &left, &own).unwrap();
    assert!(steps.iter().any(|o| o.1["kind"] == "pocket"), "{steps:?}");
}

#[test]
fn a_long_low_ramp_is_a_slope_and_no_chamfer() {
    let s = open("chamfer").setup(json!({}));
    let c = &s.model.chamfers[0];
    assert!(auto::breaks_edge(c));
    let mut ramp = solidcraft_cnc::model::Chamfer { low: 7.5, high: 10.0, angle: 85.0, ..c.clone() };
    assert!(!auto::breaks_edge(&ramp));
    (ramp.angle, ramp.low) = (60.0, 8.0);
    assert!(auto::breaks_edge(&ramp));
}

#[test]
fn automatic_keeps_a_plan_together() {
    for name in ["slots", "plate", "board", "leftover", "levels"] {
        let mut h = open(name);
        h.go("part", json!({}));
        let before = array_of(&h.doc["setups"][0]["ops"]);
        assert_eq!(h.go("assign", json!({"which": "all", "tool": "auto"}))["lost"], json!([]), "{name}");
        for o in &before {
            saved_again(&mut h, o["id"].as_str().unwrap());
        }
        for (a, b) in before.iter().zip(&array_of(&h.doc["setups"][0]["ops"])) {
            assert_eq!((&a["tool"]["number"], &a["minutes"], &a["warning"]), (&b["tool"]["number"], &b["minutes"], &b["warning"]), "{name} {}", a["name"]);
        }
        h.go("post", json!({"file": "a"}));
    }
}

#[test]
fn a_cutter_that_is_gone_is_replaced_by_one_that_is_there() {
    let mut h = open("slots");
    h.go("part", json!({}));
    let mut t = tool(2);
    (t["number"], t["name"], t["old"]) = (json!(30), json!("Zweiter"), json!(""));
    h.go("tool", t);
    h.go("toggle", json!({"panel": "tools", "row": "2"}));
    h.go("assign", json!({"which": "tool:2", "tool": "auto"}));
    assert!(array_of(&h.doc["setups"][0]["ops"]).iter().all(|o| o["tool"]["number"] != 2));
    assert_eq!(h.go("post", json!({"file": "a"}))["warnings"], json!([]));
    // A thin one for everything leaves nothing for the steps after it: they go off, and it is said.
    let mut h = open("slots");
    h.go("part", json!({}));
    let done = h.go("assign", json!({"which": "tool:3", "tool": "2"}));
    assert!(done["lost"].to_string().contains("ausgeschaltet"), "{done}");
    h.go("post", json!({"file": "a"}));
    // A drill is replaced by one of its size or not at all.
    let mut h = open("leftover");
    h.go("part", json!({}));
    let drill = array_of(&h.doc["setups"][0]["ops"]).into_iter().find(|o| o["kind"] == "drill").unwrap();
    h.go("toggle", json!({"panel": "tools", "row": drill["tool"]["number"].to_string()}));
    let why = h.refuse("assign", json!({"which": drill["id"], "tool": "auto"}));
    assert!(why.contains("Bohrer mit 5"), "{why}");
}

/// The form as it opens and is saved without a change.
fn saved_again(h: &mut Fake, row: &str) -> Value {
    h.go("edit", json!({"row": row}));
    let (entry, p) = h.forms.pop().unwrap();
    h.go(&entry, p)
}

#[test]
fn steps_that_were_planned_can_be_edited() {
    for name in ["plate", "slots", "levels", "curved", "step"] {
        let mut h = open(name);
        h.go("part", json!({}));
        h.go("finish", json!({}));
        let before = h.doc["setups"][0].clone();
        saved_again(&mut h, before["id"].as_str().unwrap());
        for o in array_of(&before["ops"]) {
            saved_again(&mut h, o["id"].as_str().unwrap());
        }
        for (a, b) in array_of(&before["ops"]).iter().zip(&array_of(&h.doc["setups"][0]["ops"])) {
            for key in ["name", "minutes", "warning", "error"] {
                assert_eq!(a[key], b[key], "{name}: {} {key}", a["name"]);
            }
        }
    }
}

#[test]
fn a_step_keeps_its_name_and_another_cutter_says_what_it_leaves() {
    let mut h = open("plate");
    h.go("setup", json!({}));
    h.go("pocket", json!({"tool": "1"}));
    h.go("copy", json!({"row": "o2"}));
    let name = h.doc["setups"][0]["ops"][1]["name"].clone();
    h.go("pocket", json!({"op": "o3", "tool": "1"}));
    assert_eq!(h.doc["setups"][0]["ops"][1]["name"], name);
    h.go("pocket", json!({"op": "o3", "tool": "1", "name": ""}));
    assert_eq!(h.doc["setups"][0]["ops"][1]["name"], "Tasche fräsen");
    // "Automatisch" for a step that was planned: not the largest one that leaves half of it.
    let mut h = open("plate");
    h.go("part", json!({}));
    let (id, had) = (h.doc["setups"][0]["ops"][0]["id"].clone(), h.tool_of(0));
    h.go("pocket", json!({"op": id, "tool": "auto"}));
    assert!(h.tool_of(0) <= had, "T{} instead of T{had}", h.tool_of(0));
    let told = h.go("pocket", json!({"op": id, "tool": "3"}))["warnings"].to_string();
    assert!(told.contains("D7.00"), "{told}");
    assert!(h.doc["setups"][0]["ops"][0]["p"]["auto"].is_null());
    // The same by "Fräser tauschen".
    let mut h = open("plate");
    h.go("part", json!({}));
    let done = h.go("assign", json!({"which": h.doc["setups"][0]["ops"][0]["id"], "tool": "3"}));
    assert!(done["lost"].to_string().contains("D7.00"), "{done}");
}

#[test]
fn a_setup_of_an_earlier_version_keeps_its_machine() {
    let mut h = open("plate");
    h.go("setup", json!({"feed_unit": "mm/s", "change": "M00", "safe": 5, "rpm_min": 9000}));
    let old = h.doc["setups"][0]["p"].clone();
    saved_again(&mut h, "s1");
    for k in ["feed_unit", "change", "safe", "rpm_min"] {
        assert_eq!(h.doc["setups"][0]["p"][k], old[k], "{k}");
    }
    h.go("part", json!({"setup": "s1"}));
    for k in ["feed_unit", "change", "safe", "rpm_min"] {
        assert_eq!(h.doc["setups"][0]["p"][k], old[k], "{k} after planning again");
    }
    // Once the machine is filled in, it holds, and the higher of the two safe heights.
    h.go("machine", json!({"feed_unit": "mm/min", "change": "M06", "safe": 20, "change_z": 30, "rpm_min": 0, "rpm_max": 0, "out1": "Aus", "out2": "Aus"}));
    let told = h.go("post", json!({"file": "a"}))["warnings"].to_string();
    assert!(told.contains("Sicherheitshöhe 5") && told.contains("Vorschubeinheit mm/s") && h.files["a.nc"].contains("Z20"), "{told}");
    let told = h.go("post", json!({"file": "a"}))["warnings"].to_string();
    assert!(!told.contains("Sicherheitshöhe"), "{told}");
}

#[test]
fn the_short_form_of_a_cutter_keeps_or_calculates_its_data() {
    let mut h = open("plate");
    let find = |h: &Fake, n: i64| array_of(&h.user["tools"]).iter().find(|t| t["number"] == n).unwrap().clone();
    h.go("tool", json!({"old": "", "number": 30, "kind": "Schaftfräser", "diameter": 3, "flutes": 1, "more": false}));
    let usual = library::catalogue(library::END).into_iter().find(|t| t["diameter"] == 3.0).unwrap();
    let t = find(&h, 30);
    assert!(t["step_down"] != 1.0 || t["feed"] != 1000.0, "{t}");
    assert_eq!(t["rpm"].as_f64(), usual["rpm"].as_f64());
    // Only the name of an existing one.
    let before = find(&h, 2);
    h.go("tool", json!({"old": "2", "number": 2, "name": "Dünner", "kind": before["kind"], "diameter": before["diameter"], "flutes": before["flutes"], "more": false}));
    for k in ["rpm", "feed", "plunge", "step_down", "step_over", "reach"] {
        assert_eq!(find(&h, 2)[k].as_f64(), before[k].as_f64(), "{k}");
    }
    assert_eq!(find(&h, 2)["name"], "Dünner");
}

#[test]
fn a_cutter_that_is_not_there_stays_so_and_is_named() {
    let mut h = open("plate");
    h.go("part", json!({}));
    let n = h.tool_of(0).to_string();
    h.go("toggle", json!({"panel": "tools", "row": n}));
    h.go("edit", json!({"panel": "tools", "row": n}));
    let p = h.forms.pop().unwrap().1;
    h.go("tool", p);
    let have = |h: &Fake| array_of(&h.user["tools"]).iter().find(|t| t["number"].to_string() == n).unwrap()["have"].clone();
    assert_eq!(have(&h), "nein");
    assert!(h.go("post", json!({"file": "a"}))["warnings"].to_string().contains("Nicht als vorhanden markiert"));
    // A list of an earlier version says nothing about it.
    h.go("tool-file", json!({"what": "Liste speichern"}));
    let csv = String::from_utf8(h.csv.clone()).unwrap();
    let at = csv.lines().next().unwrap().split(';').position(|c| c == "Vorhanden").unwrap();
    let old = csv.lines().map(|l| l.split(';').enumerate().filter(|c| c.0 != at).map(|c| c.1).collect::<Vec<_>>().join(";")).collect::<Vec<_>>().join("\n");
    h.csv = old.into_bytes();
    h.go("tool-file", json!({"what": "Liste laden"}));
    assert_eq!(have(&h), "nein");
}

#[test]
fn with_one_chosen_cutter_the_others_are_not_called_missing() {
    for name in ["plate", "curved", "chamfer", "levels"] {
        let mut h = open(name);
        let found = h.go("part", json!({"tool": "3"}))["found"].to_string();
        assert!(!found.contains("fehlt dir"), "{name}: {found}");
    }
    // A chamfer without its cutter is a chamfer, not a slope for a ball cutter.
    let mut h = open("chamfer");
    let s = h.setup(json!({"material": "Hartholz"}));
    let plan = auto::plan(&s, &only(&[3]), 4, &mut || false).unwrap();
    let told = review::unfinished(&s, &plan.paths, &sheet_after(&s, &plan.paths), &only(&[3])).join("; ") + &plan.problems.join("; ");
    assert!(told.contains("V-Fräser") && !told.contains("Kugelfräser"), "{told}");
}
