//! The plugin's entries: forms, the browser panel and the program output.

use crate::cam::Move;
use crate::job::{self, Path, Setup};
use crate::library::{self, BALL, BULL, DRILL, END, ENGRAVER, FACE, SPOT, V};
use crate::model::Run;
use crate::{flag, number, post, review, sheet, sim, text};
use serde_json::{json, Value};

/// Most movements in one file: the app writes at most 1 MiB, a movement takes up to 50 bytes.
const MAX_MOVES: usize = 20_000;
/// Most path bars drawn for one operation.
const MAX_BARS: usize = 10_000;

/// The operations: entry, name, and the tool types it takes.
pub const KINDS: [(&str, &str, &[&str]); 9] = [
    ("face", "Planfräsen", &[FACE, END, BULL]),
    ("pocket", "2D-Tasche", &[END, BULL]),
    ("adaptive2d", "2D-Adaptiv", &[END, BULL]),
    ("contour", "2D-Kontur", &[END, BULL]),
    ("drill", "Bohren", &[DRILL, SPOT, V]),
    ("chamfer", "2D-Fase", &[V, ENGRAVER, SPOT]),
    ("rough", "3D-Schruppen", &[END, BULL]),
    ("adaptive3d", "3D-Adaptiv", &[END, BULL]),
    ("parallel", "3D-Parallel", &[BALL, BULL]),
];

/// One per tool in the view.
const COLORS: [[f64; 3]; 8] = [
    [0.10, 0.40, 0.95], [0.95, 0.45, 0.10], [0.10, 0.70, 0.30], [0.80, 0.20, 0.80],
    [0.90, 0.15, 0.20], [0.10, 0.70, 0.75], [0.60, 0.45, 0.10], [0.45, 0.30, 0.85],
];

/// What still stands on the part, and what is cut into it.
const LEFT: [f64; 3] = [1.0, 0.55, 0.05];
const GOUGED: [f64; 3] = [0.85, 0.05, 0.10];

/// How many states of the design the host counts for one command of the plugin.
const OWN_CHANGES: u64 = 1;

/// A cell of a panel's data.
pub enum Cell {
    Text(String),
    Int(i64),
}

/// What the app offers, so the entries also run in tests.
pub trait Host {
    fn run(&mut self, command: &str, args: Value) -> Result<Value, String>;
    /// Writes into the G-code folder.
    fn save(&mut self, name: &str, bytes: &[u8]) -> Result<(), String>;
    /// The tool folder's CSV file.
    fn read_tools(&mut self) -> Result<Vec<u8>, String>;
    fn write_tools(&mut self, bytes: &[u8]) -> Result<(), String>;
    /// The user's own settings.
    fn load(&mut self, key: &str) -> Option<Value>;
    fn keep(&mut self, key: &str, value: &Value) -> Result<(), String>;
    fn open_form(&mut self, entry: &str, params: Value) -> Result<(), String>;
    /// The CAM browser's rows as text, kept in the design beside the program.
    fn keep_rows(&mut self, rows: &str) -> Result<(), String>;
    fn rows(&mut self) -> String;
    /// Names the design's state.
    fn revision(&mut self) -> String;
    /// A line for the user, in the app's messages.
    fn say(&mut self, warn: bool, text: &str);
    /// How much of a long run is done, from 0 to 1, and what comes now.
    fn progress(&mut self, done: f64, step: &str);
    /// Seconds since 1970, or 0.
    fn now(&mut self) -> u64;
    fn hide(&mut self, panel: &str) -> Result<(), String>;
    /// Sets some of a panel's cells; the others stay.
    fn update(&mut self, panel: &str, cells: Vec<(String, Cell)>) -> Result<(), String>;
    /// Replaces a panel's data; shows the panel when asked to.
    fn panel(&mut self, panel: &str, cells: Vec<(String, Cell)>, show: bool) -> Result<(), String>;
}

fn tools(h: &mut dyn Host) -> Value {
    h.load("tools").filter(Value::is_array).unwrap_or_else(library::starter)
}

fn find_tool(list: &Value, id: &str) -> Option<Value> {
    list.as_array()?.iter().find(|t| t["number"].to_string() == id).cloned()
}

fn read_doc(h: &mut dyn Host) -> Result<Value, String> {
    let doc = h.run("storage.get", json!({}))?["document"].take();
    Ok(if doc["setups"].is_array() { doc } else { json!({"setups": [], "next": 1}) })
}

