//! The workpiece's picture: a closed mesh around the cells of a sheet, whose walls run straight and
//! round where the cells themselves have stairs. No wall moves by more than about half a cell.

use crate::geom::*;
use crate::sim::{Mesh, Stock};
use std::collections::BTreeMap;

/// Steps lower than this have no line along their edges.
const STEP: f64 = 0.6;
/// From a turn this sharp on, the app draws a line on its own.
const LINE_ANGLE: f64 = 25.0;
/// Runs of at least so many cells on both sides of a corner make it a real one.
const SIDE: usize = 3;
/// The longest slope, in cells, that one step is spread over.
const SPREAD: f64 = 12.0;

/// Areas that are less than about so many cells wide have no lines either.
const TERRACE: f64 = 3.0;

/// The places of a corner of the grid's four neighbours: right, up, left, down.
const WAYS: [(i64, i64); 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];

/// Borders between cells of other heights, as the corners of the grid that they lead through.
struct Stroke {
    corners: Vec<usize>,
    closed: bool,
    /// Where it runs, by the way along the grid in cells, and the point there.
    knots: Vec<(f64, usize)>,
}

struct Point {
    at: P2,
    /// A real corner of the workpiece.
    sharp: bool,
    /// The heights of the cells around it, lowest first, where more than two meet.
    levels: Vec<f64>,
}

struct Net<'a> {
    stock: &'a Stock,
    points: Vec<Point>,
    strokes: Vec<Stroke>,
    /// The stroke of each side of a cell, its place there, and whether it leads right or up.
    sides: BTreeMap<usize, (usize, usize, bool)>,
}

