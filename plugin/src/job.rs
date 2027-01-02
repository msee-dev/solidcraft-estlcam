//! Setups and operations as they are kept in the design, and their toolpaths.


use crate::cam::{self, Cut, Move, Out, Tool};
use crate::drop::{Part, Shape};
use crate::library::{self, BALL, BULL, DOVETAIL, DRILL, END, ENGRAVER, FACE, SPOT, TSLOT, V};
use crate::geom::*;
use crate::sim::Stock;
use crate::model::{self, Feature, Frame, Kind, Model, Run};
use crate::{flag, number, text};
use cavalier_contours::polyline::PlineSource;
use serde_json::Value;

/// A setup's part, stock and zero.
pub struct Setup {
    pub model: Model,
    pub part: Part,
    pub frame: Frame,
    /// The part's and the stock's `[min x, min y, max x, max y]`.
    pub size: [f64; 4],
    pub stock: [f64; 4],
    pub stock_top: f64,
    pub safe: f64,
    /// Where the tool is before and after a change; not below `safe`.
    pub change: f64,
    /// Whether a change is M00, a plain stop, and not M06.
    pub stop: bool,
    /// Whether the program's F is in mm/s, and not in mm/min.
    pub seconds: bool,
    /// The spindle's slowest and fastest speed; 0 and infinite where the setup does not say.
    pub spindle: [f64; 2],
    /// Whether operations switch the controller's outputs 1 and 2 on, unless they say otherwise.
    pub outputs: [bool; 2],
    pub zero: [f64; 3],
    /// Triangles that are neither flat nor upright, seen from above, and the sideways part of the
    /// direction they face.
    pub slopes: Vec<([P2; 3], P2)>,
    pub lowest_slope: f64,
    pub material: String,
    /// Whether another setup has cut the part out of its sheet.
    pub cut_out: bool,
}

pub fn read_setup(run: &mut Run, p: &Value) -> Result<Setup, String> {
    let frame = Frame::facing(text(p, "side", "+Z")).ok_or("Unbekannte Oberseite")?;
    let mut bodies: Vec<String> = Vec::new();
    for v in p["parts"].as_array().map(Vec::as_slice).unwrap_or_default() {
        let name = v["name"].as_str().or_else(|| v.as_str()).ok_or("Die Auswahl darf nur Körper enthalten")?;
        if !bodies.iter().any(|b| b == name) {
            bodies.push(name.into());
        }
    }
    if bodies.is_empty() {
        bodies = model::visible_bodies(run)?;
    }
    let model = model::read(run, &bodies, frame)?;
    let mut size = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    let (mut slopes, mut lowest_slope) = (Vec::new(), f64::MAX);
    for t in &model.triangles {
        for q in t {
            size = [size[0].min(q[0]), size[1].min(q[1]), size[2].max(q[0]), size[3].max(q[1])];
        }
        let (u, v) = ([0, 1, 2].map(|k| t[1][k] - t[0][k]), [0, 1, 2].map(|k| t[2][k] - t[0][k]));
        let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if l > 1e-6 && n[2] / l > 0.02 && n[2] / l < 0.99995 {
            slopes.push((t.map(|q| [q[0], q[1]]), [n[0] / l, n[1] / l]));
            lowest_slope = t.iter().fold(lowest_slope, |z, q| z.min(q[2]));
        }
    }
    let side = number(p, "stock_side", 5.0, 0.0, 500.0)?;
    let stock = [size[0] - side, size[1] - side, size[2] + side, size[3] + side];
    let stock_top = model.top + number(p, "stock_top", 0.0, 0.0, 200.0)?;
    let safe = stock_top + number(p, "safe", 5.0, 0.5, 200.0)?;
    let change = safe.max(stock_top + number(p, "change_z", 0.0, 0.0, 500.0)?);
    let stop = text(p, "change", "M06") == "M00";
    let seconds = text(p, "feed_unit", "mm/min") == "mm/s";
    let slowest = number(p, "rpm_min", 0.0, 0.0, 100000.0)?;
    let fastest = Some(number(p, "rpm_max", 0.0, 0.0, 100000.0)?).filter(|v| *v > 0.0).unwrap_or(f64::INFINITY);
    if slowest > fastest {
        return Err(format!("Spindel: Die kleinste Drehzahl ({slowest}) ist größer als die größte ({fastest})"));
    }
    let outputs = OUTPUTS.map(|k| text(p, k, "Aus") == "Beim Fräsen");
    let xy = match text(p, "zero", "Rohteil links vorne") {
        "Modell links vorne" => [size[0], size[1]],
        "Modell Mitte" => [(size[0] + size[2]) / 2.0, (size[1] + size[3]) / 2.0],
        "Modellursprung" => [0.0, 0.0],
        _ => [stock[0], stock[1]],
    };
    let z = match text(p, "zero_z", "Rohteil Oberseite") {
        "Modell Oberseite" => model.top,
        "Unterseite" => model.bottom,
        _ => stock_top,
    };
    let part = Part::new(model.triangles.iter().copied());
    Ok(Setup { part, frame, size, stock, stock_top, safe, change, stop, seconds, spindle: [slowest, fastest], outputs, zero: [xy[0], xy[1], z], slopes, lowest_slope, material: text(p, "material", "").into(), cut_out: flag(p, "cut_out", false), model })
}

fn rect(b: [f64; 4]) -> Loop {
    let p = [[b[0], b[1]], [b[2], b[1]], [b[2], b[3]], [b[0], b[3]]];
    Loop((0..4).map(|i| Seg { a: p[i], b: p[(i + 1) % 4], bulge: 0.0 }).collect())
}

/// How high material may stand over a finishing cutter: the steps that roughing leaves.
pub fn bite(step_down: f64, r: f64) -> f64 {
    (1.5 * step_down).max(r).max(2.8) + 0.2
}

/// Says that finishing came before roughing.
pub const SOLID: &str = "in volles Material";

/// A calculated operation.
pub struct Path {
    pub name: String,
    pub tool: Tool,
    pub moves: Vec<Move>,
    pub plunge: f64,
    pub warnings: Vec<String>,
    /// What to know that another tool would not mend, so the automatic choice does not look at it.
    pub notes: Vec<String>,
    /// How far the operation is told to stay off the walls.
    pub offset: f64,
    /// About how much the cutter leaves standing, in mm².
    pub left: f64,
    /// The upper edge of its highest tab.
    pub tab_top: f64,
    /// The inner corners it frees, where it cuts into the part's walls on purpose.
    pub freed: Vec<cam::Corner>,
    /// Which of the controller's outputs are on meanwhile.
    pub outputs: [bool; 2],
}

impl Path {
    /// All there is to say about it.
    pub fn remarks(&self) -> Vec<String> {
        self.warnings.iter().chain(&self.notes).cloned().collect()
    }
}

/// The parameters for the controller's outputs, in a setup and in an operation.
const OUTPUTS: [&str; 2] = ["out1", "out2"];

fn near_loop(l: &Loop, p: P2) -> f64 {
    let q = l.points(0.01);
    (0..q.len()).map(|i| point_seg(p, q[i], q[(i + 1) % q.len()])).fold(f64::MAX, f64::min)
}

/// The picked points of a field, in the setup's frame.
fn points(s: &Setup, p: &Value, key: &str) -> Vec<[f64; 3]> {
    let point = |v: &Value| {
        let a = v["point"].as_array()?;
        Some(s.frame.map([a.first()?.as_f64()?, a.get(1)?.as_f64()?, a.get(2)?.as_f64()?]))
    };
    p[key].as_array().map(|a| a.iter().filter_map(point).collect()).unwrap_or_default()
}

