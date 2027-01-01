//! A dimension has both definition points and a picture, usually an anonymous
//! *D block. REFEDIT must move both between the definition and the host.
//! The picture belongs to one instance: an ordinary MOVE edits its members.

use super::{axes, RefEditSession, SymbolKind};
use crate::entities::{dim_override as ov, dimension, transform::EntityTransform};
use crate::scene::Scene;
use document::entities::Dimension;
use document::types::{Transform, Vector3};
use document::xdata::XDataValue;
use document::{Document, EntityType};

/// Keep the annotation size and the number it reports when the dimension
/// has no stored picture, or an edit (such as a grip drag) drops that picture.
/// The scale multiplies lengths, but the measured number needs its reciprocal.
fn working_scales(
    doc: &Document,
    dim: &Dimension,
    factor: f64,
    measurement: f64,
    anno: f64,
) -> Option<[f64; 2]> {
    let source = dimension::dimension_source_style(doc, dim)?;
    let style = dimension::resolved_dimension_style(source, dim, doc);
    Some([
        dimension::dimension_style_scale(&style, anno) * factor,
        dimension::effective_dimlfac(Some(&style)) / measurement,
    ])
}

fn transform_definition(dim: &mut Dimension, map: &Transform) {
    dimension::apply_transform(dim, &EntityTransform::Affine(*map));
    let Dimension::Arc(arc) = dim else {
        return;
    };
    // With no explicit parameter interval DWG derives the CCW sweep from
    // the two extension points. A reflection otherwise measures the rest
    // of the circle. Leave explicit intervals (including full turns) alone.
    let x = map.apply_rotation(Vector3::UNIT_X);
    let y = map.apply_rotation(Vector3::UNIT_Y);
    if arc.base.normal.z.abs() > 0.999999
        && (arc.arc_end_parameter - arc.arc_start_parameter).abs() <= 1e-12
        && x.x * y.y - x.y * y.x < 0.0
    {
        std::mem::swap(
            &mut arc.first_extension_point,
            &mut arc.second_extension_point,
        );
        arc.base.actual_measurement = arc.measurement();
    }
}

fn place(
    scene: &mut Scene,
    dim: &mut Dimension,
    transform: Transform,
    names: &mut super::RefEditNames,
) {
    let t = EntityTransform::Affine(transform);
    let base = dim.base();
    let mut baked = false;
    if !base.block_name.trim().is_empty() {
        let placement = dimension::dimension_picture_placement(base);
        let picture = if axes::needs_frame(&transform) {
            let map = placement.map(|p| p.then(&transform)).unwrap_or(transform);
            let parts: Vec<_> = scene
                .session
                .document
                .entities_in_block(&base.block_name)
                .cloned()
                .map(|mut part| {
                    axes::transform(&mut part, &map);
                    part
                })
                .collect();
            scene
                .session
                .define_transformed_block(&parts, &EntityTransform::Translate(glam::DVec3::ZERO))
        } else {
            let placement = placement.map(EntityTransform::Affine);
            scene
                .session
                .clone_transformed_block(&base.block_name, placement.as_ref(), &t)
        };
        if let Some(name) = picture {
            names.created.push((SymbolKind::Block, name.clone()));
            dim.base_mut().block_name = name;
            baked = true;
        }
    }
    transform_definition(dim, &transform);
    // The members of the new picture already carry both placements.
    if baked {
        let base = dim.base_mut();
        base.insertion_point = Vector3::ZERO;
        base.insertion_rotation = 0.0;
        base.insertion_scale = Vector3::new(1.0, 1.0, 1.0);
    }
}

fn placement_scale(transform: &Transform) -> Option<f64> {
    let factor = transform.apply_rotation(Vector3::UNIT_X).length();
    (factor > 0.0
        && factor.is_finite()
        && ((factor - 1.0).abs() >= 1e-12 || axes::needs_frame(transform)))
    .then_some(factor)
}

