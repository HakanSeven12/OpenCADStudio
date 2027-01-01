//! Civil TIN surfaces behind the `vla-` functions: name, levels, areas, the level at a point,
//! and the cut and fill of a volume surface. Everything is read from the drawn triangles.

use lisp_core::{LispError, Value};

use crate::bridge::CadBridge;

pub(crate) const DXF_NAME: &str = "AECC_TIN_SURFACE";

/// A surface as the drawing keeps it.
#[derive(Clone, Debug, Default)]
pub struct Surface {
    pub name: String,
    /// The drawn triangles.
    pub triangles: Vec<[[f64; 3]; 3]>,
    /// Cut and fill factor of a volume surface, whose levels are the depths of the
    /// comparison surface above its base.
    pub volume_factors: Option<(f64, f64)>,
}

impl Surface {
    /// The level at a place; `None` outside the surface.
    fn elevation(&self, x: f64, y: f64) -> Option<f64> {
        self.triangles.iter().find_map(|&[a, b, c]| {
            let area = (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
            if area == 0.0 {
                return None;
            }
            let v = ((x - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (y - a[1])) / area;
            let w = ((b[0] - a[0]) * (y - a[1]) - (x - a[0]) * (b[1] - a[1])) / area;
            // A point on the edge of the surface belongs to it, also when rounded.
            (v >= -1e-9 && w >= -1e-9 && v + w <= 1.0 + 1e-9)
                .then(|| a[2] + v * (b[2] - a[2]) + w * (c[2] - a[2]))
        })
    }

    fn levels(&self) -> Option<(f64, f64)> {
        let mut levels = self.triangles.iter().flatten().map(|p| p[2]);
        let first = levels.next()?;
        Some(levels.fold((first, first), |(low, high), z| (low.min(z), high.max(z))))
    }

    fn areas(&self) -> (f64, f64) {
        self.triangles.iter().fold((0.0, 0.0), |(plan, slope), &[a, b, c]| {
            let (u, v) = ([0, 1, 2].map(|i| b[i] - a[i]), [0, 1, 2].map(|i| c[i] - a[i]));
            let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
            (plan + n[2].abs() / 2.0, slope + (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt() / 2.0)
        })
    }

    /// Cut and fill of a volume surface, adjusted by its factors.
    fn cut_fill(&self) -> Option<(f64, f64)> {
        let (cut_factor, fill_factor) = self.volume_factors?;
        let (cut, fill) = self.triangles.iter().fold((0.0, 0.0), |(cut, fill), &[a, b, c]| {
            let area = ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])).abs() / 2.0;
            let depths = [a[2], b[2], c[2]];
            (cut + above_zero(depths.map(|z| -z), area), fill + above_zero(depths, area))
        });
        Some((cut * cut_factor, fill * fill_factor))
    }
}

/// The volume over zero of a triangle whose depth runs evenly between its corners: the corner
/// alone on its side of the zero line is a pyramid of its own.
fn above_zero(d: [f64; 3], area: f64) -> f64 {
    let corner = |i: usize| {
        let (a, b, c) = (d[i], d[(i + 1) % 3], d[(i + 2) % 3]);
        area * a * a * a / (3.0 * (a - b) * (a - c))
    };
    let total = area * (d[0] + d[1] + d[2]) / 3.0;
    match d.iter().filter(|z| **z > 0.0).count() {
        0 => 0.0,
        1 => corner(d.iter().position(|z| *z > 0.0).unwrap_or(0)),
        2 => total - corner(d.iter().position(|z| *z <= 0.0).unwrap_or(0)),
        _ => total,
    }
}

pub(crate) fn has_property(prop: &str) -> bool {
    matches!(
        prop,
        "NAME"
            | "STATISTICS"
            | "MINELEVATION"
            | "MAXELEVATION"
            | "AREA2D"
            | "AREA3D"
            | "NUMBEROFTRIANGLES"
            | "CUTVOLUME"
            | "FILLVOLUME"
            | "NETVOLUME"
    )
}

pub(crate) fn has_method(method: &str) -> bool {
    method == "FINDELEVATIONATXY"
}

fn surface(br: &dyn CadBridge, handle: u64) -> Result<Surface, LispError> {
    br.surface(handle).ok_or_else(|| LispError::Cad("The surface keeps no readable triangles".into()))
}

