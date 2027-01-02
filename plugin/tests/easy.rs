//! "Teil fräsen", "Reste fräsen", "Meine Maschine", and the short forms.

mod common;
use common::*;
use solidcraft_cnc::drop::Shape;
use solidcraft_cnc::{app, auto, job, library, review, sim};
use serde_json::{json, Value};

/// SolidCraft as designs/make.py recorded it.
fn setup(name: &str) -> job::Setup {
    let p = json!({"material": "Hartholz"});
    let path = format!("{}/tests/answers/{name}.json", env!("CARGO_MANIFEST_DIR"));
    let said: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let Some(calls) = said.as_array() else { return open(name).setup(p) };
    let mut ask = |c: &str, a: Value| {
        let call = calls.iter().find(|k| k["command"] == c && k["params"] == a).ok_or(format!("no answer to {c} {a}"))?;
        call["error"].as_str().map_or_else(|| Ok(call["answer"].clone()), |e| Err(e.to_string()))
    };
    job::read_setup(&mut ask, &p).unwrap()
}

fn starter() -> Vec<Value> {
    library::owned(&library::starter())
}

/// The sheet after all of it, and by how much it is cut into the part.
fn milled(s: &job::Setup, paths: &[job::Path]) -> (sim::Stock, f64) {
    let mut stock = sim::Stock::new(s.stock, 0.0, s.stock_top, s.model.bottom, 500);
    for p in paths {
        stock.cut(&p.tool, &p.moves).unwrap();
    }
    let mut into = 0.0_f64;
    for j in 0..stock.ny {
        for i in 0..stock.nx {
            let (p, w) = (stock.center(i, j), stock.cell);
            // The lowest close by, or each wall would count.
            let around = [[0.0, 0.0], [w, 0.0], [-w, 0.0], [0.0, w], [0.0, -w], [w, w], [-w, w], [w, -w], [-w, -w]];
            let part = around.iter().map(|d| s.part.height([p[0] + d[0], p[1] + d[1]], 1e-3, Shape::Flat, f64::MIN)).fold(f64::MAX, f64::min);
            into = into.max(part - stock.heights[j * stock.nx + i]);
        }
    }
    (stock, into)
}

fn kinds(ops: &Value) -> Vec<&str> {
    ops.as_array().unwrap().iter().map(|o| o["kind"].as_str().unwrap()).collect()
}

/// Plans a part: nothing is cut into it, and what is left is as told.
fn planned(name: &str, left: &[&str]) -> (job::Setup, auto::Plan) {
    let s = setup(name);
    let own = starter();
    let plan = auto::plan(&s, &own, 4, &mut || false).unwrap_or_else(|e| panic!("{name}: {e}"));
    assert_eq!(plan.problems, Vec::<String>::new(), "{name}");
    let (stock, into) = milled(&s, &plan.paths);
    assert!(into < 0.06, "{name}: {into} into the part");
    if plan.later.is_empty() {
        let told = review::unfinished(&s, &plan.paths, &stock, &own);
        assert_eq!(told.len(), left.len(), "{name}: {told:?}");
        assert!(told.iter().zip(left).all(|(t, l)| t.contains(l)), "{name}: {told:?}");
    }
    (s, plan)
}

#[test]
fn flat_parts_are_planned_in_the_right_order() {
    for (name, steps) in [
        ("plate", vec!["pocket", "contour"]), ("step", vec!["pocket", "contour"]), ("corners", vec!["pocket", "contour"]), ("keyhole", vec!["pocket", "contour"]),
        ("chamfer", vec!["chamfer", "contour"]), ("levels", vec!["pocket", "chamfer", "contour"]), ("spline", vec!["contour"]),
        // Slots that are narrower than the main cutter: in the middle, and in the outline.
        ("slots", vec!["pocket", "contour", "contour", "contour"]),
    ] {
        let (_, plan) = planned(name, &[]);
        assert_eq!(kinds(&json!(plan.ops)), steps, "{name}");
    }
}

#[test]
fn slopes_are_roughed_then_finished() {
    for name in ["curved", "wedge"] {
        assert_eq!(kinds(&json!(planned(name, &[]).1.ops)), ["rough", "parallel", "contour"], "{name}");
    }
    assert_eq!(kinds(&json!(planned("leftover", &[]).1.ops)), ["rough", "pocket", "drill", "parallel", "contour"]);
    // A rounded floor with a radius smaller than the only ball cutter's.
    planned("board", &["Geneigte oder gewölbte Flächen"]);
}

