//! The face colour mode a viewport draws with: its visual style's, and for
//! Hidden Line without a style of its own, the background colour the Hidden
//! style paints faces in.

use document::entities::ViewportRenderMode;
use document::objects::ObjectType;

use crate::scene::Scene;

const OBJECT_COLOR: f32 = 1.0;
const BACKGROUND_COLOR: f32 = 2.0;

fn face_color_mode(scene: &Scene, mode: ViewportRenderMode) -> f32 {
    let canvas = iced::Rectangle {
        x: 0.0,
        y: 0.0,
        width: 800.0,
        height: 600.0,
    };
    let primitive = scene.build_viewports(canvas, mode, None, false, false, [1.0; 4]);
    primitive.viewports[0].uniforms.visual_style[0]
}

#[test]
fn hidden_line_without_a_style_object_paints_faces_in_the_background_colour() {
    let scene = Scene::new();
    assert_eq!(
        face_color_mode(&scene, ViewportRenderMode::Wireframe2D),
        OBJECT_COLOR,
        "the 2-D wireframe draws faces in their own colour"
    );
    assert_eq!(
        face_color_mode(&scene, ViewportRenderMode::HiddenLine),
        BACKGROUND_COLOR,
        "Hidden Line with no Hidden style in the drawing"
    );
}

#[test]
fn a_viewport_follows_the_face_colour_of_its_visual_style() {
    let mut scene = Scene::new();
    scene.reset_to_new_drawing();
    scene.set_active_visual_style_named("Hidden");
    assert_eq!(
        face_color_mode(&scene, ViewportRenderMode::HiddenLine),
        BACKGROUND_COLOR,
        "the Hidden style of a new drawing"
    );
    for object in scene.session.document.objects.values_mut() {
        if let ObjectType::VisualStyle(style) = object {
            if style.description == "Hidden" {
                style.face_color_mode = 1;
            }
        }
    }
    assert_eq!(
        face_color_mode(&scene, ViewportRenderMode::HiddenLine),
        OBJECT_COLOR,
        "a Hidden style whose faces take the object colour"
    );
}