impl Net<'_> {
    fn wide(&self) -> usize {
        self.stock.nx + 1
    }
    /// The height of a cell, which is the bottom outside the sheet.
    fn height(&self, i: i64, j: i64) -> f64 {
        let s = self.stock;
        let inside = i >= 0 && j >= 0 && i < s.nx as i64 && j < s.ny as i64;
        if inside { s.heights[j as usize * s.nx + i as usize].max(s.bottom) } else { s.bottom }
    }
    fn place(&self, corner: usize) -> (i64, i64) {
        ((corner % self.wide()) as i64, (corner / self.wide()) as i64)
    }
    /// The cells left and right of the side that leads away from a corner.
    fn beside(&self, corner: usize, way: usize) -> [(i64, i64); 2] {
        let (i, j) = self.place(corner);
        match way {
            0 => [(i, j), (i, j - 1)],
            1 => [(i - 1, j), (i, j)],
            2 => [(i - 1, j - 1), (i - 1, j)],
            _ => [(i, j - 1), (i - 1, j - 1)],
        }
    }
    fn step(&self, corner: usize, way: usize) -> f64 {
        let [a, b] = self.beside(corner, way).map(|c| self.height(c.0, c.1));
        (a - b).abs()
    }
    fn next(&self, corner: usize, way: usize) -> usize {
        (corner as i64 + WAYS[way].0 + WAYS[way].1 * self.wide() as i64) as usize
    }
    fn side(&self, corner: usize, way: usize) -> usize {
        if way < 2 { 2 * corner + way } else { 2 * self.next(corner, way) + way - 2 }
    }
    /// The ways on which a border leaves a corner.
    fn borders(&self, corner: usize) -> Vec<usize> {
        (0..4).filter(|w| self.step(corner, *w) > 0.0).collect()
    }
    /// How a border goes on that leads away from a corner on this way, on its other side.
    fn partner(&self, corner: usize, way: usize) -> Option<usize> {
        let mut ways = self.borders(corner);
        match ways.len() {
            2 => ways.into_iter().find(|w| *w != way),
            3 => {
                // The highest step goes on, the lower one ends at it.
                ways.sort_by(|a, b| self.step(corner, *b).total_cmp(&self.step(corner, *a)));
                let clear = self.step(corner, ways[1]) > self.step(corner, ways[2]) + 1e-6;
                let pair = if clear { [ways[0], ways[1]] } else { let w = *ways.iter().find(|w| ways.contains(&((**w + 2) % 4)))?; [w, (w + 2) % 4] };
                pair.contains(&way).then(|| if pair[0] == way { pair[1] } else { pair[0] })
            }
            _ => None,
        }
    }
    fn point(&mut self, at: P2, sharp: bool) -> usize {
        self.points.push(Point { at, sharp, levels: vec![] });
        self.points.len() - 1
    }

    /// Follows all borders.
    fn trace(&mut self) {
        for corner in 0..self.wide() * (self.stock.ny + 1) {
            for way in 0..2 {
                if self.step(corner, way) == 0.0 || self.sides.contains_key(&self.side(corner, way)) {
                    continue;
                }
                // Back to its start, or once around.
                let (mut at, mut on) = (corner, way);
                let closed = loop {
                    let Some(back) = self.partner(at, on) else { break false };
                    at = self.next(at, back);
                    on = (back + 2) % 4;
                    if (at, on) == (corner, way) {
                        break true;
                    }
                };
                // A closed one starts where it turns.
                while closed && self.partner(at, on) == Some((on + 2) % 4) {
                    at = self.next(at, on);
                    on = self.partner(at, (on + 2) % 4).unwrap_or(on);
                }
                let (start, mut corners) = ((at, on), vec![at]);
                loop {
                    let key = (self.strokes.len(), corners.len() - 1, on < 2);
                    self.sides.insert(self.side(at, on), key);
                    at = self.next(at, on);
                    corners.push(at);
                    let Some(ahead) = self.partner(at, (on + 2) % 4) else { break };
                    on = ahead;
                    if (at, on) == start {
                        break;
                    }
                }
                self.strokes.push(Stroke { corners, closed, knots: vec![] });
            }
        }
    }

    fn on_grid(&self, corner: usize) -> P2 {
        let (i, j) = self.place(corner);
        [self.stock.origin[0] + i as f64 * self.stock.cell, self.stock.origin[1] + j as f64 * self.stock.cell]
    }

    /// The smooth way of a stroke: it crosses each straight run, and turns only at real corners.
    fn smooth(&mut self, k: usize) {
        let Stroke { corners, closed, .. } = &self.strokes[k];
        let (corners, closed) = (corners.clone(), *closed);
        let way = |i: usize| corners[i + 1] as i64 - corners[i] as i64;
        let n = corners.len() - 1;
        // Straight runs: start, length, way.
        let mut runs: Vec<(usize, usize, i64)> = Vec::new();
        for i in 0..n {
            match runs.last_mut() {
                Some(r) if r.2 == way(i) => r.1 += 1,
                _ => runs.push((i, 1, way(i))),
            }
        }
        let count = runs.len() as i64;
        let run = |i: i64| -> Option<(usize, usize, i64)> {
            if closed { Some(runs[i.rem_euclid(count) as usize]) } else { usize::try_from(i).ok().and_then(|i| runs.get(i).copied()) }
        };
        // How far from its end towards `to` a run goes over into the next one. `None` at a corner.
        let over = |i: i64, to: i64| -> Option<f64> {
            let (own, next) = (run(i)?, run(i + to)?);
            if own.1 >= SIDE && next.1 >= SIDE {
                return None;
            }
            let half = own.1 as f64 / 2.0;
            if own.1 > 1 && next.1 > 1 {
                return Some(half.min(1.0));
            }
            // A slope has steps to the same side, as long as each other.
            let steady = run(i + 2 * to).filter(|r| r.2 == own.2).map_or(1.0, |r| r.1 as f64);
            Some(half.min(steady).min(SPREAD))
        };
        let place = |t: f64, net: &Net| -> P2 {
            let i = (t.floor() as usize).min(n - 1);
            lerp(net.on_grid(corners[i]), net.on_grid(corners[i + 1]), t - i as f64)
        };
        let mut knots: Vec<(f64, P2, bool)> = Vec::new();
        for (i, r) in runs.iter().enumerate() {
            let (a, b) = (r.0 as f64, (r.0 + r.1) as f64);
            let (from, to) = (over(i as i64, -1), over(i as i64, 1));
            let first = a + from.unwrap_or(0.0);
            knots.push((first, place(first, self), from.is_none()));
            let last = b - to.unwrap_or(0.0);
            // The corner at its end is the next run's start.
            if last > first + 1e-9 && (to.is_some() || !closed && i + 1 == runs.len()) {
                knots.push((last, place(last, self), to.is_none()));
            }
        }
        // Other borders end at this one: a point there too.
        let all = n as f64;
        for (i, corner) in corners.iter().enumerate().take(if closed { n } else { n + 1 }) {
            let ends = !closed && (i == 0 || i == n);
            if self.borders(*corner).len() < 3 && !ends {
                continue;
            }
            let t = i as f64;
            if knots.iter().any(|q| (q.0 - t).abs() < 1e-9) {
                continue;
            }
            let at = knots.partition_point(|q| q.0 < t);
            let (before, after) = match (at.checked_sub(1).map(|k| knots[k]), knots.get(at).copied()) {
                (Some(a), Some(b)) => (a, b),
                (None, Some(b)) => { let l = knots[knots.len() - 1]; ((l.0 - all, l.1, false), b) }
                (Some(a), None) => (a, (knots[0].0 + all, knots[0].1, false)),
                _ => continue,
            };
            knots.insert(at, (t, lerp(before.1, after.1, (t - before.0) / (after.0 - before.0)), false));
        }
        let ids: Vec<(f64, usize)> = knots.into_iter().map(|q| (q.0, self.point(q.1, q.2))).collect();
        self.strokes[k].knots = ids;
    }

    /// Makes one point of all borders that meet at a corner of the grid.
    fn join(&mut self) {
        let mut ends: BTreeMap<usize, Vec<(usize, usize, bool)>> = BTreeMap::new();
        for (k, s) in self.strokes.iter().enumerate() {
            let n = s.corners.len() - 1;
            for (q, knot) in s.knots.iter().enumerate().filter(|q| q.1.0.fract() == 0.0) {
                let corner = s.corners[knot.0 as usize];
                if self.borders(corner).len() > 2 {
                    let passes = s.closed || knot.0 > 0.0 && knot.0 < n as f64;
                    ends.entry(corner).or_default().push((k, q, passes));
                }
            }
        }
        for (corner, all) in ends {
            let lead = all.iter().find(|e| e.2).unwrap_or(&all[0]);
            let id = self.strokes[lead.0].knots[lead.1].1;
            let (i, j) = self.place(corner);
            let mut levels: Vec<f64> = [(i, j), (i - 1, j), (i, j - 1), (i - 1, j - 1)].iter().map(|c| self.height(c.0, c.1)).collect();
            levels.sort_by(f64::total_cmp);
            levels.dedup();
            self.points[id].levels = levels;
            for (k, q, _) in all {
                self.strokes[k].knots[q].1 = id;
            }
        }
        // Three points in one line would lose the one in the middle when the faces are filled.
        for (k, p) in self.points.iter_mut().enumerate().filter(|p| !p.1.sharp) {
            let off = |k: usize| ((k as u32).wrapping_mul(2_654_435_769) >> 16) as f64 / 65_536.0 * 0.008 - 0.004;
            p.at = [p.at[0] + off(2 * k), p.at[1] + off(2 * k + 1)];
        }
    }

    /// The points on a side of a cell, from its first corner to its last.
    fn points_on(&self, corner: usize, way: usize) -> Vec<usize> {
        let (stroke, place, _) = self.sides[&self.side(corner, way)];
        let s = &self.strokes[stroke];
        let (a, n) = (place as f64, (s.corners.len() - 1) as f64);
        let from = s.knots.partition_point(|q| q.0 < a);
        let mut out: Vec<usize> = s.knots[from..].iter().take_while(|q| q.0 <= a + 1.0).map(|q| q.1).collect();
        if s.closed && a + 1.0 == n && s.knots[0].0 == 0.0 {
            out.push(s.knots[0].1);
        }
        if s.corners[place] != corner {
            out.reverse();
        }
        out
    }

    /// The border of an area of one label, which lies to its left: points, each with the height
    /// beyond the line that leads to it.
    fn border(&self, label: &dyn Fn(i64, i64) -> u64, from: (usize, usize), done: &mut std::collections::BTreeSet<(usize, usize)>) -> Vec<(usize, f64)> {
        let (mut at, mut way) = from;
        let mut out: Vec<(usize, f64)> = Vec::new();
        while done.insert((at, way)) {
            let [left, right] = self.beside(at, way);
            let (own, beyond) = (label(left.0, left.1), self.height(right.0, right.1));
            for p in self.points_on(at, way) {
                if out.last().is_none_or(|l| l.0 != p) {
                    out.push((p, beyond));
                }
            }
            at = self.next(at, way);
            let [l, r] = self.beside(at, way);
            way = if label(l.0, l.1) != own { (way + 1) % 4 } else if label(r.0, r.1) != own { way } else { (way + 3) % 4 };
        }
        if out.len() > 1 && out[0].0 == out[out.len() - 1].0 {
            out.remove(0);
        }
        out
    }

    /// The areas of one label, each with its outer border first. Areas that touch only at a corner
    /// are two.
    fn areas(&self, label: &dyn Fn(i64, i64) -> u64) -> Vec<(f64, Vec<Vec<(usize, f64)>>)> {
        let (nx, ny) = (self.stock.nx, self.stock.ny);
        let mut part = vec![usize::MAX; nx * ny];
        let mut out: Vec<(f64, Vec<Vec<(usize, f64)>>)> = Vec::new();
        for k in 0..nx * ny {
            let own = label((k % nx) as i64, (k / nx) as i64);
            if part[k] != usize::MAX || own == 0 {
                continue;
            }
            let mut todo = vec![k];
            part[k] = out.len();
            while let Some(c) = todo.pop() {
                for (i, j) in WAYS.map(|w| ((c % nx) as i64 + w.0, (c / nx) as i64 + w.1)) {
                    if i >= 0 && j >= 0 && i < nx as i64 && j < ny as i64 {
                        let d = j as usize * nx + i as usize;
                        if part[d] == usize::MAX && label(i, j) == own {
                            part[d] = out.len();
                            todo.push(d);
                        }
                    }
                }
            }
            out.push((self.stock.heights[k].max(self.stock.bottom), vec![]));
        }
        let mut done = std::collections::BTreeSet::new();
        for k in 0..nx * ny {
            let (i, j) = ((k % nx) as i64, (k / nx) as i64);
            let own = label(i, j);
            if own == 0 {
                continue;
            }
            // Its lower side, and its upper one, with the cell to the left.
            let low = j as usize * self.wide() + i as usize;
            for (corner, way, beyond) in [(low, 0, label(i, j - 1)), (low + self.wide() + 1, 2, label(i, j + 1))] {
                if beyond != own && !done.contains(&(corner, way)) {
                    let b = self.border(label, (corner, way), &mut done);
                    out[part[k]].1.push(b);
                }
            }
        }
        for a in &mut out {
            let size = |b: &Vec<(usize, f64)>| self.size(b);
            a.1.sort_by(|a, b| size(b).total_cmp(&size(a)));
        }
        out
    }
    fn size(&self, border: &[(usize, f64)]) -> f64 {
        let p = |k: usize| self.points[border[k % border.len()].0].at;
        (0..border.len()).map(|k| p(k)[0] * p(k + 1)[1] - p(k + 1)[0] * p(k)[1]).sum::<f64>() / 2.0
    }
}

