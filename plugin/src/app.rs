//! The plugin's entries: forms, the browser panel and the program output.

use crate::cam::Move;
use crate::job::{self, Path, Setup};
use crate::library::{self, BALL, BULL, DRILL, END, ENGRAVER, FACE, SPOT, V};
use crate::model::Run;
use crate::{flag, number, post, sheet, sim, text};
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
    fn hide(&mut self, panel: &str) -> Result<(), String>;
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

fn show_browser(h: &mut dyn Host, rows: &str) -> Result<(), String> {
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
    h.panel("browser", cells, true)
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
    h.keep_rows(&rows)?;
    show_browser(h, &rows)?;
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
            if !path.warnings.is_empty() {
                o.insert("warning".into(), json!(path.warnings.join("; ")));
            }
        }
        Err(e) => {
            o.insert("error".into(), json!(e));
        }
    }
}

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
    let mut params = p.clone();
    if let Some(o) = params.as_object_mut() {
        o.remove("op");
    }
    let count = array(&doc["setups"]).len();
    let name = Some(text(p, "name", "").trim()).filter(|n| !n.is_empty()).map_or_else(|| format!("Setup {}", count + 1), String::from);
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
        let note = s.model.issues.iter().map(|w| format!("Hinweis: {w}")).collect::<Vec<_>>().join("; ");
        doc["setups"][i]["note"] = json!(note);
    }
    store(h, &doc)?;
    Ok(json!({"setup": id, "issues": s.model.issues, "chamfers": s.model.chamfers.len(), "features": s.model.features.len()}))
}

fn recalculate(h: &mut dyn Host, doc: &mut Value, i: usize) -> Result<Vec<(String, Result<Path, String>)>, String> {
    let ops = array(&doc["setups"][i]["ops"]).to_vec();
    if ops.is_empty() {
        return Ok(vec![]);
    }
    let s = setup_of(h, &doc["setups"][i]["p"])?;
    let done = job::plan_all(&s, &ops);
    for (id, d) in &done {
        if let Some((_, Some(j))) = place(doc, id) {
            note(&mut doc["setups"][i]["ops"][j], d);
        }
    }
    Ok(done)
}

/// The largest tool of the library that leaves nothing standing, or the one that leaves least.
fn best_tool(s: &Setup, op: &Value, types: &[&str], library: &Value, start: &job::Start) -> Result<Value, String> {
    let mut fits: Vec<&Value> = array(library).iter().filter(|t| types.contains(&text(t, "kind", ""))).collect();
    // The operation's own type before its stand-ins, large before small.
    let rank = |t: &Value| types.iter().position(|k| *k == text(t, "kind", ""));
    let size = |t: &Value| t["diameter"].as_f64().unwrap_or(0.0);
    fits.sort_by(|a, b| rank(a).cmp(&rank(b)).then(size(b).total_cmp(&size(a))));
    let mut fallback: Option<(usize, Value)> = None;
    let mut why = String::from("In der Werkzeugbibliothek fehlt ein passendes Werkzeug");
    for t in fits {
        let mut trial = op.clone();
        trial["tool"] = t.clone();
        match job::plan(s, &trial, start) {
            Ok(path) if path.warnings.is_empty() => return Ok(t.clone()),
            Ok(path) => {
                if fallback.as_ref().is_none_or(|f| path.warnings.len() < f.0) {
                    fallback = Some((path.warnings.len(), t.clone()));
                }
            }
            Err(e) => why = format!("Kein Werkzeug der Bibliothek passt. Zuletzt {}: {e}", library::title(t)),
        }
    }
    fallback.map(|f| f.1).ok_or(why)
}

