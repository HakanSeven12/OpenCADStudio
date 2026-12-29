//! What a plot shows of text and wide lines at the border of a rectangular
//! viewport: the part inside, not whole letters or none.

use document::entities::{LwPolyline, LwVertex, Text, Viewport};
use document::tables::linetype::LineTypeElement;
use document::tables::LineType;
use document::types::{Vector2, Vector3};
use document::EntityType;

use crate::scene::model::wire_model::WireModel;
use crate::scene::Scene;

/// The plotted wires of `entity` in a 60×60 viewport about the origin, one to
/// one, looking at (`x`, 0).
fn plotted(entity: EntityType, x: f64) -> Vec<WireModel> {
    let mut scene = Scene::new();
    let mut dashes = LineType::new("DASHES");
    dashes.add_element(LineTypeElement::dash(5.0));
    dashes.add_element(LineTypeElement::space(2.0));
    dashes.pattern_length = 7.0;
    dashes.handle = scene.session.document.allocate_handle();
    scene.session.document.line_types.add(dashes).expect("a linetype");
    scene.add_entity(entity);
    scene.session.document.add_layout("Sheet").expect("unique layout");
    scene.set_current_layout("Sheet".to_string());
    let mut viewport = Viewport::new();
    viewport.width = 60.0;
    viewport.height = 60.0;
    viewport.view_target = Vector3::new(x, 0.0, 0.0);
    viewport.view_height = 60.0;
    scene.add_entity(EntityType::Viewport(Box::new(viewport)));
    scene.plot_wire_groups(None).1
}

fn text() -> EntityType {
    let mut text = Text::new();
    text.value = "MMMM".into();
    text.height = 10.0;
    EntityType::Text(Box::new(text))
}

fn letters(wires: &[WireModel]) -> usize {
    wires.iter().map(|wire| wire.text_verts.len() / 4).sum()
}

const BORDER: [[f64; 2]; 4] = [[-30.0, -30.0], [30.0, -30.0], [30.0, 30.0], [-30.0, 30.0]];

#[test]
fn a_letter_on_the_border_is_cut_there() {
    // Well inside there is nothing to cut.
    let inside = plotted(text(), 15.0);
    assert_eq!(letters(&inside), 4);
    assert!(inside.iter().all(|wire| wire.plot_clip.is_none()));

    // The right border goes through the first letter, near its left and near
    // its right side: it shows both times, cut at the border.
    for x in [-29.0, -24.0] {
        let cut = plotted(text(), x);
        assert_eq!(letters(&cut), 1, "looking at {x}");
        let wire = cut.iter().find(|wire| !wire.text_verts.is_empty()).unwrap();
        assert_eq!(wire.plot_clip.as_deref(), Some(&BORDER[..]), "looking at {x}");
    }
}

fn band(points: [[f64; 2]; 2], widths: [f64; 2]) -> EntityType {
    let mut band = LwPolyline::new();
    band.vertices = points
        .map(|[x, y]| {
            let mut vertex = LwVertex::new(Vector2::new(x, y));
            [vertex.start_width, vertex.end_width] = widths;
            vertex
        })
        .to_vec();
    EntityType::LwPolyline(band)
}

#[test]
fn a_wide_line_is_cut_along_the_border() {
    // Its middle runs a unit outside the border, half of its width inside.
    let wires = plotted(band([[-20.0, 31.0], [20.0, 31.0]], [10.0; 2]), 0.0);
    let wire = wires.iter().find(|wire| wire.world_width > 0.0).expect("the band shows");
    assert_eq!(wire.plot_clip.as_deref(), Some(&BORDER[..]));

    // A tapering one keeps its taper: 100 long, 0 to 10 wide, cut at 35.5.
    let wires = plotted(band([[0.0, 0.0], [100.0, 0.0]], [0.0, 10.0]), 0.0);
    let wire = wires.iter().find(|wire| wire.world_width > 0.0).expect("the taper shows");
    let (end, width) = (wire.points.last().unwrap()[0], *wire.taper_widths.last().unwrap());
    assert!(end > 30.0 && end < 41.0, "cut at {end}");
    assert!((width - end / 10.0).abs() < 1e-3, "{width} wide at {end}");

    // So does one with dashes, which comes in pieces.
    let mut dashed = band([[0.0, 0.0], [100.0, 0.0]], [0.0, 10.0]);
    dashed.common_mut().linetype = "DASHES".into();
    let wires = plotted(dashed, 0.0);
    let pieces: Vec<&WireModel> = wires.iter().filter(|wire| wire.world_width > 0.0).collect();
    assert!(!pieces.is_empty());
    for wire in pieces {
        assert!(wire.pattern_length() > 0.0 && wire.taper_widths.len() == wire.points.len());
        for (at, width) in wire.points.iter().zip(&wire.taper_widths) {
            assert!((width - at[0] / 10.0).abs() < 1e-3, "{width} wide at {}", at[0]);
        }
    }
}