/// The chosen places for tabs that lie on such a contour.
pub fn tabs_on(s: &Setup, p: &Value, of: &dyn Fn(&Feature) -> bool) -> Vec<Value> {
    let on = |v: &&Value| points(s, &serde_json::json!({"at": [v]}), "at").iter().any(|q| s.model.features.iter().any(|f| of(f) && f.contour.nearest([q[0], q[1]]).0 < cam::ON_CONTOUR));
    p["tab_spots"].as_array().map(|a| a.iter().filter(on).cloned().collect()).unwrap_or_default()
}

fn picks(s: &Setup, p: &Value) -> Vec<[f64; 3]> {
    points(s, p, "picks")
}

/// How an operation makes its walls.
pub const TO_SIZE: &str = "Direkt auf Maß";
pub const BOTH: &str = "Schruppen und schlichten";
pub const ROUGH: &str = "Nur schruppen";
pub const FINISH: &str = "Nur schlichten";

/// The choice above; designs of the first version only say whether to finish.
pub fn work(p: &Value) -> &str {
    text(p, "work", if flag(p, "finish", false) { BOTH } else { TO_SIZE })
}

/// How to come onto a wall (`lead_in`) or off it (`lead_out`).
fn way(s: &Setup, p: &Value, key: &str, name: &str) -> Result<cam::Way, String> {
    let field = |k: &str| format!("{key}_{k}");
    let size = number(p, &field("size"), 3.0, 0.1, 100.0)?;
    let angle = number(p, &field("angle"), 90.0, 0.0, 90.0)?.to_radians();
    Ok(match text(p, key, "Automatisch") {
        "Bogen" if angle < 0.017 => return Err(format!("{name}: Ein Bogen braucht einen Winkel über 1°")),
        "Bogen" => cam::Way::Arc(size, angle),
        "Gerade" => cam::Way::Line(size, angle),
        "Punkt" => match points(s, p, &field("at")).first() {
            Some(q) => cam::Way::Point([q[0], q[1]]),
            None => return Err(format!("{name}: Es ist kein Punkt gewählt")),
        },
        "Keine" => cam::Way::Wall,
        _ => cam::Way::Auto,
    })
}

/// Which inner corners to free. Roughing leaves an allowance there, and finishing comes later.
fn relief(s: &Setup, p: &Value) -> Result<cam::Relief, String> {
    if work(p) == ROUGH {
        return Ok(cam::Relief::None);
    }
    Ok(match text(p, "relief", "Keine") {
        "Alle Innenecken" => {
            let (least, most) = (number(p, "relief_min", 45.0, 20.0, 170.0)?, number(p, "relief_max", 135.0, 20.0, 170.0)?);
            if least > most {
                return Err(format!("Freifräsen: Der kleinste Winkel ({least}°) ist größer als der größte ({most}°)"));
            }
            cam::Relief::Between(least, most)
        }
        "Gewählte Ecken" => match points(s, p, "relief_at") {
            q if q.is_empty() => return Err("Freifräsen: Es ist keine Ecke gewählt".into()),
            q => cam::Relief::At(q.iter().map(|q| [q[0], q[1]]).collect()),
        },
        _ => cam::Relief::None,
    })
}

/// The outline or cut-out whose wall stands back at a picked point, under what the contour follows
/// higher up: on a chamfer below, its lower edge, or in an undercut.
fn under(s: &Setup, q: [f64; 3], off: f64) -> Option<usize> {
    let (m, at) = (&s.model, [q[0], q[1]]);
    let near = |z: f64| {
        let all = model::section(&m.triangles, z).ok()?;
        let i = (0..all.len()).min_by(|a, b| near_loop(&all[*a], at).total_cmp(&near_loop(&all[*b], at)))?;
        let l = &all[i];
        let outer = l.area() > 0.0;
        // What stands in a hollow is no outline.
        let inner = outer && all.iter().enumerate().any(|(k, o)| k != i && o.contains(l.0[0].a) && o.area() < 0.0);
        let (_, k, t) = l.nearest(at);
        let (p, d) = (l.0[k].at(t), l.0[k].tangent(t));
        // Beside the wall there is material over it.
        let covered = near_loop(l, at) < off && !inner && s.part.height(add(p, [d[1], -d[0]], 0.05), 1e-3, Shape::Flat, f64::MIN) > z + 0.03;
        // Of the outlines around it the smallest; of the cut-outs within, the only one.
        let within = |l: &Loop, p: P2| l.contains(p) || near_loop(l, p) < 0.05;
        let holds = |f: &Feature| if outer { f.kind == Kind::Outline && within(&f.contour, l.0[0].a) } else { f.kind == Kind::Cutout && within(l, f.contour.0[0].a) };
        let all: Vec<usize> = (0..m.features.len()).filter(|i| covered && holds(&m.features[*i])).collect();
        if outer { all.into_iter().min_by(|a, b| m.features[*a].contour.area().total_cmp(&m.features[*b].contour.area())) } else { Some(all).filter(|a| a.len() == 1).map(|a| a[0]) }
    };
    let inside = |z: f64| z.clamp(m.bottom + 0.01, m.top - 0.01);
    near(inside(q[2] + 0.01)).or_else(|| near(inside(q[2] - 0.01)))
}

/// What "contour" cuts out. Designs from before only have the picks; without any it is the outline.
/// Starts the message that nothing is left to cut.
pub const GONE: &str = "Es ist kein Material mehr da";

pub const EVERYTHING: &str = "Alles";
pub const OUTSIDE: &str = "Nur außen";
pub const INSIDE: &str = "Nur Ausschnitte";
pub const PICKED: &str = "Ausgewählte Konturen";

fn what(p: &Value) -> Option<&str> {
    p["what"].as_str().filter(|_| p["picks"].as_array().is_none_or(Vec::is_empty))
}

/// Whether a cut-out is cut through along its wall, apart from a corner or a narrow place.
fn cut_through(s: &Setup, f: &Feature, stock: &Stock) -> bool {
    let b = f.contour.bbox();
    let by = (1.5 * stock.cell).max(0.6).min(0.45 * (b[2] - b[0]).min(b[3] - b[1]));
    let points = crate::review::beside(&f.contour, by);
    let open = points.iter().filter(|p| stock.highest(**p, 0.75 * stock.cell) > s.model.bottom + 0.05).count();
    open * 10 <= points.len()
}

