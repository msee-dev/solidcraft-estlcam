//! The tool library: types, geometry, cutting data per material, the catalogue, and CSV files.

use crate::cam::Tool;
use crate::drop::Shape;
use crate::{number, text};
use serde_json::{json, Map, Value};

pub const END: &str = "Schaftfräser";
pub const BULL: &str = "Torusfräser";
pub const BALL: &str = "Kugelfräser";
pub const V: &str = "V-Fräser";
pub const ENGRAVER: &str = "Gravierstichel";
pub const FACE: &str = "Planfräser";
pub const DRILL: &str = "Bohrer";
pub const SPOT: &str = "Zentrierbohrer";
pub const DOVETAIL: &str = "Schwalbenschwanzfräser";
pub const TSLOT: &str = "T-Nutfräser";
pub const KINDS: [&str; 10] = [END, BULL, BALL, V, ENGRAVER, FACE, DRILL, SPOT, DOVETAIL, TSLOT];

/// Name, cutting speed in m/min, chip per tooth and cut depth as parts of the diameter.
///
/// These are cautious general starting values for hobby and light routers, not a maker's data.
struct Material(&'static str, f64, f64, f64);

const MATERIALS: [Material; 8] = [
    Material("Weichholz", 500.0, 0.010, 0.50),
    Material("Hartholz", 400.0, 0.008, 0.40),
    Material("MDF / Multiplex", 450.0, 0.010, 0.50),
    Material("Kunststoff (POM, PE)", 300.0, 0.010, 0.50),
    Material("Acrylglas", 250.0, 0.008, 0.30),
    Material("Aluminium", 150.0, 0.004, 0.15),
    Material("Messing", 120.0, 0.004, 0.15),
    Material("GFK / CFK", 150.0, 0.005, 0.25),
];

pub fn is_material(name: &str) -> bool {
    MATERIALS.iter().any(|m| m.0 == name)
}

/// Fastest spindle speed that the starting values use.
const MAX_RPM: f64 = 24000.0;

/// `[rpm, feed, plunge, step down, step over in %]` to start from.
fn starting_values(kind: &str, d: f64, flutes: f64, m: &Material) -> [f64; 5] {
    let drill = kind == DRILL || kind == SPOT;
    let speed = if drill { m.1 / 5.0 } else { m.1 };
    let rpm = ((speed * 1000.0 / (std::f64::consts::PI * d)).min(MAX_RPM) / 100.0).round().max(10.0) * 100.0;
    // Thin and pointed tools cut with little of their diameter.
    let effective = match kind {
        V => d * 0.5,
        ENGRAVER => d * 0.2,
        FACE => d * 0.3,
        // They cut at full height, on a thin neck.
        DOVETAIL | TSLOT => d * 0.25,
        _ => d,
    };
    let chip = (m.2 * effective).clamp(0.003, 0.12);
    let feed = (rpm * chip * if drill { 1.0 } else { flutes } / 10.0).round().max(2.0) * 10.0;
    let plunge = if drill { feed } else { (feed * 0.25 / 10.0).round().max(1.0) * 10.0 };
    let down = match kind {
        FACE => (m.3 * 2.0).min(1.0),
        DRILL => d,
        SPOT => d * 0.25,
        _ => m.3 * effective,
    };
    let over = match kind {
        BALL => 8.0,
        FACE => 70.0,
        DOVETAIL | TSLOT => if m.3 < 0.2 { 3.0 } else { 15.0 },
        _ => 40.0,
    };
    [rpm, feed, plunge, (down * 20.0).round().max(1.0) / 20.0, over]
}

/// A complete tool with cutting data for every material.
fn catalogue_tool(kind: &str, d: f64, angle: f64, corner: f64, tip: f64) -> Value {
    let flutes = match kind {
        END | BULL | BALL | V | DRILL | SPOT | DOVETAIL => 2.0,
        FACE => 3.0,
        TSLOT => 4.0,
        _ => 1.0,
    };
    made(kind, d, angle, corner, tip, flutes)
}

fn made(kind: &str, d: f64, angle: f64, corner: f64, tip: f64, flutes: f64) -> Value {
    let (flute, shank) = match kind {
        DRILL => ((d * 6.0 + 15.0).round(), d),
        FACE => (10.0, 8.0),
        V | SPOT | ENGRAVER => ((d / 2.0 / (angle.to_radians() / 2.0).tan()).ceil() + 2.0, d.min(6.0)),
        _ => ((d * 3.0 + 3.0).round(), if d <= 3.175 { 3.175 } else { d }),
    };
    let size = d.to_string().replace('.', ",");
    let name = match kind {
        V | ENGRAVER | SPOT => format!("{kind} {size} mm {angle}°"),
        BULL => format!("{kind} {size} mm R{}", corner.to_string().replace('.', ",")),
        _ => format!("{kind} {size} mm"),
    };
    let mut presets = Map::new();
    for m in &MATERIALS {
        presets.insert(m.0.into(), json!(starting_values(kind, d, flutes, m)));
    }
    let base = starting_values(kind, d, flutes, &MATERIALS[1]);
    json!({
        "name": name, "kind": kind, "diameter": d, "flutes": flutes, "flute_length": flute, "shank": shank,
        "reach": flute + 5.0, "corner": corner, "angle": angle, "tip": tip,
        "rpm": base[0], "feed": base[1], "plunge": base[2], "step_down": base[3], "step_over": base[4], "presets": presets,
    })
}

/// A cutter that is widest at its end: how high it cuts, how much each side leans, and its neck.
fn made_under(kind: &str, d: f64, high: f64, side: f64, neck: f64, flutes: f64) -> Value {
    let mut t = made(kind, d, 90.0, 0.0, 0.0, flutes);
    let size = |v: f64| v.to_string().replace('.', ",");
    let lean = if kind == DOVETAIL { format!(" {}°", size(side)) } else { String::new() };
    t["name"] = json!(format!("{kind} {} x {} mm{lean}", size(d), size(high)));
    (t["flute_length"], t["side"], t["neck"], t["shank"], t["reach"]) = (json!(high), json!(side), json!(neck), json!(if kind == TSLOT && d > 16.5 { 10.0 } else { 8.0 }), json!(high + 15.0));
    // One pass takes the whole height.
    t["step_down"] = json!(high);
    for v in t["presets"].as_object_mut().into_iter().flat_map(|p| p.values_mut()) {
        v[3] = json!(high);
    }
    t
}

/// The neck of a cutter whose own is not known: a dovetail cutter's at its upper edge.
fn usual_neck(kind: &str, d: f64, high: f64, side: f64) -> f64 {
    let neck = if kind == DOVETAIL { d - 2.0 * high * side.to_radians().tan() } else { 0.45 * d };
    (neck * 10.0).floor().max(1.0) / 10.0
}

/// Fills in what a short form leaves out: usual lengths, cutting data and the name.
pub fn complete(t: &mut Value) {
    let v = |key: &str, other: f64| t[key].as_f64().unwrap_or(other);
    let (kind, d) = (text(t, "kind", END), v("diameter", 6.0));
    let usual = if [DOVETAIL, TSLOT].contains(&kind) {
        let side = if kind == DOVETAIL { v("side", 15.0) } else { 0.0 };
        let high = v("flute_length", (d * if kind == DOVETAIL { 0.9 } else { 0.45 }).round().max(1.0));
        made_under(kind, d, high, side, v("neck", usual_neck(kind, d, high, side)), v("flutes", 2.0))
    } else {
        made(kind, d, v("angle", 90.0), v("corner", 0.0), v("tip", 0.0), v("flutes", 2.0))
    };
    if let (Some(t), Value::Object(usual)) = (t.as_object_mut(), usual) {
        for (key, v) in usual {
            if t.get(&key).is_none_or(Value::is_null) {
                t.insert(key, v);
            }
        }
    }
}

/// Whether the user has the tool: only those are chosen without asking.
pub fn is_owned(t: &Value) -> bool {
    text(t, "have", "") != NOT_OWNED
}
pub const NOT_OWNED: &str = "nein";

/// The tools the user has.
pub fn owned(list: &Value) -> Vec<Value> {
    list.as_array().map(|l| l.iter().filter(|t| is_owned(t)).cloned().collect()).unwrap_or_default()
}

/// Starting values of every material for a tool.
pub fn presets(t: &Value) -> Value {
    let (d, z) = (t["diameter"].as_f64().unwrap_or(6.0), t["flutes"].as_f64().unwrap_or(2.0));
    let kind = text(t, "kind", END);
    let values = |m: &Material| {
        let mut v = starting_values(kind, d, z, m);
        if let (DOVETAIL | TSLOT, Some(high)) = (kind, t["flute_length"].as_f64()) {
            v[3] = high;
        }
        json!(v)
    };
    Value::Object(MATERIALS.iter().map(|m| (m.0.into(), values(m))).collect())
}

/// Writes whole numbers without their ".0", so more tools fit into the user's storage.
pub fn compact(v: &mut Value) {
    match v {
        Value::Array(a) => a.iter_mut().for_each(compact),
        Value::Object(o) => o.values_mut().for_each(compact),
        Value::Number(n) => {
            if let Some(f) = n.as_f64().filter(|f| f.fract() == 0.0 && f.abs() < 1e9) {
                *v = json!(f as i64);
            }
        }
        _ => {}
    }
}

/// Common sizes of every type.
pub fn catalogue(kind: &str) -> Vec<Value> {
    let plain = |sizes: &[f64]| sizes.iter().map(|&d| catalogue_tool(kind, d, 90.0, 0.0, 0.0)).collect();
    match kind {
        END => plain(&[0.8, 1.0, 1.5, 2.0, 2.5, 3.0, 3.175, 4.0, 5.0, 6.0, 6.35, 8.0, 10.0, 12.0, 16.0]),
        BALL => plain(&[1.0, 1.5, 2.0, 3.0, 3.175, 4.0, 5.0, 6.0, 8.0, 10.0, 12.0]),
        FACE => plain(&[16.0, 20.0, 22.0, 25.0, 30.0, 40.0, 50.0]),
        DRILL => (2..=26).map(|k| catalogue_tool(kind, k as f64 / 2.0, 118.0, 0.0, 0.0)).collect(),
        BULL => [(3.0, 0.5), (4.0, 0.5), (6.0, 0.5), (6.0, 1.0), (8.0, 1.0), (10.0, 1.0), (10.0, 2.0), (12.0, 2.0)].iter().map(|t| catalogue_tool(kind, t.0, 90.0, t.1, 0.0)).collect(),
        V => [(6.0, 30.0), (6.0, 45.0), (6.0, 60.0), (6.0, 90.0), (12.0, 60.0), (12.0, 90.0), (16.0, 90.0), (20.0, 90.0), (20.0, 120.0), (32.0, 90.0)].iter().map(|t| catalogue_tool(kind, t.0, t.1, 0.0, 0.0)).collect(),
        ENGRAVER => [(3.175, 20.0, 0.1), (3.175, 30.0, 0.1), (3.175, 30.0, 0.2), (3.175, 45.0, 0.1), (3.175, 60.0, 0.2), (6.0, 30.0, 0.2)].iter().map(|t| catalogue_tool(kind, t.0, t.1, 0.0, t.2)).collect(),
        SPOT => [(3.0, 90.0), (6.0, 90.0), (8.0, 90.0), (10.0, 90.0), (6.0, 120.0), (10.0, 120.0)].iter().map(|t| catalogue_tool(kind, t.0, t.1, 0.0, 0.0)).collect(),
        DOVETAIL => [(9.5, 9.5, 9.0), (12.7, 12.0, 14.0), (14.0, 14.0, 15.0), (14.3, 13.5, 15.0), (20.0, 17.0, 15.0), (20.0, 26.0, 10.0)].iter().map(|t| made_under(kind, t.0, t.1, t.2, usual_neck(kind, t.0, t.1, t.2), 2.0)).collect(),
        TSLOT => [(12.5, 6.0, 5.0), (16.0, 8.0, 7.0), (18.0, 8.0, 8.0), (21.0, 9.0, 10.0), (25.0, 11.0, 12.0), (32.0, 14.0, 15.0)].iter().map(|t| made_under(kind, t.0, t.1, 0.0, t.2, 4.0)).collect(),
        _ => vec![],
    }
}

/// The library of a new user: one of each common tool.
pub fn starter() -> Value {
    let picks = [(END, 6.0), (END, 3.0), (END, 8.0), (BALL, 6.0), (BALL, 3.0), (V, 12.0), (DRILL, 3.0), (DRILL, 5.0), (DRILL, 8.0), (SPOT, 6.0), (FACE, 22.0)];
    let mut out = Vec::new();
    for (kind, d) in picks {
        let fits = |t: &Value| t["diameter"] == json!(d) && (kind != V || t["angle"] == json!(90.0));
        if let Some(mut t) = catalogue(kind).into_iter().find(fits) {
            t["number"] = json!(out.len() + 1);
            out.push(t);
        }
    }
    Value::Array(out)
}

pub fn title(t: &Value) -> String {
    format!("T{} {}", t["number"], text(t, "name", "?"))
}

/// Checks a tool's fields and gives what the calculation needs.
pub fn read(t: &Value) -> Result<Tool, String> {
    let kind = text(t, "kind", END);
    let d = number(t, "diameter", 6.0, 0.1, 100.0)?;
    let form = match kind {
        END | FACE | DRILL => Shape::Flat,
        BALL => Shape::Ball,
        BULL => {
            let corner = number(t, "corner", 0.5, 0.0, 50.0)?;
            if corner > d / 2.0 {
                return Err("Der Eckenradius ist größer als der halbe Durchmesser".into());
            }
            Shape::Bull(corner)
        }
        V | ENGRAVER | SPOT => {
            let tip = number(t, "tip", 0.0, 0.0, 50.0)?;
            if tip >= d {
                return Err("Die Spitze ist breiter als der Durchmesser".into());
            }
            Shape::Cone { angle: number(t, "angle", 90.0, 5.0, 175.0)?, tip: tip / 2.0 }
        }
        DOVETAIL | TSLOT => {
            let side = if kind == DOVETAIL { number(t, "side", 15.0, 1.0, 60.0)? } else { 0.0 };
            let height = number(t, "flute_length", 10.0, 0.1, 1000.0)?;
            let slope = side.to_radians().tan();
            let top = d - 2.0 * height * slope;
            if top < 0.5 {
                return Err(format!("Mit {side}° Flankenwinkel und {height} mm Schneidenlänge bliebe oben kein Fräser übrig. Den Winkel je Seite angeben, gemessen zur Achse"));
            }
            let neck = match number(t, "neck", 0.0, 0.0, 100.0)? {
                n if n >= 0.5 => n,
                _ if kind == DOVETAIL => usual_neck(kind, d, height, side).min(top),
                _ => return Err("Beim T-Nutfräser fehlt der Halsdurchmesser. Den dünnen Teil über der Schneide messen, er muss durch die Öffnung der Nut passen".into()),
            };
            if neck > top + 0.05 {
                return Err(format!("Der Hals ist mit {neck} mm dicker als der Fräser über seiner Schneide ({top:.1} mm)"));
            }
            Shape::Under { slope, height, neck: neck / 2.0 }
        }
        k => return Err(format!("Unbekannter Werkzeugtyp {k}")),
    };
    let name = text(t, "name", "").trim();
    let flute_length = number(t, "flute_length", 1000.0, 0.1, 1000.0)?;
    let reach = number(t, "reach", 1000.0, 0.1, 1000.0)?;
    if reach < flute_length {
        return Err("Die Ausspannlänge ist kürzer als die Schneide".into());
    }
    Ok(Tool {
        number: number(t, "number", 1.0, 1.0, 999.0)? as u32,
        name: if name.is_empty() { kind.into() } else { name.into() },
        kind: kind.into(),
        form,
        diameter: d,
        rpm: number(t, "rpm", 18000.0, 1.0, 100000.0)? as u32,
        flute_length,
        flutes: t["flutes"].as_f64(),
        article: text(t, "article", "").trim().into(),
        shank: number(t, "shank", d, 0.1, 100.0)?,
        reach,
    })
}

/// A cutting value: the material's, or the tool's own.
pub fn value(t: &Value, material: &str, key: &str) -> Option<f64> {
    let at = ["rpm", "feed", "plunge", "step_down", "step_over"].iter().position(|k| *k == key)?;
    t["presets"][material][at].as_f64().or_else(|| t[key].as_f64()).filter(|v| *v > 0.0)
}

/// The columns of a CSV file, and whether each is a number.
const COLUMNS: [(&str, &str, bool); 22] = [
    ("number", "Nummer", true), ("name", "Name", false), ("kind", "Typ", false), ("diameter", "Durchmesser", true),
    ("flutes", "Schneiden", true), ("flute_length", "Schneidenlaenge", true), ("shank", "Schaft", true), ("reach", "Ausspannlaenge", true),
    ("corner", "Eckenradius", true), ("angle", "Spitzenwinkel", true), ("tip", "Spitzenbreite", true), ("rpm", "Drehzahl", true),
    ("feed", "Vorschub", true), ("plunge", "Eintauchvorschub", true), ("step_down", "Zustellung", true), ("step_over", "Bahnabstand", true),
    ("maker", "Hersteller", false), ("article", "Artikelnummer", false), ("note", "Bemerkung", false), ("have", "Vorhanden", false),
    ("side", "Flankenwinkel", true), ("neck", "Hals", true),
];

/// Semicolons and decimal commas, as a German spreadsheet reads it. A column per material holds
/// its cutting data, separated by slashes.
pub fn to_csv(list: &Value) -> String {
    let quote = |s: &str| if s.contains([';', '"', '\n', '\r']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.to_string() };
    let plain = |v: &Value| v.as_f64().map(|n| n.to_string().replace('.', ",")).unwrap_or_default();
    let mut head: Vec<String> = COLUMNS.iter().map(|c| c.1.to_string()).collect();
    head.extend(MATERIALS.iter().map(|m| m.0.to_string()));
    let mut out = format!("\u{feff}{}\r\n", head.join(";"));
    for t in list.as_array().map(Vec::as_slice).unwrap_or_default() {
        let mut row: Vec<String> = COLUMNS.iter().map(|c| if c.2 { plain(&t[c.0]) } else { quote(text(t, c.0, "")) }).collect();
        let preset = |m: &Material| t["presets"][m.0].as_array().map(|a| a.iter().map(plain).collect::<Vec<_>>().join("/")).unwrap_or_default();
        row.extend(MATERIALS.iter().map(preset));
        out += &row.join(";");
        out += "\r\n";
    }
    out
}

fn rows(data: &str) -> Vec<Vec<String>> {
    let (mut all, mut row, mut cell, mut quoted) = (Vec::new(), Vec::new(), String::new(), false);
    let mut chars = data.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                cell.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            ';' if !quoted => row.push(std::mem::take(&mut cell)),
            '\n' if !quoted => {
                row.push(std::mem::take(&mut cell));
                all.push(std::mem::take(&mut row));
            }
            '\r' if !quoted => {}
            c => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        all.push(row);
    }
    all
}

