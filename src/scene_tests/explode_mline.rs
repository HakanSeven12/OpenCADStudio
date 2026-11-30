use crate::scene::explode::*;
use ocs_geom::geom2d::normalize_angle as norm_angle;
use document::entities::EntityCommon;
use document::entities::{
    Arc as ArcEnt, AttributeDefinition, AttributeEntity, Block, BlockEnd, Circle as CircleEnt,
    Dimension, Line as LineEnt, LwPolyline, MLine, Text,
};
use document::entities::{Polyline, Polyline2D};
use document::tables::BlockRecord;
use document::types::Vector3;
use document::{Document, EntityType, Handle};
use crate::entities::transform::WorkingPlane;
use crate::entities::curve::lwpolyline_world_xy;
use glam::DVec3;

use document::entities::{MLineJustification, MLineVertex};
use document::objects::{MLineStyle, MLineStyleElement, ObjectType};
use document::types::Color;

/// A multiline built the way the MLINE command builds one, with its style
/// registered in the document.
fn mline_in(
    doc: &mut Document,
    mut style: MLineStyle,
    points: &[(f64, f64)],
    justification: MLineJustification,
) -> MLine {
    style.handle = doc.allocate_handle();
    let mut mline = MLine::new();
    mline.scale_factor = 1.0;
    mline.justification = justification;
    mline.style_name = style.name.clone();
    mline.style_handle = Some(style.handle);
    mline.style_element_count = style.elements.len();
    for &(x, y) in points {
        let mut vertex = MLineVertex::new(Vector3::new(x, y, 0.0));
        vertex.init_segments(style.elements.len());
        mline.vertices.push(vertex);
    }
    crate::entities::mline::rebuild_mline_geometry(&mut mline);
    crate::modules::draw::draw::mline::sync_mline_element_parameters(&mut mline, &style);
    doc.objects
        .insert(style.handle, ObjectType::MLineStyle(style));
    mline
}

fn lines(out: &[EntityType]) -> Vec<(Vector3, Vector3)> {
    out.iter()
        .map(|entity| match entity {
            EntityType::Line(line) => (line.start, line.end),
            other => panic!("expected only Lines, got {other:?}"),
        })
        .collect()
}

/// #2538: a two-element, top-justified multiline round a corner explodes
/// into its two drawn elements, square to the path and meeting at the
/// corner. The old code added a centre spine and offset by ±scale/2.
#[test]
fn explode_mline_follows_style_elements_and_justification() {
    let mut doc = Document::new();
    let mut style = MLineStyle::standard();
    style.name = "EXPLODE_TOP".into();
    let mline = mline_in(
        &mut doc,
        style,
        &[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)],
        MLineJustification::Top,
    );

    let out = explode_entity(&EntityType::MLine(mline), &doc);
    let segments = lines(&out);
    assert_eq!(
        segments.len(),
        4,
        "two elements x two segments: {segments:?}"
    );

    let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
    let horizontal: Vec<_> = segments.iter().filter(|(s, e)| near(s.y, e.y)).collect();
    let vertical: Vec<_> = segments.iter().filter(|(s, e)| near(s.x, e.x)).collect();
    assert_eq!(
        horizontal.len(),
        2,
        "first leg stays horizontal: {segments:?}"
    );
    assert_eq!(vertical.len(), 2, "second leg stays vertical: {segments:?}");

    // Top justification: one element on the path, the other one unit off it.
    let mut ys: Vec<f64> = horizontal.iter().map(|(s, _)| s.y.abs()).collect();
    ys.sort_by(f64::total_cmp);
    assert!(
        near(ys[0], 0.0) && near(ys[1], 1.0),
        "element offsets {ys:?}"
    );

    // Each element's two legs meet at its mitred corner.
    for (_, end) in &horizontal {
        assert!(
            vertical.iter().any(|(start, _)| start.distance(end) < 1e-9),
            "horizontal leg ending at {end:?} meets no vertical leg"
        );
    }
}

/// An element with its own colour and linetype keeps them; a ByLayer
/// element takes the multiline's.
#[test]
fn explode_mline_carries_element_colour_and_linetype() {
    let mut doc = Document::new();
    let mut style = MLineStyle::new("EXPLODE_TWO_TONE");
    let mut red = MLineStyleElement::new(0.5);
    red.color = Color::from_index(1);
    red.linetype = "DASHED".into();
    style.add_element(red);
    style.add_element(MLineStyleElement::new(-0.5));
    let mut mline = mline_in(
        &mut doc,
        style,
        &[(0.0, 0.0), (10.0, 0.0)],
        MLineJustification::Zero,
    );
    mline.common.color = Color::from_index(3);
    mline.common.linetype = "ByLayer".into();

    let out = explode_entity(&EntityType::MLine(mline), &doc);
    assert_eq!(out.len(), 2, "one Line per element: {out:?}");
    let mut styles: Vec<(Color, String)> = out
        .iter()
        .map(|entity| (entity.common().color, entity.common().linetype.clone()))
        .collect();
    styles.sort_by_key(|(_, linetype)| linetype.clone());
    assert_eq!(
        styles,
        vec![
            (Color::ByLayer, "ByLayer".to_string()),
            (Color::from_index(1), "DASHED".to_string()),
        ]
    );
}

/// One element of `color` and `linetype`, exploded from a multiline with a
/// colour and a linetype of its own.
fn exploded_element_style(color: Color, linetype: &str, own_linetype: &str) -> (Color, String) {
    let mut doc = Document::new();
    let mut style = MLineStyle::new("ONE");
    let mut element = MLineStyleElement::new(0.0);
    element.color = color;
    element.linetype = linetype.into();
    style.add_element(element);
    let mut mline = mline_in(
        &mut doc,
        style,
        &[(0.0, 0.0), (10.0, 0.0)],
        MLineJustification::Zero,
    );
    mline.common.color = Color::from_index(5);
    mline.common.linetype = own_linetype.into();
    let out = explode_entity(&EntityType::MLine(mline), &doc);
    assert_eq!(out.len(), 1, "{out:?}");
    let common = out[0].common();
    (common.color, common.linetype.clone())
}

#[test]
fn exploding_a_mline_drops_its_own_style_for_a_bylayer_element() {
    assert_eq!(
        exploded_element_style(Color::ByLayer, "BYLAYER", "LT_L"),
        (Color::ByLayer, "ByLayer".to_string())
    );
}

#[test]
fn exploding_a_mline_keeps_a_byblock_element_byblock() {
    for own_linetype in ["LT_L", "ByLayer"] {
        assert_eq!(
            exploded_element_style(Color::ByBlock, "BYBLOCK", own_linetype),
            (Color::ByBlock, "ByBlock".to_string())
        );
    }
}

#[test]
fn exploding_a_mline_keeps_a_named_element_linetype() {
    assert_eq!(
        exploded_element_style(Color::from_index(1), "DASHED", "LT_L"),
        (Color::from_index(1), "DASHED".to_string())
    );
}
