// Tests for dimtmove_leader.
use super::*;


fn v(x: f64, y: f64) -> Vector3 {
    Vector3::new(x, y, 0.0)
}

fn layout(position: Vec3, half_width: f32) -> DimensionTextLayout {
    DimensionTextLayout {
        position,
        width: half_width * 2.0,
        break_box: Some(TextBreak {
            center: position,
            half_width,
            half_height: 1.0,
            padding: 0.0,
            rotation: 0.0,
            through: false,
        }),
        horizontal: true,
    }
}

/// Radius dimensions draw no leader (unchanged).
#[test]
fn radius_has_no_leader() {
    let r = document::entities::DimensionRadius::new(v(0.0, 0.0), v(0.0, 5.0));
    assert!(
        dimtmove_leader_endpoints(&Dimension::Radius(r), layout(vec3_local(v(0.0, 8.0)), 2.0))
            .is_none()
    );
}

/// #6474: with the ISO standard alignment the text of a diameter outside its
/// circle stands on a landing, as that of a radius, whether or not the
/// dimension line also crosses the circle.
#[test]
fn clicked_horizontal_text_of_a_diameter_stands_on_a_landing() {
    use document::entities::{DimensionDiameter, DimensionRadius};
    let click = v(-9.0, 12.0);
    for dimtofl in [false, true] {
        let mut document = Document::new();
        let style = document.dim_styles.get_mut("Standard").unwrap();
        (style.dimtih, style.dimtoh) = (false, true);
        (style.dimtad, style.dimtmove, style.dimtofl) = (1, 0, dimtofl);
        (style.dimtxt, style.dimasz, style.dimgap) = (1.0, 1.0, 0.25);
        let mut diameter = DimensionDiameter::new(v(-3.0, 4.0), v(3.0, -4.0));
        let mut radius = DimensionRadius::new(v(0.0, 0.0), v(-3.0, 4.0));
        for base in [&mut diameter.base, &mut radius.base] {
            base.text_middle_point = click;
            base.text_user_positioned = true;
        }
        for dim in [Dimension::Diameter(diameter), Dimension::Radius(radius)] {
            let arrow = ArrowKind::Triangle { size: 1.0, filled: true, size_mul: 1.0 };
            let geometry = baked_dimension_geometry(&dim, &document, 1.0, &arrow, &arrow, 1.5);
            let point = |p: [f32; 3]| v(p[0] as f64, p[1] as f64) + geometry.origin;
            let lines: Vec<(Vector3, Vector3)> = geometry
                .dim_lines
                .windows(2)
                .filter(|pair| pair[0][0].is_finite() && pair[1][0].is_finite())
                .map(|pair| (point(pair[0]), point(pair[1])))
                .collect();
            let near = |a: Vector3, b: Vector3| a.distance(&b) < 1e-4;
            assert!(lines.iter().any(|(_, b)| near(*b, click)), "the leader ends at the click: {lines:?}");
            let (_, end) = lines.iter().find(|(a, _)| near(*a, click)).expect("a landing");
            let text = dimension_text_layout(&dim, document.dim_styles.get("Standard"), 1.0, 1.0, Some(&document));
            let far = text.position.x as f64 - text.width as f64 * 0.5;
            assert!((end.y - 12.0).abs() < 1e-4 && (end.x - far).abs() < 1e-3, "under the whole text: {end:?} {far}");
            assert!((text.position.y - 12.75).abs() < 1e-4 && text.horizontal, "above it: {:?}", text.position);
            assert!(!lines.iter().any(|(a, b)| a.x < -9.01 && b.y > 12.01 || b.x < -9.01 && b.y > 12.01), "{lines:?}");
        }
    }
}