/// The corners of the mesh, one for each point and height.
#[derive(Default)]
struct Corners(BTreeMap<(usize, u64), u32>);

impl Corners {
    fn get(&mut self, m: &mut Mesh, net: &Net, p: usize, z: f64) -> u32 {
        *self.0.entry((p, z.to_bits())).or_insert_with(|| {
            let at = net.points[p].at;
            m.points.push([at[0], at[1], z]);
            m.points.len() as u32 - 1
        })
    }
}

/// Fills an area with triangles. `None` if that did not work out.
fn fill(net: &Net, borders: &[Vec<(usize, f64)>]) -> Option<Vec<[usize; 3]>> {
    let ids: Vec<usize> = borders.iter().flatten().map(|p| p.0).collect();
    let flat: Vec<P2> = ids.iter().map(|k| net.points[*k].at).collect();
    let mut holes: Vec<u32> = Vec::new();
    let mut n = 0;
    for b in &borders[..borders.len() - 1] {
        n += b.len() as u32;
        holes.push(n);
    }
    let (mut cut, mut found) = (earcut::Earcut::new(), Vec::<u32>::new());
    cut.earcut_slice(&flat, &holes, &mut found);
    // Without needless slivers, whose normals say nothing.
    earcut::Refiner::new().refine(&mut found, &flat);
    let whole: f64 = borders.iter().map(|b| net.size(b)).sum();
    let got: f64 = found.chunks(3).map(|t| cross(flat[t[0] as usize], flat[t[1] as usize], flat[t[2] as usize]).abs() / 2.0).sum();
    if (got - whole).abs() > 0.002 * whole.abs() + net.stock.cell * net.stock.cell {
        return None;
    }
    let mut out: Vec<[usize; 3]> = found.chunks(3).map(|t| {
        let t = [t[0] as usize, t[1] as usize, t[2] as usize];
        let t = if cross(flat[t[0]], flat[t[1]], flat[t[2]]) < 0.0 { [t[0], t[2], t[1]] } else { t };
        t.map(|k| ids[k])
    }).filter(|t| t[0] != t[1] && t[1] != t[2] && t[2] != t[0]).collect();
    // Points that lie almost in a line with their neighbours may have been left out. What is open
    // there is as good as flat; it is closed, for the walls stand on those points.
    let mut sides = BTreeMap::<(usize, usize), i32>::new();
    let mut side = |a: usize, b: usize| {
        *sides.entry((a, b)).or_default() += 1;
        *sides.entry((b, a)).or_default() -= 1;
    };
    for b in borders {
        (0..b.len()).for_each(|k| side(b[k].0, b[(k + 1) % b.len()].0));
    }
    for t in &out {
        (0..3).for_each(|k| side(t[(k + 1) % 3], t[k]));
    }
    let lines: std::collections::BTreeSet<(usize, usize)> = borders.iter().flat_map(|b| (0..b.len()).map(|k| (b[k].0, b[(k + 1) % b.len()].0))).collect();
    while let Some((start, mut at)) = sides.iter().find(|s| *s.1 > 0).map(|s| *s.0) {
        let mut way = vec![start];
        loop {
            let from = way[way.len() - 1];
            *sides.get_mut(&(from, at))? -= 1;
            *sides.get_mut(&(at, from))? += 1;
            if at == start {
                break;
            }
            way.push(at);
            at = sides.range((at, 0)..=(at, usize::MAX)).find(|s| *s.1 > 0)?.0.1;
        }
        // Three or more points on the side of one triangle: that one is split at them instead.
        let n = way.len();
        let own = |k: usize| lines.contains(&(way[k], way[(k + 1) % n]));
        let other: Vec<usize> = (0..n).filter(|k| !own(*k)).collect();
        if let [k] = other[..] {
            let (to, from) = (way[k], way[(k + 1) % n]);
            let split = out.iter().enumerate().find_map(|(i, t)| (0..3).find(|c| (t[(c + 1) % 3], t[(c + 2) % 3]) == (from, to)).map(|c| (i, t[c])));
            if let Some((i, tip)) = split.filter(|s| !way.contains(&s.1)) {
                out.swap_remove(i);
                out.extend((1..n).map(|q| [tip, way[(k + q) % n], way[(k + q + 1) % n]]));
                continue;
            }
        }
        out.extend((1..way.len() - 1).map(|k| [start, way[k], way[k + 1]]).filter(|t| t[1] != t[2] && t[1] != start && t[2] != start));
    }
    Some(out)
}

