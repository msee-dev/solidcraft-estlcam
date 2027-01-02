//! The whole workflow against recorded answers of SolidCraft (see designs/make.py).

mod common;

use common::*;
use solidcraft_cnc::app;
use solidcraft_cnc::cam::{self, Move};
use solidcraft_cnc::drop::Shape;
use solidcraft_cnc::{geom::*, job, library, model, sim};
use serde_json::{json, Value};

fn volume(m: &Value) -> f64 {
    let p: Vec<f64> = m["positions"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
    let t: Vec<usize> = m["triangles"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as usize).collect();
    let q = |i: usize| [p[3 * i], p[3 * i + 1], p[3 * i + 2]];
    let det = |a: [f64; 3], b: [f64; 3], c: [f64; 3]| a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0]);
    t.chunks(3).map(|t| det(q(t[0]), q(t[1]), q(t[2])) / 6.0).sum()
}

#[test]
fn sections_have_the_material_on_their_left() {
    let s = open("plate").setup(json!({}));
    let areas = |z: f64| {
        let mut a: Vec<f64> = model::section(&s.model.triangles, z).unwrap().iter().map(Loop::area).collect();
        a.sort_by(f64::total_cmp);
        a
    };
    // Outline; big, D8 and D7 holes. Higher up the pocket with its island and the D14 step.
    let lower = areas(5.0);
    assert!(lower.len() == 4 && lower.iter().zip([-1256.6, -50.3, -38.5, 9514.2]).all(|(a, b)| (a - b).abs() < 4.0), "{lower:?}");
    let upper = areas(15.0);
    // The pocket touches the big hole there, so the two are one contour.
    assert_eq!(upper.len(), 6);
    assert!(upper.iter().filter(|a| **a > 0.0).count() == 2, "{upper:?}");
}

#[test]
fn the_automatic_choice_takes_the_largest_tool_that_does_everything() {
    let mut h = open("plate");
    assert!(h.refuse("pocket", json!({})).contains("Teil fräsen"));
    h.go("setup", json!({}));
    // D8 fits the pocket but not the D7 hole; D6 does it all.
    h.go("pocket", json!({"tool": "auto"}));
    assert_eq!(h.tool_of(0), 1);
    // Outside there is room for the largest.
    h.go("contour", json!({"tool": "auto"}));
    assert_eq!(h.tool_of(1), 3);
    h.go("drill", json!({"tool": "auto"}));
    assert_eq!(h.tool_of(2), 9);
    let why = h.refuse("chamfer", json!({"tool": "auto"}));
    assert!(why.contains("Keiner deiner Fräser passt"), "{why}");
}

#[test]
fn tools_are_assigned_to_paths_all_or_none() {
    let mut h = open("plate");
    h.go("setup", json!({}));
    h.go("pocket", json!({"tool": "1"}));
    h.go("contour", json!({"tool": "1"}));
    let tools = |h: &Fake| (h.tool_of(0), h.tool_of(1));
    h.go("assign", json!({"which": "o3", "tool": "3"}));
    assert_eq!(tools(&h), (1, 3));
    h.go("assign", json!({"which": "tool:3", "tool": "1"}));
    assert_eq!(tools(&h), (1, 1));
    h.go("assign", json!({"which": "rows", "rows": "o2,o3", "tool": "auto"}));
    assert_eq!(tools(&h), (1, 3));
    // A ball cutter cannot do them, and T2 is too short for the outline: nothing changes.
    let before = h.doc.clone();
    h.refuse("assign", json!({"which": "all", "tool": "4"}));
    h.refuse("assign", json!({"which": "all", "tool": "2"}));
    assert_eq!(h.doc, before);
    assert!(h.cells["browser/ops/1/info"].contains("T1 · "), "{}", h.cells["browser/ops/1/info"]);
    // The form offers only tools that every chosen operation takes, and the library says where each is used.
    let form = app::choices(&mut h, "assign", &json!({"which": "all"})).unwrap();
    let offered: Vec<&str> = form["tool"]["choices"].as_array().unwrap().iter().map(|c| c["const"].as_str().unwrap()).collect();
    assert_eq!(offered, ["auto", "1", "2", "3"]);
    h.go("tools", json!({}));
    assert_eq!(h.cells["tools/tools/0/used"], "Tasche fräsen");
    // The panel's button carries its rows into the form.
    h.go("assign-open", json!({"row": "o2,o3", "panel": "browser"}));
    assert_eq!(h.forms, [("assign".to_string(), json!({"rows": "o2,o3", "which": "rows"}))]);
}

#[test]
fn operations_are_edited_ordered_and_suppressed() {
    let mut h = open("plate");
    h.go("setup", json!({"stock_top": 1.0}));
    h.go("face", json!({"tool": "1"}));
    h.go("pocket", json!({"tool": "1"}));
    let with_face = h.doc["setups"][0]["ops"][1]["minutes"].as_f64().unwrap();
    // Without facing first the pocket starts higher up.
    h.go("toggle", json!({"row": "o2"}));
    assert!(h.doc["setups"][0]["ops"][1]["minutes"].as_f64().unwrap() > with_face);
    h.go("toggle", json!({"row": "o2"}));
    h.go("edit", json!({"row": "o3"}));
    let (entry, mut p) = h.forms.pop().unwrap();
    assert_eq!((entry.as_str(), &p["op"]), ("pocket", &json!("o3")));
    p["step_down"] = json!(1.0);
    h.go("pocket", p);
    assert_eq!(h.doc["setups"][0]["ops"].as_array().unwrap().len(), 2);
    assert!(h.doc["setups"][0]["ops"][1]["minutes"].as_f64().unwrap() > with_face);
    h.go("up", json!({"row": "o3"}));
    assert_eq!(h.doc["setups"][0]["ops"][0]["id"], "o3");
    // Opening the workspace shows the kept rows again.
    let shown = h.cells.iter().filter(|(k, _)| k.starts_with("browser/")).map(|(k, v)| (k.clone(), v.clone())).collect::<Vec<_>>();
    h.cells.clear();
    h.go("enter", json!({}));
    assert_eq!(h.cells.clone().into_iter().collect::<Vec<_>>(), shown);
    // Leaving it closes the panels.
    let mut left = open("plate");
    (left.doc, left.rows, left.cells) = (h.doc.clone(), h.rows.clone(), h.cells.clone());
    left.go("refresh", json!({"workspace": "cam"}));
    assert_eq!(left.hidden, ["browser", "tools"]);
    assert_eq!((h.cells["browser/ops/1/id"].as_str(), h.cells["browser/ops/1/indent"].as_str()), ("o3", "1"));
    h.go("copy", json!({"row": "s1"}));
    let ids: Vec<String> = h.doc["setups"].as_array().unwrap().iter().flat_map(|s| s["ops"].as_array().unwrap()).map(|o| o["id"].to_string()).collect();
    assert_eq!(ids.iter().collect::<std::collections::BTreeSet<_>>().len(), 4, "{ids:?}");
    h.go("delete", json!({"row": "o2,o3"}));
    assert_eq!(h.doc["setups"][0]["ops"], json!([]));
}

#[test]
fn material_data_and_the_operation_s_own_values() {
    let mut h = open("plate");
    h.go("tool-data", json!({"tool": "1", "material": "Messing", "feed": 777}));
    h.go("setup", json!({"material": "Messing"}));
    h.go("contour", json!({"tool": "1"}));
    h.go("post", json!({"file": "a"}));
    assert!(h.files["a.nc"].contains(" F777\r\n"));
    h.go("contour", json!({"op": "o2", "tool": "1", "feed": 555}));
    h.go("post", json!({"file": "b"}));
    assert!(h.files["b.nc"].contains(" F555\r\n") && !h.files["b.nc"].contains(" F777\r\n"));
}

