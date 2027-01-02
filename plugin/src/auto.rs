//! "Teil fräsen": chooses the operations and the cutters for a whole part, out of those the user has.

use crate::cam;
use crate::geom::*;
use crate::job::{self, Path, Setup, Start, EVERYTHING, INSIDE, OUTSIDE};
use crate::library::{self, BALL, BULL, DOVETAIL, DRILL, END, ENGRAVER, FACE, SPOT, TSLOT, V};
use crate::model::{Feature, Kind};
use crate::{review, text};
use serde_json::{json, Value};

/// What changing the cutter by hand and touching it off is worth in time, in minutes.
const CHANGE: f64 = 3.0;
/// What a place that stays unfinished is worth.
const OPEN: f64 = 60.0;
/// Below this a slope is the mesh's rounding, in mm².
const TINY: f64 = 1.0;
/// How far cut-outs go below the part, as the operations do on their own.
const THROUGH: f64 = 0.2;
/// Lengths that differ by less are the same.
pub const NOISE: f64 = 1e-3;

fn size(t: &Value, key: &str) -> f64 {
    t[key].as_f64().unwrap_or(0.0)
}

fn is(t: &Value, kind: &str) -> bool {
    text(t, "kind", "") == kind
}

/// The largest first.
fn of_kind<'a>(tools: &'a [Value], kind: &str) -> Vec<&'a Value> {
    let mut all: Vec<&Value> = tools.iter().filter(|t| is(t, kind)).collect();
    all.sort_by(|a, b| size(b, "diameter").total_cmp(&size(a, "diameter")));
    all
}

/// The cutters that clear and go around: torus cutters only where there is no end mill.
pub fn mills(tools: &[Value]) -> Vec<&Value> {
    let flat = of_kind(tools, END);
    if flat.is_empty() { of_kind(tools, BULL) } else { flat }
}

/// How well a tool does a feature.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fit {
    Whole,
    /// It does, but its cutting edges are shorter than the feature is deep.
    Short,
    /// So many mm² stay in narrow places.
    Partly(f64),
    /// It would have to stick out further than it does.
    Stubby,
    No,
}

/// How deep a feature is under the part's top, as it is cut.
pub fn depth(s: &Setup, f: &Feature) -> f64 {
    s.model.top - if matches!(f.kind, Kind::Cutout | Kind::Outline) { s.model.bottom - THROUGH } else { f.to }
}

/// How deep a tool gets: a shank wider than the cutter does not go in behind it.
pub fn length(t: &Value) -> f64 {
    let whole = t["reach"].as_f64().unwrap_or(f64::MAX);
    let wide = t["shank"].as_f64().is_some_and(|s| s > size(t, "diameter") + 1e-3);
    if wide { t["flute_length"].as_f64().map_or(whole, |l| l.min(whole)) } else { whole }
}

/// Whether a tool gets so deep. Heights carry the noise of turning the model.
pub fn reaches(t: &Value, deep: f64) -> bool {
    deep <= length(t) + NOISE
}

/// How deep a tool has to get for a feature: a drill's point goes through as well.
pub fn needs(s: &Setup, f: &Feature, t: &Value) -> f64 {
    depth(s, f) + if is(t, DRILL) && f.kind == Kind::Cutout { 0.3 * size(t, "diameter") } else { 0.0 }
}

pub fn suits(s: &Setup, f: &Feature, t: &Value) -> Fit {
    let (d, deep) = (size(t, "diameter"), depth(s, f));
    let fit = if is(t, DRILL) {
        let hole = f.kind != Kind::Outline && f.islands.is_empty() && !f.open.contains(&true);
        match f.contour.circle() {
            Some((_, r)) if hole && (2.0 * r - d).abs() < 0.051 => Fit::Whole,
            _ => return Fit::No,
        }
    } else {
        match cam::reach(f, d) {
            None => return Fit::No,
            Some(r) if r.left > 0.0 => Fit::Partly(r.left),
            Some(_) => Fit::Whole,
        }
    };
    if !reaches(t, needs(s, f, t)) {
        return Fit::Stubby;
    }
    if fit == Fit::Whole && t["flute_length"].as_f64().is_some_and(|l| l + NOISE < deep) { Fit::Short } else { fit }
}

/// Whether "pocket" clears a cut-out instead of going around it, as `job` has it.
fn cleared(f: &Feature, d: f64) -> bool {
    let b = f.contour.bbox();
    f.kind == Kind::Pocket || f.kind == Kind::Cutout && (b[2] - b[0]).min(b[3] - b[1]) <= 3.0 * d
}