fn array(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn new_id(doc: &mut Value, letter: char) -> String {
    let n = doc["next"].as_u64().unwrap_or(1);
    doc["next"] = json!(n + 1);
    format!("{letter}{n}")
}

/// The position of a setup, and of the operation when `id` is one.
fn place(doc: &Value, id: &str) -> Option<(usize, Option<usize>)> {
    array(&doc["setups"]).iter().enumerate().find_map(|(i, s)| {
        if s["id"] == id {
            return Some((i, None));
        }
        array(&s["ops"]).iter().position(|o| o["id"] == id).map(|j| (i, Some(j)))
    })
}

/// The setup that a form names, or the last one.
fn pick_setup(doc: &Value, p: &Value) -> Result<usize, String> {
    let list = array(&doc["setups"]);
    let id = text(p, "setup", "");
    let at = if id.is_empty() { list.len().checked_sub(1) } else { list.iter().position(|s| s["id"] == id) };
    at.ok_or_else(|| "Zuerst ein Setup anlegen (Teil, Rohteil und Nullpunkt)".into())
}

fn clock(minutes: f64) -> String {
    let s = (minutes * 60.0).round() as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

/// The CAM browser's rows, one per line: id, indent, name and what it says about it, with tabs between.
fn browser_rows(doc: &Value) -> String {
    let mut out = String::new();
    let mut add = |id: &Value, name: &str, info: Vec<String>, indent: u8| {
        let info = info.into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · ");
        let plain = |t: &str| t.replace(char::is_control, " ");
        out += &format!("{}\t{indent}\t{}\t{}\n", id.as_str().unwrap_or_default(), plain(name), plain(&info));
    };
    for s in array(&doc["setups"]) {
        let sum: f64 = array(&s["ops"]).iter().filter(|o| o["on"] != false).filter_map(|o| o["minutes"].as_f64()).sum();
        add(&s["id"], text(s, "name", "Setup"), vec![clock(sum), text(s, "note", "").into()], 0);
        for o in array(&s["ops"]) {
            let time = o["minutes"].as_f64().map(clock).unwrap_or_default();
            let tool = format!("T{}", o["tool"]["number"]);
            // What needs attention comes first: a narrow panel cuts the end off.
            let info = if o["on"] == false {
                vec!["aus".into(), tool, time]
            } else if let Some(e) = o["error"].as_str() {
                vec![format!("Fehler: {e}"), tool]
            } else if let Some(w) = o["warning"].as_str() {
                vec![format!("(!) {tool}"), time, w.into()]
            } else {
                vec![tool, time]
            };
            add(&o["id"], text(o, "name", ""), info, 1);
        }
    }
    out
}

/// The run of SolidCraft and the number of the design's state in a revision like "3f:42".
fn state(revision: &str) -> Option<(String, u64)> {
    let (run, n) = revision.rsplit_once(':')?;
    Some((run.into(), n.parse().ok()?))
}

fn browser_cells(rows: &str) -> Vec<(String, Cell)> {
    let mut cells = Vec::new();
    for (i, line) in rows.lines().enumerate() {
        let mut part = line.splitn(4, '\t');
        let mut next = || part.next().unwrap_or_default();
        let (id, indent, name, info) = (next(), next(), next(), next());
        let at = format!("/ops/{i}/");
        cells.push((at.clone() + "id", Cell::Text(id.into())));
        cells.push((at.clone() + "indent", Cell::Int((indent == "1").into())));
        cells.push((at.clone() + "name", Cell::Text(name.into())));
        cells.push((at + "info", Cell::Text(info.into())));
    }
    cells
}

/// Brings the CAM browser up to date after a change of the design, as undo is. The host lets the
/// plugin set cells here, but neither clear them nor keep anything. Rows that are gone are emptied:
/// as many as `store` has seen, unless this is the change `store` itself has made.
fn refresh_browser(h: &mut dyn Host, rows: &str, revision: &str) -> Result<(), String> {
    let mut cells = browser_cells(rows);
    if let (Some(seen), Some((run, n))) = (h.load("browser"), state(revision)) {
        let own = n.checked_sub(seen["state"].as_u64().unwrap_or(0));
        if seen["run"] == json!(run) && own.is_none_or(|d| d > OWN_CHANGES) {
            for i in rows.lines().count() as u64..seen["most"].as_u64().unwrap_or(0) {
                // Without an id the host would use the row's number, which is a tool's.
                for (key, v) in [("id", "-"), ("name", ""), ("info", "")] {
                    cells.push((format!("/ops/{i}/{key}"), Cell::Text(v.into())));
                }
            }
        }
    }
    h.update("browser", cells)
}

fn show_tools(h: &mut dyn Host, list: &Value, show: bool) -> Result<(), String> {
    let doc = read_doc(h)?;
    let used = |n: &Value| {
        let ops = array(&doc["setups"]).iter().flat_map(|s| array(&s["ops"]));
        ops.filter(|o| o["tool"]["number"] == *n).map(|o| text(o, "name", "")).collect::<Vec<_>>().join(", ")
    };
    let mut cells = Vec::new();
    for (i, t) in array(list).iter().enumerate() {
        let mut put = |k: &str, v: String| cells.push((format!("/tools/{i}/{k}"), Cell::Text(v)));
        put("id", t["number"].to_string());
        put("number", format!("T{}", t["number"]));
        put("used", used(&t["number"]));
        for k in ["name", "kind"] {
            put(k, text(t, k, "").into());
        }
        for k in ["diameter", "flutes", "flute_length", "rpm", "feed", "plunge", "step_down"] {
            put(k, t[k].as_f64().map(|v| v.to_string()).unwrap_or_default());
        }
    }
    h.panel("tools", cells, show)
}

fn store(h: &mut dyn Host, doc: &Value) -> Result<(), String> {
    h.run("storage.set", json!({"document": doc}))?;
    let rows = browser_rows(doc);
    let before = h.rows().lines().count();
    h.keep_rows(&rows)?;
    h.panel("browser", browser_cells(&rows), true)?;
    if let Some((run, n)) = state(&h.revision()) {
        let seen = h.load("browser").filter(|s| s["run"] == json!(run));
        let most = seen.and_then(|s| s["most"].as_u64()).unwrap_or(0).max(before.max(rows.lines().count()) as u64);
        keep_if_room(h, "browser", &json!({"run": run, "state": n, "most": most}))?;
    }
    // Which operations use a tool may have changed.
    let list = tools(h);
    show_tools(h, &list, false)
}

/// Writes what calculating an operation gave into its row.
fn note(op: &mut Value, done: &Result<Path, String>) {
    let Some(o) = op.as_object_mut() else { return };
    ["error", "warning", "minutes"].iter().for_each(|k| {
        o.remove(*k);
    });
    match done {
        Ok(path) => {
            o.insert("minutes".into(), json!((post::minutes(&path.moves) * 100.0).round() / 100.0));
            let remarks = path.remarks();
            if !remarks.is_empty() {
                o.insert("warning".into(), json!(remarks.join("; ")));
            }
        }
        Err(e) => {
            o.insert("error".into(), json!(e));
        }
    }
}

/// Says each of `list` in the app's messages, and in the status line, which shows the last, that there are more.
fn say_all(h: &mut dyn Host, list: &[String]) {
    // The host takes no more than 64 KiB in one run.
    const MOST: usize = 30;
    list.iter().take(MOST).for_each(|t| h.say(true, t));
    if list.len() > 1 {
        h.say(true, &format!("{} Hinweise, siehe Meldungen", list.len()));
    }
}

/// What a machine always needs, whatever is cut: a new setup starts with the values used last.
const MACHINE: [&str; 8] = ["safe", "change", "change_z", "out1", "out2", "feed_unit", "rpm_min", "rpm_max"];

fn setup_of(h: &mut dyn Host, params: &Value) -> Result<Setup, String> {
    let run: &mut Run = &mut |c: &str, a: Value| h.run(c, a);
    job::read_setup(run, params)
}

fn draw(h: &mut dyn Host, s: &Setup, meshes: Vec<sim::Mesh>) -> Result<(), String> {
    let round = |v: f64| (v * 1000.0).round() / 1000.0;
    for m in meshes.into_iter().filter(|m| !m.triangles.is_empty()) {
        let positions: Vec<f64> = m.points.iter().flat_map(|p| s.frame.unmap(*p)).map(round).collect();
        let triangles: Vec<u32> = m.triangles.iter().flatten().copied().collect();
        let name = format!("Vorschau {}", m.name);
        let mesh = json!({"name": name, "positions": positions, "triangles": triangles, "color": m.color, "fan_diagonals": m.plain.concat()});
        let made = h.run("timeline.add", json!({"feature": {"type": "mesh_import", "name": name, "file": "estlcam-cam", "meshes": [mesh]}}))?;
        if let Some(e) = made["error"].as_str() {
            return Err(format!("Vorschau: {e}"));
        }
    }
    Ok(())
}

fn box_mesh(name: &str, color: [f64; 3], b: [f64; 4], z0: f64, z1: f64) -> sim::Mesh {
    let mut stock = sim::Stock::new(b, 0.0, z1, z0, 1);
    // One cell is square: stretch it onto the box.
    let side = stock.cell;
    stock.nx = 1;
    stock.ny = 1;
    stock.heights = vec![z1];
    let mut m = stock.mesh(name);
    m.color = color;
    m.points.iter_mut().for_each(|p| {
        p[0] = b[0] + (p[0] - b[0]) / side * (b[2] - b[0]);
        p[1] = b[1] + (p[1] - b[1]) / side * (b[3] - b[1]);
    });
    m
}

fn is_preview(h: &mut dyn Host) -> Result<bool, String> {
    Ok(h.run("plugin.preview", json!({}))?["preview"] == true)
}

fn do_setup(h: &mut dyn Host, p: &Value) -> Result<Value, String> {
    let s = setup_of(h, p)?;
    if is_preview(h)? {
        // The stock see-through, and the zero as three bars: X red, Y green, Z blue.
        let l = ((s.size[2] - s.size[0]).min(s.size[3] - s.size[1]) * 0.25).clamp(5.0, 40.0);
        let (z, w) = (s.zero, l * 0.06);
        let axis = |name: &str, color: [f64; 3], k: usize| {
            let (mut lo, mut hi) = ([z[0] - w, z[1] - w, z[2] - w], [z[0] + w, z[1] + w, z[2] + w]);
            hi[k] = z[k] + l;
            lo[k] = z[k];
            box_mesh(name, color, [lo[0], lo[1], hi[0], hi[1]], lo[2], hi[2])
        };
        let axes = vec![axis("X", [0.9, 0.1, 0.1], 0), axis("Y", [0.1, 0.7, 0.1], 1), axis("Z", [0.1, 0.3, 0.95], 2)];
        draw(h, &s, axes)?;
        draw(h, &s, vec![box_mesh("Rohteil", [0.80, 0.62, 0.40], s.stock, s.model.bottom, s.stock_top)])?;
        h.run("appearance.assign", json!({"bodies": ["Vorschau Rohteil"], "color": "#cc9e66", "opacity": 0.25}))?;
        h.run("view.fit", json!({}))?;
        return Ok(json!({"preview": true}));
    }
    let mut doc = read_doc(h)?;
    let id = text(p, "op", "").to_string();
    if !id.is_empty() && !matches!(place(&doc, &id), Some((_, None))) {
        return Err("Dieses Setup gibt es nicht mehr".into());
    }
    let mut params = p.clone();
    if let Some(o) = params.as_object_mut() {
        o.remove("op");
    }
    let taken = |n: &str| array(&doc["setups"]).iter().any(|s| s["name"] == n);
    let free = (1..).map(|n| format!("Setup {n}")).find(|n| !taken(n)).unwrap_or_default();
    let name = Some(text(p, "name", "").trim()).filter(|n| !n.is_empty()).map_or(free, String::from);
    let id = if let Some((i, None)) = place(&doc, &id) {
        doc["setups"][i]["p"] = params;
        if !text(p, "name", "").trim().is_empty() {
            doc["setups"][i]["name"] = json!(name);
        }
        recalculate(h, &mut doc, i)?;
        id
    } else {
        let id = new_id(&mut doc, 's');
        if let Some(list) = doc["setups"].as_array_mut() {
            list.push(json!({"id": id, "name": name, "p": params, "ops": []}));
        }
        id
    };
    if let Some((i, _)) = place(&doc, &id) {
        doc["setups"][i]["note"] = json!(remarks(&s));
    }
    if doc["made"].is_null() {
        doc["made"] = json!(h.now());
    }
    store(h, &doc)?;
    let machine: serde_json::Map<String, Value> = MACHINE.iter().filter(|k| !p[**k].is_null()).map(|k| (k.to_string(), p[*k].clone())).collect();
    if !machine.is_empty() {
        keep_if_room(h, "machine", &Value::Object(machine))?;
    }
    say_all(h, &s.model.issues);
    Ok(json!({"setup": id, "issues": s.model.issues, "chamfers": s.model.chamfers.len(), "features": s.model.features.len()}))
}

fn remarks(s: &Setup) -> String {
    s.model.issues.iter().map(|w| format!("Hinweis: {w}")).collect::<Vec<_>>().join("; ")
}

fn recalculate(h: &mut dyn Host, doc: &mut Value, i: usize) -> Result<Vec<(String, Result<Path, String>)>, String> {
    recalculate_part(h, doc, i, None)
}

/// The same as a share of a long run, `part` from and to: only such an entry may tell how far it is.
fn recalculate_part(h: &mut dyn Host, doc: &mut Value, i: usize, part: Option<(f64, f64)>) -> Result<Vec<(String, Result<Path, String>)>, String> {
    let ops = array(&doc["setups"][i]["ops"]).to_vec();
    let s = match setup_of(h, &doc["setups"][i]["p"]) {
        Ok(s) => s,
        Err(e) => {
            // The other setups still work.
            doc["setups"][i]["note"] = json!(format!("Fehler: {e}"));
            if let Some(l) = doc["setups"][i]["ops"].as_array_mut() {
                l.iter_mut().for_each(|o| note(o, &Err(e.clone())));
            }
            return Ok(vec![]);
        }
    };
    doc["setups"][i]["note"] = json!(remarks(&s));
    let done = job::plan_telling(&s, &ops, &mut |k, name| {
        if let Some((from, to)) = part {
            h.progress(from + (to - from) * k, name);
        }
    });
    for (id, d) in &done {
        if let Some((_, Some(j))) = place(doc, id) {
            note(&mut doc["setups"][i]["ops"][j], d);
        }
    }
    Ok(done)
}

/// The largest tool of the library that leaves nothing standing, or the one that leaves least.
fn best_tool(s: &Setup, op: &Value, types: &[&str], library: &Value, start: &job::Start) -> Result<Value, String> {
    // A twist drill wanders off where a hole is only marked.
    let types = if text(&op["p"], "mode", "") == "Zentrieren" { &[SPOT, V, DRILL] } else { types };
    let mut fits: Vec<&Value> = array(library).iter().filter(|t| types.contains(&text(t, "kind", ""))).collect();
    // The operation's own type before its stand-ins, large before small.
    let rank = |t: &Value| types.iter().position(|k| *k == text(t, "kind", ""));
    let size = |t: &Value| t["diameter"].as_f64().unwrap_or(0.0);
    fits.sort_by(|a, b| rank(a).cmp(&rank(b)).then(size(b).total_cmp(&size(a))));
    let mut fallback: Option<(f64, usize, Value)> = None;
    let mut why = String::from("In der Werkzeugbibliothek fehlt ein passendes Werkzeug");
    for t in fits {
        let mut trial = op.clone();
        trial["tool"] = t.clone();
        match job::plan(s, &trial, start) {
            Ok(path) if path.warnings.is_empty() => return Ok(t.clone()),
            Ok(path) => {
                // A little less is not worth a smaller cutter.
                if fallback.as_ref().is_none_or(|f| path.left < 0.9 * f.0 || path.left <= f.0 && path.warnings.len() < f.1) {
                    fallback = Some((path.left, path.warnings.len(), t.clone()));
                }
            }
            Err(e) => why = format!("Kein Werkzeug der Bibliothek passt. Zuletzt {}: {e}", library::title(t)),
        }
    }
    fallback.map(|f| f.2).ok_or(why)
}

fn do_operation(h: &mut dyn Host, kind: &str, title: &str, types: &[&str], p: &Value) -> Result<Value, String> {
    let mut doc = read_doc(h)?;
    let old = match text(p, "op", "") {
        "" => None,
        id => Some(place(&doc, id).and_then(|(i, j)| Some((i, j?))).filter(|(i, j)| doc["setups"][*i]["ops"][*j]["kind"] == kind).ok_or("Diese Operation gibt es nicht mehr")?),
    };
    let i = match old {
        Some((i, _)) => i,
        None => pick_setup(&doc, p)?,
    };
    let library = tools(h);
    let wanted = match text(p, "tool", "auto") {
        "" => "auto",
        t => t,
    };
    // The design's own copy stands in for a tool the library does not have.
    let copy = old.map(|(i, j)| doc["setups"][i]["ops"][j]["tool"].clone()).filter(|t| t["number"].to_string() == wanted);
    let tool = if wanted == "auto" { None } else { Some(find_tool(&library, wanted).or(copy).ok_or_else(|| format!("Werkzeug T{wanted} ist nicht in der Bibliothek"))?) };
    let mut params = p.clone();
    if let Some(o) = params.as_object_mut() {
        ["op", "setup"].iter().for_each(|k| {
            o.remove(*k);
        });
        o.insert("tool".into(), json!(wanted));
    }
    let name = text(p, "name", "").trim();
    let name = if name.is_empty() { title } else { name };
    let mut op = json!({"id": "", "kind": kind, "name": name, "on": true, "p": params, "tool": tool});
    let s = setup_of(h, &doc["setups"][i]["p"])?;
    let before = old.map_or(usize::MAX, |(_, j)| j);
    let ops = array(&doc["setups"][i]["ops"]);
    let start = job::start(&s, &ops[..before.min(ops.len())], &op);
    if op["tool"].is_null() {
        op["tool"] = best_tool(&s, &op, types, &library, &start)?;
    }
    let path = job::plan(&s, &op, &start)?;
    let minutes = post::minutes(&path.moves);
    if is_preview(h)? {
        let (meshes, reduced) = sim::paths(&path.moves, (path.tool.diameter * 0.1).clamp(0.2, 0.6), MAX_BARS);
        draw(h, &s, meshes)?;
        h.run("view.fit", json!({}))?;
        return Ok(json!({"preview": true, "reduced": reduced, "warnings": path.remarks()}));
    }
    let warnings = path.remarks();
    let op_tool = path.tool.number;
    note(&mut op, &Ok(path));
    let id = if let Some((i, j)) = old {
        op["id"] = doc["setups"][i]["ops"][j]["id"].clone();
        op["on"] = doc["setups"][i]["ops"][j]["on"].clone();
        doc["setups"][i]["ops"][j] = op.clone();
        op["id"].clone()
    } else {
        op["id"] = json!(new_id(&mut doc, 'o'));
        let id = op["id"].clone();
        if let Some(list) = doc["setups"][i]["ops"].as_array_mut() {
            list.push(op);
        }
        id
    };
    // Later ones may start from what this one leaves.
    if array(&doc["setups"][i]["ops"]).iter().skip(before.saturating_add(1)).any(|o| job::uses_stock(&s, o)) {
        recalculate(h, &mut doc, i)?;
    }
    store(h, &doc)?;
    say_all(h, &warnings);
    Ok(json!({"operation": id, "tool": op_tool, "minutes": (minutes * 100.0).round() / 100.0, "warnings": warnings}))
}

/// Gives operations another tool. All or none: one that cannot be cut that way changes nothing.
fn do_assign(h: &mut dyn Host, p: &Value) -> Result<Value, String> {
    let mut doc = read_doc(h)?;
    let target = text(p, "which", "").to_string();
    let rows: Vec<&str> = if target == "rows" { text(p, "rows", "").split(',').collect() } else { vec![&target] };
    let from = target.strip_prefix("tool:");
    let wanted = text(p, "tool", "auto");
    let library = tools(h);
    let tool = if wanted == "auto" { None } else { Some(find_tool(&library, wanted).ok_or_else(|| format!("Werkzeug T{wanted} ist nicht in der Bibliothek"))?) };
    let mut changed: Vec<Value> = Vec::new();
    for i in 0..array(&doc["setups"]).len() {
        let ops = array(&doc["setups"][i]["ops"]).to_vec();
        let whole = rows.iter().any(|r| doc["setups"][i]["id"] == **r);
        let hit = |o: &Value| match from {
            Some(n) => o["tool"]["number"].to_string() == n,
            None => target == "all" || whole || rows.iter().any(|r| o["id"] == **r),
        };
        if !ops.iter().any(hit) {
            continue;
        }
        let s = setup_of(h, &doc["setups"][i]["p"])?;
        for (j, o) in ops.iter().enumerate().filter(|(_, o)| hit(o)) {
            let kind = KINDS.iter().find(|k| o["kind"] == k.0).ok_or("Unbekannte Operation")?;
            let name = text(o, "name", "");
            // With the tools that earlier ones just got.
            let start = job::start(&s, &array(&doc["setups"][i]["ops"])[..j], o);
            let mut op = o.clone();
            op["tool"] = match &tool {
                Some(t) => t.clone(),
                None => best_tool(&s, o, kind.2, &library, &start).map_err(|e| format!("\"{name}\": {e}"))?,
            };
            op["p"]["tool"] = json!(wanted);
            let path = job::plan(&s, &op, &start).map_err(|e| format!("\"{name}\" mit {}: {e}. Es wurde nichts geändert", library::title(&op["tool"])))?;
            changed.push(json!({"operation": o["id"], "tool": path.tool.number, "warnings": path.remarks()}));
            note(&mut op, &Ok(path));
            doc["setups"][i]["ops"][j] = op;
        }
        if array(&doc["setups"][i]["ops"]).iter().any(|o| job::uses_stock(&s, o)) {
            recalculate(h, &mut doc, i)?;
        }
    }
    if changed.is_empty() {
        return Err("Keine Operation gewählt".into());
    }
    if !is_preview(h)? {
        store(h, &doc)?;
    }
    Ok(json!({"changed": changed}))
}

/// The operations that could not be calculated.
fn broken(doc: &Value) -> Vec<String> {
    let ops = array(&doc["setups"]).iter().flat_map(|s| array(&s["ops"])).filter(|o| o["on"] != false);
    ops.filter_map(|o| Some(format!("{}: {}", text(o, "name", ""), o["error"].as_str()?))).collect()
}

/// The row a panel's button works on; scripts may name it as `row` too.
fn row(p: &Value) -> Result<String, String> {
    let r = text(p, "row", "").split(',').next().unwrap_or_default().to_string();
    if r.is_empty() { Err("Zuerst eine Zeile in der Liste anklicken".into()) } else { Ok(r) }
}

fn do_browser(h: &mut dyn Host, action: &str, p: &Value) -> Result<Value, String> {
    let mut doc = read_doc(h)?;
    if action == "recalc" {
        // Take over changed tools, then calculate everything.
        let library = tools(h);
        let (mut swapped, mut missing) = (Vec::new(), Vec::new());
        let count = array(&doc["setups"]).len();
        for i in 0..count {
            let mut other = Vec::new();
            for j in 0..array(&doc["setups"][i]["ops"]).len() {
                let old = doc["setups"][i]["ops"][j]["tool"].clone();
                if let Some(t) = find_tool(&library, &old["number"].to_string()) {
                    if old["kind"] != t["kind"] || old["diameter"].as_f64() != t["diameter"].as_f64() {
                        other.push((j, format!("T{} war {}, jetzt {}", t["number"], text(&old, "name", "?"), text(&t, "name", "?"))));
                    }
                    doc["setups"][i]["ops"][j]["tool"] = t;
                } else {
                    missing.push(format!("{}: T{}", text(&doc["setups"][i]["ops"][j], "name", ""), old["number"]));
                }
            }
            recalculate_part(h, &mut doc, i, Some((i as f64 / count as f64, (i + 1) as f64 / count as f64)))?;
            for (j, w) in other {
                let op = &mut doc["setups"][i]["ops"][j];
                op["warning"] = json!([w.as_str(), text(op, "warning", "")].iter().filter(|t| !t.is_empty()).copied().collect::<Vec<_>>().join("; "));
                swapped.push(w);
            }
        }
        store(h, &doc)?;
        let mut said = swapped.clone();
        if !missing.is_empty() {
            said.push(format!("Nicht mehr in der Bibliothek, es gilt die Kopie im Entwurf: {}", missing.join(", ")));
        }
        said.extend(broken(&doc));
        say_all(h, &said);
        return Ok(json!({"recalculated": true, "tools": swapped, "missing_tools": missing}));
    }
    row(p)?;
    // The host keeps rows picked that are gone.
    let several: Vec<String> = text(p, "row", "").split(',').filter(|r| place(&doc, r).is_some()).map(String::from).collect();
    let id = several.first().ok_or("Diese Zeile gibt es nicht mehr")?.clone();
    if several.len() > 1 && (action == "delete" || action == "toggle") {
        for id in &several {
            // An operation may have gone with its setup.
            let Some((i, j)) = place(&doc, id) else { continue };
            match (action, j) {
                ("delete", Some(j)) => drop(doc["setups"][i]["ops"].as_array_mut().map(|l| l.remove(j))),
                ("delete", None) => drop(doc["setups"].as_array_mut().map(|l| l.remove(i))),
                (_, Some(j)) => doc["setups"][i]["ops"][j]["on"] = json!(doc["setups"][i]["ops"][j]["on"] == false),
                _ => {}
            }
        }
        for i in 0..array(&doc["setups"]).len() {
            recalculate(h, &mut doc, i)?;
        }
        store(h, &doc)?;
        return Ok(json!({"done": action}));
    }
    if several.len() > 1 {
        return Err("Bitte nur eine Zeile wählen".into());
    }
    let (i, j) = place(&doc, &id).ok_or("Diese Zeile gibt es nicht mehr")?;
    if action == "edit" {
        let item = match j {
            Some(j) => &doc["setups"][i]["ops"][j],
            None => &doc["setups"][i],
        };
        let mut params = item["p"].clone();
        params["op"] = json!(id);
        params["name"] = item["name"].clone();
        if !params["finish"].is_null() {
            // From the first version, where it was a switch.
            params["work"] = json!(job::work(&params));
            params.as_object_mut().map(|o| o.remove("finish"));
        }
        let entry = item["kind"].as_str().unwrap_or("setup").to_string();
        h.open_form(&entry, params)?;
        return Ok(json!({"edit": id}));
    }
    let fresh = new_id(&mut doc, if j.is_some() { 'o' } else { 's' });
    let mut inner = Vec::new();
    if j.is_none() && action == "copy" {
        inner = (0..array(&doc["setups"][i]["ops"]).len()).map(|_| new_id(&mut doc, 'o')).collect();
    }
    let list = match j {
        Some(_) => doc["setups"][i]["ops"].as_array_mut(),
        None => doc["setups"].as_array_mut(),
    };
    let (list, at) = (list.ok_or("Die gespeicherten Daten sind beschädigt")?, j.unwrap_or(i));
    match action {
        "delete" => {
            list.remove(at);
        }
        "copy" => {
            let mut twin = list[at].clone();
            twin["id"] = json!(fresh);
            twin["name"] = json!(format!("{} Kopie", text(&list[at], "name", "")));
            for (k, id) in inner.iter().enumerate() {
                twin["ops"][k]["id"] = json!(id);
            }
            list.insert(at + 1, twin);
        }
        "up" if at > 0 => list.swap(at, at - 1),
        "down" if at + 1 < list.len() => list.swap(at, at + 1),
        "toggle" if j.is_some() => list[at]["on"] = json!(list[at]["on"] == false),
        "toggle" => return Err("Nur Operationen lassen sich unterdrücken".into()),
        _ => {}
    }
    // The order and what is faced before it change what an operation starts from.
    if j.is_some() {
        recalculate(h, &mut doc, i)?;
    }
    store(h, &doc)?;
    Ok(json!({"done": action}))
}

/// A number that neither the library nor an operation of this design has.
fn free_number(doc: &Value, list: &Value) -> u64 {
    let used = array(&doc["setups"]).iter().flat_map(|s| array(&s["ops"])).map(|o| &o["tool"]);
    let taken: Vec<f64> = array(list).iter().chain(used).filter_map(|t| t["number"].as_f64()).collect();
    (1..).find(|n| !taken.contains(&(*n as f64))).unwrap_or(1)
}

fn keep_tools(h: &mut dyn Host, list: &mut Value) -> Result<(), String> {
    if let Some(l) = list.as_array_mut() {
        l.sort_by_key(|t| t["number"].as_u64());
    }
    if is_preview(h)? {
        return Ok(());
    }
    library::compact(list);
    let before = h.load("tools").map_or(0, |t| t.to_string().len());
    let long = list.to_string().len();
    // One that an earlier version let grow longer may at least become shorter.
    if long + OTHER_SETTINGS > SETTINGS && long >= before {
        return Err("Die Bibliothek ist voll (Platz für etwa 100 Werkzeuge). Es wurde nichts geändert".into());
    }
    h.keep("tools", list)
}

fn do_tools(h: &mut dyn Host, action: &str, p: &Value) -> Result<Value, String> {
    let mut list = tools(h);
    let doc = read_doc(h)?;
    match action {
        "tool-new" => h.open_form("tool", json!({"number": free_number(&doc, &list)}))?,
        "catalog-open" => h.open_form("catalog", json!({}))?,
        "tool-data-open" => {
            let id = row(p)?;
            h.open_form("tool-data", json!({"tool": id, "material": "Weichholz"}))?;
        }
        "tool-edit" => {
            let id = row(p)?;
            let mut t = find_tool(&list, &id).ok_or("Dieses Werkzeug gibt es nicht mehr")?;
            if let Some(o) = t.as_object_mut() {
                o.remove("presets");
            }
            t["old"] = json!(id);
            h.open_form("tool", t)?;
        }
        "tool-delete" => {
            let id = row(p)?;
            if let Some(l) = list.as_array_mut() {
                l.retain(|t| t["number"].to_string() != id);
            }
            keep_tools(h, &mut list)?;
        }
        "tool" => {
            let mut t = p.clone();
            let old = text(p, "old", "").to_string();
            // Cutting data for materials are edited in their own form.
            let before = find_tool(&list, &old);
            if let Some(o) = t.as_object_mut() {
                o.remove("old");
            }
            if let (Some(b), true) = (&before, t["presets"].is_null()) {
                let same = b["kind"] == t["kind"] && ["diameter", "flutes"].iter().all(|k| b[*k].as_f64() == t[*k].as_f64());
                t["presets"] = if same { b["presets"].clone() } else { library::presets(&t) };
            }
            let made = library::read(&t)?;
            for (k, v) in [("rpm", 18000.0), ("feed", 1000.0), ("plunge", 200.0), ("step_down", 1.0), ("step_over", 40.0)] {
                t[k] = json!(number(p, k, v, 0.001, 100000.0)?);
            }
            t["number"] = json!(made.number);
            t["name"] = json!(made.name);
            t["diameter"] = json!(made.diameter);
            let id = made.number.to_string();
            let l = list.as_array_mut().ok_or("Die Werkzeugbibliothek ist beschädigt")?;
            if old != id && l.iter().any(|t| t["number"].to_string() == id) {
                return Err(format!("Die Nummer T{id} ist schon vergeben"));
            }
            match l.iter_mut().find(|t| t["number"].to_string() == old) {
                Some(slot) => *slot = t,
                None => l.push(t),
            }
            keep_tools(h, &mut list)?;
        }
        "tool-copy" => {
            let id = row(p)?;
            let mut t = find_tool(&list, &id).ok_or("Dieses Werkzeug gibt es nicht mehr")?;
            t["number"] = json!(free_number(&doc, &list));
            t["name"] = json!(format!("{} Kopie", text(&t, "name", "")));
            if let Some(l) = list.as_array_mut() {
                l.push(t);
            }
            keep_tools(h, &mut list)?;
        }
        "catalog" => {
            let kind = text(p, "kind", END);
            let wanted = text(p, "size", "Alle");
            let mut added = 0;
            for mut t in library::catalogue(kind) {
                let known = array(&list).iter().any(|o| o["name"] == t["name"]);
                if (wanted == "Alle" || t["name"] == wanted) && !known {
                    t["number"] = json!(free_number(&doc, &list));
                    if let Some(l) = list.as_array_mut() {
                        l.push(t);
                    }
                    added += 1;
                }
            }
            if added == 0 {
                return Err("Diese Werkzeuge sind schon in der Bibliothek".into());
            }
            keep_tools(h, &mut list)?;
        }
        "tool-data" => {
            {
                let (id, material) = (text(p, "tool", ""), text(p, "material", ""));
                if !library::is_material(material) {
                    return Err(format!("Unbekanntes Material {material}"));
                }
                let slot = list.as_array_mut().and_then(|l| l.iter_mut().find(|t| t["number"].to_string() == id)).ok_or("Dieses Werkzeug gibt es nicht mehr")?;
                let mut v = Vec::new();
                for (k, max) in [("rpm", 100000.0), ("feed", 50000.0), ("plunge", 50000.0), ("step_down", 200.0), ("step_over", 90.0)] {
                    let old = library::value(slot, material, k).unwrap_or(1.0);
                    v.push(number(p, k, old, 0.001, max)?);
                }
                if !slot["presets"].is_object() {
                    slot["presets"] = json!({});
                }
                slot["presets"][material] = json!(v);
                keep_tools(h, &mut list)?;
            }
        }
        "tool-export" => h.write_tools(library::to_csv(&list).as_bytes())?,
        "tool-import" => {
            let data = h.read_tools().map_err(|e| format!("werkzeuge.csv ließ sich nicht aus dem Werkzeugordner lesen: {e}"))?;
            let data = String::from_utf8(data).map_err(|_| "Die Datei muss als CSV UTF-8 gespeichert sein")?;
            let fresh = library::from_csv(&data)?;
            // A tool with the same number is replaced, the others stay.
            if let Some(l) = list.as_array_mut() {
                l.retain(|t| !fresh.iter().any(|f| f["number"].as_f64() == t["number"].as_f64()));
                l.extend(fresh);
            }
            keep_tools(h, &mut list)?;
        }
        _ => {}
    }
    show_tools(h, &list, true)?;
    Ok(json!({"tools": array(&list).len()}))
}

/// The raw sheet in cells small enough to see what a small cutter does on a large one too.
fn fine_stock(s: &Setup) -> sim::Stock {
    let cells = ((s.stock[2] - s.stock[0]).max(s.stock[3] - s.stock[1]) / 0.8).clamp(400.0, 1000.0) as usize;
    sim::Stock::new(s.stock, 0.0, s.stock_top, s.model.bottom, cells)
}

fn do_simulate(h: &mut dyn Host, p: &Value) -> Result<Value, String> {
    let doc = read_doc(h)?;
    let at = &doc["setups"][pick_setup(&doc, p)?];
    let s = setup_of(h, &at["p"])?;
    let mut paths = Vec::new();
    for (_, d) in job::plan_all(&s, array(&at["ops"])) {
        paths.push(d?);
    }
    if paths.is_empty() {
        return Err("Das Setup hat keine aktive Operation".into());
    }
    let total: f64 = paths.iter().map(|q| post::minutes(&q.moves)).sum();
    // Up to a share of the running time.
    let share = number(p, "progress", 100.0, 0.0, 100.0)?;
    let mut left = total * share / 100.0;
    let whole = !is_preview(h)? && share >= 100.0;
    let mut stock = if whole { fine_stock(&s) } else { sim::Stock::new(s.stock, 0.0, s.stock_top, s.model.bottom, 240) };
    let (mut hits, mut tool, mut now) = (Vec::new(), None, String::new());
    for q in &paths {
        let mut n = 0;
        let mut from: Option<crate::cam::Move> = None;
        for m in &q.moves {
            let took = match from {
                Some(f) => post::minutes(&[crate::cam::Move::Rapid(f.to()), *m]),
                None => 0.0,
            };
            if took > left + 1e-9 {
                break;
            }
            left -= took;
            from = Some(*m);
            n += 1;
        }
        if let Err(e) = stock.cut(&q.tool, &q.moves[..n]) {
            hits.push(format!("{}: {e}", q.name));
        }
        if let Some(m) = from {
            tool = Some((&q.tool, m.to()));
            now = q.name.clone();
        }
        if n < q.moves.len() {
            break;
        }
    }
    // What stands above the part, and what is missing from it, away from walls.
    let (mut over, mut under, mut most) = (0.0, 0.0, 0.0_f64);
    // Freed corners go into the walls on purpose.
    let freed: Vec<_> = paths.iter().flat_map(|q| q.freed.iter().map(|k| (k.at, k.end, q.tool.diameter / 2.0 + stock.cell))).collect();
    // The cells where something stands on the part, and those cut into it.
    // Only for the picture, which is much coarser.
    let drawn = is_preview(h)?;
    let mut marks = [(); 2].map(|_| vec![None; if drawn { stock.heights.len() } else { 0 }]);
    for j in 0..stock.ny {
        for i in 0..stock.nx {
            let c = stock.center(i, j);
            let part = |dx: f64, dy: f64| s.part.height([c[0] + dx, c[1] + dy], 1e-3, crate::drop::Shape::Flat, s.model.bottom);
            // Cutting through goes a little below the part.
            let left = stock.heights[j * stock.nx + i].max(s.model.bottom);
            let (d, e) = (left - part(0.0, 0.0), stock.cell);
            let lowest = [(e, 0.0), (-e, 0.0), (0.0, e), (0.0, -e)].iter().map(|o| part(o.0, o.1)).fold(part(0.0, 0.0), f64::min);
            if left < lowest - 0.05 && !freed.iter().any(|k| crate::geom::point_seg(c, k.0, k.1) < k.2) {
                under += e * e;
                most = most.max(lowest - left);
                // Where it should be: there may be nothing left of the part.
                if drawn {
                    marks[1][j * stock.nx + i] = Some(part(0.0, 0.0));
                }
            } else if d > 0.1 && part(0.0, 0.0) > s.model.bottom + 0.01 {
                // Beside the part and in its cut-outs it is only waste.
                over += d * stock.cell * stock.cell;
                if drawn {
                    marks[0][j * stock.nx + i] = Some(left);
                }
            }
        }
    }
    if drawn && share >= 100.0 {
        // A cut-out that nothing cuts is no waste.
        for f in review::forgotten(&s, &paths) {
            let b = f.contour.bbox();
            for (k, c) in stock.cells([b[0], b[1]], [b[2], b[3]]) {
                if stock.heights[k] > f.to + 0.1 && f.contour.contains(c) {
                    marks[0][k] = Some(stock.heights[k]);
                }
            }
        }
    }
    let by_tool = text(p, "show", "Werkstück") == "Fräsbahnen nach Werkzeug";
    if is_preview(h)? && by_tool {
        // One colour per tool, in the order they are used.
        let mut seen: Vec<u32> = Vec::new();
        let mut meshes = Vec::new();
        for q in &paths {
            let at = seen.iter().position(|n| *n == q.tool.number).unwrap_or_else(|| {
                seen.push(q.tool.number);
                seen.len() - 1
            });
            let cuts = sim::paths(&q.moves, (q.tool.diameter * 0.1).clamp(0.2, 0.6), (2 * MAX_BARS / paths.len().max(1)).max(3000)).0;
            for mut m in cuts.into_iter().filter(|m| !m.name.starts_with("Eilgang")) {
                m.color = COLORS[at % COLORS.len()];
                m.name = format!("T{} {} {}", q.tool.number, q.name, m.name);
                meshes.push(m);
            }
        }
        draw(h, &s, meshes)?;
        h.run("view.fit", json!({}))?;
    } else if is_preview(h)? {
        let mut meshes = vec![stock.picture("Werkstueck")];
        if share >= 100.0 {
            for (name, color, marked) in [("Steht noch", LEFT, &marks[0]), ("Zu tief", GOUGED, &marks[1])] {
                meshes.push(stock.skin(name, color, marked));
            }
        }
        if let Some((t, tip)) = tool {
            meshes.push(sim::tool_mesh(t, tip, (4.0 * t.diameter).max(s.stock_top - s.model.bottom + 5.0)));
        }
        if text(p, "place", "Neben dem Teil") == "Neben dem Teil" {
            let aside = s.stock[2] - s.stock[0] + 10.0;
            meshes.iter_mut().flat_map(|m| &mut m.points).for_each(|q| q[0] += aside);
        }
        draw(h, &s, meshes)?;
        h.run("view.fit", json!({}))?;
    }
    let mut found: Vec<String> = hits.clone();
    if most > 0.0 {
        found.push(format!("An {under:.0} mm² schneidet das Programm ins Teil, bis {most:.2} mm tief"));
    }
    if whole {
        found.extend(review::unfinished(&s, &paths, &stock));
        if over >= 1.0 {
            h.say(false, &format!("Simulation: Auf dem Teil stehen noch {over:.0} mm³, zum Beispiel in Innenecken oder als Aufmaß. In der Vorschau sind sie orange"));
        } else if found.is_empty() {
            h.say(false, "Simulation: Es bleibt nichts stehen, und nichts wird zu tief gefräst");
        }
    }
    if !is_preview(h)? {
        say_all(h, &found);
    }
    Ok(json!({
        "found": found,
        "minutes": (total * 100.0).round() / 100.0,
        "operation": now,
        "rapid_collisions": hits,
        "cells_below_part_mm2": (under * 10.0_f64).round() / 10.0,
        "deepest_below_part_mm": (most * 100.0).round() / 100.0,
        "standing_above_part_mm3": over.round(),
    }))
}

/// A file name without folders or characters a system refuses.
fn file_stem(wanted: &str) -> Result<String, String> {
    let stem = wanted.trim();
    let stem = stem.strip_suffix(".nc").or_else(|| stem.strip_suffix(".NC")).unwrap_or(stem);
    let clean: String = stem.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '_' } else { c }).collect();
    let clean = clean.trim().trim_matches('.').trim();
    if clean.is_empty() || clean.len() > 120 {
        return Err("Der Dateiname ist leer oder zu lang".into());
    }
    Ok(clean.into())
}

