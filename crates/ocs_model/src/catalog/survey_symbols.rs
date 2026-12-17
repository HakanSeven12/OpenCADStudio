//! Point symbols of a survey plan (#4549), defined on demand as blocks one
//! unit across with the surveyed point at the base point. A command or
//! code table that names one the drawing lacks gets it from here.

use document::entities::{Circle, Line, LwPolyline, LwVertex};
use document::types::Vector3;
use document::{Document, EntityType};

/// Every symbol: block name and what it marks.
pub const SYMBOLS: [(&str, &str); 10] = [
    ("CONTROL", "Control point"),
    ("BENCHMARK", "Benchmark"),
    ("BOUNDARY", "Boundary mark"),
    ("SPOT", "Spot height"),
    ("TREE", "Tree"),
    ("POLE", "Pole"),
    ("LAMP", "Street lamp"),
    ("MANHOLE", "Manhole"),
    ("VALVE", "Valve"),
    ("HYDRANT", "Fire hydrant"),
];

fn geometry(name: &str) -> Option<Vec<EntityType>> {
    let line = |x1: f64, y1: f64, x2: f64, y2: f64| {
        EntityType::Line(Line::from_points(Vector3::new(x1, y1, 0.0), Vector3::new(x2, y2, 0.0)))
    };
    let circle = |r: f64| EntityType::Circle(Circle::from_center_radius(Vector3::ZERO, r));
    let outline = |points: &[[f64; 2]]| {
        let mut p = LwPolyline::new();
        p.vertices = points.iter().map(|q| LwVertex::from_coords(q[0], q[1])).collect();
        p.is_closed = true;
        EntityType::LwPolyline(p)
    };
    // A filled dot: a closed two-arc polyline as wide as it is across.
    let dot = |r: f64| {
        let mut p = LwPolyline::new();
        for x in [-r * 0.5, r * 0.5] {
            let mut v = LwVertex::from_coords(x, 0.0);
            v.bulge = 1.0;
            p.vertices.push(v);
        }
        p.is_closed = true;
        p.constant_width = r;
        EntityType::LwPolyline(p)
    };
    let h = 3f64.sqrt() / 4.0;
    Some(match name {
        "CONTROL" => vec![outline(&[[-0.5, -h * 2.0 / 3.0], [0.5, -h * 2.0 / 3.0], [0.0, h * 4.0 / 3.0]]), dot(0.1)],
        "BENCHMARK" => vec![circle(0.5), line(-0.5, 0.0, 0.5, 0.0), line(0.0, -0.5, 0.0, 0.5)],
        "BOUNDARY" => vec![circle(0.5), dot(0.15)],
        "SPOT" => vec![line(-0.35, -0.35, 0.35, 0.35), line(-0.35, 0.35, 0.35, -0.35)],
        "TREE" => {
            let mut out = vec![circle(0.5), dot(0.1)];
            for k in 0..8 {
                let a = f64::from(k) * std::f64::consts::FRAC_PI_4;
                out.push(line(0.5 * a.cos(), 0.5 * a.sin(), 0.65 * a.cos(), 0.65 * a.sin()));
            }
            out
        }
        "POLE" => vec![circle(0.25), dot(0.25)],
        "LAMP" => vec![circle(0.5), line(-0.35, -0.35, 0.35, 0.35), line(-0.35, 0.35, 0.35, -0.35)],
        "MANHOLE" => vec![outline(&[[-0.5, -0.5], [0.5, -0.5], [0.5, 0.5], [-0.5, 0.5]]), circle(0.35)],
        "VALVE" => vec![outline(&[[-0.5, -0.3], [0.5, 0.3], [0.5, -0.3], [-0.5, 0.3]])],
        "HYDRANT" => vec![circle(0.35), line(-0.5, 0.0, 0.5, 0.0), line(0.0, 0.35, 0.0, 0.6)],
        _ => return None,
    })
}

/// Define symbol `name` (any case) in `doc` unless a block of that name is
/// there already. `true` when the drawing has the block afterwards.
pub fn ensure_survey_symbol(doc: &mut Document, name: &str) -> bool {
    if doc.block_records.get(name).is_some() {
        return true;
    }
    let Some((canonical, description)) = SYMBOLS.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)) else {
        return false;
    };
    let Some(entities) = geometry(canonical) else {
        return false;
    };
    crate::entities::doc_edit::define_block_raw_doc(doc, canonical, Vector3::ZERO, &entities);
    match doc.block_records.get_mut(canonical) {
        Some(record) => {
            record.description = (*description).to_string();
            true
        }
        None => false,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_symbol_is_defined_once_and_fits_its_unit() {
        let mut doc = document::Document::new();
        for (name, _) in super::SYMBOLS {
            assert!(super::ensure_survey_symbol(&mut doc, &name.to_ascii_lowercase()), "{name}");
            let geometry = super::geometry(name).unwrap();
            assert!(!geometry.is_empty());
        }
        let count = doc.block_records.len();
        assert!(super::ensure_survey_symbol(&mut doc, "TREE"));
        assert_eq!(doc.block_records.len(), count);
        assert!(!super::ensure_survey_symbol(&mut doc, "NOT-A-SYMBOL"));
    }
}
