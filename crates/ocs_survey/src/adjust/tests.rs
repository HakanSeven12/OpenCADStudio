//! Tests of the adjustment: textbook networks with published results,
//! and synthetic networks at real MGA coordinates with known errors.
//!
//! The textbook networks are the ones GNU Gama 2.33 (Čepek, A., Czech
//! Technical University in Prague; GPL) ships in tests/gama-local/input,
//! each citing its source; their results were checked against gama-local
//! 2.33 run on the same input. Gama works in x (north here), y (east),
//! angles clockwise from x, gons; the conversions are below.

use super::*;
use crate::geodesy::TransverseMercator;

fn gon(g: f64) -> f64 {
    g * PI / 200.0
}

/// Centesimal seconds (0.0001 gon).
fn cc(c: f64) -> f64 {
    gon(c * 1e-4)
}

fn point(name: &str, east: f64, north: f64, elevation: f64) -> NetworkPoint {
    NetworkPoint::new(name, east, north, elevation)
}

fn obs(from: &str, to: &str, kind: Kind, sd: f64) -> Observation {
    Observation {
        from: from.into(),
        to: to.into(),
        kind,
        sd,
        centring: Centring::default(),
        record: None,
        file: None,
    }
}

fn dir(from: &str, to: &str, g: f64, sd: f64) -> Observation {
    obs(
        from,
        to,
        Kind::Direction {
            set: from.into(),
            value: gon(g),
        },
        sd,
    )
}

fn dist(from: &str, to: &str, d: f64, sd: f64) -> Observation {
    obs(from, to, Kind::Distance { value: d }, sd)
}

fn result_of(a: &Adjustment, index: usize) -> &ObservationResult {
    a.observations
        .iter()
        .find(|r| {
            r.source
                == (Source::Observation {
                    index,
                    component: 0,
                })
        })
        .expect("an observation result")
}

/// The redundancy numbers of all observations add up to the degrees of
/// freedom (Ghilani, Adjustment Computations, 6th ed., §21.6).
fn redundancies_add_up(a: &Adjustment) {
    let sum: f64 = a.observations.iter().map(|o| o.redundancy).sum();
    near(sum, a.dof as f64, 1e-6, "sum of redundancy numbers");
}

fn near(a: f64, b: f64, tol: f64, what: &str) {
    assert!((a - b).abs() <= tol, "{what}: {a} vs {b} (tolerance {tol})");
}

/// Mikhail, E. M.: Observations and Least Squares, 1976, Example 7.4,
/// Adjustment of a Level Net (p. 147). A held at 800.000; σ of a height
/// difference 10 mm·√(km). The book gives B 825.220, C 835.535, D 809.535,
/// E 830.846 (to the mm, rounded in its hand computation); gama-local
/// 2.33 the exact values below, vᵀPv 161.71 with 4 degrees of freedom.
#[test]
fn mikhail_level_net() {
    let mut points = vec![point("A", 0.0, 0.0, 800.0).fixed()];
    for (n, z) in [("B", 825.42), ("C", 835.76), ("D", 809.88), ("E", 831.2)] {
        points.push(point(n, 0.0, 0.0, z));
    }
    let dh = |f: &str, t: &str, v: f64, km: f64| {
        obs(f, t, Kind::HeightDifference { value: v }, 0.010 * km.sqrt())
    };
    let network = Network {
        points,
        observations: vec![
            dh("A", "B", 25.42, 18.1),
            dh("B", "C", 10.34, 9.4),
            dh("C", "A", -35.20, 14.2),
            dh("B", "D", -15.54, 17.6),
            dh("D", "E", 21.32, 13.5),
            dh("E", "C", 4.82, 9.9),
            dh("E", "A", -31.02, 13.8),
            dh("C", "D", -26.11, 14.0),
        ],
    };
    let settings = Settings {
        dimension: Dimension::Vertical,
        ..Settings::default()
    };
    let a = adjust(&network, &settings).unwrap();
    assert!(a.converged);
    assert_eq!(a.dof, 4);
    assert_eq!(a.datum, Datum::Constrained);
    for (n, book, gama) in [
        ("B", 825.220, 825.220_624_327_9),
        ("C", 835.535, 835.535_430_220_6),
        ("D", 809.535, 809.533_928_216_7),
        ("E", 830.846, 830.846_028_698_9),
    ] {
        let p = a.point(n).unwrap();
        near(p.elevation, book, 0.0015, n);
        near(p.elevation, gama, 1e-7, n);
    }
    near(a.vtpv, 161.713_69, 1e-4, "vtpv");
    near(a.reference_factor, 6.358_334_9, 1e-6, "reference factor");
    // Gama's covariance of B (a posteriori): 32585.452 mm².
    near(
        a.point("B").unwrap().sd_elevation.unwrap(),
        0.180_514,
        1e-6,
        "sd B",
    );
    // Residual A→B: adjusted 25.2206 − observed 25.42. Its redundancy
    // number, rᵢ = (I − A Q Aᵀ P)ᵢᵢ, checked independently with numpy:
    // 0.554694 (gama's "f" is a different measure, its degree of control).
    let r = result_of(&a, 0);
    near(r.residual, -0.199_376, 1e-6, "v A-B");
    near(r.redundancy, 0.554_694, 1e-6, "redundancy A-B");
    redundancies_add_up(&a);
    // σ̂0 = 6.36 is far outside the chi-square bounds: the test fails.
    assert!(!a.chi_square.unwrap().passed);
}