/// Cuts moves into parts of at most `room`, then `MAX_MOVES`. Between two parts the tool lifts
/// out and comes back down the way it came.
fn split(moves: &[Move], room: usize, safe: f64, plunge: f64) -> Vec<Vec<Move>> {
    // Lifting and coming back takes four more.
    let room = if room < 200 || moves.len() <= room { MAX_MOVES } else { room } - 4;
    let (mut out, mut rest, mut size) = (Vec::new(), moves, room);
    let mut back: Vec<Move> = Vec::new();
    while rest.len() > size {
        let (part, after) = rest.split_at(size);
        let [x, y, z] = part[size - 1].to();
        let mut part = [back, part.to_vec()].concat();
        part.push(Move::Rapid([x, y, safe]));
        out.push(part);
        let near = (z + 1.0).min(safe);
        back = vec![Move::Rapid([x, y, safe]), Move::Rapid([x, y, near]), Move::Line([x, y, z], plunge)];
        (rest, size) = (after, MAX_MOVES - 4);
    }
    out.push([back, rest.to_vec()].concat());
    out
}

/// Slower than what most routers can turn, in rpm.
const SLOW: u32 = 8000;

/// A time in seconds since 1970 as people write it, or nothing without a clock.
fn date(now: u64) -> Option<String> {
    if now == 0 {
        return None;
    }
    let (days, rest) = ((now / 86400) as i64, now % 86400);
    // Years that begin in March, so the leap day comes last.
    let z = days + 719_468;
    let (era, day) = (z / 146_097, z % 146_097);
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let of_year = day - (365 * year + year / 4 - year / 100);
    let m = (5 * of_year + 2) / 153;
    let (d, month) = (of_year - (153 * m + 2) / 5 + 1, if m < 10 { m + 3 } else { m - 9 });
    let year = year + era * 400 + i64::from(month <= 2);
    Some(format!("{d:02}.{month:02}.{year} {:02}:{:02} UTC", rest / 3600, rest / 60 % 60))
}

