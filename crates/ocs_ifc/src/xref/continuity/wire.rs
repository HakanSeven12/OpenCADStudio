//! Versioned, format-neutral snapshot payload. No host session/global state.
// SPDX-License-Identifier: GPL-3.0-or-later
use bim_drawing::{compare::*, input::*, output::*};
use document::Handle;
mod lines;
use serde_json::{json, Value};
use std::collections::BTreeSet;

pub const MAX_PACKET_BYTES: usize = 64 * 1024 * 1024;

/// Bounded diagnostics of the ACCEPTED generation, independent of future reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedDiagnostics {
    pub messages: Vec<String>,
    pub geometry_warning: bool,
    pub unlocalized: bool,
    pub affected_step_ids: BTreeSet<u32>,
    pub truncated: bool,
}
impl SavedDiagnostics {
    pub fn bounded(
        messages: impl IntoIterator<Item = String>,
        geometry_warning: bool,
        unlocalized: bool,
        steps: impl IntoIterator<Item = u32>,
    ) -> Self {
        let mut result = Self {
            messages: vec![],
            geometry_warning,
            unlocalized,
            affected_step_ids: BTreeSet::new(),
            truncated: false,
        };
        for message in messages {
            if result.messages.len() == 32 {
                result.truncated = true;
                break;
            }
            let shortened: String = message.chars().take(2048).collect();
            result.truncated |= shortened.len() != message.len();
            result.messages.push(shortened);
        }
        for id in steps {
            if result.affected_step_ids.len() == 256 {
                result.truncated = true;
                break;
            }
            result.affected_step_ids.insert(id);
        }
        result
    }
}
fn jdiagnostics(d: &SavedDiagnostics) -> Value {
    json!({"messages":d.messages,"geometry_warning":d.geometry_warning,"unlocalized":d.unlocalized,
        "affected_step_ids":d.affected_step_ids,"truncated":d.truncated})
}
fn diagnostics(v: &Value) -> Result<SavedDiagnostics, String> {
    fields(
        v,
        &[
            "messages",
            "geometry_warning",
            "unlocalized",
            "affected_step_ids",
            "truncated",
        ],
    )?;
    let steps: Vec<_> = array(get(v, "affected_step_ids")?)?
        .iter()
        .map(number)
        .collect::<Result<_, _>>()?;
    let ids: BTreeSet<_> = steps.iter().copied().collect();
    if ids.len() != steps.len() {
        return Err("Duplicate accepted diagnostic object".into());
    }
    Ok(SavedDiagnostics {
        messages: array(get(v, "messages")?)?
            .iter()
            .map(string)
            .collect::<Result<_, _>>()?,
        geometry_warning: get(v, "geometry_warning")?
            .as_bool()
            .ok_or("Invalid geometry warning flag")?,
        unlocalized: get(v, "unlocalized")?
            .as_bool()
            .ok_or("Invalid diagnostic scope flag")?,
        affected_step_ids: ids,
        truncated: get(v, "truncated")?
            .as_bool()
            .ok_or("Invalid diagnostic truncation flag")?,
    })
}

#[derive(Clone, Debug)]
pub struct SavedIfcXrefSnapshotV1 {
    pub diagnostics: Option<SavedDiagnostics>,
    pub schema: u32,
    pub features: Option<FeatureEvidenceSet>,
    pub token: String,
    pub view: ComparisonView,
    pub source_handles: Vec<Handle>,
    pub issued_handles: BTreeSet<u64>,
    pub source_digest: String,
    pub policy: RevisionedId,
}