#[test]
fn the_program_uses_only_what_estlcam_reads() {
    let mut h = open("plate");
    h.go("setup", json!({"stock_top": 1.0, "name": "Täst (1)"}));
    h.go("face", json!({"tool": "1"}));
    h.go("pocket", json!({"tool": "1", "finish": true}));
    h.go("drill", json!({"tool": "9"}));
    h.go("contour", json!({"tool": "1"}));
    h.go("post", json!({}));
    let text = &h.files["Täst (1).nc"];
    assert!(text.is_ascii() && text.starts_with("(Taest <1>.nc)\r\n"), "{}", &text[..40]);
    let (mut at, mut helices) = ([f64::NAN; 3], 0);
    for line in text.lines().filter(|l| !l.starts_with('(')) {
        let code = line.split('(').next().unwrap();
        let words: Vec<&str> = code.split_whitespace().collect();
        let get = |c: char| words.iter().find_map(|w| w.strip_prefix(c)).map(|v| v.parse::<f64>().unwrap());
        assert!(["G00", "G01", "G02", "G03", "M03", "M05", "M06", "M08", "M09", "M10", "M11"].contains(&words[0]), "{line}");
        assert_eq!(words.iter().filter(|w| w.starts_with(['G', 'M'])).count(), 1, "{line}");
        assert_eq!(get('F').is_some(), ["G01", "G02", "G03"].contains(&words[0]), "{line}");
        if words[0] == "G02" || words[0] == "G03" {
            let (to, c) = ([get('X').unwrap(), get('Y').unwrap()], [at[0] + get('I').unwrap(), at[1] + get('J').unwrap()]);
            helices += usize::from(get('Z').is_some());
            let (r0, r1) = ((at[0] - c[0]).hypot(at[1] - c[1]), (to[0] - c[0]).hypot(to[1] - c[1]));
            assert!((r0 - r1).abs() < 0.003, "{line}: {r0} {r1}");
        }
        if words[0] == "G00" && (get('X').is_some() || get('Y').is_some()) && !at[2].is_nan() {
            assert!(at[2] >= 1.0, "a rapid sideways in the material: {line}");
        }
        for (k, c) in ['X', 'Y', 'Z'].into_iter().enumerate() {
            at[k] = get(c).unwrap_or(at[k]);
        }
    }
    assert!(helices > 10, "ramps on arcs are helices: {helices}");
    let tools: Vec<&str> = text.lines().filter(|l| l.starts_with("M06")).collect();
    assert_eq!(tools.len(), 3, "{tools:?}");
    assert!(text.ends_with("M05\r\n"));
    let page = &h.files["Täst (1).html"];
    assert!(page.contains("Einrichteblatt Täst (1)") && page.contains("T9") && page.contains("Oberfläche fräsen"));
    // One file per tool: a tool change starts each.
    h.go("post", json!({"file": "k", "split": "Je Werkzeug eine Datei"}));
    for f in ["k_1_T1.nc", "k_2_T9.nc", "k_3_T1.nc"] {
        assert_eq!(h.files[f].matches("M06").count(), 1, "{f}");
    }
    assert!(h.refuse("post", json!({"file": ".."})).contains("Dateiname"));
}

/// The changes of a program: the tool and its diameter. Follows the spindle, the height and the tool like the machine would.
fn changes(text: &str, height: f64, safe: f64) -> Vec<String> {
    let (mut z, mut spinning, mut tool, mut after) = (f64::NAN, None, None, false);
    let mut list = Vec::new();
    for line in text.lines().filter(|l| !l.starts_with('(')) {
        let code = line.split('(').next().unwrap();
        let get = |c: char| code.split_whitespace().find_map(|w| w.strip_prefix(c)).map(|v| v.parse::<f64>().unwrap());
        match &line[..3] {
            "M03" => spinning = Some(get('S').unwrap()),
            "M05" => spinning = None,
            "M06" | "M00" => {
                assert!(spinning.is_none() && z == height, "{line} at {z}, spindle {spinning:?}");
                let words = line.replace("(Werkzeug wechseln: ", "");
                let words: Vec<&str> = words.split([' ', '(', ')']).filter(|w| !w.is_empty()).collect();
                tool = Some(format!("{} {}", words[1], words.last().unwrap()));
                list.push(tool.clone().unwrap());
                after = true;
            }
            _ => {
                assert!(!line.starts_with("G01") || (spinning.is_some() && tool.is_some() && !after), "{line}");
                if after && get('X').is_some() {
                    // The first way after a change is high up; then the tool is over the workpiece.
                    assert!(z == height && spinning.is_some(), "{line} at {z}");
                    after = false;
                }
                z = get('Z').unwrap_or(z);
                assert!(!after || z == height, "{line} before the tool is over the workpiece");
                assert!(!line.starts_with("G00") || get('X').is_none() || z >= safe, "{line} at {z}");
            }
        }
    }
    assert!(spinning.is_none() && z >= safe, "the end at {z}");
    list
}

#[test]
fn tool_changes() {
    let mut h = open("plate");
    h.go("setup", json!({"stock_top": 1.0}));
    h.go("face", json!({"tool": "1"}));
    h.go("pocket", json!({"tool": "1", "feed": 500, "rpm": 9000}));
    h.go("drill", json!({"tool": "9"}));
    h.go("contour", json!({"tool": "1"}));
    let post = |h: &mut Fake, p: Value| h.go("post", p)["warnings"].to_string();
    let hints = post(&mut h, json!({"file": "a"}));
    assert_eq!(hints.matches("Antasten").count(), 2, "Z0 is milled away: {hints}");
    assert!(h.files["a.html"].contains("T1, T9, T1") && h.files["a.html"].contains("Achtung"));
    let order = changes(&h.files["a.nc"], 5.0, 5.0);
    assert!(order.len() == 3 && order[0] == "T1 D6" && order[1].starts_with("T9 D") && order[2] == "T1 D6", "{order:?}");
    assert!(h.files["a.nc"].contains("M03 S9000"), "a new speed needs no change");
    // Higher than a sensor, and with a plain stop.
    h.go("setup", json!({"op": "s1", "stock_top": 1.0, "zero_z": "Unterseite", "change": "M00", "change_z": 40}));
    let hints = post(&mut h, json!({"file": "b"}));
    assert!(!hints.contains("Antasten"), "{hints}");
    let b = h.files["b.nc"].clone();
    assert_eq!(changes(&b, 59.0, 24.0), order);
    assert!(b.contains("M00 (Werkzeug wechseln: T9 ") && !b.contains("M06"));
    post(&mut h, json!({"file": "c", "split": "Je Werkzeug eine Datei"}));
    let split: Vec<String> = ["c_1_T1.nc", "c_2_T9.nc", "c_3_T1.nc"].iter().flat_map(|f| changes(&h.files[*f], 59.0, 24.0)).collect();
    assert_eq!(split, order);
    // Another cutter under the same number.
    let mut t = array_of(&library::starter()).into_iter().find(|t| t["number"] == 1).unwrap();
    t["diameter"] = json!(5);
    t["shank"] = json!(5);
    t["old"] = json!("1");
    h.go("tool", t);
    h.go("contour", json!({"op": "o5", "tool": "1"}));
    let why = h.refuse("post", json!({"file": "d"}));
    assert!(why.contains("T1") && why.contains("Neu berechnen") && !h.files.contains_key("d.nc"), "{why}");
    h.go("recalc", json!({}));
    post(&mut h, json!({"file": "d"}));
    assert_eq!(changes(&h.files["d.nc"], 59.0, 24.0), ["T1 D5", &order[1], "T1 D5"]);
}

#[test]
fn a_long_program_is_split_where_the_tool_can_return() {
    let mut h = open("plate");
    h.go("setup", json!({}));
    h.go("parallel", json!({"tool": "4", "area": "Ganzes Modell", "step_over": 0.7}));
    let done = h.go("post", json!({"file": "p"}));
    let files: Vec<&str> = done["files"].as_array().unwrap().iter().map(|f| f.as_str().unwrap()).collect();
    assert!(files.len() > 1, "{files:?}");
    let mut end = String::new();
    for f in files {
        let t = &h.files[f];
        assert!(t.len() < 1 << 20 && t.contains("M06 T4") && t.contains("M03 S") && t.ends_with("M05\r\n"), "{f}");
        let first = t.lines().find(|l| l.starts_with("G00 X")).unwrap();
        let xy = first.split_whitespace().skip(1).take(2).collect::<Vec<_>>().join(" ");
        assert!(end.is_empty() || end == xy, "{f} starts at {xy}, the last one ended at {end}");
        // Where it stops cutting, words that did not change are left out.
        let (mut x, mut y) = ("", "");
        for w in t.lines().filter(|l| l.starts_with('G')).flat_map(str::split_whitespace) {
            if w.starts_with('X') { x = w } else if w.starts_with('Y') { y = w }
        }
        end = format!("{x} {y}");
    }
}

/// The sheet after some operations, compared with the part's own heights away from walls.
fn standing(s: &job::Setup, ops: &[Value]) -> (f64, f64) {
    let mut stock = sim::Stock::new(s.stock, 0.0, s.stock_top, s.model.bottom, 260);
    for (_, path) in job::plan_all(s, ops) {
        let path = path.unwrap();
        stock.cut(&path.tool, &path.moves).unwrap();
    }
    let (mut deep, mut high) = (0.0_f64, 0.0_f64);
    for j in 0..stock.ny {
        for i in 0..stock.nx {
            let c = stock.center(i, j);
            if c[0] < s.size[0] + 1.0 || c[0] > s.size[2] - 1.0 || c[1] < s.size[1] + 1.0 || c[1] > s.size[3] - 1.0 {
                continue;
            }
            let around: Vec<f64> = (0..8).map(|k| (k as f64 * std::f64::consts::FRAC_PI_4).sin_cos()).map(|(a, b)| s.part.height([c[0] + 0.5 * a, c[1] + 0.5 * b], 1e-3, Shape::Flat, s.model.bottom)).collect();
            let own = s.part.height(c, 1e-3, Shape::Flat, s.model.bottom);
            let got = stock.heights[j * stock.nx + i].max(s.model.bottom);
            let (lo, hi) = around.iter().fold((own, own), |m, h| (m.0.min(*h), m.1.max(*h)));
            deep = deep.max(lo - got);
            high = high.max(got - hi);
        }
    }
    (deep, high)
}

