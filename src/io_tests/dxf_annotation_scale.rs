use crate::io::test_support::*;
use document::objects::Scale;

#[test]
fn a_metre_scale_opens_with_its_own_paper_to_drawing_ratio() {
    let doc = reopened_at("1:50", Some(Scale::new("1:50", 1.0, 0.05)));
    assert_eq!(doc.header.current_annotation_scale, "1:50");
    let mut scene = crate::scene::Scene::new();
    scene.session.document = doc;
    scene.sync_annotation_scale_from_header();
    assert!((scene.display_settings.annotation_scale - 0.05).abs() < 1e-6);
}