/// Charamza, F.: GEODET/PC, User's Guide, Zdiby 1990, Appendix B, p. 238:
/// a network of directions (σ 10 cc) and distances (σ 5 mm), points 1 and
/// 2 held. gama-local 2.33: vᵀPv 34.3559 (3435.59 with its σ0 of 10), 37
/// degrees of freedom, m0'/m0 0.964, and the coordinates and standard
/// deviations below (a posteriori).
#[test]
fn geodet_pc_direction_network() {
    let s_dir = cc(10.0);
    let s_dist = 0.005;
    // Gama's adjusted coordinates (x north, y east) and standard
    // deviations in mm.
    let truth = [
        ("403", 1_054_612.595_22, 644_373.608_48, 3.7, 4.3),
        ("407", 1_054_821.163_14, 644_025.975_42, 2.6, 2.3),
        ("409", 1_054_703.670_30, 643_769.618_15, 2.7, 2.9),
        ("411", 1_054_614.588_72, 643_487.045_50, 3.1, 4.1),
        ("413", 1_054_700.743_54, 643_249.947_26, 5.6, 4.2),
        ("416", 1_054_931.433_69, 643_315.193_51, 4.2, 2.8),
        ("418", 1_055_216.472_35, 643_580.486_99, 2.9, 3.6),
        ("420", 1_055_139.898_86, 643_814.894_55, 2.5, 2.8),
        ("422", 1_055_167.222_37, 644_041.461_42, 2.7, 2.5),
        ("424", 1_055_205.411_42, 644_318.243_00, 3.1, 3.6),
    ];
    let mut points = vec![
        point("1", 644_498.590, 1_054_980.484, 0.0).fixed(),
        point("2", 643_654.101, 1_054_933.801, 0.0).fixed(),
    ];
    // Start half a metre off, to make the iterations work.
    for (i, (n, x, y, ..)) in truth.iter().enumerate() {
        let k = if i % 2 == 0 { 0.5 } else { -0.4 };
        points.push(point(n, y + k, x - k, 0.0));
    }
    let d = |f, t, g| dir(f, t, g, s_dir);
    let s = |f, t, m| dist(f, t, m, s_dist);
    let observations = vec![
        d("1", "2", 0.0),
        d("1", "422", 28.2057),
        d("1", "424", 60.4906),
        d("1", "403", 324.3662),
        d("1", "407", 382.8182),
        s("1", "2", 845.777),
        s("1", "422", 493.793),
        s("1", "424", 288.301),
        s("1", "403", 388.536),
        s("1", "407", 498.750),
        d("2", "1", 0.0),
        d("2", "407", 22.2376),
        d("2", "409", 73.8984),
        d("2", "411", 134.2090),
        d("2", "416", 203.0706),
        d("2", "418", 287.2951),
        d("2", "420", 345.6928),
        d("2", "422", 368.9908),
        s("2", "407", 388.562),
        s("2", "409", 257.498),
        s("2", "411", 360.282),
        s("2", "416", 338.919),
        s("2", "418", 292.094),
        s("2", "420", 261.408),
        s("2", "422", 452.249),
        d("403", "1", 0.0),
        d("403", "407", 313.5542),
        s("403", "407", 405.4030),
        d("407", "1", 0.0),
        d("407", "403", 55.1013),
        d("407", "409", 193.3410),
        d("407", "2", 239.4204),
        d("407", "422", 323.5443),
        s("407", "409", 281.997),
        s("407", "422", 346.415),
        d("409", "2", 0.0),
        d("409", "407", 102.2575),
        d("409", "411", 310.1751),
        s("409", "411", 296.281),
        d("411", "2", 0.0),
        d("411", "409", 49.8647),
        d("411", "413", 291.4953),
        d("411", "416", 337.6667),
        s("411", "413", 252.266),
        s("411", "416", 360.449),
        d("413", "411", 0.0),
        d("413", "416", 295.3582),
        s("413", "416", 239.745),
        d("416", "2", 0.0),
        d("416", "411", 68.8065),
        d("416", "413", 117.9922),
        d("416", "418", 348.1606),
        s("416", "418", 389.397),
        d("418", "2", 0.0),
        d("418", "416", 63.9347),
        d("418", "420", 336.3190),
        s("418", "420", 246.594),
        d("420", "2", 0.0),
        d("420", "418", 77.9221),
        d("420", "422", 250.1804),
        s("420", "422", 228.207),
        d("422", "2", 0.0),
        d("422", "420", 26.8834),
        d("422", "424", 225.7964),
        d("422", "1", 259.2124),
        d("422", "407", 337.3724),
        s("422", "424", 279.405),
        d("424", "1", 0.0),
        d("424", "422", 134.2955),
    ];
    let network = Network {
        points,
        observations,
    };
    let settings = Settings {
        dimension: Dimension::Horizontal,
        ..Settings::default()
    };
    let a = adjust(&network, &settings).unwrap();
    assert!(a.converged);
    assert!(a.iterations >= 2);
    assert_eq!(a.equations, 69);
    assert_eq!(a.unknowns, 32);
    assert_eq!(a.dof, 37);
    near(a.vtpv, 34.3559, 1e-3, "vtpv");
    near(a.reference_factor, 0.964, 5e-4, "reference factor");
    for (n, x, y, sx, sy) in truth {
        let p = a.point(n).unwrap();
        near(p.north, x, 2e-5, n);
        near(p.east, y, 2e-5, n);
        near(p.sd_north.unwrap() * 1e3, sx, 0.051, n);
        near(p.sd_east.unwrap() * 1e3, sy, 0.051, n);
    }
    // Error ellipse of 413: gama's one-sigma a 6.1 mm, b 3.5 mm, major
    // axis at 168.2 gon.
    let e = a.point("413").unwrap().ellipse.unwrap();
    let k = stats::chi_square_quantile(0.95, 2.0).sqrt();
    near(e.semi_major / k * 1e3, 6.1, 0.051, "a 413");
    near(e.semi_minor / k * 1e3, 3.5, 0.051, "b 413");
    near(e.azimuth, gon(168.2), gon(0.06), "alpha 413");
    // Residuals and redundancy numbers (gama's v, f[%]).
    let r = result_of(&a, 0);
    near(r.residual, cc(9.170), cc(0.002), "v 1-2");
    let r = result_of(&a, 34);
    near(r.residual, -0.009_448, 2e-6, "v 407-422");
    redundancies_add_up(&a);
    // Its standardized residual is the largest, as in gama.
    let largest = a
        .observations
        .iter()
        .max_by(|p, q| {
            let w = |o: &ObservationResult| o.standardized.unwrap_or(0.0).abs();
            w(p).total_cmp(&w(q))
        })
        .unwrap();
    assert_eq!(
        largest.source,
        Source::Observation {
            index: 34,
            component: 0
        }
    );
    assert!(a.chi_square.unwrap().passed);
}

