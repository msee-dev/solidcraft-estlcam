//! Setups and operations as they are kept in the design, and their toolpaths.

use crate::cam::{self, Cut, Move, Out, Tool};
use crate::drop::{Part, Shape};
use crate::library::{self, BALL, BULL, DRILL, END, ENGRAVER, FACE, SPOT, V};
use crate::geom::*;
use crate::sim::Stock;
use crate::model::{self, Feature, Frame, Kind, Model, Run};
use crate::{flag, number, text};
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
    pub zero: [f64; 3],
    /// Triangles that are neither flat nor upright, seen from above.
    slopes: Vec<[P2; 3]>,
    pub lowest_slope: f64,
    pub material: String,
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
            slopes.push(t.map(|q| [q[0], q[1]]));
            lowest_slope = t.iter().fold(lowest_slope, |z, q| z.min(q[2]));
        }
    }
    let side = number(p, "stock_side", 5.0, 0.0, 500.0)?;
    let stock = [size[0] - side, size[1] - side, size[2] + side, size[3] + side];
    let stock_top = model.top + number(p, "stock_top", 0.0, 0.0, 200.0)?;
    let safe = stock_top + number(p, "safe", 5.0, 0.5, 200.0)?;
    let change = safe.max(stock_top + number(p, "change_z", 0.0, 0.0, 500.0)?);
    let stop = text(p, "change", "M06") == "M00";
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
    Ok(Setup { part, frame, size, stock, stock_top, safe, change, stop, zero: [xy[0], xy[1], z], slopes, lowest_slope, material: text(p, "material", "").into(), model })
}

fn rect(b: [f64; 4]) -> Loop {
    let p = [[b[0], b[1]], [b[2], b[1]], [b[2], b[3]], [b[0], b[3]]];
    Loop((0..4).map(|i| Seg { a: p[i], b: p[(i + 1) % 4], bulge: 0.0 }).collect())
}

/// A calculated operation.
pub struct Path {
    pub name: String,
    pub tool: Tool,
    pub moves: Vec<Move>,
    pub plunge: f64,
    pub warnings: Vec<String>,
}

fn near_loop(l: &Loop, p: P2) -> f64 {
    let q = l.points(0.01);
    (0..q.len()).map(|i| point_seg(p, q[i], q[(i + 1) % q.len()])).fold(f64::MAX, f64::min)
}

/// The picked points, in the setup's frame.
fn picks(s: &Setup, p: &Value) -> Vec<[f64; 3]> {
    let point = |v: &Value| {
        let a = v["point"].as_array()?;
        Some(s.frame.map([a.first()?.as_f64()?, a.get(1)?.as_f64()?, a.get(2)?.as_f64()?]))
    };
    p["picks"].as_array().map(|a| a.iter().filter_map(point).collect()).unwrap_or_default()
}

/// The features that `wanted` takes, or with geometry picked, those the picks lie on.
fn chosen<'a>(s: &'a Setup, p: &Value, wanted: &dyn Fn(&Feature) -> bool) -> Result<Vec<&'a Feature>, String> {
    let points = picks(s, p);
    let count = p["picks"].as_array().map_or(0, Vec::len);
    if count == 0 {
        return Ok(s.model.features.iter().filter(|f| wanted(f)).collect());
    }
    let mut out: Vec<&Feature> = Vec::new();
    let mut lost = count - points.len();
    for q in points {
        let at = [q[0], q[1]];
        let on_wall = |f: &&Feature| q[2] > f.to - 0.01 && (near_loop(&f.contour, at) < 0.05 || f.islands.iter().any(|i| near_loop(i, at) < 0.05));
        let on_floor = |f: &&Feature| f.kind == Kind::Pocket && (q[2] - f.to).abs() < 0.01 && f.contour.contains(at) && !f.islands.iter().any(|i| i.contains(at));
        let hits: Vec<&Feature> = s.model.features.iter().filter(on_floor).collect();
        // A wall may bound several: the deepest one that starts there.
        let hits = if hits.is_empty() { s.model.features.iter().filter(on_wall).min_by(|a, b| (q[2] - a.to).total_cmp(&(q[2] - b.to))).into_iter().collect() } else { hits };
        if hits.is_empty() {
            lost += 1;
        }
        for f in hits {
            if !out.iter().any(|o| std::ptr::eq(*o, f)) {
                out.push(f);
            }
        }
    }
    if lost > 0 {
        return Err(format!("{lost} gewählte Stelle(n) gehören zu keiner fräsbaren Kontur. Bitte Boden, Wand oder untere Kante neu wählen"));
    }
    Ok(out)
}

