//! Writes movements as a CNC program for Estlcam's controller.
//!
//! Estlcam documents a small set (estlcam.de, "Requirements for CNC programs"): G00 to G03, one G
//! or M word per line, every G word written out, arcs in X and Y with I and J from the start point
//! and less than a full circle, which may change Z on the way, no cycles. Tool changes follow
//! Estlcam 12: `M06 T1 (name)`, or M00 where the controller should only stop. The spindle is off at
//! a change, and so are the outputs, which M08 to M11 switch. All coordinates are absolute, in mm. Estlcam reads F in the unit of its own setting,
//! mm/min or mm/s, so the program has to match that.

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
            Move::Arc(_, c, cw, f) => arc_seg(from, to, *c, *cw).len().hypot(to[2] - from[2]) / f,
        };
    }
    sum
}

/// One operation of a program.
pub struct Step<'a> {
    pub name: &'a str,
    pub tool: &'a Tool,
    pub moves: &'a [Move],
    /// Which of the controller's outputs are on.
    pub outputs: [bool; 2],
}

/// The words that switch each output on and off.
pub const OUTPUTS: [(&str, &str); 2] = [("M08", "M09"), ("M10", "M11")];

/// The lines that bring the outputs from one state to another.
fn switch(on: &mut [bool; 2], wanted: [bool; 2]) -> Vec<String> {
    let lines = (0..2).filter(|k| on[*k] != wanted[*k]).map(|k| if wanted[k] { OUTPUTS[k].0 } else { OUTPUTS[k].1 }.to_string()).collect();
    *on = wanted;
    lines
}

/// The heights of a program and its command for a tool change, as in the setup.
pub struct Frame {
    /// The workpiece zero in the model's coordinates.
    pub zero: [f64; 3],
    pub safe: f64,
    pub change: f64,
    pub stop: bool,
    /// Whether F is in mm/s, and not in mm/min.
    pub seconds: bool,
}

/// The unit of F, for people.
pub fn unit(seconds: bool) -> &'static str {
    if seconds { "mm/s" } else { "mm/min" }
}

/// What replaces a file that no longer belongs to a program: it moves nothing.
pub fn outdated(title: &str, made: &str) -> String {
    let lines = [plain(title), "VERALTET, nicht verwenden".into(), plain(&format!("Neu: {made}"))];
    lines.iter().map(|l| format!("({l})\r\n")).chain(["M05\r\n".to_string()]).collect()
}

pub fn write(title: &str, notes: &[String], steps: &[Step], frame: &Frame) -> String {
    let Frame { zero, safe, change, stop, seconds } = *frame;
    let mut text = String::new();
    let mut line = |s: String| {
        text.push_str(&s);
        text.push_str("\r\n");
    };
    line(format!("({})", plain(title)));
    for note in notes {
        line(format!("({})", plain(note)));
    }
    line(format!("(Einheiten: mm und {}, so muss es auch in Estlcam eingestellt sein)", unit(seconds)));
    let mut tool = None;
    let mut rpm = 0;
    let mut on = [false; 2];
    let mut at: Option<[f64; 3]> = None;
    for op in steps {
        if tool == Some(op.tool.number) && rpm != op.tool.rpm {
            line(format!("M03 S{}", op.tool.rpm));
        }
        rpm = op.tool.rpm;
        if tool != Some(op.tool.number) {
            line(format!("G00 Z{}", n(change - zero[2])));
            switch(&mut on, [false; 2]).into_iter().for_each(&mut line);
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
        switch(&mut on, op.outputs).into_iter().for_each(&mut line);
        for m in op.moves {
            let feed = |f: &f64| if seconds { format!("F{}", n(f.max(1.0) / 60.0)) } else { format!("F{:.0}", f.max(1.0)) };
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
                        line(format!("G01{words} {}", feed(f)));
                    }
                }
                Move::Arc(_, c, cw, f) => {
                    let seg = arc_seg(from, to, *c, *cw);
                    if seg.radius() > 1000.0 || seg.radius() < 0.02 || seg.len() < 0.02 {
                        // Too flat or too small for the rounding of an arc's centre.
                        let count = crate::geom::chords(&seg, 0.005);
                        for i in 1..=count {
                            let t = i as f64 / count as f64;
                            let q = seg.at(t);
                            let z = from[2] + (to[2] - from[2]) * t - zero[2];
                            line(format!("G01 X{} Y{} Z{} {}", n(q[0] - zero[0]), n(q[1] - zero[1]), n(z), feed(f)));
                        }
                    } else {
                        // The centre is given from the start point as it was rounded.
                        let round = |v: f64| (v * 1000.0).round() / 1000.0;
                        let start: P2 = [round(from[0] - zero[0]), round(from[1] - zero[1])];
                        let (i, j) = (c[0] - zero[0] - start[0], c[1] - zero[1] - start[1]);
                        let g = if *cw { "G02" } else { "G03" };
                        // A helix, where the height changes.
                        let z = if n(from[2] - zero[2]) != n(p[2]) { format!(" Z{}", n(p[2])) } else { String::new() };
                        line(format!("{g} X{} Y{}{z} I{} J{} {}", n(p[0]), n(p[1]), n(i), n(j), feed(f)));
                    }
                }
            }
            at = Some(to);
        }
    }
    line(format!("G00 Z{}", n(safe - zero[2])));
    switch(&mut on, [false; 2]).into_iter().for_each(&mut line);
    line("M05".into());
    text
}
