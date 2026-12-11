//! Geodesy for reducing observations: the GRS80 ellipsoid, geocentric
//! (ECEF) and geodetic coordinates, local east-north-up axes and the
//! Transverse Mercator projection (MGA2020 and other UTM-like grids).
//!
//! Angles are in degrees at the interface and radians inside.

/// An ellipsoid by its semi-major axis and flattening.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ellipsoid {
    pub a: f64,
    pub f: f64,
}

/// GRS80, the ellipsoid of GDA2020 and GDA94.
pub const GRS80: Ellipsoid = Ellipsoid {
    a: 6_378_137.0,
    f: 1.0 / 298.257_222_101,
};

impl Ellipsoid {
    /// The first eccentricity squared.
    pub fn e2(&self) -> f64 {
        self.f * (2.0 - self.f)
    }

    /// The radius of curvature in the prime vertical at latitude `lat`.
    fn nu(&self, lat: f64) -> f64 {
        self.a / (1.0 - self.e2() * lat.sin().powi(2)).sqrt()
    }

    /// The Gaussian mean radius at latitude `lat_deg`, the radius of the
    /// sphere that fits the ellipsoid best there.
    pub fn mean_radius(&self, lat_deg: f64) -> f64 {
        let lat = lat_deg.to_radians();
        let w2 = 1.0 - self.e2() * lat.sin().powi(2);
        self.a * (1.0 - self.e2()).sqrt() / w2
    }

    /// Geocentric X, Y, Z of a geodetic latitude, longitude (degrees) and
    /// ellipsoidal height.
    pub fn to_ecef(&self, lat_deg: f64, lon_deg: f64, h: f64) -> [f64; 3] {
        let (lat, lon) = (lat_deg.to_radians(), lon_deg.to_radians());
        let nu = self.nu(lat);
        [
            (nu + h) * lat.cos() * lon.cos(),
            (nu + h) * lat.cos() * lon.sin(),
            (nu * (1.0 - self.e2()) + h) * lat.sin(),
        ]
    }

    /// Geodetic latitude, longitude (degrees) and ellipsoidal height of a
    /// geocentric point (Bowring's start, then iterated to convergence).
    pub fn from_ecef(&self, xyz: [f64; 3]) -> (f64, f64, f64) {
        let [x, y, z] = xyz;
        let e2 = self.e2();
        let lon = y.atan2(x);
        let p = x.hypot(y);
        let mut lat = z.atan2(p * (1.0 - e2));
        for _ in 0..10 {
            let nu = self.nu(lat);
            let h = p / lat.cos() - nu;
            let next = z.atan2(p * (1.0 - e2 * nu / (nu + h)));
            let done = (next - lat).abs() < 1e-15;
            lat = next;
            if done {
                break;
            }
        }
        let nu = self.nu(lat);
        let h = if lat.cos().abs() > 1e-9 {
            p / lat.cos() - nu
        } else {
            z.abs() / lat.sin().abs() - nu * (1.0 - e2)
        };
        (lat.to_degrees(), lon.to_degrees(), h)
    }
}

/// The local east, north and up unit vectors (in ECEF) at a latitude and
/// longitude in degrees.
pub fn enu_axes(lat_deg: f64, lon_deg: f64) -> [[f64; 3]; 3] {
    let (p, l) = (lat_deg.to_radians(), lon_deg.to_radians());
    [
        [-l.sin(), l.cos(), 0.0],
        [-p.sin() * l.cos(), -p.sin() * l.sin(), p.cos()],
        [p.cos() * l.cos(), p.cos() * l.sin(), p.sin()],
    ]
}

/// A Transverse Mercator grid: central meridian, scale on it, false
/// easting and northing (and the latitude of origin, 0 for UTM grids).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TransverseMercator {
    pub ellipsoid: Ellipsoid,
    pub central_meridian: f64,
    pub origin_latitude: f64,
    pub scale: f64,
    pub false_easting: f64,
    pub false_northing: f64,
}

