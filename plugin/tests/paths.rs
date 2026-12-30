//! Paths, checks and program text for a part whose cross-sections are known exactly.

use estlcam_gcode::cam::{self, Move, OpKind, Settings};
use estlcam_gcode::geom::*;
use estlcam_gcode::model::{Feature, Kind, Model, Slab};
use estlcam_gcode::{post, sim};

fn round(x0: f64, y0: f64, x1: f64, y1: f64, r: f64) -> Loop {
    let b = (std::f64::consts::PI / 8.0).tan();
    let p = [[x0 + r, y0], [x1 - r, y0], [x1, y0 + r], [x1, y1 - r], [x1 - r, y1], [x0 + r, y1], [x0, y1 - r], [x0, y0 + r]];
    Loop((0..8).map(|i| Seg { a: p[i], b: p[(i + 1) % 8], bulge: if i % 2 == 1 { b } else { 0.0 } }).collect())
}

fn circle(c: P2, r: f64) -> Loop {
    let (a, b) = ([c[0] - r, c[1]], [c[0] + r, c[1]]);
    Loop(vec![Seg { a, b, bulge: 1.0 }, Seg { a: b, b: a, bulge: 1.0 }])
}

fn edges(loops: &[&Loop]) -> Vec<(P2, P2)> {
    let one = |l: &&Loop| {
        let p = l.points(0.005);
        (0..p.len()).map(|i| (p[i], p[(i + 1) % p.len()])).collect::<Vec<_>>()
    };
    loops.iter().flat_map(one).collect()
}

fn feature(kind: Kind, contour: Loop, from: f64, to: f64) -> Feature {
    Feature { kind, open: vec![false; contour.0.len()], contour, islands: vec![], from, to }
}

/// 120 x 80 x 18: a pocket with an island, an 8 mm hole, a 40 mm cut-out, and a step along the
/// right side that is open at the edge.
fn part() -> Model {
    let outline = round(0.0, 0.0, 120.0, 80.0, 10.0);
    let (pocket, island) = (round(10.0, 10.0, 60.0, 50.0, 5.0), circle([35.0, 30.0], 6.0));
    let (hole, big) = (circle([15.0, 65.0], 4.0), circle([80.0, 45.0], 20.0));
    // The step takes everything right of x = 105.
    let b = (std::f64::consts::PI / 8.0).tan();
    let p = [[105.0, 0.0], [110.0, 0.0], [120.0, 10.0], [120.0, 70.0], [110.0, 80.0], [105.0, 80.0]];
    let step = Loop((0..6).map(|i| Seg { a: p[i], b: p[(i + 1) % 6], bulge: if i == 1 || i == 3 { b } else { 0.0 } }).collect());
    let left = Loop(vec![
        Seg { a: [10.0, 0.0], b: [105.0, 0.0], bulge: 0.0 },
        Seg { a: [105.0, 0.0], b: [105.0, 80.0], bulge: 0.0 },
        Seg { a: [105.0, 80.0], b: [10.0, 80.0], bulge: 0.0 },
        Seg { a: [10.0, 80.0], b: [0.0, 70.0], bulge: b },
        Seg { a: [0.0, 70.0], b: [0.0, 10.0], bulge: 0.0 },
        Seg { a: [0.0, 10.0], b: [10.0, 0.0], bulge: b },
    ]);
    let mut pocket_f = feature(Kind::Pocket, pocket.clone(), 18.0, 10.0);
    pocket_f.islands = vec![island.clone()];
    let mut step_f = feature(Kind::Pocket, step, 18.0, 14.0);
    step_f.open = vec![true, true, true, true, true, false];
    Model {
        slabs: vec![
            Slab { lo: 0.0, hi: 10.0, edges: edges(&[&outline, &hole, &big]) },
            Slab { lo: 10.0, hi: 14.0, edges: edges(&[&outline, &hole, &big, &pocket, &island]) },
            Slab { lo: 14.0, hi: 18.0, edges: edges(&[&left, &hole, &big, &pocket, &island]) },
        ],
        features: vec![
            feature(Kind::Outline, outline, 18.0, 0.0),
            feature(Kind::Cutout, hole, 18.0, 0.0),
            feature(Kind::Cutout, big, 18.0, 0.0),
            pocket_f,
            step_f,
        ],
        top: 18.0,
        bottom: 0.0,
        issues: vec![],
        tolerance: 0.01,
    }
}

fn settings() -> Settings {
    Settings {
        tool: 1, diameter: 6.0, rpm: 18000, feed: 1500.0, plunge: 300.0, step_down: 3.0, step_over: 0.4, climb: true,
        through: 0.2, safe: 5.0, tabs: 4, tab_width: 6.0, tab_height: 2.0, drill_max: None, drill_tool: 10,
        drill_rpm: 3000, drill_feed: 150.0, drill_peck: 5.0,
    }
}