/// About how long a mill takes for a feature, in minutes.
fn minutes(s: &Setup, f: &Feature, t: &Value) -> f64 {
    let value = |key: &str, other: f64| library::value(t, &s.material, key).unwrap_or(other);
    let (d, feed) = (size(t, "diameter"), value("feed", 1000.0));
    let low = if f.kind == Kind::Pocket { f.to } else { s.model.bottom };
    let levels = ((f.from.min(s.model.top) - low) / value("step_down", 1.0)).ceil().max(1.0);
    let way = if cleared(f, d) { f.contour.area() / (value("step_over", 40.0) / 100.0 * d) } else { f.contour.length() };
    way * levels / feed
}

/// Which tools do these features: each time the one that does most of them. Also those no tool does.
fn share_out<'a>(s: &Setup, mut open: Vec<usize>, tools: &[&'a Value]) -> (Vec<(&'a Value, Vec<usize>)>, Vec<usize>) {
    let mut out: Vec<(&Value, Vec<usize>)> = Vec::new();
    // First the tools that do it well, then those that do it somehow.
    for somehow in [false, true] {
        loop {
            let does = |t: &Value| -> Vec<usize> {
                let good = |i: &&usize| matches!(suits(s, &s.model.features[**i], t), Fit::Whole) || somehow && matches!(suits(s, &s.model.features[**i], t), Fit::Short);
                open.iter().filter(good).copied().collect()
            };
            // A drill before a mill that does as much, and a strong cutter before a thin one.
            let rank = |t: &Value, n: usize| (n, is(t, DRILL), size(t, "diameter"));
            let best = tools.iter().map(|t| (*t, does(t))).filter(|t| !t.1.is_empty()).max_by(|a, b| rank(a.0, a.1.len()).partial_cmp(&rank(b.0, b.1.len())).unwrap_or(std::cmp::Ordering::Equal));
            let Some((t, done)) = best else { break };
            open.retain(|i| !done.contains(i));
            match out.iter_mut().find(|o| o.0["number"] == t["number"]) {
                Some(o) => o.1.extend(done),
                None => out.push((t, done)),
            }
        }
    }
    // Where none gets everywhere, the one that leaves least.
    let mut none = Vec::new();
    for i in open {
        let left = |t: &Value| match suits(s, &s.model.features[i], t) {
            Fit::Partly(a) => Some(a),
            _ => None,
        };
        match tools.iter().filter_map(|t| Some((*t, left(t)?))).min_by(|a, b| a.1.total_cmp(&b.1)) {
            Some((t, _)) => match out.iter_mut().find(|o| o.0["number"] == t["number"]) {
                Some(o) => o.1.push(i),
                None => out.push((t, vec![i])),
            },
            None => none.push(i),
        }
    }
    (out, none)
}

/// The features to cut. A sheet that is no larger than a part with straight sides needs no way around it.
fn to_do(s: &Setup) -> Vec<usize> {
    let sheet = (s.stock[2] - s.stock[0]) * (s.stock[3] - s.stock[1]);
    (0..s.model.features.len()).filter(|i| !(s.cut_out && matches!(s.model.features[*i].kind, Kind::Outline | Kind::Cutout))).filter(|i| s.model.features[*i].kind != Kind::Outline || s.model.features[*i].contour.area() < sheet - TINY).collect()
}

/// A mill for most of the part, and the other tools with what they do.
struct Crew<'a> {
    main: &'a Value,
    others: Vec<(&'a Value, Vec<usize>)>,
}

/// Chooses them by about how long everything takes, with the changes.
fn crew<'a>(s: &Setup, tools: &'a [Value]) -> Result<Crew<'a>, String> {
    let all = mills(tools);
    let mut best: Option<(f64, Crew)> = None;
    for main in &all {
        let (mut cost, mut open) = (0.0, Vec::new());
        for i in to_do(s) {
            let f = &s.model.features[i];
            match suits(s, f, main) {
                Fit::Whole => cost += minutes(s, f, main),
                // Only a longer cutter does better.
                Fit::Short => cost += minutes(s, f, main) + CHANGE,
                Fit::Partly(_) if f.kind != Kind::Outline => {
                    cost += minutes(s, f, main);
                    open.push(i);
                }
                Fit::Partly(_) => cost += minutes(s, f, main) + CHANGE,
                // The part itself has to come out with this one.
                _ if f.kind == Kind::Outline => cost += 20.0 * OPEN,
                _ => open.push(i),
            }
        }
        let rest: Vec<&Value> = all.iter().copied().filter(|t| size(t, "diameter") < size(main, "diameter")).chain(of_kind(tools, DRILL)).collect();
        let (others, none) = share_out(s, open, &rest);
        for (t, list) in &others {
            cost += CHANGE + list.iter().filter(|_| !is(t, DRILL)).map(|i| minutes(s, &s.model.features[*i], t)).sum::<f64>();
        }
        cost += OPEN * none.len() as f64;
        if best.as_ref().is_none_or(|b| cost < b.0) {
            best = Some((cost, Crew { main, others }));
        }
    }
    best.map(|b| b.1).ok_or_else(|| "Dafür brauchst du mindestens einen Schaftfräser. Unter \"Meine Fräser\" einen anlegen oder als vorhanden markieren".into())
}