/// Škorepa, Z. – Dušek, R.: Aplikace singulárního rozkladu matice ...,
/// Geodetický a kartografický obzor 41/83, 1995, no. 7: a free network of
/// angles (σ 15 cc) and distances (σ 20 mm), the datum on points 1–3 by
/// inner constraints. gama-local 2.33 (a priori): vᵀPv 5.16392, 8 degrees
/// of freedom, defect 3, and the coordinates and standard deviations
/// below.
#[test]
fn skorepa_dusek_free_network() {
    let given = [
        ("1", 1_118_103.84, 668_559.14),
        ("2", 1_117_697.19, 667_132.98),
        ("3", 1_119_159.92, 667_054.59),
        ("4", 1_119_260.13, 667_932.57),
    ];
    let points = given
        .iter()
        .map(|(n, x, y)| NetworkPoint {
            datum: *n != "4",
            ..point(n, *y, *x, 0.0)
        })
        .collect();
    let s_ang = cc(15.0);
    let ang = |at: &str, bs: &str, fs: &str, g: f64| {
        obs(
            at,
            fs,
            Kind::Angle {
                backsight: bs.into(),
                value: gon(g),
            },
            s_ang,
        )
    };
    let s = |f, t, m| dist(f, t, m, 0.020);
    let network = Network {
        points,
        observations: vec![
            s("1", "3", 1838.258),
            s("1", "2", 1483.050),
            ang("1", "2", "3", 56.6464),
            s("2", "3", 1464.841),
            ang("2", "4", "1", 52.2111),
            ang("2", "3", "4", 33.5127),
            ang("2", "3", "1", 85.7233),
            s("3", "4", 883.684),
            ang("3", "1", "2", 57.6310),
            ang("3", "4", "1", 46.1976),
            ang("3", "4", "2", 103.8266),
            s("4", "2", 1755.639),
            ang("4", "2", "3", 62.6593),
        ],
    };
    let settings = Settings {
        dimension: Dimension::Horizontal,
        scale_by_reference_factor: false,
        ..Settings::default()
    };
    let a = adjust(&network, &settings).unwrap();
    assert!(a.converged);
    assert_eq!(a.datum, Datum::Free { defect: 3 });
    assert_eq!(a.dof, 8);
    near(a.vtpv, 5.163_92, 1e-4, "vtpv");
    for (n, x, y, sx, sy) in [
        ("1", 1_118_103.842_87, 668_559.168_85, 5.4, 9.3),
        ("2", 1_117_697.174_23, 667_132.957_06, 7.4, 7.8),
        ("3", 1_119_159.932_89, 667_054.584_09, 7.4, 6.5),
        ("4", 1_119_260.147_63, 667_932.575_84, 13.0, 16.2),
    ] {
        let p = a.point(n).unwrap();
        near(p.north, x, 2e-5, n);
        near(p.east, y, 2e-5, n);
        near(p.sd_north.unwrap() * 1e3, sx, 0.051, n);
        near(p.sd_east.unwrap() * 1e3, sy, 0.051, n);
    }
    // Distance 1→3: v −24.765 mm, redundancy 24.5%.
    let r = result_of(&a, 0);
    near(r.residual, -0.024_765, 2e-6, "v 1-3");
    redundancies_add_up(&a);
}

/// Local 3D Network, Department of Special Geodesy, Faculty of Civil
/// Engineering, Czech Technical University in Prague (in GNU Gama's
/// tests): directions (σ 4 cc), slope distances (σ 1 mm) and zenith angles
/// (σ 4 cc) from two stations, a free 3D network with its datum on the two
/// stations. gama-local 2.33 (a priori): vᵀPv 12.903 (206.448 with its σ0
/// of 4), 15 degrees of freedom, defect 4.
#[test]
fn ctu_local_3d_network() {
    let truth = [
        ("1", 31.063_73, 14.921_76, 0.325_25),
        ("2", 4.401_35, 15.100_21, 1.133_97),
        ("3", -6.487_06, -41.972_93, 10.717_02),
        ("4", 14.923_81, -41.976_94, 10.708_62),
        ("5", 16.193_86, 13.300_48, -0.969_97),
        ("141", -1.792_91, -2.046_96, 0.113_15),
        ("142", 10.264_91, -2.621_04, -0.086_15),
    ];
    let mut points: Vec<NetworkPoint> = truth[..5]
        .iter()
        .map(|(n, x, y, z)| point(n, y + 0.03, x - 0.02, z + 0.01))
        .collect();
    points.push(NetworkPoint {
        datum: true,
        ..point("141", -2.047, -1.792, 0.113)
    });
    points.push(NetworkPoint {
        datum: true,
        ..point("142", -2.621, 10.264, -0.086)
    });
    let sd = cc(4.0);
    let mut observations = Vec::new();
    let station = |from: &str,
                   dirs: &[(&str, f64)],
                   slopes: &[(&str, f64)],
                   zen: &[(&str, f64)],
                   out: &mut Vec<Observation>| {
        for (t, g) in dirs {
            out.push(dir(from, t, *g, sd));
        }
        for (t, m) in slopes {
            out.push(obs(
                from,
                t,
                Kind::SlopeDistance {
                    value: *m,
                    instrument_height: 0.0,
                    target_height: 0.0,
                    grid_factor: 1.0,
                },
                0.001,
            ));
        }
        for (t, g) in zen {
            out.push(obs(
                from,
                t,
                Kind::Zenith {
                    value: gon(*g),
                    instrument_height: 0.0,
                    target_height: 0.0,
                    grid_factor: 1.0,
                },
                sd,
            ));
        }
    };
    station(
        "141",
        &[
            ("5", 0.0),
            ("2", 32.9614),
            ("3", 247.5799),
            ("4", 280.2704),
            ("142", 352.0014),
            ("1", 385.3791),
        ],
        &[
            ("2", 18.2605),
            ("3", 41.577),
            ("4", 44.566),
            ("142", 12.073),
            ("1", 36.9805),
        ],
        &[
            ("5", 102.9145),
            ("2", 96.4396),
            ("3", 83.5817),
            ("4", 84.7182),
            ("142", 101.0509),
            ("1", 99.6349),
        ],
        &mut observations,
    );
    station(
        "142",
        &[
            ("5", 0.0),
            ("2", 43.0365),
            ("141", 119.6653),
            ("3", 197.0721),
            ("4", 230.1957),
            ("1", 367.3006),
        ],
        &[
            ("2", 18.7065),
            ("141", 12.0725),
            ("3", 44.1125),
            ("4", 41.0733),
            ("1", 27.2118),
        ],
        &[
            ("5", 103.3086),
            ("2", 95.8442),
            ("141", 98.9495),
            ("3", 84.2490),
            ("4", 83.0701),
            ("1", 99.0375),
        ],
        &mut observations,
    );
    let network = Network {
        points,
        observations,
    };
    let settings = Settings {
        dimension: Dimension::Full,
        scale_by_reference_factor: false,
        ..Settings::default()
    };
    let a = adjust(&network, &settings).unwrap();
    assert!(a.converged);
    assert_eq!(a.datum, Datum::Free { defect: 4 });
    assert_eq!(a.dof, 15);
    near(a.vtpv, 206.448 / 16.0, 1e-3, "vtpv");
    for (n, x, y, z) in truth {
        let p = a.point(n).unwrap();
        near(p.north, x, 2e-5, n);
        near(p.east, y, 2e-5, n);
        near(p.elevation, z, 2e-5, n);
    }
    // Slope distance 141→3: v −1.043 mm, redundancy 34.4%.
    let r = result_of(&a, 7);
    near(r.residual, -0.001_043, 2e-6, "v 141-3");
    redundancies_add_up(&a);
}