/// Compares the simulated sheet with the part, away from walls and from the loose piece in the
/// big cut-out. Returns wrong cells.
fn wrong_cells(model: &Model, ops: &[cam::Op], diameter: f64, skip: f64) -> Vec<(P2, f64, f64)> {
    let mut stock = sim::Stock::new([0.0, 0.0, 120.0, 80.0], 1.0, model.top, model.bottom, 480);
    stock.cut(ops);
    let outline = round(0.0, 0.0, 120.0, 80.0, 10.0);
    let border = edges(&[&outline]);
    let mut wrong = Vec::new();
    for j in 0..stock.ny {
        for i in 0..stock.nx {
            let p = stock.center(i, j);
            let near = |s: &Slab| s.edges.iter().any(|e| point_seg(p, e.0, e.1) < skip);
            if model.slabs.iter().any(near) || dist(p, [80.0, 45.0]) < 20.3 - diameter {
                continue;
            }
            // Waste outside, beyond the cutter's width, stays.
            let reach = border.iter().map(|e| point_seg(p, e.0, e.1)).fold(f64::MAX, f64::min);
            if reach > diameter - skip && !outline.contains(p) {
                continue;
            }
            let want = model.slabs.iter().filter(|s| s.solid(p)).map(|s| s.hi).fold(model.bottom, f64::max);
            let got = stock.heights[j * stock.nx + i];
            if (want - got).abs() > 0.02 {
                wrong.push((p, want, got));
            }
        }
    }
    wrong
}

#[test]
fn the_cut_sheet_is_the_part() {
    let model = part();
    for (climb, diameter) in [(true, 6.0), (false, 6.0), (true, 3.175), (true, 8.0)] {
        let s = Settings { climb, diameter, tabs: 0, ..settings() };
        let plan = cam::plan(&model, &s).unwrap();
        assert!(plan.warnings.is_empty(), "{:?}", plan.warnings);
        cam::check(&model, &plan.ops).unwrap();
        let wrong = wrong_cells(&model, &plan.ops, diameter, 0.3);
        assert!(wrong.is_empty(), "D{diameter}: {} wrong, first {:?}", wrong.len(), &wrong[..wrong.len().min(8)]);
        assert_eq!(plan.ops.last().unwrap().kind, OpKind::Outline);
    }
}

#[test]
fn climb_milling_runs_clockwise_outside_and_counter_clockwise_inside() {
    let model = part();
    for climb in [true, false] {
        let plan = cam::plan(&model, &Settings { climb, tabs: 0, ..settings() }).unwrap();
        for (kind, clockwise) in [(OpKind::Outline, climb), (OpKind::Cutout, !climb)] {
            let op = plan.ops.iter().rfind(|o| o.kind == kind).unwrap();
            let clock = op.moves.iter().filter_map(|m| if let Move::Arc(_, _, cw, _) = m { Some(*cw) } else { None });
            assert!(clock.clone().count() > 0 && clock.clone().all(|cw| cw == clockwise), "{kind:?} climb {climb}");
        }
    }
}

#[test]
fn tabs_stay_at_their_height() {
    let model = part();
    let plan = cam::plan(&model, &settings()).unwrap();
    cam::check(&model, &plan.ops).unwrap();
    let mut stock = sim::Stock::new([0.0, 0.0, 120.0, 80.0], 9.0, 18.0, 0.0, 600);
    stock.cut(&plan.ops);
    // Along the outline's path: four stretches of 6 mm that are 2 mm high.
    let path = round(-3.0, -3.0, 123.0, 83.0, 13.0);
    let height = |p: P2| {
        let c = |v: f64, o: f64| ((v - o) / stock.cell) as usize;
        stock.heights[c(p[1], stock.origin[1]) * stock.nx + c(p[0], stock.origin[0])]
    };
    // The loop's end counts as before its start.
    let (mut tabs, mut width, mut last) = (0, 0.0_f64, height(path.0[7].at(0.999)) > 0.0);
    for s in &path.0 {
        let n = (s.len() / 0.1) as usize;
        for k in 0..n {
            let p = s.at(k as f64 / n as f64);
            let h = height(p);
            assert!(h == 0.0 || (h - 2.0).abs() < 0.02, "height {h} at {p:?}");
            if h > 0.0 {
                width += 0.1;
                tabs += usize::from(!last);
            }
            last = h > 0.0;
        }
    }
    assert_eq!(tabs, 4);
    assert!((width / 4.0 - 6.0).abs() < 0.8, "tab width {}", width / 4.0);
}