#[test]
fn a_chamfer_is_cut_to_size_and_a_slope_is_finished() {
    let mut h = open("chamfer");
    let s = h.setup(json!({}));
    assert_eq!(s.model.chamfers.len(), 1);
    let (deep, high) = standing(&s, &[op("chamfer", 6, json!({}))]);
    assert!(deep < 0.03 && high < 0.03, "chamfer {deep} {high}");
    let (deep, high) = standing(&s, &[op("parallel", 4, json!({"step_over": 4}))]);
    assert!(deep < 0.03 && high < 0.05, "parallel {deep} {high}");
    // The wrong angle would not make this chamfer.
    let mut wrong = op("chamfer", 6, json!({}));
    wrong["tool"]["angle"] = json!(60);
    assert!(job::plan(&s, &wrong, &job::Start::default()).is_err());
}

#[test]
fn roughing_leaves_its_stock_everywhere() {
    let mut h = open("plate");
    let s = h.setup(json!({"stock_top": 2.0}));
    let (deep, high) = standing(&s, &[op("rough", 1, json!({"wall_stock": 0.0, "floor_stock": 0.4}))]);
    // The big hole and the narrow ones are for other operations.
    assert!(deep < -0.39 || deep <= 0.0, "{deep}");
    assert!(high > 0.39, "{high}");
}

#[test]
fn climb_milling_and_tabs() {
    let mut h = open("plate");
    let s = h.setup(json!({}));
    for (direction, clockwise) in [("Gleichlauf", true), ("Gegenlauf", false)] {
        for finish in [false, true] {
            let path = job::plan(&s, &op("contour", 1, json!({"direction": direction, "tabs": 4, "tab_height": 2.0, "tab_width": 6.0, "finish": finish})), &job::Start::default()).unwrap();
            // The four round corners: outside, climb milling runs clockwise.
            // On the slope behind a tab it goes back and forth.
            let level = path.moves.windows(2).filter(|w| w[0].to()[2] == w[1].to()[2]);
            let arcs: Vec<bool> = level.filter_map(|w| if let Move::Arc(_, _, cw, _) = w[1] { Some(cw) } else { None }).collect();
            assert!(arcs.len() >= 4 && arcs.iter().all(|cw| *cw == clockwise), "{direction} {finish}");
            let mut stock = sim::Stock::new(s.stock, 4.0, s.stock_top, s.model.bottom, 520);
            stock.cut(&path.tool, &path.moves).unwrap();
            // Along the middle of the kerf.
            let outline = &s.model.features.iter().find(|f| f.kind == model::Kind::Outline).unwrap().contour;
            let grown = outline.to_pline();
            let grown = Loop::from_pline(&cavalier_contours::polyline::PlineSource::parallel_offset(&grown, -3.0)[0]);
            let mut width = 0.0_f64;
            for part in &grown.0 {
                let n = (part.len() / 0.1).ceil() as usize;
                for k in 0..n {
                    let p = part.at(k as f64 / n as f64);
                    let c = |k: usize| ((p[k] - stock.origin[k]) / stock.cell) as usize;
                    let z = stock.heights[c(1) * stock.nx + c(0)] - s.model.bottom;
                    assert!(z < 1e-6 || (z - 2.0).abs() < 1e-6, "{z}");
                    width += if z > 1.0 { part.len() / n as f64 } else { 0.0 };
                }
            }
            assert!((width - 24.0).abs() < 2.0, "{direction} {finish}: tabs {width} mm wide together");
        }
    }
}

#[test]
fn a_path_into_the_part_is_refused() {
    let mut h = open("plate");
    let s = h.setup(json!({}));
    let mut path = job::plan(&s, &op("pocket", 1, json!({})), &job::Start::default()).unwrap();
    let check = |p: &job::Path| cam::check("x", &p.tool, &p.moves, &s.part, s.model.top, s.model.tolerance, 0.0, &[]);
    check(&path).unwrap();
    for m in &mut path.moves {
        match m {
            Move::Rapid(p) | Move::Line(p, _) => p[0] += 0.3,
            Move::Arc(p, c, ..) => {
                p[0] += 0.3;
                c[0] += 0.3;
            }
        }
    }
    assert!(check(&path).is_err());
    // A pick that lies on nothing is an error, not a guess.
    let lost = op("pocket", 1, json!({"picks": [{"type": "face", "point": [40.0, 30.0, 19.0]}]}));
    assert!(job::plan(&s, &lost, &job::Start::default()).err().unwrap().contains("neu wählen"));
}

#[test]
fn previews_draw_closed_meshes_and_save_nothing() {
    let mut h = open("plate");
    h.go("setup", json!({}));
    h.go("pocket", json!({"tool": "1"}));
    let (before, user) = (h.doc.clone(), h.user.clone());
    h.preview = true;
    h.go("setup", json!({"stock_side": 10}));
    h.go("contour", json!({"tool": "1"}));
    assert!(h.drawn.len() >= 6 && h.drawn.iter().all(|m| volume(m) > 0.0));
    h.drawn.clear();
    h.go("simulate", json!({"progress": 100}));
    assert_eq!(h.drawn.len(), 3, "the workpiece, what stands on it, and the tool");
    h.go("simulate", json!({"show": "Fräsbahnen nach Werkzeug"}));
    h.go("tool", json!({"number": 50, "kind": "Schaftfräser", "diameter": 4, "flute_length": 12, "shank": 4, "reach": 30}));
    h.go("assign", json!({"which": "all", "tool": "auto"}));
    assert_eq!(h.doc, before);
    assert_eq!(h.user, user);
}

#[test]
fn the_library_is_edited() {
    let mut h = open("plate");
    h.go("catalog", json!({"kind": "Torusfräser", "size": "Alle"}));
    assert!(h.refuse("catalog", json!({"kind": "Torusfräser"})).contains("schon"));
    h.go("edit", json!({"row": "1"}));
    let (entry, mut p) = h.forms.pop().unwrap();
    assert_eq!((entry.as_str(), &p["old"]), ("tool", &json!("1")));
    p["number"] = json!(40);
    p["name"] = json!("Mein Fräser");
    h.go("tool", p);
    let t = h.user["tools"].as_array().unwrap().iter().find(|t| t["number"] == 40).unwrap();
    assert!(t["presets"]["Messing"].is_array(), "the materials' data stay");
    assert!(h.refuse("tool", json!({"number": 2, "kind": "Bohrer", "diameter": 3, "flute_length": 10, "reach": 20})).contains("vergeben"));
    h.go("tool-file", json!({"what": "Liste speichern"}));
    let count = h.user["tools"].as_array().unwrap().len();
    h.go("delete", json!({"row": "40"}));
    h.go("tool-file", json!({"what": "Liste laden"}));
    assert_eq!(h.user["tools"].as_array().unwrap().len(), count);
}

/// How much of the cutter's rim is in material at each step of level cuts, by length, from a finer
/// raster than the plan uses. Gives the shares above some angles, and the greatest angle.
fn engagement(stock: &mut sim::Stock, path: &job::Path, limits: &[f64]) -> (Vec<f64>, f64, f64) {
    let r = path.tool.diameter / 2.0;
    let (mut over, mut length, mut most) = (vec![0.0; limits.len()], 0.0, 0.0_f64);
    let mut at = path.moves[0].to();
    for m in &path.moves {
        let to = m.to();
        if !matches!(m, Move::Rapid(_)) {
            let n = (dist([at[0], at[1]], [to[0], to[1]]) / 0.5).ceil().max(1.0) as usize;
            for k in 0..n {
                let p = |k: usize| [0, 1, 2].map(|c| at[c] + (to[c] - at[c]) * k as f64 / n as f64);
                let (a, b) = (p(k), p(k + 1));
                if (a[2] - b[2]).abs() < 1e-9 {
                    let angle = stock.engaged([b[0], b[1]], r, b[2]).to_degrees();
                    let l = dist([a[0], a[1]], [b[0], b[1]]);
                    if angle > 0.0 {
                        length += l;
                        most = most.max(angle);
                        limits.iter().zip(&mut over).filter(|x| angle > *x.0).for_each(|x| *x.1 += l);
                    }
                }
                stock.sweep(a, b, r, path.tool.form);
            }
        }
        at = to;
    }
    (over.iter().map(|o| o / length).collect(), most, length)
}

fn planned(s: &job::Setup, before: &[Value], op: &Value) -> Result<job::Path, String> {
    job::plan(s, op, &job::start(s, before, op))
}

fn length(p: &job::Path) -> f64 {
    let flat = |m: &Move| [m.to()[0], m.to()[1]];
    p.moves.windows(2).filter(|w| !matches!(w[1], Move::Rapid(_))).map(|w| dist(flat(&w[0]), flat(&w[1]))).sum()
}

fn fine(s: &job::Setup) -> sim::Stock {
    sim::Stock::new(s.stock, 0.0, s.stock_top, s.model.bottom, 1300)
}