/// `None`: not a property of its own. The statistics are the surface's own properties, so
/// `Statistics` gives the surface back.
pub(crate) fn get_property(br: &dyn CadBridge, handle: u64, prop: &str) -> Option<Result<Value, LispError>> {
    if !has_property(prop) {
        return None;
    }
    if prop == "STATISTICS" {
        return Some(Ok(Value::VlaObject(handle)));
    }
    Some(surface(br, handle).and_then(|s| {
        let levels = || s.levels().ok_or_else(|| LispError::Cad("The surface has no triangles".into()));
        let volumes = || s.cut_fill().ok_or_else(|| LispError::Cad("Only a volume surface has cut and fill".into()));
        Ok(match prop {
            "NAME" => Value::Str(s.name.clone()),
            "MINELEVATION" => Value::Real(levels()?.0),
            "MAXELEVATION" => Value::Real(levels()?.1),
            "AREA2D" => Value::Real(s.areas().0),
            "AREA3D" => Value::Real(s.areas().1),
            "CUTVOLUME" => Value::Real(volumes()?.0),
            "FILLVOLUME" => Value::Real(volumes()?.1),
            "NETVOLUME" => volumes().map(|(cut, fill)| Value::Real(fill - cut))?,
            _ => Value::Int(s.triangles.len() as i64),
        })
    }))
}

/// `None`: not a method of its own.
// ponytail: the triangles are read again for every point; keep them per record if a routine
// asks for thousands of levels on a large surface.
pub(crate) fn invoke(br: &dyn CadBridge, handle: u64, method: &str, args: &[Value]) -> Option<Result<Value, LispError>> {
    if !has_method(method) {
        return None;
    }
    let number = |v: &Value| match v {
        Value::Int(i) => Ok(*i as f64),
        Value::Real(r) => Ok(*r),
        other => Err(LispError::TypeError { expected: "number", actual: other.to_string() }),
    };
    Some((|| {
        let [x, y] = args else {
            return Err(LispError::WrongArgCount { expected: "2 (x y)", actual: args.len() });
        };
        let (x, y) = (number(x)?, number(y)?);
        let level = surface(br, handle)?.elevation(x, y);
        level.map(Value::Real).ok_or_else(|| LispError::Cad("The point is outside the surface".into()))
    })())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two triangles over 0,0 to 10,10 whose level is `z(x, y)`.
    fn square(z: impl Fn(f64, f64) -> f64, factors: Option<(f64, f64)>) -> Surface {
        let p = |x: f64, y: f64| [x, y, z(x, y)];
        Surface {
            name: "EG".into(),
            triangles: vec![[p(0.0, 0.0), p(10.0, 0.0), p(10.0, 10.0)], [p(0.0, 0.0), p(0.0, 10.0), p(10.0, 10.0)]],
            volume_factors: factors,
        }
    }

    #[test]
    fn levels_and_areas_of_a_slope() {
        let s = square(|x, _| 100.0 + x, None);
        assert!((s.elevation(2.5, 7.0).unwrap() - 102.5).abs() < 1e-9);
        assert!((s.elevation(10.0, 10.0).unwrap() - 110.0).abs() < 1e-9);
        assert_eq!(s.elevation(10.1, 5.0), None);
        assert_eq!(s.levels(), Some((100.0, 110.0)));
        let (plan, slope) = s.areas();
        assert!((plan - 100.0).abs() < 1e-9 && (slope - 100.0 * 2f64.sqrt()).abs() < 1e-9);
        assert_eq!(s.cut_fill(), None);
    }

    #[test]
    fn cut_and_fill_part_at_the_zero_line() {
        // Depth from -5 to 5 across: a wedge of 5 x 5 / 2 x 10 on each side.
        let (cut, fill) = square(|x, _| x - 5.0, Some((1.0, 1.0))).cut_fill().unwrap();
        assert!((cut - 125.0).abs() < 1e-9 && (fill - 125.0).abs() < 1e-9, "{cut} {fill}");
        let (cut, fill) = square(|_, _| -2.0, Some((1.2, 1.0))).cut_fill().unwrap();
        assert!((cut - 240.0).abs() < 1e-9 && fill == 0.0, "{cut} {fill}");
    }
}
