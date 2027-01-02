//! Parts from outlines and pockets, without SolidCraft's answers about a real one.

use solidcraft_cnc::{drop::Part, geom::*, job, model::*, sim::Stock};

pub fn rect(x: f64, y: f64, w: f64, h: f64) -> Loop {
    bulged(&[([x, y], 0.0), ([x + w, y], 0.0), ([x + w, y + h], 0.0), ([x, y + h], 0.0)])
}

/// A closed contour from points, each with the bulge of the way on from there.
pub fn bulged(p: &[(P2, f64)]) -> Loop {
    Loop((0..p.len()).map(|i| Seg { a: p[i].0, b: p[(i + 1) % p.len()].0, bulge: p[i].1 }).collect())
}

pub fn pocket(contour: Loop, from: f64, to: f64) -> Feature {
    Feature { kind: Kind::Pocket, open: vec![false; contour.0.len()], contour, islands: vec![], from, to }
}

/// The floor at `p`: that of the lowest pocket there.
fn height(features: &[Feature], top: f64, p: P2) -> f64 {
    features.iter().filter(|f| f.contour.contains(p)).map(|f| f.to).fold(top, f64::min)
}

/// A block from the origin with `pockets` in it, as a setup without allowances.
pub fn block(size: [f64; 3], pockets: Vec<Feature>) -> job::Setup {
    let outline = rect(0.0, 0.0, size[0], size[1]);
    let mut lines: Vec<(P2, P2)> = Vec::new();
    for l in pockets.iter().map(|f| &f.contour).chain([&outline]) {
        let p = l.points(0.002);
        lines.extend((0..p.len()).map(|i| (p[i], p[(i + 1) % p.len()])));
    }
    // Level faces are all the paths and the check look at: trapezoids between the points' heights.
    let mut rows: Vec<f64> = lines.iter().map(|e| e.0[1]).collect();
    rows.sort_by(f64::total_cmp);
    rows.dedup_by(|a, b| (*a - *b).abs() < 1e-7);
    let mut triangles = Vec::new();
    for w in rows.windows(2) {
        let middle = (w[0] + w[1]) / 2.0;
        let x = |e: &(P2, P2), y: f64| e.0[0] + (e.1[0] - e.0[0]) * (y - e.0[1]) / (e.1[1] - e.0[1]);
        let mut across: Vec<&(P2, P2)> = lines.iter().filter(|e| (e.0[1] > middle) != (e.1[1] > middle)).collect();
        across.sort_by(|a, b| x(a, middle).total_cmp(&x(b, middle)));
        for k in across.windows(2) {
            let h = height(&pockets, size[2], [(x(k[0], middle) + x(k[1], middle)) / 2.0, middle]);
            let q = [(0, 0), (1, 0), (1, 1), (0, 1)].map(|(i, j): (usize, usize)| [x(k[i], w[j]), w[j], h]);
            triangles.extend([[q[0], q[1], q[2]], [q[0], q[2], q[3]]]);
        }
    }
    let mut features = vec![Feature { kind: Kind::Outline, open: vec![false; 4], contour: outline, islands: vec![], from: size[2], to: 0.0 }];
    features.extend(pockets);
    let whole = [0.0, 0.0, size[0], size[1]];
    let safe = size[2] + 5.0;
    job::Setup {
        cut_out: false,
        part: Part::new(triangles.iter().copied()),
        frame: Frame::facing("+Z").unwrap(),
        size: whole,
        stock: whole,
        stock_top: size[2],
        safe,
        change: safe,
        stop: false,
        seconds: false,
        spindle: [0.0, f64::INFINITY],
        outputs: [false; 2],
        zero: [0.0, 0.0, size[2]],
        slopes: vec![],
        lowest_slope: f64::MAX,
        material: String::new(),
        model: Model { features, undercuts: vec![], chamfers: vec![], triangles, slabs: vec![], top: size[2], bottom: 0.0, issues: vec![], tolerance: 0.01 },
    }
}

/// An uncut window of the stock with fine cells.
pub fn window(s: &job::Setup, from: P2, to: P2) -> Stock {
    const CELL: f64 = 0.05;
    let (nx, ny) = (((to[0] - from[0]) / CELL).ceil() as usize, ((to[1] - from[1]) / CELL).ceil() as usize);
    Stock { origin: from, cell: CELL, nx, ny, heights: vec![s.stock_top; nx * ny], bottom: s.model.bottom, top: s.stock_top }
}