fn fields(v: &Value, names: &[&str]) -> Result<(), String> {
    let m = v.as_object().ok_or("Expected a snapshot object")?;
    if m.len() != names.len() || names.iter().any(|k| !m.contains_key(*k)) {
        return Err("Missing or unknown critical snapshot field".into());
    }
    Ok(())
}
fn get<'a>(v: &'a Value, k: &str) -> Result<&'a Value, String> {
    v.get(k)
        .ok_or_else(|| format!("Missing snapshot field {k}"))
}
fn string(v: &Value) -> Result<String, String> {
    v.as_str()
        .map(str::to_owned)
        .ok_or("Expected a snapshot string".into())
}
fn array(v: &Value) -> Result<&Vec<Value>, String> {
    v.as_array().ok_or("Expected a snapshot array".into())
}
fn number(v: &Value) -> Result<u32, String> {
    u32::try_from(v.as_u64().ok_or("Expected an unsigned snapshot version")?)
        .map_err(|_| "Snapshot integer overflow".into())
}
fn option<T>(v: &Value, f: impl FnOnce(&Value) -> Result<T, String>) -> Result<Option<T>, String> {
    if v.is_null() {
        Ok(None)
    } else {
        f(v).map(Some)
    }
}
fn jid(p: &PersistentId) -> Value {
    json!({"scheme":p.scheme,"value":p.value})
}
fn pid(v: &Value) -> Result<PersistentId, String> {
    fields(v, &["scheme", "value"])?;
    Ok(PersistentId {
        scheme: string(get(v, "scheme")?)?,
        value: string(get(v, "value")?)?,
    })
}
fn jrevision(p: &RevisionedId) -> Value {
    json!({"identity":jid(&p.identity),"revision":p.revision})
}
fn revision(v: &Value) -> Result<RevisionedId, String> {
    fields(v, &["identity", "revision"])?;
    Ok(RevisionedId {
        identity: pid(get(v, "identity")?)?,
        revision: string(get(v, "revision")?)?,
    })
}
fn jidentity(p: &Identity) -> Value {
    match p {
        Identity::Persistent(p) => json!({"persistent":jid(p)}),
        Identity::SnapshotLocal(p) => json!({"local":p}),
    }
}
fn identity(v: &Value) -> Result<Identity, String> {
    if v.get("persistent").is_some() {
        fields(v, &["persistent"])?;
        Ok(Identity::Persistent(pid(get(v, "persistent")?)?))
    } else {
        fields(v, &["local"])?;
        Ok(Identity::SnapshotLocal(string(get(v, "local")?)?))
    }
}
fn jkey(p: &ObjectKey) -> Value {
    json!({"source":jid(&p.source),"identity":jidentity(&p.identity)})
}
fn key(v: &Value) -> Result<ObjectKey, String> {
    fields(v, &["source", "identity"])?;
    Ok(ObjectKey {
        source: pid(get(v, "source")?)?,
        identity: identity(get(v, "identity")?)?,
    })
}
fn jstamp(p: &PolicyStamp) -> Value {
    json!({"identity":jid(&p.identity),"revision":p.revision,"configuration":p.configuration})
}
fn stamp(v: &Value) -> Result<PolicyStamp, String> {
    fields(v, &["identity", "revision", "configuration"])?;
    Ok(PolicyStamp {
        identity: pid(get(v, "identity")?)?,
        revision: string(get(v, "revision")?)?,
        configuration: string(get(v, "configuration")?)?,
    })
}
fn jwork(p: WorkStatus) -> &'static str {
    match p {
        WorkStatus::Complete => "complete",
        WorkStatus::Incomplete => "incomplete",
        WorkStatus::NotRequested => "not-requested",
    }
}
fn work(v: &Value) -> Result<WorkStatus, String> {
    match v.as_str() {
        Some("complete") => Ok(WorkStatus::Complete),
        Some("incomplete") => Ok(WorkStatus::Incomplete),
        Some("not-requested") => Ok(WorkStatus::NotRequested),
        _ => Err("Unknown snapshot coverage state".into()),
    }
}
fn jeligibility(p: &LineEligibility) -> Value {
    match p {
        LineEligibility::Eligible => Value::Null,
        LineEligibility::Ineligible(p) => json!(match p {
            IneligibilityReason::SnapshotLocalIdentity => "local",
            IneligibilityReason::AmbiguousIdentity => "ambiguous",
            IneligibilityReason::PreparationFailure => "preparation",
            IneligibilityReason::IncompleteCoverage => "incomplete",
            IneligibilityReason::UnqualifiedMaterialization => "materialization",
            IneligibilityReason::UncertainSupport => "support",
            IneligibilityReason::IndistinguishableEndpoints => "short",
        }),
    }
}
fn eligibility(v: &Value) -> Result<LineEligibility, String> {
    if v.is_null() {
        return Ok(LineEligibility::Eligible);
    }
    let reason = match v.as_str() {
        Some("local") => IneligibilityReason::SnapshotLocalIdentity,
        Some("ambiguous") => IneligibilityReason::AmbiguousIdentity,
        Some("preparation") => IneligibilityReason::PreparationFailure,
        Some("incomplete") => IneligibilityReason::IncompleteCoverage,
        Some("materialization") => IneligibilityReason::UnqualifiedMaterialization,
        Some("support") => IneligibilityReason::UncertainSupport,
        Some("short") => IneligibilityReason::IndistinguishableEndpoints,
        _ => return Err("Unknown snapshot eligibility".into()),
    };
    Ok(LineEligibility::Ineligible(reason))
}
fn jkind(k: DerivationKind) -> &'static str {
    match k {
        DerivationKind::CutIntersection => "cut",
        DerivationKind::BoundaryEdge => "boundary",
        DerivationKind::CreaseEdge => "crease",
        DerivationKind::SilhouetteEdge => "silhouette",
        DerivationKind::LegacyFeatureEdge => "legacy",
    }
}
fn kind(v: &Value) -> Result<DerivationKind, String> {
    match v.as_str() {
        Some("cut") => Ok(DerivationKind::CutIntersection),
        Some("boundary") => Ok(DerivationKind::BoundaryEdge),
        Some("crease") => Ok(DerivationKind::CreaseEdge),
        Some("silhouette") => Ok(DerivationKind::SilhouetteEdge),
        Some("legacy") => Ok(DerivationKind::LegacyFeatureEdge),
        _ => Err("Unknown snapshot derivation kind".into()),
    }
}
fn presentation(v: &Value) -> Result<Presentation, String> {
    fields(v, &["tone", "style"])?;
    Ok(Presentation {
        tone: match get(v, "tone")?.as_str() {
            Some("normal") => Tone::Normal,
            Some("faint") => Tone::Faint,
            _ => return Err("Unknown snapshot tone".into()),
        },
        style: option(get(v, "style")?, string)?,
    })
}
fn contributor(v: &Value) -> Result<ComparisonContributor, String> {
    fields(v, &["object", "part", "material", "kind", "presentation"])?;
    Ok(ComparisonContributor {
        object: key(get(v, "object")?)?,
        part: option(get(v, "part")?, identity)?,
        material: option(get(v, "material")?, |m| {
            fields(m, &["source", "identity"])?;
            Ok(ScopedIdentity {
                source: pid(get(m, "source")?)?,
                identity: identity(get(m, "identity")?)?,
            })
        })?,
        kind: kind(get(v, "kind")?)?,
        presentation: presentation(get(v, "presentation")?)?,
    })
}
fn line(v: &Value) -> Result<ComparisonLine, String> {
    fields(
        v,
        &[
            "ends",
            "role",
            "contributors",
            "presentation",
            "eligibility",
        ],
    )?;
    Ok(ComparisonLine {
        ends_metres: serde_json::from_value(get(v, "ends")?.clone()).map_err(|e| e.to_string())?,
        role: match get(v, "role")?.as_str() {
            Some("cut") => ProjectionRole::Cut,
            Some("projected") => ProjectionRole::Projected,
            _ => return Err("Unknown snapshot line role".into()),
        },
        contributors: array(get(v, "contributors")?)?
            .iter()
            .map(contributor)
            .collect::<Result<_, _>>()?,
        presentation: presentation(get(v, "presentation")?)?,
        eligibility: eligibility(get(v, "eligibility")?)?,
    })
}
fn jcontext(c: &ComparisonContext) -> Value {
    json!({
        "coordinate_system":jid(&c.coordinate_system),"view":{"origin":c.view.frame.origin_metres,"right":c.view.frame.right,"up":c.view.frame.up,"forward":c.view.frame.forward,"depth":c.view.depth_metres,"crop":c.view.crop.as_ref().map(|r|json!({"min":r.min_metres,"max":r.max_metres}))},
        "preparation":jstamp(&c.preparation),"selection":jstamp(&c.selection),"materialization":jstamp(&c.materialization),"recipe":jstamp(&c.recipe),"projection_configuration":c.projection_configuration,
        "generation":{"implementation":jrevision(&c.generation.implementation),"semantics":jrevision(&c.generation.semantics),"output_contract_version":c.generation.output_contract_version},"scene_revision":c.scene_revision,"preparation_revision":c.preparation_revision
    })
}
fn context(v: &Value) -> Result<ComparisonContext, String> {
    fields(
        v,
        &[
            "coordinate_system",
            "view",
            "preparation",
            "selection",
            "materialization",
            "recipe",
            "projection_configuration",
            "generation",
            "scene_revision",
            "preparation_revision",
        ],
    )?;
    let w = get(v, "view")?;
    fields(w, &["origin", "right", "up", "forward", "depth", "crop"])?;
    let vector = |k| serde_json::from_value(get(w, k)?.clone()).map_err(|e| e.to_string());
    let crop = option(get(w, "crop")?, |r| {
        fields(r, &["min", "max"])?;
        Ok(Rect2 {
            min_metres: serde_json::from_value(get(r, "min")?.clone())
                .map_err(|e| e.to_string())?,
            max_metres: serde_json::from_value(get(r, "max")?.clone())
                .map_err(|e| e.to_string())?,
        })
    })?;
    let g = get(v, "generation")?;
    fields(
        g,
        &["implementation", "semantics", "output_contract_version"],
    )?;
    Ok(ComparisonContext {
        coordinate_system: pid(get(v, "coordinate_system")?)?,
        view: OrthographicView {
            frame: ViewFrame {
                origin_metres: vector("origin")?,
                right: vector("right")?,
                up: vector("up")?,
                forward: vector("forward")?,
            },
            depth_metres: get(w, "depth")?.as_f64().ok_or("Invalid snapshot depth")?,
            crop,
        },
        preparation: stamp(get(v, "preparation")?)?,
        selection: stamp(get(v, "selection")?)?,
        materialization: stamp(get(v, "materialization")?)?,
        recipe: stamp(get(v, "recipe")?)?,
        projection_configuration: string(get(v, "projection_configuration")?)?,
        generation: GeneratorStamp {
            implementation: revision(get(g, "implementation")?)?,
            semantics: revision(get(g, "semantics")?)?,
            output_contract_version: number(get(g, "output_contract_version")?)?,
        },
        scene_revision: string(get(v, "scene_revision")?)?,
        preparation_revision: string(get(v, "preparation_revision")?)?,
    })
}
fn jview(v: &ComparisonView) -> Value {
    json!({"snapshot_contract_version":v.snapshot_contract_version,"result_id":jid(&v.result_id),"context":jcontext(&v.context),"sources":v.sources.iter().map(|s|json!({"identity":jid(&s.identity),"revision":s.revision})).collect::<Vec<_>>(),"objects":v.objects.iter().map(|o|json!({"key":jkey(&o.key),"eligibility":jeligibility(&o.eligibility),"cut":jwork(o.cut),"projection":jwork(o.projection),"occlusion":jwork(o.occlusion)})).collect::<Vec<_>>(),"lines":null,"completion":match v.completion{Completion::Complete=>"complete",Completion::Partial=>"partial"},"preparation":match v.preparation{PreparationQualification::Qualified=>"qualified",PreparationQualification::UnlocalizedFailure=>"unlocalized-failure"}})
}
fn view(v: &Value) -> Result<ComparisonView, String> {
    fields(
        v,
        &[
            "snapshot_contract_version",
            "result_id",
            "context",
            "sources",
            "objects",
            "lines",
            "completion",
            "preparation",
        ],
    )?;
    if array(get(v, "lines")?)?.len() > 1_000_000 {
        return Err("Too many saved IFC strokes".into());
    }
    Ok(ComparisonView {
        snapshot_contract_version: number(get(v, "snapshot_contract_version")?)?,
        result_id: pid(get(v, "result_id")?)?,
        context: context(get(v, "context")?)?,
        sources: array(get(v, "sources")?)?
            .iter()
            .map(|s| {
                fields(s, &["identity", "revision"])?;
                Ok(SourceSnapshot {
                    identity: pid(get(s, "identity")?)?,
                    revision: string(get(s, "revision")?)?,
                })
            })
            .collect::<Result<_, String>>()?,
        objects: array(get(v, "objects")?)?
            .iter()
            .map(|o| {
                fields(o, &["key", "eligibility", "cut", "projection", "occlusion"])?;
                Ok(ComparisonObject {
                    key: key(get(o, "key")?)?,
                    eligibility: eligibility(get(o, "eligibility")?)?,
                    cut: work(get(o, "cut")?)?,
                    projection: work(get(o, "projection")?)?,
                    occlusion: work(get(o, "occlusion")?)?,
                })
            })
            .collect::<Result<_, String>>()?,
        lines: array(get(v, "lines")?)?
            .iter()
            .map(line)
            .collect::<Result<_, _>>()?,
        completion: match get(v, "completion")?.as_str() {
            Some("complete") => Completion::Complete,
            Some("partial") => Completion::Partial,
            _ => return Err("Unknown snapshot completion".into()),
        },
        preparation: match get(v, "preparation")?.as_str() {
            Some("qualified") => PreparationQualification::Qualified,
            Some("unlocalized-failure") => PreparationQualification::UnlocalizedFailure,
            _ => return Err("Unknown preparation qualification".into()),
        },
    })
}
fn handle(v: &Value) -> Result<u64, String> {
    let s = v.as_str().ok_or("Expected a hexadecimal source handle")?;
    if s.is_empty() || s.len() > 16 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Invalid source handle".into());
    }
    let h = u64::from_str_radix(s, 16).map_err(|e| e.to_string())?;
    if h == 0 {
        return Err("Null source handle".into());
    }
    Ok(h)
}