#[test]
fn adaptive_clearing_limits_the_cut_and_clears_everything() {
    let mut h = open("plate");
    let s = h.setup(json!({}));
    // 15 % of the diameter at a straight wall engage 45.6 degrees; a full slot 180.
    for kind in ["adaptive2d", "adaptive3d"] {
        let path = planned(&s, &[], &op(kind, 1, json!({}))).unwrap();
        let (over, _, _) = engagement(&mut fine(&s), &path, &[60.0, 90.0]);
        assert!(over[0] < 0.07 && over[1] < 0.03, "{kind}: {over:?}");
    }
    let path = planned(&s, &[], &op("pocket", 1, json!({}))).unwrap();
    let (over, _, _) = engagement(&mut fine(&s), &path, &[60.0]);
    assert!(over[0] > 0.5, "so the measure tells them apart: {over:?}");
    // The same sheet as an ordinary pocket leaves.
    let mut sheets = Vec::new();
    for kind in ["pocket", "adaptive2d"] {
        let path = planned(&s, &[], &op(kind, 1, json!({}))).unwrap();
        let mut stock = sim::Stock::new(s.stock, 0.0, s.stock_top, s.model.bottom, 500);
        stock.cut(&path.tool, &path.moves).unwrap();
        sheets.push(stock);
    }
    let differ = sheets[0].heights.iter().zip(&sheets[1].heights).filter(|(a, b)| (a.max(s.model.bottom) - b.max(s.model.bottom)).abs() > 0.02).count();
    assert!(differ < 30, "{differ} cells differ");
}

#[test]
fn adaptive_clearing_follows_direction_and_slopes() {
    let mut h = open("chamfer");
    let s = h.setup(json!({"stock_top": 3.0}));
    let path = planned(&s, &[], &op("adaptive3d", 1, json!({"floor_stock": 0.2, "wall_stock": 0.2, "fine_down": 0.5}))).unwrap();
    // On the slope of 45 degrees: a step 0.5, the allowances 0.2 and 0.2, 0.08 kept from the wall
    // and a cell of the raster 0.25.
    let mut stock = fine(&s);
    stock.cut(&path.tool, &path.moves).unwrap();
    for y in [0.4, 1.0, 1.6] {
        let (i, j) = (((25.0 - stock.origin[0]) / stock.cell) as usize, ((y - stock.origin[1]) / stock.cell) as usize);
        let left = stock.heights[j * stock.nx + i] - (10.0 + y);
        assert!((0.0..1.23).contains(&left), "{left} at {y}");
    }
    // Which side the material is on: for climb milling mostly on the right.
    let mut h = open("plate");
    let s = h.setup(json!({}));
    for (direction, sign) in [("Gleichlauf", -1.0), ("Gegenlauf", 1.0)] {
        let path = planned(&s, &[], &op("adaptive2d", 1, json!({"direction": direction, "picks": [{"type": "face", "point": [25.0, 40.0, 12.0]}]}))).unwrap();
        let (mut stock, mut at, mut right, mut all) = (fine(&s), path.moves[0].to(), 0, 0);
        for m in &path.moves {
            let to = m.to();
            let l = dist([at[0], at[1]], [to[0], to[1]]);
            if !matches!(m, Move::Rapid(_)) && at[2] == to[2] && l > 0.2 {
                let t = [(to[0] - at[0]) / l, (to[1] - at[1]) / l];
                let beside = |k: f64| stock.stands([to[0] - t[1] * k * 2.8, to[1] + t[0] * k * 2.8], to[2]);
                if beside(1.0) != beside(-1.0) {
                    all += 1;
                    right += usize::from(beside(sign));
                }
            }
            stock.sweep(at, to, 3.0, path.tool.form);
            at = to;
        }
        assert!(all > 200 && right * 100 > all * 90, "{direction}: {right} of {all}");
    }
}

#[test]
fn rest_machining_cuts_only_what_is_left() {
    let mut h = open("plate");
    let s = h.setup(json!({}));
    let large = op("pocket", 3, json!({}));
    let whole = planned(&s, &[], &op("pocket", 1, json!({}))).unwrap();
    for (kind, p) in [("pocket", json!({"rest": true})), ("adaptive2d", json!({}))] {
        let small = op(kind, 1, p);
        let rest = planned(&s, std::slice::from_ref(&large), &small).unwrap();
        assert!(length(&rest) < 0.6 * length(&whole), "{kind}: {} of {}", length(&rest), length(&whole));
        // Together they leave what the small one alone leaves.
        let sheet = |paths: &[&job::Path]| {
            let mut stock = sim::Stock::new(s.stock, 0.0, s.stock_top, s.model.bottom, 500);
            paths.iter().for_each(|p| stock.cut(&p.tool, &p.moves).unwrap());
            stock.heights.iter().map(|h| h.max(s.model.bottom)).collect::<Vec<_>>()
        };
        let first = planned(&s, &[], &large).unwrap();
        let (both, alone) = (sheet(&[&first, &rest]), sheet(&[&whole]));
        let more = both.iter().zip(&alone).filter(|(a, b)| **a > **b + 0.06).count();
        assert!(more < 30, "{kind}: {more} cells left");
        // Nothing is left for a second time.
        let again = planned(&s, &[large.clone(), small.clone()], &small).err().unwrap_or_default();
        assert!(again.contains("kein Material mehr"), "{kind}: {again}");
    }
}

#[test]
fn later_rest_operations_follow_earlier_changes() {
    let mut h = open("plate");
    h.go("setup", json!({}));
    h.go("pocket", json!({"tool": "3"}));
    h.go("pocket", json!({"tool": "1", "rest": true}));
    let minutes = |h: &Fake| h.doc["setups"][0]["ops"][1]["minutes"].as_f64();
    let before = minutes(&h).unwrap();
    // The first one does less now, so more is left.
    h.go("pocket", json!({"op": "o2", "tool": "3", "wall_stock": 1.0}));
    assert!(minutes(&h).unwrap() > before + 0.1);
    // Without the first one, everything is left.
    h.go("toggle", json!({"row": "o2"}));
    assert!(minutes(&h).unwrap() > before + 0.5);
    h.go("post", json!({"file": "r"}));
}

#[test]
fn adaptive_clearing_of_a_large_sheet_ends_with_advice() {
    let mut h = open("plate");
    let s = h.setup(json!({"stock_side": 300.0}));
    let path = planned(&s, &[], &op("adaptive2d", 1, json!({}))).unwrap();
    assert!(length(&path) > 1000.0, "pockets do not depend on the sheet");
    let e = planned(&s, &[], &op("adaptive3d", 1, json!({}))).err().unwrap_or_default();
    assert!(e.contains("größeren Fräser"), "{e}");
}

#[test]
fn a_curved_part_can_be_simulated() {
    let mut h = open("curved");
    h.go("setup", json!({"stock_top": 1.0}));
    h.go("adaptive3d", json!({"tool": "3"}));
    h.go("parallel", json!({"tool": "4", "step_over": 15.0}));
    h.preview = true;
    h.go("simulate", json!({}));
    assert_eq!(h.drawn.len(), 3, "the workpiece, what stands on it, and the tool");
    let places: std::collections::BTreeSet<String> = h.drawn[0]["positions"].as_array().unwrap().chunks(3).map(|p| format!("{p:?}")).collect();
    assert!(places.len() > 6_000, "still a fine picture: {}", places.len());
}

/// Where the front left corner of the plate's lower side is. It is 120 x 80 x 18 with round corners.
const CORNER: [f64; 3] = [5.0, 7.0, 2.0];

fn milled(s: &job::Setup, ops: &[Value]) -> sim::Stock {
    let mut stock = sim::Stock::new(s.stock, 6.0, s.stock_top, s.model.bottom, 560);
    for (id, path) in job::plan_all(s, ops) {
        let path = path.unwrap_or_else(|e| panic!("{id}: {e}"));
        stock.cut(&path.tool, &path.moves).unwrap_or_else(|e| panic!("{id}: {e}"));
    }
    stock
}

/// What stands at a point of the plate, above its lower side.
fn height(stock: &sim::Stock, x: f64, y: f64) -> f64 {
    let c = |v: f64, k: usize| ((v - stock.origin[k]) / stock.cell) as usize;
    stock.heights[c(y + CORNER[1], 1) * stock.nx + c(x + CORNER[0], 0)] - CORNER[2]
}

fn at(x: f64, y: f64, z: f64) -> Value {
    json!([{"type": "vertex", "body": "Platte", "point": [x + CORNER[0], y + CORNER[1], z + CORNER[2]]}])
}

