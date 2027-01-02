//! Sliding dovetails and T-slots: cutters that are widest at their end, under the part's walls.

use crate::cam::{loops, offsets, run_out, Out, FIT};
use crate::drop::{Part, Shape as Form};
use crate::geom::*;
use crate::model::Undercut;
use crate::sim::Stock;
use cavalier_contours::shape_algorithms::Shape;

/// Why no place was found to let the cutter down.
pub const NO_WAY_IN: &str = "Der Fräser kommt nicht hinein";

/// Whether a cutter of this form and radius can make an undercut, or why not.
pub fn fits(u: &Undercut, r: f64, form: Form) -> Result<(), String> {
    let Form::Under { slope, height, neck } = form else { return Err("Das braucht einen Schwalbenschwanz- oder T-Nutfräser".into()) };
    let (flat, steep) = u.angles();
    let (own, deep, high) = (slope.atan().to_degrees(), u.deep(), u.height());
    if steep - flat > 0.2 {
        return Err("die Wände haben verschiedene Winkel".into());
    }
    if steep > 0.0 && own == 0.0 {
        return Err(format!("dafür braucht es einen Schwalbenschwanzfräser mit {steep:.1}°"));
    }
    if steep == 0.0 && own > 0.0 {
        return Err("dafür braucht es einen T-Nutfräser".into());
    }
    if (own - steep).abs() > 0.11 {
        return Err(format!("die Flanken haben {steep:.1}°, der Fräser {own:.1}°"));
    }
    if steep > 0.0 && height < high - 0.01 {
        return Err(format!("sie ist {high:.1} mm tief, die Schneide nur {height:.1} mm lang"));
    }
    if steep == 0.0 && height > high + 1e-3 {
        return Err(format!("der Hohlraum ist {high:.1} mm hoch, die Schneide {height:.1} mm"));
    }
    if steep == 0.0 && deep > r - neck + 0.01 {
        return Err(format!("sie reicht {deep:.1} mm unter den Rand, der Fräser mit seinem Hals nur {:.1} mm", r - neck));
    }
    let wide = offsets(&region(u, 2.0 * r).ok_or("ihr Rand ist zu verwinkelt")?, r - FIT);
    if loops(&wide).is_empty() {
        return Err(format!("sie ist schmaler als der Fräser mit {:.1} mm", 2.0 * r));
    }
    Ok(())
}

/// The undercut for people.
pub fn title(u: &Undercut, top: f64) -> String {
    let (_, angle) = u.angles();
    let what = if angle > 0.0 { format!("Schwalbenschwanz {angle:.0}°") } else { "T-Nut".into() };
    format!("{what}, {:.2} tief", top - u.to)
}

/// The widest cutter that gets in, up to 60 mm.
pub fn width(u: &Undercut) -> f64 {
    let (mut lo, mut hi) = (0.0, 60.0);
    while hi - lo > 0.02 {
        let d = (lo + hi) / 2.0;
        let fits = region(u, 2.0 * d).is_some_and(|s| !loops(&offsets(&s, d / 2.0 - FIT)).is_empty());
        if fits { lo = d } else { hi = d }
    }
    lo
}

/// The floor, with its open sides moved out by `by`.
fn region(u: &Undercut, by: f64) -> Option<Shape<f64>> {
    let open: Vec<bool> = u.sides[0].iter().map(|s| s.open).collect();
    let outer = run_out(&u.borders[0], &open, by)?;
    Some(Shape::from_plines(std::iter::once(&outer).chain(&u.borders[1..]).map(Loop::to_pline)))
}