fn do_operation(h: &mut dyn Host, kind: &str, title: &str, types: &[&str], p: &Value) -> Result<Value, String> {
    let mut doc = read_doc(h)?;
    let old = place(&doc, text(p, "op", "")).and_then(|(i, j)| j.map(|j| (i, j)));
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
        return Ok(json!({"preview": true, "reduced": reduced, "warnings": path.warnings}));
    }
    let warnings = path.warnings.clone();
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
    if array(&doc["setups"][i]["ops"]).iter().skip(before.saturating_add(1)).any(job::uses_stock) {
        recalculate(h, &mut doc, i)?;
    }
    store(h, &doc)?;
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
            changed.push(json!({"operation": o["id"], "tool": path.tool.number, "warnings": path.warnings}));
            note(&mut op, &Ok(path));
            doc["setups"][i]["ops"][j] = op;
        }
        if array(&doc["setups"][i]["ops"]).iter().any(job::uses_stock) {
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
        for i in 0..array(&doc["setups"]).len() {
            for j in 0..array(&doc["setups"][i]["ops"]).len() {
                let number = doc["setups"][i]["ops"][j]["tool"]["number"].to_string();
                if let Some(t) = find_tool(&library, &number) {
                    doc["setups"][i]["ops"][j]["tool"] = t;
                }
            }
            recalculate(h, &mut doc, i)?;
        }
        store(h, &doc)?;
        return Ok(json!({"recalculated": true}));
    }
    let id = row(p)?;
    let several: Vec<String> = text(p, "row", "").split(',').map(String::from).collect();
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
    let (i, j) = place(&doc, &id).ok_or("Diese Zeile gibt es nicht mehr")?;
    if action == "edit" {
        let item = match j {
            Some(j) => &doc["setups"][i]["ops"][j],
            None => &doc["setups"][i],
        };
        let mut params = item["p"].clone();
        params["op"] = json!(id);
        params["name"] = item["name"].clone();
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
    if j.is_some() && action != "copy" {
        recalculate(h, &mut doc, i)?;
    }
    store(h, &doc)?;
    Ok(json!({"done": action}))
}

fn free_number(list: &Value) -> u64 {
    (1..).find(|n| !array(list).iter().any(|t| t["number"].as_u64() == Some(*n))).unwrap_or(1)
}

fn keep_tools(h: &mut dyn Host, list: &mut Value) -> Result<(), String> {
    if let Some(l) = list.as_array_mut() {
        l.sort_by_key(|t| t["number"].as_u64());
    }
    if is_preview(h)? {
        return Ok(());
    }
    library::compact(list);
    h.keep("tools", list).map_err(|e| format!("Die Bibliothek ließ sich nicht speichern (Platz für etwa 120 Werkzeuge): {e}"))
}

