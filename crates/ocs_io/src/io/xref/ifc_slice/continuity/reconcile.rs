//! Pure staging of source handles. Does not mutate a host, session, or CAD line.
// SPDX-License-Identifier: GPL-3.0-or-later
use super::wire::{self, SavedIfcXrefSnapshotV1};
use bim_drawing::{compare::*, output::*};
use document::Handle;
use std::{borrow::Cow, collections::BTreeSet};

// Legacy kinds 1 and 2 start at 2^52 and 2*2^52. Tracked IDs use the
// disjoint upper half of kind 0, staying exactly representable in JS numbers.
const FIRST_TRACKED: u64 = 1 << 51;
const END_TRACKED: u64 = 1 << 52;

#[derive(Clone, Debug)]
pub struct StagedLines {
    pub reuse_refusal: Option<String>,
    pub packet: SavedIfcXrefSnapshotV1,
    /// Indices in the ORIGINAL current output whose CAD endpoints must swap.
    pub reverse_current: BTreeSet<usize>,
    pub report: FeatureCorrespondenceReport,
}

pub(super) fn policy() -> ComparisonPolicy {
    let mut policy = ComparisonPolicy::unchanged_visible_v1();
    let sem = |revision: &str| RevisionedId {
        identity: PersistentId {
            scheme: "bim-drawing".into(),
            value: "downward-plan".into(),
        },
        revision: revision.into(),
    };
    // These are the explicitly qualified OCS consumer pairs; no wildcard.
    for (a, b) in [("2", "3"), ("3", "3"), ("2", "4"), ("3", "4"), ("4", "4")] {
        policy.allowed_generation_pairs.push(GenerationPair {
            previous: sem(a),
            current: sem(b),
        });
    }
    policy
}

/// `occupied` names non-stroke objects in the generated SOURCE document, not
/// host-copy handles. Callers must also bind/validate the actual materialization.
pub fn stage_lines(
    previous: &SavedIfcXrefSnapshotV1,
    current: ComparisonView,
    digest: &str,
    occupied: &BTreeSet<u64>,
) -> Result<StagedLines, String> {
    stage_feature_lines(previous, current, None, digest, occupied)
}