/// Whether a pointed cutter of the user's makes a chamfer in one pass.
fn bevels(t: &Value, c: &crate::model::Chamfer) -> bool {
    let wide = size(t, "tip") / 2.0 + (c.high - c.low) * c.angle.to_radians().tan();
    (size(t, "angle") / 2.0 - c.angle).abs() <= 0.1 && wide <= size(t, "diameter") / 2.0 + 1e-6
}

/// A slope this high is a face of its own and no broken edge, in mm.
const BEVEL: f64 = 3.0;

/// Whether it is a broken edge: low, and as steep as pointed cutters are. A long low ramp is a face.
pub fn breaks_edge(c: &crate::model::Chamfer) -> bool {
    c.high - c.low < BEVEL && c.angle <= 61.0
}

/// The leaning and curved faces that need a finishing pass: all that is not level, upright, or a
/// chamfer that a pointed cutter does.
fn shape(s: &Setup, pointed: &[&Value]) -> Vec<[[f64; 3]; 3]> {
    let cones: Vec<(P2, f64, f64)> = s.model.features.iter().filter(|f| f.kind == Kind::Pocket).filter_map(|f| f.contour.circle().map(|(c, r)| (c, r, f.to))).collect();
    let simple: Vec<_> = s.model.chamfers.iter().filter(|c| breaks_edge(c) || pointed.iter().any(|t| bevels(t, c))).collect();
    let mut out = Vec::new();
    let mut sum = 0.0;
    for t in &s.model.triangles {
        let (u, v) = ([0, 1, 2].map(|k| t[1][k] - t[0][k]), [0, 1, 2].map(|k| t[2][k] - t[0][k]));
        let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        let l = n[0].hypot(n[1]).hypot(n[2]);
        if l < 1e-6 || n[2] / l <= 0.02 || n[2] / l >= 0.99995 {
            continue;
        }
        let c = [0, 1, 2].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
        let p = [c[0], c[1]];
        // The point that a drill leaves, and what lies under something else.
        let hidden = cones.iter().any(|(o, r, to)| c[2] < *to && dist(p, *o) < *r) || s.part.height(p, 1e-3, crate::drop::Shape::Flat, f64::MIN) > c[2] + 0.1;
        let chamfer = || simple.iter().any(|k| {
            let wide = (k.high - k.low) * k.angle.to_radians().tan() + 0.1;
            t.iter().all(|q| q[2] > k.low - 0.02 && q[2] < k.high + 0.02 && k.edge.iter().any(|e| {
                let n = chords(e, 0.02);
                (0..n).any(|i| point_seg([q[0], q[1]], e.at(i as f64 / n as f64), e.at((i + 1) as f64 / n as f64)) < wide)
            }))
        });
        if !hidden && !chamfer() {
            sum += l / 2.0;
            out.push(*t);
        }
    }
    if sum > TINY { out } else { vec![] }
}

/// Where to rough before these faces are finished, or nowhere: a finishing cutter goes to its full
/// depth at once, which only a shallow slope allows.
fn rough_first(s: &Setup, shape: &[[[f64; 3]; 3]], ball: &Value) -> Option<&'static str> {
    let r = size(ball, "diameter") / 2.0;
    let most = job::bite(library::value(ball, &s.material, "step_down").unwrap_or(1.0), r);
    let deep = shape.iter().flatten().filter(|q| s.model.top - q[2] > most);
    let b = s.size;
    let mut area = None;
    for q in deep {
        // There the cutter comes into the margin around the part.
        if q[0] < b[0] + r || q[0] > b[2] - r || q[1] < b[1] + r || q[1] > b[3] - r {
            return Some(WHOLE_SHEET);
        }
        area = Some("Nur über dem Modell");
    }
    area
}

/// The operations for a part, and what calculating them gave.
pub struct Plan {
    pub ops: Vec<Value>,
    pub paths: Vec<Path>,
    /// What could not be done, for people.
    pub problems: Vec<String>,
    /// The places in `ops` of those that take too long to calculate now. They have no path.
    pub later: Vec<usize>,
}