// ---------------------------------------------------------------------
// Synthetic networks at real coordinates (MGA2020 zone 56): observations
// computed from known points, with known errors added.

/// A small deterministic noise source: roughly normal, mean 0, σ 1.
struct Noise(u64);

impl Noise {
    fn next(&mut self) -> f64 {
        // Sum of 12 uniforms − 6 (Irwin–Hall), from a 64-bit LCG.
        let mut s = 0.0;
        for _ in 0..12 {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            s += (self.0 >> 11) as f64 / (1u64 << 53) as f64;
        }
        s - 6.0
    }
}

const SITE: [(&str, f64, f64, f64); 6] = [
    ("CP1", 501_234.567, 6_012_345.678, 23.456),
    ("CP2", 501_612.345, 6_012_398.123, 25.012),
    ("CP3", 501_701.234, 6_012_011.987, 21.789),
    ("CP4", 501_302.111, 6_011_903.456, 19.876),
    ("CP5", 501_455.555, 6_012_150.000, 22.222),
    ("CP6", 501_890.000, 6_012_220.000, 26.500),
];

fn azimuth(a: (f64, f64), b: (f64, f64)) -> f64 {
    (b.0 - a.0).atan2(b.1 - a.1)
}

/// A 2D network of every station seeing every other: directions (1") and
/// distances (2 mm), errors of that size added, plus `blunder` metres on
/// the distance CP2→CP5.
fn synthetic_2d(blunder: f64, noise: f64) -> Network {
    let sec = (1.0_f64 / 3600.0).to_radians();
    let mut rng = Noise(42);
    let mut points: Vec<NetworkPoint> = SITE
        .iter()
        .map(|(n, e, no, h)| point(n, e + 0.3, no - 0.2, *h))
        .collect();
    points[0] = point(SITE[0].0, SITE[0].1, SITE[0].2, SITE[0].3).fixed();
    points[1] = point(SITE[1].0, SITE[1].1, SITE[1].2, SITE[1].3).fixed();
    let mut observations = Vec::new();
    for (i, s) in SITE.iter().enumerate() {
        let zero = 0.123 * i as f64;
        for (j, t) in SITE.iter().enumerate() {
            if i == j {
                continue;
            }
            let az = azimuth((s.1, s.2), (t.1, t.2));
            observations.push(Observation {
                record: Some(format!("{}-{}", i, j)),
                ..dir_rad(s.0, t.0, az - zero + noise * sec * rng.next(), sec)
            });
            if j > i {
                let mut d = (t.1 - s.1).hypot(t.2 - s.2) + noise * 0.002 * rng.next();
                if s.0 == "CP2" && t.0 == "CP5" {
                    d += blunder;
                }
                observations.push(dist(s.0, t.0, d, 0.002));
            }
        }
    }
    Network {
        points,
        observations,
    }
}

fn dir_rad(from: &str, to: &str, value: f64, sd: f64) -> Observation {
    obs(
        from,
        to,
        Kind::Direction {
            set: from.into(),
            value,
        },
        sd,
    )
}

fn horizontal() -> Settings {
    Settings {
        dimension: Dimension::Horizontal,
        ..Settings::default()
    }
}

#[test]
fn exact_observations_give_back_the_points() {
    let a = adjust(&synthetic_2d(0.0, 0.0), &horizontal()).unwrap();
    assert!(a.converged);
    assert!(a.vtpv < 1e-12, "{}", a.vtpv);
    for (n, e, no, _) in SITE {
        let p = a.point(n).unwrap();
        near(p.east, e, 1e-7, n);
        near(p.north, no, 1e-7, n);
    }
    assert_eq!(a.flagged().count(), 0);
}

#[test]
fn honest_errors_pass_the_chi_square_test() {
    let a = adjust(&synthetic_2d(0.0, 1.0), &horizontal()).unwrap();
    assert!(a.converged);
    let chi = a.chi_square.unwrap();
    assert!(chi.passed, "{} not in {}..{}", a.vtpv, chi.lower, chi.upper);
    assert_eq!(a.flagged().count(), 0);
    for (n, e, no, _) in SITE {
        let p = a.point(n).unwrap();
        // Within a few millimetres, and within the 95% ellipse's size.
        let off = (p.east - e).hypot(p.north - no);
        if let Some(el) = p.ellipse {
            assert!(off < el.semi_major * 1.5, "{n}: {off}");
        }
    }
}

