//! The setup sheet: what the person at the machine has to know.

use crate::job::{Path, Setup};
use crate::post;

fn safe(t: &str) -> String {
    t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn time(minutes: f64) -> String {
    let s = (minutes * 60.0).round() as u64;
    format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

/// What replaces a sheet that no longer belongs to a program.
pub fn outdated(name: &str, made: &str) -> String {
    format!("<!DOCTYPE html>\n<html lang=\"de\"><head><meta charset=\"utf-8\"><title>{0}</title></head><body><h1>{0}: veraltet</h1>\n<p>Zur neuen Ausgabe gibt es kein Einrichteblatt: {1}</p></body></html>\n", safe(name), safe(made))
}

pub fn write(name: &str, made: &str, s: &Setup, zero: (&str, &str), files: &[String], paths: &[Path], hints: &[String]) -> String {
    let mut h = String::from("<!DOCTYPE html>\n<html lang=\"de\"><head><meta charset=\"utf-8\"><title>");
    h += &safe(name);
    h += "</title><style>body{font:14px sans-serif;margin:2em;max-width:60em}table{border-collapse:collapse;width:100%;margin:0 0 1.5em}th,td{border:1px solid #999;padding:.35em .6em;text-align:left}th{background:#eee}td.n{text-align:right}</style></head><body>\n<h1>Einrichteblatt ";
    h += &safe(name);
    h += "</h1>\n<table>";
    let mut row = |k: &str, v: String| h += &format!("<tr><th>{}</th><td>{}</td></tr>\n", safe(k), safe(&v));
    let (a, b) = (s.stock, s.size);
    row("Ausgabe", made.into());
    row("Rohteil X x Y x Z", format!("{:.2} x {:.2} x {:.2} mm", a[2] - a[0], a[3] - a[1], s.stock_top - s.model.bottom));
    row("Fertigteil X x Y x Z", format!("{:.2} x {:.2} x {:.2} mm", b[2] - b[0], b[3] - b[1], s.model.top - s.model.bottom));
    row("Nullpunkt XY", zero.0.into());
    row("Nullpunkt Z", zero.1.into());
    row("Sicherheitshöhe über Z0", format!("{:.2} mm", s.safe - s.zero[2]));
    let deepest = paths.iter().flat_map(|p| &p.moves).map(|m| m.to()[2]).fold(f64::MAX, f64::min);
    row("Tiefster Punkt unter der Teilunterseite", format!("{:.2} mm", (s.model.bottom - deepest).max(0.0)));
    let mut order: Vec<String> = paths.iter().map(|p| format!("T{}", p.tool.number)).collect();
    order.dedup();
    row("Werkzeuge der Reihe nach", order.join(", "));
    row("Wechselhöhe über Z0", format!("{:.2} mm, Befehl {}", s.change - s.zero[2], if s.stop { "M00" } else { "M06" }));
    for (k, (on, off)) in post::OUTPUTS.iter().enumerate() {
        let mut names: Vec<&str> = paths.iter().filter(|p| p.outputs[k]).map(|p| p.name.as_str()).collect();
        names.dedup();
        if !names.is_empty() {
            row(&format!("Ausgang {} ({on} an, {off} aus)", k + 1), names.join(", "));
        }
    }
    row("Einheiten in Estlcam für CNC-Programme", format!("Länge mm, Vorschub {}", post::unit(s.seconds)));
    row("Programme", files.join(", "));
    row("Laufzeit etwa", time(paths.iter().map(|p| post::minutes(&p.moves)).sum()));
    h += "</table>\n<h2>Werkzeuge</h2>\n<table><tr><th>Nr.</th><th>Werkzeug</th><th>Durchmesser</th><th>Größte Tiefe</th></tr>\n";
    let mut seen: Vec<u32> = Vec::new();
    for p in paths {
        if seen.contains(&p.tool.number) {
            continue;
        }
        seen.push(p.tool.number);
        let low = paths.iter().filter(|q| q.tool.number == p.tool.number).flat_map(|q| &q.moves).map(|m| m.to()[2]).fold(f64::MAX, f64::min);
        h += &format!("<tr><td>T{}</td><td>{}</td><td class=\"n\">{:.2} mm</td><td class=\"n\">{:.2} mm</td></tr>\n", p.tool.number, safe(&p.tool.name), p.tool.diameter, s.stock_top - low);
    }
    // Names may repeat, so the outputs stand beside each operation too.
    let switched = paths.iter().any(|p| p.outputs.contains(&true));
    h += "</table>\n<h2>Arbeitsschritte</h2>\n<table><tr><th>Schritt</th><th>Werkzeug</th><th>Drehzahl</th>";
    h += if switched { "<th>Ausgänge</th>" } else { "" };
    h += "<th>Zeit</th><th>Hinweise</th></tr>\n";
    for p in paths {
        let on: Vec<String> = (0..p.outputs.len()).filter(|k| p.outputs[*k]).map(|k| (k + 1).to_string()).collect();
        let on = if on.is_empty() { "keine".into() } else { on.join(", ") };
        let on = if switched { format!("<td>{on}</td>") } else { String::new() };
        h += &format!(
            "<tr><td>{}</td><td>T{}</td><td class=\"n\">{}</td>{on}<td class=\"n\">{}</td><td>{}</td></tr>\n",
            safe(&p.name), p.tool.number, p.tool.rpm, time(post::minutes(&p.moves)), safe(&p.remarks().join("; "))
        );
    }
    h += "</table>\n";
    for t in hints {
        h += &format!("<p><b>Achtung:</b> {}</p>\n", safe(t));
    }
    h += &format!("<p>Zeiten ohne Beschleunigung und Werkzeugwechsel, Eilgang mit {:.0} mm/min gerechnet.</p>\n</body></html>\n", post::RAPID);
    h
}
