//! Writes movements as a CNC program for Estlcam's controller.
//!
//! Estlcam documents a small set (estlcam.de, "CNC Programme"): G00 to G03, one G and one M word
//! per line, every G word written out, arcs with I and J from the start point, no cycles. Tool
//! changes follow Estlcam 12: `M06 T1 (name)`, or M00 where the controller should only stop. The
//! spindle is off at a change. All coordinates are absolute, in mm.

use crate::cam::{arc_seg, Move, Tool};
use crate::geom::P2;

/// Letters a controller and an old code page both read; no nested brackets.
pub fn plain(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            'ä' => out.push_str("ae"),
            'ö' => out.push_str("oe"),
            'ü' => out.push_str("ue"),
            'Ä' => out.push_str("Ae"),
            'Ö' => out.push_str("Oe"),
            'Ü' => out.push_str("Ue"),
            'ß' => out.push_str("ss"),
            '(' | '[' | '{' => out.push('<'),
            ')' | ']' | '}' => out.push('>'),
            c if c.is_ascii() && !c.is_ascii_control() => out.push(c),
            _ => out.push('_'),
        }
    }
    out
}

fn n(v: f64) -> String {
    let t = format!("{v:.3}");
    let t = t.trim_end_matches('0').trim_end_matches('.');
    if t == "-0" { "0".into() } else { t.into() }
}

/// The speed assumed for rapid moves, in mm/min. Only the times shown depend on it.
pub const RAPID: f64 = 3000.0;

/// How long the movements take, in minutes, without acceleration.
pub fn minutes(moves: &[Move]) -> f64 {
    let mut at: Option<[f64; 3]> = None;
    let mut sum = 0.0;
    for m in moves {
        let to = m.to();
        let from = at.unwrap_or(to);
        at = Some(to);
        let way = (0..3).map(|k| (to[k] - from[k]).powi(2)).sum::<f64>().sqrt();
        sum += match m {
            Move::Rapid(_) => way / RAPID,
            Move::Line(_, f) => way / f,
            Move::Arc(_, c, cw, f) => arc_seg(from, to, *c, *cw).len() / f,
        };
    }
    sum
}

/// One operation of a program.
pub struct Step<'a> {
    pub name: &'a str,
    pub tool: &'a Tool,
    pub moves: &'a [Move],
}

/// The heights of a program and its command for a tool change, as in the setup.
pub struct Frame {
    /// The workpiece zero in the model's coordinates.
    pub zero: [f64; 3],
    pub safe: f64,
    pub change: f64,
    pub stop: bool,
}

pub fn write(title: &str, notes: &[String], steps: &[Step], frame: &Frame) -> String {
    let Frame { zero, safe, change, stop } = *frame;
    let mut text = String::new();
    let mut line = |s: String| {
        text.push_str(&s);
        text.push_str("\r\n");
    };
    line(format!("({})", plain(title)));
    for note in notes {
        line(format!("({})", plain(note)));
    }
    let mut tool = None;
    let mut rpm = 0;
    let mut at: Option<[f64; 3]> = None;
    for op in steps {
        if tool == Some(op.tool.number) && rpm != op.tool.rpm {
            line(format!("M03 S{}", op.tool.rpm));
        }
        rpm = op.tool.rpm;
        if tool != Some(op.tool.number) {
            line(format!("G00 Z{}", n(change - zero[2])));
            line("M05".into());
            let (number, name, d) = (op.tool.number, plain(&op.tool.name), n(op.tool.diameter));
            line(if stop { format!("M00 (Werkzeug wechseln: T{number} {name} D{d})") } else { format!("M06 T{number} ({name} D{d})") });
            line(format!("M03 S{}", op.tool.rpm));
            line(format!("G00 Z{}", n(change - zero[2])));
            if let (true, Some(first)) = (change > safe, op.moves.first()) {
                // Down only over the workpiece: a length sensor may stand where the tool was changed.
                line(format!("G00 X{} Y{}", n(first.to()[0] - zero[0]), n(first.to()[1] - zero[1])));
            }
            tool = Some(op.tool.number);
            at = None;
        }
        line(format!("({})", plain(op.name)));
        for m in op.moves {
            let to = m.to();
            let p = [to[0] - zero[0], to[1] - zero[1], to[2] - zero[2]];
            let mut words = String::new();
            for (k, axis) in ["X", "Y", "Z"].iter().enumerate() {
                if at.is_none_or(|a| n(a[k] - zero[k]) != n(p[k])) {
                    words.push_str(&format!(" {axis}{}", n(p[k])));
                }
            }
            let from = at.unwrap_or(to);
            match m {
                Move::Rapid(_) => {
                    if !words.is_empty() {
                        line(format!("G00{words}"));
                    }
                }
                Move::Line(_, f) => {
                    if !words.is_empty() {
                        line(format!("G01{words} F{f:.0}"));
                    }
                }
                Move::Arc(_, c, cw, f) => {
                    let seg = arc_seg(from, to, *c, *cw);
                    if seg.radius() > 1000.0 || seg.radius() < 0.02 || seg.len() < 0.02 {
                        // Too flat or too small for the rounding of an arc's centre.
                        let count = crate::geom::chords(&seg, 0.005);
                        for i in 1..=count {
                            let q = seg.at(i as f64 / count as f64);
                            line(format!("G01 X{} Y{} F{f:.0}", n(q[0] - zero[0]), n(q[1] - zero[1])));
                        }
                    } else {
                        // The centre is given from the start point as it was rounded.
                        let round = |v: f64| (v * 1000.0).round() / 1000.0;
                        let start: P2 = [round(from[0] - zero[0]), round(from[1] - zero[1])];
                        let (i, j) = (c[0] - zero[0] - start[0], c[1] - zero[1] - start[1]);
                        let g = if *cw { "G02" } else { "G03" };
                        line(format!("{g} X{} Y{} I{} J{} F{f:.0}", n(p[0]), n(p[1]), n(i), n(j)));
                    }
                }
            }
            at = Some(to);
        }
    }
    line(format!("G00 Z{}", n(safe - zero[2])));
    line("M05".into());
    text
}
