//! What the user is told: areas left uncut, cuts into solid material, speeds the spindle cannot
//! turn, and whose files are in the folder.

mod common;

use common::*;
use estlcam_cam::{app, library};
use serde_json::{json, Value};

const BIG_HOLE: &str = r#"[{"type": "face", "point": [105, 52, 6]}]"#;

fn whole_plate(h: &mut Fake) {
    h.go("setup", json!({}));
    h.go("pocket", json!({"tool": "1"}));
    h.go("contour", json!({"tool": "1", "tabs": 0, "picks": serde_json::from_str::<Value>(BIG_HOLE).unwrap()}));
    h.go("contour", json!({"tool": "1"}));
}

fn found(h: &mut Fake) -> Vec<String> {
    array_of(&h.go("simulate", json!({}))["found"]).iter().map(|v| v.as_str().unwrap().to_string()).collect()
}

#[test]
fn a_finished_part_gets_no_remark_and_a_forgotten_area_is_named() {
    let mut h = open("plate");
    whole_plate(&mut h);
    // Only the D7 hole, which the 6 mm cutter reaches, and everything else are done.
    assert_eq!(found(&mut h), Vec::<String>::new());
    assert_eq!(h.said.last().unwrap().0, false, "{:?}", h.said);
    let done = h.go("post", json!({"file": "a"}));
    assert_eq!(done["warnings"], json!([]));
    assert_eq!(h.said.last().unwrap(), &(false, "Geschrieben: a.nc".to_string()));
    // Without the big cut-out, then without the pockets, then without the outline.
    for (row, words) in [("o3", "D40.00"), ("o2", "50.0 x 40.0"), ("o4", "Außenkontur")] {
        h.go("toggle", json!({"row": row}));
        let told = found(&mut h);
        assert!(told.iter().any(|t| t.contains(words)), "{row}: {told:?}");
        let post = h.go("post", json!({"file": "a"}));
        assert!(post["warnings"].to_string().contains(words), "{post}");
        assert!(h.files["a.html"].contains(words), "on the setup sheet too");
        assert!(h.said.iter().any(|(warn, t)| *warn && t.contains(words)), "{:?}", h.said);
        h.go("toggle", json!({"row": row}));
    }
    // An offset is meant; it does not leave the part in the sheet.
    h.go("contour", json!({"op": "o4", "tool": "1", "offset": 0.8}));
    assert_eq!(found(&mut h), Vec::<String>::new());
    // Leaving 5 mm on the floor is not finished either.
    h.go("pocket", json!({"op": "o2", "tool": "1", "floor_stock": 5}));
    assert!(found(&mut h).iter().any(|t| t.contains("5.0 mm stehen noch")));
}

#[test]
fn the_top_allowance_and_slopes_are_looked_at() {
    let mut h = open("plate");
    h.go("setup", json!({"stock_top": 1.5}));
    h.go("contour", json!({"tool": "1"}));
    assert!(found(&mut h).iter().any(|t| t.contains("Aufmaß oben steht noch (1.50 mm)")));
    h.go("face", json!({"tool": "1"}));
    assert!(!found(&mut h).iter().any(|t| t.contains("Aufmaß oben")));
    let mut h = open("wedge");
    h.go("setup", json!({}));
    h.go("contour", json!({"tool": "1", "tabs": 0}));
    assert!(found(&mut h).iter().any(|t| t.contains("Geneigte")));
    h.go("adaptive3d", json!({"tool": "1"}));
    h.go("parallel", json!({"tool": "4"}));
    let told = found(&mut h);
    assert!(!told.iter().any(|t| t.contains("Geneigte")), "{told:?}");
}

