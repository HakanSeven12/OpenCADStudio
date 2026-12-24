//! LWDEFAULT: the width of everything that has the Default lineweight. One
//! test, in a file of its own, because the setting is shared by a process.

use document::entities::{Dimension, DimensionLinear, Line};
use document::types::{LineWeight, Vector3};
use document::EntityType;
use OpenCADStudio::scene::cache::block_cache::{set_profile_display_options, DisplayOptions};
use OpenCADStudio::scene::Scene;

const PX_PER_MM: f32 = 96.0 / 25.4;

/// The plotted widths of the scene `scene_of` fills, in millimetres, narrowest first.
fn widths(scene_of: impl Fn(&mut Scene)) -> Vec<f32> {
    let mut scene = Scene::new();
    scene_of(&mut scene);
    let (wires, _) = scene.plot_wire_groups(None);
    let mut widths: Vec<f32> = wires
        .iter()
        .filter(|wire| wire.points.len() > 1)
        .map(|wire| (wire.line_weight_px / PX_PER_MM * 100.0).round() / 100.0)
        .collect();
    widths.sort_by(f32::total_cmp);
    widths.dedup();
    widths
}

fn line(weight: LineWeight) -> impl Fn(&mut Scene) {
    move |scene| {
        let mut line = Line::from_points(Vector3::ZERO, Vector3::new(100.0, 0.0, 0.0));
        line.common.line_weight = weight;
        scene.add_entity(EntityType::Line(line));
    }
}

/// A 0.5 mm dimension whose style asks for Default dimension and extension
/// lines.
fn dimension(scene: &mut Scene) {
    for style in scene.session.document.dim_styles.iter_mut() {
        style.dimlwd = -3;
        style.dimlwe = -3;
    }
    let mut linear = DimensionLinear::new(Vector3::ZERO, Vector3::new(100.0, 0.0, 0.0));
    linear.definition_point = Vector3::new(100.0, 20.0, 0.0);
    linear.base.common.line_weight = LineWeight::Value(50);
    linear.base.user_text = Some(" ".into());
    scene.add_entity(EntityType::Dimension(Box::new(Dimension::Linear(linear))));
}

#[test]
fn lwdefault_is_the_width_of_the_default_lineweight() {
    for (setting, width) in [(25, 0.25), (0, 0.0), (50, 0.5), (13, 0.13)] {
        set_profile_display_options(DisplayOptions {
            default_lineweight: setting,
            ..Default::default()
        });
        for weight in [LineWeight::Default, LineWeight::ByLayer] {
            assert_eq!(widths(line(weight)), [width], "LWDEFAULT {setting}, {weight:?}");
        }
        assert_eq!(widths(line(LineWeight::Value(35))), [0.35], "a width of its own stays");
        // The frame of a filled arrowhead may have no width of its own.
        let lines: Vec<f32> = widths(dimension).into_iter().filter(|w| width == 0.0 || *w > 0.0).collect();
        assert_eq!(lines, [width], "DIMLWD and DIMLWE Default");
    }
}
