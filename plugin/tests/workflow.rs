//! The whole workflow against recorded answers of SolidCraft (see designs/make.py).

use estlcam_cam::app::{self, Cell, Host};
use estlcam_cam::cam::{self, Move};
use estlcam_cam::drop::Shape;
use estlcam_cam::{geom::*, job, library, model, sim};
use serde_json::{json, Value};
use std::collections::BTreeMap;

fn array_of(v: &Value) -> Vec<Value> {
    v.as_array().cloned().unwrap_or_default()
}

struct Fake {
    answers: Value,
    doc: Value,
    preview: bool,
    drawn: Vec<Value>,
    files: BTreeMap<String, String>,
    user: BTreeMap<String, Value>,
    forms: Vec<(String, Value)>,
    cells: BTreeMap<String, String>,
    rows: String,
    csv: Vec<u8>,
}

impl Host for Fake {
    fn run(&mut self, command: &str, args: Value) -> Result<Value, String> {
        Ok(match command {
            "storage.get" => json!({"document": self.doc}),
            "storage.set" => {
                assert!(!self.preview, "a preview must not save");
                self.doc = args["document"].clone();
                json!({})
            }
            "plugin.preview" => json!({"preview": self.preview}),
            "timeline.add" => {
                assert!(self.preview, "only a preview draws");
                assert!(args.to_string().len() < 1 << 20, "the host takes no more than 1 MiB");
                self.drawn.push(args["feature"]["meshes"][0].clone());
                json!({})
            }
            "view.fit" | "appearance.assign" => json!({}),
            c => self.answers.get(c).cloned().ok_or(format!("no answer to {c}"))?,
        })
    }
    fn save(&mut self, name: &str, bytes: &[u8]) -> Result<(), String> {
        self.files.insert(name.into(), String::from_utf8(bytes.to_vec()).unwrap());
        Ok(())
    }
    fn read_tools(&mut self) -> Result<Vec<u8>, String> {
        Ok(self.csv.clone())
    }
    fn write_tools(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.csv = bytes.to_vec();
        Ok(())
    }
    fn load(&mut self, key: &str) -> Option<Value> {
        self.user.get(key).cloned()
    }
    fn keep(&mut self, key: &str, value: &Value) -> Result<(), String> {
        self.user.insert(key.into(), value.clone());
        Ok(())
    }
    fn open_form(&mut self, entry: &str, params: Value) -> Result<(), String> {
        self.forms.push((entry.into(), params));
        Ok(())
    }
    fn keep_rows(&mut self, rows: &str) -> Result<(), String> {
        self.rows = rows.into();
        Ok(())
    }
    fn rows(&mut self) -> String {
        self.rows.clone()
    }
    fn hide(&mut self, panel: &str) -> Result<(), String> {
        self.cells.retain(|k, _| !k.starts_with(&format!("{panel}/")));
        Ok(())
    }
    fn panel(&mut self, panel: &str, cells: Vec<(String, Cell)>, _show: bool) -> Result<(), String> {
        // As the host does: only this panel's data is replaced.
        self.cells.retain(|k, _| !k.starts_with(&format!("{panel}/")));
        self.cells.extend(cells.into_iter().map(|(k, v)| (format!("{panel}{k}"), match v { Cell::Text(t) => t, Cell::Int(i) => i.to_string() })));
        Ok(())
    }
}

fn open(name: &str) -> Fake {
    let text = match name {
        "plate" => include_str!("answers/plate.json"),
        "curved" => include_str!("answers/curved.json"),
        _ => include_str!("answers/chamfer.json"),
    };
    Fake {
        answers: serde_json::from_str(text).unwrap(),
        doc: Value::Null,
        preview: false,
        drawn: vec![],
        files: BTreeMap::new(),
        user: BTreeMap::new(),
        forms: vec![],
        cells: BTreeMap::new(),
        rows: String::new(),
        csv: vec![],
    }
}