fn step(kind: &str, name: &str, t: &Value, mut p: Value) -> Value {
    p["tool"] = json!(t["number"].to_string());
    p["auto"] = json!(true);
    json!({"kind": kind, "name": name, "on": true, "tool": t, "p": p})
}

/// Calculates one operation after the other, each on what the ones before have left.
struct Bench<'a> {
    s: &'a Setup,
    start: Start,
    plan: Plan,
    /// The finishing cut would have run into solid material.
    plunged: bool,
}

impl Bench<'_> {
    fn take(&mut self, op: Value, path: Path) {
        self.start.after(self.s, &op, &path);
        self.plan.ops.push(op);
        self.plan.paths.push(path);
    }
    /// One that is wanted, unless nothing is left for it.
    fn add_wanted(&mut self, op: Value) {
        match job::plan(self.s, &op, &self.start) {
            Ok(path) => self.take(op, path),
            Err(e) if e.contains(job::GONE) => {}
            Err(e) => self.plan.problems.push(format!("{}: {e}", text(&op, "name", ""))),
        }
    }
    fn add(&mut self, op: Value) {
        match job::plan(self.s, &op, &self.start) {
            Ok(path) => self.take(op, path),
            Err(e) => self.plan.problems.push(format!("{}: {e}", text(&op, "name", ""))),
        }
    }
    /// One that may have nothing to do after all.
    fn add_if_any(&mut self, op: Value) {
        if let Ok(path) = job::plan(self.s, &op, &self.start) {
            self.take(op, path);
        }
    }
    /// The one of several that leaves least, and the first that leaves nothing. Says whether there was one.
    fn add_best(&mut self, ops: Vec<Value>, late: &mut dyn FnMut() -> bool, left: &dyn Fn(&Bench, &Value, &Path) -> f64) -> bool {
        let mut best: Option<(f64, Value, Path)> = None;
        let mut why = None;
        for op in ops {
            match job::plan(self.s, &op, &self.start) {
                Ok(path) => {
                    let rest = left(self, &op, &path);
                    // Another cutter would run into the same solid material.
                    let solid = path.notes.iter().any(|n| n.contains(job::SOLID));
                    let done = rest <= 0.0 || solid || late();
                    if best.as_ref().is_none_or(|b| rest < b.0) {
                        best = Some((rest, op, path));
                    }
                    if done {
                        break;
                    }
                }
                Err(e) => {
                    let solid = e.contains(job::SOLID);
                    why = why.or(Some(format!("{}: {e}", text(&op, "name", ""))));
                    if solid {
                        break;
                    }
                }
            }
        }
        match best {
            Some((_, op, path)) => {
                self.plunged = path.notes.iter().any(|n| n.contains(job::SOLID));
                self.take(op, path);
                true
            }
            None => {
                self.plunged = why.as_ref().is_some_and(|w| w.contains(job::SOLID));
                self.plan.problems.extend(why);
                false
            }
        }
    }
}

/// The cutters for these undercuts, each time the one that makes most of them, the strongest first.
fn under_steps(s: &Setup, tools: &[Value], mut open: Vec<usize>) -> Vec<Value> {
    let mut left: Vec<&Value> = [DOVETAIL, TSLOT].iter().flat_map(|k| of_kind(tools, k)).collect();
    let mut out = Vec::new();
    while !open.is_empty() {
        let does = |t: &Value, i: usize| library::read(t).is_ok_and(|t| crate::under::fits(&s.model.undercuts[i], t.diameter / 2.0, t.form).is_ok());
        let count = |t: &Value| open.iter().filter(|i| does(t, **i)).count();
        let Some(k) = (0..left.len()).rev().max_by_key(|k| count(left[*k])).filter(|k| count(left[*k]) > 0) else { break };
        let t = left.remove(k);
        open.retain(|i| !does(t, *i));
        out.push(step("undercut", "Grat- und T-Nut", t, json!({"auto": true})));
    }
    out
}

const WHOLE_SHEET: &str = "Ganzes Rohteil";

/// The mill that roughs down to the lowest slope and pocket: the main one where it is long enough.
fn rougher<'a>(s: &Setup, shape: &[[[f64; 3]; 3]], main: &'a Value, tools: &'a [Value]) -> &'a Value {
    let pockets = s.model.features.iter().filter(|f| f.kind == Kind::Pocket).map(|f| f.to);
    let low = shape.iter().flatten().map(|q| q[2]).chain(pockets).fold(s.model.top, f64::min);
    let all = || std::iter::once(main).chain(mills(tools));
    let longest = || all().max_by(|a, b| length(a).total_cmp(&length(b)));
    all().find(|t| reaches(t, s.model.top - low)).or_else(longest).unwrap_or(main)
}

