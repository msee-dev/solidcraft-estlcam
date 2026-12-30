//! Estlcam G-code from SolidCraft bodies, with a milling preview.

pub mod cam;
pub mod geom;
pub mod model;
pub mod post;
pub mod sim;

use cam::Settings;
use model::{Frame, Kind, Run};
use serde_json::{json, Value};

/// Most path bars drawn in the view.
const MAX_BARS: usize = 12_000;

fn number(p: &Value, key: &str, default: f64, min: f64, max: f64) -> Result<f64, String> {
    let v = if p[key].is_null() { default } else { p[key].as_f64().unwrap_or(f64::NAN) };
    if (min..=max).contains(&v) {
        Ok(v)
    } else {
        Err(format!("{key}: muss zwischen {min} und {max} liegen"))
    }
}

fn text<'a>(p: &'a Value, key: &str, default: &'a str) -> &'a str {
    p[key].as_str().unwrap_or(default)
}

fn flag(p: &Value, key: &str, default: bool) -> bool {
    p[key].as_bool().unwrap_or(default)
}

fn settings(p: &Value) -> Result<Settings, String> {
    let drills = text(p, "holes", "Fräsen") == "Bohren";
    Ok(Settings {
        tool: number(p, "tool", 1.0, 1.0, 999.0)? as u32,
        diameter: number(p, "diameter", 6.0, 0.2, 60.0)?,
        rpm: number(p, "rpm", 18000.0, 1.0, 60000.0)? as u32,
        feed: number(p, "feed", 1500.0, 1.0, 20000.0)?,
        plunge: number(p, "plunge", 300.0, 1.0, 10000.0)?,
        step_down: number(p, "step_down", 2.0, 0.05, 50.0)?,
        step_over: number(p, "step_over", 40.0, 5.0, 45.0)? / 100.0,
        climb: text(p, "direction", "Gleichlauf") != "Gegenlauf",
        through: number(p, "through", 0.2, 0.0, 5.0)?,
        safe: number(p, "safe", 5.0, 0.5, 100.0)?,
        tabs: number(p, "tabs", 4.0, 0.0, 50.0)? as usize,
        tab_width: number(p, "tab_width", 6.0, 0.5, 50.0)?,
        tab_height: number(p, "tab_height", 2.0, 0.1, 50.0)?,
        drill_max: if drills { Some(number(p, "drill_max", 10.0, 0.2, 30.0)?) } else { None },
        drill_tool: number(p, "drill_tool", 10.0, 1.0, 999.0)? as u32,
        drill_rpm: number(p, "drill_rpm", 3000.0, 1.0, 60000.0)? as u32,
        drill_feed: number(p, "drill_feed", 150.0, 1.0, 5000.0)?,
        drill_peck: number(p, "drill_peck", 5.0, 0.2, 100.0)?,
    })
}

/// A file name without folders or characters a system refuses.
fn file_name(wanted: &str, body: &str) -> Result<String, String> {
    let wanted = wanted.trim();
    let stem = if wanted.is_empty() { body } else { wanted };
    let stem = stem.strip_suffix(".nc").or_else(|| stem.strip_suffix(".NC")).unwrap_or(stem);
    let clean: String = stem.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '_' } else { c }).collect();
    let clean = clean.trim().trim_matches('.').trim();
    if clean.is_empty() || clean.len() > 120 {
        return Err("Der Dateiname ist leer oder zu lang".into());
    }
    Ok(format!("{clean}.nc"))
}

/// A finished job: the program and what to show.
pub struct Job {
    pub file: String,
    pub program: post::Program,
    pub plan: cam::Plan,
    pub model: model::Model,
    pub issues: Vec<String>,
    pub frame: Frame,
    pub zero: [f64; 3],
    pub bbox: [f64; 4],
}

pub fn make(run: &mut Run, p: &Value) -> Result<Job, String> {
    let s = settings(p)?;
    let frame = Frame::facing(text(p, "side", "+Z")).ok_or("Unbekannte Oberseite")?;
    let picked = p["parts"].as_array().map(Vec::as_slice).unwrap_or_default();
    let mut bodies: Vec<String> = Vec::new();
    for v in picked {
        let name = v["name"].as_str().or_else(|| v.as_str()).ok_or("Die Auswahl darf nur Körper enthalten")?;
        if !bodies.iter().any(|b| b == name) {
            bodies.push(name.into());
        }
    }
    if bodies.is_empty() {
        bodies = model::visible_bodies(run)?;
    }
    let model = model::read(run, &bodies, frame)?;
    if s.tabs > 0 && s.tab_height >= model.top - model.bottom {
        return Err(format!("Die Haltestege ({} mm) müssen niedriger sein als das Material ({:.2} mm)", s.tab_height, model.top - model.bottom));
    }
    let plan = cam::plan(&model, &s)?;
    let mut issues = model.issues.clone();
    issues.extend(plan.warnings.iter().cloned());
    if !issues.is_empty() && !flag(p, "ignore", false) {
        return Err(format!("Nicht alles ist so fräsbar: {}. Zum Fortfahren \"Trotzdem erzeugen\" einschalten", issues.join("; ")));
    }
    // Never skipped: a path into the part is an error in any case.
    cam::check(&model, &plan.ops)?;

    let outlines = model.features.iter().filter(|f| f.kind == Kind::Outline);
    let bbox = outlines.fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, f| {
        let c = f.contour.bbox();
        [b[0].min(c[0]), b[1].min(c[1]), b[2].max(c[2]), b[3].max(c[3])]
    });
    let place = text(p, "zero", "Links vorne");
    let xy = match place {
        "Mitte" => [(bbox[0] + bbox[2]) / 2.0, (bbox[1] + bbox[3]) / 2.0],
        "Modellursprung" => [0.0, 0.0],
        _ => [bbox[0], bbox[1]],
    };
    let table = text(p, "zero_z", "Oberseite Material") == "Unterseite Material";
    let zero = [xy[0], xy[1], if table { model.bottom } else { model.top }];
    let file = file_name(text(p, "file", ""), &bodies[0])?;
    let notes = [
        format!("Teil {:.2} x {:.2} x {:.2} mm", bbox[2] - bbox[0], bbox[3] - bbox[1], model.top - model.bottom),
        format!("Nullpunkt XY {place}, Z {}", if table { "Unterseite Material" } else { "Oberseite Material" }),
        "Einheit mm, absolute Koordinaten".to_string(),
    ];
    let program = post::write(&file, &notes, &plan.ops, zero, model.top + s.safe);
    Ok(Job { file, program, plan, model, issues, frame, zero, bbox })
}