/// The host's limit for all of a plugin's user settings together, less a little to be safe.
const SETTINGS: usize = 65_536 - 100;
/// What the settings other than the tools may need of it.
const OTHER_SETTINGS: usize = Ledger::MOST + 600;

/// Keeps a user setting if there is room for it. The host would end the run and take everything
/// back, the written program too, when all of them together become too long.
fn keep_if_room(h: &mut dyn Host, key: &str, value: &Value) -> Result<bool, String> {
    let others: usize = ["tools", "browser", "machine", "files"].iter().filter(|k| **k != key).filter_map(|k| Some(k.len() + 4 + h.load(k)?.to_string().len())).sum();
    let fits = others + key.len() + 4 + value.to_string().len() <= SETTINGS;
    if fits {
        h.keep(key, value)?;
    }
    Ok(fits)
}

/// A program that was written: its name, whose it is, and its files.
struct Written {
    stem: String,
    owner: String,
    /// The design's name.
    words: String,
    run: u64,
    /// What follows the name in each file's name.
    ends: Vec<String>,
}

/// Which design and setup wrote each program last. The plugin may only write to the folder and not
/// look, so it remembers this in the user's settings.
struct Ledger {
    /// The latest at the end.
    rows: Vec<Written>,
    /// The first is for new rows. The others count as this design and setup too.
    owners: Vec<String>,
    words: String,
}