#[test]
fn chamfers_are_missed_until_they_are_cut() {
    let mut h = open("chamfer");
    h.go("setup", json!({}));
    h.go("contour", json!({"tool": "1"}));
    let told = found(&mut h);
    assert!(told.iter().any(|t| t.contains("Fase") || t.contains("Geneigte")), "{told:?}");
    h.go("chamfer", json!({"tool": "6"}));
    let told = found(&mut h);
    assert!(!told.iter().any(|t| t.contains("Fase") || t.contains("Geneigte")), "{told:?}");
}

#[test]
fn a_finishing_cut_into_solid_material_is_named_or_refused() {
    let warned = |h: &Fake, i: usize| h.doc["setups"][0]["ops"][i]["warning"].as_str().unwrap_or_default().to_string();
    let mut h = open("wedge");
    h.go("setup", json!({}));
    let alone = app::execute(&mut h, "parallel", &json!({"tool": "4"}));
    // Deeper than its edge it is refused, else it is named.
    assert!(alone.is_err_and(|e| e.contains("volles Material")) || warned(&h, 0).contains("volles Material"));
    let mut h = open("wedge");
    h.go("setup", json!({}));
    h.go("adaptive3d", json!({"tool": "1"}));
    h.go("parallel", json!({"tool": "4"}));
    assert_eq!(warned(&h, 1), "", "roughed first");
    // Suppressing the roughing brings it back.
    let ops = array_of(&h.doc["setups"][0]["ops"]);
    h.go("toggle", json!({"row": ops[0]["id"]}));
    let left = h.doc["setups"][0]["ops"][1].clone();
    assert!(left["warning"].to_string().contains("volles Material") || left["error"].to_string().contains("volles Material"), "{left}");

    let mut h = open("chamfer");
    h.go("setup", json!({}));
    h.go("chamfer", json!({"tool": "6"}));
    assert_eq!(warned(&h, 0), "", "a chamfer on a level sheet is no deep cut");
    let mut h = open("chamfer");
    h.go("setup", json!({"stock_top": 4.0}));
    let alone = app::execute(&mut h, "chamfer", &json!({"tool": "6"}));
    assert!(alone.is_err_and(|e| e.contains("volles Material")) || warned(&h, 0).contains("volles Material"));
}

#[test]
fn slow_tools_turn_as_slowly_as_the_spindle_can() {
    let mut h = open("plate");
    h.go("setup", json!({"material": "Hartholz"}));
    h.go("drill", json!({"tool": "9"}));
    let post = h.go("post", json!({"file": "a"}));
    assert!(h.files["a.nc"].contains("M03 S3200\r\n"));
    assert!(post["warnings"].to_string().contains("T9 mit 3200"), "{post}");
    let feed = |f: &str| f.lines().filter(|l| l.starts_with("G01")).filter_map(|l| l.split(" F").nth(1)?.parse::<f64>().ok()).fold(0.0, f64::max);
    let slow = feed(&h.files["a.nc"]);
    h.go("setup", json!({"op": "s1", "material": "Hartholz", "rpm_min": 8000}));
    let post = h.go("post", json!({"file": "a"}));
    assert!(h.files["a.nc"].contains("M03 S8000\r\n") && !h.files["a.nc"].contains("S3200"));
    assert!((feed(&h.files["a.nc"]) - slow * 2.5).abs() < 1.0, "the chip stays as thick");
    assert!(post["warnings"].to_string().contains("8000 statt 3200"), "{post}");
    // A feed of the operation's own stays, and a fast tool slows down.
    h.go("drill", json!({"op": "o2", "tool": "9", "plunge": 150}));
    h.go("post", json!({"file": "a"}));
    assert_eq!(feed(&h.files["a.nc"]), 150.0);
    h.go("setup", json!({"op": "s1", "rpm_max": 12000}));
    h.go("contour", json!({"tool": "1"}));
    h.go("post", json!({"file": "a"}));
    assert!(h.files["a.nc"].contains("M03 S12000\r\n"));
    assert!(h.refuse("setup", json!({"rpm_min": 9000, "rpm_max": 8000})).contains("Drehzahl"));
    // The automatic choice is not led astray by the remark.
    h.go("setup", json!({"op": "s1", "rpm_min": 23000}));
    h.go("contour", json!({"op": "o3", "tool": "auto"}));
    assert_eq!(h.tool_of(1), 3);
}

