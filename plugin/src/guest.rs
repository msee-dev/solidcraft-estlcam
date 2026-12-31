//! The component's side of SolidCraft's plugin interface.

wit_bindgen::generate!({ path: "wit", world: "panel-dialog-plugin" });

use crate::app::{self, Cell, Host};
use craft::plugin::types::{Datum, FieldFailure, PluginError, Value as Scalar};
use craft::plugin::{clock, commands, control, design_state, files, forms, log, storage, ui, user_storage};
use serde_json::Value;

struct Plugin;
struct App;

fn words(e: PluginError) -> String {
    match e {
        PluginError::CommandFailed(f) => format!("{}: {}", f.command, f.reason),
        PluginError::InvalidInput(f) => format!("{}: {}", f.field, f.reason),
        PluginError::PermissionDenied(p) => format!("keine Berechtigung: {p}"),
        PluginError::Unsupported(t) => t,
        e => format!("{e:?}"),
    }
}

impl Host for App {
    fn run(&mut self, command: &str, args: Value) -> Result<Value, String> {
        let reply = commands::run(command, &args.to_string()).map_err(words)?;
        serde_json::from_str(&reply).map_err(|e| e.to_string())
    }
    fn save(&mut self, name: &str, bytes: &[u8]) -> Result<(), String> {
        files::write_file("gcode", name, bytes).map_err(words)
    }
    fn read_tools(&mut self) -> Result<Vec<u8>, String> {
        files::read_file("werkzeuge", "werkzeuge.csv").map_err(words)
    }
    fn write_tools(&mut self, bytes: &[u8]) -> Result<(), String> {
        files::write_file("werkzeuge", "werkzeuge.csv", bytes).map_err(words)
    }
    fn load(&mut self, key: &str) -> Option<Value> {
        user_storage::get(key).ok().flatten().and_then(|t| serde_json::from_str(&t).ok())
    }
    fn keep(&mut self, key: &str, value: &Value) -> Result<(), String> {
        user_storage::set(key, &value.to_string()).map_err(words)
    }
    fn open_form(&mut self, entry: &str, params: Value) -> Result<(), String> {
        forms::open(entry, &params.to_string()).map_err(words)
    }
    fn keep_rows(&mut self, rows: &str) -> Result<(), String> {
        storage::put_blob("browser", rows.as_bytes(), false, false).map(|_| ()).map_err(words)
    }
    fn rows(&mut self) -> String {
        storage::get_blob(None, "browser", 0, 1 << 20).ok().and_then(|b| String::from_utf8(b).ok()).unwrap_or_default()
    }
    fn revision(&mut self) -> String {
        let token: Value = design_state::get_token().ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        string(&token["revision"])
    }
    fn say(&mut self, warn: bool, text: &str) {
        log::log(if warn { log::Level::Warn } else { log::Level::Info }, crate::clipped(text, 1000));
    }
    fn progress(&mut self, done: f64, step: &str) {
        control::progress(done as f32, crate::clipped(step, 1000));
    }
    fn now(&mut self) -> u64 {
        clock::now()
    }
    fn hide(&mut self, panel: &str) -> Result<(), String> {
        ui::show_panel(panel, false).map_err(words)
    }
    fn update(&mut self, panel: &str, cells: Vec<(String, Cell)>) -> Result<(), String> {
        let datum = |(path, cell)| Datum {
            path,
            value: match cell {
                Cell::Text(t) => Scalar::Text(t),
                Cell::Int(i) => Scalar::Integer(i),
            },
        };
        let cells: Vec<Datum> = cells.into_iter().map(datum).collect();
        ui::set_data(panel, &cells).map_err(words)
    }
    fn panel(&mut self, panel: &str, cells: Vec<(String, Cell)>, show: bool) -> Result<(), String> {
        ui::clear_data(panel).map_err(words)?;
        self.update(panel, cells)?;
        if show {
            ui::show_panel(panel, true).map_err(words)?;
        }
        Ok(())
    }
}

fn bad(field: &str, reason: String) -> PluginError {
    PluginError::InvalidInput(FieldFailure { field: field.into(), reason })
}

impl exports::craft::plugin::entry::Guest for Plugin {
    fn execute(entry: String, params: String) -> Result<String, PluginError> {
        let params: Value = serde_json::from_str(&params).map_err(|e| bad("params", e.to_string()))?;
        app::execute(&mut App, &entry, &params).map(|v| v.to_string()).map_err(PluginError::Unsupported)
    }
}

