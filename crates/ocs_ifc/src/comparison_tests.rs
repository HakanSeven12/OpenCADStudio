use super::*;
use bim_drawing::{compare::*, input::ProjectionProfile};

fn slice(model: &PlanModel, scope: &str, file: &str) -> comparison::ProjectedCadSlice {
    comparison::project_cad_slice(model, file, 1.2, 3., ProjectionProfile::SharedV2, scope).unwrap()
}

#[test]
fn comparison_capture_matches_actual_cad_and_keeps_source_scope_over_file_relocation() {
    let a = load_model_for_source(TWO_WALLS_FIXTURE, "C:/a/house.ifc").unwrap();
    let b = load_model_for_source(TWO_WALLS_FIXTURE, "C:/relocated/house.ifc").unwrap();
    let old = slice(&a, "xref-A", "house.ifc");
    let new = slice(&b, "xref-A", "renamed.ifc");
    let previous = comparison::capture_view(&old).unwrap();
    let current = comparison::capture_view(&new).unwrap();
    let matches = compare_views(
        &previous,
        &current,
        &ComparisonPolicy::unchanged_visible_v1(),
    )
    .unwrap();
    assert!(!matches.matches.is_empty());
    assert_eq!(matches.matches.len(), previous.lines.len());
    assert_eq!(previous.lines.len(), old.cad.entities.len());
    assert_ne!(previous.result_id, current.result_id);
    for (stroke, entity) in previous.lines.iter().zip(&old.cad.entities) {
        let document::EntityType::Line(line) = entity else {
            panic!("expected line")
        };
        assert_eq!(
            stroke.ends_metres,
            [
                [line.start.x / 1000., line.start.y / 1000.],
                [line.end.x / 1000., line.end.y / 1000.]
            ]
        );
        assert_eq!(
            stroke.presentation.style.as_deref(),
            Some(line.common.layer.as_str())
        );
        assert!(stroke
            .contributors
            .iter()
            .all(|c| c.object.source.value == "xref-A"));
    }
    let other = slice(&a, "xref-B", "house.ifc");
    assert_eq!(
        compare_views(
            &previous,
            &comparison::capture_view(&other).unwrap(),
            &ComparisonPolicy::unchanged_visible_v1()
        )
        .unwrap_err()
        .code,
        ComparisonErrorCode::IncompatibleContext
    );
    assert!(comparison::project_cad_slice(
        &a,
        "house.ifc",
        1.2,
        3.,
        ProjectionProfile::SharedV2,
        ""
    )
    .is_err());
}

#[test]
fn comparison_capture_preserves_full_contributors_and_frozen_cad_materialization() {
    let text = std::str::from_utf8(TWO_WALLS_FIXTURE).unwrap().replace(
        "IFCCARTESIANPOINT((6.,0.,0.))",
        "IFCCARTESIANPOINT((0.,0.,0.))",
    );
    let model = load_model(text.as_bytes()).unwrap();
    let slice = slice(&model, "coincident", "house.ifc");
    let baseline =
        cad_plan_with_profile(&model, "house.ifc", 1.2, 3., ProjectionProfile::SharedV2).unwrap();
    assert_eq!(slice.cad.entities.len(), baseline.entities.len());
    let view = comparison::capture_view(&slice).unwrap();
    for ((entity, baseline), line) in slice
        .cad
        .entities
        .iter()
        .zip(&baseline.entities)
        .zip(&view.lines)
    {
        let (document::EntityType::Line(a), document::EntityType::Line(b)) = (entity, baseline)
        else {
            panic!("line")
        };
        assert_eq!(
            (a.start, a.end, &a.common.layer),
            (b.start, b.end, &b.common.layer)
        );
        let metadata = source::read(&a.common).unwrap();
        assert_eq!(
            line.contributors
                .iter()
                .map(|c| &c.object.identity)
                .collect::<std::collections::HashSet<_>>()
                .len(),
            metadata.elements.len()
        );
    }
    assert!(view
        .lines
        .iter()
        .any(|l| l.role == bim_drawing::output::ProjectionRole::Cut && l.contributors.len() >= 2));
}