#[test]
fn a_new_setup_starts_with_the_machine_s_last_values() {
    let mut h = open("plate");
    let form = app::choices(&mut h, "setup", &json!({})).unwrap();
    assert!(form["feed_unit"].is_null());
    h.go("setup", json!({"feed_unit": "mm/s", "change": "M00", "change_z": 40, "out1": "Beim Fräsen", "rpm_min": 9000, "stock_side": 12, "material": "Messing"}));
    let form = app::choices(&mut h, "setup", &json!({})).unwrap();
    let default = |k: &str| form[k]["default"].clone();
    assert_eq!((default("feed_unit"), default("change"), default("change_z"), default("out1"), default("rpm_min")), (json!("mm/s"), json!("M00"), json!(40), json!("Beim Fräsen"), json!(9000)));
    // Not what belongs to the part; and an old setup keeps its own.
    assert!(form["stock_side"].is_null() && form["material"].is_null());
    assert!(app::choices(&mut h, "setup", &json!({"op": "s1"})).unwrap()["feed_unit"].is_null());
    // One bad value would make the app ignore them all.
    h.user.insert("machine".into(), json!({"feed_unit": "m/s", "change_z": 9000, "safe": 7}));
    let form = app::choices(&mut h, "setup", &json!({})).unwrap();
    assert!(form["feed_unit"].is_null() && form["change_z"].is_null() && form["safe"]["default"] == 7, "{form}");
}

fn design(h: &mut Fake, name: &str) {
    h.answers["document.inspect"]["name"] = json!(name);
    h.answers["document.inspect"]["path"] = json!(format!("/teile/{name}.sc"));
}

#[test]
fn a_program_says_what_it_belongs_to() {
    let mut h = open("plate");
    design(&mut h, "Halter");
    h.go("setup", json!({}));
    h.go("contour", json!({"tool": "1"}));
    for run in 1..3 {
        h.go("post", json!({}));
        let made = format!("Halter, Setup 1, Ausgabe {run} vom 31.12.2026 14:05 UTC");
        assert_eq!(h.files["Halter Setup 1.nc"].lines().nth(1), Some(format!("({made})").as_str()));
        assert!(h.files["Halter Setup 1.html"].contains(&made));
    }
    // A name of its own needs none before it.
    h.go("setup", json!({"op": "s1", "name": "Deckel"}));
    h.go("post", json!({}));
    assert!(h.files.contains_key("Deckel.nc"));
}

#[test]
fn files_of_others_stay_and_old_parts_are_emptied() {
    let mut h = open("plate");
    design(&mut h, "Halter");
    h.go("setup", json!({}));
    h.go("drill", json!({"tool": "9"}));
    h.go("contour", json!({"tool": "1"}));
    h.go("post", json!({"file": "teil", "split": "Je Werkzeug eine Datei"}));
    h.files.insert("teil_9.nc".into(), "mine".into());
    assert!(h.files.contains_key("teil_1_T9.nc") && h.files.contains_key("teil_2_T1.nc"));
    let post = h.go("post", json!({"file": "teil"}));
    assert_eq!(post["files"], json!(["teil.nc"]));
    assert!(post["warnings"].to_string().contains("teil_1_T9.nc, teil_2_T1.nc"), "{post}");
    for f in ["teil_1_T9.nc", "teil_2_T1.nc"] {
        let text = &h.files[f];
        assert!(text.contains("VERALTET") && !text.contains("G0") && text.ends_with("M05\r\n") && text.is_ascii(), "{text}");
    }
    assert_eq!(h.files["teil_9.nc"], "mine", "not written by the plugin");
    // Said once.
    assert!(!h.go("post", json!({"file": "teil"}))["warnings"].to_string().contains("teil_1"));
    // The sheet that is no longer written.
    h.go("post", json!({"file": "teil", "sheet": false}));
    assert!(h.files["teil.html"].contains("veraltet"));

    // A second setup, and another design with the same user.
    h.go("copy", json!({"row": "s1"}));
    let second = h.doc["setups"][1]["id"].clone();
    let before = h.files.clone();
    let why = h.refuse("post", json!({"file": "Teil", "setup": second}));
    assert!(why.contains("anderen Setup"), "{why}");
    let mut other = open("plate");
    other.user = h.user.clone();
    design(&mut other, "Deckel");
    other.go("setup", json!({}));
    other.go("contour", json!({"tool": "1"}));
    let why = other.refuse("post", json!({"file": "teil"}));
    assert!(why.contains("anderen Entwurf (\"Halter\")") && other.files.is_empty(), "{why}");
    other.go("post", json!({"file": "teil", "replace": true}));
    assert_eq!(before, h.files);
    // Now it is the other one's.
    h.user = other.user.clone();
    assert!(h.refuse("post", json!({"file": "teil"})).contains("Deckel"));
}