/// A grid position with its point scale factor and grid convergence
/// (degrees, the angle from true north to grid north).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GridPoint {
    pub east: f64,
    pub north: f64,
    pub scale: f64,
    pub convergence: f64,
}

impl TransverseMercator {
    /// An MGA2020 zone (GRS80, UTM south): zone 56 has its central meridian
    /// at 153° E.
    pub fn mga(zone: u8) -> Self {
        Self {
            ellipsoid: GRS80,
            central_meridian: f64::from(zone) * 6.0 - 183.0,
            origin_latitude: 0.0,
            scale: 0.9996,
            false_easting: 500_000.0,
            false_northing: 10_000_000.0,
        }
    }

    /// The third flattening n and the rectifying radius A.
    fn n_and_a(&self) -> (f64, f64) {
        let f = self.ellipsoid.f;
        let n = f / (2.0 - f);
        let n2 = n * n;
        let a =
            self.ellipsoid.a / (1.0 + n) * (1.0 + n2 / 4.0 + n2 * n2 / 64.0 + n2 * n2 * n2 / 256.0);
        (n, a)
    }

    /// Krüger's coefficients α (forward) to sixth order in n
    /// (Karney 2011, eq. 35).
    fn alpha(n: f64) -> [f64; 6] {
        let (n2, n3, n4, n5, n6) = (n * n, n.powi(3), n.powi(4), n.powi(5), n.powi(6));
        [
            n / 2.0 - 2.0 * n2 / 3.0 + 5.0 * n3 / 16.0 + 41.0 * n4 / 180.0 - 127.0 * n5 / 288.0
                + 7891.0 * n6 / 37800.0,
            13.0 * n2 / 48.0 - 3.0 * n3 / 5.0 + 557.0 * n4 / 1440.0 + 281.0 * n5 / 630.0
                - 1_983_433.0 * n6 / 1_935_360.0,
            61.0 * n3 / 240.0 - 103.0 * n4 / 140.0
                + 15061.0 * n5 / 26880.0
                + 167_603.0 * n6 / 181_440.0,
            49561.0 * n4 / 161_280.0 - 179.0 * n5 / 168.0 + 6_601_661.0 * n6 / 7_257_600.0,
            34729.0 * n5 / 80640.0 - 3_418_889.0 * n6 / 1_995_840.0,
            212_378_941.0 * n6 / 319_334_400.0,
        ]
    }

    /// Krüger's coefficients β (inverse) to sixth order in n
    /// (Karney 2011, eq. 36).
    fn beta(n: f64) -> [f64; 6] {
        let (n2, n3, n4, n5, n6) = (n * n, n.powi(3), n.powi(4), n.powi(5), n.powi(6));
        [
            n / 2.0 - 2.0 * n2 / 3.0 + 37.0 * n3 / 96.0 - n4 / 360.0 - 81.0 * n5 / 512.0
                + 96199.0 * n6 / 604_800.0,
            n2 / 48.0 + n3 / 15.0 - 437.0 * n4 / 1440.0 + 46.0 * n5 / 105.0
                - 1_118_711.0 * n6 / 3_870_720.0,
            17.0 * n3 / 480.0 - 37.0 * n4 / 840.0 - 209.0 * n5 / 4480.0 + 5569.0 * n6 / 90720.0,
            4397.0 * n4 / 161_280.0 - 11.0 * n5 / 504.0 - 830_251.0 * n6 / 7_257_600.0,
            4583.0 * n5 / 161_280.0 - 108_847.0 * n6 / 3_991_680.0,
            20_648_693.0 * n6 / 638_668_800.0,
        ]
    }

    /// The conformal latitude's tangent τ' of a geodetic latitude's
    /// tangent τ.
    fn tau_prime(tau: f64, e: f64) -> f64 {
        let sigma = (e * (e * tau / (1.0 + tau * tau).sqrt()).atanh()).sinh();
        tau * (1.0 + sigma * sigma).sqrt() - sigma * (1.0 + tau * tau).sqrt()
    }