#[test]
fn tabs_stand_where_they_were_picked() {
    let mut h = open("plate");
    let s = h.setup(json!({}));
    let spots = json!([{"type": "edge", "point": [35.0, 7.0, 2.0]}, {"type": "face", "point": [125.0, 40.0, 7.0]}, {"type": "vertex", "point": [95.0, 87.0, 20.0]}]);
    for work in [job::TO_SIZE, job::BOTH] {
        for lead in ["Automatisch", "Bogen", "Gerade"] {
            // The first tab is right where the contour is to begin.
            let p = json!({"tab_spots": spots, "tabs": 4, "tab_width": 8.0, "tab_height": 3.0, "work": work, "lead_in": lead, "lead_out": lead, "starts": at(30.0, 0.0, 0.0)});
            let stock = milled(&s, &[op("contour", 1, p)]);
            let kerf = |k: f64| -> [f64; 2] {
                match k {
                    k if k < 100.0 => [10.0 + k, -3.0],
                    k if k < 160.0 => [123.0, 10.0 + k - 100.0],
                    k => [110.0 - (k - 160.0), 83.0],
                }
            };
            let tabs: Vec<f64> = (0..2600).map(|k| k as f64 / 10.0).filter(|k| height(&stock, kerf(*k)[0], kerf(*k)[1]) > 1.0).collect();
            for (middle, name) in [(20.0, "front"), (123.0, "right"), (180.0, "back")] {
                let own: Vec<f64> = tabs.iter().copied().filter(|k| (k - middle).abs() < 8.0).collect();
                let (a, b) = (own[0], own[own.len() - 1]);
                assert!((b - a - 8.0).abs() < 0.8 && ((a + b) / 2.0 - middle).abs() < 0.5, "{work} {lead} {name}: {a} to {b}");
            }
            assert!(tabs.iter().all(|k| [20.0, 123.0, 180.0].iter().any(|m| (k - m).abs() < 5.0)), "{work} {lead}: a tab too many");
        }
    }
    let lost = op("contour", 1, json!({"tab_spots": at(50.0, 30.0, 18.0)}));
    assert!(job::plan(&s, &lost, &job::Start::default()).err().unwrap().contains("Haltestege: 1"));
}

#[test]
fn ways_onto_and_off_a_contour() {
    let mut h = open("plate");
    let s = h.setup(json!({}));
    let ends = |p: Value| {
        let path = job::plan(&s, &op("contour", 1, p), &job::Start::default()).unwrap();
        // The last full round: from its last level way on to the way off.
        let z = path.moves.iter().map(|m| m.to()[2]).fold(f64::MAX, f64::min);
        let low: Vec<[f64; 3]> = path.moves.iter().map(Move::to).filter(|p| (p[2] - z).abs() < 1e-9).collect();
        (low[0], low[low.len() - 1], path)
    };
    // Climb milling runs clockwise around the part: along its front from right to left.
    let base = json!({"tabs": 0, "starts": at(40.0, 0.0, 18.0), "through": 0.2});
    let with = |more: Value| {
        let mut p = base.clone();
        more.as_object().unwrap().iter().for_each(|(k, v)| p[k.as_str()] = v.clone());
        p
    };
    let close = |a: [f64; 3], x: f64, y: f64| assert!((a[0] - x - CORNER[0]).abs() < 0.01 && (a[1] - y - CORNER[1]).abs() < 0.01, "{a:?}, not {x} {y}");
    let (on, off, _) = ends(with(json!({"lead_in": "Bogen", "lead_in_size": 4.0, "lead_out": "Gerade", "lead_out_size": 6.0, "lead_out_angle": 30.0})));
    close(on, 44.0, -7.0);
    close(off, 40.0 - 6.0 * 0.75_f64.sqrt(), -6.0);
    let (on, off, _) = ends(with(json!({"lead_in": "Gerade", "lead_in_size": 5.0, "lead_in_angle": 0.0, "lead_out": "Bogen", "lead_out_size": 4.0, "lead_out_angle": 60.0, "overlap": 7.0})));
    close(on, 45.0, -3.0);
    close(off, 33.0 - 4.0 * 0.75_f64.sqrt(), -5.0);
    let (on, off, _) = ends(with(json!({"lead_in": "Punkt", "lead_in_at": at(52.0, -11.0, 0.0), "lead_out": "Keine"})));
    close(on, 52.0, -11.0);
    close(off, 40.0, -3.0);
    // Off the wall only: the cutter ramps down on the contour and still leaves at the start.
    let (_, off, _) = ends(with(json!({"lead_out": "Gerade", "lead_out_size": 5.0})));
    close(off, 40.0, -8.0);
    // A way through the part is left out, and the operation says so.
    let (_, _, path) = ends(with(json!({"lead_in": "Punkt", "lead_in_at": at(60.0, 60.0, 0.0)})));
    assert!(path.warnings.iter().any(|w| w.contains("Anfahrt")), "{:?}", path.warnings);
    assert!(job::plan(&s, &op("contour", 1, with(json!({"lead_in": "Punkt"}))), &job::Start::default()).is_err());
}

#[test]
fn every_way_on_and_off_leaves_the_same_part() {
    let mut h = open("plate");
    let s = h.setup(json!({}));
    let hole = json!([{"type": "face", "point": [105.0, 52.0, 6.0]}]);
    // Only the part counts: what stands beside it is waste.
    let inside = |p: [f64; 2]| {
        let corner = [p[0].clamp(10.0, 110.0), p[1].clamp(10.0, 70.0)];
        dist(p, corner) < 9.7
    };
    let seen = |ops: &[Value]| {
        let stock = milled(&s, ops);
        let mut out = Vec::new();
        for j in 0..stock.ny {
            for i in 0..stock.nx {
                let c = stock.center(i, j);
                let p = [c[0] - CORNER[0], c[1] - CORNER[1]];
                let d = dist(p, [80.0, 45.0]);
                if inside(p) && (d > 20.3 || d < 19.7 && d > 14.5) {
                    out.push((p, stock.heights[j * stock.nx + i].max(s.model.bottom)));
                }
            }
        }
        out
    };
    let ops = |more: Value| {
        let mut list = vec![op("contour", 1, json!({"tabs": 0, "picks": hole})), op("contour", 1, json!({"tabs": 0})), op("pocket", 1, json!({}))];
        for o in &mut list {
            more.as_object().unwrap().iter().for_each(|(k, v)| o["p"][k.as_str()] = v.clone());
        }
        list
    };
    let want = seen(&ops(json!({})));
    let mut k = 0;
    for way in ["Bogen", "Gerade", "Keine", "Automatisch"] {
        for work in [job::TO_SIZE, job::BOTH] {
            let (entry, direction) = [("Rampe", "Gleichlauf"), ("Senkrecht", "Gegenlauf"), ("Rampe", "Gegenlauf")][k % 3];
            k += 1;
            let p = json!({"work": work, "finish_passes": 2, "finish_down": if k % 2 == 0 { 0.0 } else { 5.0 }, "lead_in": way, "lead_out": way, "lead_in_angle": 70.0, "overlap": 2.0, "entry": entry, "direction": direction});
            for ((q, a), (_, b)) in seen(&ops(p.clone())).iter().zip(&want) {
                // On a wall, a cell may fall to either side.
                let wall = || want.iter().any(|(o, c)| dist(*o, *q) < 0.4 && (b - c).abs() > 0.05);
                assert!((a - b).abs() < 0.05 || wall(), "{a} and not {b} at {q:?}: {p}");
            }
        }
    }
}

#[test]
fn ramps_and_plunges() {
    let mut h = open("plate");
    let s = h.setup(json!({"stock_side": 12.0}));
    for kind in ["contour", "pocket"] {
        for lead in ["Automatisch", "Bogen"] {
            for (entry, steep) in [("Rampe", false), ("Senkrecht", true)] {
                let path = job::plan(&s, &op(kind, 1, json!({"entry": entry, "ramp": 5.0, "lead_in": lead, "tabs": 0})), &job::Start::default()).unwrap();
                let (mut at, mut plunges) = ([0.0, 0.0, 99.0], 0);
                let mut cut = sim::Stock::new(s.stock, 0.0, s.stock_top, s.model.bottom, 400);
                for m in &path.moves {
                    let to = m.to();
                    let run = match m {
                        Move::Arc(_, c, cw, _) => cam::arc_seg(at, to, *c, *cw).len(),
                        _ => dist([at[0], at[1]], [to[0], to[1]]),
                    };
                    let down = at[2] - to[2];
                    if let Move::Line(_, f) | Move::Arc(_, _, _, f) = m {
                        if down > 1e-6 && run < 1e-6 && cut.stands([to[0], to[1]], to[2] + 0.05) {
                            // The cutter is as wide as this hole.
                            plunges += usize::from(dist([to[0], to[1]], [58.0, 72.0]) > 0.1);
                        }
                        if down > 1e-6 && run > 1e-6 && !steep {
                            assert!(down / run < 5.0_f64.to_radians().tan() * 1.02, "{kind} {lead}: {down} on {run}");
                        }
                        if down > 1e-6 {
                            assert!(f * down / run.hypot(down) <= path.plunge * 1.01, "{kind} {lead} {entry}: too fast down");
                        }
                    }
                    if !matches!(m, Move::Rapid(_)) && at[2] < 50.0 {
                        let _ = cut.cut(&path.tool, &[Move::Line(at, 1.0), *m]);
                    }
                    at = to;
                }
                assert_eq!(plunges > 0, steep, "{kind} {lead} {entry}: {plunges} plunges");
            }
        }
    }
}