#[test]
fn a_path_into_the_part_is_refused() {
    let model = part();
    let mut plan = cam::plan(&model, &settings()).unwrap();
    for op in &mut plan.ops {
        for m in &mut op.moves {
            match m {
                Move::Rapid(p) | Move::Line(p, _) => p[0] += 0.3,
                Move::Arc(p, c, ..) => {
                    p[0] += 0.3;
                    c[0] += 0.3;
                }
            }
        }
    }
    assert!(cam::check(&model, &plan.ops).is_err());
}

#[test]
fn a_cutter_too_big_is_reported() {
    let model = part();
    let plan = cam::plan(&model, &Settings { diameter: 12.0, ..settings() }).unwrap();
    assert!(plan.warnings.iter().any(|w| w.contains("D8.00") && w.contains("passt nicht")), "{:?}", plan.warnings);
    assert!(plan.warnings.iter().any(|w| w.contains("Tasche") && w.contains("Engstellen")), "{:?}", plan.warnings);
}

#[test]
fn holes_are_drilled_first_with_their_own_tool() {
    let model = part();
    let plan = cam::plan(&model, &Settings { drill_max: Some(10.0), drill_tool: 1, ..settings() }).unwrap();
    let first = &plan.ops[0];
    assert_eq!((first.kind, first.tool.number, first.tool.diameter), (OpKind::Drill, 2, 8.0));
    let deepest = first.moves.iter().map(|m| m.to()[2]).fold(f64::MAX, f64::min);
    assert!((deepest + 0.2 + 2.4).abs() < 1e-9, "through by the point: {deepest}");
    cam::check(&model, &plan.ops).unwrap();
    let text = post::write("x", &[], &plan.ops, [0.0, 0.0, 18.0], 23.0).text;
    let tools: Vec<&str> = text.lines().filter(|l| l.starts_with("M06")).collect();
    assert_eq!(tools, ["M06 T2 (Bohrer D8)", "M06 T1 (Fraeser D6)"]);
}

#[test]
fn the_program_uses_only_what_estlcam_reads() {
    let model = part();
    let plan = cam::plan(&model, &settings()).unwrap();
    let text = post::write("Täst (1).nc", &[], &plan.ops, [0.0, 0.0, 18.0], 23.0).text;
    assert!(text.is_ascii() && text.starts_with("(Taest <1>.nc)\r\n"));
    let mut at = [f64::NAN; 3];
    for line in text.lines().filter(|l| !l.starts_with('(')) {
        let code = line.split('(').next().unwrap();
        let words: Vec<&str> = code.split_whitespace().collect();
        let get = |c: char| words.iter().find_map(|w| w.strip_prefix(c)).map(|v| v.parse::<f64>().unwrap());
        assert!(["G00", "G01", "G02", "G03", "M03", "M05", "M06"].contains(&words[0]), "{line}");
        assert_eq!(words.iter().filter(|w| w.starts_with(['G', 'M'])).count(), 1, "{line}");
        assert_eq!(get('F').is_some(), ["G01", "G02", "G03"].contains(&words[0]), "{line}");
        if words[0] == "G02" || words[0] == "G03" {
            let (to, c) = ([get('X').unwrap(), get('Y').unwrap()], [at[0] + get('I').unwrap(), at[1] + get('J').unwrap()]);
            assert!(get('Z').is_none(), "{line}");
            let (r0, r1) = ((at[0] - c[0]).hypot(at[1] - c[1]), (to[0] - c[0]).hypot(to[1] - c[1]));
            assert!((r0 - r1).abs() < 0.003, "{line}: {r0} {r1}");
        }
        if words[0] == "G00" && (get('X').is_some() || get('Y').is_some()) && !at[2].is_nan() {
            assert!(at[2] >= 1.0, "a rapid sideways in the material: {line}");
        }
        for (k, c) in ['X', 'Y', 'Z'].into_iter().enumerate() {
            at[k] = get(c).unwrap_or(at[k]);
        }
    }
    assert!(text.ends_with("G00 Z5\r\nM05\r\n"));
}

#[test]
fn the_preview_meshes_are_sound() {
    let model = part();
    let plan = cam::plan(&model, &settings()).unwrap();
    let mut stock = sim::Stock::new([0.0, 0.0, 120.0, 80.0], 9.0, 18.0, 0.0, 200);
    stock.cut(&plan.ops);
    let volume = |m: &sim::Mesh| -> f64 {
        let det = |t: &[u32; 3]| {
            let [a, b, c] = t.map(|i| m.points[i as usize]);
            a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0])
        };
        m.triangles.iter().map(|t| det(t) / 6.0).sum()
    };
    let cells: f64 = stock.heights.iter().map(|h| h * stock.cell * stock.cell).sum();
    assert!((volume(&stock.mesh("s")) - cells).abs() < 1e-6 * cells, "all faces point out and close");
    let (paths, _) = sim::paths(&plan.ops, 0.3, 12_000);
    assert!(paths.len() >= 4 && paths.iter().all(|m| volume(m) > 0.0));
}
