//! The workpiece's picture: closed, round where it is round, straight where it is straight.

use solidcraft_cnc::drop::Shape;
use solidcraft_cnc::sim::{Mesh, Stock};
use solidcraft_cnc::smooth;
use std::collections::BTreeMap;

fn sheet(w: f64, h: f64, cells: usize) -> Stock {
    Stock::new([0.0, 0.0, w, h], 0.0, 20.0, 0.0, cells)
}

/// Every side lies between as many triangles that run along it as back. Gives the volume.
fn closed(m: &Mesh) -> f64 {
    let mut sides = BTreeMap::<(u32, u32), i32>::new();
    let mut volume = 0.0;
    for t in &m.triangles {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            assert_ne!(a, b);
            *sides.entry((a.min(b), a.max(b))).or_default() += if a < b { 1 } else { -1 };
        }
        let [a, b, c] = t.map(|k| m.points[k as usize]);
        volume += (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0])) / 6.0;
    }
    let open = sides.values().filter(|n| **n != 0).count();
    assert_eq!(open, 0, "of {} sides", sides.len());
    volume
}

fn cells(s: &Stock) -> f64 {
    s.heights.iter().map(|h| h.max(s.bottom) - s.bottom).sum::<f64>() * s.cell * s.cell
}

fn checked(s: &Stock) -> Mesh {
    let m = smooth::mesh(s, "", true).expect("a mesh");
    let (got, want) = (closed(&m), cells(s));
    assert!((got - want).abs() < 0.01 * want, "{got} instead of {want}");
    m
}

#[test]
fn a_box_stays_a_box() {
    let m = checked(&sheet(50.0, 30.0, 100));
    assert_eq!((m.points.len(), m.triangles.len()), (8, 12));
    assert!(m.points.iter().all(|p| (p[0] == 0.0 || (p[0] - 50.0).abs() < 1e-9) && (p[1] == 0.0 || (p[1] - 30.0).abs() < 1e-9)));
}

#[test]
fn holes_are_round_and_slots_are_straight() {
    for (r, cells) in [(3.0, 240), (4.0, 240), (11.3, 240), (35.0, 240), (35.0, 400)] {
        let mut s = sheet(200.0, 120.0, cells);
        s.disc([61.3, 57.7], r, 8.0);
        let m = checked(&s);
        let wall: Vec<[f64; 3]> = m.points.iter().copied().filter(|p| (p[2] - 8.0).abs() < 1e-9).collect();
        assert!(wall.len() > 7);
        // The cells' own corners are up to 0.7 cells off.
        let off = wall.iter().map(|p| ((p[0] - 61.3).hypot(p[1] - 57.7) - r).abs()).fold(0.0, f64::max);
        assert!(off < 0.5 * s.cell + 0.01, "D{}: {:.2} cells off", 2.0 * r, off / s.cell);
    }
    // A slanted slot: the middles of its walls' lines lie on a line each.
    for (x, y) in [(180.0, 31.0), (180.0, 60.0), (150.0, 110.0)] {
        let mut s = sheet(200.0, 120.0, 240);
        let (a, d) = ([20.0, 20.0], (x - 20.0_f64).hypot(y - 20.0));
        s.slot(a, [x, y], 5.0, 8.0);
        let m = checked(&s);
        for p in m.points.iter().filter(|p| (p[2] - 8.0).abs() < 1e-9) {
            let along = ((p[0] - a[0]) * (x - a[0]) + (p[1] - a[1]) * (y - a[1])) / d;
            let beside = ((p[1] - a[1]) * (x - a[0]) - (p[0] - a[0]) * (y - a[1])).abs() / d;
            assert!(!(8.0..d - 8.0).contains(&along) || (beside - 5.0).abs() < 0.55 * s.cell, "{beside} at {along}");
        }
    }
}

#[test]
fn a_rectangular_pocket_keeps_its_corners() {
    let mut s = sheet(60.0, 60.0, 240);
    for (k, h) in s.heights.iter_mut().enumerate() {
        let (i, j) = (k % 240, k / 240);
        if (40..120).contains(&i) && (60..200).contains(&j) {
            *h = 5.0;
        }
    }
    let m = checked(&s);
    assert_eq!(m.points.len(), 16);
}

#[test]
fn any_heights_make_a_closed_mesh() {
    // Slopes, levels that end at round walls, islands, cells that touch at a corner only.
    let mut s = sheet(200.0, 120.0, 240);
    s.sweep([10.0, 30.0, 20.0], [190.0, 40.0, 2.0], 9.0, Shape::Flat);
    s.sweep([30.0, 90.0, 12.0], [160.0, 70.0, 5.0], 12.0, Shape::Ball);
    s.slot([20.0, 10.0], [180.0, 110.0], 6.0, 7.0);
    s.disc([100.0, 60.0], 30.0, 11.0);
    s.disc([150.0, 30.0], 15.0, -1.0);
    s.disc([0.0, 120.0], 15.0, -1.0);
    checked(&s.rounded());
    let mut seed = 7_u32;
    for levels in [2, 3, 5] {
        let mut s = sheet(30.0, 30.0, 40);
        for h in &mut s.heights {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            *h = f64::from((seed >> 16) % levels) * 5.0;
        }
        if let Some(m) = smooth::mesh(&s, "", true) {
            closed(&m);
        }
    }
}