// DIMLFAC converts the distance along this dimension, which may have
// little in common with the X scale of the containing INSERT.
fn measurement_scale(dim: &Dimension, t: &Transform, fallback: f64) -> f64 {
    if axes::needs_frame(t) {
        let before = dim.measurement();
        if before.abs() > 1e-12 {
            let mut placed = dim.clone();
            transform_definition(&mut placed, t);
            let scale = placed.measurement() / before;
            if scale.is_finite() && scale > 1e-12 {
                return scale;
            }
        }
    }
    fallback
}

// A perpendicular dimension line may become oblique in the definition.
// Generate the native picture in the drawing frame before changing units.
fn ensure_picture(scene: &mut Scene, dim: &mut Dimension, edit: &mut RefEditSession) {
    if !axes::needs_frame(&edit.forward) || !dim.base().block_name.is_empty() {
        return;
    }
    let parts = crate::scene::explode::explode_dimension(dim, &scene.session.document);
    if let Some(name) = scene
        .session
        .define_transformed_block(&parts, &EntityTransform::Translate(glam::DVec3::ZERO))
    {
        edit.names.created.push((SymbolKind::Block, name.clone()));
        let base = dim.base_mut();
        base.block_name = name;
        base.insertion_scale = Vector3::new(1.0, 1.0, 1.0);
        base.insertion_rotation = 0.0;
        base.insertion_point = Vector3::ZERO;
    }
}

fn picture_scale(doc: &Document, dim: &Dimension, t: &Transform, fallback: f64) -> f64 {
    if !axes::needs_frame(t) {
        return fallback;
    }
    let rotation = doc
        .entities_in_block(&dim.base().block_name)
        .find_map(|part| match part {
            EntityType::Text(text) => Some(text.rotation),
            EntityType::MText(text) => Some(text.rotation),
            _ => None,
        })
        .unwrap_or(0.0);
    axes::height_scale(t, rotation).unwrap_or(fallback)
}

fn scale_for_placement(scene: &Scene, dim: &mut Dimension, transform: &Transform) {
    let Some(factor) = placement_scale(transform) else {
        return;
    };
    let anno = scene.display_settings.annotation_scale as f64;
    let ratio = measurement_scale(dim, transform, factor);
    let factor = picture_scale(&scene.session.document, dim, transform, factor);
    if let Some([size, measurement]) =
        working_scales(&scene.session.document, dim, factor, ratio, anno)
    {
        let common = &mut dim.base_mut().common;
        ov::set_on_common(common, ov::DIMSCALE, Some(XDataValue::Real(size)));
        ov::set_on_common(common, ov::DIMLFAC, Some(XDataValue::Real(measurement)));
    }
}

pub(super) fn checkout(scene: &mut Scene, dim: &mut Dimension, edit: &mut RefEditSession) {
    ensure_picture(scene, dim, edit);
    scale_for_placement(scene, dim, &edit.forward);
    place(scene, dim, edit.forward, &mut edit.names);
}

pub(super) fn remember_copies(doc: &Document, edit: &mut RefEditSession) {
    let preserve_all = axes::needs_frame(&edit.forward);
    for (&copy, &source) in edit.temp_handles.iter().zip(&edit.extracted) {
        if let Some(entity) = doc.get_entity_arc(copy) {
            if preserve_all || matches!(entity.as_ref(), EntityType::Dimension(_)) {
                edit.initial_copies.insert(copy, (source, entity));
            }
        }
    }
}