#[test]
fn undercuts_and_many_holes_are_planned_too() {
    for name in ["below", "rounded", "stool", "undercut", "flange", "notch", "joinery"] {
        planned(name, &[]);
    }
    // A floor that goes on under something else is roughed, as no pocket path fits there.
    assert_eq!(kinds(&json!(planned("crossed", &[]).1.ops)), ["rough", "contour"]);
}

#[test]
fn what_takes_long_is_calculated_later() {
    for name in ["fittings", "edged"] {
        let (_, plan) = planned(name, &[]);
        assert_eq!((plan.later.len(), plan.paths.len() + 1), (1, plan.ops.len()), "{name}");
        assert_eq!(plan.ops[plan.later[0]]["kind"], "parallel");
    }
}

#[test]
fn only_the_user_s_own_cutters_are_planned_with() {
    let s = setup("plate");
    let only = |numbers: &[i64]| -> Vec<Value> { starter().into_iter().filter(|t| numbers.contains(&t["number"].as_i64().unwrap())).collect() };
    let none = auto::plan(&s, &[], 4, &mut || false).err().unwrap();
    assert!(none.contains("Schaftfräser"), "{none}");
    // The D7 hole is too small for 8 mm: another cutter does it, or it is told.
    let plan = auto::plan(&s, &only(&[3, 1]), 4, &mut || false).unwrap();
    assert!(plan.paths.iter().any(|p| p.tool.number == 1));
    let own = only(&[3]);
    let plan = auto::plan(&s, &own, 4, &mut || false).unwrap();
    assert!(plan.paths.iter().all(|p| p.tool.number == 3));
    let told = review::unfinished(&s, &plan.paths, &milled(&s, &plan.paths).0, &own);
    assert!(told.len() == 2 && told[0].contains("D7.00") && told[1].contains("D6.00") && told[0].contains("Dafür fehlt dir ein Bohrer mit 7.0 mm oder ein Fräser mit höchstens 6 mm"), "{told:?}");
    // No ball cutter for a curved part.
    let plan = auto::plan(&setup("curved"), &only(&[3]), 4, &mut || false).unwrap();
    assert!(plan.problems.iter().any(|p| p.contains("fehlt dir ein Kugelfräser")), "{:?}", plan.problems);
}

#[test]
fn one_button_makes_the_whole_program() {
    let mut h = open("plate");
    h.preview = true;
    h.go("part", json!({"stock_top": 1}));
    let drawn = h.drawn.len();
    assert!(drawn >= 5, "zero, sheet and finished part: {drawn}");
    assert_eq!(h.doc, Value::Null);
    h.preview = false;
    let done = h.go("part", json!({"material": "MDF / Multiplex", "stock_side": 8, "stock_top": 1, "origin": "Mitte, Unterseite", "tabs": 3}));
    assert_eq!(done["steps"], json!(["Oberfläche fräsen", "Tasche fräsen", "Ausschneiden"]), "{done}");
    assert_eq!(done["found"], json!([]));
    // Every inner corner of this part is round already.
    assert_eq!(done["hint"], Value::Null);
    let p = h.doc["setups"][0]["p"].clone();
    assert_eq!((&p["zero"], &p["zero_z"], &p["material"]), (&json!("Modell Mitte"), &json!("Unterseite"), &json!("MDF / Multiplex")));
    assert!(h.said.last().unwrap().1.contains("3 Schritte"), "{:?}", h.said);
    // What it made can be shown and written at once.
    assert_eq!(h.go("simulate", json!({}))["found"], json!([]));
    assert_eq!(h.go("post", json!({"file": "a"}))["warnings"], json!([]));
    // The next time its form has the same answers, and plans the same setup again.
    let form = app::choices(&mut h, "part", &json!({})).unwrap();
    assert_eq!((&form["stock_side"]["default"], &form["origin"]["default"], &form["tabs"]["default"]), (&json!(8), &json!("Mitte, Unterseite"), &json!(3)));
    assert_eq!((&form["setup"]["default"], &form["setup"]["visible"]), (&done["setup"], &json!(true)));
    h.go("part", json!({"setup": done["setup"]}));
    assert_eq!((array_of(&h.doc["setups"]).len(), kinds(&h.doc["setups"][0]["ops"])), (1, vec!["pocket", "contour"]));
    h.go("part", json!({"setup": "new"}));
    assert_eq!(array_of(&h.doc["setups"]).len(), 2);
    assert_ne!(h.doc["setups"][0]["name"], h.doc["setups"][1]["name"]);
    // A setup made by hand is not the one to replace.
    h.go("setup", json!({}));
    assert_eq!(app::choices(&mut h, "part", &json!({})).unwrap()["setup"]["default"], "new");
}