#[test]
fn a_blunder_is_flagged() {
    let network = synthetic_2d(0.050, 1.0);
    let a = adjust(&network, &horizontal()).unwrap();
    let blunder = network
        .observations
        .iter()
        .position(|o| o.from == "CP2" && o.to == "CP5" && matches!(o.kind, Kind::Distance { .. }))
        .unwrap();
    let flagged: Vec<Source> = a.flagged().map(|o| o.source).collect();
    assert_eq!(
        flagged,
        vec![Source::Observation {
            index: blunder,
            component: 0
        }],
    );
    // The chi-square test fails too, and the residual shows the blunder
    // (less what the redundancy spreads to the others).
    assert!(!a.chi_square.unwrap().passed);
    let r = result_of(&a, blunder);
    assert!(r.residual < -0.050 * r.redundancy * 0.8, "{}", r.residual);
}

#[test]
fn a_free_network_moves_the_points_least() {
    let mut network = synthetic_2d(0.0, 1.0);
    for p in &mut network.points {
        p.horizontal = Hold::Free;
    }
    let a = adjust(&network, &horizontal()).unwrap();
    assert_eq!(a.datum, Datum::Free { defect: 3 });
    // Inner constraints: no mean shift, no mean rotation of the
    // corrections.
    let (se, sn) = a
        .points
        .iter()
        .fold((0.0, 0.0), |(e, n), p| (e + p.d_east, n + p.d_north));
    near(se, 0.0, 1e-9, "mean east shift");
    near(sn, 0.0, 1e-9, "mean north shift");
    // Another choice of datum points moves the network as a whole, but
    // the residuals stay the same.
    for p in &mut network.points[..2] {
        p.datum = true;
    }
    let b = adjust(&network, &horizontal()).unwrap();
    near(a.vtpv, b.vtpv, 1e-9, "vtpv");
    assert_eq!(a.dof, b.dof);
    redundancies_add_up(&a);
    // Two held points over-constrain it by one: one more degree of
    // freedom.
    let c = adjust(&synthetic_2d(0.0, 1.0), &horizontal()).unwrap();
    assert_eq!(c.dof, a.dof + 1);
}

#[test]
fn weighted_control_pulls_but_does_not_hold() {
    let mut network = synthetic_2d(0.0, 1.0);
    // Hold CP2 only to 10 mm, and give it 30 mm wrong.
    network.points[1].horizontal = Hold::Weighted(0.010);
    network.points[1].east += 0.030;
    let a = adjust(&network, &horizontal()).unwrap();
    let p = a.point("CP2").unwrap();
    assert!(p.d_east.abs() > 0.005, "{}", p.d_east);
    assert!(p.sd_east.unwrap() < 0.010);
    assert!(a.observations.iter().any(|o| matches!(
        o.source,
        Source::Control {
            point: 1,
            component: 0
        }
    )));
}

#[test]
fn an_unreachable_point_is_named() {
    let mut network = synthetic_2d(0.0, 0.0);
    network
        .points
        .push(point("LOST", 501_000.0, 6_012_000.0, 0.0));
    network.observations.push(dir_rad("CP1", "LOST", 1.0, 1e-5));
    let err = adjust(&network, &horizontal()).unwrap_err();
    assert_eq!(
        err,
        AdjustError::NotDetermined {
            points: vec!["LOST".into()]
        }
    );
}

#[test]
fn levelling_with_a_blunder() {
    // A double-run level network: every height difference twice, one of
    // them read 20 mm wrong.
    let mut rng = Noise(7);
    let mut points: Vec<NetworkPoint> = SITE
        .iter()
        .map(|(n, e, no, h)| point(n, *e, *no, h + 0.1))
        .collect();
    points[0].vertical = Hold::Fixed;
    points[0].elevation = SITE[0].3;
    let mut observations = Vec::new();
    for (i, s) in SITE.iter().enumerate() {
        let j = (i + 1) % SITE.len();
        let k = (i + 2) % SITE.len();
        for t in [j, k] {
            for run in 0..2 {
                let mut v = SITE[t].3 - s.3 + 0.001 * rng.next();
                if i == 2 && t == j && run == 1 {
                    v += 0.020;
                }
                observations.push(obs(
                    s.0,
                    SITE[t].0,
                    Kind::HeightDifference { value: v },
                    0.001,
                ));
            }
        }
    }
    let network = Network {
        points,
        observations,
    };
    let settings = Settings {
        dimension: Dimension::Vertical,
        ..Settings::default()
    };
    let a = adjust(&network, &settings).unwrap();
    let flagged: Vec<_> = a.flagged().map(|o| o.source).collect();
    let bad = network
        .observations
        .iter()
        .enumerate()
        .filter(|(_, o)| o.from == "CP3" && o.to == "CP4")
        .nth(1)
        .unwrap()
        .0;
    assert_eq!(
        flagged,
        vec![Source::Observation {
            index: bad,
            component: 0
        }]
    );
    for (n, .., h) in SITE {
        near(a.point(n).unwrap().elevation, h, 0.004, n);
    }
}

fn mga56() -> TransverseMercator {
    TransverseMercator::mga(56)
}