    /// The northing of the origin latitude on the central meridian
    /// (zero for UTM grids).
    fn origin_northing(&self) -> f64 {
        if self.origin_latitude == 0.0 {
            return 0.0;
        }
        let at = Self {
            false_easting: 0.0,
            false_northing: 0.0,
            origin_latitude: 0.0,
            ..*self
        };
        at.forward(self.origin_latitude, self.central_meridian)
            .north
    }

    /// The grid position of latitude, longitude (degrees).
    pub fn forward(&self, lat_deg: f64, lon_deg: f64) -> GridPoint {
        let e2 = self.ellipsoid.e2();
        let e = e2.sqrt();
        let (n, big_a) = self.n_and_a();
        let alpha = Self::alpha(n);
        let lat = lat_deg.to_radians();
        let omega = (lon_deg - self.central_meridian).to_radians();
        let tau = lat.tan();
        let tp = Self::tau_prime(tau, e);
        let xi1 = tp.atan2(omega.cos());
        let eta1 = (omega.sin() / (tp * tp + omega.cos().powi(2)).sqrt()).asinh();
        let (mut xi, mut eta, mut p, mut q) = (xi1, eta1, 1.0, 0.0);
        for (k, a) in alpha.iter().enumerate() {
            let j = 2.0 * (k as f64 + 1.0);
            xi += a * (j * xi1).sin() * (j * eta1).cosh();
            eta += a * (j * xi1).cos() * (j * eta1).sinh();
            p += j * a * (j * xi1).cos() * (j * eta1).cosh();
            q += j * a * (j * xi1).sin() * (j * eta1).sinh();
        }
        let k = self.scale * big_a / self.ellipsoid.a
            * (1.0 + (1.0 - e2) * tau * tau).sqrt()
            * (p * p + q * q).sqrt()
            / (tp * tp + omega.cos().powi(2)).sqrt();
        let gamma = (tp * omega.tan() / (1.0 + tp * tp).sqrt()).atan() + q.atan2(p);
        GridPoint {
            east: self.false_easting + self.scale * big_a * eta,
            north: self.false_northing + self.scale * big_a * xi - self.origin_northing(),
            scale: k,
            convergence: gamma.to_degrees(),
        }
    }