fn do_tools(h: &mut dyn Host, action: &str, p: &Value) -> Result<Value, String> {
    let mut list = tools(h);
    match action {
        "tool-new" => h.open_form("tool", json!({"number": free_number(&list)}))?,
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
                t["presets"] = b["presets"].clone();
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
            t["number"] = json!(free_number(&list));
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
                    t["number"] = json!(free_number(&list));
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
    let mut left = total * number(p, "progress", 100.0, 0.0, 100.0)? / 100.0;
    let mut stock = sim::Stock::new(s.stock, 0.0, s.stock_top, s.model.bottom, 240);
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
    for j in 0..stock.ny {
        for i in 0..stock.nx {
            let c = stock.center(i, j);
            let part = |dx: f64, dy: f64| s.part.height([c[0] + dx, c[1] + dy], 1e-3, crate::drop::Shape::Flat, s.model.bottom);
            // Cutting through goes a little below the part.
            let left = stock.heights[j * stock.nx + i].max(s.model.bottom);
            let (d, e) = (left - part(0.0, 0.0), stock.cell);
            let lowest = [(e, 0.0), (-e, 0.0), (0.0, e), (0.0, -e)].iter().map(|o| part(o.0, o.1)).fold(part(0.0, 0.0), f64::min);
            if left < lowest - 0.05 {
                under += e * e;
                most = most.max(lowest - left);
            } else if d > 0.1 && c[0] > s.size[0] && c[0] < s.size[2] && c[1] > s.size[1] && c[1] < s.size[3] {
                over += d * stock.cell * stock.cell;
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
    Ok(json!({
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

fn do_post(h: &mut dyn Host, p: &Value) -> Result<Value, String> {
    let mut doc = read_doc(h)?;
    let i = pick_setup(&doc, p)?;
    let at = doc["setups"][i].clone();
    let s = setup_of(h, &at["p"])?;
    let done = job::plan_all(&s, array(&at["ops"]));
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
        paths.push(d.map_err(|e| format!("Operation {id}: {e}. Es wurde kein G-Code geschrieben"))?);
    }
    // Each operation has its own copy of its tool. One number for two tools would leave out a change.
    for (k, q) in paths.iter().enumerate() {
        if let Some(o) = paths[..k].iter().find(|o| o.tool.number == q.tool.number && !o.tool.same_as(&q.tool)) {
            return Err(format!(
                "T{} ist in \"{}\" und \"{}\" nicht dasselbe Werkzeug, weil es in der Bibliothek geändert wurde. Im CAM-Browser \"Neu berechnen\" drücken. Es wurde kein G-Code geschrieben",
                q.tool.number, o.name, q.name
            ));
        }
    }
    let mut stock = sim::Stock::new(s.stock, 0.0, s.stock_top, s.model.bottom, 400);
    let mut hints = Vec::new();
    for (k, q) in paths.iter().enumerate() {
        let changed = k > 0 && paths[k - 1].tool.number != q.tool.number;
        if changed && s.zero[2] > s.model.bottom && !stock.offers(s.zero[2]) {
            hints.push(format!(
                "Wechsel auf T{} vor \"{}\": Auf Höhe Z0 ist dann keine Fläche zum Antasten. Länge mit dem Längensensor messen oder im Setup den Nullpunkt Z auf die Unterseite legen",
                q.tool.number, q.name
            ));
        }
        stock.cut(&q.tool, &q.moves).map_err(|e| format!("\"{}\": {e}. Es wurde kein G-Code geschrieben", q.name))?;
    }
    let wanted = text(p, "file", "");
    let stem = file_stem(if wanted.trim().is_empty() { text(&at, "name", "Setup") } else { wanted })?;
    let names = (text(&at["p"], "zero", "Rohteil links vorne"), text(&at["p"], "zero_z", "Rohteil Oberseite"));
    let notes = |k: &str| {
        vec![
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
    let frame = post::Frame { zero: s.zero, safe: s.safe, change: s.change, stop: s.stop };
    let mut files = Vec::new();
    let count = groups.len();
    for (n, g) in groups.iter().enumerate() {
        let file = if count == 1 { format!("{stem}.nc") } else { format!("{stem}_{}_T{}.nc", n + 1, g[0].0.tool.number) };
        let steps: Vec<post::Step> = g.iter().map(|(q, moves)| post::Step { name: &q.name, tool: &q.tool, moves }).collect();
        let part = if count == 1 { String::new() } else { format!(", Datei {} von {count}", n + 1) };
        let program = post::write(&file, &notes(&part), &steps, &frame);
        h.save(&file, program.as_bytes())?;
        files.push(file);
    }
    if flag(p, "sheet", true) {
        let page = sheet::write(&stem, &s, names, &files, &paths, &hints);
        h.save(&format!("{stem}.html"), page.as_bytes())?;
    }
    store(h, &doc)?;
    let warnings: Vec<String> = paths.iter().flat_map(|q| q.warnings.iter().map(|w| format!("{}: {w}", q.name))).chain(hints).collect();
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
        "enter" => {
            // The host gives this 1,000,000 fuel: too little to read a whole program or the tools.
            let rows = match h.rows() {
                r if r.is_empty() => browser_rows(&read_doc(h)?),
                r => r,
            };
            show_browser(h, &rows)?;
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