/// The features that `wanted` takes, or with geometry picked, those the picks lie on. With
/// `islands` a pick on what stands in a pocket means that alone.
fn chosen(s: &Setup, p: &Value, islands: bool, wanted: &dyn Fn(&Feature) -> bool) -> Result<Vec<Feature>, String> {
    let points = picks(s, p);
    let count = p["picks"].as_array().map_or(0, Vec::len);
    if count == 0 {
        return Ok(s.model.features.iter().filter(|f| wanted(f)).cloned().collect());
    }
    // A picked point lies on the app's picture of a curved wall, whose chords leave it a little.
    let b = s.size;
    let off = (3.2e-3 * (b[2] - b[0]).hypot(b[3] - b[1]).hypot(s.model.top - s.model.bottom)).max(0.05);
    let mut out: Vec<(usize, Option<usize>)> = Vec::new();
    let mut lost = count - points.len();
    for q in points {
        let at = [q[0], q[1]];
        // The walls close by: how far, how deep, and whose.
        let mut walls: Vec<(f64, f64, (usize, Option<usize>))> = Vec::new();
        for (i, f) in s.model.features.iter().enumerate().filter(|(_, f)| q[2] > f.to - 0.01) {
            let all = std::iter::once((None, &f.contour)).chain(f.islands.iter().enumerate().map(|(k, l)| (Some(k), l)));
            walls.extend(all.map(|(k, l)| (near_loop(l, at), q[2] - f.to, (i, k))).filter(|w| w.0 < off));
        }
        let on_floor = |f: &Feature| f.kind == Kind::Pocket && (q[2] - f.to).abs() < 0.01 && f.contour.contains(at) && !f.islands.iter().any(|i| i.contains(at));
        // A wall may bound several: the lowest that ends there.
        let wall = walls.iter().filter(|w| w.0 < 0.05).min_by(|a, b| a.1.total_cmp(&b.1)).map(|w| w.2);
        let floor = || s.model.features.iter().position(on_floor).map(|i| (i, None));
        let hit = wall.or_else(floor).or_else(|| walls.iter().min_by(|a, b| a.0.total_cmp(&b.0)).map(|w| w.2)).or_else(|| under(s, q, off).map(|i| (i, None)));
        match hit.map(|(i, k)| (i, k.filter(|_| islands))) {
            Some(h) if !out.contains(&h) => out.push(h),
            Some(_) => {}
            None => lost += 1,
        }
    }
    if lost > 0 {
        return Err(format!("{lost} gewählte Stelle(n) gehören zu keiner fräsbaren Kontur. Bitte Boden, Wand oder untere Kante neu wählen"));
    }
    let feature = |(i, k): (usize, Option<usize>)| {
        let f = &s.model.features[i];
        match k {
            Some(k) => Feature { kind: Kind::Island, open: vec![false; f.islands[k].0.len()], islands: vec![], contour: f.islands[k].clone(), ..*f },
            None => f.clone(),
        }
    };
    Ok(out.into_iter().map(feature).collect())
}

pub fn title(f: &Feature, top: f64) -> String {
    let b = f.contour.bbox();
    let size = match f.contour.circle() {
        Some((_, r)) => format!("D{:.2}", 2.0 * r),
        None => format!("{:.1} x {:.1}", b[2] - b[0], b[3] - b[1]),
    };
    format!("{size}, {:.2} tief", top - f.to)
}

/// Brings a speed into what the spindle can do, with the feeds that were made for it, so that the
/// chip stays as thick. Feeds that the operation itself gives stay. Says what changed.
fn fit_spindle(s: &Setup, p: &Value, cut: &mut Cut) -> Option<String> {
    let wanted = f64::from(cut.tool.rpm);
    let real = wanted.clamp(s.spindle[0], s.spindle[1]);
    if real == wanted {
        return None;
    }
    let k = real / wanted;
    let old = [cut.feed, cut.plunge];
    let own = |key: &str| p[key].as_f64().is_some_and(|v| v > 0.0);
    for (key, v) in [("feed", &mut cut.feed), ("plunge", &mut cut.plunge)] {
        if !own(key) {
            *v = (*v * k).max(1.0);
        }
    }
    if !own("finish_feed") {
        cut.finish_feed = cut.feed;
    }
    cut.tool.rpm = real as u32;
    let feeds = [("Vorschub", old[0], cut.feed), ("Eintauchvorschub", old[1], cut.plunge)];
    let feeds: Vec<String> = feeds.iter().filter(|f| f.1 != f.2).map(|f| format!(", {} {:.0} statt {:.0} mm/min", f.0, f.2, f.1)).collect();
    let far = if k > 2.0 { ". Für dieses Werkzeug ist das sehr schnell, es kann heiß werden" } else { "" };
    Some(format!("Drehzahl {real:.0} statt {wanted:.0} U/min, weil die Spindel nicht {} kann{}{far}", if k > 1.0 { "langsamer" } else { "schneller" }, feeds.concat()))
}

/// Reads how an operation cuts; 0 takes the tool's value for the setup's material.
fn read_cut(s: &Setup, p: &Value, tool: &Value, top: f64, kind: &str) -> Result<Cut, String> {
    let adaptive = kind.starts_with("adaptive");
    let own = |key: &str, max: f64, default: f64| -> Result<f64, String> {
        let v = number(p, key, 0.0, 0.0, max)?;
        let v = if v > 0.0 { v } else { library::value(tool, &s.material, key).unwrap_or(default).min(max) };
        // The program holds whole numbers.
        if !key.starts_with("step") && v < 1.0 {
            return Err(format!("{}: {v} ist zu klein, mindestens 1", if key == "rpm" { "Drehzahl in U/min" } else { "Vorschub in mm/min" }));
        }
        Ok(v)
    };
    let mut t = library::read(tool)?;
    t.rpm = own("rpm", 100000.0, 18000.0)? as u32;
    let work = work(p);
    // Roughing leaves something for the cutter that finishes, unless it is told not to.
    let (beside, above) = if matches!(kind, "rough" | "adaptive3d") { (0.5, 0.3) } else { (0.0, 0.0) };
    let wall_stock = number(p, "wall_stock", beside, 0.0, 20.0)? + number(p, "offset", 0.0, -5.0, 5.0)?;
    if wall_stock < -0.8 * t.diameter / 2.0 {
        return Err(format!("Der Versatz ins Teil darf höchstens {:.2} mm betragen, 80 % des Fräserradius", 0.4 * t.diameter));
    }
    let finish_stock = if work == TO_SIZE { 0.0 } else { number(p, "finish_stock", 0.3, 0.01, 5.0)? };
    if finish_stock > t.diameter / 2.0 {
        return Err(format!("Das Schlichtaufmaß darf höchstens {:.2} mm betragen, den Fräserradius, sonst bleibt neben der Bahn etwas stehen", t.diameter / 2.0));
    }
    let flat = |key: &str| Ok::<_, String>(points(s, p, key).iter().map(|q| [q[0], q[1]]).collect::<Vec<P2>>());
    let own_down = library::value(tool, &s.material, "step_down").unwrap_or(1.0);
    let mut step_down = own("step_down", 200.0, 1.0)?;
    if adaptive && number(p, "step_down", 0.0, 0.0, 200.0)? == 0.0 {
        // The narrow cut allows a deeper one.
        step_down = (3.0 * own_down).min(t.flute_length);
    }
    Ok(Cut {
        load: number(p, "load", 15.0, 2.0, 45.0)? / 100.0 * t.diameter,
        slot_down: number(p, "fine_down", 0.0, 0.0, 200.0).map(|v| if v > 0.0 { v } else { own_down })?,
        feed: own("feed", 50000.0, 1000.0)?,
        plunge: own("plunge", 50000.0, 200.0)?,
        step_down,
        step_over: own("step_over", 90.0, 40.0)? / 100.0 * t.diameter,
        climb: text(p, "direction", "Gleichlauf") != "Gegenlauf",
        wall_stock,
        floor_stock: number(p, "floor_stock", above, 0.0, 20.0)?,
        roughs: work != FINISH,
        finishes: work == BOTH || work == FINISH,
        finish_stock,
        finish_passes: number(p, "finish_passes", 1.0, 1.0, 10.0)? as usize,
        finish_feed: Some(number(p, "finish_feed", 0.0, 0.0, 50000.0)?).filter(|v| *v > 0.0).map_or_else(|| own("feed", 50000.0, 1000.0), |v| Ok(v.max(1.0)))?,
        finish_down: Some(number(p, "finish_down", 0.0, 0.0, 200.0)?).filter(|v| *v > 0.0).unwrap_or(f64::INFINITY),
        on: way(s, p, "lead_in", "Anfahrt")?,
        off: way(s, p, "lead_out", "Abfahrt")?,
        overlap: number(p, "overlap", 0.0, 0.0, 50.0)?,
        starts: flat("starts")?,
        tab_spots: flat("tab_spots")?,
        relief: relief(s, p)?,
        ramp: if text(p, "entry", "Rampe") == "Senkrecht" { f64::INFINITY } else { number(p, "ramp", 3.0, 0.5, 45.0)?.to_radians().tan() },
        lead: number(p, "lead", 1.0, 0.0, 50.0)?,
        through: number(p, "through", 0.2, 0.0, 10.0)?,
        tabs: number(p, "tabs", 0.0, 0.0, 50.0)? as usize,
        tab_width: number(p, "tab_width", 6.0, 0.5, 100.0)?,
        tab_height: number(p, "tab_height", 2.0, 0.1, 100.0)?,
        peck: number(p, "peck", 5.0, 0.1, 200.0)?,
        top,
        safe: s.safe,
        tool: t,
    })
}