/// A GNSS network: vectors between the site's points computed from their
/// true earth-centred positions, with a realistic covariance, adjusted in
/// 3D with CP1 held.
#[test]
fn gnss_vectors_in_3d() {
    let tm = mga56();
    let separation = 22.5;
    let ecef = |e: f64, n: f64, h: f64| {
        let (lat, lon) = tm.inverse(e, n);
        GRS80.to_ecef(lat, lon, h + separation)
    };
    let mut rng = Noise(99);
    let mut points: Vec<NetworkPoint> = SITE
        .iter()
        .map(|(n, e, no, h)| NetworkPoint {
            separation,
            ..point(n, e - 0.4, no + 0.3, h + 0.5)
        })
        .collect();
    points[0] = NetworkPoint {
        separation,
        ..point(SITE[0].0, SITE[0].1, SITE[0].2, SITE[0].3).fixed()
    };
    // About 8 to 12 mm, correlated, in earth-centred terms; the errors
    // added are drawn from it (through its Cholesky factor).
    let cov = [6.4e-5, 1.0e-5, -1.0e-5, 1.2e-4, -3.0e-5, 1.5e-4];
    let l = nalgebra::Matrix3::new(
        cov[0], cov[1], cov[2], cov[1], cov[3], cov[4], cov[2], cov[4], cov[5],
    )
    .cholesky()
    .unwrap()
    .l();
    let mut observations = Vec::new();
    for (i, s) in SITE.iter().enumerate() {
        for t in &SITE[i + 1..] {
            let a = ecef(s.1, s.2, s.3);
            let b = ecef(t.1, t.2, t.3);
            let e = l * nalgebra::Vector3::new(rng.next(), rng.next(), rng.next());
            let delta = [b[0] - a[0] + e[0], b[1] - a[1] + e[1], b[2] - a[2] + e[2]];
            observations.push(obs(
                s.0,
                t.0,
                Kind::Vector {
                    delta,
                    covariance: cov,
                },
                0.0,
            ));
        }
    }
    let network = Network {
        points,
        observations,
    };
    let settings = Settings {
        dimension: Dimension::Full,
        projection: Some(tm),
        ..Settings::default()
    };
    let a = adjust(&network, &settings).unwrap();
    assert!(a.converged);
    assert_eq!(a.equations, 45);
    assert_eq!(a.dof, 45 - 15);
    assert!(a.chi_square.unwrap().passed, "{}", a.reference_factor);
    for (n, e, no, h) in SITE {
        let p = a.point(n).unwrap();
        near(p.east, e, 0.015, n);
        near(p.north, no, 0.015, n);
        near(p.elevation, h, 0.020, n);
    }
    // Without the projection a vector cannot be used.
    let err = adjust(
        &network,
        &Settings {
            projection: None,
            ..settings
        },
    )
    .unwrap_err();
    assert_eq!(err, AdjustError::NoProjection);
}

/// Total station slope distances and zenith angles over a long line with
/// earth curvature and refraction, instrument and target heights and a
/// grid factor, computed the way the observations are reduced; the
/// adjustment must give the points back.
#[test]
fn trigonometric_heights_with_curvature() {
    let (radius, k, factor) = (6_371_000.0, 0.13, 0.999_8);
    let (hi, ht) = (1.55, 1.8);
    let mut points: Vec<NetworkPoint> = SITE
        .iter()
        .map(|(n, e, no, h)| point(n, e + 0.05, no - 0.05, h - 0.2))
        .collect();
    points[0] = point(SITE[0].0, SITE[0].1, SITE[0].2, SITE[0].3).fixed();
    points[1].horizontal = Hold::Fixed;
    points[1].east = SITE[1].1;
    points[1].north = SITE[1].2;
    let mut observations = Vec::new();
    for (i, s) in SITE.iter().enumerate() {
        for (j, t) in SITE.iter().enumerate() {
            if i == j {
                continue;
            }
            let level = (t.1 - s.1).hypot(t.2 - s.2) / factor;
            let rise = t.3 + ht - s.3 - hi - (1.0 - k) * level * level / (2.0 * radius);
            let common = |kind| obs(s.0, t.0, kind, 0.0);
            observations.push(dir_rad(s.0, t.0, azimuth((s.1, s.2), (t.1, t.2)), 1e-5));
            observations.push(Observation {
                sd: 0.002,
                ..common(Kind::SlopeDistance {
                    value: level.hypot(rise),
                    instrument_height: hi,
                    target_height: ht,
                    grid_factor: factor,
                })
            });
            observations.push(Observation {
                sd: 1e-5,
                ..common(Kind::Zenith {
                    value: level.atan2(rise),
                    instrument_height: hi,
                    target_height: ht,
                    grid_factor: factor,
                })
            });
        }
    }
    let network = Network {
        points,
        observations,
    };
    let settings = Settings {
        dimension: Dimension::Full,
        earth_radius: Some(radius),
        refraction: k,
        ..Settings::default()
    };
    let a = adjust(&network, &settings).unwrap();
    assert!(a.converged);
    assert!(a.vtpv < 1e-12, "{}", a.vtpv);
    for (n, e, no, h) in SITE {
        let p = a.point(n).unwrap();
        near(p.east, e, 1e-6, n);
        near(p.north, no, 1e-6, n);
        near(p.elevation, h, 1e-6, n);
    }
}

#[test]
fn centring_weakens_short_lines() {
    let mut network = synthetic_2d(0.0, 0.0);
    for o in &mut network.observations {
        o.centring = Centring {
            instrument: 0.001,
            target: 0.002,
            height: 0.0,
        };
    }
    let a = adjust(&network, &horizontal()).unwrap();
    let r = result_of(&a, 0);
    let d = (SITE[1].1 - SITE[0].1).hypot(SITE[1].2 - SITE[0].2);
    let sec = (1.0_f64 / 3600.0).to_radians();
    near(
        r.sd,
        (sec * sec + (0.001_f64.powi(2) + 0.002_f64.powi(2)) / (d * d)).sqrt(),
        1e-12,
        "direction sd",
    );
}

// ---------------------------------------------------------------------
// Building a network from raw observations, and the report.

mod from_a_job {
    use super::super::build::{self, Options};
    use super::super::report;
    use super::*;
    use crate::model::{PointSource, SurveyJob, SurveyPoint};
    use crate::observations::{
        CoordinateSystem, Instrument, Measurement, Observation as Raw, Observations, Orientation,
        Station, Target, TotalStationShot,
    };

    fn job_point(name: &str, e: f64, n: f64, z: f64) -> SurveyPoint {
        SurveyPoint {
            name: name.into(),
            record_id: None,
            east: e,
            north: n,
            elevation: Some(z),
            code: String::new(),
            description1: None,
            description2: None,
            features: Vec::new(),
            source: PointSource::TotalStation,
            method: None,
            classification: None,
            precision: None,
            time_stamp: None,
            geodetic: None,
        }
    }

    fn shot(
        id: &str,
        point: &str,
        circle: f64,
        zenith: f64,
        distance: f64,
        orientation: &str,
        mean: bool,
    ) -> Raw {
        Raw {
            record_id: id.into(),
            point: point.into(),
            code: String::new(),
            classification: None,
            method: None,
            deleted: false,
            measurement: Measurement::TotalStation(TotalStationShot {
                horizontal_circle: circle,
                vertical_circle: zenith,
                slope_distance: Some(distance),
                face: None,
                horizontal_error: None,
                vertical_error: None,
                distance_error: None,
                station_id: Some("S1".into()),
                orientation_id: Some(orientation.into()),
                target_id: Some("T1".into()),
                mean_of: mean.then_some([1, 1, 2]),
            }),
            computed: None,
        }
    }