pub fn from_csv(data: &str) -> Result<Vec<Value>, String> {
    let rows = rows(data);
    let head = rows.first().ok_or("Die Datei ist leer")?;
    let column = |name: &str| head.iter().position(|h| h.trim() == name);
    const NEEDED: [&str; 6] = ["Nummer", "Typ", "Durchmesser", "Schneidenlaenge", "Schaft", "Ausspannlaenge"];
    for needed in NEEDED {
        column(needed).ok_or_else(|| format!("In der ersten Zeile fehlt die Spalte \"{needed}\". Eine Vorlage bekommst du mit \"CSV-Datei\" und \"Liste speichern\". Das überschreibt werkzeuge.csv, deine Datei vorher umbenennen"))?;
    }
    let mut out: Vec<Value> = Vec::new();
    for (i, row) in rows.iter().enumerate().skip(1).filter(|r| r.1.iter().any(|c| !c.trim().is_empty())) {
        let wrong = |what: String| format!("Zeile {}: {what}", i + 1);
        let cell = |name: &str| column(name).and_then(|c| row.get(c)).map(|c| c.trim()).unwrap_or_default();
        let parse = |c: &str| c.replace(',', ".").parse::<f64>().map_err(|_| wrong(format!("\"{c}\" ist keine Zahl")));
        let extra = match cell("Typ") {
            BULL => "Eckenradius",
            V | ENGRAVER | SPOT => "Spitzenwinkel",
            DOVETAIL => "Flankenwinkel",
            TSLOT => "Hals",
            _ => "Nummer",
        };
        if let Some(n) = NEEDED.iter().chain([&extra]).find(|n| cell(n).is_empty()) {
            return Err(wrong(format!("{n} fehlt")));
        }
        // A spreadsheet's thousands separator: 18.000 is not 18.
        let whole = |c: &str| {
            let t = c.trim();
            let bad = t.split_once('.').is_some_and(|(_, b)| b.len() == 3);
            if bad { Err(wrong(format!("\"{c}\" bitte ohne Tausenderpunkt schreiben"))) } else { parse(c) }
        };
        let mut t = json!({});
        for (key, name, is_number) in COLUMNS {
            let c = cell(name);
            if !c.is_empty() {
                t[key] = if is_number { json!(if ["rpm", "feed", "plunge"].contains(&key) { whole(c)? } else { parse(c)? }) } else { json!(c) };
            }
        }
        for m in &MATERIALS {
            let c = cell(m.0);
            if !c.is_empty() {
                let v = c.split('/').enumerate().map(|(k, c)| if k < 3 { whole(c) } else { parse(c) }).collect::<Result<Vec<f64>, _>>()?;
                if v.len() != 5 || v.iter().any(|x| !(*x > 0.0 && *x < 1e6)) {
                    return Err(wrong(format!("{} braucht fünf Werte: Drehzahl/Vorschub/Eintauchen/Zustellung/Bahnabstand", m.0)));
                }
                t["presets"][m.0] = json!(v);
            }
        }
        match text(&t, "have", "").to_lowercase().as_str() {
            "" | "ja" | "x" => drop(t.as_object_mut().map(|o| o.remove("have"))),
            "nein" | "-" => t["have"] = json!(NOT_OWNED),
            other => return Err(wrong(format!("Vorhanden ist \"{other}\", erlaubt sind ja und nein"))),
        }
        let made = read(&t).map_err(wrong)?;
        t["number"] = json!(made.number);
        t["name"] = json!(made.name);
        t["kind"] = json!(made.kind);
        for (key, v) in [("rpm", 18000.0), ("feed", 1000.0), ("plunge", 200.0), ("step_down", 1.0), ("step_over", 40.0)] {
            t[key] = json!(number(&t, key, v, 0.001, 100000.0).map_err(wrong)?);
        }
        if out.iter().any(|o| o["number"] == t["number"]) {
            return Err(wrong(format!("die Nummer T{} kommt zweimal vor", made.number)));
        }
        out.push(t);
    }
    if out.is_empty() { Err("Die Datei enthält keine Werkzeuge".into()) } else { Ok(out) }
}