#[test]
fn a_design_keeps_its_files_when_it_is_saved() {
    let mut h = open("plate");
    h.answers["document.inspect"]["name"] = json!("Untitled");
    h.go("setup", json!({}));
    h.go("contour", json!({"tool": "1"}));
    let before = h.doc.clone();
    h.go("post", json!({"file": "a"}));
    // Undone, and written again later.
    h.doc = before;
    h.clock += 60;
    h.go("post", json!({"file": "a"}));
    assert!(h.files["a.nc"].contains("Ausgabe 2 vom 31.12.2026 14:06 UTC"));
    design(&mut h, "Halter");
    h.go("post", json!({"file": "a"}));
    // A copy of it in another place is another design.
    design(&mut h, "Kopie");
    assert!(h.refuse("post", json!({"file": "a"})).contains("anderen Entwurf"));
}

#[test]
fn long_runs_tell_how_far_they_are() {
    let mut h = open("plate");
    whole_plate(&mut h);
    assert!(h.progress.is_empty(), "only long entries may");
    h.go("recalc", json!({}));
    assert_eq!(h.progress.len(), 3);
    h.go("post", json!({"file": "a"}));
    assert!(h.progress.len() > 5 && h.progress.last() == Some(&0.8));
    // A tool that is gone, and an operation that no longer works.
    h.go("delete", json!({"row": "1"}));
    h.said.clear();
    h.go("recalc", json!({}));
    assert!(h.said.iter().any(|s| s.1.contains("Nicht mehr in der Bibliothek")), "{:?}", h.said);
}

#[test]
fn a_sloped_move_leaves_what_the_cutter_leaves() {
    use estlcam_cam::drop::Shape;
    let (a, b, r) = ([0.0, 0.0, 10.0], [10.0, 3.0, 4.0], 3.0);
    for form in [Shape::Flat, Shape::Ball, Shape::Bull(1.0), Shape::Cone { angle: 90.0, tip: 0.1 }, Shape::Cone { angle: 30.0, tip: 0.0 }] {
        for k in 0..400 {
            let p = [(k % 20) as f64 * 0.9 - 4.0, (k / 20) as f64 * 0.6 - 4.0];
            // The cutter at many places of the way.
            let mut slow = f64::MAX;
            for i in 0..=4000 {
                let at = [0, 1, 2].map(|c| a[c] + (b[c] - a[c]) * i as f64 / 4000.0);
                let away = (p[0] - at[0]).hypot(p[1] - at[1]);
                if away <= r {
                    slow = slow.min(at[2] + form.rise(r, away));
                }
            }
            for (a, b) in [(a, b), (b, a)] {
                match form.left(r, a, b, p) {
                    Some(z) => assert!((z - slow).abs() < 0.02 || slow == f64::MAX, "{form:?} {p:?}: {z} {slow}"),
                    None => assert_eq!(slow, f64::MAX, "{form:?} {p:?}"),
                }
            }
        }
    }
}