#[test]
fn leftovers_are_milled_at_the_press_of_a_button() {
    let mut h = open("step");
    let done = h.go("part", json!({}));
    assert!(done["hint"].as_str().unwrap().contains("8 Innenecken bleiben rund (Radius 4 mm)"), "{done}");
    // Sharper inner corners, with a thinner cutter and before the part is cut out.
    let done = h.go("finish", json!({}));
    assert!(done["added"][0].as_str().unwrap().contains("mit T1"), "{done}");
    let ops = array_of(&h.doc["setups"][0]["ops"]).clone();
    assert_eq!(ops.last().unwrap()["kind"], "contour");
    assert!(h.go("post", json!({"file": "a"}))["warnings"].to_string().len() < 400);
    let ids: std::collections::BTreeSet<String> = ops.iter().map(|o| o["id"].to_string()).collect();
    assert_eq!(ids.len(), ops.len());
    // By hand, with something forgotten; then there is nothing left to do.
    let mut h = open("plate");
    h.go("setup", json!({}));
    h.go("contour", json!({"tool": "1"}));
    h.go("finish", json!({"row": "s1"}));
    assert_eq!(kinds(&h.doc["setups"][0]["ops"]).last(), Some(&"contour"));
    let found = h.go("simulate", json!({}))["found"].clone();
    assert_eq!(found, json!([]));
    assert_eq!(h.go("finish", json!({}))["added"], json!([]));
    assert!(h.said.last().unwrap().1.contains("geht nichts mehr weg") || h.said.last().unwrap().1.contains("Nichts zu tun"), "{:?}", h.said);
}

/// What a form sends when nothing in it is touched.
fn untouched(entry: &str) -> Value {
    let all: Value = serde_json::from_str(include_str!("../../package/solidcraft-cnc/plugin.json")).unwrap();
    let form = array_of(&all["runtime"]["entries"]).iter().find(|e| e["name"] == entry).unwrap()["input_schema"]["properties"].clone();
    let mut out = serde_json::Map::new();
    for (key, field) in form.as_object().unwrap() {
        if !field["default"].is_null() {
            out.insert(key.clone(), field["default"].clone());
        }
    }
    Value::Object(out)
}

fn holds(when: &Value, all: &Value) -> bool {
    if let Some(list) = when["all"].as_array() {
        return list.iter().all(|w| holds(w, all));
    }
    if let Some(list) = when["any"].as_array() {
        return list.iter().any(|w| holds(w, all));
    }
    let v = &all[when["field"].as_str().unwrap()];
    if when["eq"].is_null() { array_of(&when["in"]).contains(v) } else { *v == when["eq"] }
}

#[test]
fn folded_settings_have_the_values_that_hold_without_them() {
    let manifest: Value = serde_json::from_str(include_str!("../../package/solidcraft-cnc/plugin.json")).unwrap();
    let fields = |entry: &str| array_of(&manifest["runtime"]["entries"]).iter().find(|e| e["name"] == entry).unwrap()["input_schema"]["properties"].clone();
    let sent = |entry: &str, more: bool, way: Option<&str>| -> Value {
        let mut all = untouched(entry);
        all["more"] = json!(more);
        if let Some(way) = way {
            all["way"] = json!(way);
        }
        let fields = fields(entry);
        let shown = |k: &str| fields[k].get("x-solidcraft-visible-when").is_none_or(|w| holds(w, &all));
        Value::Object(all.as_object().unwrap().iter().filter(|(k, _)| shown(k)).map(|(k, v)| (k.clone(), v.clone())).collect())
    };
    for (name, entry, tool, way) in [
        ("plate", "pocket", "1", None), ("plate", "contour", "1", None), ("plate", "drill", "9", None), ("curved", "rough", "3", None), ("curved", "parallel", "4", None), ("chamfer", "chamfer", "6", None),
        ("plate", "face", "3", None), ("curved", "rough", "3", Some("Schonend (adaptiv)")), ("plate", "pocket", "1", Some("Schonend (adaptiv)")),
    ] {
        let run = |more: bool| {
            let mut h = open(name);
            h.go("setup", json!({"stock_top": 1}));
            let mut p = sent(entry, more, way);
            p["tool"] = json!(tool);
            if let Some(way) = way {
                p["way"] = json!(way);
            }
            h.go(entry, p.clone());
            let op = h.doc["setups"][0]["ops"][0].clone();
            assert!(op["p"]["more"].is_null() && op["p"]["way"].is_null(), "{op}");
            h.go("post", json!({"file": "a", "replace": true}));
            (p.as_object().unwrap().len(), op["kind"].clone(), h.files["a.nc"].clone())
        };
        let (short, long) = (run(false), run(true));
        assert!(short.0 + 5 < long.0, "{entry}: {} of {} fields", short.0, long.0);
        assert_eq!((short.1, short.2), (long.1, long.2), "{entry} {way:?}");
    }
    // At most seven fields at first, mostly fewer.
    for entry in ["part", "setup", "face", "pocket", "contour", "chamfer", "drill", "rough", "parallel", "post", "machine", "simulate", "assign", "tool-file"] {
        let fields = fields(entry);
        let all = untouched(entry);
        let folded: Vec<&Value> = fields.as_object().unwrap().values().filter(|f| f["x-solidcraft-section-open"] == false).map(|f| &f["x-solidcraft-section"]).collect();
        let n = fields.as_object().unwrap().iter().filter(|(k, f)| !["op", "rows", "more", "setup"].contains(&k.as_str()) && f.get("x-solidcraft-visible-when").is_none_or(|w| holds(w, &all)) && !folded.contains(&&f["x-solidcraft-section"])).count();
        assert!(n <= 8, "{entry}: {n} fields");
    }
}