    /// A station at A shooting B and C in a round (face 1, face 2, then
    /// the controller's mean), then B again after re-orienting. Local grid,
    /// scale 1; B due north 100 m, C due east 50 m, all at one height.
    fn job() -> (SurveyJob, Observations) {
        let job = SurveyJob {
            points: vec![
                job_point("A", 1000.0, 2000.0, 10.0),
                job_point("B", 1000.0, 2100.0, 10.0),
                job_point("C", 1050.0, 2000.0, 10.0),
            ],
            ..SurveyJob::default()
        };
        let mut o = Observations {
            coordinate_system: CoordinateSystem {
                scale_only: Some(1.0),
                ..CoordinateSystem::default()
            },
            ..Observations::default()
        };
        o.stations.insert(
            "S1".into(),
            Station {
                name: "A".into(),
                instrument_height: 1.5,
                measured_height: None,
                scale_factor: 1.0,
                instrument_id: Some("I1".into()),
                atmosphere_id: None,
                kind: None,
            },
        );
        o.instruments.insert(
            "I1".into(),
            Instrument {
                horizontal_angle_precision: Some(1.0 / 3600.0),
                vertical_angle_precision: Some(1.0 / 3600.0),
                edm_precision: Some(0.001),
                edm_ppm: Some(1.5),
                centring_error: Some(0.001),
                ..Instrument::default()
            },
        );
        for id in ["O1", "O2"] {
            o.orientations.insert(
                id.into(),
                Orientation {
                    station_record: Some("S1".into()),
                    station: "A".into(),
                    backsight: Some("B".into()),
                    correction: 0.0,
                    face1_reading: Some(0.0),
                    face2_reading: Some(180.0),
                },
            );
        }
        o.targets.insert(
            "T1".into(),
            Target {
                height: 1.5,
                measured_height: None,
                prism_constant: -0.0304,
                prism_type: None,
            },
        );
        let d = |m: f64| m + 0.0304;
        o.observations = vec![
            shot("01", "B", 0.0, 90.0, d(100.0), "O1", false),
            shot("02", "C", 90.0, 90.0, d(50.0), "O1", false),
            shot("03", "B", 180.0, 270.0, d(100.0), "O1", false),
            shot("04", "C", 270.0, 270.0, d(50.0), "O1", false),
            shot("05", "B", 0.0, 90.0, d(100.0), "O1", true),
            shot("06", "C", 90.0, 90.0, d(50.0), "O1", true),
            shot("07", "B", 0.0, 90.0, d(100.0), "O2", false),
        ];
        (job, o)
    }

    fn options(use_means: bool) -> Options {
        Options {
            dimension: Dimension::Full,
            defaults: build::Defaults::default(),
            held: vec![("A".into(), Hold::Fixed, Hold::Fixed)],
            held_azimuths: vec![("A".into(), "B".into())],
            use_means,
        }
    }