/// Some systems do not tell large letters from small ones.
fn same_file(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

impl Ledger {
    /// Room in the settings, which the tools need most of.
    const MOST: usize = 9000;

    fn open(h: &mut dyn Host, places: [&str; 2], design: &str, setup: &str) -> Ledger {
        let list = h.load("files").unwrap_or(Value::Null);
        let word = |v: &Value| v.as_str().unwrap_or_default().to_string();
        let row = |r: &Value| Written { stem: word(&r[0]), owner: word(&r[1]), words: word(&r[2]), run: r[3].as_u64().unwrap_or(0), ends: array(&r[4]).iter().map(word).collect() };
        // A short mark instead of the design's whole path.
        let mark = |place: &str| place.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |k, b| (k ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)) >> 16;
        let owners = places.iter().filter(|p| !p.is_empty()).map(|p| format!("{:012x}/{setup}", mark(p))).collect();
        Ledger { rows: array(&list).iter().map(row).collect(), owners, words: crate::clipped(design, 30).into() }
    }
    fn is_own(&self, r: &Written) -> bool {
        self.owners.contains(&r.owner)
    }
    /// The highest number of an output of this setup.
    fn last_run(&self) -> u64 {
        self.rows.iter().filter(|r| self.is_own(r)).map(|r| r.run).max().unwrap_or(0)
    }
    /// Another design, or another setup of this one, that wrote a file of this name.
    fn foreign(&self, file: &str) -> Option<String> {
        let r = self.rows.iter().find(|r| !self.is_own(r) && r.ends.iter().any(|e| same_file(&format!("{}{e}", r.stem), file)))?;
        let design = |o: &str| o.split('/').next().unwrap_or_default().to_string();
        Some(if self.owners.iter().any(|o| design(o) == design(&r.owner)) { "einem anderen Setup dieses Entwurfs".into() } else { format!("einem anderen Entwurf (\"{}\")", r.words) })
    }
    /// The same for a program of this name, whatever its files are called.
    fn foreign_program(&self, stem: &str) -> Option<String> {
        let r = self.rows.iter().find(|r| !self.is_own(r) && same_file(&r.stem, stem))?;
        self.foreign(&format!("{}{}", r.stem, r.ends.first()?))
    }
    /// Files of the programs of this name that are not written now.
    fn left_over(&self, stem: &str, written: &[String]) -> Vec<String> {
        let files = self.rows.iter().filter(|r| same_file(&r.stem, stem)).flat_map(|r| r.ends.iter().map(|e| format!("{}{e}", r.stem)));
        files.filter(|f| !written.iter().any(|w| same_file(w, f))).collect()
    }
    /// Notes a program in place of all others of its name, and says whether there was room.
    fn keep(mut self, h: &mut dyn Host, stem: &str, run: u64, written: &[String]) -> Result<bool, String> {
        self.rows.retain(|r| !same_file(&r.stem, stem));
        for r in &mut self.rows {
            r.ends.retain(|e| !written.iter().any(|w| same_file(w, &format!("{}{e}", r.stem))));
        }
        let ends = written.iter().filter_map(|f| Some(f.strip_prefix(stem)?.to_string())).collect();
        self.rows.push(Written { stem: stem.into(), owner: self.owners[0].clone(), words: self.words.clone(), run, ends });
        self.rows.retain(|r| !r.ends.is_empty());
        while !self.rows.is_empty() {
            let list: Value = self.rows.iter().map(|r| json!([r.stem, r.owner, r.words, r.run, r.ends])).collect();
            if list.to_string().len() <= Ledger::MOST && keep_if_room(h, "files", &list)? {
                return Ok(true);
            }
            self.rows.remove(0);
        }
        Ok(false)
    }
}