/// So many mm of finishing paths are calculated at once. The host stops what takes longer than
/// half a minute.
const AT_ONCE: f64 = 45_000.0;

/// Says that an operation is calculated later.
pub const LATER: &str = "wird beim Speichern berechnet, oder mit \"Neu berechnen\"";

/// Plans the whole part. `tools` are those the user has, `tabs` how many hold it in the sheet, and
/// `late` says when there is no time left for trying what is better.
pub fn plan(s: &Setup, tools: &[Value], tabs: usize, late: &mut dyn FnMut() -> bool) -> Result<Plan, String> {
    let crew = crew(s, tools)?;
    let pointed: Vec<&Value> = [V, ENGRAVER, SPOT].iter().flat_map(|k| of_kind(tools, k)).collect();
    let mut balls = of_kind(tools, BALL);
    if balls.is_empty() {
        balls = of_kind(tools, BULL);
    }
    let shape = shape(s, &pointed);
    let mut area = balls.first().and_then(|b| rough_first(s, &shape, b));
    let plan = loop {
        let b = attempt(s, tools, &crew, rougher(s, &shape, crew.main, tools), &pointed, if shape.is_empty() { &[] } else { &balls }, area, tabs, late);
        if !b.plunged || area == Some(WHOLE_SHEET) || late() {
            break b.plan;
        }
        area = Some(WHOLE_SHEET);
    };
    let mut plan = plan;
    for q in &plan.paths {
        plan.problems.extend(q.notes.iter().filter(|n| n.contains(job::SOLID)).map(|n| format!("{}: {n}", q.name)));
    }
    if !shape.is_empty() && balls.is_empty() {
        plan.problems.push("Für die geneigten und gewölbten Flächen fehlt dir ein Kugelfräser".into());
    }
    match (plan.ops.is_empty(), plan.problems.is_empty()) {
        (true, true) => Err("An diesem Teil ist von oben nichts zu fräsen".into()),
        (true, false) => Err(plan.problems.join(". ")),
        _ => Ok(plan),
    }
}