#[test]
fn a_form_opens_with_what_an_earlier_version_stored() {
    let mut h = open("plate");
    h.go("setup", json!({"feed_unit": "mm/s", "change": "M00", "safe": 9}));
    h.go("adaptive2d", json!({"tool": "1", "load": 20, "out1": "Wie im Setup"}));
    h.go("contour", json!({"tool": "1", "tabs": 2}));
    h.go("contour", json!({"tool": "1", "picks": [{"type": "face", "point": [43.5, 72, 10]}]}));
    let form = |h: &mut Fake, row: &str| {
        h.go("edit", json!({"row": row}));
        h.forms.pop().unwrap()
    };
    let (entry, p) = form(&mut h, "o2");
    assert_eq!((entry.as_str(), &p["way"], &p["more"], &p["load"], &p["out1"]), ("pocket", &json!("Schonend (adaptiv)"), &json!(true), &json!(20), &json!("Wie bei der Maschine")));
    // Saved as it is, it stays what it was.
    let before = h.doc["setups"][0]["ops"][0].clone();
    h.go(&entry, p);
    let after = h.doc["setups"][0]["ops"][0].clone();
    assert_eq!((&before["kind"], &before["minutes"]), (&after["kind"], &after["minutes"]));
    // To the other way of clearing and back.
    h.go("pocket", json!({"op": "o2", "tool": "1"}));
    assert_eq!(h.doc["setups"][0]["ops"][0]["kind"], "pocket");
    let (_, p) = form(&mut h, "o3");
    assert_eq!((&p["what"], &p["more"]), (&json!("Nur außen"), &json!(false)));
    assert_eq!(form(&mut h, "o4").1["what"], "Ausgewählte Konturen");
    let (_, p) = form(&mut h, "s1");
    assert!(p["feed_unit"].is_null() && p["change"].is_null() && p["safe"] == 9 && p["more"] == true, "{p}");
    // Every value it opens with is one the form has.
    let manifest: Value = serde_json::from_str(include_str!("../../package/solidcraft-cnc/plugin.json")).unwrap();
    for row in ["o2", "o3", "o4", "s1"] {
        let (entry, p) = form(&mut h, row);
        let fields = array_of(&manifest["runtime"]["entries"]).iter().find(|e| e["name"] == entry.as_str()).unwrap()["input_schema"]["properties"].clone();
        for (k, v) in p.as_object().unwrap() {
            assert!(!fields[k].is_null(), "{entry} has no {k}");
            assert!(fields[k]["enum"].as_array().is_none_or(|e| e.contains(v)), "{entry} {k}: {v}");
        }
    }
}