fn do_post(h: &mut dyn Host, p: &Value) -> Result<Value, String> {
    let mut doc = read_doc(h)?;
    let i = pick_setup(&doc, p)?;
    let at = doc["setups"][i].clone();
    let s = setup_of(h, &at["p"])?;
    // Planning takes nearly all of the time.
    let done = job::plan_telling(&s, array(&at["ops"]), &mut |k, name| h.progress(0.8 * k, name));
    if done.is_empty() {
        return Err("Das Setup hat keine aktive Operation".into());
    }
    for (id, d) in &done {
        if let Some((_, Some(j))) = place(&doc, id) {
            note(&mut doc["setups"][i]["ops"][j], d);
        }
    }
    let mut paths = Vec::new();
    for (id, d) in done {
        let name = place(&doc, &id).and_then(|(i, j)| Some(format!("{}. \"{}\"", j? + 1, text(&doc["setups"][i]["ops"][j?], "name", "")))).unwrap_or(id);
        paths.push(d.map_err(|e| format!("Operation {name}: {e}. Es wurde kein G-Code geschrieben"))?);
    }
    // Each operation has its own copy of its tool. One number for two tools would leave out a change.
    let library = tools(h);
    for (k, q) in paths.iter().enumerate() {
        if let Some(o) = paths[..k].iter().find(|o| o.tool.number == q.tool.number && !o.tool.same_as(&q.tool)) {
            if find_tool(&library, &q.tool.number.to_string()).is_none() {
                return Err(format!(
                    "T{} steht in \"{}\" und \"{}\" für zwei verschiedene Werkzeuge und fehlt in der Bibliothek. Mit \"Werkzeug zuordnen\" ein anderes wählen. Es wurde kein G-Code geschrieben",
                    q.tool.number, o.name, q.name
                ));
            }
            return Err(format!(
                "T{} ist in \"{}\" und \"{}\" nicht dasselbe Werkzeug, weil es in der Bibliothek geändert wurde. Im CAM-Browser \"Neu berechnen\" drücken. Es wurde kein G-Code geschrieben",
                q.tool.number, o.name, q.name
            ));
        }
    }
    h.progress(0.8, "Eilgänge und Restmaterial prüfen");
    let mut stock = fine_stock(&s);
    let mut hints = Vec::new();
    for (k, q) in paths.iter().enumerate() {
        let changed = k > 0 && paths[k - 1].tool.number != q.tool.number;
        if changed && s.zero[2] > s.model.bottom && !stock.offers(s.zero[2]) {
            hints.push(format!(
                "Wechsel auf T{} vor \"{}\": Auf Höhe Z0 ist dann keine Fläche zum Antasten. Länge mit dem Längensensor messen oder im Setup den Nullpunkt Z auf die Unterseite legen",
                q.tool.number, q.name
            ));
        }
        // The surface that the first tool was touched off on.
        if changed && s.zero[2] > s.model.bottom && s.zero[2] < s.stock_top - 0.02 && stock.offers(s.zero[2]) && !stock.offers(s.stock_top) {
            hints.push(format!(
                "Wechsel auf T{} vor \"{}\": Die Rohteiloberseite (Z{:.2}) ist dann weggefräst. Beim Antasten liegt die gefräste Fläche auf Z0",
                q.tool.number, q.name, s.stock_top - s.zero[2]
            ));
        }
        stock.cut(&q.tool, &q.moves).map_err(|e| format!("\"{}\": {e}. Es wurde kein G-Code geschrieben", q.name))?;
    }
    hints.extend(review::unfinished(&s, &paths, &stock));
    if s.spindle[0] == 0.0 {
        let mut slow: Vec<String> = paths.iter().filter(|q| q.tool.rpm < SLOW).map(|q| format!("T{} mit {} U/min", q.tool.number, q.tool.rpm)).collect();
        slow.dedup();
        if !slow.is_empty() {
            hints.push(format!("{}: Kann die Spindel nicht so langsam drehen, im Setup ihre kleinste Drehzahl eintragen. Drehzahl und Vorschub werden dann angepasst", slow.join(", ")));
        }
    }
    let wanted = text(p, "file", "");
    // Another setup's program must not be replaced unasked.
    let stem_of = |s: &Value| file_stem(text(s, "name", "Setup")).unwrap_or_default().to_lowercase();
    if wanted.trim().is_empty() && array(&doc["setups"]).iter().filter(|s| stem_of(s) == stem_of(&at)).count() > 1 {
        return Err(format!("Mehrere Setups heißen \"{}\". Bitte einen Dateinamen eingeben. Es wurde kein G-Code geschrieben", text(&at, "name", "Setup")));
    }
    let design = h.run("document.inspect", json!({"timeline": false}))?;
    let design_name = text(&design, "name", "").trim().to_string();
    let own = text(&at, "name", "Setup");
    // "Setup 1" is in every design.
    let counted = own.strip_prefix("Setup ").is_some_and(|n| n.parse::<u32>().is_ok());
    let default = if counted && !design_name.is_empty() { format!("{} {own}", crate::clipped(&design_name, 80).trim()) } else { own.to_string() };
    let stem = file_stem(if wanted.trim().is_empty() { &default } else { wanted })?;
    // A design that is not saved yet has no path. The mark in it still knows it once it has one.
    if doc["made"].is_null() {
        doc["made"] = json!(h.now());
    }
    let ledger = Ledger::open(h, [text(&design, "path", ""), &format!("made {}", doc["made"])], &design_name, text(&at, "id", ""));
    // Undoing takes the number in the design back, but not the program.
    let run = at["runs"].as_u64().unwrap_or(0).max(ledger.last_run()) + 1;
    doc["setups"][i]["runs"] = json!(run);
    let made = [design_name.clone(), own.to_string(), format!("Ausgabe {run}{}", date(h.now()).map(|d| format!(" vom {d}")).unwrap_or_default())];
    let made = made.into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", ");
    let names = (text(&at["p"], "zero", "Rohteil links vorne"), text(&at["p"], "zero_z", "Rohteil Oberseite"));
    let notes = |k: &str| {
        vec![
            made.clone(),
            format!("Rohteil {:.2} x {:.2} x {:.2} mm", s.stock[2] - s.stock[0], s.stock[3] - s.stock[1], s.stock_top - s.model.bottom),
            format!("Nullpunkt XY {}, Z {}", names.0, names.1),
            format!("Einheit mm, absolute Koordinaten{k}"),
        ]
    };
    // One file, or a new one at every tool change; and where a file would be too long to write.
    let mut groups: Vec<Vec<(&Path, Vec<Move>)>> = vec![vec![]];
    let mut room = MAX_MOVES;
    for q in &paths {
        let last = groups.len() - 1;
        let changed = groups[last].last().is_some_and(|l| l.0.tool.number != q.tool.number);
        if text(p, "split", "Eine Datei") != "Eine Datei" && changed {
            groups.push(vec![]);
            room = MAX_MOVES;
        }
        for part in split(&q.moves, room, s.safe, q.plunge) {
            if part.len() > room {
                groups.push(vec![]);
                room = MAX_MOVES;
            }
            room -= part.len().min(room);
            if let Some(g) = groups.last_mut() {
                g.push((q, part));
            }
        }
    }
    groups.retain(|g| !g.is_empty());
    let frame = post::Frame { zero: s.zero, safe: s.safe, change: s.change, stop: s.stop, seconds: s.seconds };
    let count = groups.len();
    let files: Vec<String> = groups.iter().enumerate().map(|(n, g)| if count == 1 { format!("{stem}.nc") } else { format!("{stem}_{}_T{}.nc", n + 1, g[0].0.tool.number) }).collect();
    let page = format!("{stem}.html");
    let with_sheet = flag(p, "sheet", true);
    let mut written = files.clone();
    written.extend(with_sheet.then(|| page.clone()));
    if !flag(p, "replace", false) {
        let of_file = written.iter().find_map(|f| Some((f.clone(), ledger.foreign(f)?)));
        // Its other files would be emptied.
        if let Some((what, whose)) = of_file.or_else(|| Some((format!("Das Programm \"{stem}\""), ledger.foreign_program(&stem)?))) {
            return Err(format!("{what} gehört zu {whose}. Einen anderen Dateinamen eingeben oder \"Vorhandene ersetzen\" einschalten. Es wurde kein G-Code geschrieben"));
        }
    }
    let old = ledger.left_over(&stem, &written);
    for (n, (g, file)) in groups.iter().zip(&files).enumerate() {
        let steps: Vec<post::Step> = g.iter().map(|(q, moves)| post::Step { name: &q.name, tool: &q.tool, moves, outputs: q.outputs }).collect();
        let part = if count == 1 { String::new() } else { format!(", Datei {} von {count}", n + 1) };
        let program = post::write(file, &notes(&part), &steps, &frame);
        h.save(file, program.as_bytes())?;
    }
    if with_sheet {
        h.save(&page, sheet::write(&stem, &made, &s, names, &files, &paths, &hints).as_bytes())?;
    }
    // The folder may only be written to, so an old part of the program cannot be taken away.
    for f in &old {
        let text = if f.ends_with(".html") { sheet::outdated(&stem, &made) } else { post::outdated(f, &made) };
        h.save(f, text.as_bytes())?;
    }
    if !old.is_empty() {
        hints.push(format!("Von einer früheren Ausgabe übrig und jetzt leer: {}. Diese Dateien löschen", old.join(", ")));
    }
    if !ledger.keep(h, &stem, run, &written)? {
        hints.push("Die Werkzeugbibliothek ist so voll, dass sich das Plugin die geschriebenen Dateien nicht merken kann. Einige Werkzeuge löschen".into());
    }
    store(h, &doc)?;
    let warnings: Vec<String> = paths.iter().flat_map(|q| q.remarks().into_iter().map(|w| format!("{}: {w}", q.name)).collect::<Vec<_>>()).chain(hints).collect();
    h.say(false, &format!("Geschrieben: {}", files.join(", ")));
    say_all(h, &warnings);
    let minutes: f64 = paths.iter().map(|q| post::minutes(&q.moves)).sum();
    Ok(json!({"files": files, "minutes": (minutes * 100.0).round() / 100.0, "warnings": warnings, "issues": s.model.issues}))
}