/// Cuts along all walls of an undercut, the open sides moved out by `by`. Comes in and leaves only
/// where nothing stands. Returns what stays.
pub fn cut(out: &mut Out, u: &Undercut, by: f64, stock: &Stock, part: &Part) -> Result<Vec<String>, String> {
    let c = out.c;
    let r = c.tool.diameter / 2.0;
    let Form::Under { slope, height, .. } = c.tool.form else { return Err("Das braucht einen Schwalbenschwanz- oder T-Nutfräser".into()) };
    let shape = region(u, by).ok_or("ihr Rand ist zu verwinkelt")?;
    let keep = r - FIT + c.wall_stock;
    if loops(&offsets(&shape, keep)).is_empty() {
        return Err(format!("sie ist schmaler als der Fräser mit {:.1} mm", 2.0 * r));
    }
    // A T-slot higher than the cutter takes several passes above each other.
    let most = u.to + if slope > 0.0 { 0.0 } else { (u.height() - height).max(0.0) };
    let steps = ((most - u.to) / (0.9 * height) - 1e-6).ceil().max(0.0) as usize;
    let levels = (0..=steps).map(|k| u.to + (most - u.to) * k as f64 / steps.max(1) as f64);
    // Sideways it gets in under the wall in steps.
    let deep = u.deep();
    let times = (deep / c.step_over.max(0.05)).ceil().clamp(1.0, 200.0) as usize;
    let mut warnings = Vec::new();
    for (level, z) in levels.enumerate() {
        let mut done: Vec<Vec<P2>> = Vec::new();
        for k in (0..times).rev() {
            let by = keep + deep * k as f64 / times as f64;
            for l in loops(&offsets(&shape, by)).into_iter().filter(|l| l.length() > 1e-3) {
                let l = if c.climb { l } else { l.reversed() };
                for way in stretches(&l, stock, part, r, z)? {
                    let points: Vec<P2> = Loop(way.clone()).0.iter().flat_map(|s| {
                        let n = chords(s, 0.01).max((s.len() / 2.0).ceil() as usize);
                        (0..=n).map(move |i| s.at(i as f64 / n as f64)).collect::<Vec<_>>()
                    }).collect();
                    // In a groove as wide as the cutter the way along one wall is the one along the other.
                    if points.iter().all(|p| done.iter().any(|d| d.windows(2).any(|w| point_seg(*p, w[0], w[1]) < 0.02))) {
                        continue;
                    }
                    out.enter(way[0].a, c.top, z);
                    way.iter().for_each(|s| out.seg(s, z, c.feed));
                    out.retract();
                    done.push(points);
                }
            }
        }
        if level == 0 {
            let missed = u.hidden().filter(|w| !done.iter().any(|d| d.windows(2).any(|q| point_seg(w.0.at(0.5), q[0], q[1]) < keep + 0.05))).count();
            if missed > 0 {
                warnings.push(format!("an {missed} Wand/Wänden kommt der Fräser nicht ganz heran"));
            }
        }
    }
    Ok(warnings)
}

/// The parts of a closed way on which the cutter touches something, each from and to a place where
/// it is free, or the error that there is none.
fn stretches(l: &Loop, stock: &Stock, part: &Part, r: f64, z: f64) -> Result<Vec<Vec<Seg>>, String> {
    const STEP: f64 = 0.4;
    let pieces: Vec<Seg> = l.0.iter().flat_map(|s| {
        let n = (s.len() / STEP).ceil().max(1.0) as usize;
        (0..n).map(move |k| s.part(k as f64 / n as f64, (k + 1) as f64 / n as f64)).collect::<Vec<_>>()
    }).collect();
    let n = pieces.len();
    // With room around it, or else just fitting into a hole.
    for room in [0.5, -stock.cell] {
        let free: Vec<bool> = pieces.iter().map(|p| stock.highest(p.a, (r + room).max(0.1)) <= z + 0.02 && part.height(p.a, r - 0.02, Form::Flat, z) <= z + 0.02).collect();
        if free.iter().all(|f| *f) {
            return Ok(vec![]);
        }
        let Some(first) = (0..n).find(|k| free[*k] && !free[(k + 1) % n]) else { continue };
        let mut out: Vec<Vec<Seg>> = Vec::new();
        let mut way: Vec<Seg> = Vec::new();
        for k in 0..n {
            let i = (first + k) % n;
            if free[i] && free[(i + 1) % n] {
                continue;
            }
            way.push(pieces[i]);
            if free[(i + 1) % n] {
                out.push(joined(std::mem::take(&mut way)));
            }
        }
        return Ok(out);
    }
    Err(NO_WAY_IN.into())
}