/// What the operations before leave: how high the stock still is once it was faced, and what still
/// stands, where it matters.
#[derive(Default)]
pub struct Start {
    pub faced: Option<f64>,
    pub stock: Option<Stock>,
    /// The corners freed so far, and the radius of the cutter that did.
    pub freed: Vec<(cam::Corner, f64)>,
}

/// Whether an operation depends on what the ones before have cut.
pub fn uses_stock(s: &Setup, op: &Value) -> bool {
    // A hole in a pocket's floor: the pocket may not have been cut yet.
    let deep = |f: &Feature| f.kind != Kind::Outline && f.from < s.model.top - 1e-3 && f.contour.circle().is_some();
    // What starts on a pocket's floor starts higher while the pocket, or some of it, still stands.
    let lower = s.model.features.iter().any(|f| f.kind != Kind::Outline && f.from < s.model.top - 1e-3);
    // It leaves out the cut-outs that are cut already.
    let skips = op["kind"] == "contour" && !matches!(what(&op["p"]), None | Some(OUTSIDE)) && s.model.features.iter().any(|f| f.kind == Kind::Cutout);
    let clears = op["kind"] == "pocket" || op["kind"] == "contour" && op["p"]["picks"].as_array().is_some_and(|a| !a.is_empty());
    // Both go to their full depth at once, wherever something still stands.
    let whole = ["parallel", "chamfer", "undercut"].iter().any(|k| op["kind"] == *k);
    whole || skips || clears && lower || op["kind"] == "drill" && s.model.features.iter().any(deep) || text(op, "kind", "").starts_with("adaptive") || flag(&op["p"], "rest", false) || work(&op["p"]) == FINISH
}

pub fn whole_stock(s: &Setup) -> Stock {
    raw(s, 1000)
}

/// The material before the first operation, in about so many cells each way.
pub fn raw(s: &Setup, cells: usize) -> Stock {
    let mut stock = Stock::new(s.stock, 0.0, s.stock_top, s.model.bottom, cells);
    if s.cut_out {
        // The other setup has left the part's outline, and open what goes through.
        let mut stands = vec![false; stock.heights.len()];
        for (kind, inside) in [(Kind::Outline, true), (Kind::Cutout, false)] {
            for f in s.model.features.iter().filter(|f| f.kind == kind) {
                fill(&stock, &f.contour, &mut |k| stands[k] = inside);
            }
        }
        stock.heights.iter_mut().zip(stands).filter(|h| !h.1).for_each(|h| *h.0 = s.model.bottom);
    }
    stock
}

/// Calls `hit` for each cell with its middle inside a contour.
fn fill(stock: &Stock, contour: &Loop, hit: &mut dyn FnMut(usize)) {
    let p = contour.points(0.01);
    for j in 0..stock.ny {
        let y = stock.center(0, j)[1];
        let sides = (0..p.len()).map(|i| (p[i], p[(i + 1) % p.len()])).filter(|(a, b)| (a[1] > y) != (b[1] > y));
        let mut at: Vec<f64> = sides.map(|(a, b)| a[0] + (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1])).collect();
        at.sort_by(f64::total_cmp);
        for w in at.chunks_exact(2) {
            (0..stock.nx).filter(|i| (w[0]..w[1]).contains(&stock.center(*i, j)[0])).for_each(|i| hit(j * stock.nx + i));
        }
    }
}

/// What the active ones of `before` leave for `op`.
pub fn start(s: &Setup, before: &[Value], op: &Value) -> Start {
    let mut start = Start::default();
    if uses_stock(s, op) {
        run(s, before, true, &mut start);
    } else {
        before.iter().filter(|o| o["on"] != false && o["error"].is_null()).for_each(|o| start.face(s, o));
        // A wall between two corners may be too thin for both.
        let frees = |o: &Value| relief(s, &o["p"]).is_ok_and(|r| !matches!(r, cam::Relief::None));
        if frees(op) {
            let before: Vec<Value> = before.iter().filter(|o| frees(o)).cloned().collect();
            run(s, &before, false, &mut start);
        }
    }
    start
}

impl Start {
    /// Notes what an operation has done.
    pub fn after(&mut self, s: &Setup, op: &Value, path: &Path) {
        self.face(s, op);
        self.freed.extend(path.freed.iter().map(|k| (*k, path.tool.diameter / 2.0)));
        if let Some(stock) = &mut self.stock {
            // Rapid moves into material are reported before the program is written.
            let _ = stock.cut(&path.tool, &path.moves);
        }
    }
    /// Notes how far down an operation takes the whole sheet.
    fn face(&mut self, s: &Setup, op: &Value) {
        if op["kind"] == "face" {
            let left = (s.model.top + number(&op["p"], "floor_stock", 0.0, 0.0, 20.0).unwrap_or(0.0)).min(s.stock_top);
            self.faced = Some(self.faced.map_or(left, |f| f.min(left)));
        }
    }
}