    /// The latitude and longitude (degrees) of a grid position.
    pub fn inverse(&self, east: f64, north: f64) -> (f64, f64) {
        let e2 = self.ellipsoid.e2();
        let e = e2.sqrt();
        let (n, big_a) = self.n_and_a();
        let beta = Self::beta(n);
        let xi1 = (north - self.false_northing + self.origin_northing()) / (self.scale * big_a);
        let eta1 = (east - self.false_easting) / (self.scale * big_a);
        let (mut xi, mut eta) = (xi1, eta1);
        for (k, b) in beta.iter().enumerate() {
            let j = 2.0 * (k as f64 + 1.0);
            xi -= b * (j * xi1).sin() * (j * eta1).cosh();
            eta -= b * (j * xi1).cos() * (j * eta1).sinh();
        }
        let tp = xi.sin() / (eta.sinh().powi(2) + xi.cos().powi(2)).sqrt();
        // Newton's method for τ from τ' (Karney 2011, eqs. 19-21).
        let mut tau = tp;
        for _ in 0..10 {
            let tpi = Self::tau_prime(tau, e);
            let d = (tp - tpi) / (1.0 + tpi * tpi).sqrt() * (1.0 + (1.0 - e2) * tau * tau)
                / ((1.0 - e2) * (1.0 + tau * tau).sqrt());
            tau += d;
            if d.abs() < 1e-14 {
                break;
            }
        }
        let lon = self.central_meridian + eta.sinh().atan2(xi.cos()).to_degrees();
        (tau.atan().to_degrees(), lon)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Grid positions in MGA2020 zone 56 and the geocentric X, Y, Z that
    /// Trimble Business Center gave for them (its grid to WGS84
    /// conversion, GDA2020, AUSGeoid2020 applied with elevation 0). Only the
    /// latitude and longitude are used: they do not depend on the height.
    const TBC_MGA56: [(f64, f64, f64, f64, f64); 7] = [
        (
            400_000.0,
            6_900_000.0,
            -4_974_230.064_897,
            2_646_764.407_987,
            -2_978_588.594_403,
        ),
        (
            320_000.0,
            6_300_000.0,
            -4_663_449.273_901,
            2_578_191.182_640,
            -3_493_314.729_547,
        ),
        (
            504_781.0,
            6_977_191.0,
            -5_054_387.390_238,
            2_569_971.054_364,
            -2_910_570.153_031,
        ),
        (
            450_000.0,
            7_000_000.0,
            -5_038_654.256_401,
            2_623_459.808_783,
            -2_890_191.000_062,
        ),
        (
            300_000.0,
            6_800_000.0,
            -4_884_516.108_714,
            2_713_265.383_564,
            -3_065_378.259_335,
        ),
        (
            250_000.0,
            6_250_000.0,
            -4_605_255.505_944,
            2_627_043.864_214,
            -3_533_615.405_733,
        ),
        (
            390_000.0,
            6_450_000.0,
            -4_768_746.331_585,
            2_553_290.080_311,
            -3_368_022.573_012,
        ),
    ];

    #[test]
    fn mga2020_grid_matches_trimble_business_center() {
        let mga = TransverseMercator::mga(56);
        for (e, n, x, y, z) in TBC_MGA56 {
            let (lat, lon, _) = GRS80.from_ecef([x, y, z]);
            let g = mga.forward(lat, lon);
            assert!(
                (g.east - e).abs() < 1e-4 && (g.north - n).abs() < 1e-4,
                "{e} {n}: {g:?}"
            );
            let (lat2, lon2) = mga.inverse(e, n);
            // 1e-9 degrees is about 0.1 mm.
            assert!(
                (lat2 - lat).abs() < 1e-9 && (lon2 - lon).abs() < 1e-9,
                "{e} {n}"
            );
        }
    }

    #[test]
    fn ecef_round_trip() {
        for (lat, lon, h) in [
            (-27.5, 153.0, 42.0),
            (-33.9, 151.2, -30.0),
            (0.0, 0.0, 0.0),
            (89.9, -120.0, 5000.0),
        ] {
            let back = GRS80.from_ecef(GRS80.to_ecef(lat, lon, h));
            assert!(
                (back.0 - lat).abs() < 1e-11
                    && (back.1 - lon).abs() < 1e-11
                    && (back.2 - h).abs() < 1e-6,
                "{back:?}"
            );
        }
    }

    #[test]
    fn scale_and_convergence_agree_with_the_grid_itself() {
        // The point scale factor is the ratio of a short grid distance to
        // the ellipsoidal one; the convergence the angle between grid north
        // and the meridian. Checked by finite differences at 1 m.
        let mga = TransverseMercator::mga(56);
        let (lat, lon) = (-28.0, 151.5);
        let g = mga.forward(lat, lon);
        let m_per_deg_lat = {
            let a = GRS80.to_ecef(lat, lon, 0.0);
            let b = GRS80.to_ecef(lat + 1e-5, lon, 0.0);
            ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt() / 1e-5
        };
        let d = 1.0 / m_per_deg_lat;
        let up = mga.forward(lat + d, lon);
        let grid = (up.east - g.east).hypot(up.north - g.north);
        assert!((grid - g.scale).abs() < 1e-7, "{grid} vs {}", g.scale);
        let towards_north = (up.east - g.east).atan2(up.north - g.north).to_degrees();
        assert!(
            (towards_north + g.convergence).abs() < 1e-6,
            "{towards_north} vs {}",
            g.convergence
        );
        assert!(
            (mga.forward(-28.0, 153.0).scale - 0.9996).abs() < 1e-12,
            "k0 on the central meridian"
        );
    }
}
