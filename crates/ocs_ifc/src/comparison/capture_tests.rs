use super::*;

fn input() -> PlanModel {
    crate::load_model(crate::TWO_WALLS_FIXTURE).unwrap()
}

#[test]
fn canonical_world_frame_is_independent_of_preparation_rebasing() {
    let mut model = input();
    let (cad, evidence) = crate::materialize_plan(
        &model,
        "house.ifc",
        1.2,
        3.,
        ProjectionProfile::SharedV2,
        true,
    )
    .unwrap();
    let evidence = evidence.unwrap();
    let baseline = build_view(&model, &cad, evidence.clone(), 1.2, "scope").unwrap();
    let mut shifted = evidence;
    let shift = [1024., 2048., 512.];
    for (k, value) in shift.into_iter().enumerate() {
        model.anchor[k] += value;
        shifted.view.generation.scene_frame.origin_metres[k] += value;
    }
    shifted.view.generation.view.frame.origin_metres[2] -= shift[2];
    for segment in &mut shifted.view.segments {
        for p in &mut segment.ends_metres {
            p[0] -= shift[0];
            p[1] -= shift[1];
        }
    }
    shifted.view.generation.result_id.value.push_str("-rebased");
    let next = build_view(&model, &cad, shifted, 1.2, "scope").unwrap();
    assert_eq!(next.context.view.frame.origin_metres, [0., 0., 1.2]);
    let report =
        compare_views(&baseline, &next, &ComparisonPolicy::unchanged_visible_v1()).unwrap();
    assert_eq!(report.matches.len(), baseline.lines.len());
}

#[test]
fn near_coincident_materialization_does_not_invent_full_span_support() {
    let model = input();
    let (cad, evidence) = crate::materialize_plan(
        &model,
        "house.ifc",
        1.2,
        3.,
        ProjectionProfile::SharedV2,
        true,
    )
    .unwrap();
    let mut evidence = evidence.unwrap();
    let segment = evidence.segments[0][0];
    evidence.view.segments[segment].ends_metres[0][0] += 0.4e-6;
    let view = build_view(&model, &cad, evidence, 1.2, "scope").unwrap();
    assert_eq!(
        view.lines[0].eligibility,
        LineEligibility::Ineligible(IneligibilityReason::UnqualifiedMaterialization)
    );
    assert!(
        compare_views(&view, &view, &ComparisonPolicy::unchanged_visible_v1())
            .unwrap()
            .matches
            .iter()
            .all(|m| m.current.0 != 0)
    );
}

#[test]
fn actual_v2_v4_generation_pair_needs_the_same_projection_configuration() {
    let model = input();
    let old = project_cad_slice(
        &model,
        "house.ifc",
        1.2,
        3.,
        ProjectionProfile::SharedV2,
        "scope",
    )
    .unwrap();
    let next = project_cad_slice(
        &model,
        "house.ifc",
        1.2,
        3.,
        ProjectionProfile::Current,
        "scope",
    )
    .unwrap();
    let old = capture_view(&old).unwrap();
    let next = capture_view(&next).unwrap();
    let mut policy = ComparisonPolicy::unchanged_visible_v1();
    assert_eq!(
        compare_views(&old, &next, &policy).unwrap_err().code,
        ComparisonErrorCode::UnsupportedSemantics
    );
    policy.allowed_generation_pairs.push(GenerationPair {
        previous: old.context.generation.semantics.clone(),
        current: next.context.generation.semantics.clone(),
    });
    policy.allowed_generation_pairs.push(GenerationPair {
        previous: next.context.generation.semantics.clone(),
        current: next.context.generation.semantics.clone(),
    });
    // Current projects with its own visibility biases (2eb67d148), so a
    // SharedV2 view is a different projection configuration even with the
    // pair allowed: its strokes are not carried over.
    assert_eq!(
        compare_views(&old, &next, &policy).unwrap_err().code,
        ComparisonErrorCode::IncompatibleContext
    );
    assert_eq!(
        compare_views(&next, &next, &policy).unwrap().matches.len(),
        next.lines.len()
    );
}