pub fn execute(h: &mut dyn Host, entry: &str, p: &Value) -> Result<Value, String> {
    if let Some((kind, title, types)) = KINDS.iter().find(|k| k.0 == entry) {
        return do_operation(h, kind, title, types, p);
    }
    match entry {
        "setup" => do_setup(h, p),
        "assign" => do_assign(h, p),
        "assign-open" => {
            // The panel's button: the form for the rows picked there.
            row(p)?;
            let rows = text(p, "row", "");
            h.open_form("assign", json!({"rows": rows, "which": "rows"}))?;
            Ok(json!({"assign": rows}))
        }
        "simulate" => do_simulate(h, p),
        "post" => do_post(h, p),
        "tool" | "tool-new" | "catalog-open" | "tool-data-open" | "tool-data" | "tool-export" | "tool-import" | "catalog" | "tools" => do_tools(h, entry, p),
        // Both lists have these buttons. A tool's row is its number; other rows begin with a letter.
        "edit" | "delete" | "copy" if text(p, "row", "").starts_with(|c: char| c.is_ascii_digit()) => do_tools(h, &format!("tool-{entry}"), p),
        "edit" | "delete" | "copy" | "up" | "down" | "toggle" | "recalc" => do_browser(h, entry, p),
        // Leaving the workspace, which has no entry of its own: the host allows only 32.
        "refresh" if !text(p, "workspace", "").is_empty() => {
            h.hide("browser")?;
            h.hide("tools")?;
            Ok(json!({}))
        }
        // The host runs "refresh" after every change of the design, also after undo and redo.
        "enter" | "refresh" => {
            // The host gives these 1,000,000 fuel: too little to read a whole program or the tools.
            let rows = match h.rows() {
                r if r.is_empty() => browser_rows(&read_doc(h)?),
                r => r,
            };
            if entry == "refresh" {
                refresh_browser(h, &rows, text(&p["design"], "revision", ""))?;
                return Ok(json!({}));
            }
            h.panel("browser", browser_cells(&rows), true)?;
            // The host remembers that the library was open, but not what was in it.
            h.hide("tools")?;
            Ok(json!({}))
        }
        _ => Err(format!("Unbekannter Befehl {entry}")),
    }
}