fn title(f: &Feature, top: f64) -> String {
    let b = f.contour.bbox();
    let size = match f.contour.circle() {
        Some((_, r)) => format!("D{:.2}", 2.0 * r),
        None => format!("{:.1} x {:.1}", b[2] - b[0], b[3] - b[1]),
    };
    format!("{size}, {:.2} tief", top - f.to)
}

/// Reads how an operation cuts; 0 takes the tool's value for the setup's material.
fn read_cut(s: &Setup, p: &Value, tool: &Value, top: f64, adaptive: bool) -> Result<Cut, String> {
    let own = |key: &str, max: f64, default: f64| -> Result<f64, String> {
        let v = number(p, key, 0.0, 0.0, max)?;
        Ok(if v > 0.0 { v } else { library::value(tool, &s.material, key).unwrap_or(default).min(max) })
    };
    let mut t = library::read(tool)?;
    t.rpm = own("rpm", 100000.0, 18000.0)? as u32;
    let finish = flag(p, "finish", false).then(|| number(p, "finish_stock", 0.3, 0.01, 5.0)).transpose()?;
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
        wall_stock: number(p, "wall_stock", 0.0, 0.0, 20.0)?,
        floor_stock: number(p, "floor_stock", 0.0, 0.0, 20.0)?,
        finish,
        ramp: number(p, "ramp", 3.0, 0.5, 45.0)?.to_radians().tan(),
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

/// What the operations before leave: whether one has taken the stock down to the part's top, and
/// what still stands, where it matters.
#[derive(Default)]
pub struct Start {
    pub faced: bool,
    pub stock: Option<Stock>,
}

/// Whether an operation depends on what the ones before have cut.
pub fn uses_stock(op: &Value) -> bool {
    text(op, "kind", "").starts_with("adaptive") || flag(&op["p"], "rest", false)
}

pub fn whole_stock(s: &Setup) -> Stock {
    Stock::new(s.stock, 0.0, s.stock_top, s.model.bottom, 1000)
}

/// What the active ones of `before` leave for `op`.
pub fn start(s: &Setup, before: &[Value], op: &Value) -> Start {
    let mut start = Start::default();
    if uses_stock(op) {
        run(s, before, true, &mut start);
    } else {
        start.faced = before.iter().any(|o| o["kind"] == "face" && o["on"] != false && o["error"].is_null());
    }
    start
}

/// Calculates one operation.
pub fn plan(s: &Setup, op: &Value, start: &Start) -> Result<Path, String> {
    let faced = start.faced;
    let p = &op["p"];
    let kind = op["kind"].as_str().unwrap_or_default();
    let top = if faced { s.model.top } else { s.stock_top };
    let cut = read_cut(s, p, &op["tool"], top, kind.starts_with("adaptive"))?;
    let (bottom, tool) = (s.model.bottom, &cut.tool);
    let needs = |kinds: &[&str]| if kinds.contains(&tool.kind.as_str()) { Ok(()) } else { Err(format!("Diese Operation braucht: {}", kinds.join(" oder "))) };
    // Features that begin at the part's top begin at the stock's.
    let from = |f: &Feature| if f.from >= s.model.top - 1e-3 { top } else { f.from };
    let mut warnings: Vec<String> = Vec::new();
    let mut out = Out::new(&cut, [s.zero[0], s.zero[1]]);
    let mut stock = if uses_stock(op) { start.stock.clone().unwrap_or_else(|| whole_stock(s)) } else { Stock::new(s.stock, 0.0, top, bottom, 1) };
    // Open sides reach past the sheet when it is no larger than the part.
    let open_by = if s.stock[0] > s.size[0] - 0.5 { tool.diameter + 1.0 } else { 0.0 };
    match kind {
        "face" => {
            needs(&[END, FACE, BULL])?;
            if s.stock_top - s.model.top < 1e-3 {
                return Err("Im Setup ist kein Aufmaß oben eingetragen, es gibt nichts plan zu fräsen".into());
            }
            cam::face(&mut out, rect(s.stock), s.stock_top, s.model.top + cut.floor_stock);
        }
        "pocket" | "adaptive2d" => {
            needs(&[END, BULL])?;
            let small = |f: &Feature| {
                let b = f.contour.bbox();
                (b[2] - b[0]).min(b[3] - b[1]) <= 3.0 * tool.diameter
            };
            let mut list = chosen(s, p, &|f| f.kind == Kind::Pocket || f.kind == Kind::Cutout && small(f))?;
            if list.iter().any(|f| f.kind == Kind::Outline) {
                return Err("Die Außenkontur ist keine Tasche. Dafür gibt es \"2D-Kontur\"".into());
            }
            // Floors that others start from come first; then the nearest.
            while !list.is_empty() {
                let highest = list.iter().map(|f| f.from).fold(f64::MIN, f64::max);
                let gap = |f: &Feature| dist(f.contour.0[0].a, [out.at[0], out.at[1]]);
                let i = (0..list.len()).filter(|&i| list[i].from > highest - 1e-3).min_by(|a, b| gap(list[*a]).total_cmp(&gap(list[*b]))).unwrap_or(0);
                let f = list.swap_remove(i);
                let done = if kind == "pocket" { cam::pocket(&mut out, f, from(f), bottom) } else { cam::adaptive_pocket(&mut out, &mut stock, f, from(f), bottom, open_by) };
                match done {
                    Ok(w) => warnings.extend(w.into_iter().map(|w| format!("{}: {w}", title(f, s.model.top)))),
                    Err(e) => warnings.push(format!("{}: {e}", title(f, s.model.top))),
                }
            }
        }
        "contour" => {
            needs(&[END, BULL])?;
            if cut.tabs > 0 && cut.tab_height >= s.model.top - bottom {
                return Err("Die Haltestege müssen niedriger sein als das Teil".into());
            }
            let mut list = chosen(s, p, &|f| f.kind == Kind::Outline)?;
            if list.is_empty() {
                return Err("Das Teil hat unten keine ebene Fläche, von der eine Außenkontur ausgeht".into());
            }
            // Inside before outside, while the part is still held.
            list.sort_by_key(|f| f.kind == Kind::Outline);
            for f in list {
                match cam::contour(&mut out, f, from(f), bottom, &s.part) {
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
            let mut list = chosen(s, p, &fits)?;
            if list.iter().any(|f| !round(f)) {
                return Err("Eine gewählte Kontur ist kein rundes Loch".into());
            }
            if let Some(f) = list.iter().find(|f| !spot && f.contour.circle().is_some_and(|(_, r)| 2.0 * r < tool.diameter - 0.051)) {
                return Err(format!("Der Bohrer D{:.2} ist größer als das Loch ({})", tool.diameter, title(f, s.model.top)));
            }
            while !list.is_empty() {
                let gap = |f: &Feature| f.contour.circle().map_or(0.0, |(c, _)| dist(c, [out.at[0], out.at[1]]));
                let i = (0..list.len()).min_by(|a, b| gap(list[*a]).total_cmp(&gap(list[*b]))).unwrap_or(0);
                let f = list.swap_remove(i);
                let Some((c, _)) = f.contour.circle() else { continue };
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
                    warnings.push(e);
                }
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
            let border = if around { rect(s.stock) } else { rect(s.size) };
            if kind == "rough" {
                cam::rough(&mut out, &s.model.triangles, &border, around, top, to, &floors)?;
            } else {
                warnings.extend(cam::adaptive_rough(&mut out, &mut stock, &s.model.triangles, &border, around, top, to, &floors)?);
            }
        }
        "parallel" => {
            needs(&[BALL, BULL])?;
            let whole = text(p, "area", "Geneigte Flächen") != "Geneigte Flächen";
            // Which cells a slope covers.
            let cell = ((s.size[2] - s.size[0]).max(s.size[3] - s.size[1]) / 1000.0).max(0.1);
            let (nx, ny) = (((s.size[2] - s.size[0]) / cell) as usize + 1, ((s.size[3] - s.size[1]) / cell) as usize + 1);
            let mut covered = vec![whole; nx * ny];
            for t in s.slopes.iter().filter(|_| !whole) {
                let lo = |k: usize| t[0][k].min(t[1][k]).min(t[2][k]);
                let hi = |k: usize| t[0][k].max(t[1][k]).max(t[2][k]);
                let at = |v: f64, k: usize, n: usize| (((v - s.size[k]) / cell).max(0.0) as usize).min(n - 1);
                for j in at(lo(1), 1, ny)..=at(hi(1), 1, ny) {
                    for i in at(lo(0), 0, nx)..=at(hi(0), 0, nx) {
                        let q = [s.size[0] + (i as f64 + 0.5) * cell, s.size[1] + (j as f64 + 0.5) * cell];
                        let inside = (0..3).fold(false, |f, k| f ^ crosses(t[k], t[(k + 1) % 3], q));
                        // Thin slivers count too.
                        if inside || (0..3).any(|k| point_seg(q, t[k], t[(k + 1) % 3]) < 0.75 * cell) {
                            covered[j * nx + i] = true;
                        }
                    }
                }
            }
            let wanted = |q: P2| {
                let (x, y) = ((q[0] - s.size[0]) / cell, (q[1] - s.size[1]) / cell);
                x >= 0.0 && y >= 0.0 && (x as usize) < nx && (y as usize) < ny && covered[y as usize * nx + x as usize]
            };
            let angle = number(p, "angle", 0.0, -180.0, 180.0)?.to_radians();
            let floor = if whole { bottom } else { s.lowest_slope };
            cam::parallel(&mut out, &s.part, s.size, angle, &wanted, floor)?;
        }
        k => return Err(format!("Unbekannte Operation {k}")),
    }
    let mut moves = std::mem::take(&mut out.moves);
    let cut_before = !moves.is_empty();
    if flag(p, "rest", false) && !kind.starts_with("adaptive") {
        moves = crate::adaptive::rest(&moves, &mut stock, tool, s.safe, cut.plunge);
    }
    if moves.is_empty() && (cut_before || kind.starts_with("adaptive") && warnings.is_empty()) {
        return Err("Es ist kein Material mehr da, das dieser Fräser erreicht. Die Operationen davor haben es schon abgetragen".into());
    }
    if moves.is_empty() {
        let why = if warnings.is_empty() { "Es wurde keine passende Geometrie gefunden".into() } else { warnings.join("; ") };
        return Err(why);
    }
    let lowest = moves.iter().map(|m| m.to()[2]).fold(f64::MAX, f64::min);
    if top - lowest > tool.reach {
        return Err(format!("{:.1} mm tief, aber das Werkzeug ist nur {:.1} mm ausgespannt", top - lowest, tool.reach));
    }
    if cut.step_down.min(top - lowest) > tool.flute_length + 1e-6 && tool.kind != DRILL {
        return Err(format!("Die Zustellung ({:.2} mm) ist größer als die Schneidenlänge ({:.2} mm)", cut.step_down, tool.flute_length));
    }
    if top - lowest > tool.flute_length + 1e-6 {
        warnings.push(format!("{:.1} mm tief bei {:.1} mm Schneidenlänge", top - lowest, tool.flute_length));
    }
    let name = op["name"].as_str().unwrap_or(kind).to_string();
    cam::check(&name, tool, &moves, &s.part, s.model.top, s.model.tolerance)?;
    Ok(Path { name, tool: tool.clone(), moves, plunge: cut.plunge, warnings })
}

fn run(s: &Setup, ops: &[Value], follow: bool, start: &mut Start) -> Vec<(String, Result<Path, String>)> {
    let active: Vec<&Value> = ops.iter().filter(|o| o["on"] != false).collect();
    // The stock is only kept while something still asks for it.
    let last = if follow { active.len() } else { active.iter().rposition(|o| uses_stock(o)).unwrap_or(0) };
    if last > 0 || follow {
        start.stock.get_or_insert_with(|| whole_stock(s));
    }
    let mut out = Vec::new();
    for (i, op) in active.into_iter().enumerate() {
        let done = plan(s, op, start);
        start.faced |= op["kind"] == "face" && done.is_ok();
        if let (Ok(path), Some(stock), true) = (&done, &mut start.stock, i < last) {
            // Rapid moves into material are reported before the program is written.
            let _ = stock.cut(&path.tool, &path.moves);
        }
        out.push((op["id"].as_str().unwrap_or_default().to_string(), done));
    }
    out
}

/// Calculates all active operations of a setup, in order.
pub fn plan_all(s: &Setup, ops: &[Value]) -> Vec<(String, Result<Path, String>)> {
    run(s, ops, false, &mut Start::default())
}