impl exports::craft::plugin::dialog_provider::Guest for Plugin {
    fn update_fields(entry: String, values: String) -> Result<String, PluginError> {
        let values: Value = serde_json::from_str(&values).map_err(|e| bad("values", e.to_string()))?;
        app::choices(&mut App, &entry, &values).map(|v| v.to_string()).map_err(PluginError::Unsupported)
    }
}

fn string(v: &Value) -> String {
    v.as_str().unwrap_or_default().into()
}
fn maybe(v: &Value) -> Option<String> {
    v.as_str().map(String::from)
}
fn all<T>(v: &Value, f: impl Fn(&Value) -> T) -> Vec<T> {
    v.as_array().map(|a| a.iter().map(f).collect()).unwrap_or_default()
}
fn zone(v: &Value) -> ui::DockZone {
    match v.as_str() {
        Some("left") => ui::DockZone::Left,
        Some("bottom") => ui::DockZone::Bottom,
        _ => ui::DockZone::Right,
    }
}
fn button(b: &Value) -> ui::ButtonSpec {
    ui::ButtonSpec { label: string(&b["label"]), icon: maybe(&b["icon"]), entry: string(&b["entry"]) }
}

fn widget(w: &Value) -> ui::Widget {
    if let Some(g) = w.get("group") {
        ui::Widget::Group(all(g, |n| n.as_u64().unwrap_or(0) as u32))
    } else if let Some(t) = w.get("toolbar") {
        ui::Widget::Toolbar(all(t, button))
    } else if let Some(t) = w.get("table") {
        ui::Widget::Table(ui::TableSpec {
            bind: string(&t["bind"]),
            row_id: string(&t["row_id"]),
            columns: all(&t["columns"], |c| ui::Column { key: string(&c["key"]), label: string(&c["label"]), unit: maybe(&c["unit"]) }),
            select: if t["select"] == "multi" { ui::SelectionMode::Multi } else { ui::SelectionMode::Single },
            on_select: maybe(&t["on_select"]),
            on_edit: maybe(&t["on_edit"]),
        })
    } else {
        ui::Widget::Text(string(&w["text"]))
    }
}

/// The manifest's own declarations, so the two cannot differ.
fn declarations() -> ui::Declarations {
    let v: Value = serde_json::from_str(include_str!("../ui.json")).unwrap_or(Value::Null);
    ui::Declarations {
        ui_version: 1,
        panels: all(&v["panels"], |p| ui::PanelSpec {
            id: string(&p["id"]),
            title: string(&p["title"]),
            zones: all(&p["zones"], zone),
            layout: ui::Layout { root: 0, nodes: all(&p["layout"]["nodes"], |n| ui::Node { widget: widget(&n["widget"]) }) },
        }),
        workspaces: all(&v["workspaces"], |w| ui::WorkspaceSpec {
            id: string(&w["id"]),
            name: string(&w["name"]),
            icon: string(&w["icon"]),
            applies_to: all(&w["applies_to"], |k| if k == "assembly" { ui::DesignKind::Assembly } else { ui::DesignKind::Part }),
            ribbon: all(&w["ribbon"], |t| ui::RibbonTab {
                name: string(&t["name"]),
                groups: all(&t["groups"], |g| ui::RibbonGroup { name: string(&g["name"]), entries: all(&g["entries"], string) }),
            }),
            panels: all(&w["panels"], |p| (zone(&p[0]), all(&p[1], string))),
            builtin_panels: all(&w["builtin_panels"], string),
            on_enter: maybe(&w["on_enter"]),
            on_exit: maybe(&w["on_exit"]),
        }),
    }
}

impl exports::craft::plugin::ui_provider::Guest for Plugin {
    fn describe() -> ui::Declarations {
        declarations()
    }
    /// Buttons run their entries; there is nothing more to do here.
    fn on_event(_event: ui::UiEvent) -> Result<(), PluginError> {
        Ok(())
    }
    fn on_enter(_workspace: String) -> Result<(), PluginError> {
        Ok(())
    }
    fn on_exit(_workspace: String) -> Result<(), PluginError> {
        Ok(())
    }
}

export!(Plugin);