/// The choices of a form's lists: the tools that fit, and the design's setups.
pub fn choices(h: &mut dyn Host, entry: &str, values: &Value) -> Result<Value, String> {
    let mut out = lists(h, entry, values)?;
    // What a form carries along for the plugin only.
    let hidden = match entry {
        "tool" => "old",
        "assign" => "rows",
        "setup" => "op",
        e if KINDS.iter().any(|k| k.0 == e) => "op",
        _ => return Ok(out),
    };
    out[hidden] = json!({"visible": false});
    Ok(out)
}

fn lists(h: &mut dyn Host, entry: &str, values: &Value) -> Result<Value, String> {
    let mut out = json!({});
    if entry == "catalog" {
        let mut list = vec![json!({"const": "Alle", "title": "Alle Größen"})];
        list.extend(library::catalogue(text(values, "kind", END)).iter().map(|t| json!({"const": t["name"], "title": t["name"]})));
        return Ok(json!({"size": {"choices": list, "default": "Alle"}}));
    }
    if entry == "tool-data" {
        let list = tools(h);
        let all: Vec<Value> = array(&list).iter().map(|t| json!({"const": t["number"].to_string(), "title": library::title(t)})).collect();
        let Some(first) = all.first() else { return Ok(json!({"tool": {"hint": "Die Werkzeugbibliothek ist leer"}})) };
        let id = Some(text(values, "tool", "")).filter(|t| !t.is_empty()).unwrap_or(text(first, "const", "")).to_string();
        out["tool"] = json!({"default": first["const"].clone(), "choices": all});
        if let Some(t) = find_tool(&list, &id) {
            for k in ["rpm", "feed", "plunge", "step_down", "step_over"] {
                if let Some(v) = library::value(&t, text(values, "material", "Weichholz"), k) {
                    out[k] = json!({"default": v});
                }
            }
        }
        return Ok(out);
    }
    if entry == "setup" && text(values, "op", "").is_empty() {
        // Only what the form still takes: a reply with one wrong value is ignored whole.
        let last = h.load("machine").unwrap_or(Value::Null);
        let within = |k: &str, v: &Value| match (k, v) {
            ("safe", Value::Number(n)) => n.as_f64().is_some_and(|v| (0.5..=200.0).contains(&v)),
            ("change_z", Value::Number(n)) => n.as_f64().is_some_and(|v| (0.0..=500.0).contains(&v)),
            ("rpm_min" | "rpm_max", Value::Number(n)) => n.as_f64().is_some_and(|v| (0.0..=100_000.0).contains(&v)),
            ("change", v) => v == "M06" || v == "M00",
            ("out1" | "out2", v) => v == "Aus" || v == "Beim Fräsen",
            ("feed_unit", v) => v == "mm/min" || v == "mm/s",
            _ => false,
        };
        for k in MACHINE.iter().filter(|k| within(k, &last[**k])) {
            out[*k] = json!({"default": last[*k]});
        }
    }
    if entry == "tool" || entry == "setup" {
        return Ok(out);
    }
    let doc = read_doc(h)?;
    if entry == "assign" {
        let rows = text(values, "rows", "");
        let mut targets = Vec::new();
        if !rows.is_empty() {
            targets.push(json!({"const": "rows", "title": format!("Auswahl in der Liste ({})", rows.split(',').count())}));
        }
        targets.push(json!({"const": "all", "title": "Alle Operationen"}));
        let ops: Vec<&Value> = array(&doc["setups"]).iter().flat_map(|s| array(&s["ops"])).collect();
        let mut seen: Vec<&Value> = Vec::new();
        for o in &ops {
            if !seen.contains(&&o["tool"]["number"]) {
                seen.push(&o["tool"]["number"]);
                targets.push(json!({"const": format!("tool:{}", o["tool"]["number"]), "title": format!("Überall statt {}", library::title(&o["tool"]))}));
            }
        }
        targets.extend(ops.iter().map(|o| json!({"const": o["id"], "title": format!("{} ({})", text(o, "name", ""), library::title(&o["tool"]))})));
        // Only tools that some operation meant could take.
        let target = Some(text(values, "which", "")).filter(|t| !t.is_empty()).unwrap_or(text(&targets[0], "const", "all")).to_string();
        let meant = |o: &&&Value| match target.strip_prefix("tool:") {
            Some(n) => o["tool"]["number"].to_string() == n,
            None => target == "all" || o["id"] == target || target == "rows" && rows.split(',').any(|r| o["id"] == r),
        };
        let kinds: Vec<&[&str]> = ops.iter().filter(meant).filter_map(|o| KINDS.iter().find(|k| o["kind"] == k.0).map(|k| k.2)).collect();
        let list = tools(h);
        let mut fits = vec![json!({"const": "auto", "title": "Automatisch (größtes, das alles schafft)"})];
        let takes = |t: &&Value| kinds.iter().all(|k| k.contains(&text(t, "kind", "")));
        fits.extend(array(&list).iter().filter(takes).map(|t| json!({"const": t["number"].to_string(), "title": library::title(t)})));
        return Ok(json!({"which": {"default": targets[0]["const"].clone(), "choices": targets}, "tool": {"default": "auto", "choices": fits}}));
    }
    if let Some((_, _, types)) = KINDS.iter().find(|k| k.0 == entry) {
        let mut list = tools(h);
        let old = place(&doc, text(values, "op", "")).and_then(|(i, j)| j.map(|j| doc["setups"][i]["ops"][j]["tool"].clone()));
        if let (Some(old), Some(l)) = (old, list.as_array_mut()) {
            if !l.iter().any(|t| t["number"] == old["number"]) {
                l.push(old);
            }
        }
        let fits: Vec<Value> = array(&list).iter().filter(|t| types.contains(&text(t, "kind", ""))).map(|t| json!({"const": t["number"].to_string(), "title": library::title(t)})).collect();
        if fits.is_empty() {
            return Ok(json!({"tool": {"hint": "In der Werkzeugbibliothek fehlt ein passendes Werkzeug"}}));
        }
        let mut all = vec![json!({"const": "auto", "title": "Automatisch (größtes, das alles schafft)"})];
        all.extend(fits);
        out["tool"] = json!({"default": all[1]["const"].clone(), "choices": all});
    }
    if KINDS.iter().any(|k| k.0 == entry) || entry == "simulate" || entry == "post" {
        let list: Vec<Value> = array(&doc["setups"]).iter().map(|s| json!({"const": s["id"], "title": s["name"]})).collect();
        out["setup"] = match list.last() {
            Some(last) => json!({"default": last["const"].clone(), "choices": list}),
            None => json!({"hint": "Zuerst ein Setup anlegen"}),
        };
        if !text(values, "op", "").is_empty() {
            out["setup"] = json!({"visible": false});
        }
    }
    Ok(out)
}