/// Puts the pieces of one line or arc together again.
fn joined(way: Vec<Seg>) -> Vec<Seg> {
    let mut out: Vec<Seg> = Vec::new();
    for s in way {
        let Some(last) = out.last_mut() else {
            out.push(s);
            continue;
        };
        let same = if s.is_arc() && last.is_arc() {
            (s.bulge > 0.0) == (last.bulge > 0.0) && dist(s.center(), last.center()) < 1e-4 && (last.sweep().abs() + s.sweep().abs()) < 3.0
        } else {
            !s.is_arc() && !last.is_arc() && point_seg(last.b, last.a, s.b) < 1e-6 && dist(last.a, s.b) > last.len()
        };
        if same {
            let turn = last.sweep() + s.sweep();
            *last = Seg { a: last.a, b: s.b, bulge: if s.is_arc() { (turn / 4.0).tan() } else { 0.0 } };
        } else {
            out.push(s);
        }
    }
    out
}

/// Whether material stands over the cutter's upper edge in the way of its neck, and how high.
pub fn blocked(moves: &[crate::cam::Move], stock: &Stock, form: Form) -> Option<(P2, f64)> {
    use crate::cam::{arc_seg, Move};
    let Form::Under { height, neck, .. } = form else { return None };
    let wide = (neck - 1.5 * stock.cell).max(0.75 * stock.cell);
    let mut at = moves.first().map(Move::to).unwrap_or_default();
    for m in moves {
        let to = m.to();
        let from = std::mem::replace(&mut at, to);
        let seg = match m {
            Move::Rapid(_) => continue,
            Move::Arc(_, c, cw, _) => arc_seg(from, to, *c, *cw),
            Move::Line(..) => Seg { a: [from[0], from[1]], b: [to[0], to[1]], bulge: 0.0 },
        };
        let n = (seg.len() / 0.5).ceil().max(1.0) as usize;
        for k in 0..=n {
            let (p, z) = (seg.at(k as f64 / n as f64), from[2] + (to[2] - from[2]) * k as f64 / n as f64);
            let over = stock.highest(p, wide) - z - height;
            if over > 0.05 {
                return Some((p, over));
            }
        }
    }
    None
}

/// How far the sheet goes on beside the open sides of a border, or `None` where the part itself is
/// in the way, or it is too far to cut a way in from there.
pub fn to_edge(contour: &Loop, open: &[bool], sheet: [f64; 4], part: &Part, floor: f64) -> Option<f64> {
    const MOST: f64 = 60.0;
    let mut far = 0.0_f64;
    for s in contour.0.iter().zip(open).filter(|s| *s.1).map(|s| s.0) {
        for k in 0..=4 {
            let t = 0.02 + 0.96 * k as f64 / 4.0;
            let (p, v) = (s.at(t), s.tangent(t));
            let d = [v[1], -v[0]];
            let way = (0..2).map(|i| if d[i].abs() < 1e-9 { f64::MAX } else if d[i] > 0.0 { (sheet[i + 2] - p[i]) / d[i] } else { (sheet[i] - p[i]) / d[i] }).fold(f64::MAX, f64::min).max(0.0);
            let n = (way / 0.5).ceil() as usize;
            if way > MOST || (1..=n).any(|i| part.height(add(p, d, 0.2 + way * i as f64 / n as f64), 0.1, Form::Flat, f64::MIN) > floor + 0.02) {
                return None;
            }
            far = far.max(way);
        }
    }
    Some(far)
}