fn plain(name: &str, ops: &[(&str, Value)]) -> (Vec<String>, String, Fake) {
    let mut h = open(name);
    h.go("setup", json!({}));
    for (entry, p) in ops {
        h.go(entry, p.clone());
    }
    let told = found(&mut h);
    let said = h.said.iter().map(|s| s.1.clone()).collect::<Vec<_>>().join("\n");
    (told, said, h)
}

fn floor(x: f64, y: f64, z: f64) -> Value {
    json!([{"type": "face", "point": [x, y, z]}])
}

#[test]
fn what_is_left_in_larger_and_deeper_things_is_named() {
    let outline = || ("contour", json!({"tool": "1"}));
    // A hole through its middle does not finish a counterbore, nor a cut-out the rebate around it.
    let (told, ..) = plain("leftover", &[outline(), ("drill", json!({"tool": "8"})), ("pocket", json!({"tool": "1", "picks": floor(76.0, 10.0, 7.0)}))]);
    let all = told.join("\n");
    for words in ["D10.00", "D30.00", "50.0 x 40.0", "90.0 x 40.0"] {
        assert!(all.contains(words), "{words}: {told:?}");
    }
    assert!(!all.contains("40.0 x 30.0") && !all.contains("D5.00"), "{told:?}");
    // One round along the wall leaves a block in the middle, in a round bore too.
    let (told, said, _) = plain("leftover", &[outline(), ("contour", json!({"tool": "1", "tabs": 0, "picks": floor(37.0, 25.0, 6.0)}))]);
    assert!(told.join("").contains("D30.00"), "{told:?}");
    assert!(!said.contains("bleibt nichts stehen"));
    // Everything cleared: only the rounded boss is left, though it stands in a pocket.
    let (told, said, _) = plain("leftover", &[outline(), ("pocket", json!({"tool": "3"})), ("contour", json!({"tool": "1", "picks": floor(76.0, 10.0, 7.0)})), ("drill", json!({"tool": "8"}))]);
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].starts_with("Geneigte oder gewölbte"), "{told:?}");
    assert!(said.contains("mm³"), "{said}");
}

#[test]
fn an_outline_of_many_pieces_or_in_a_small_sheet_is_looked_at() {
    for (name, side) in [("spline", 5.0), ("spline", 0.0), ("plate", 0.0), ("plate", 5.0)] {
        let mut h = open(name);
        h.go("setup", json!({"stock_side": side, "stock_top": 1}));
        h.go("face", json!({"tool": "1"}));
        assert!(found(&mut h).iter().any(|t| t.contains("Außenkontur")), "{name} {side}");
        h.go("contour", json!({"tool": "1"}));
        assert!(!found(&mut h).iter().any(|t| t.contains("Außenkontur")), "{name} {side}");
        h.go("contour", json!({"op": "o3", "tool": "1", "wall_stock": 0.4}));
        assert!(found(&mut h).iter().any(|t| t.contains("An der Außenkontur bleibt etwas stehen")), "{name} {side}");
    }
}