#[allow(clippy::too_many_arguments)]
fn attempt<'a>(s: &'a Setup, tools: &[Value], crew: &Crew, rougher: &Value, pointed: &[&Value], balls: &[&Value], area: Option<&str>, tabs: usize, late: &mut dyn FnMut() -> bool) -> Bench<'a> {
    let main = crew.main;
    let start = Start { stock: Some(job::whole_stock(s)), ..Start::default() };
    let mut b = Bench { s, start, plan: Plan { ops: vec![], paths: vec![], problems: vec![], later: vec![] }, plunged: false };
    let features = &s.model.features;
    if s.stock_top > s.model.top + 1e-3 {
        // A wide cutter is worth a change on a large sheet only.
        let value = |t: &Value, key: &str, other: f64| library::value(t, &s.material, key).unwrap_or(other);
        let sheet = (s.stock[2] - s.stock[0]) * (s.stock[3] - s.stock[1]);
        let time = |t: &Value| {
            let levels = ((s.stock_top - s.model.top) / value(t, "step_down", 1.0)).ceil().max(1.0);
            sheet * levels / (value(t, "step_over", 40.0) / 100.0 * size(t, "diameter") * value(t, "feed", 1000.0))
        };
        let wide = of_kind(tools, FACE).into_iter().min_by(|a, b| time(a).total_cmp(&time(b))).filter(|t| time(t) + CHANGE < time(main));
        b.add(step("face", "Oberfläche fräsen", wide.unwrap_or(main), json!({})));
    }
    // A floor that goes on under something else is no pocket to follow. Roughing goes around that.
    let odd = features.iter().any(|f| {
        let most = 0.3 * f.contour.area();
        f.kind == Kind::Pocket && needed(f) == 0.0 && mills(tools).iter().all(|t| matches!(suits(s, f, t), Fit::Partly(a) if a > most))
    });
    if odd {
        b.add_wanted(step("rough", "Form grob fräsen", rougher, json!({"area": WHOLE_SHEET, "wall_stock": 0, "floor_stock": 0})));
    } else if let Some(area) = area {
        b.add_wanted(step("rough", "Form grob fräsen", rougher, json!({"area": area})));
    }
    let d = size(main, "diameter");
    let fits = |f: &Feature, t: &Value| !matches!(suits(s, f, t), Fit::No | Fit::Stubby);
    if features.iter().any(|f| cleared(f, d) && fits(f, main)) {
        b.add_if_any(step("pocket", "Tasche fräsen", main, json!({"auto": true})));
    }
    // What holds the part and the pieces that are cut out. Lower than the part, or it would stay in the sheet.
    let high = s.model.top - s.model.bottom;
    let held = json!({"tabs": tabs, "tab_height": tab_height(high)});
    for (t, list) in &crew.others {
        if is(t, DRILL) {
            b.add_wanted(step("drill", "Löcher bohren", t, json!({"auto": true})));
            continue;
        }
        b.plan_rest(t, &held, list.iter().any(|i| cleared(&features[*i], size(t, "diameter"))), list.iter().any(|i| !cleared(&features[*i], size(t, "diameter"))));
    }
    // Its neck goes through what the steps before have opened.
    for op in under_steps(s, tools, (0..s.model.undercuts.len()).collect()) {
        b.add_wanted(op);
    }
    if !balls.is_empty() {
        let value = |t: &Value| library::value(t, &s.material, "step_over").unwrap_or(10.0) / 100.0 * size(t, "diameter");
        let length = |t: &Value| (s.size[2] - s.size[0]) * (s.size[3] - s.size[1]) / value(t);
        let mut sum = 0.0;
        let ops = balls.iter().take(3).take_while(|t| {
            sum += length(t);
            sum < AT_ONCE
        });
        let ops: Vec<Value> = ops.map(|t| step("parallel", "Form fein fräsen", t, json!({}))).collect();
        if ops.is_empty() {
            b.plan.later.push(b.plan.ops.len());
            b.plan.ops.push(step("parallel", "Form fein fräsen", balls[0], json!({})));
        } else {
            b.add_best(ops, late, &|b, _, path| {
                let Some(stock) = &b.start.stock else { return 0.0 };
                let mut stock = stock.clone();
                let _ = stock.cut(&path.tool, &path.moves);
                review::slopes(s, &stock).map_or(0.0, |l| l.0)
            });
        }
        if b.plunged && area != Some(WHOLE_SHEET) {
            return b;
        }
    } else {
        let mut angles: Vec<f64> = Vec::new();
        for c in s.model.chamfers.iter().filter(|c| pointed.iter().any(|t| bevels(t, c))) {
            if !angles.iter().any(|a| (a - c.angle).abs() < 0.1) {
                angles.push(c.angle);
            }
        }
        for a in angles {
            let ops: Vec<Value> = pointed.iter().filter(|t| (size(t, "angle") / 2.0 - a).abs() <= 0.1).map(|t| step("chamfer", "Kante anfasen", t, json!({"auto": true}))).collect();
            b.add_best(ops, late, &|b, op, _| {
                // Asked openly, it names each one that it cannot do.
                let mut open = op.clone();
                open["p"]["auto"] = json!(false);
                let angled = s.model.chamfers.iter().filter(|c| (c.angle - a).abs() >= 0.1).count();
                job::plan(s, &open, &b.start).map_or(f64::MAX, |p| p.warnings.len().saturating_sub(angled) as f64)
            });
        }
        b.plunged = false;
    }
    let outline = to_do(s).iter().any(|i| features[*i].kind == Kind::Outline);
    let inside = to_do(s).iter().map(|i| &features[*i]).any(|f| f.kind == Kind::Cutout && !cleared(f, d) && fits(f, main));
    let what = match (outline, inside) {
        (true, true) => EVERYTHING,
        (true, false) => OUTSIDE,
        (false, true) => INSIDE,
        (false, false) => return b,
    };
    let p = json!({"auto": true, "what": what, "tabs": held["tabs"], "tab_height": held["tab_height"]});
    // Where parts lie close together, a thin cutter still gets between them.
    let able = |t: &&&Value| size(t, "diameter") <= d && features.iter().filter(|f| f.kind == Kind::Outline).all(|f| fits(f, t));
    let mut order: Vec<&Value> = mills(tools).into_iter().filter(|t| t["number"] != main["number"]).collect();
    order.insert(0, main);
    let ops = order.iter().enumerate().filter(|(k, t)| *k == 0 || able(t)).map(|(_, t)| step("contour", "Ausschneiden", t, p.clone())).collect();
    let close = features.iter().filter(|f| f.kind == Kind::Outline).count() > 1;
    if !b.add_best(ops, late, &|_, _, _| 0.0) && close {
        b.plan.problems.push(format!("Liegen die Teile dort dicht nebeneinander, hilft mehr Abstand oder ein dünnerer Fräser mit mindestens {:.1} mm Schneidenlänge", s.model.top - s.model.bottom + THROUGH));
    }
    b.plunged = false;
    let narrow = features.iter().any(|f| f.kind == Kind::Outline && matches!(suits(s, f, main), Fit::Partly(_)));
    if let (true, true, Some(t)) = (outline, narrow, thinner(s, tools, d)) {
        b.add_if_any(around(s, t, &p));
    }
    b
}