fn jfeatures(e: &FeatureEvidenceSet) -> Value {
    json!({"version":e.contract_version,"result":jid(&e.result_id),"producer":jrevision(&e.producer),"objects":e.objects.iter().map(|o|json!({"object":jkey(&o.object),"bounds":o.bounds_metres,"orientation":o.source_orientation,"digest":o.normalized_shape_digest,"class":match o.class {GeometryFeatureClass::EvaluatedMesh=>"mesh",GeometryFeatureClass::CompleteAxisAlignedBox{outward:true}=>"box-out",GeometryFeatureClass::CompleteAxisAlignedBox{outward:false}=>"box-in"}})).collect::<Vec<_>>()})
}
fn features(v: &Value) -> Result<FeatureEvidenceSet, String> {
    fields(v, &["version", "result", "producer", "objects"])?;
    let objects = array(get(v, "objects")?)?;
    if objects.len() > 1_000_000 {
        return Err("Feature evidence exceeds object limit".into());
    }
    Ok(FeatureEvidenceSet {
        contract_version: number(get(v, "version")?)?,
        result_id: pid(get(v, "result")?)?,
        producer: revision(get(v, "producer")?)?,
        objects: objects
            .iter()
            .map(|o| {
                fields(o, &["object", "bounds", "orientation", "digest", "class"])?;
                Ok(ObjectFeatureEvidence {
                    object: key(get(o, "object")?)?,
                    bounds_metres: serde_json::from_value(get(o, "bounds")?.clone())
                        .map_err(|e| e.to_string())?,
                    source_orientation: serde_json::from_value(get(o, "orientation")?.clone())
                        .map_err(|e| e.to_string())?,
                    normalized_shape_digest: serde_json::from_value(get(o, "digest")?.clone())
                        .map_err(|e| e.to_string())?,
                    class: match get(o, "class")?.as_str() {
                        Some("mesh") => GeometryFeatureClass::EvaluatedMesh,
                        Some("box-out") => {
                            GeometryFeatureClass::CompleteAxisAlignedBox { outward: true }
                        }
                        Some("box-in") => {
                            GeometryFeatureClass::CompleteAxisAlignedBox { outward: false }
                        }
                        _ => return Err("Unknown geometric feature class".into()),
                    },
                })
            })
            .collect::<Result<_, String>>()?,
    })
}

