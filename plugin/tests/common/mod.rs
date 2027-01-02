//! A host that answers as SolidCraft did for the designs of designs/make.py.
#![allow(dead_code)]

use solidcraft_cnc::app::{self, Cell, Host};
use solidcraft_cnc::{job, library};
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub fn array_of(v: &Value) -> Vec<Value> {
    v.as_array().cloned().unwrap_or_default()
}

/// The form of an entry, as the host has it.
pub fn schema(entry: &str) -> Value {
    let all: Value = serde_json::from_str(include_str!("../../../package/solidcraft-cnc/plugin.json")).unwrap();
    array_of(&all["runtime"]["entries"]).iter().find(|e| e["name"] == entry).unwrap()["input_schema"].clone()
}

pub struct Fake {
    pub answers: Value,
    pub doc: Value,
    pub preview: bool,
    pub drawn: Vec<Value>,
    pub files: BTreeMap<String, String>,
    pub user: BTreeMap<String, Value>,
    pub forms: Vec<(String, Value)>,
    pub cells: BTreeMap<String, String>,
    pub rows: String,
    pub hidden: Vec<String>,
    /// Counts the design's states, as the host does over undo and redo.
    pub state: u64,
    pub csv: Vec<u8>,
    /// What the user was told, and whether as a warning.
    pub said: Vec<(bool, String)>,
    pub progress: Vec<f64>,
    pub clock: u64,
}

impl Host for Fake {
    fn run(&mut self, command: &str, args: Value) -> Result<Value, String> {
        Ok(match command {
            "storage.get" => json!({"document": self.doc}),
            "storage.set" => {
                assert!(!self.preview, "a preview must not save");
                self.doc = args["document"].clone();
                self.state += 1;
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
        assert!(!self.preview, "a preview saves nothing");
        self.user.insert(key.into(), value.clone());
        // Beyond this the host takes the whole run back, whatever the plugin does with the error.
        assert!(json!(self.user).to_string().len() <= 65_536, "too much in the user's settings");
        Ok(())
    }
    fn open_form(&mut self, entry: &str, params: Value) -> Result<(), String> {
        // The host refuses a form with a value it has no field for.
        let schema = schema(entry);
        let unknown: Vec<&String> = params.as_object().unwrap().keys().filter(|k| schema["properties"][k.as_str()].is_null()).collect();
        assert!(unknown.is_empty() || schema["additionalProperties"] == true, "{unknown:?} is not an input of {entry}");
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
    fn revision(&mut self) -> String {
        format!("ab:{}", self.state)
    }
    fn say(&mut self, warn: bool, text: &str) {
        assert!(!self.preview, "a preview says nothing");
        self.said.push((warn, text.into()));
    }
    fn progress(&mut self, done: f64, _step: &str) {
        assert!((0.0..=1.0).contains(&done));
        self.progress.push(done);
    }
    fn now(&mut self) -> u64 {
        self.clock
    }
    fn hide(&mut self, panel: &str) -> Result<(), String> {
        self.hidden.push(panel.into());
        self.cells.retain(|k, _| !k.starts_with(&format!("{panel}/")));
        Ok(())
    }
    fn panel(&mut self, panel: &str, cells: Vec<(String, Cell)>, _show: bool) -> Result<(), String> {
        // As the host does: only this panel's data is replaced.
        self.cells.retain(|k, _| !k.starts_with(&format!("{panel}/")));
        self.update(panel, cells)
    }
    fn update(&mut self, panel: &str, cells: Vec<(String, Cell)>) -> Result<(), String> {
        self.cells.extend(cells.into_iter().map(|(k, v)| (format!("{panel}{k}"), match v { Cell::Text(t) => t, Cell::Int(i) => i.to_string() })));
        Ok(())
    }
}

pub fn open(name: &str) -> Fake {
    let text = match name {
        "plate" => include_str!("../answers/plate.json"),
        "curved" => include_str!("../answers/curved.json"),
        "board" => include_str!("../answers/board.json"),
        "keyhole" => include_str!("../answers/keyhole.json"),
        "step" => include_str!("../answers/step.json"),
        "wedge" => include_str!("../answers/wedge.json"),
        "corners" => include_str!("../answers/corners.json"),
        "leftover" => include_str!("../answers/leftover.json"),
        "slots" => include_str!("../answers/slots.json"),
        "levels" => include_str!("../answers/levels.json"),
        "spline" => include_str!("../answers/spline.json"),
        _ => include_str!("../answers/chamfer.json"),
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
        hidden: vec![],
        state: 1,
        csv: vec![],
        said: vec![],
        progress: vec![],
        clock: 1_798_725_900,
    }
}

impl Fake {
    pub fn go(&mut self, entry: &str, p: Value) -> Value {
        app::execute(self, entry, &p).unwrap_or_else(|e| panic!("{entry}: {e}"))
    }
    pub fn refuse(&mut self, entry: &str, p: Value) -> String {
        app::execute(self, entry, &p).expect_err(entry)
    }
    pub fn setup(&mut self, p: Value) -> job::Setup {
        job::read_setup(&mut |c: &str, a: Value| self.run(c, a), &p).unwrap()
    }
    pub fn tool_of(&self, i: usize) -> i64 {
        self.doc["setups"][0]["ops"][i]["tool"]["number"].as_f64().unwrap() as i64
    }
}

pub fn tool(number: i64) -> Value {
    library::starter()[number as usize - 1].clone()
}

pub fn op(kind: &str, number: i64, p: Value) -> Value {
    json!({"id": kind, "kind": kind, "name": kind, "on": true, "p": p, "tool": tool(number)})
}