/// How high tabs are in a part of this height.
fn tab_height(high: f64) -> f64 {
    if high > 4.0 { 2.0 } else { ((high * 5.0).round() / 10.0).max(0.1) }
}

/// The settings of a step that follows the walls of another one, `p`, whose tabs have to stay.
fn beside_tabs(s: &Setup, p: &Value, what: &str) -> Value {
    let same = |key: &str, other: f64| if p[key].is_null() { json!(other) } else { p[key].clone() };
    let mut q = json!({"auto": true, "rest": true, "what": what, "tabs": same("tabs", 0.0), "tab_height": same("tab_height", 2.0), "tab_width": same("tab_width", 6.0)});
    let spots = job::tabs_on(s, p, &|f| (f.kind == Kind::Outline) == (what == OUTSIDE));
    if !spots.is_empty() {
        q["tab_spots"] = json!(spots);
    }
    q
}

/// The mill that leaves least in the narrow places of the outlines, if it leaves less than one of `d`.
fn thinner<'a>(s: &Setup, tools: &'a [Value], d: f64) -> Option<&'a Value> {
    let outlines = || s.model.features.iter().filter(|f| f.kind == Kind::Outline);
    let rest = |d: f64| outlines().filter_map(|f| cam::reach(f, d)).map(|r| r.left).sum::<f64>();
    let able = |t: &&Value| size(t, "diameter") < d && outlines().all(|f| !matches!(suits(s, f, t), Fit::No | Fit::Stubby));
    let best = mills(tools).into_iter().filter(able).map(|t| (rest(size(t, "diameter")), t)).min_by(|a, b| a.0.total_cmp(&b.0))?;
    (best.0 < 0.8 * rest(d)).then_some(best.1)
}

/// Goes around the part once more where a larger cutter has left something. `p` is how that one
/// went, since its tabs have to stay.
fn around(s: &Setup, t: &Value, p: &Value) -> Value {
    step("contour", "Außenkontur (Rest)", t, beside_tabs(s, p, OUTSIDE))
}

impl Bench<'_> {
    /// Goes over pockets, and along cut-outs, with a cutter for what a larger one has left.
    fn plan_rest(&mut self, t: &Value, held: &Value, pockets: bool, around: bool) {
        for mut op in rest_steps(self.s, t, held, pockets, around) {
            // Nothing to call a rest yet.
            if self.plan.ops.iter().all(|o| !["rough", "pocket"].contains(&text(o, "kind", ""))) {
                op["name"] = json!(if op["kind"] == "pocket" { "Tasche fräsen" } else { "Ausschnitte fräsen" });
            }
            self.add_if_any(op);
        }
    }
}

/// `held` has the tabs that hold what is cut out.
fn rest_steps(s: &Setup, t: &Value, held: &Value, pockets: bool, around: bool) -> Vec<Value> {
    let mut out = Vec::new();
    if pockets {
        out.push(step("pocket", "Tasche fräsen (Rest)", t, json!({"auto": true, "rest": true})));
    }
    if around {
        out.push(step("contour", "Ausschnitte (Rest)", t, beside_tabs(s, held, INSIDE)));
    }
    out
}

/// The next smaller mill that gets further into sharp inner corners than the ones used, how many
/// corners that are, and the radius they have until then.
pub fn sharper<'a>(s: &Setup, paths: &[Path], tools: &'a [Value]) -> Option<(&'a Value, usize, f64)> {
    let used = paths.iter().filter(|q| [END, BULL].contains(&q.tool.kind.as_str())).map(|q| q.tool.diameter).fold(f64::MAX, f64::min);
    let sharp = |f: &Feature, d: f64| cam::reach(f, d).map_or(0, |r| r.corners);
    let count = |t: &Value| {
        let d = size(t, "diameter");
        to_do(s).iter().map(|i| &s.model.features[*i]).filter(|f| matches!(suits(s, f, t), Fit::Whole | Fit::Short | Fit::Partly(_))).map(|f| sharp(f, d)).sum::<usize>()
    };
    let smaller = mills(tools).into_iter().filter(|t| size(t, "diameter") <= 0.75 * used);
    smaller.map(|t| (t, count(t), used / 2.0)).find(|t| t.1 > 0)
}