#[test]
fn the_feed_unit_is_the_one_estlcam_is_set_to() {
    let mut h = open("plate");
    let feeds = |text: &str| -> Vec<f64> { text.lines().filter(|l| !l.starts_with('(')).filter_map(|l| l.split(" F").nth(1)).map(|v| v.parse().unwrap()).collect() };
    h.go("setup", json!({}));
    h.go("pocket", json!({"tool": "1", "feed": 1000, "plunge": 200}));
    h.go("post", json!({"file": "minutes"}));
    h.go("setup", json!({"op": "s1", "feed_unit": "mm/s"}));
    h.go("post", json!({"file": "seconds"}));
    let (a, b) = (feeds(&h.files["minutes.nc"]), feeds(&h.files["seconds.nc"]));
    assert!(a.len() == b.len() && a.contains(&1000.0) && b.contains(&16.667), "{b:?}");
    assert!(a.iter().zip(&b).all(|(a, b)| (a / 60.0 - b).abs() < 0.01));
    assert!(h.files["minutes.nc"].contains("(Einheiten: mm und mm/min,") && h.files["seconds.nc"].contains("(Einheiten: mm und mm/s,"));
    assert!(h.files["seconds.html"].contains("Vorschub mm/s"));
}

#[test]
fn the_helix_of_adaptive_clearing_is_made_of_arcs() {
    let mut h = open("plate");
    let s = h.setup(json!({}));
    let path = planned(&s, &[], &op("adaptive2d", 1, json!({"ramp": 3.0}))).unwrap();
    let (mut at, mut turns) = ([0.0; 3], 0.0);
    for m in &path.moves {
        if let Move::Arc(to, c, cw, _) = m {
            let seg = cam::arc_seg(at, *to, *c, *cw);
            assert!(seg.sweep().abs() < 3.142, "half a circle at most: {}", seg.sweep());
            if at[2] - to[2] > 1e-6 {
                assert!(!cw, "climbing goes counter-clockwise");
                assert!(((at[2] - to[2]) / seg.len() - 3.0_f64.to_radians().tan()).abs() < 1e-4);
                turns += seg.sweep();
            }
        }
        at = m.to();
    }
    assert!(turns > 6.0, "{turns}");
}

#[test]
fn roughing_and_finishing_as_two_operations() {
    let mut h = open("plate");
    let s = h.setup(json!({}));
    let rough = |kind: &str| op(kind, 1, json!({"work": job::ROUGH, "finish_stock": 0.4, "finish_passes": 2, "tabs": 0}));
    let finish = |kind: &str| op(kind, 1, json!({"work": job::FINISH, "finish_stock": 0.4, "finish_passes": 2, "finish_feed": 333.0, "tabs": 0}));
    // The front wall and the pocket's left wall, X 10.
    let edge = |ops: &[Value]| {
        let stock = milled(&s, ops);
        let first = |x0: f64, dx: f64, y: f64, high: bool| (0..400).map(|k| x0 + dx * k as f64).find(|x| (height(&stock, *x, y) > 17.0) == high).unwrap();
        (first(-3.0, 0.05, 40.0, true), first(12.0, -0.05, 30.0, true))
    };
    let (outer, inner) = edge(&[rough("contour"), rough("pocket")]);
    assert!((outer + 0.8).abs() < 0.3 && (inner - 10.8).abs() < 0.3, "{outer} {inner}");
    let (outer, inner) = edge(&[rough("contour"), rough("pocket"), finish("contour"), finish("pocket")]);
    assert!(outer.abs() < 0.3 && (inner - 10.0).abs() < 0.3, "{outer} {inner}");
    for kind in ["contour", "pocket"] {
        let ready = job::start(&s, &[rough(kind)], &finish(kind));
        let path = job::plan(&s, &finish(kind), &ready).unwrap();
        assert!(!path.warnings.iter().any(|w| w.contains("volles Material")), "{kind}: {:?}", path.warnings);
        assert!(path.moves.iter().any(|m| matches!(m, Move::Line(_, f) if *f == 333.0)));
        let path = job::plan(&s, &finish(kind), &job::start(&s, &[], &finish(kind))).unwrap();
        assert!(path.warnings.iter().any(|w| w.contains("volles Material")), "{kind}");
    }
}

#[test]
fn a_path_can_be_moved_off_or_into_the_part() {
    let mut h = open("plate");
    let s = h.setup(json!({}));
    for offset in [-0.6, 0.6] {
        for kind in ["pocket", "adaptive2d", "contour"] {
            let p = json!({"offset": offset, "tabs": 0});
            let stock = milled(&s, &[op(kind, 1, p)]);
            let wall = if kind == "contour" {
                -(0..400).map(|k| -4.0 + k as f64 * 0.05).find(|x| height(&stock, *x, 40.0) > 17.0).unwrap()
            } else {
                (0..400).map(|k| 13.0 - k as f64 * 0.05).find(|x| height(&stock, *x, 30.0) > 17.0).unwrap() - 10.0
            };
            assert!((wall - offset).abs() < 0.3, "{kind}: the wall is {wall} off for {offset}");
        }
    }
    let deep = op("pocket", 1, json!({"offset": -3.0}));
    assert!(job::plan(&s, &deep, &job::Start::default()).err().unwrap().contains("Versatz"));
}

#[test]
fn a_design_of_the_first_version_keeps_its_finishing() {
    let mut h = open("plate");
    h.go("setup", json!({}));
    h.go("pocket", json!({"tool": "1", "finish": true}));
    h.go("post", json!({"file": "old"}));
    h.go("edit", json!({"row": "o2"}));
    let form = h.forms.last().unwrap().1.clone();
    assert!(form["work"] == job::BOTH && form["finish"].is_null(), "{form}");
    h.go("pocket", form);
    h.go("post", json!({"file": "new"}));
    assert_eq!(h.files["old.nc"].lines().skip(2).collect::<Vec<_>>(), h.files["new.nc"].lines().skip(2).collect::<Vec<_>>());
}


fn row_info(h: &Fake, id: &str) -> String {
    h.rows.lines().find(|l| l.starts_with(&format!("{id}\t"))).unwrap_or_default().to_string()
}

const CSV_HEAD: &str = "Nummer;Name;Typ;Durchmesser;Schneidenlaenge;Schaft;Ausspannlaenge;Drehzahl;Vorschub";

#[test]
fn another_size_gets_its_own_material_data() {
    let mut h = open("plate");
    h.go("setup", json!({"material": "Weichholz"}));
    h.go("copy", json!({"row": "1"}));
    h.go("edit", json!({"row": "12"}));
    let mut p = h.forms.pop().unwrap().1;
    p["diameter"] = json!(2.0);
    p["shank"] = json!(2.0);
    h.go("tool", p);
    h.go("contour", json!({"tool": "12"}));
    h.go("post", json!({"file": "x"}));
    let deepest: Vec<f64> = h.files["x.nc"].lines().filter(|l| ["G01", "G02", "G03"].contains(&&l[..3])).filter_map(|l| l.split_whitespace().find_map(|w| w.strip_prefix('Z'))).map(|z| z.parse().unwrap()).collect();
    let step = deepest.windows(2).map(|w| w[0] - w[1]).fold(0.0, f64::max);
    assert!(step <= 1.01, "{step} mm at once with a 2 mm cutter");
}

#[test]
fn a_csv_without_lengths_is_refused() {
    let mut h = open("plate");
    h.csv = "Nummer;Name;Typ;Durchmesser\r\n2;Neu;Schaftfräser;3\r\n".into();
    h.refuse("tool-file", json!({"what": "Liste laden"}));
    h.csv = format!("{CSV_HEAD}\r\n2;Neu;Schaftfräser;3;;3;;18000;400\r\n").into();
    assert!(h.refuse("tool-file", json!({"what": "Liste laden"})).starts_with("Zeile 2:"));
}

#[test]
fn a_csv_row_needs_number_type_and_diameter() {
    for row in [";Ohne;Schaftfräser;2;8;2;30;18000;400", "5;X;Bohrer;;30;5;40;5000;300", "8;X;;5;20;5;30;18000;400"] {
        let done = library::from_csv(&format!("{CSV_HEAD}\r\n{row}\r\n"));
        assert!(done.as_ref().is_err_and(|e| e.starts_with("Zeile 2:")), "{row}: {done:?}");
    }
}

#[test]
fn a_thousands_separator_is_no_decimal_point() {
    for row in ["7;T;Schaftfräser;6;20;6;30;18.000;1200", "7;T;Schaftfräser;6;20;6;30;18000;1.200"] {
        let done = library::from_csv(&format!("{CSV_HEAD}\r\n{row}\r\n"));
        assert!(done.as_ref().map_or(true, |t| t[0]["rpm"] == json!(18000.0) && t[0]["feed"] == json!(1200.0)), "{row}: {done:?}");
    }
}

#[test]
fn a_number_in_use_is_not_given_away() {
    let mut h = open("plate");
    h.go("setup", json!({}));
    h.go("contour", json!({"tool": "3"}));
    h.go("delete", json!({"row": "3"}));
    h.go("catalog", json!({"kind": "Schaftfräser", "size": "Schaftfräser 10 mm"}));
    h.go("recalc", json!({}));
    assert_eq!(h.doc["setups"][0]["ops"][0]["tool"]["name"], "Schaftfräser 8 mm");
    // Another cutter under the same number is said.
    let mut t = tool(1);
    t["number"] = json!(3);
    h.go("tool", t);
    h.go("recalc", json!({}));
    assert!(h.rows.contains("(!) T3") && h.rows.contains("Schaftfräser 8 mm"), "{}", h.rows);
}