    #[test]
    fn means_replace_their_rounds_but_not_a_later_shot() {
        let (job, obs) = job();
        let built = build::network(&job, &obs, &options(true)).unwrap();
        let records: Vec<_> = built
            .network
            .observations
            .iter()
            .filter_map(|o| o.record.clone())
            .collect();
        // Means 05 and 06, and the later backsight 07: three of each kind.
        assert_eq!(records.len(), 9);
        assert!(records
            .iter()
            .all(|r| ["05", "06", "07"].contains(&r.as_str())));
        // A mean of two distances: the instrument's 1 mm + 1.5 ppm over √2.
        let d = built
            .network
            .observations
            .iter()
            .find(|o| matches!(o.kind, Kind::SlopeDistance { .. }) && o.to == "C")
            .unwrap();
        near(
            d.sd,
            (0.001 + 1.5e-6 * 50.0) / 2.0_f64.sqrt(),
            1e-12,
            "mean sd",
        );
        // The later shot is in its own direction set.
        let sets: std::collections::HashSet<_> = built
            .network
            .observations
            .iter()
            .filter_map(|o| match &o.kind {
                Kind::Direction { set, .. } => Some(set.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(sets.len(), 2);

        let raw = build::network(&job, &obs, &options(false)).unwrap();
        // Every face (four of the round, and 07); the means are left out.
        assert_eq!(
            raw.network
                .observations
                .iter()
                .filter(|o| o.record.is_some())
                .count(),
            15
        );
        // Face 2 readings are taken to face 1.
        for o in &raw.network.observations {
            if let (Some("03"), Kind::Direction { value, .. }) = (o.record.as_deref(), &o.kind) {
                near(*value, 0.0, 1e-12, "face 2 direction");
            }
            if let (Some("03"), Kind::Zenith { value, .. }) = (o.record.as_deref(), &o.kind) {
                near(*value, PI / 2.0, 1e-12, "face 2 zenith");
            }
            if let Kind::SlopeDistance { value, .. } = o.kind {
                // The prism constant is applied.
                assert!(value == 100.0 || value == 50.0, "{value}");
            }
        }
    }

    /// A second day: the instrument on C (the file spells it `c`),
    /// backsighting A and shooting a new point D, 80 m due north of C. Its
    /// record, setup, orientation and target ids are the first day's own.
    fn second_day() -> (SurveyJob, Observations) {
        let (_, mut o) = job();
        let mut keyed = job_point("A", 1000.0, 2000.0, 10.0);
        keyed.source = PointSource::KeyedIn;
        let job = SurveyJob {
            points: vec![
                keyed,
                job_point("c", 1050.01, 2000.0, 10.0),
                job_point("D", 1050.0, 2080.02, 10.0),
            ],
            ..SurveyJob::default()
        };
        o.stations.get_mut("S1").unwrap().name = "c".into();
        o.orientations.remove("O2");
        let back = o.orientations.get_mut("O1").unwrap();
        back.station = "c".into();
        back.backsight = Some("A".into());
        let d = |m: f64| m + 0.0304;
        // From C, A is at 270° and D at 0°: circle 0 on A puts D at 90.
        o.observations = vec![
            shot("01", "A", 0.0, 90.0, d(50.0), "O1", false),
            shot("02", "D", 90.0, 90.0, d(80.0), "O1", false),
            shot("03", "A", 180.0, 270.0, d(50.0), "O1", false),
            shot("04", "D", 270.0, 270.0, d(80.0), "O1", false),
        ];
        (job, o)
    }

    #[test]
    fn two_files_adjust_as_one_network() {
        let (job1, obs1) = job();
        let (job2, obs2) = second_day();
        let parts = [
            build::Part {
                file: "day one.jxl",
                job: &job1,
                obs: &obs1,
            },
            build::Part {
                file: "day two.jxl",
                job: &job2,
                obs: &obs2,
            },
        ];
        let built = build::networks(&parts, &options(true)).unwrap();
        // One point per name, spelled as the first file spells it, starting
        // from the first file's C (both measured: the first file's stands).
        let names: Vec<&str> = built
            .network
            .points
            .iter()
            .map(|p| p.name.as_str())
            .collect();
        assert_eq!(names, ["A", "B", "C", "D"]);
        assert_eq!(built.network.points[2].east, 1050.0);
        // Each observation names its file; each file keeps its own
        // orientations though their ids are the same.
        let from = |f: &str| {
            built
                .network
                .observations
                .iter()
                .filter(|o| o.file.as_deref() == Some(f))
                .count()
        };
        assert_eq!(from("day one.jxl"), 9);
        assert_eq!(from("day two.jxl"), 12);
        let sets: std::collections::HashSet<_> = built
            .network
            .observations
            .iter()
            .filter_map(|o| match &o.kind {
                Kind::Direction { set, .. } => Some(set.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(sets.len(), 3, "{sets:?}");
        assert!(built
            .network
            .observations
            .iter()
            .any(|o| o.from == "C" && o.to == "D"));
        // The held azimuth is added once, for the joined network.
        assert_eq!(
            built
                .network
                .observations
                .iter()
                .filter(|o| matches!(o.kind, Kind::Azimuth { .. }))
                .count(),
            1
        );

        let a = adjust(&built.network, &built.settings).unwrap();
        assert!(a.converged);
        let d = a.point("D").unwrap();
        near(d.east, 1050.0, 1e-6, "D east");
        near(d.north, 2080.0, 1e-6, "D north");
        let html = report::html(&built.network, &a);
        assert!(
            html.contains("<th>File</th>"),
            "the report has a File column"
        );
        assert!(html.contains("day two.jxl"));
        assert!(built.skipped.iter().all(|(r, _)| r.starts_with("day ")));

        // Files on different grids are refused.
        let mut other = obs2.clone();
        other.coordinate_system.scale_only = Some(0.9996);
        let parts = [
            parts[0],
            build::Part {
                obs: &other,
                ..parts[1]
            },
        ];
        assert_eq!(
            build::networks(&parts, &options(true)).map(|_| ()),
            Err(build::BuildError::DifferentGrids("day two.jxl".into()))
        );
    }

    #[test]
    fn joined_jobs_keep_the_strongest_coordinates() {
        let mut control = job_point("CP1", 1.0, 1.0, 1.0);
        control.classification = Some("Control".into());
        let mut keyed = job_point("CP2", 2.0, 2.0, 2.0);
        keyed.source = PointSource::KeyedIn;
        let first = SurveyJob {
            points: vec![job_point("CP1", 1.1, 1.1, 1.1), keyed],
            ..SurveyJob::default()
        };
        let second = SurveyJob {
            points: vec![control, job_point("cp2", 2.2, 2.2, 2.2)],
            ..SurveyJob::default()
        };
        let joined = build::join_jobs(&[&first, &second]);
        let got: Vec<(&str, f64)> = joined
            .points
            .iter()
            .map(|p| (p.name.as_str(), p.east))
            .collect();
        // Control from the second day replaces a measured CP1; a measured
        // cp2 does not replace the keyed-in CP2.
        assert_eq!(got, [("CP1", 1.0), ("CP2", 2.0)]);
    }

    #[test]
    fn a_job_adjusts_and_reports() {
        let (job, obs) = job();
        let built = build::network(&job, &obs, &options(true)).unwrap();
        let a = adjust(&built.network, &built.settings).unwrap();
        assert!(a.converged);
        // A level sight lands above the instrument's level by the earth's
        // curvature less refraction, (1 − k)·d²/2R: 0.68 mm at 100 m (no
        // atmosphere record: curvature on, k 0.13, R the equatorial radius
        // on a local grid).
        let rise = |d: f64| 0.87 * d * d / (2.0 * GRS80.a);
        for (n, e, no, d) in [("B", 1000.0, 2100.0, 100.0), ("C", 1050.0, 2000.0, 50.0)] {
            let p = a.point(n).unwrap();
            near(p.east, e, 1e-6, n);
            near(p.north, no, 1e-6, n);
            near(p.elevation, 10.0 + rise(d), 1e-6, n);
        }
        let html = report::html(&built.network, &a);
        assert!(html.contains("Network Adjustment Report"));
        // Every section explains itself, hidden until clicked.
        assert_eq!(
            html.matches("<details class=\"help\">").count(),
            html.matches("<h2>").count()
        );
        assert!(html.contains("Azimuth constraints"));
        let text = report::text(&built.network, &a);
        assert!(text.contains("Degrees of freedom"));
        assert!(!text.contains("<details"));
    }
}

#[test]
fn the_report_names_the_blunder() {
    let network = synthetic_2d(0.050, 1.0);
    let a = adjust(&network, &horizontal()).unwrap();
    let html = report::html(&network, &a);
    let flagged = html
        .split("<h2>Flagged observations</h2>")
        .nth(1)
        .unwrap()
        .split("<h2>")
        .next()
        .unwrap();
    assert_eq!(flagged.matches("<tr class=\"fail\">").count(), 1);
    assert!(flagged.contains("<td>CP2</td><td>CP5</td>"));
}