pub(super) fn checkin(scene: &mut Scene, dim: &mut Dimension, edit: &mut RefEditSession) {
    ensure_picture(scene, dim, edit);
    let doc = &scene.session.document;
    let handle = dim.base().common.handle;
    let original = edit
        .initial_copies
        .get(&handle)
        .and_then(|(h, copy)| Some((doc.get_entity(*h)?, copy.as_ref())));
    if let Some((EntityType::Dimension(source), initial)) = original {
        // Avoid round-off and generating a second picture on every save.
        // Compare before the working names are mapped back to dependent names.
        if doc.get_entity(handle) == Some(initial) {
            dim.clone_from(source);
            dim.base_mut().common.handle = handle;
            return;
        }

        // Put back the original overrides (or their absence). Values the
        // user changed in the host must instead be converted to local units.
        if let Some(factor) = placement_scale(&edit.forward) {
            let pairs = ov::pairs(&source.base().common.extended_data);
            let ratio = measurement_scale(dim, &edit.inverse, factor.recip());
            let height = picture_scale(doc, dim, &edit.inverse, factor.recip());
            let common = &mut dim.base_mut().common;
            for (code, undo) in [(ov::DIMSCALE, height), (ov::DIMLFAC, ratio.recip())] {
                if let Some(value) = ov::real(&common.extended_data, code) {
                    let restored = if Some(value) == ov::real(&initial.common().extended_data, code)
                    {
                        pairs
                            .iter()
                            .find(|(k, _)| *k == code)
                            .map(|(_, v)| v.clone())
                    } else {
                        Some(XDataValue::Real(value * undo))
                    };
                    ov::set_on_common(common, code, restored);
                }
            }
        }
    } else {
        // Newly drawn, COPY and REFSET Add have no original to restore.
        scale_for_placement(scene, dim, &edit.inverse);
    }
    place(scene, dim, edit.inverse, &mut edit.names);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::OpenCADStudio;
    use document::entities::{DimensionAligned, Insert, Text};
    use document::tables::DimStyle;
    use document::Handle;

    fn start(picture: bool) -> (OpenCADStudio, Handle) {
        start_at(picture, 0.001)
    }

    fn start_at(picture: bool, scale: f64) -> (OpenCADStudio, Handle) {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let scene = &mut app.tabs[i].scene;
        let mut style = DimStyle::new("Bridge|Detail");
        style.dimscale = 200.0;
        style.dimtxt = 2.5;
        style.dimlfac = 1.0;
        scene.session.document.dim_styles.add(style).unwrap();

        let mut dim = DimensionAligned::new(Vector3::ZERO, Vector3::new(15600.0, 0.0, 0.0));
        dim.set_offset(800.0);
        dim.base.style_name = "Bridge|Detail".into();
        if picture {
            let mut label = Text::new();
            label.height = 500.0;
            label.value = "15600".into();
            label.insertion_point = Vector3::new(7700.0, 800.0, 0.0);
            scene.define_block_raw(
                "Bridge|*D7",
                Vector3::ZERO,
                vec![EntityType::Text(Box::new(label))],
            );
            dim.base.block_name = "Bridge|*D7".into();
            dim.base.insertion_point = Vector3::new(100.0, 0.0, 0.0);
        } else {
            ov::set_on_common(
                &mut dim.base.common,
                ov::DIMSCALE,
                Some(XDataValue::Real(500.0)),
            );
        }
        let entity = EntityType::Dimension(Box::new(Dimension::Aligned(dim)));
        scene.define_block_raw("Bridge", Vector3::ZERO, vec![entity]);
        let insert = Insert::new("Bridge", Vector3::new(10.0, 3.0, 0.0))
            .with_scale(scale, scale, scale)
            .with_rotation(std::f64::consts::FRAC_PI_2);
        let top = scene.add_entity(EntityType::Insert(Box::new(insert)));
        app.begin_refedit(i, &top.value().to_string());
        let copy = app.tabs[i].refedit_session.as_ref().unwrap().temp_handles[0];
        (app, copy)
    }

    fn label<'a>(doc: &'a Document, block: &str) -> &'a Text {
        let EntityType::Text(text) = doc.entities_in_block(block).next().unwrap() else {
            panic!("expected picture text");
        };
        text
    }

    #[test]
    fn refedit_mirrored_arc_dimensions_measure_the_same_sweep() {
        use crate::modules::draw::modify::refedit::inverse_placement;
        use document::entities::DimensionArc;
        for (x, y) in [(-0.001, 0.001), (0.001, -0.001)] {
            let map = Insert::new("Bridge", Vector3::new(72.0, 21.0, 0.0))
                .with_scale(x, y, 0.001)
                .with_rotation(0.3)
                .get_transform();
            let inverse = inverse_placement(&map).unwrap();
            for end in [0.005, 4.0, std::f64::consts::TAU] {
                let mut arc = DimensionArc {
                    center_point: Vector3::ZERO,
                    first_extension_point: Vector3::new(2800000.0, 0.0, 0.0),
                    second_extension_point: Vector3::new(2800000.0 * end.cos(), 2800000.0 * end.sin(), 0.0),
                    ..Default::default()
                };
                if end == std::f64::consts::TAU {
                    arc.arc_end_parameter = end;
                }
                let mut dim = Dimension::Arc(arc);
                let before = dim.measurement();
                assert!((measurement_scale(&dim, &map, 1.0) - 0.001).abs() < 1e-10);
                transform_definition(&mut dim, &map);
                assert!((dim.measurement() - before * 0.001).abs() < 1e-9);
                assert!((dim.base().actual_measurement - dim.measurement()).abs() < 1e-9);
                transform_definition(&mut dim, &inverse);
                assert!((dim.measurement() - before).abs() < 1e-6);
            }
        }
    }

    #[test]
    fn refedit_directional_measurements_follow_the_dimension_not_the_insert_x_axis() {
        let placement = Insert::new("Bridge", Vector3::new(70.0, 40.0, 0.0))
            .with_scale(0.002, 0.001, 0.001)
            .with_rotation(0.3)
            .get_transform();
        for (x, y, expected) in [
            (12000.0, 0.0, 24.0),
            (0.0, 12000.0, 12.0),
            (3000.0, 8000.0, 10.0),
        ] {
            let dim = Dimension::Aligned(DimensionAligned::new(
                Vector3::ZERO,
                Vector3::new(x, y, 0.0),
            ));
            let ratio = measurement_scale(&dim, &placement, 0.002);
            assert!((dim.measurement() * ratio - expected).abs() < 1e-9);
        }
    }

    #[test]
    fn refedit_preserves_dimensions_at_different_rotated_insert_scales() {
        for scale in [0.0254, 1.0, 4.0, 1000.0] {
            let (mut app, copy) = start_at(true, scale);
            let i = app.active_tab;
            let doc = &app.tabs[i].scene.session.document;
            let EntityType::Dimension(dim) = doc.get_entity(copy).unwrap() else {
                unreachable!()
            };
            let text = label(doc, &dim.base().block_name);
            assert!((text.height - 500.0 * scale).abs() < 1e-8);
            let style = dimension::dimension_source_style(doc, dim).unwrap();
            let style = dimension::resolved_dimension_style(style, dim, doc);
            assert!((style.dimscale * style.dimtxt - text.height).abs() < 1e-8);
            assert!((dimension::displayed_measurement(dim, Some(&style)) - 15600.0).abs() < 1e-8);
            app.close_refedit(i, false);
        }
    }

    #[test]
    fn refedit_copy_and_user_overrides_return_to_definition_units() {
        let (mut app, copy) = start(false);
        let i = app.active_tab;
        let scene = &mut app.tabs[i].scene;
        let mut duplicate = scene.session.document.get_entity(copy).unwrap().clone();
        duplicate.common_mut().handle = Handle::NULL;
        scene.add_entity(duplicate);
        let dim = scene.session.document.get_entity_mut(copy).unwrap();
        ov::set_on_common(dim.common_mut(), ov::DIMSCALE, Some(XDataValue::Real(0.75)));
        app.close_refedit(i, true);
        let doc = &app.tabs[i].scene.session.document;
        let dimensions: Vec<_> = doc
            .entities_in_block("Bridge")
            .filter_map(|entity| {
                let EntityType::Dimension(dim) = entity else {
                    return None;
                };
                let style = dimension::dimension_source_style(doc, dim).unwrap();
                let resolved = dimension::resolved_dimension_style(style, dim, doc);
                assert!((resolved.dimlfac - 1.0).abs() < 1e-9);
                Some(resolved.dimscale)
            })
            .collect();
        assert_eq!(dimensions.len(), 2);
        assert!(dimensions.iter().any(|s| (s - 750.0).abs() < 1e-9));
        assert!(dimensions.iter().any(|s| (s - 500.0).abs() < 1e-9));
    }

    #[test]
    fn refedit_moves_a_private_dimension_picture_and_discards_it() {
        let (mut app, copy) = start(true);
        let i = app.active_tab;
        let scene = &mut app.tabs[i].scene;
        let doc = &scene.session.document;
        let EntityType::Dimension(dim) = doc.get_entity(copy).unwrap() else {
            unreachable!()
        };
        let name = dim.base().block_name.clone();
        assert_ne!(name, "Bridge|*D7");
        assert!(dimension::dimension_picture_placement(dim.base()).is_none());
        let text = label(doc, &name);
        assert!((text.height - 0.5).abs() < 1e-9);
        let expected = Vector3::new(9.2, 10.8, 0.0);
        assert!(text.insertion_point.distance(&expected) < 1e-9);
        scene.transform_entities(&[copy], &EntityTransform::Translate(glam::DVec3::X));
        let doc = &scene.session.document;
        assert!((label(doc, &name).insertion_point.x - 10.2).abs() < 1e-9);
        assert_eq!(label(doc, "Bridge|*D7").insertion_point.x, 7700.0);
        app.close_refedit(i, false);
        let doc = &app.tabs[i].scene.session.document;
        assert!(doc.block_records.get(&name).is_none());
        assert_eq!(label(doc, "Bridge|*D7").height, 500.0);
    }

    #[test]
    fn refedit_reuses_an_untouched_picture_with_its_placement() {
        let (mut app, _) = start(true);
        let i = app.active_tab;
        app.close_refedit(i, true);
        let doc = &app.tabs[i].scene.session.document;
        let EntityType::Dimension(dim) = doc.entities_in_block("Bridge").next().unwrap() else {
            unreachable!()
        };
        assert_eq!(dim.base().block_name, "Bridge|*D7");
        assert_eq!(dim.base().insertion_point, Vector3::new(100.0, 0.0, 0.0));
        assert!(ov::pairs(&dim.base().common.extended_data).is_empty());
    }

    #[test]
    fn refedit_saves_a_moved_picture_back_in_definition_units() {
        let (mut app, copy) = start(true);
        let i = app.active_tab;
        app.tabs[i]
            .scene
            .transform_entities(&[copy], &EntityTransform::Translate(glam::DVec3::X));
        app.close_refedit(i, true);
        let doc = &app.tabs[i].scene.session.document;
        let EntityType::Dimension(dim) = doc.entities_in_block("Bridge").next().unwrap() else {
            unreachable!()
        };
        let text = label(doc, &dim.base().block_name);
        let expected = Vector3::new(7800.0, -200.0, 0.0);
        assert!(text.insertion_point.distance(&expected) < 1e-8);
        assert!((text.height - 500.0).abs() < 1e-9);
        assert!(ov::pairs(&dim.base().common.extended_data).is_empty());
        assert!(dimension::dimension_picture_placement(dim.base()).is_none());
    }

    #[test]
    fn refedit_rebuilt_dimension_keeps_its_value_and_restores_overrides() {
        let (mut app, copy) = start(false);
        let i = app.active_tab;
        let doc = &app.tabs[i].scene.session.document;
        let EntityType::Dimension(dim) = doc.get_entity(copy).unwrap() else {
            unreachable!()
        };
        let style = dimension::dimension_source_style(doc, dim).unwrap();
        assert_eq!(style.dimscale, 200.0);
        let resolved = dimension::resolved_dimension_style(style, dim, doc);
        assert!((resolved.dimscale * resolved.dimtxt - 1.25).abs() < 1e-9);
        assert!((dimension::displayed_measurement(dim, Some(&resolved)) - 15600.0).abs() < 1e-8);
        assert_eq!(dim.base().text_middle_point, Vector3::ZERO);
        app.tabs[i]
            .scene
            .transform_entities(&[copy], &EntityTransform::Translate(glam::DVec3::X));
        app.close_refedit(i, true);
        let doc = &app.tabs[i].scene.session.document;
        let EntityType::Dimension(dim) = doc.entities_in_block("Bridge").next().unwrap() else {
            unreachable!()
        };
        assert!((dim.measurement() - 15600.0).abs() < 1e-8);
        assert_eq!(
            ov::pairs(&dim.base().common.extended_data),
            vec![(ov::DIMSCALE, XDataValue::Real(500.0))]
        );
    }
}