#[test]
fn setups_do_not_share_a_default_file() {
    let mut h = open("plate");
    h.go("setup", json!({}));
    h.go("setup", json!({}));
    h.go("contour", json!({"tool": "1"}));
    h.go("post", json!({}));
    let first = h.files["Setup 2.nc"].clone();
    h.go("delete", json!({"row": "s1"}));
    h.go("setup", json!({}));
    h.go("drill", json!({"tool": "9"}));
    h.go("post", json!({}));
    assert_eq!(h.files["Setup 2.nc"], first);
}

#[test]
fn a_broken_setup_leaves_the_others_alone() {
    let mut h = open("plate");
    h.go("setup", json!({}));
    h.go("contour", json!({"tool": "1"}));
    h.go("setup", json!({}));
    h.go("contour", json!({"tool": "1"}));
    h.go("drill", json!({"tool": "9"}));
    h.doc["setups"][0]["p"]["side"] = json!("none"); // cannot be read any more
    h.go("recalc", json!({}));
    assert!(row_info(&h, "o2").contains("Fehler") && !row_info(&h, "o4").contains("Fehler"), "{}", h.rows);
    h.go("delete", json!({"row": "o4,o5"}));
}

#[test]
fn rows_that_are_gone_do_not_block_a_button() {
    let mut h = open("plate");
    h.go("setup", json!({}));
    (0..3).for_each(|_| drop(h.go("drill", json!({"tool": "9"}))));
    h.go("delete", json!({"row": "o2"}));
    h.go("up", json!({"row": "o2,o4"}));
    assert_eq!(h.doc["setups"][0]["ops"][0]["id"], "o4");
    let before = h.doc.clone();
    h.refuse("down", json!({"row": "o3,o4"}));
    assert_eq!(h.doc, before);
}

#[test]
fn a_copy_is_calculated() {
    let mut h = open("plate");
    h.go("setup", json!({}));
    h.go("adaptive2d", json!({"tool": "1"}));
    h.go("copy", json!({"row": "o2"}));
    assert!(row_info(&h, "o3").contains("kein Material mehr"), "{}", h.rows);
    assert!(h.refuse("post", json!({"file": "x"})).contains("Tasche fräsen Kopie"));
}

#[test]
fn a_form_of_a_deleted_operation_is_refused() {
    let mut h = open("plate");
    h.go("setup", json!({}));
    h.go("pocket", json!({"tool": "1"}));
    h.go("edit", json!({"row": "o2"}));
    let p = h.forms.pop().unwrap().1;
    h.go("delete", json!({"row": "o2"}));
    h.go("setup", json!({}));
    h.go("drill", json!({"tool": "9"}));
    let before = h.doc.clone();
    h.refuse("contour", json!({"op": "o5", "tool": "1"}));
    assert_eq!(h.doc, before);
    h.refuse("pocket", p);
    h.refuse("setup", json!({"op": "s99"}));
    assert_eq!(h.doc, before);
}

#[test]
fn a_setup_s_remarks_are_renewed() {
    let mut h = open("plate");
    h.go("setup", json!({"side": "-Z"}));
    let rows = h.rows.clone();
    assert!(rows.contains("Hinweis"));
    h.doc["setups"][0]["note"] = json!("Hinweis: alt");
    h.go("recalc", json!({}));
    assert_eq!(h.rows, rows);
}

#[test]
fn two_setups_of_one_name_need_a_file_name() {
    let mut h = open("plate");
    for _ in 0..2 {
        h.go("setup", json!({"name": "Oben"}));
        h.go("contour", json!({"tool": "1"}));
    }
    assert!(h.refuse("post", json!({})).contains("Dateinamen"));
    h.go("post", json!({"file": "zwei"}));
}

#[test]
fn a_rapid_move_needs_room_for_the_whole_cutter() {
    let t = library::read(&tool(1)).unwrap();
    let mut s = sim::Stock::new([0.0, 0.0, 40.0, 40.0], 0.0, 10.0, 0.0, 400);
    s.disc([20.0, 20.0], 1.0, 0.0);
    assert!(s.cut(&t, &[Move::Rapid([20.0, 20.0, 15.0]), Move::Rapid([20.0, 20.0, 1.0])]).is_err());
    // A hole of its own width is free.
    s.disc([20.0, 20.0], 3.0, 0.0);
    s.cut(&t, &[Move::Rapid([20.0, 20.0, 15.0]), Move::Rapid([20.0, 20.0, 1.0])]).unwrap();
    let mut h = open("plate");
    h.go("setup", json!({"zero_z": "Modell Oberseite"}));
    h.go("drill", json!({"tool": "8", "picks": [{"type": "face", "point": [47, 72, 17]}]}));
    h.go("contour", json!({"tool": "1", "picks": [{"type": "face", "point": [43.5, 72, 10]}]}));
    // The counterbore is only drilled in its middle: the contour below it starts at the top.
    h.go("post", json!({"file": "a"}));
    let text = h.files["a.nc"].split("(Ausschneiden)").nth(1).unwrap().to_string();
    assert!(text.lines().filter(|l| l.starts_with("G00")).all(|l| !l.contains("Z-")), "{text}");
}

#[test]
fn a_thin_rim_is_no_place_to_touch_off() {
    for (side, warned) in [(0.0, true), (0.4, true), (5.0, false)] {
        let mut h = open("plate");
        h.go("setup", json!({"stock_top": 1.5, "stock_side": side}));
        h.go("adaptive3d", json!({"tool": "3", "area": "Nur über dem Modell", "floor_stock": 0, "fine_down": 0.5}));
        h.go("contour", json!({"tool": "1"}));
        let w = h.go("post", json!({"file": "a"}))["warnings"].to_string();
        assert_eq!(w.contains("Antasten"), warned, "side {side}: {w}");
    }
}

#[test]
fn another_number_of_flutes_is_another_cutter() {
    let mut h = open("plate");
    h.go("setup", json!({}));
    h.go("pocket", json!({"tool": "1"}));
    let mut t = tool(1);
    t["old"] = json!("1");
    t["name"] = json!("Renamed");
    h.go("tool", t.clone());
    h.go("contour", json!({"tool": "1"}));
    // A new name alone is still the same cutter.
    h.go("post", json!({"file": "a"}));
    t["flutes"] = json!(1);
    h.go("tool", t);
    h.go("contour", json!({"op": "o3", "tool": "1"}));
    assert!(h.refuse("post", json!({"file": "b"})).contains("nicht dasselbe Werkzeug"));
    h.go("recalc", json!({}));
    h.go("post", json!({"file": "b"}));
}

#[test]
fn a_setup_does_not_replace_another_one_s_program() {
    let mut h = open("plate");
    h.go("setup", json!({}));
    h.go("setup", json!({}));
    h.go("delete", json!({"row": "s1"}));
    h.go("setup", json!({"zero_z": "Unterseite"}));
    let names: Vec<Value> = array_of(&h.doc["setups"]).iter().map(|s| s["name"].clone()).collect();
    assert_ne!(names[0], names[1]);
    // The same name given twice: a file name is asked for, or the files differ.
    h.go("setup", json!({"op": "s4", "name": "Setup 2", "zero_z": "Unterseite"}));
    h.go("contour", json!({"setup": "s2", "tool": "1"}));
    h.go("contour", json!({"setup": "s4", "tool": "1"}));
    let _ = app::execute(&mut h, "post", &json!({"setup": "s2"}));
    let before = h.files.clone();
    let _ = app::execute(&mut h, "post", &json!({"setup": "s4"}));
    assert!(before.iter().all(|(k, v)| h.files[k] == *v), "{:?}", h.files.keys());
}

#[test]
fn no_feed_is_written_as_zero() {
    let mut h = open("plate");
    h.go("setup", json!({}));
    h.refuse("contour", json!({"tool": "1", "feed": 0.4}));
    h.refuse("contour", json!({"tool": "1", "plunge": 0.4}));
    // Adaptive clearing slows down in tight corners.
    h.go("adaptive2d", json!({"tool": "1", "feed": 1, "plunge": 1}));
    h.go("post", json!({"file": "a"}));
    assert!(!h.files["a.nc"].contains(" F0\r\n"));
}

#[test]
fn a_change_after_facing_says_where_to_touch_off() {
    let mut h = open("plate");
    h.go("setup", json!({"stock_top": 1.5, "zero_z": "Modell Oberseite"}));
    h.go("face", json!({"tool": "3"}));
    h.go("pocket", json!({"tool": "1"}));
    let w = h.go("post", json!({"file": "a"}))["warnings"].to_string();
    assert!(w.contains("Wechsel auf T1") && w.contains("weggefräst"), "{w}");
}

#[test]
fn a_changed_tool_that_left_the_library_has_a_way_out() {
    let mut h = open("plate");
    h.go("setup", json!({}));
    h.go("pocket", json!({"tool": "1"}));
    let mut t = tool(1);
    t["reach"] = json!(30);
    t["old"] = json!("1");
    h.go("tool", t);
    h.go("contour", json!({"tool": "1"}));
    h.go("delete", json!({"row": "1"}));
    h.go("recalc", json!({}));
    let why = h.refuse("post", json!({"file": "a"}));
    assert!(why.contains("tauschen") && !why.contains("Neu berechnen"), "{why}");
    h.go("assign", json!({"which": "tool:1", "tool": "3"}));
    h.go("post", json!({"file": "a"}));
}