#[test]
fn the_machine_is_set_once_for_all_designs() {
    let mut h = open("plate");
    // A design of an earlier version has the machine in its setup.
    h.go("setup", json!({"feed_unit": "mm/s", "change": "M00"}));
    h.go("contour", json!({"tool": "1", "tabs": 0}));
    let feeds = |h: &Fake| h.files["a.nc"].lines().find_map(|l| l.split(" F").nth(1).map(|f| f.trim().parse::<f64>().unwrap())).unwrap();
    h.go("post", json!({"file": "a"}));
    let slow = feeds(&h);
    assert!(h.files["a.nc"].contains("M00") && h.said.iter().any(|s| s.1.contains("\"Meine Maschine\" ist noch nicht ausgefüllt")));
    assert!(h.refuse("machine", json!({"rpm_min": 9000, "rpm_max": 8000})).contains("Drehzahl"));
    h.go("machine", json!({"feed_unit": "mm/min", "change": "M06", "safe": 12, "change_z": 30, "rpm_min": 0, "rpm_max": 0, "out1": "Beim Fräsen", "out2": "Aus"}));
    h.said.clear();
    let done = h.go("post", json!({"file": "a", "replace": true}));
    let text = &h.files["a.nc"];
    assert!((feeds(&h) / slow - 60.0).abs() < 1.5 && text.contains("M06") && text.contains("M08") && text.contains("Z12"), "{text}");
    // It is said once that the design was different.
    assert!(done["warnings"].to_string().contains("mm/s"), "{done}");
    assert!(!h.go("post", json!({"file": "a", "replace": true}))["warnings"].to_string().contains("mm/s"));
    assert!(!h.said.iter().any(|s| s.1.contains("noch nicht ausgefüllt")));
    // One part with high clamps.
    h.go("setup", json!({"op": "s1", "safe": 25}));
    h.go("post", json!({"file": "a", "replace": true}));
    assert!(h.files["a.nc"].contains("Z25"));
    h.go("setup", json!({"op": "s1", "safe": 0}));
    h.go("post", json!({"file": "a", "replace": true}));
    assert!(h.files["a.nc"].contains("Z12") && !h.files["a.nc"].contains("Z25"));
    h.go("machine", json!({"panel": "tools", "event": "button"}));
    assert_eq!(h.forms.pop().unwrap().0, "machine");
}

#[test]
fn tools_that_the_user_does_not_have_are_left_out() {
    let mut h = open("plate");
    h.go("setup", json!({}));
    h.go("pocket", json!({"tool": "auto"}));
    assert_eq!(h.tool_of(0), 1);
    h.go("toggle", json!({"panel": "tools", "row": "1"}));
    assert_eq!(h.cells["tools/tools/0/have"], "nein");
    // No longer offered, but where it is used it can stay.
    let offered = |h: &mut Fake, op: &str| -> Vec<String> {
        let form = app::choices(h, "pocket", &json!({"op": op})).unwrap();
        array_of(&form["tool"]["choices"]).iter().map(|c| c["const"].as_str().unwrap().to_string()).collect()
    };
    assert!(!offered(&mut h, "").contains(&"1".to_string()) && offered(&mut h, "o2").contains(&"1".to_string()));
    h.go("part", json!({"setup": "new"}));
    assert!(array_of(&h.doc["setups"][1]["ops"]).iter().all(|o| o["tool"]["number"] != 1));
    // It stays so through an edit and a file, until it is switched back.
    h.go("edit", json!({"row": "1"}));
    let p = h.forms.pop().unwrap().1;
    h.go("tool", p);
    h.go("tool-file", json!({"what": "Liste speichern"}));
    h.go("toggle", json!({"row": "1"}));
    assert_eq!(h.cells["tools/tools/0/have"], "ja");
    h.go("tool-file", json!({"what": "Liste laden"}));
    assert_eq!(h.cells["tools/tools/0/have"], "nein");
}

#[test]
fn a_cutter_needs_little_to_be_entered() {
    let mut h = open("plate");
    h.go("tool", json!({"old": "", "number": 30, "kind": "Schaftfräser", "diameter": 5, "flutes": 2, "more": false}));
    let find = |h: &Fake, n: i64| array_of(&h.user["tools"]).iter().find(|t| t["number"] == n).unwrap().clone();
    let t = find(&h, 30);
    assert!(t["reach"].as_f64().unwrap() > 10.0 && t["feed"].as_f64().unwrap() > 100.0 && !t["name"].as_str().unwrap().is_empty() && t["more"].is_null(), "{t}");
    assert!(t["presets"]["Hartholz"].is_array());
    // Only the number changes: its own lengths stay.
    let mut long = find(&h, 1);
    long["reach"] = json!(44);
    long["old"] = json!("1");
    h.go("tool", long);
    h.go("tool", json!({"old": "1", "number": 31, "kind": "Schaftfräser", "diameter": 6, "flutes": 2, "more": false}));
    assert_eq!(find(&h, 31)["reach"], 44);
}