fn stage_feature_lines(
    previous: &SavedIfcXrefSnapshotV1,
    mut current: ComparisonView,
    features: Option<FeatureEvidenceSet>,
    digest: &str,
    occupied: &BTreeSet<u64>,
) -> Result<StagedLines, String> {
    // A corrupt saved packet is never treated as an empty/new baseline.
    wire::validate(previous)?;
    let policy = policy();
    // Structural and evidence validity remain mandatory even when this pair
    // cannot be compared. A valid changed view may regenerate with fresh keys;
    // corrupt source bindings must never take that fallback.
    validate_snapshot(&current).map_err(|e| e.to_string())?;
    for (view, evidence) in [
        (&previous.view, previous.features.as_ref()),
        (&current, features.as_ref()),
    ] {
        if let Some(evidence) = evidence {
            validate_feature_evidence(view, evidence).map_err(|e| e.to_string())?;
        }
    }
    // The visibility tolerance changes which strokes are emitted. Keep comparing
    // independently qualified strokes under the existing endpoint and provenance
    // checks when the only option change is this known OCS default transition.
    let comparison_baseline = visibility_bias_baseline(&previous.view, &current);
    let old_lines = line_comparison_view(comparison_baseline.as_ref().unwrap_or(&previous.view));
    let new_lines = line_comparison_view(&current);
    let comparison = compare_feature_views(
        &old_lines,
        &new_lines,
        previous.features.as_ref(),
        features.as_ref(),
        &policy,
    );
    let (mut report, reuse_refusal) = match comparison {
        Ok(report) => (report, None),
        Err(error)
            if matches!(
                error.code,
                ComparisonErrorCode::IncompatibleContext
                    | ComparisonErrorCode::UnsupportedSemantics
            ) =>
        {
            let unmatched = |view: &ComparisonView| {
                (0..view.lines.len())
                    .map(|i| UnmatchedLine {
                        line: ComparisonLineIndex(i),
                        reason: UnmatchedReason::Ineligible(IneligibilityReason::UncertainSupport),
                    })
                    .collect()
            };
            (
                FeatureCorrespondenceReport {
                    previous_result_id: previous.view.result_id.clone(),
                    current_result_id: current.result_id.clone(),
                    policy: RevisionedId {
                        identity: PersistentId {
                            scheme: "ocs.ifc.comparison".into(),
                            value: "fresh-regeneration".into(),
                        },
                        revision: "1".into(),
                    },
                    matches: vec![],
                    previous_unmatched: unmatched(&previous.view),
                    current_unmatched: unmatched(&current),
                    candidate_pairs: 0,
                },
                Some(error.to_string()),
            )
        }
        Err(error) => return Err(error.to_string()),
    };
    if reuse_refusal.is_none() {
        if let Some(matches) = unchanged_partial_matches(previous, &current, digest) {
            report.matches = matches;
            report.previous_unmatched.clear();
            report.current_unmatched.clear();
        }
    }
    let mut handles = vec![None; current.lines.len()];
    let mut reverse_current = BTreeSet::new();
    for matched in &report.matches {
        let handle = previous.source_handles[matched.previous.0];
        if occupied.contains(&handle.value()) {
            return Err("Reused IFC handle collides with a source object".into());
        }
        handles[matched.current.0] = Some(handle);
        if matched.orientation == EndpointOrientation::Reversed {
            current.lines[matched.current.0].ends_metres.swap(0, 1);
            reverse_current.insert(matched.current.0);
        }
    }
    let mut issued = previous.issued_handles.clone();
    // Monotonic within the reserved range, including tombstones. An exhausted
    // range fails atomically instead of recycling a retired source handle.
    let mut next = issued
        .range(FIRST_TRACKED..END_TRACKED)
        .next_back()
        .map_or(FIRST_TRACKED, |h| h + 1);
    let mut assigned = Vec::with_capacity(handles.len());
    for existing in handles {
        let handle = if let Some(h) = existing {
            h
        } else {
            fresh_handle(&mut next, &mut issued, occupied)?
        };
        assigned.push(handle);
    }
    let packet = SavedIfcXrefSnapshotV1 {
        diagnostics: None,
        features,
        schema: if current.snapshot_contract_version == 2 {
            4
        } else {
            2
        },
        token: previous.token.clone(),
        view: current,
        source_handles: assigned,
        issued_handles: issued,
        source_digest: digest.into(),
        policy: report.policy.clone(),
    };
    wire::validate(&packet)?;
    Ok(StagedLines {
        reuse_refusal,
        packet,
        reverse_current,
        report,
    })
}

/// V4 marks the whole result partial when one or more objects have incomplete
/// silhouette coverage. The capture records these objects and ineligible lines.
/// Compare the locally qualified lines using the usual coverage, provenance and
/// endpoint checks. Keep the actual quality on the saved snapshot.
fn line_comparison_view(view: &ComparisonView) -> Cow<'_, ComparisonView> {
    let semantics = &view.context.generation.semantics;
    if view.completion != Completion::Partial
        || view.preparation != PreparationQualification::Qualified
        || semantics.identity.scheme != "bim-drawing"
        || semantics.identity.value != "downward-plan"
        || semantics.revision != "4"
        || !view
            .objects
            .iter()
            .any(|o| o.projection == WorkStatus::Incomplete)
    {
        return Cow::Borrowed(view);
    }
    let mut scoped = view.clone();
    scoped.completion = Completion::Complete;
    for object in &mut scoped.objects {
        if object.projection == WorkStatus::Incomplete {
            object.eligibility =
                LineEligibility::Ineligible(IneligibilityReason::IncompleteCoverage);
        }
    }
    Cow::Owned(scoped)
}

