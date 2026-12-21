//! A sheet that displays its plot styles draws the shared base like any other:
//! its viewports at every scale share one recoloured base and add the overlay
//! of what their scale reaches. Each one used to recolour and upload the
//! whole model on its own: nine viewports of one model kept nine copies of it.

use std::sync::Arc;

use document::entities::{Line, Viewport};
use document::types::{Color, Vector3};
use document::{EntityType, Handle};

use crate::scene::base_walk_tests::{add_fence_linetype, add_layer, frame};
use crate::scene::view::render::ArenaBase;
use crate::scene::Scene;

/// Fences walked by the viewport scale, a red line on a layer of its own, and
/// a sheet that displays the monochrome plot style through three viewports:
/// two at 1:1 and one at 1:2.
pub(in crate::scene) fn sheet(show_plot_styles: bool) -> (Scene, Handle, Vec<Handle>) {
    let mut scene = Scene::new();
    add_fence_linetype(&mut scene);
    add_layer(&mut scene, "FENCE_L");
    add_layer(&mut scene, "PLAIN");
    for index in 0..4 {
        let y = f64::from(index) * 3.0;
        let mut fence = Line::from_points(Vector3::new(0.0, y, 0.0), Vector3::new(200.0, y, 0.0));
        fence.common.layer = "FENCE_L".to_string();
        fence.common.linetype = "FENCE".to_string();
        scene.add_entity(EntityType::Line(fence));
    }
    let mut plain = Line::from_points(Vector3::new(0.0, 30.0, 0.0), Vector3::new(10.0, 30.0, 0.0));
    plain.common.layer = "PLAIN".to_string();
    plain.common.color = Color::Index(1);
    let plain = scene.add_entity(EntityType::Line(plain));

    scene.session.document.add_layout("Sheet").expect("unique layout");
    scene.set_current_layout("Sheet".to_string());
    scene.session.document.header.paper_space_linetype_scaling = true;
    let mut settings = scene.session.effective_plot_settings().expect("sheet settings");
    settings.current_style_sheet = crate::catalog::plot_style::MONOCHROME_PLOT_STYLE.into();
    settings.flags.show_plot_styles = show_plot_styles;
    assert!(scene.set_layout_plot_settings("Sheet", &settings));

    let mut viewports = Vec::new();
    for (index, ratio) in [1.0, 1.0, 2.0].into_iter().enumerate() {
        scene.add_scale(&format!("1:{ratio}"), 1.0, ratio);
        let mut viewport = Viewport::new();
        viewport.center = Vector3::new(45.0 * index as f64, 0.0, 0.0);
        viewport.width = 40.0;
        viewport.height = 40.0;
        viewport.view_target = Vector3::new(20.0, 20.0, 0.0);
        viewport.view_height = 40.0 * ratio;
        viewport.custom_scale = 1.0 / ratio;
        viewports.push(scene.add_entity(EntityType::Viewport(Box::new(viewport))));
    }
    (scene, plain, viewports)
}

fn bases(primitive: &crate::scene::view::render::Primitive) -> Vec<&ArenaBase> {
    primitive
        .viewports
        .iter()
        .filter_map(|viewport| viewport.arena_base.as_ref())
        .collect()
}

#[test]
fn viewports_of_a_sheet_displaying_plot_styles_share_one_base() {
    let (scene, _, viewports) = sheet(true);
    let primitive = frame(&scene);
    let bases = bases(&primitive);
    assert_eq!(bases.len(), viewports.len(), "every model viewport draws from the base");
    assert!(
        bases.iter().all(|base| base.content_id == bases[0].content_id),
        "the viewports at 1:1 and 1:2 draw one base"
    );
}

#[test]
fn the_shared_base_of_a_sheet_displaying_plot_styles_is_recoloured() {
    let (scene, plain, _) = sheet(true);
    let primitive = frame(&scene);
    let bases = bases(&primitive);
    assert!(!bases.is_empty(), "the viewports draw from the base");
    let name = plain.value().to_string();
    for base in bases {
        let wires: Arc<Vec<_>> = base.wires.upgrade().expect("the base is alive");
        let line = wires.iter().find(|wire| wire.name == name).expect("the base draws the red line");
        assert_eq!(line.color[..3], [0.0; 3], "monochrome draws the red line black");
    }
}

/// The sheet without displayed plot styles keeps drawing the base it drew.
#[test]
fn viewports_of_a_sheet_without_plot_styles_share_one_base() {
    let (scene, plain, viewports) = sheet(false);
    let primitive = frame(&scene);
    let bases = bases(&primitive);
    assert_eq!(bases.len(), viewports.len(), "every model viewport draws from the base");
    assert!(bases.iter().all(|base| base.content_id == bases[0].content_id));
    let name = plain.value().to_string();
    let wires = bases[0].wires.upgrade().expect("the base is alive");
    let line = wires.iter().find(|wire| wire.name == name).expect("the base draws the red line");
    assert_ne!(line.color[..3], [0.0; 3], "without plot styles the line keeps its red");
}

/// Over the recoloured base a viewport draws only its overlay, so only the
/// overlay is recoloured: the viewport's own set stays the model's, with no
/// recoloured copy of it per viewport.
#[test]
fn viewports_over_the_base_keep_no_recoloured_copy_of_their_set() {
    let (scene, plain, viewports) = sheet(true);
    let primitive = frame(&scene);
    let name = plain.value().to_string();
    let over_base: Vec<_> = primitive
        .viewports
        .iter()
        .filter(|viewport| viewport.arena_base.is_some())
        .collect();
    assert_eq!(over_base.len(), viewports.len(), "every model viewport draws from the base");
    for viewport in over_base {
        let own = viewport.wires.upgrade().expect("the viewport's set is alive");
        let line = own.iter().find(|wire| wire.name == name).expect("the set holds the red line");
        assert_ne!(
            line.color[..3],
            [0.0; 3],
            "the viewport's set is the model's, not a recoloured copy of it"
        );
    }
}

/// What a viewport draws over the base, its overlay, takes the plot style.
#[test]
fn the_overlay_of_a_viewport_over_the_base_is_recoloured() {
    let (scene, _, _) = sheet(true);
    let primitive = frame(&scene);
    let overlays: Vec<_> = bases(&primitive)
        .into_iter()
        .map(|base| Arc::clone(&base.overlay))
        .filter(|overlay| !overlay.is_empty())
        .collect();
    assert!(!overlays.is_empty(), "the fences walked by the scale are drawn from the overlays");
    for overlay in overlays {
        assert!(
            overlay.iter().all(|wire| wire.color[..3] == [0.0; 3]),
            "monochrome draws the overlay black"
        );
    }
}