pub fn validate(p: &SavedIfcXrefSnapshotV1) -> Result<(), String> {
    if ![1, 2, 3, 4].contains(&p.schema)
        || (p.schema == 1 && p.features.is_some())
        || (p.schema < 3 && p.diagnostics.is_some())
    {
        return Err("Unsupported IFC snapshot schema".into());
    }
    if p.token.trim().is_empty()
        || p.token.len() > 256
        || p.source_digest.len() != 64
        || !p.source_digest.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err("Invalid IFC snapshot scope/digest".into());
    }
    if let Some(d) = &p.diagnostics {
        if d.messages.len() > 32
            || d.messages.iter().any(|m| m.chars().count() > 2048)
            || d.affected_step_ids.len() > 256
            || d.affected_step_ids.contains(&0)
        {
            return Err("Accepted diagnostics exceed their supported bounds".into());
        }
    }
    validate_snapshot(&p.view).map_err(|e| e.to_string())?;
    if let Some(e) = &p.features {
        validate_feature_evidence(&p.view, e).map_err(|e| e.to_string())?;
    }
    let expected = PersistentId {
        scheme: "ocs.ifc.xref.source".into(),
        value: p.token.clone(),
    };
    if p.view.sources.len() != 1
        || p.view.sources[0].identity != expected
        || p.view.context.coordinate_system
            != (PersistentId {
                scheme: "ocs.ifc.xref.frame".into(),
                value: p.token.clone(),
            })
    {
        return Err("Snapshot source/frame scope does not match its XREF token".into());
    }
    let semantic = &p.view.context.generation.semantics;
    if semantic.identity.scheme != "bim-drawing"
        || semantic.identity.value != "downward-plan"
        || !matches!(
            (
                p.schema,
                semantic.revision.as_str(),
                p.view.snapshot_contract_version,
                p.view.context.generation.output_contract_version
            ),
            (1..=3, "2" | "3", 1, 1) | (4, "4", 2, 2)
        )
    {
        return Err("Unsupported saved IFC generation semantics".into());
    }
    let policy = ComparisonPolicy::unchanged_visible_v1();
    if !(p.policy.identity == policy.identity.identity
        && p.policy.revision == policy.identity.revision)
        && !(p.schema >= 2
            && p.policy.identity.scheme == "bim-drawing.comparison"
            && p.policy.identity.value == "source-features"
            && p.policy.revision == "1")
        && !(p.schema >= 2
            && p.policy.identity.scheme == "ocs.ifc.comparison"
            && p.policy.identity.value == "fresh-regeneration"
            && p.policy.revision == "1")
    {
        return Err("Unsupported saved IFC comparison policy".into());
    }
    let active: BTreeSet<_> = p.source_handles.iter().map(|h| h.value()).collect();
    if p.source_handles.len() != p.view.lines.len()
        || active.len() != p.source_handles.len()
        || active.contains(&0)
        || !active.is_subset(&p.issued_handles)
        || p.issued_handles.contains(&0)
        || p.issued_handles.len() > 4_000_000
    {
        return Err("Invalid active/retired IFC source-handle binding".into());
    }
    Ok(())
}
pub fn encode_packet(p: &SavedIfcXrefSnapshotV1) -> Result<Vec<u8>, String> {
    validate(p)?;
    let mut payload = json!({"schema":p.schema,"token":p.token,"view":null,"source_handles":p.source_handles.iter().map(|h|format!("{:X}",h.value())).collect::<Vec<_>>(),"issued_handles":p.issued_handles.iter().map(|h|format!("{h:X}")).collect::<Vec<_>>(),"source_digest":p.source_digest,"policy":jrevision(&p.policy)});
    payload["view"] = jview(&p.view);
    if p.schema >= 2 {
        payload["features"] = p.features.as_ref().map(jfeatures).unwrap_or(Value::Null);
    }
    if p.schema >= 3 {
        payload["diagnostics"] = p
            .diagnostics
            .as_ref()
            .map(jdiagnostics)
            .unwrap_or(Value::Null);
    }
    let bytes = lines::encode(&payload, &p.view.lines)?;
    #[cfg(test)]
    original::assert_matches_whole_payload(payload, &p.view.lines, &bytes);
    if bytes.len() > MAX_PACKET_BYTES {
        return Err("IFC snapshot exceeds 64 MiB".into());
    }
    Ok(bytes)
}
pub fn decode_packet(bytes: &[u8]) -> Result<SavedIfcXrefSnapshotV1, String> {
    if bytes.len() > MAX_PACKET_BYTES {
        return Err("IFC snapshot exceeds 64 MiB".into());
    }
    let v: Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let schema = number(get(&v, "schema")?)?;
    let mut names = vec![
        "schema",
        "token",
        "view",
        "source_handles",
        "issued_handles",
        "source_digest",
        "policy",
    ];
    if (2..=4).contains(&schema) {
        names.push("features");
        if schema >= 3 {
            names.push("diagnostics");
        }
    } else if schema != 1 {
        return Err("Unsupported IFC snapshot schema".into());
    }
    fields(&v, &names)?;
    let handles = array(get(&v, "source_handles")?)?
        .iter()
        .map(handle)
        .collect::<Result<Vec<_>, _>>()?;
    let issued = array(get(&v, "issued_handles")?)?
        .iter()
        .map(handle)
        .collect::<Result<Vec<_>, _>>()?;
    let reserved: BTreeSet<_> = issued.iter().copied().collect();
    if issued.len() != reserved.len() {
        return Err("Duplicate reserved IFC handle".into());
    }
    let p = SavedIfcXrefSnapshotV1 {
        diagnostics: if schema >= 3 {
            option(get(&v, "diagnostics")?, diagnostics)?
        } else {
            None
        },
        features: if schema >= 2 {
            option(get(&v, "features")?, features)?
        } else {
            None
        },
        schema,
        token: string(get(&v, "token")?)?,
        view: view(get(&v, "view")?)?,
        source_handles: handles.into_iter().map(Handle::new).collect(),
        issued_handles: reserved,
        source_digest: string(get(&v, "source_digest")?)?,
        policy: revision(get(&v, "policy")?)?,
    };
    validate(&p)?;
    Ok(p)
}