#[test]
fn a_cut_through_the_part_is_drawn_red() {
    let mut h = open("plate");
    whole_plate(&mut h);
    let red = |h: &mut Fake| {
        h.preview = true;
        h.drawn.clear();
        h.go("simulate", json!({"place": "An seiner Stelle"}));
        h.preview = false;
        let mesh = h.drawn.iter().find(|m| m["name"].as_str().unwrap().contains("Zu tief")).cloned();
        mesh.map_or(0, |m| m["triangles"].as_array().or(m["indices"].as_array()).unwrap().len())
    };
    assert_eq!(red(&mut h), 0);
    // A forgotten cut-out is no waste, so it is marked too.
    let left = |h: &Fake| h.drawn.iter().filter(|m| m["name"].as_str().unwrap().contains("Steht noch")).map(|m| m["triangles"].as_array().or(m["indices"].as_array()).unwrap().len()).sum::<usize>();
    let before = left(&h);
    h.go("toggle", json!({"row": "o3"}));
    red(&mut h);
    assert!(left(&h) > before + 50, "{} {before}", left(&h));
    h.go("toggle", json!({"row": "o3"}));
    h.go("contour", json!({"op": "o4", "tool": "1", "offset": -1}));
    assert!(red(&mut h) > 100);
}

#[test]
fn ordinary_work_gets_no_advice() {
    // A chamfer in metal is not deep, and what 3D roughing leaves is no solid material.
    for material in ["Aluminium", "Messing", "GFK / CFK", "Hartholz"] {
        let mut h = open("chamfer");
        h.go("setup", json!({"material": material}));
        h.go("contour", json!({"tool": "1"}));
        let solid = |v: Value| v["warnings"].to_string().contains("volles Material");
        assert!(!solid(h.go("chamfer", json!({"tool": "6"}))), "{material}");
        let mut h = open("wedge");
        h.go("setup", json!({"material": material}));
        h.go("adaptive3d", json!({"tool": "1"}));
        assert!(!solid(h.go("parallel", json!({"tool": "5"}))), "{material}");
    }
}

#[test]
fn a_full_library_stops_nothing() {
    let mut h = open("plate");
    let mut one = library::starter();
    library::compact(&mut one);
    let one = one[0].clone();
    let many = |n: usize| -> Value { (0..n).map(|k| { let mut t = one.clone(); t["number"] = json!(k + 1); t["name"] = json!("x".repeat(60)); t }).collect() };
    let size = many(1).to_string().len();
    // As an earlier version let it grow.
    let mut full = many(65_000 / size);
    full[0]["name"] = json!("x".repeat(60 + 65_480 - full.to_string().len()));
    h.user.insert("tools".into(), full);
    h.go("setup", json!({}));
    h.go("contour", json!({"tool": "1"}));
    let post = h.go("post", json!({"file": "a"}));
    assert!(h.files.contains_key("a.nc") && post["warnings"].to_string().contains("Werkzeugbibliothek ist so voll"), "{post}");
    assert!(h.refuse("tool", json!({"number": 900, "kind": "Schaftfräser", "diameter": 4, "flute_length": 12, "shank": 4, "reach": 30})).contains("voll"));
    h.go("delete", json!({"row": "2"}));
    // A library of the promised size leaves room for all of the list.
    h.user.insert("tools".into(), many(100));
    for k in 0..90 {
        h.user.insert("files".into(), json!((0..k).map(|n| json!([format!("Programm {n}"), "0123456789ab/s1", "Ein Entwurf mit Namen", 3, [".nc", ".html"]])).collect::<Vec<_>>()));
    }
    h.go("post", json!({"file": "b"}));
    let list = array_of(&h.user["files"]);
    assert!(list.len() > 70 && list.last().unwrap()[0] == "b", "{}", list.len());
}

#[test]
fn replaced_programs_leave_no_parts() {
    let mut h = open("plate");
    design(&mut h, "Halter");
    h.go("setup", json!({}));
    h.go("drill", json!({"tool": "9"}));
    h.go("contour", json!({"tool": "1"}));
    h.go("post", json!({"file": "Teil", "split": "Je Werkzeug eine Datei"}));
    // Renamed, so its files count as another design's.
    design(&mut h, "Halter neu");
    assert!(h.refuse("post", json!({"file": "teil"})).contains("Halter"));
    let post = h.go("post", json!({"file": "teil", "replace": true}));
    assert!(post["warnings"].to_string().contains("Teil_1_T9.nc, Teil_2_T1.nc"), "{post}");
    assert!(h.files["Teil_1_T9.nc"].contains("VERALTET"));
}