impl Fake {
    fn go(&mut self, entry: &str, p: Value) -> Value {
        app::execute(self, entry, &p).unwrap_or_else(|e| panic!("{entry}: {e}"))
    }
    fn refuse(&mut self, entry: &str, p: Value) -> String {
        app::execute(self, entry, &p).expect_err(entry)
    }
    fn setup(&mut self, p: Value) -> job::Setup {
        job::read_setup(&mut |c: &str, a: Value| self.run(c, a), &p).unwrap()
    }
    fn tool_of(&self, i: usize) -> i64 {
        self.doc["setups"][0]["ops"][i]["tool"]["number"].as_f64().unwrap() as i64
    }
}

fn tool(number: i64) -> Value {
    library::starter()[number as usize - 1].clone()
}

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
    assert!(h.refuse("pocket", json!({})).contains("Setup"));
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
    assert!(why.contains("Kein Werkzeug"), "{why}");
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
    assert_eq!(h.cells["tools/tools/0/used"], "2D-Tasche");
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
    let mut at = [f64::NAN; 3];
    for line in text.lines().filter(|l| !l.starts_with('(')) {
        let code = line.split('(').next().unwrap();
        let words: Vec<&str> = code.split_whitespace().collect();
        let get = |c: char| words.iter().find_map(|w| w.strip_prefix(c)).map(|v| v.parse::<f64>().unwrap());
        assert!(["G00", "G01", "G02", "G03", "M03", "M05", "M06"].contains(&words[0]), "{line}");
        assert_eq!(words.iter().filter(|w| w.starts_with(['G', 'M'])).count(), 1, "{line}");
        assert_eq!(get('F').is_some(), ["G01", "G02", "G03"].contains(&words[0]), "{line}");
        if words[0] == "G02" || words[0] == "G03" {
            let (to, c) = ([get('X').unwrap(), get('Y').unwrap()], [at[0] + get('I').unwrap(), at[1] + get('J').unwrap()]);
            assert!(get('Z').is_none(), "{line}");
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
    let tools: Vec<&str> = text.lines().filter(|l| l.starts_with("M06")).collect();
    assert_eq!(tools.len(), 3, "{tools:?}");
    assert!(text.ends_with("M05\r\n"));
    let page = &h.files["Täst (1).html"];
    assert!(page.contains("Einrichteblatt Täst (1)") && page.contains("T9") && page.contains("Planfräsen"));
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

fn op(kind: &str, number: i64, p: Value) -> Value {
    json!({"id": kind, "kind": kind, "name": kind, "on": true, "p": p, "tool": tool(number)})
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
            let arcs: Vec<bool> = path.moves.iter().filter_map(|m| if let Move::Arc(_, _, cw, _) = m { Some(*cw) } else { None }).collect();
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
    let check = |p: &job::Path| cam::check("x", &p.tool, &p.moves, &s.part, s.model.top, s.model.tolerance);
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
    let before = h.doc.clone();
    h.preview = true;
    h.go("setup", json!({"stock_side": 10}));
    h.go("contour", json!({"tool": "1"}));
    assert!(h.drawn.len() >= 6 && h.drawn.iter().all(|m| volume(m) > 0.0));
    h.drawn.clear();
    h.go("simulate", json!({"progress": 100}));
    assert_eq!(h.drawn.len(), 2, "the workpiece and the tool");
    h.go("simulate", json!({"show": "Fräsbahnen nach Werkzeug"}));
    h.go("tool", json!({"number": 50, "kind": "Schaftfräser", "diameter": 4, "flute_length": 12, "shank": 4, "reach": 30}));
    h.go("assign", json!({"which": "all", "tool": "auto"}));
    assert_eq!(h.doc, before);
    assert!(h.user.is_empty());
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
    h.go("tool-export", json!({}));
    let count = h.user["tools"].as_array().unwrap().len();
    h.go("delete", json!({"row": "40"}));
    h.go("tool-import", json!({}));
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
    assert_eq!(h.drawn.len(), 2, "the workpiece and the tool");
    assert!(h.drawn[0]["positions"].as_array().unwrap().len() > 30_000, "still a fine picture");
}
