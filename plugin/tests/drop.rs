//! The drop-cutter against a brute-force search over densely sampled triangles.

use solidcraft_cnc::drop::{Part, Shape};

/// Repeatable numbers in 0..1.
struct Dice(u64);
impl Dice {
    fn roll(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

#[test]
fn it_agrees_with_brute_force() {
    let mut d = Dice(0x9E3779B97F4A7C15);
    for round in 0..150 {
        let mut p = || [d.roll() * 12.0, d.roll() * 12.0, d.roll() * 8.0];
        let tris: Vec<[[f64; 3]; 3]> = (0..4).map(|_| [p(), p(), p()]).collect();
        let part = Part::new(tris.iter().copied());
        let c = [d.roll() * 12.0, d.roll() * 12.0];
        for shape in [Shape::Flat, Shape::Ball, Shape::Cone { angle: 90.0, tip: 0.0 }, Shape::Cone { angle: 60.0, tip: 0.4 }, Shape::Bull(0.5)] {
            let r = 1.0 + d.roll() * 3.0;
            let mut want = -50.0_f64;
            const N: usize = 160;
            for t in &tris {
                for i in 0..=N {
                    for j in 0..=N - i {
                        let (u, v) = (i as f64 / N as f64, j as f64 / N as f64);
                        let q = [0, 1, 2].map(|k| t[0][k] * (1.0 - u - v) + t[1][k] * u + t[2][k] * v);
                        let away = (q[0] - c[0]).hypot(q[1] - c[1]);
                        if away <= r {
                            want = want.max(q[2] - shape.rise(r, away));
                        }
                    }
                }
            }
            let got = part.height(c, r, shape, -50.0);
            // Sampling misses at most a little, and never finds more. A steep triangle at the
            // rim can hide between samples, so only the safe side is strict there.
            assert!(got >= want - 1e-9, "round {round} {shape:?}: {got} below {want}");
            assert!(got <= want + 0.8 || want == -50.0, "round {round} {shape:?}: {got} far above {want}");
        }
    }
}

#[test]
fn known_heights() {
    // A roof: 45 degrees up to a ridge along Y at x = 10, z = 10.
    let roof = |x0: f64, x1: f64| [[[x0, 0.0, 0.0], [x1, 0.0, 10.0], [x1, 20.0, 10.0]], [[x0, 0.0, 0.0], [x1, 20.0, 10.0], [x0, 20.0, 0.0]]];
    let part = Part::new(roof(0.0, 10.0).into_iter().chain(roof(20.0, 10.0)));
    let at = |x: f64, r: f64, s: Shape| part.height([x, 10.0], r, s, 0.0);
    assert!((at(10.0, 3.0, Shape::Ball) - 10.0).abs() < 1e-9);
    // A ball on a 45 degree slope: its centre is r * sqrt(2) above the face.
    assert!((at(5.0, 2.0, Shape::Ball) - (5.0 + 2.0 * 2f64.sqrt() - 2.0)).abs() < 1e-9);
    assert!((at(5.0, 2.0, Shape::Flat) - 7.0).abs() < 1e-9);
    // The corner's centre is half a millimetre further in than the flat cutter's corner.
    assert!((at(5.0, 2.0, Shape::Bull(0.5)) - (5.0 + 1.5 + 0.5 * 2f64.sqrt() - 0.5)).abs() < 1e-9);
    assert!((at(5.0, 2.0, Shape::Cone { angle: 60.0, tip: 0.0 }) - 5.0).abs() < 1e-9);
}