#[test]
fn long_names_do_no_harm() {
    let mut h = open("plate");
    design(&mut h, &"Halterung für die Absaugung ".repeat(12));
    h.go("setup", json!({}));
    h.go("contour", json!({"tool": "1", "name": "Kontür ".repeat(200)}));
    h.go("recalc", json!({}));
    h.go("post", json!({}));
    assert!(h.files.keys().any(|f| f.ends_with(" Setup 1.nc") && f.len() < 110), "{:?}", h.files.keys());
    assert_eq!(estlcam_cam::clipped("äöü", 3), "ä");
}

#[test]
fn slots_narrower_than_the_cutter_are_named_and_sharp_corners_are_not() {
    let whole = || ("pocket", json!({"tool": "1"}));
    let outline = |p: Value| ("contour", p);
    // The slots in the outline and in the cut-out stay closed; the triangle's corners are no area.
    let (told, said, _) = plain("slots", &[whole(), outline(json!({"tool": "1"})), outline(json!({"tool": "1", "picks": [{"point": [40.0, 95.0, 2.0]}]}))]);
    let all = told.join("\n");
    assert!(all.contains("An der Außenkontur bleibt etwas stehen") && all.contains("an der Wand bleibt etwas stehen"), "{told:?}");
    assert!(!all.contains("mm stehen noch") && !said.contains("bleibt nichts stehen"), "{told:?}");
    // A slim cutter gets into them. Its tabs are no rest.
    let slim = |p: Value| {
        let mut p = p;
        p["tool"] = json!("2");
        p
    };
    let (told, ..) = plain("slots", &[whole(), outline(slim(json!({"tabs": 4}))), outline(slim(json!({"picks": [{"point": [40.0, 95.0, 2.0]}]})))]);
    assert!(told.is_empty(), "{told:?}");
    // Every size of cutter treats the corners alike.
    for tool in ["1", "2", "3"] {
        let (told, ..) = plain("slots", &[("pocket", json!({"tool": tool, "picks": floor(100.0, 20.0, 6.0)}))]);
        assert!(!told.join("").contains("95.0 x 85.0"), "{tool}: {told:?}");
    }
}

#[test]
fn chamfers_at_two_levels_do_not_disturb_each_other() {
    let run = |top: f64| {
        let mut h = open("levels");
        h.go("setup", json!({"stock_top": top}));
        h.go("pocket", json!({"tool": "1"}));
        h.go("contour", json!({"tool": "1"}));
        h.go("chamfer", json!({"tool": "6"}))["warnings"].to_string()
    };
    assert!(!run(0.0).contains("volles Material"), "{}", run(0.0));
    assert!(run(3.0).contains("Zuerst wegfräsen"), "{}", run(3.0));
}

#[test]
fn split_programs_of_another_design_stay_too() {
    let mut h = open("plate");
    design(&mut h, "Halter");
    h.go("setup", json!({}));
    h.go("drill", json!({"tool": "9"}));
    h.go("contour", json!({"tool": "1"}));
    h.go("post", json!({"file": "teil", "split": "Je Werkzeug eine Datei", "sheet": false}));
    let mut other = open("plate");
    other.user = h.user.clone();
    design(&mut other, "Deckel");
    other.go("setup", json!({}));
    other.go("contour", json!({"tool": "1"}));
    // No file has the same name, but Halter's would be emptied as old parts.
    let why = other.refuse("post", json!({"file": "Teil", "sheet": false}));
    assert!(why.contains("Halter") && other.files.is_empty(), "{why}");
    other.go("post", json!({"file": "teil2", "sheet": false}));
    assert_eq!(other.files.len(), 1);
    other.go("post", json!({"file": "teil", "sheet": false, "replace": true}));
    assert!(other.files["teil_1_T9.nc"].contains("VERALTET"));
}
