// CAD adapter for shared IFC floor-plan projection.
// Copyright 2026 Bjorn Fidder. LGPL-3.0-or-later.
use super::{PlanLine, PlanModel, CUT_LAYER, PROJECTION_LAYER};
use bim_drawing::{input::*, output::*};
use bim_drawing_ifc::{GeometrySelection, PlanPreparation};
use std::collections::{BTreeMap, HashMap};

fn fresh_result_id() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|e| format!("Result identity generation failed: {e}"))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

#[derive(Clone, Debug)]
#[cfg_attr(target_arch = "wasm32", derive(serde::Serialize, serde::Deserialize))]
pub(super) struct MaterializationEvidence {
    pub view: ProjectedView,
    pub diagnostics: Vec<Diagnostic>,
    pub segments: Vec<Vec<usize>>,
}
#[derive(Debug)]
#[cfg_attr(target_arch = "wasm32", derive(serde::Serialize, serde::Deserialize))]
pub(super) struct ProjectedLines {
    pub lines: Vec<PlanLine>,
    pub warnings: Vec<String>,
    pub evidence: Option<MaterializationEvidence>,
}

pub(super) fn drawing_lines_with_profile(
    model: &PlanModel,
    cut: f64,
    depth: f64,
    profile: ProjectionProfile,
) -> Result<ProjectedLines, String> {
    selected_lines_with_profile(
        model,
        cut,
        depth,
        if profile == ProjectionProfile::OcsLegacyV1 {
            GeometrySelection::All
        } else {
            GeometrySelection::DepthRange
        },
        profile,
        false,
    )
}
pub(super) fn drawing_lines_for_comparison(
    model: &PlanModel,
    cut: f64,
    depth: f64,
    profile: ProjectionProfile,
) -> Result<ProjectedLines, String> {
    selected_lines_with_profile(
        model,
        cut,
        depth,
        GeometrySelection::DepthRange,
        profile,
        true,
    )
}
#[cfg(test)]
fn drawing_lines(model: &PlanModel, cut: f64, depth: f64) -> Result<Vec<PlanLine>, String> {
    drawing_lines_with_profile(model, cut, depth, ProjectionProfile::SharedV2).map(|p| p.lines)
}
#[cfg(test)]
fn selected_lines(
    model: &PlanModel,
    cut: f64,
    depth: f64,
    selection: GeometrySelection,
) -> Result<Vec<PlanLine>, String> {
    selected_lines_with_profile(
        model,
        cut,
        depth,
        selection,
        ProjectionProfile::SharedV2,
        false,
    )
    .map(|p| p.lines)
}
fn selected_lines_with_profile(
    model: &PlanModel,
    cut: f64,
    depth: f64,
    selection: GeometrySelection,
    profile: ProjectionProfile,
    retain_comparison: bool,
) -> Result<ProjectedLines, String> {
    #[cfg(target_arch = "wasm32")]
    let prepared = model.prepared.local()?;
    #[cfg(not(target_arch = "wasm32"))]
    let prepared = &model.prepared;
    let plan = prepared.prepare_plan(&PlanPreparation {
            cut_elevation_metres: cut,
            depth_metres: depth,
            boundary_margin_metres: 1e-4,
            selection,
        })
        .map_err(|e| format!("{}: {}", e.code, e.message))?;
    project_prepared(model, &plan, profile, retain_comparison, model.anchor)
}