/// The preview's meshes. The simulated workpiece lies beside the part.
pub fn preview(job: &Job, what: &str) -> (Vec<sim::Mesh>, bool) {
    let mut meshes = Vec::new();
    let mut reduced = false;
    let widest = job.plan.ops.iter().map(|o| o.tool.diameter).fold(0.0, f64::max);
    if what != "Werkstück" {
        let (paths, less) = sim::paths(&job.plan.ops, (widest * 0.05).clamp(0.12, 0.5), MAX_BARS);
        reduced = less;
        meshes.extend(paths);
    }
    if what != "Fräsbahnen" {
        let margin = 1.5 * widest;
        let mut stock = sim::Stock::new(job.bbox, margin, job.model.top, job.model.bottom, 200);
        stock.cut(&job.plan.ops);
        let mut m = stock.mesh("Simuliertes Werkstueck");
        let aside = job.bbox[2] - job.bbox[0] + 2.0 * margin + 10.0;
        m.points.iter_mut().for_each(|p| p[0] += aside);
        meshes.push(m);
    }
    for m in &mut meshes {
        m.points.iter_mut().for_each(|p| *p = job.frame.unmap(*p));
    }
    (meshes, reduced)
}

fn draw(run: &mut Run, meshes: &[sim::Mesh]) -> Result<(), String> {
    let round = |v: f64| (v * 1000.0).round() / 1000.0;
    for m in meshes {
        let positions: Vec<f64> = m.points.iter().flatten().map(|v| round(*v)).collect();
        let triangles: Vec<u32> = m.triangles.iter().flatten().copied().collect();
        let name = format!("Vorschau {}", m.name);
        let mesh = json!({"name": name, "positions": positions, "triangles": triangles, "color": m.color});
        let made = run("timeline.add", json!({"feature": {"type": "mesh_import", "name": name, "file": "estlcam-gcode", "meshes": [mesh]}}))?;
        if let Some(e) = made["error"].as_str() {
            return Err(format!("Vorschau: {e}"));
        }
    }
    Ok(())
}

/// Runs the entry. `save` writes the file; it is not called for a live preview.
pub fn execute(run: &mut Run, save: &mut dyn FnMut(&str, &[u8]) -> Result<(), String>, p: &Value) -> Result<Value, String> {
    let live = run("plugin.preview", json!({}))?["preview"] == true;
    let job = make(run, p)?;
    let mut reduced = false;
    if live || flag(p, "keep", false) {
        let (meshes, less) = preview(&job, text(p, "show", "Beides"));
        draw(run, &meshes)?;
        if live {
            // Frames the first preview; the app leaves the camera alone after that.
            run("view.fit", json!({}))?;
        }
        reduced = less;
    }
    if !live {
        save(&job.file, job.program.text.as_bytes())?;
    }
    let ops: Vec<Value> = job.plan.ops.iter().map(|o| json!({"name": o.name, "tool": o.tool.number, "diameter": o.tool.diameter})).collect();
    Ok(json!({
        "file": job.file,
        "written": !live,
        "minutes": (job.program.minutes * 10.0).round() / 10.0,
        "lines": job.program.text.lines().count(),
        "operations": ops,
        "warnings": job.issues,
        "preview_reduced": reduced,
    }))
}

#[cfg(target_arch = "wasm32")]
mod guest {
    wit_bindgen::generate!({ path: "wit", world: "command-plugin" });

    use craft::plugin::types::{FieldFailure, PluginError};
    use craft::plugin::{commands, files};
    use exports::craft::plugin::entry::Guest;
    use serde_json::Value;

    struct Plugin;

    fn words(e: PluginError) -> String {
        match e {
            PluginError::CommandFailed(f) => format!("{}: {}", f.command, f.reason),
            PluginError::InvalidInput(f) => format!("{}: {}", f.field, f.reason),
            PluginError::PermissionDenied(p) => format!("keine Berechtigung: {p}"),
            e => format!("{e:?}"),
        }
    }

    impl Guest for Plugin {
        fn execute(entry: String, params: String) -> Result<String, PluginError> {
            let bad = |field: &str, reason: String| PluginError::InvalidInput(FieldFailure { field: field.into(), reason });
            if entry != "gcode" {
                return Err(bad("entry", format!("no entry `{entry}`")));
            }
            let params: Value = serde_json::from_str(&params).map_err(|e| bad("params", e.to_string()))?;
            let mut run = |command: &str, args: Value| {
                let reply = commands::run(command, &args.to_string()).map_err(words)?;
                serde_json::from_str(&reply).map_err(|e| e.to_string())
            };
            let mut save = |name: &str, bytes: &[u8]| files::write_file("gcode", name, bytes).map_err(words);
            let done = super::execute(&mut run, &mut save, &params).map_err(PluginError::Unsupported)?;
            Ok(done.to_string())
        }
    }

    export!(Plugin);
}
