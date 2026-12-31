//! Links between the layouts of one drawing written into one PDF.

use super::plot::link_layouts_within;
use crate::output::pdf_export::PdfPageInput;
use crate::output::plot::{PlotContent, PlotLink};

fn page(links: Vec<PlotLink>) -> PdfPageInput {
    PdfPageInput {
        content: PlotContent {
            links,
            ..Default::default()
        },
        paper_w: 420.0,
        paper_h: 297.0,
        offset_x: 0.0,
        offset_y: 0.0,
        rotation_deg: 0,
        content_rotation: 0.0,
        scale: 1.0,
        clip: None,
        options: Default::default(),
        plot_style: None,
        geopdf: None,
        stamp: None,
    }
}

fn link(url: &str, location: &str) -> PlotLink {
    PlotLink {
        url: url.into(),
        location: location.into(),
        ..Default::default()
    }
}

/// A link to a layout written into the same file opens its page, by the
/// layout's name in any case, also as a `view,layout` location; a link to
/// another drawing or a layout not written stays an address. Only pages
/// links reach get a name.
#[test]
fn a_link_to_another_layout_of_the_drawing_opens_its_page() {
    let mut pages = vec![
        page(vec![
            link("", "plan b"),
            link("", "Front,PLAN C"),
            link("other.dwg", "Plan B"),
            link("", "Plan D"),
        ]),
        page(Vec::new()),
        page(Vec::new()),
    ];
    let names = ["Plan A", "Plan B", "Plan C"].map(String::from);
    link_layouts_within(&mut pages, &names, None);
    let destinations: Vec<Option<&str>> = pages[0]
        .content
        .links
        .iter()
        .map(|link| link.destination.as_deref())
        .collect();
    assert_eq!(
        destinations,
        vec![
            Some("OcsLayout Plan B"),
            Some("OcsLayout Plan C"),
            None,
            None
        ]
    );
    let named: Vec<Option<&str>> = pages
        .iter()
        .map(|page| page.content.destination.as_deref())
        .collect();
    assert_eq!(
        named,
        vec![None, Some("OcsLayout Plan B"), Some("OcsLayout Plan C")]
    );
}

/// The drawing's own path, however written, is this drawing.
#[test]
fn a_link_to_the_drawing_itself_by_its_path_stays_inside() {
    let dir = std::env::temp_dir().join(format!("ocs-own-link-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    let own = dir.join("a.dwg");
    std::fs::write(&own, b"").unwrap();
    let mut by_path = link("../a.dwg", "Plan B");
    by_path.base = Some(dir.join("sub"));
    let mut pages = vec![page(vec![by_path]), page(Vec::new())];
    link_layouts_within(&mut pages, &["Plan A".into(), "Plan B".into()], Some(&own));
    assert_eq!(
        pages[0].content.links[0].destination.as_deref(),
        Some("OcsLayout Plan B")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A viewport carries the link of a block and of a paragraph text over the
/// area they cover, and no link of an object on a layer frozen in it.
#[test]
fn a_viewport_carries_the_links_of_blocks_and_paragraph_texts() {
    use crate::scene::{hyperlink, Scene};
    use document::types::Vector3;
    use document::entities::{EntityType, Insert, Line, MText, Viewport};

    let mut scene = Scene::new();
    let line = |x: f64, y: f64| {
        EntityType::Line(Line::from_points(
            Vector3::new(x, y, 0.0),
            Vector3::new(x + 10.0, y + 10.0, 0.0),
        ))
    };
    scene
        .define_block_from_owned_entities(vec![line(0.0, 0.0)], "TAG", glam::DVec3::ZERO)
        .expect("block");
    let block = scene.add_entity(EntityType::Insert(Box::new(Insert::new(
        "TAG",
        Vector3::new(20.0, 20.0, 0.0),
    ))));
    let mut text = MText::with_value("LINK", Vector3::new(60.0, 60.0, 0.0));
    text.height = 5.0;
    let text = scene.add_entity(EntityType::MText(Box::new(text)));
    let hidden = scene.add_entity(line(80.0, 20.0));
    let mut layer = document::tables::Layer::new("HIDDEN");
    layer.handle = scene.session.document.allocate_handle();
    let layer_handle = layer.handle;
    scene.session.document.layers.add(layer).unwrap();
    if let Some(entity) = scene.session.document.get_entity_mut(hidden) {
        entity.common_mut().layer = "HIDDEN".into();
    }
    for (handle, url) in [
        (block, "https://example.org/block"),
        (text, "https://example.org/text"),
        (hidden, "https://example.org/hidden"),
    ] {
        hyperlink::set_url(&mut scene.session.document, handle, url);
    }

    scene.session.document.add_layout("Sheet").unwrap();
    scene.set_current_layout("Sheet".into());
    let mut viewport = Viewport::new();
    viewport.id = 2;
    viewport.center = Vector3::new(50.0, 50.0, 0.0);
    viewport.width = 100.0;
    viewport.height = 100.0;
    viewport.view_center = Vector3::new(50.0, 50.0, 0.0);
    viewport.view_height = 100.0;
    viewport.custom_scale = 1.0;
    viewport.view_direction = Vector3::UNIT_Z;
    viewport.frozen_layers.push(layer_handle);
    viewport.turn_on();
    scene.add_entity(EntityType::Viewport(Box::new(viewport)));

    let links = super::plot::plot_links(&scene);
    let area = |url: &str| {
        links
            .iter()
            .find(|link| link.url == url)
            .and_then(|link| link.bounds)
    };
    let block = area("https://example.org/block").expect("the link of the block");
    for (is, want) in block.into_iter().zip([20.0, 20.0, 30.0, 30.0]) {
        assert!((is - want).abs() < 0.01, "{block:?}");
    }
    let text = area("https://example.org/text").expect("the link of the text");
    assert!(text[2] - text[0] > 5.0 && text[3] - text[1] > 3.0, "{text:?}");
    assert_eq!(area("https://example.org/hidden"), None);
}