pub(super) fn visibility_bias_baseline(
    previous: &ComparisonView,
    current: &ComparisonView,
) -> Option<ComparisonView> {
    let stamp = |absolute: f64, pixel: f64| {
        format!(
            "|absolute_bias={:016x}|pixel_bias={:016x}",
            absolute.to_bits(),
            pixel.to_bits()
        )
    };
    let before = previous
        .context
        .projection_configuration
        .strip_suffix(&stamp(0.02, 4.))?;
    let after = current
        .context
        .projection_configuration
        .strip_suffix(&stamp(0.001, 0.))?;
    if before != after || current.context.generation.semantics.revision != "4" {
        return None;
    }
    let mut baseline = previous.clone();
    baseline.context.projection_configuration = current.context.projection_configuration.clone();
    Some(baseline)
}

/// Reopening an accepted partial result may reconstruct its existing strokes
/// from the identical IFC. Any change in settings, shape or contributors still
/// needs an explicit reload and never inherits an unproven key.
fn unchanged_partial_matches(
    previous: &SavedIfcXrefSnapshotV1,
    current: &ComparisonView,
    digest: &str,
) -> Option<Vec<FeatureLineMatch>> {
    let old = &previous.view;
    if old.completion != Completion::Partial
        || current.completion != Completion::Partial
        || old.preparation != current.preparation
        || old.context.generation.semantics.identity
            != current.context.generation.semantics.identity
        || old.context.generation.semantics.revision
            != current.context.generation.semantics.revision
        || old.context.generation.output_contract_version
            != current.context.generation.output_contract_version
        || old.context.projection_configuration != current.context.projection_configuration
        || old.context.recipe != current.context.recipe
        || previous.source_digest != digest
        || old.lines.len() != current.lines.len()
    {
        return None;
    }
    old.lines
        .iter()
        .zip(&current.lines)
        .enumerate()
        .map(|(i, (a, b))| {
            if a.role != b.role
                || a.presentation != b.presentation
                || a.contributors != b.contributors
                || a.eligibility != b.eligibility
            {
                return None;
            }
            let orientation = if a.ends_metres == b.ends_metres {
                EndpointOrientation::Preserved
            } else if a.ends_metres == [b.ends_metres[1], b.ends_metres[0]] {
                EndpointOrientation::Reversed
            } else {
                return None;
            };
            Some(FeatureLineMatch {
                kind: FeatureMatchKind::Unchanged,
                previous: ComparisonLineIndex(i),
                current: ComparisonLineIndex(i),
                orientation,
                endpoint_errors_metres: [0.; 2],
                presentation_changed: false,
            })
        })
        .collect()
}

#[derive(Clone, Debug)]
pub struct StagedReload {
    pub reuse_refusal: Option<String>,
    pub packet: SavedIfcXrefSnapshotV1,
    pub cad: ocs_ifc::CadPlan,
    pub report: FeatureCorrespondenceReport,
}

/// Bind handle/orientation decisions to the validated FINAL CAD strokes, not
/// to raw projection segments or a caller-supplied approximate geometry list.
pub fn stage_reload(
    previous: &SavedIfcXrefSnapshotV1,
    slice: &ocs_ifc::comparison::ProjectedCadSlice,
    digest: &str,
    occupied: &BTreeSet<u64>,
) -> Result<StagedReload, String> {
    let (view, features) = slice.capture_pair().map_err(|e| e.to_string())?;
    let staged = stage_feature_lines(previous, view, Some(features), digest, occupied)?;
    let cad = bind_cad(slice, &staged.packet, &staged.reverse_current)?;
    Ok(StagedReload {
        reuse_refusal: staged.reuse_refusal,
        packet: staged.packet,
        cad,
        report: staged.report,
    })
}

fn bind_cad(
    slice: &ocs_ifc::comparison::ProjectedCadSlice,
    packet: &SavedIfcXrefSnapshotV1,
    reverse: &BTreeSet<usize>,
) -> Result<ocs_ifc::CadPlan, String> {
    bind_lines(slice.cad.clone(), packet, reverse)
}