/// The sides of triangles that are as good as a line, where the app could see a fold.
fn slivers<'a>(net: &'a Net, faces: &'a [[usize; 3]]) -> impl Iterator<Item = [usize; 2]> + 'a {
    let side = |t: &[usize; 3], k: usize| [t[k], t[(k + 1) % 3]];
    let thin = move |t: &&[usize; 3]| {
        let p = t.map(|k| net.points[k].at);
        cross(p[0], p[1], p[2]).abs() < 0.02 * (0..3).map(|k| dist(p[k], p[(k + 1) % 3])).fold(0.0, f64::max)
    };
    faces.iter().filter(thin).flat_map(move |t| (0..3).map(move |k| side(t, k)))
}

fn cross(a: P2, b: P2, c: P2) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

fn on_border(borders: &[Vec<(usize, f64)>], side: [usize; 2]) -> bool {
    borders.iter().any(|b| (0..b.len()).any(|k| { let s = [b[k].0, b[(k + 1) % b.len()].0]; s == side || s == [side[1], side[0]] }))
}

/// The mesh around a sheet's cells, with lines along its edges if `lines`. `None` if its faces
/// could not be filled.
pub fn mesh(stock: &Stock, name: &str, lines: bool) -> Option<Mesh> {
    let mut net = Net { stock, points: vec![], strokes: vec![], sides: BTreeMap::new() };
    net.trace();
    (0..net.strokes.len()).for_each(|k| net.smooth(k));
    net.join();
    let mut m = Mesh { name: name.into(), color: [0.80, 0.62, 0.40], ..Mesh::default() };
    let mut corners = Corners::default();
    let solid = |i: i64, j: i64| net.height(i, j) > stock.bottom;
    // Its underside, then each level with the walls down from there.
    for (_, borders) in net.areas(&|i, j| u64::from(solid(i, j))) {
        let faces = fill(&net, &borders)?;
        for side in slivers(&net, &faces).filter(|s| !on_border(&borders, *s)) {
            let side = side.map(|p| corners.get(&mut m, &net, p, stock.bottom));
            m.plain.push(side);
        }
        for t in faces {
            let [a, b, c] = t.map(|p| corners.get(&mut m, &net, p, stock.bottom));
            m.triangles.push([a, c, b]);
        }
    }
    for (z, borders) in net.areas(&|i, j| if solid(i, j) { net.height(i, j).to_bits() } else { 0 }) {
        let faces = fill(&net, &borders)?;
        for side in slivers(&net, &faces).filter(|s| !on_border(&borders, *s)) {
            let side = side.map(|p| corners.get(&mut m, &net, p, z));
            m.plain.push(side);
        }
        for t in faces {
            let t = t.map(|p| corners.get(&mut m, &net, p, z));
            m.triangles.push(t);
        }
        // The narrow terraces of a slope have no lines: there are too many of them.
        let around: f64 = borders.iter().map(|b| (0..b.len()).map(|k| dist(net.points[b[k].0].at, net.points[b[(k + 1) % b.len()].0].at)).sum::<f64>()).sum();
        let terrace = borders.iter().map(|b| net.size(b)).sum::<f64>() < TERRACE * stock.cell * around / 2.0;
        for b in &borders {
            let n = b.len();
            let turn = |k: usize| {
                let [p, q, r] = [(k + n - 1) % n, k, (k + 1) % n].map(|k| net.points[b[k].0].at);
                let (u, v) = (sub(q, p), sub(r, q));
                (u[0] * v[1] - u[1] * v[0]).atan2(u[0] * v[0] + u[1] * v[1]).abs().to_degrees()
            };
            for k in 0..n {
                let (from, (to, low)) = ((k + n - 1) % n, b[k]);
                if low >= z {
                    continue;
                }
                let hidden = !lines || terrace || z - low < STEP;
                let mut up = |p: usize, m: &mut Mesh| -> Vec<u32> {
                    let between = net.points[p].levels.iter().copied().filter(|l| *l > low && *l < z);
                    let all: Vec<f64> = std::iter::once(low).chain(between).chain([z]).collect();
                    all.into_iter().map(|z| corners.get(m, &net, p, z)).collect()
                };
                let (left, right) = (up(b[from].0, &mut m), up(to, &mut m));
                let (mut i, mut j) = (0, 0);
                while i + 1 < left.len() || j + 1 < right.len() {
                    let next = |side: &[u32], k: usize| side.get(k + 1).map_or(f64::MAX, |c| m.points[*c as usize][2]);
                    if next(&left, i) < next(&right, j) {
                        m.triangles.push([left[i], right[j], left[i + 1]]);
                        i += 1;
                    } else {
                        m.triangles.push([left[i], right[j], right[j + 1]]);
                        j += 1;
                    }
                }
                if hidden {
                    m.plain.extend([[left[0], right[0]], [left[left.len() - 1], right[right.len() - 1]]]);
                }
                let p = &net.points[to];
                if hidden || !p.sharp && (turn(k) > LINE_ANGLE || !p.levels.is_empty()) {
                    m.plain.extend(right.windows(2).map(|w| [w[0], w[1]]));
                }
            }
        }
    }
    Some(m)
}

fn lerp(a: P2, b: P2, t: f64) -> P2 {
    add(a, sub(b, a), t)
}