#[test]
fn comparison_capture_refuses_tampered_cad_and_does_not_promote_ambiguous_objects() {
    let model = load_model(TWO_WALLS_FIXTURE).unwrap();
    let mut s = slice(&model, "scope", "house.ifc");
    let document::EntityType::Line(line) = &mut s.cad.entities[0] else {
        panic!("line")
    };
    line.start.x += 1.;
    assert!(comparison::capture_view(&s).is_err());
    let mut s = slice(&model, "scope", "house.ifc");
    let document::EntityType::Line(line) = &mut s.cad.entities[0] else {
        panic!("line")
    };
    let mut tag = line
        .common
        .extended_data
        .get_record(source::APPLICATION)
        .unwrap()
        .clone();
    tag.add_value(document::xdata::XDataValue::String(
        "ifc=999|IFCWALL|tampered".into(),
    ));
    line.common.extended_data.upsert_record(tag);
    assert!(comparison::capture_view(&s).is_err());
    let text = std::str::from_utf8(TWO_WALLS_FIXTURE)
        .unwrap()
        .replace("'0000000000000000000007'", "'0000000000000000000006'");
    let model = load_model(text.as_bytes()).unwrap();
    let a = slice(&model, "scope", "house.ifc");
    let v = comparison::capture_view(&a).unwrap();
    let report = compare_views(&v, &v, &ComparisonPolicy::unchanged_visible_v1()).unwrap();
    assert!(report.matches.is_empty());
}

#[test]
fn new_ifc2plan_calls_use_object_scoped_v3_but_explicit_v2_stays_frozen() {
    let text=std::str::from_utf8(crate::TWO_WALLS_FIXTURE).unwrap().replace("(6.,0.,0.)","(0.,0.,0.)")
        .replace("#24=IFCSHAPEREPRESENTATION(#7,'Body','SweptSolid',(#23));", "#50=IFCCARTESIANPOINTLIST3D(((0.,0.,0.),(2.,0.,0.),(2.,2.,0.),(0.,2.,0.)));\n#51=IFCTRIANGULATEDFACESET(#50,$,.F.,((1,2,3),(1,3,4)),$);\n#24=IFCSHAPEREPRESENTATION(#7,'Body','Tessellation',(#51));");
    let model = crate::load_model(text.as_bytes()).unwrap();
    let new = crate::cad_plan_with_profile(
        &model,
        "house.ifc",
        4.,
        5.,
        bim_drawing::input::ProjectionProfile::ObjectScopedV3,
    )
    .unwrap();
    let old = crate::cad_plan_with_profile(
        &model,
        "house.ifc",
        4.,
        5.,
        bim_drawing::input::ProjectionProfile::SharedV2,
    );
    assert_eq!(new.entities.len(), 4);
    assert!(
        old.is_err(),
        "frozen v2 loses all boundaries of these open coincident faces"
    );
    assert_eq!(
        crate::cad_plan(&model, "house.ifc", 4., 5.)
            .unwrap()
            .entities,
        new.entities
    );
    assert_eq!(
        crate::entities(&model, "house.ifc", 4., 5.).unwrap(),
        new.entities
    );
}

#[test]
fn localized_preparation_uncertainty_excludes_only_proven_affected_objects() {
    let model = load_model(TWO_WALLS_FIXTURE).unwrap();
    let slice = slice(&model, "scope-A", "house.ifc");
    let mut view = comparison::capture_view(&slice).unwrap();
    let quality = bim_drawing_ifc::IfcGeometryQuality {
        unlocalized: false,
        affected_step_ids: [model.prepared.objects()[1].step_id].into_iter().collect(),
    };
    comparison::apply_preparation_scope(&mut view.objects, model.prepared.objects(), &quality);
    assert_eq!(view.objects[0].eligibility, LineEligibility::Eligible);
    assert_eq!(
        view.objects[1].eligibility,
        LineEligibility::Ineligible(IneligibilityReason::PreparationFailure)
    );
    let mut quality = quality;
    quality.unlocalized = true;
    comparison::apply_preparation_scope(&mut view.objects, model.prepared.objects(), &quality);
    assert!(view
        .objects
        .iter()
        .all(|o| matches!(o.eligibility, LineEligibility::Ineligible(_))));
}