pub(super) fn bind_lines(
    mut cad: ocs_ifc::CadPlan,
    packet: &SavedIfcXrefSnapshotV1,
    reverse: &BTreeSet<usize>,
) -> Result<ocs_ifc::CadPlan, String> {
    if cad.entities.len() != packet.source_handles.len() {
        return Err("Saved IFC line count differs from CAD".into());
    }
    for (i, entity) in cad.entities.iter_mut().enumerate() {
        let document::EntityType::Line(line) = entity else {
            return Err("IFC comparison materialization is not a line".into());
        };
        if reverse.contains(&i) {
            std::mem::swap(&mut line.start, &mut line.end);
        }
        let key = packet.source_handles[i];
        line.common.handle = key;
        let mut data = line
            .common
            .extended_data
            .get_record(ocs_ifc::source::APPLICATION)
            .ok_or("IFC materialization source is missing")?
            .clone();
        if data.values.iter().any(
            |v| matches!(v,document::xdata::XDataValue::String(s) if s.starts_with("xref-key=")),
        ) {
            return Err("IFC materialization already has a source-key override".into());
        }
        data.add_value(document::xdata::XDataValue::String(format!(
            "xref-key={:X}",
            key.value()
        )));
        line.common.extended_data.upsert_record(data);
        let points = [
            [line.start.x / 1000., line.start.y / 1000.],
            [line.end.x / 1000., line.end.y / 1000.],
        ];
        if points != packet.view.lines[i].ends_metres || line.start.z != 0. || line.end.z != 0. {
            return Err("Staged IFC snapshot does not match the final CAD stroke".into());
        }
    }
    Ok(cad)
}

#[derive(Clone, Debug)]
pub struct StagedInitial {
    pub packet: SavedIfcXrefSnapshotV1,
    pub cad: ocs_ifc::CadPlan,
}

/// A new view has no historical correspondence to certify. Preserve its
/// actual qualification (including preparation warnings) in the first packet;
/// do not forge a qualified empty comparison to make initialization succeed.
pub fn initial_packet(
    view: ComparisonView,
    digest: &str,
    token: &str,
    occupied: &BTreeSet<u64>,
) -> Result<SavedIfcXrefSnapshotV1, String> {
    validate_snapshot(&view).map_err(|e| e.to_string())?;
    let mut issued = BTreeSet::new();
    let mut next = FIRST_TRACKED;
    let source_handles = (0..view.lines.len())
        .map(|_| fresh_handle(&mut next, &mut issued, occupied))
        .collect::<Result<Vec<_>, _>>()?;
    let packet = SavedIfcXrefSnapshotV1 {
        diagnostics: None,
        features: None,
        schema: if view.snapshot_contract_version == 2 {
            4
        } else {
            1
        },
        token: token.into(),
        view,
        source_handles,
        issued_handles: issued,
        source_digest: digest.into(),
        policy: policy().identity,
    };
    wire::validate(&packet)?;
    Ok(packet)
}

pub fn stage_initial(
    slice: &ocs_ifc::comparison::ProjectedCadSlice,
    digest: &str,
    token: &str,
    occupied: &BTreeSet<u64>,
) -> Result<StagedInitial, String> {
    let (view, features) = slice.capture_pair().map_err(|e| e.to_string())?;
    let mut packet = initial_packet(view, digest, token, occupied)?;
    packet.features = Some(features);
    if packet.schema < 2 {
        packet.schema = 2;
    }
    wire::validate(&packet)?;
    let cad = bind_cad(slice, &packet, &BTreeSet::new())?;
    Ok(StagedInitial { packet, cad })
}

fn fresh_handle(
    next: &mut u64,
    issued: &mut BTreeSet<u64>,
    occupied: &BTreeSet<u64>,
) -> Result<Handle, String> {
    while *next < END_TRACKED && (occupied.contains(next) || issued.contains(next)) {
        *next += 1;
    }
    if *next >= END_TRACKED {
        return Err("IFC tracked source-handle namespace exhausted".into());
    }
    let h = Handle::new(*next);
    issued.insert(*next);
    *next += 1;
    Ok(h)
}