/// The writer that built the lines as one JSON tree, which the streamed one
/// must match byte for byte.
#[cfg(test)]
mod original {
    use super::*;

    fn jpresentation(p: &Presentation) -> Value {
        json!({"tone":match p.tone{Tone::Normal=>"normal",Tone::Faint=>"faint"},"style":p.style})
    }

    fn jcontributor(c: &ComparisonContributor) -> Value {
        json!({"object":jkey(&c.object),"part":c.part.as_ref().map(jidentity),"material":c.material.as_ref().map(|m|json!({"source":jid(&m.source),"identity":jidentity(&m.identity)})),"kind":jkind(c.kind),"presentation":jpresentation(&c.presentation)})
    }

    pub(super) fn jline(l: &ComparisonLine) -> Value {
        let mut value = json!({"ends":l.ends_metres,"role":match l.role{ProjectionRole::Cut=>"cut",ProjectionRole::Projected=>"projected"},"contributors":null,"presentation":jpresentation(&l.presentation),"eligibility":jeligibility(&l.eligibility)});
        value["contributors"] = Value::Array(l.contributors.iter().map(jcontributor).collect());
        value
    }

    /// The streamed `bytes` are those of the payload built as one JSON tree.
    pub(super) fn assert_matches_whole_payload(mut payload: Value, lines: &[ComparisonLine], bytes: &[u8]) {
        payload["view"]["lines"] = Value::Array(lines.iter().map(jline).collect());
        assert_eq!(bytes, serde_json::to_vec(&payload).unwrap());
    }
}
