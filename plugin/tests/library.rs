//! The tool library: every catalogue tool is usable, and CSV files keep everything.

use solidcraft_cnc::library::{self, KINDS};
use serde_json::{json, Value};

fn everything() -> Vec<Value> {
    let mut all: Vec<Value> = KINDS.iter().flat_map(|k| library::catalogue(k)).collect();
    all.iter_mut().enumerate().for_each(|(i, t)| t["number"] = json!(i + 1));
    all
}

#[test]
fn every_catalogue_tool_reads_and_has_sane_data() {
    for kind in KINDS {
        assert!(library::catalogue(kind).len() >= 6, "{kind}");
    }
    for t in everything() {
        let made = library::read(&t).unwrap_or_else(|e| panic!("{t}: {e}"));
        assert!(made.reach >= made.flute_length);
        for (material, v) in t["presets"].as_object().unwrap() {
            let v: Vec<f64> = v.as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
            assert!(library::is_material(material));
            assert!((1000.0..=24000.0).contains(&v[0]) && v[1] >= 20.0 && v[1] <= 9000.0 && v[2] <= v[1], "{t} {material} {v:?}");
            // A dovetail cutter takes its whole height at once.
            let most = if t["kind"] == library::DOVETAIL { made.flute_length } else { made.diameter };
            assert!(v[3] > 0.0 && v[3] <= most && v[3] <= made.flute_length && v[4] <= 90.0, "{t} {material} {v:?}");
        }
    }
}

#[test]
fn csv_keeps_everything() {
    let mut all = everything();
    all[3]["note"] = json!("Zeile 1\nmit ; und \"Zitat\"");
    all[3]["maker"] = json!("Müller");
    let list = Value::Array(all);
    let text = library::to_csv(&list);
    let back = Value::Array(library::from_csv(&text).unwrap());
    assert_eq!(library::to_csv(&back), text);
    assert_eq!(back[3]["note"], list[3]["note"]);
    assert_eq!(back.as_array().unwrap().len(), list.as_array().unwrap().len());
}

#[test]
fn a_broken_csv_names_its_line() {
    let bad = |rows: &str| library::from_csv(&format!("Nummer;Typ;Durchmesser;Schneidenlaenge;Schaft;Ausspannlaenge\r\n{rows}")).unwrap_err();
    assert!(bad("1;Schaftfräser;6;20;6;30\r\n2;Schaftfräser;dick;20;6;30").starts_with("Zeile 3:"));
    assert!(bad("1;Schaftfräser;6;20;6;30\r\n1;Bohrer;5;20;6;30").contains("zweimal"));
    assert!(bad("1;Säge;6;20;6;30").contains("Säge"));
    assert!(bad("1;V-Fräser;6;20;6;30").contains("Spitzenwinkel"));
    assert!(library::from_csv("a;b\r\n1;2").unwrap_err().contains("Nummer"));
}

#[test]
fn the_starter_library_and_the_storage_limit() {
    let list = library::starter();
    assert_eq!(list.as_array().unwrap().len(), 11);
    // The app keeps at most 64 KiB per plugin: 120 tools have to fit.
    let all = everything();
    let mut small = Value::Array(all.clone());
    library::compact(&mut small);
    let each = small.to_string().len() as f64 / all.len() as f64;
    assert!(each * 120.0 < 65536.0, "{each} bytes per tool");
}

#[test]
fn a_cutter_that_is_widest_below_needs_a_real_shape() {
    let of = |v: Value| library::read(&v).map(|t| t.form);
    let dovetail = |side: f64, neck: f64| json!({"kind": "Schwalbenschwanzfräser", "diameter": 14, "flute_length": 12, "side": side, "neck": neck, "reach": 30});
    assert!(matches!(of(dovetail(15.0, 0.0)).unwrap(), solidcraft_cnc::drop::Shape::Under { neck, .. } if neck > 3.5 && neck < 3.8));
    assert!(of(dovetail(45.0, 0.0)).unwrap_err().contains("Winkel je Seite"));
    assert!(of(dovetail(15.0, 9.0)).unwrap_err().contains("Hals"));
    let slot = |neck: f64| json!({"kind": "T-Nutfräser", "diameter": 16, "flute_length": 8, "neck": neck, "reach": 30});
    assert!(of(slot(0.0)).unwrap_err().contains("Halsdurchmesser") && of(slot(7.0)).is_ok());
}