pub(super) fn project_prepared(
    model: &PlanModel,
    plan: &bim_drawing_ifc::PreparedPlan<'_>,
    profile: ProjectionProfile,
    retain_comparison: bool,
    origin: [f64; 3],
) -> Result<ProjectedLines, String> {
    let selection_report = plan.selection_report();
    log::info!(
        "IFC selection: {}/{} objects, {} triangles",
        selection_report.selected_objects,
        selection_report.total_objects,
        selection_report.selected_triangles
    );
    let options = projection_options(profile);
    let result_id = fresh_result_id()?;
    let report = plan
        .project_with_profile(
            profile,
            PersistentIdRef {
                scheme: "ocs.ifc.projection.result",
                value: &result_id,
            },
            None,
            &options,
        )
        .map_err(|e| {
            format!(
                "Shared projection failed: {}",
                e.diagnostics
                    .iter()
                    .map(|d| format!("{}: {}", d.code, d.message))
                    .collect::<Vec<_>>()
                    .join("; ")
            )
        })?;
    // Aggregate by code; never flood a drawing's diagnostic panel with per-edge reports.
    let mut summaries = BTreeMap::<&str, (usize, String)>::new();
    for d in &report.diagnostics {
        if d.severity == Severity::Info {
            continue;
        }
        let entry = summaries
            .entry(&d.code)
            .or_insert_with(|| (0, d.message.chars().take(500).collect()));
        entry.0 += 1;
    }
    let warnings: Vec<_> = summaries
        .into_iter()
        .map(|(code, (count, message))| format!("{code} ({count}): {message}"))
        .collect();
    for warning in &warnings {
        log::warn!("IFC projection: {warning}");
    }
    log::info!(
        "IFC projection: {} segments, semantic profile {}",
        report.view.segments.len(),
        report.view.generation.generator.semantics.revision
    );
    let mut lines: Vec<PlanLine> = vec![];
    let mut lookup = HashMap::new();
    let mut segment_bindings: Vec<Vec<usize>> = vec![];
    // Preserve OCS's CAD-level exact-endpoint cut precedence; no f32 output conversion.
    for role in [ProjectionRole::Cut, ProjectionRole::Projected] {
        for (segment_index, segment) in report
            .view
            .segments
            .iter()
            .enumerate()
            .filter(|(_, s)| s.role == role)
        {
            let [from, to] = segment.ends_metres;
            let key = |p: [f64; 2]| p.map(|v| (v * 1_000_000.).round() as i64);
            let ends = [key(from), key(to)];
            if ends[0] == ends[1] {
                continue;
            }
            let sources: Vec<_> = segment
                .contributors
                .iter()
                .map(|c| {
                    model.prepared.objects()[report.view.attributions[c.0].origin.object.0].step_id
                })
                .collect();
            if sources.is_empty() {
                return Err("A shared plan line has no IFC source".into());
            }
            let i = *lookup
                .entry((ends[0].min(ends[1]), ends[0].max(ends[1])))
                .or_insert(lines.len());
            if retain_comparison {
                if i == segment_bindings.len() {
                    segment_bindings.push(vec![]);
                }
                segment_bindings[i].push(segment_index);
            }
            if i == lines.len() {
                let mm = |p: [f64; 2]| [(p[0] + origin[0]) * 1000., (p[1] + origin[1]) * 1000., 0.];
                lines.push(PlanLine {
                    start: mm(from),
                    end: mm(to),
                    layer: if role == ProjectionRole::Cut {
                        CUT_LAYER
                    } else {
                        PROJECTION_LAYER
                    },
                    sources,
                });
            } else {
                lines[i].sources.extend(sources);
            }
        }
    }
    for l in &mut lines {
        l.sources.sort_unstable();
        l.sources.dedup();
    }
    if lines.is_empty() && !retain_comparison {
        return Err("No lines at this cut height or within the view depth.".into());
    }
    Ok(ProjectedLines {
        lines,
        warnings,
        evidence: retain_comparison.then(|| MaterializationEvidence {
            view: report.view,
            diagnostics: report.diagnostics,
            segments: segment_bindings,
        }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{entities, load_model_for_source, source};

    #[test]
    fn directory_paths_keep_basename_source_and_frame_keys() {
        let source = super::super::source_basename("C:/models/two-walls.ifc");
        let m = load_model_for_source(super::super::TWO_WALLS_FIXTURE, source).unwrap();
        let plan = m
            .prepared
            .prepare_plan(&PlanPreparation {
                cut_elevation_metres: 1.2,
                depth_metres: 3.,
                boundary_margin_metres: 1e-4,
                selection: GeometrySelection::DepthRange,
            })
            .unwrap();
        let output = plan
            .project(
                PersistentIdRef {
                    scheme: "test",
                    value: "path-test",
                },
                None,
                &projection_options(ProjectionProfile::SharedV2),
            )
            .unwrap();
        assert_eq!(output.view.sources[0].identity.value, "two-walls.ifc");
        assert_eq!(
            output.view.generation.scene_frame.coordinate_system.value,
            "two-walls.ifc"
        );
    }
    #[test]
    #[ignore = "explicit local IFC evaluation; no user model copied into source"]
    fn csg_warning_model_still_generates_cad() {
        let bytes = std::fs::read(
            std::env::var("BIM_DRAWING_SAMPLE_HOUSE_PATH").expect("explicit IFC path"),
        )
        .unwrap();
        let model = load_model_for_source(&bytes, "Ifc4_SampleHouse.ifc").unwrap();
        assert!(model
            .preparation_warnings
            .iter()
            .any(|w| w.contains("ifc.csg_fallback")));
        assert!(model
            .preparation_warnings
            .iter()
            .any(|w| w.contains("2327")));
        let cut = model.storeys[0].elevation + 1.2;
        let lines = entities(&model, "Ifc4_SampleHouse.ifc", cut, 1.5).unwrap();
        assert!(!lines.is_empty());
        assert!(lines.iter().any(|l| source::read(l.common())
            .unwrap()
            .elements
            .iter()
            .any(|e| e.step_id == 2327)));
        println!(
            "SampleHouse: {} CAD lines with visible preparation warnings",
            lines.len()
        );
    }
    fn assert_covered(expected: &[PlanLine], actual: &[PlanLine]) {
        for line in expected {
            let a = line.start;
            let b = line.end;
            let len = (b[0] - a[0]).hypot(b[1] - a[1]);
            let dir = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
            let mut intervals: Vec<_> = actual
                .iter()
                .filter(|o| o.layer == line.layer && o.sources == line.sources)
                .filter_map(|o| {
                    let points = [o.start, o.end];
                    if points
                        .iter()
                        .any(|p| ((p[0] - a[0]) * dir[1] - (p[1] - a[1]) * dir[0]).abs() > 0.1)
                    {
                        return None;
                    }
                    let t = points.map(|p| (p[0] - a[0]) * dir[0] + (p[1] - a[1]) * dir[1]);
                    Some((t[0].min(t[1]), t[0].max(t[1])))
                })
                .collect();
            intervals.sort_by(|x, y| x.0.total_cmp(&y.0));
            let mut covered: f64 = 0.;
            for (lo, hi) in intervals {
                if lo > covered + 0.1 {
                    break;
                }
                covered = covered.max(hi);
            }
            assert!(covered >= len - 0.1, "Missing {:?}: {covered}/{len}", line);
        }
    }

    #[test]
    fn shared_prepared_matches_frozen_before_loader_and_filtered_output() {
        let baseline: serde_json::Value = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/ifc-xref/shared-before-loader.json"
        )))
        .unwrap();
        let cases = baseline["cases"].as_array().unwrap();
        assert_eq!(cases.len(), 9);
        for case in cases {
            let file = case["file"].as_str().unwrap();
            let bytes = std::fs::read(
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../tests/fixtures/ifc-xref")
                    .join(file),
            )
            .unwrap();
            let model = load_model_for_source(&bytes, file).unwrap();
            assert!(
                model.preparation_warnings.is_empty(),
                "clean fixture should not display warnings: {file}"
            );
            let cut = case["cut_metres"].as_f64().unwrap();
            let depth = case["depth_metres"].as_f64().unwrap();
            let before: Vec<_> = case["lines"]
                .as_array()
                .unwrap()
                .iter()
                .map(|l| PlanLine {
                    start: serde_json::from_value(l["ends_mm"][0].clone()).unwrap(),
                    end: serde_json::from_value(l["ends_mm"][1].clone()).unwrap(),
                    layer: match l["layer"].as_str().unwrap() {
                        "IFC-CUT" => CUT_LAYER,
                        "IFC-PROJECTION" => PROJECTION_LAYER,
                        _ => panic!("unknown layer"),
                    },
                    sources: serde_json::from_value(l["step_ids"].clone()).unwrap(),
                })
                .collect();
            let all = selected_lines(&model, cut, depth, GeometrySelection::All).unwrap();
            let filtered = drawing_lines(&model, cut, depth).unwrap();
            for output in [&all, &filtered] {
                assert_covered(&before, output);
                assert_covered(output, &before);
            }
            let cad = entities(&model, file, cut, depth).unwrap();
            assert!(!cad.is_empty());
            for entity in cad {
                let metadata = source::read(entity.common()).unwrap();
                assert!(!metadata.elements.is_empty());
                assert!(metadata
                    .elements
                    .iter()
                    .all(|e| model.sources.contains_key(&e.step_id)));
            }
        }
    }
    #[test]
    fn shared_prepared_reuses_model_and_new_result_ids() {
        let model = load_model_for_source(super::super::TWO_WALLS_FIXTURE, "walls.ifc").unwrap();
        assert!(!drawing_lines(&model, 0.8, 3.).unwrap().is_empty());
        assert!(!drawing_lines(&model, 2.4, 3.).unwrap().is_empty());
        assert_ne!(fresh_result_id().unwrap(), fresh_result_id().unwrap());
        assert!(drawing_lines(&model, 1.2, 0.).is_err());
    }
    #[test]
    fn shared_missing_globalid_keeps_step_xdata() {
        let text = std::str::from_utf8(super::super::TWO_WALLS_FIXTURE)
            .unwrap()
            .replace("'0000000000000000000006'", "$");
        let model = load_model_for_source(text.as_bytes(), "local.ifc").unwrap();
        let lines = entities(&model, "local.ifc", 1.2, 3.).unwrap();
        assert!(lines.iter().any(|e| source::read(e.common())
            .unwrap()
            .elements
            .iter()
            .any(|o| o.step_id == 40 && o.global_id.is_empty())));
    }
}