/// Operations for what a program leaves, each with the place where it belongs.
pub fn rework(s: &Setup, ops: &[Value], paths: &[Path], left: &review::Left, tools: &[Value]) -> Result<Vec<(usize, Value)>, String> {
    // Before the part is cut out.
    let out = ops.iter().position(|o| o["kind"] == "contour" && o["on"] != false).unwrap_or(ops.len());
    let cut = ops.iter().rposition(|o| o["kind"] == "contour" && o["on"] != false);
    let inside = ops.iter().rposition(|o| o["kind"] == "contour" && o["on"] != false && text(&o["p"], "what", OUTSIDE) != OUTSIDE).or(cut);
    // A step for the cut-outs alone finds none left once a thinner cutter has been around them.
    let after = out + usize::from(ops.get(out).is_some_and(|o| o["p"]["what"] == INSIDE));
    let placed = |o: Value| (if o["kind"] == "contour" { after } else { out }, o);
    let held = inside.map_or_else(|| json!({"tabs": 4, "tab_height": tab_height(s.model.top - s.model.bottom)}), |i| ops[i]["p"].clone());
    let open: Vec<usize> = left.open.iter().map(|g| g.feature).filter(|i| s.model.features[*i].kind != Kind::Outline).collect();
    let all: Vec<&Value> = mills(tools).into_iter().chain(of_kind(tools, DRILL)).collect();
    let (crew, _) = share_out(s, open, &all);
    let mut steps: Vec<(usize, Value)> = Vec::new();
    // A mill that leaves no less than one that has been there already is of no use.
    let useful = |t: &Value, i: &usize| {
        let f = &s.model.features[*i];
        let Fit::Partly(a) = suits(s, f, t) else { return true };
        let low = if f.kind == Kind::Cutout { s.model.bottom } else { f.to };
        // Not on its way to something deeper inside.
        let deeper = |p: P2| s.model.features.iter().any(|g| g.to < f.to - 0.05 && g.kind != Kind::Outline && g.contour.contains(p));
        let been = |q: &Path| q.moves.iter().any(|m| {
            let p = m.to();
            let at = if f.kind == Kind::Cutout { p[2] < low + 0.05 } else { (p[2] - low).abs() < 0.05 };
            at && !matches!(m, cam::Move::Rapid(_)) && f.contour.contains([p[0], p[1]]) && !deeper([p[0], p[1]])
        });
        !paths.iter().filter(|q| [END, BULL].contains(&q.tool.kind.as_str())).any(|q| cam::reach(f, q.tool.diameter).is_some_and(|r| a > 0.8 * r.left) && been(q))
    };
    for (t, mut list) in crew {
        list.retain(|i| useful(t, i));
        if list.is_empty() {
            continue;
        }
        if is(t, DRILL) {
            steps.push((out, step("drill", "Löcher bohren", t, json!({"auto": true}))));
            continue;
        }
        let pocket = |i: &usize| cleared(&s.model.features[*i], size(t, "diameter"));
        steps.extend(rest_steps(s, t, &held, list.iter().any(pocket), !list.iter().all(pocket)).into_iter().map(placed));
    }
    steps.extend(under_steps(s, tools, left.undercuts.clone()).into_iter().map(placed));
    if let (Some(cut), true) = (cut, left.open.iter().any(|g| g.edge && s.model.features[g.feature].kind == Kind::Outline)) {
        if let Some(t) = thinner(s, tools, size(&ops[cut]["tool"], "diameter")) {
            steps.push((cut + 1, around(s, t, &ops[cut]["p"])));
        }
    }
    if steps.is_empty() {
        let Some((t, _, _)) = sharper(s, paths, tools) else {
            return Ok(steps);
        };
        let sharp = |f: &&Feature| cam::reach(f, size(t, "diameter")).is_some_and(|r| r.corners > 0);
        let list: Vec<&Feature> = s.model.features.iter().filter(sharp).collect();
        let inner = |f: &&&Feature| f.kind != Kind::Outline;
        steps.extend(rest_steps(s, t, &held, list.iter().filter(inner).any(|f| cleared(f, size(t, "diameter"))), list.iter().filter(inner).any(|f| !cleared(f, size(t, "diameter")))).into_iter().map(placed));
        // Around the part there is room for a thin cutter only once the large one has been there.
        if let (Some(cut), true) = (cut, list.iter().any(|f| f.kind == Kind::Outline)) {
            steps.push((cut + 1, around(s, t, &ops[cut]["p"])));
        }
    }
    steps.sort_by_key(|k| k.0);
    Ok(steps)
}

/// The largest usual mill that does a feature wholly, or 0.
pub fn needed(f: &Feature) -> f64 {
    const SIZES: [f64; 13] = [12.0, 10.0, 8.0, 6.0, 5.0, 4.0, 3.0, 2.5, 2.0, 1.5, 1.0, 0.8, 0.5];
    SIZES.into_iter().find(|d| cam::reach(f, *d).is_some_and(|r| r.left == 0.0)).unwrap_or(0.0)
}