fn face_at(x: f64, y: f64, z: f64) -> Value {
    json!([{"type": "face", "point": [x, y, z]}])
}

/// Where a path goes below a height: the middle of each hole.
fn holes(path: &job::Path, z: f64) -> Vec<[f64; 2]> {
    let mut out: Vec<[f64; 2]> = path.moves.iter().map(Move::to).filter(|p| p[2] < z).map(|p| [p[0].round(), p[1].round()]).collect();
    out.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    out.dedup();
    out
}

#[test]
fn chamfers_and_roundings_hide_no_pocket() {
    let s = open("board").setup(json!({}));
    let find = |x: f64, y: f64, z: f64, kind: model::Kind| s.model.features.iter().find(|f| f.kind == kind && (f.to - z).abs() < 0.01 && f.contour.contains([x, y])).unwrap_or_else(|| panic!("{x} {y} {z}"));
    let close = |l: &Loop, area: f64| assert!((l.area() - area).abs() < 0.3, "{} and not {area}", l.area());
    // Its rim chamfered past the middle of its depth; its floor rounded; an island tapered.
    close(&find(55.0, 20.0, 14.0, model::Kind::Pocket).contour, 600.0);
    close(&find(95.0, 20.0, 12.0, model::Kind::Pocket).contour, 26.0 * 16.0);
    let around = find(45.0, 45.0, 10.0, model::Kind::Pocket);
    assert_eq!(around.islands.len(), 1);
    close(&around.islands[0], 36.0 * std::f64::consts::PI);
    // A dowel hole in the edge does not take the outline.
    close(&find(130.0, 5.0, 0.0, model::Kind::Outline).contour, 16000.0);
    // Deburred below, a hole is still one.
    let path = planned(&s, &[], &op("drill", 9, json!({}))).unwrap();
    assert_eq!(holes(&path, 0.0), [[20.0, 20.0], [20.0, 50.0], [20.0, 75.0]]);
    planned(&s, &[], &op("contour", 1, json!({}))).unwrap();
}

#[test]
fn a_hole_s_rim_in_a_floor_means_the_hole() {
    let s = open("board").setup(json!({}));
    let path = planned(&s, &[], &op("drill", 9, json!({"picks": [{"type": "edge", "point": [24.0, 20.0, 12.0]}]}))).unwrap();
    assert!(!holes(&path, 0.0).is_empty(), "it is not drilled through");
    // The floor around it still means the counterbore.
    let path = planned(&s, &[], &op("contour", 1, json!({"picks": face_at(26.0, 20.0, 12.0)}))).unwrap();
    assert!(path.moves.iter().all(|m| m.to()[2] > 11.9));
}

#[test]
fn a_wall_picked_beside_its_curve_is_found() {
    let s = open("plate").setup(json!({}));
    // In the middle of a facet of the app's picture of the D40 cut-out.
    let a = 0.3_f64;
    let p = json!([{"type": "face", "point": [85.0 + 19.86 * a.cos(), 52.0 + 19.86 * a.sin(), 9.0]}]);
    planned(&s, &[], &op("contour", 1, json!({"picks": p}))).unwrap();
}

#[test]
fn an_island_can_be_finished_alone() {
    let s = open("board").setup(json!({}));
    let rough = op("pocket", 1, json!({"wall_stock": 1.0}));
    let path = planned(&s, std::slice::from_ref(&rough), &op("contour", 1, json!({"picks": face_at(71.0, 60.0, 11.0)}))).unwrap();
    let low: Vec<f64> = path.moves.iter().map(Move::to).filter(|p| p[2] < 10.1).map(|p| dist([p[0], p[1]], [65.0, 60.0])).collect();
    assert!(!low.is_empty() && low.iter().all(|d| *d > 8.95 && *d < 14.0), "{low:?}");
    assert!(path.moves.iter().all(|m| m.to()[2] > 9.99));
}

#[test]
fn roughing_above_the_part_alone() {
    for name in ["board", "curved"] {
        let mut h = open(name);
        let s = h.setup(json!({"stock_top": 2.0}));
        for number in [1, 3] {
            planned(&s, &[], &op("rough", number, json!({"area": "Nur über dem Modell"}))).unwrap();
        }
    }
}

#[test]
fn a_faced_sheet_may_still_have_its_allowance() {
    let s = open("plate").setup(json!({"stock_top": 6.0}));
    let ops = [op("face", 1, json!({"floor_stock": 0.9})), op("contour", 1, json!({"step_down": 3.0, "tabs": 0}))];
    let path = planned(&s, &ops[..1], &ops[1]).unwrap();
    let first = path.moves.iter().map(|m| m.to()[2]).filter(|z| *z < s.model.top + 0.9 - 1e-6).fold(f64::MIN, f64::max);
    assert!(first >= s.model.top + 0.9 - 3.0 - 1e-6);
    let full = path.moves.windows(2).filter(|w| dist([w[0].to()[0], w[0].to()[1]], [w[1].to()[0], w[1].to()[1]]) > 20.0 && matches!(w[1], Move::Line(..))).map(|w| w[1].to()[2]).fold(f64::MIN, f64::max);
    assert!(full >= s.model.top + 0.9 - 3.0 - 1e-6, "the first round is at {full}");
    milled(&s, &ops);
}

#[test]
fn a_cutter_that_does_not_fit_everywhere_is_said_and_not_chosen() {
    let mut h = open("board");
    h.go("setup", json!({}));
    // The slot is 4 mm wide: only the 3 mm cutter gets in.
    let big = h.go("rough", json!({"tool": "3", "wall_stock": 0}));
    assert!(big["warnings"].to_string().contains("Engstellen"), "{big}");
    // A pocket with a channel for the 3 mm cutter and a nick for none.
    let p = json!({"tool": "auto", "picks": face_at(110.0, 70.0, 12.0)});
    assert_eq!(h.go("pocket", p)["tool"], 2);
}

#[test]
fn drills_fit_their_holes() {
    let mut h = open("board");
    h.go("setup", json!({}));
    let done = h.go("drill", json!({"tool": "auto", "picks": face_at(153.5, 90.0, 9.0)}));
    assert!(done["tool"] == 8 && done["warnings"].to_string().contains("zu klein"), "{done}");
    // Marking holes is for the spot drill.
    assert_eq!(h.go("drill", json!({"tool": "auto", "mode": "Zentrieren"}))["tool"], 10);
}

#[test]
fn holes_in_a_floor_that_is_not_cut_yet() {
    for mode in ["Zentrieren", "Bohren"] {
        let mut h = open("board");
        h.go("setup", json!({}));
        h.go("drill", json!({"tool": if mode == "Bohren" { "9" } else { "10" }, "mode": mode}));
        h.go("pocket", json!({"tool": "1", "picks": face_at(26.0, 20.0, 12.0)}));
        h.go("post", json!({"file": "a"}));
        // Afterwards it starts from the floor again.
        h.go("up", json!({"row": "o3"}));
        h.go("post", json!({"file": "b"}));
        assert!(mode != "Bohren" || h.files["b.nc"].lines().count() < h.files["a.nc"].lines().count());
    }
}

#[test]
fn the_browser_follows_undo_and_redo() {
    let mut h = open("plate");
    h.go("setup", json!({"stock_top": 1.0}));
    h.go("face", json!({}));
    let names = |h: &Fake| (0..9).map_while(|i| h.cells.get(&format!("browser/ops/{i}/name")).cloned()).collect::<Vec<_>>();
    let mut states = vec![(h.doc.clone(), h.rows.clone(), names(&h))];
    h.go("contour", json!({}));
    states.push((h.doc.clone(), h.rows.clone(), names(&h)));
    h.go("delete", json!({"row": "o2,o3"}));
    states.push((h.doc.clone(), h.rows.clone(), names(&h)));
    // The host tells the plugin about its own changes as well.
    let refresh = |h: &mut Fake| h.go("refresh", json!({"design": {"document_id": "d", "revision": format!("ab:{}", h.state)}}));
    refresh(&mut h);
    assert_eq!(names(&h), ["Setup 1"]);
    for k in [1, 0, 1, 2, 0, 2] {
        let (doc, rows, seen) = states[k].clone();
        (h.doc, h.rows) = (doc, rows);
        h.state += 2;
        refresh(&mut h);
        let shown = names(&h);
        assert_eq!(shown[..seen.len()], seen);
        assert!(shown[seen.len()..].iter().all(String::is_empty), "{shown:?}");
        // An emptied row must not stand for a tool or an operation.
        for i in seen.len()..shown.len() {
            let id = h.cells[&format!("browser/ops/{i}/id")].clone();
            assert!(h.refuse("delete", json!({"row": id})).contains("gibt es nicht mehr"));
        }
    }
    h.go("setup", json!({}));
    refresh(&mut h);
    assert!(names(&h).iter().all(|n| !n.is_empty()));
    // Nothing is open.
    h.rows.clear();
    h.doc = Value::Null;
    h.go("refresh", json!({"design": null}));
}