/// Calculates one operation.
pub fn plan(s: &Setup, op: &Value, start: &Start) -> Result<Path, String> {
    let p = &op["p"];
    let kind = op["kind"].as_str().unwrap_or_default();
    let top = start.faced.unwrap_or(s.stock_top);
    let mut cut = read_cut(s, p, &op["tool"], top, kind)?;
    let mut notes: Vec<String> = fit_spindle(s, p, &mut cut).into_iter().collect();
    let (bottom, tool) = (s.model.bottom, &cut.tool);
    let needs = |kinds: &[&str]| if kinds.contains(&tool.kind.as_str()) { Ok(()) } else { Err(format!("Dieser Schritt braucht: {}", kinds.join(" oder "))) };
    // Features that begin at the part's top begin at the stock's.
    let from = |f: &Feature| if f.from >= s.model.top - 1e-3 { top } else { f.from };
    let mut warnings: Vec<String> = Vec::new();
    let mut out = Out::new(&cut, [s.zero[0], s.zero[1]]);
    let mut stock = if uses_stock(s, op) { start.stock.clone().unwrap_or_else(|| whole_stock(s)) } else { Stock::new(s.stock, 0.0, top, bottom, 1) };
    // What this operation has cut so far, for its own finishing and what lies deeper.
    let follows = matches!(kind, "pocket" | "contour") && (cut.finishes || uses_stock(s, op));
    let mut own = match () {
        _ if follows && uses_stock(s, op) => stock.clone(),
        _ if follows => Stock::new(s.stock, 0.0, top, bottom, 1000),
        _ => Stock::new(s.stock, 0.0, top, bottom, 1),
    };
    let standing = |f: &Feature, stock: &Stock| -> f64 {
        let low = from(f);
        if low >= top - 1e-3 || stock.heights.len() < 2 {
            return low;
        }
        let r = tool.diameter / 2.0;
        // The path along the wall; a hole as wide as the cutter has one of no size.
        let keep = r - cam::FIT + cut.wall_stock;
        let along = f.contour.to_pline().parallel_offset(if f.kind == Kind::Island { -keep } else { keep });
        let mut points = along.iter().flat_map(|p| Loop::from_pline(p).points(0.5)).collect::<Vec<P2>>();
        if points.is_empty() {
            let b = f.contour.bbox();
            points.push([(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0]);
        }
        let every = (0..points.len()).flat_map(|i| {
            let (a, b) = (points[i], points[(i + 1) % points.len()]);
            let n = (dist(a, b) / 2.0).ceil().max(1.0) as usize;
            (0..n).map(move |k| add(a, sub(b, a), k as f64 / n as f64))
        });
        let above = every.map(|p| stock.highest(p, (r - 1.5 * stock.cell).max(stock.cell))).fold(f64::MIN, f64::max);
        if above > low + 0.02 { above.min(top) } else { low }
    };
    // "Teil fräsen" gives each cutter what it can do, and something else to another. What is left in
    // the end, `review` tells.
    let auto = flag(p, "auto", false);
    let deep_enough = |f: &Feature| crate::auto::reaches(&op["tool"], top - if f.kind == Kind::Cutout { bottom - cut.through } else { f.to });
    // Open sides reach past the sheet when it is no larger than the part.
    let open_by = if s.stock[0] > s.size[0] - 0.5 { tool.diameter + 1.0 } else { 0.0 };
    // A groove's opening leads on to the sheet's edge, so the next cutter can come in from beside it.
    let leads_out = |f: &Feature| {
        let over = s.model.undercuts.iter().any(|u| (u.to - f.to).abs() < 1e-3 && f.contour.0.iter().all(|e| u.contains(e.at(0.5)) || u.borders[0].nearest(e.at(0.5)).0 < 0.01));
        if !over || !f.open.contains(&true) || s.cut_out {
            return 0.0;
        }
        crate::under::to_edge(&f.contour, &f.open, s.stock, &s.part, f.to).map_or(0.0, |far| far + tool.diameter / 2.0 + 0.5)
    };
    match kind {
        "face" => {
            needs(&[END, FACE, BULL])?;
            if s.stock_top - s.model.top < 1e-3 {
                return Err("Über dem Teil ist nichts abzutragen. Ist das Rohteil dicker, bei den Arbeitsschritten das Setup anklicken, \"Bearbeiten\" drücken und \"Oben abtragen\" eintragen".into());
            }
            // Over a faced sheet once more, from where it is now.
            let to = s.model.top + cut.floor_stock;
            cam::face(&mut out, rect(s.stock), if top > to + 1e-3 { top } else { s.stock_top }, to);
        }
        "pocket" | "adaptive2d" => {
            needs(&[END, BULL])?;
            let small = |f: &Feature| {
                let b = f.contour.bbox();
                (b[2] - b[0]).min(b[3] - b[1]) <= 3.0 * tool.diameter
            };
            let mut list = chosen(s, p, false, &|f| f.kind == Kind::Pocket || f.kind == Kind::Cutout && small(f))?;
            if list.iter().any(|f| f.kind == Kind::Outline) {
                return Err("Die Außenkontur ist keine Tasche. Dafür gibt es \"Ausschneiden\"".into());
            }
            if auto {
                list.retain(|f| !(s.cut_out && f.kind == Kind::Cutout) && cam::reach(f, tool.diameter).is_some() && deep_enough(f));
            }
            // Floors that others start from come first; then the nearest.
            while !list.is_empty() {
                let highest = list.iter().map(|f| f.from).fold(f64::MIN, f64::max);
                let gap = |f: &Feature| dist(f.contour.0[0].a, [out.at[0], out.at[1]]);
                let i = (0..list.len()).filter(|&i| list[i].from > highest - 1e-3).min_by(|a, b| gap(&list[*a]).total_cmp(&gap(&list[*b]))).unwrap_or(0);
                let f = &list.swap_remove(i);
                let done = if kind == "pocket" {
                    let high = standing(f, &own);
                    cam::pocket(&mut out, &mut own, f, high, bottom, leads_out(f))
                } else {
                    let high = standing(f, &stock);
                    cam::adaptive_pocket(&mut out, &mut stock, f, high, bottom, open_by.max(leads_out(f)))
                };
                match done {
                    _ if auto => {}
                    Ok(w) => warnings.extend(w.into_iter().map(|w| format!("{}: {w}", title(f, s.model.top)))),
                    Err(e) => warnings.push(format!("{}: {e}", title(f, s.model.top))),
                }
            }
        }
        "contour" => {
            needs(&[END, BULL])?;
            if (cut.tabs > 0 || !cut.tab_spots.is_empty()) && cut.tab_height >= s.model.top - bottom {
                return Err("Die Haltestege müssen niedriger sein als das Teil".into());
            }
            let scope = what(p);
            if scope == Some(PICKED) {
                return Err("Es ist noch keine Kontur gewählt. Im Modell eine Wand oder untere Kante anklicken".into());
            }
            // Then it is about what the larger cutter has left in there.
            let rests = flag(p, "rest", false);
            let cutout = |f: &Feature| f.kind == Kind::Cutout && matches!(scope, Some(EVERYTHING | INSIDE)) && (rests || !cut_through(s, f, &stock));
            let mut list = chosen(s, p, true, &|f| f.kind == Kind::Outline && scope != Some(INSIDE) || cutout(f))?;
            if auto {
                list.retain(|f| f.kind == Kind::Outline || cam::reach(f, tool.diameter).is_some() && deep_enough(f));
            }
            if list.is_empty() && scope == Some(INSIDE) {
                return Err("Es ist kein Ausschnitt übrig, den frühere Schritte nicht schon gefräst haben".into());
            }
            if list.is_empty() {
                return Err("Das Teil hat unten keine ebene Fläche, von der eine Außenkontur ausgeht".into());
            }
            for (key, name) in [("starts", "Startpunkte"), ("tab_spots", "Haltestege")] {
                let far = |q: &&[f64; 3]| list.iter().all(|f| f.contour.nearest([q[0], q[1]]).0 >= cam::ON_CONTOUR);
                let lost = points(s, p, key).iter().filter(far).count();
                if lost > 0 {
                    return Err(format!("{name}: {lost} gewählte Stelle(n) liegen an keiner Kontur dieses Schritts"));
                }
            }
            // Inside before outside, while the part is still held.
            list.sort_by_key(|f| f.kind == Kind::Outline);
            for f in &list {
                let high = standing(f, &own);
                match cam::contour(&mut out, &mut own, f, high, bottom, &s.part) {
                    Ok(w) if auto => warnings.extend(w.into_iter().filter(|w| !w.contains("Engstellen")).map(|w| format!("{}: {w}", title(f, s.model.top)))),
                    Err(_) if auto => {}
                    Ok(w) => warnings.extend(w.into_iter().map(|w| format!("{}: {w}", title(f, s.model.top)))),
                    Err(e) => warnings.push(format!("{}: {e}", title(f, s.model.top))),
                }
            }
        }
        "drill" => {
            let spot = text(p, "mode", "Bohren") == "Zentrieren";
            needs(if spot { &[SPOT, V, DRILL] } else { &[DRILL] })?;
            let round = |f: &Feature| f.kind != Kind::Outline && f.islands.is_empty() && !f.open.contains(&true) && f.contour.circle().is_some();
            let fits = |f: &Feature| round(f) && (spot || f.contour.circle().is_some_and(|(_, r)| (2.0 * r - tool.diameter).abs() < 0.051));
            let mut list = chosen(s, p, false, &fits)?;
            if auto && !spot {
                list.retain(|f| !(s.cut_out && f.kind == Kind::Cutout) && crate::auto::suits(s, f, &op["tool"]) != crate::auto::Fit::Stubby);
            }
            if list.iter().any(|f| !round(f)) {
                return Err("Eine gewählte Kontur ist kein rundes Loch".into());
            }
            if let Some(f) = list.iter().find(|f| !spot && f.contour.circle().is_some_and(|(_, r)| 2.0 * r < tool.diameter - 0.051)) {
                return Err(format!("Der Bohrer D{:.2} ist größer als das Loch ({})", tool.diameter, title(f, s.model.top)));
            }
            while !list.is_empty() {
                let gap = |f: &Feature| f.contour.circle().map_or(0.0, |(c, _)| dist(c, [out.at[0], out.at[1]]));
                let i = (0..list.len()).min_by(|a, b| gap(&list[*a]).total_cmp(&gap(&list[*b]))).unwrap_or(0);
                let f = &list.swap_remove(i);
                let Some((c, r)) = f.contour.circle() else { continue };
                if !spot && 2.0 * r > tool.diameter + 0.051 {
                    out.left += std::f64::consts::PI * (r * r - tool.diameter * tool.diameter / 4.0);
                    warnings.push(format!("{}: Der Bohrer hat nur D{:.2}, das Loch wird zu klein", title(f, s.model.top), tool.diameter));
                }
                // What was to be cut above the hole may still be there.
                let above = stock.highest(c, (tool.diameter / 2.0 - 1.5 * stock.cell).max(stock.cell));
                let from = |f: &Feature| if above > from(f) + 0.05 { above.min(top) } else { from(f) };
                // A drill's point (118 degrees) is 0.3 diameters long.
                let to = if spot {
                    // No wider than the hole.
                    let deep = number(p, "spot_depth", 1.0, 0.1, 20.0)?;
                    let r = f.contour.circle().map_or(0.0, |c| c.1);
                    let most = match tool.form {
                        Shape::Cone { angle, tip } => (r - tip).max(0.0) / (angle.to_radians() / 2.0).tan(),
                        _ => deep,
                    };
                    from(f) - deep.min(most).min((from(f) - f.to).max(0.0))
                } else if f.kind == Kind::Cutout {
                    bottom - cut.through - 0.3 * tool.diameter
                } else {
                    f.to
                };
                cam::drill(&mut out, c, from(f), to);
            }
        }
        "chamfer" => {
            needs(&[V, ENGRAVER, SPOT])?;
            let points = picks(s, p);
            let on = |c: &&model::Chamfer| {
                points.is_empty()
                    || points.iter().any(|q| {
                        let reach = (c.high - c.low) * c.angle.to_radians().tan() + 0.05;
                        q[2] > c.low - 0.01 && q[2] < c.high + 0.01 && c.edge.iter().any(|e| {
                            let n = chords(e, 0.01);
                            (0..n).any(|k| point_seg([q[0], q[1]], e.at(k as f64 / n as f64), e.at((k + 1) as f64 / n as f64)) < reach)
                        })
                    })
            };
            let below = number(p, "tip", 0.5, 0.0, 20.0)?;
            for c in s.model.chamfers.iter().filter(on) {
                if let Err(e) = cam::chamfer(&mut out, c, below) {
                    if !auto {
                        warnings.push(e);
                    }
                }
            }
        }
        "undercut" => {
            needs(&[DOVETAIL, TSLOT])?;
            let points = picks(s, p);
            let on = |u: &model::Undercut, q: &[f64; 3]| {
                let at = [q[0], q[1]];
                q[2] > u.to - 0.02 && q[2] < u.to + u.height() + 0.02 && (u.contains(at) || u.borders.iter().any(|l| l.nearest(at).0 < 0.1))
            };
            if s.model.undercuts.is_empty() {
                return Err("Das Teil hat keine Schwalbenschwanz- oder T-Nut, in die von oben oder von der Seite ein Fräser kommt".into());
            }
            let lost = points.iter().filter(|q| !s.model.undercuts.iter().any(|u| on(u, q))).count() + p["picks"].as_array().map_or(0, Vec::len) - points.len();
            if lost > 0 {
                return Err(format!("{lost} gewählte Stelle(n) gehören zu keiner Schwalbenschwanz- oder T-Nut. Bitte den Boden oder eine Wand unter dem Rand wählen"));
            }
            let (r, form) = (tool.diameter / 2.0, tool.form);
            for u in s.model.undercuts.iter().filter(|u| points.is_empty() || points.iter().any(|q| on(u, q))) {
                let name = crate::under::title(u, s.model.top);
                if let Err(e) = crate::under::fits(u, r, form) {
                    out.left += u.hidden().map(|w| w.0.len() * w.1.deep).sum::<f64>();
                    if !auto {
                        warnings.push(format!("{name}: {e}"));
                    }
                    continue;
                }
                let open: Vec<bool> = u.sides[0].iter().map(|w| w.open).collect();
                // Beside the part where there is room already, or else from the sheet's edge.
                let far = crate::under::to_edge(&u.borders[0], &open, s.stock, &s.part, u.to);
                let first = out.moves.len();
                let mut done = Err(crate::under::NO_WAY_IN.to_string());
                for by in std::iter::once(2.0 * r + 1.5).chain(far.map(|f| f + 2.0 * r + 1.5)) {
                    out.moves.truncate(first);
                    done = crate::under::cut(&mut out, u, by, &stock, &s.part);
                    if done.as_ref().err().is_none_or(|e| e != crate::under::NO_WAY_IN) {
                        break;
                    }
                }
                match done {
                    Ok(w) => warnings.extend(w.into_iter().map(|w| format!("{name}: {w}"))),
                    Err(e) => {
                        out.moves.truncate(first);
                        out.left += u.hidden().map(|w| w.0.len() * w.1.deep).sum::<f64>();
                        let why = match () {
                            _ if e != crate::under::NO_WAY_IN => String::new(),
                            _ if !open.contains(&true) => ". Zuerst mit \"Tasche fräsen\" die Öffnung fräsen, durch die er eintaucht".into(),
                            _ => ". Er muss vom Rand des Rohteils her seitlich hineinfahren können".into(),
                        };
                        warnings.push(format!("{name}: {e}{why}"));
                    }
                }
            }
            if let Some((at, high)) = crate::under::blocked(&out.moves, &stock, form) {
                return Err(format!("Über der Schneide stehen bei X{:.1} Y{:.1} (Modell) noch {high:.1} mm Material im Weg des Halses. Zuerst mit \"Tasche fräsen\" die Öffnung der Nut fräsen", at[0], at[1]));
            }
            let neck = if let Shape::Under { neck, .. } = form { neck } else { r };
            if crate::review::plunges_in(&out.moves, &stock, neck, &|_, z| z + 0.3) > 0.0 {
                notes.push("fräst die ganze Nut auf einmal aus dem Vollen. Leichter geht es, wenn \"Tasche fräsen\" vorher die Öffnung räumt".into());
            }
            if s.stock[0] < s.size[0] - 0.05 && !s.cut_out && out.moves.iter().any(|m| {
                let q = m.to();
                q[2] < top && (q[0] < s.stock[0] || q[1] < s.stock[1] || q[0] > s.stock[2] || q[1] > s.stock[3])
            }) {
                notes.push("fährt vom Rand des Rohteils her seitlich hinein und wieder hinaus. Dort darf keine Spannpratze stehen".into());
            }
        }
        "rough" | "adaptive3d" => {
            needs(&[END, BULL])?;
            let around = text(p, "area", "Ganzes Rohteil") == "Ganzes Rohteil";
            let floors: Vec<f64> = s.model.slabs.iter().map(|l| l.lo).collect();
            let lowest = s.model.features.iter().filter(|f| f.kind == Kind::Pocket).map(|f| f.to).fold(s.lowest_slope, f64::min);
            let lowest = if lowest == f64::MAX { s.model.top } else { lowest };
            let down = number(p, "bottom", 0.0, -500.0, 500.0)?;
            let to = (lowest + cut.floor_stock + down).max(bottom);
            if to >= top - 1e-3 {
                return Err("Über dem Teil ist nichts zu schruppen".into());
            }
            // Next to the part, not on its walls: borders that lie on each other cannot be offset.
            let border = if around { rect(s.stock) } else { rect([s.size[0] - 0.05, s.size[1] - 0.05, s.size[2] + 0.05, s.size[3] + 0.05]) };
            let body = cam::Body::new(&s.model.triangles, bottom, s.model.tolerance);
            if kind == "rough" {
                // Beside a slope that ends at the sheet's edge the whole cutter needs room, or a strip stays there.
                let margin = [s.size[0] - s.stock[0], s.size[1] - s.stock[1], s.stock[2] - s.size[2], s.stock[3] - s.size[3]].into_iter().fold(f64::MAX, f64::min);
                let beyond = (tool.diameter + cut.wall_stock + 1.0 - margin).max(tool.diameter / 2.0 + 0.5);
                warnings.extend(cam::rough(&mut out, &body, &border, around.then_some(beyond), top, to, &floors)?);
            } else {
                warnings.extend(cam::adaptive_rough(&mut out, &mut stock, &body, &border, around, top, to, &floors)?);
            }
        }
        "parallel" => {
            needs(&[BALL, BULL])?;
            let whole = text(p, "area", "Geneigte Flächen") != "Geneigte Flächen";
            // Which cells a slope covers, and over which the cutter touches one.
            // The cutter touches a slope beside its axis, so its middle goes on past the slope's foot.
            let r = tool.diameter / 2.0;
            let area = [s.size[0] - r, s.size[1] - r, s.size[2] + r, s.size[3] + r];
            let cell = ((area[2] - area[0]).max(area[3] - area[1]) / 1000.0).max(0.1);
            let (nx, ny) = (((area[2] - area[0]) / cell) as usize + 1, ((area[3] - area[1]) / cell) as usize + 1);
            let (corner, mut covered, mut touching) = (if let Shape::Bull(c) = tool.form { c } else { r }, vec![false; nx * ny], vec![false; nx * ny]);
            let moved = |t: &[P2; 3], n: P2| {
                let flat = n[0].hypot(n[1]);
                t.map(|q| add(q, n, (r - corner) / flat + corner))
            };
            for (t, cells) in s.slopes.iter().flat_map(|(t, n)| [(*t, false), (moved(t, *n), true)]) {
                let cells = if cells { &mut touching } else { &mut covered };
                let lo = |k: usize| t[0][k].min(t[1][k]).min(t[2][k]);
                let hi = |k: usize| t[0][k].max(t[1][k]).max(t[2][k]);
                let at = |v: f64, k: usize, n: usize| (((v - area[k]) / cell).max(0.0) as usize).min(n - 1);
                for j in at(lo(1), 1, ny)..=at(hi(1), 1, ny) {
                    for i in at(lo(0), 0, nx)..=at(hi(0), 0, nx) {
                        let q = [area[0] + (i as f64 + 0.5) * cell, area[1] + (j as f64 + 0.5) * cell];
                        let inside = (0..3).fold(false, |f, k| f ^ crosses(t[k], t[(k + 1) % 3], q));
                        // Thin slivers count too.
                        if inside || (0..3).any(|k| point_seg(q, t[k], t[(k + 1) % 3]) < 0.75 * cell) {
                            cells[j * nx + i] = true;
                        }
                    }
                }
            }
            // Between the facets of a curved face, where they are seen from the cutter's middle.
            let near = within(&touching, nx, 0.15 * r / cell + 1.0);
            let floor = if whole { bottom } else { (s.lowest_slope - r).max(bottom) };
            let wanted = |q: P2| {
                let (x, y) = ((q[0] - area[0]) / cell, (q[1] - area[1]) / cell);
                if x < 0.0 || y < 0.0 || x as usize >= nx || y as usize >= ny {
                    return false;
                }
                let k = y as usize * nx + x as usize;
                let inside = whole && q[0] >= s.size[0] && q[0] <= s.size[2] && q[1] >= s.size[1] && q[1] <= s.size[3];
                // Beside a slope only where the cutter does not stand on something level.
                inside || covered[k] || near[k] && s.part.height(q, 1e-3, Shape::Flat, floor) < s.part.height(q, r, tool.form, floor) - 0.005
            };
            let angle = number(p, "angle", 0.0, -180.0, 180.0)?.to_radians();
            cam::parallel(&mut out, &s.part, area, angle, &wanted, floor)?;
        }
        k => return Err(format!("Unbekannter Schritt {k}")),
    }
    let missed = out.met.iter().filter(|m| !**m).count();
    if missed > 0 {
        warnings.push(format!("{missed} gewählte Ecke(n) werden nicht freigefräst: Dort ist keine Innenecke, oder der Fräser ist dafür zu groß oder kommt ohnehin ganz hinein"));
    }
    if !out.missed.is_empty() {
        warnings.push(format!("{} Innenecke(n) werden nicht freigefräst: Der Fräser ist dafür zu groß", out.missed.len()));
    }
    let (left, tab_top, freed) = (out.left, out.tab_top, std::mem::take(&mut out.freed));
    let (mut through, mut above) = (Vec::new(), Vec::new());
    for h in cam::harm(&freed, tool.diameter / 2.0, &start.freed, &s.part, bottom) {
        match h {
            cam::Harm::Through(p) => through.push(p),
            cam::Harm::Above(p) => above.push(p),
        }
    }
    for (places, what) in [(through, "schneidet der Fräser neben der Ecke durch eine dünne Wand oder über ihr Ende hinaus"), (above, "schneidet der Fräser auch in die Wand darüber")] {
        if let Some(p) = places.first() {
            warnings.push(format!("Freifräsen: An {} Stelle(n), zuerst bei X{:.1} Y{:.1} (Modell), {what}. Ein kleinerer Fräser nimmt weniger weg", places.len(), p[0], p[1]));
        }
    }
    let mut moves = std::mem::take(&mut out.moves);
    let cut_before = !moves.is_empty();
    if cut.finishes && !cut.roughs && slotted(&moves, &freed, &stock, tool) {
        warnings.push("hier steht noch volles Material: Zuerst schruppen, sonst schneidet der Fräser in voller Breite".into());
    }
    if matches!(kind, "parallel" | "chamfer") {
        // After roughing, its steps are left.
        let steps = bite(cut.step_down, tool.diameter / 2.0);
        // The upper edge of the chamfer being cut: the nearest of those with their lower edge as
        // far above the tip as this operation holds it.
        let below = number(p, "tip", 0.5, 0.0, 20.0)?;
        let above_slopes = |at: P2, z: f64| {
            let near = |c: &model::Chamfer| c.edge.iter().map(|e| point_seg(at, e.a, e.b)).fold(f64::MAX, f64::min);
            let mine = s.model.chamfers.iter().filter(|c| (c.low - below - z).abs() < 0.02).min_by(|a, b| near(a).total_cmp(&near(b)));
            mine.map_or(s.model.top, |c| c.high) + 0.3
        };
        let most = |at: P2, z: f64| if kind == "chamfer" { above_slopes(at, z) } else { z + steps };
        let deep = crate::review::plunges_in(&moves, &stock, tool.diameter / 2.0, &most);
        let first = if kind == "chamfer" { "Zuerst wegfräsen, was über der Fase steht" } else { "Davor \"Form grob fräsen\" ergänzen. Sind es dessen Stufen, dort unter \"Mehr Einstellungen\" die Zustellung verkleinern, bei \"Schonend (adaptiv)\" die feine" };
        if deep > tool.flute_length + 0.05 {
            return Err(format!("Der Fräser müsste {deep:.1} mm tief {SOLID}, seine Schneide ist nur {:.1} mm lang. {first}", tool.flute_length));
        }
        if deep > 0.0 {
            notes.push(format!("fräst bis {deep:.1} mm tief {SOLID}. {first}"));
        }
    }
    if flag(p, "rest", false) && !kind.starts_with("adaptive") {
        moves = crate::adaptive::rest(&moves, &freed, &mut stock, tool, s.safe, cut.plunge);
    }
    if moves.is_empty() && (cut_before || kind.starts_with("adaptive") && warnings.is_empty()) {
        return Err(format!("{GONE}, das dieser Fräser erreicht. Die Schritte davor haben es schon abgetragen"));
    }
    if moves.is_empty() {
        let why = if warnings.is_empty() { "Es wurde keine passende Geometrie gefunden".into() } else { warnings.join("; ") };
        return Err(why);
    }
    let lowest = moves.iter().map(|m| m.to()[2]).fold(f64::MAX, f64::min);
    if top - lowest > tool.reach + crate::auto::NOISE {
        let deep = top - lowest;
        return Err(format!("Hier geht es {deep:.1} mm tief, T{} ragt aber nur {:.1} mm aus der Spannmutter. Spann ihn weiter aus und trag das unter \"Meine Fräser\" bei Ausspannlänge ein, oder nimm einen Fräser mit mindestens {:.0} mm", tool.number, tool.reach, deep.ceil()));
    }
    if cut.step_down.min(top - lowest) > tool.flute_length + 1e-6 && tool.kind != DRILL && kind != "undercut" {
        return Err(format!("Die Zustellung ({:.2} mm) ist größer als die Schneidenlänge ({:.2} mm). Trag unter \"Mehr Einstellungen\" höchstens {:.1} mm Zustellung ein, oder 0 für den Wert des Fräsers", cut.step_down, tool.flute_length, tool.flute_length));
    }
    if top - lowest > tool.flute_length + 1e-6 && kind != "undercut" {
        warnings.push(format!("{:.1} mm tief bei {:.1} mm Schneidenlänge", top - lowest, tool.flute_length));
    }
    let name = op["name"].as_str().unwrap_or(kind).to_string();
    cam::check(&name, tool, &moves, &s.part, s.model.top, s.model.tolerance, (-cut.wall_stock).max(0.0), &freed)?;
    let outputs = [0, 1].map(|k| match text(p, OUTPUTS[k], "") {
        "An" => true,
        "Aus" => false,
        _ => s.outputs[k],
    });
    Ok(Path { name, tool: tool.clone(), moves, plunge: cut.plunge, warnings, notes, offset: number(p, "offset", 0.0, -5.0, 5.0)?, left, tab_top, freed, outputs })
}

/// The cells of a raster, `nx` a row, that are no more than `far` cells from a marked one.
fn within(marked: &[bool], nx: usize, far: f64) -> Vec<bool> {
    let n = far.ceil() as usize;
    let mut near = vec![false; marked.len()];
    for (j, row) in marked.chunks(nx).enumerate() {
        // The distance to the nearest marked cell of the row, from either side.
        let mut away = vec![usize::MAX; nx];
        for back in [false, true] {
            let mut last = usize::MAX;
            for i in 0..nx {
                let i = if back { nx - 1 - i } else { i };
                last = if row[i] { 0 } else { last.saturating_add(1) };
                away[i] = away[i].min(last);
            }
        }
        if !row.contains(&true) {
            continue;
        }
        for y in j.saturating_sub(n)..=(j + n).min(marked.len() / nx - 1) {
            let wide = (far * far - (y as f64 - j as f64).powi(2)).max(0.0).sqrt() as usize;
            (0..nx).filter(|i| away[*i] <= wide).for_each(|i| near[y * nx + i] = true);
        }
    }
    near
}

/// Whether a good part of the way runs through solid material. Corners are freed from it anyway.
fn slotted(moves: &[Move], freed: &[cam::Corner], stock: &Stock, tool: &Tool) -> bool {
    let r = tool.diameter / 2.0;
    let (mut all, mut deep) = (0, 0);
    let mut at = moves.first().map(Move::to).unwrap_or_default();
    for m in moves {
        let to = m.to();
        let seg = match m {
            Move::Rapid(_) => Seg { a: [to[0], to[1]], b: [to[0], to[1]], bulge: 0.0 },
            Move::Arc(_, c, cw, _) => cam::arc_seg(at, to, *c, *cw),
            Move::Line(..) => Seg { a: [at[0], at[1]], b: [to[0], to[1]], bulge: 0.0 },
        };
        at = to;
        if freed.iter().any(|k| k.holds(&seg)) {
            continue;
        }
        let n = (seg.len() / 2.0) as usize;
        for k in 0..n {
            all += 1;
            deep += usize::from(stock.engaged(seg.at((k as f64 + 0.5) / n as f64), r, to[2]) > 2.6);
        }
    }
    deep * 4 > all
}

fn run(s: &Setup, ops: &[Value], follow: bool, start: &mut Start) -> Vec<(String, Result<Path, String>)> {
    run_telling(s, ops, follow, start, &mut |_, _| ())
}

fn run_telling(s: &Setup, ops: &[Value], follow: bool, start: &mut Start, tell: &mut dyn FnMut(f64, &str)) -> Vec<(String, Result<Path, String>)> {
    let active: Vec<&Value> = ops.iter().filter(|o| o["on"] != false).collect();
    // The stock is only kept while something still asks for it.
    let last = if follow { active.len() } else { active.iter().rposition(|o| uses_stock(s, o)).unwrap_or(0) };
    if last > 0 || follow {
        start.stock.get_or_insert_with(|| whole_stock(s));
    }
    let mut out = Vec::new();
    let count = active.len() as f64;
    for (i, op) in active.into_iter().enumerate() {
        tell(i as f64 / count, text(op, "name", ""));
        let done = plan(s, op, start);
        if i >= last {
            start.stock = None;
        }
        if let Ok(path) = &done {
            start.after(s, op, path);
        }
        out.push((op["id"].as_str().unwrap_or_default().to_string(), done));
    }
    out
}

/// Calculates all active operations of a setup, in order.
pub fn plan_all(s: &Setup, ops: &[Value]) -> Vec<(String, Result<Path, String>)> {
    run(s, ops, false, &mut Start::default())
}

/// The same, and says before each one how much is done and which comes.
pub fn plan_telling(s: &Setup, ops: &[Value], tell: &mut dyn FnMut(f64, &str)) -> Vec<(String, Result<Path, String>)> {
    run_telling(s, ops, false, &mut Start::default(), tell)
}