pub(super) fn projection_options(profile: ProjectionProfile) -> ProjectionOptions {
    let (absolute_bias_metres, pixel_bias) = match profile {
        ProjectionProfile::Current => (0.001, 0.),
        _ => (0.02, 4.),
    };
    ProjectionOptions {
        identity_policy: IdentityPolicy::AllowSnapshotLocalObjects,
        tolerances: GeometryTolerances {
            edge_snap_metres: 1e-4,
            min_segment_metres: 1e-4,
            crease_angle_radians: 20f64.to_radians(),
        },
        visibility: DepthRasterOptions {
            long_side_pixels: 2048,
            min_pixel_metres: 1e-4,
            absolute_bias_metres,
            pixel_bias,
        },
    }
}

/// Where the upright plane through `origin` (local metres, on the ground)
/// along `right` cuts the model: each cut segment's two ends as (distance
/// along `right` from `origin`, height in the IFC's own frame, the anchor's
/// height added), in metres, with the STEP ids of the objects it belongs
/// to. Only the cut, none of what lies beyond. For Quick Profile.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn upright_cut(
    model: &PlanModel,
    origin: [f64; 2],
    right: [f64; 2],
) -> Result<Vec<([[f64; 2]; 2], Vec<u32>)>, String> {
    let frame = ViewFrame::vertical([origin[0], origin[1], 0.], right)
        .ok_or_else(|| "Invalid section line".to_string())?;
    // A shallow slab: the cut is on its front face, and little lies within
    // it to project.
    let plan = model
        .prepared
        .prepare_vertical(frame, 1e-3, true)
        .map_err(|e| format!("{}: {}", e.code, e.message))?;
    let profile = ProjectionProfile::Current;
    let result_id = fresh_result_id()?;
    let report = plan
        .project_with_profile(
            profile,
            PersistentIdRef {
                scheme: "ocs.ifc.projection.result",
                value: &result_id,
            },
            None,
            &projection_options(profile),
        )
        .map_err(|e| {
            e.diagnostics
                .iter()
                .map(|d| format!("{}: {}", d.code, d.message))
                .collect::<Vec<_>>()
                .join("; ")
        })?;
    let lift = model.anchor[2];
    Ok(report
        .view
        .segments
        .iter()
        .filter(|s| s.role == ProjectionRole::Cut)
        .map(|s| {
            let ends = s.ends_metres.map(|[x, y]| [x, y + lift]);
            let sources = s
                .contributors
                .iter()
                .map(|c| model.prepared.objects()[report.view.attributions[c.0].origin.object.0].step_id)
                .collect();
            (ends, sources)
        })
        .collect())
}
