//! The audit of a drawing and the save that is read back and compared.

use super::*;

fn is_generated_dimension_block_name(name: &str) -> bool {
    let Some(suffix) = name.strip_prefix("*D").or_else(|| name.strip_prefix("*d")) else {
        return false;
    };
    !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_digit())
}

/// Save-time baking materializes a Dimension's graphics in an anonymous
/// `*D<n>` block. Those members are derived display geometry, not additional
/// logical drawing entities; named block members remain part of the manifest.
fn is_dimension_display_entity(
    document: &document::Document,
    entity: &document::EntityType,
) -> bool {
    let owner = entity.common().owner_handle;
    document
        .block_records
        .iter()
        .any(|block| block.handle == owner && is_generated_dimension_block_name(&block.name))
}

pub(super) fn document_manifest(document: &document::Document) -> Value {
    let mut by_type: BTreeMap<String, u64> = BTreeMap::new();
    let mut by_layer: BTreeMap<String, u64> = BTreeMap::new();
    let mut total = 0u64;
    for entity in document.entities() {
        if is_dimension_display_entity(document, entity) {
            continue;
        }
        *by_type
            .entry(crate::entities::names::ui_name(entity).to_string())
            .or_default() += 1;
        *by_layer.entry(entity.common().layer.clone()).or_default() += 1;
        total += 1;
    }
    json!({"total":total,"by_type":by_type,"by_layer":by_layer})
}

#[cfg(not(target_arch = "wasm32"))]
fn sha256_file(path: &std::path::Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    let digest = Sha256::digest(bytes);
    Ok(crate::io::recovery::hex_digest(digest))
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn audit_ascii_dxf_references(path: &std::path::Path) -> Result<Value, String> {
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    if bytes.starts_with(b"AutoCAD Binary DXF") {
        return Ok(json!({
            "ok":true,
            "skipped":"binary_dxf",
            "reason":"raw group-code handle audit applies only to ASCII DXF"
        }));
    }
    let text = String::from_utf8_lossy(&bytes).replace("\r\n", "\n");
    let lines: Vec<&str> = text.lines().collect();
    if !lines.len().is_multiple_of(2) {
        return Ok(
            json!({"ok":false,"malformed_pairs":true,"duplicate_handles":[],"dangling_handles":[]}),
        );
    }
    let mut declared = HashSet::from(["0".to_string()]);
    let mut duplicate = std::collections::BTreeSet::new();
    let mut references = Vec::new();
    let mut pairs = Vec::new();
    let mut version = None;
    let mut variable = None;
    // Only a record's first 5/105 is its own handle; SORTENTSTABLE stores its
    // sort handles under 5 as well (#2211).
    let mut record_has_handle = false;
    // A reactor only notifies its target; one left pointing at an erased
    // object (common in drawings from other CAD) is an AUDIT warning there,
    // not a broken file, so it is reported apart and does not fail the save.
    let mut in_reactors = false;
    let mut reactors = Vec::new();
    for pair in lines.as_chunks::<2>().0 {
        let Ok(code) = pair[0].trim().parse::<i32>() else {
            return Ok(
                json!({"ok":false,"malformed_pairs":true,"duplicate_handles":[],"dangling_handles":[]}),
            );
        };
        let value = pair[1].trim().to_ascii_uppercase();
        pairs.push((code, value.clone()));
        if code == 9 {
            variable = Some(value.clone());
        } else if code == 1 && variable.as_deref() == Some("$ACADVER") {
            version = Some(value.clone());
            variable = None;
        }
        if code == 102 {
            in_reactors = value == "{ACAD_REACTORS";
        }
        if code == 0 {
            record_has_handle = false;
            in_reactors = false;
        } else if code == 330 && in_reactors {
            reactors.push(value);
        } else if code == 5 || code == 105 {
            if !std::mem::replace(&mut record_has_handle, true) && !declared.insert(value.clone()) {
                duplicate.insert(value.clone());
            }
        } else if [330, 340, 350, 360, 390].contains(&code) {
            references.push(value);
        }
    }
    let dangling: std::collections::BTreeSet<String> = references
        .into_iter()
        .filter(|handle| !declared.contains(handle))
        .collect();
    let dangling_reactors: std::collections::BTreeSet<String> = reactors
        .into_iter()
        .filter(|handle| !declared.contains(handle))
        .collect();
    let orphaned_objects = orphaned_dxf_objects(&pairs);
    Ok(json!({
        "ok":duplicate.is_empty() && dangling.is_empty() && orphaned_objects.is_empty(),
        "malformed_pairs":false,
        "declared_handles":declared.len() - 1,
        "duplicate_handles":duplicate,
        "dangling_handles":dangling,
        "dangling_reactors":dangling_reactors,
        "orphaned_objects":orphaned_objects,
        "declared_version":version,
    }))
}

/// The objects that name the root dictionary as their owner without being
/// listed in it.
#[cfg(not(target_arch = "wasm32"))]
fn orphaned_dxf_objects(pairs: &[(i32, String)]) -> std::collections::BTreeSet<String> {
    let mut in_objects = false;
    let mut pending_section = false;
    let mut records: Vec<(String, Vec<(i32, String)>)> = Vec::new();
    let mut current: Option<(String, Vec<(i32, String)>)> = None;
    for (code, value) in pairs {
        if *code == 0 && value == "SECTION" {
            pending_section = true;
            continue;
        }
        if pending_section && *code == 2 {
            in_objects = value == "OBJECTS";
            pending_section = false;
            continue;
        }
        if *code == 0 && value == "ENDSEC" {
            if let Some(record) = current.take() {
                records.push(record);
            }
            in_objects = false;
            continue;
        }
        if !in_objects {
            continue;
        }
        if *code == 0 {
            if let Some(record) = current.take() {
                records.push(record);
            }
            current = Some((value.clone(), Vec::new()));
        } else if let Some((_, fields)) = &mut current {
            fields.push((*code, value.clone()));
        }
    }
    let root = records.iter().find_map(|(kind, fields)| {
        let handle = fields
            .iter()
            .find(|(code, _)| *code == 5 || *code == 105)?
            .1
            .clone();
        let owner = fields
            .iter()
            .rev()
            .find(|(code, _)| *code == 330)?
            .1
            .as_str();
        (kind == "DICTIONARY" && owner == "0").then_some(handle)
    });
    let mut orphaned_objects = std::collections::BTreeSet::new();
    if let Some(root_handle) = root {
        let root_targets: HashSet<String> = records
            .iter()
            .find(|(_, fields)| {
                fields
                    .iter()
                    .any(|(code, value)| (*code == 5 || *code == 105) && value == &root_handle)
            })
            .map(|(_, fields)| {
                fields
                    .iter()
                    .filter(|(code, _)| *code == 350 || *code == 360)
                    .map(|(_, value)| value.clone())
                    .collect()
            })
            .unwrap_or_default();
        for (_, fields) in &records {
            let Some(handle) = fields
                .iter()
                .find(|(code, _)| *code == 5 || *code == 105)
                .map(|(_, value)| value)
            else {
                continue;
            };
            let owner = fields
                .iter()
                .rev()
                .find(|(code, _)| *code == 330)
                .map(|(_, value)| value.as_str());
            if owner == Some(root_handle.as_str())
                && handle != &root_handle
                && !root_targets.contains(handle)
            {
                orphaned_objects.insert(handle.clone());
            }
        }
    }
    orphaned_objects
}

/// What is wrong with the entities and objects of a document.
#[derive(Default)]
struct EntityFindings {
    missing_layers: std::collections::BTreeSet<String>,
    missing_blocks: std::collections::BTreeSet<String>,
    duplicate_handles: std::collections::BTreeSet<String>,
    serialization_errors: Vec<String>,
    non_finite_bounds: Vec<String>,
    unknown_entities: usize,
    /// The box around every entity with finite bounds.
    bounds: Option<([f64; 3], [f64; 3])>,
}

impl EntityFindings {
    fn of(document: &document::Document) -> Self {
        let declared_layers: HashSet<String> = document
            .layers
            .iter()
            .map(|layer| layer.name.to_ascii_uppercase())
            .collect();
        let block_names: HashSet<String> = document
            .block_records
            .iter()
            .map(|block| block.name.to_ascii_uppercase())
            .collect();
        let mut found = Self::default();
        let mut seen_handles = HashSet::new();

        for entity in document.entities() {
            let common = entity.common();
            if !declared_layers.contains(&common.layer.to_ascii_uppercase()) {
                found.missing_layers.insert(common.layer.clone());
            }
            if !seen_handles.insert(common.handle.value()) {
                found.duplicate_handles.insert(format!("{:X}", common.handle.value()));
            }
            if let document::EntityType::Insert(insert) = entity {
                if !block_names.contains(&insert.block_name.to_ascii_uppercase()) {
                    found.missing_blocks.insert(insert.block_name.clone());
                }
            }
            if matches!(entity, document::EntityType::Unknown(_)) {
                found.unknown_entities += 1;
            }
            if let Err(error) = serde_json::to_value(entity) {
                found.serialization_errors.push(format!("{:X}: {error}", common.handle.value()));
            }
            let (min, max) = crate::scene::convert::tess::entity_bounds(entity);
            if min.into_iter().chain(max).any(|value| !value.is_finite()) {
                found.non_finite_bounds.push(format!("{:X}", common.handle.value()));
            } else {
                found.bounds = Some(match found.bounds {
                    None => (min, max),
                    Some((mut all_min, mut all_max)) => {
                        for axis in 0..3 {
                            all_min[axis] = all_min[axis].min(min[axis]);
                            all_max[axis] = all_max[axis].max(max[axis]);
                        }
                        (all_min, all_max)
                    }
                });
            }
        }
        for (handle, object) in &document.objects {
            if let Err(error) = serde_json::to_value(object) {
                found.serialization_errors.push(format!("object {:X}: {error}", handle.value()));
            }
        }
        found
    }

    fn issues(&self) -> Vec<Value> {
        let mut issues = Vec::new();
        if !self.missing_layers.is_empty() {
            issues.push(
                json!({"severity":"error","code":"undeclared_layer","values":self.missing_layers}),
            );
        }
        if !self.missing_blocks.is_empty() {
            issues.push(json!({"severity":"error","code":"missing_block","values":self.missing_blocks}));
        }
        if !self.duplicate_handles.is_empty() {
            issues.push(json!({"severity":"error","code":"duplicate_entity_handle","values":self.duplicate_handles}));
        }
        if !self.serialization_errors.is_empty() {
            issues.push(json!({"severity":"error","code":"non_serializable_record","values":self.serialization_errors}));
        }
        if !self.non_finite_bounds.is_empty() {
            issues.push(
                json!({"severity":"error","code":"non_finite_bounds","handles":self.non_finite_bounds}),
            );
        }
        issues
    }
}

impl OpenCADStudio {
    /// Pre-delivery check of the active document against an intended output
    /// format and version: dangling layers/blocks, duplicate handles,
    /// non-finite bounds, lossy records and the source DXF handle graph.
    pub(super) fn document_audit(&self, req: &Value) -> Value {
        let i = self.active_tab;
        let tab = &self.tabs[i];
        let document = &tab.scene.session.document;
        let source_is_dxf = crate::io::source_is_dxf(tab.current_path.as_deref(), document);
        let path = req["path"]
            .as_str()
            .map(std::path::Path::new)
            // The open file is not the output when another format is asked for.
            .or(tab
                .current_path
                .as_deref()
                .filter(|_| req["target_format"].is_null()));
        let (target_version, target_is_dxf) =
            match requested_save_target(req, document.version, source_is_dxf, path) {
                Ok(target) => target,
                Err(error) => return err(format!("audit: {error}")),
            };

        let found = EntityFindings::of(document);
        let losses = SaveLosses::of(document, target_version, target_is_dxf);
        let dropped = losses.dropped;
        let mut issues = found.issues();
        if dropped > 0 {
            issues.push(json!({
                "severity":"warning",
                "code":"lossy_conversion",
                "message":format!("{dropped} unsupported record(s) would be dropped"),
                "records":losses.records_json(),
            }));
        }
        #[cfg(not(target_arch = "wasm32"))]
        let source_dxf_structure = if source_is_dxf {
            tab.current_path
                .as_deref()
                .filter(|path| path.is_file())
                .and_then(|path| audit_ascii_dxf_references(path).ok())
        } else {
            None
        };
        #[cfg(target_arch = "wasm32")]
        let source_dxf_structure: Option<Value> = None;
        if source_dxf_structure
            .as_ref()
            .is_some_and(|audit| audit["ok"] != true)
        {
            issues.push(json!({
                "severity":"error","code":"invalid_dxf_handle_graph",
                "details":source_dxf_structure.clone(),
            }));
        }
        let errors = issues
            .iter()
            .filter(|issue| issue["severity"] == "error")
            .count();
        let warnings = issues
            .iter()
            .filter(|issue| issue["severity"] == "warning")
            .count();
        #[cfg(not(target_arch = "wasm32"))]
        let source_sha256 = tab
            .current_path
            .as_deref()
            .filter(|path| path.is_file())
            .and_then(|path| sha256_file(path).ok());
        #[cfg(target_arch = "wasm32")]
        let source_sha256: Option<String> = None;
        json!({
            "ok": errors == 0,
            "status": if errors > 0 { "failed" } else if warnings > 0 { "warning" } else { "passed" },
            "document_id": tab.id,
            "source": {
                "path": tab.current_path,
                "format": source_format(tab.current_path.as_deref(), source_is_dxf),
                "version": format!("{:?}", document.version),
                "sha256": source_sha256,
                "dxf_structure": source_dxf_structure,
            },
            "target": {
                "format": if target_is_dxf { "dxf" } else { "dwg" },
                "version": format!("{target_version:?}"),
                "dropped_on_save": dropped,
                "dropped_records": losses.records_json(),
                "mtext_losses": losses.mtext_json(),
                "lossless": losses.lossless(),
            },
            "manifest": document_manifest(document),
            "bounds": found.bounds.map(|(min,max)| json!({"min":min,"max":max})),
            "unknown_entities": found.unknown_entities,
            "issues": issues,
            "summary": {"errors":errors,"warnings":warnings},
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn save_verified_request(&mut self, req: &Value) -> Result<Value, Value> {
        let i = self.active_tab;
        if self.tabs[i].block_test.is_some() {
            return Err(
                json!({"ok":false,"code":"temporary_document","error":"Test Block is temporary and cannot be saved."}),
            );
        }
        if self.tabs[i]
            .ifccad_session
            .as_ref()
            .is_some_and(ocs_save::IfccadSession::has_native_context)
        {
            return Err(json!({
                "ok": false, "status": "failed", "code": "unsupported_format",
                "error": "This drawing has retained IFCCAD content. Use Save as .ifccad.",
            }));
        }
        let path = Self::verified_save_path(req)?;
        let document = &self.tabs[i].scene.session.document;
        let source_is_dxf =
            crate::io::source_is_dxf(self.tabs[i].current_path.as_deref(), document);
        let (version, is_dxf) =
            requested_save_target(req, document.version, source_is_dxf, Some(&path)).map_err(
                |error| json!({"ok":false,"status":"failed","code":"invalid_target","error":error}),
            )?;
        let audit = self.document_audit(req);
        if audit["summary"]["errors"].as_u64().unwrap_or(0) > 0 {
            return Err(json!({
                "ok":false,"status":"failed","code":"audit_failed",
                "error":"pre-save structural audit failed","audit":audit,
            }));
        }
        let losses = SaveLosses::of(document, version, is_dxf);
        let dropped = losses.dropped;
        if !losses.lossless() && req["allow_lossy"].as_bool() != Some(true) {
            return Err(json!({
                "ok":false,"status":"failed","code":"lossy_conversion_not_acknowledged",
                "error":losses.refusal(),
                "dropped_on_save":dropped,
                "dropped_records":losses.records_json(),
                "mtext_losses":losses.mtext_json(),
            }));
        }

        self.prepare_native_save(i);
        // The same snapshot a normal save writes: display-only overrides and
        // resolved xref content stay out of the file.
        let snapshot = self.tabs[i].document_for_save();
        // Bake simulation: save_as_version mints *D geometry blocks on its
        // private clone, so the reopened manifest always contains baked
        // sub-entities. Compare against the same baked view or every new
        // (still blockless) dimension trips a false semantic_mismatch.
        let mut baked_view = snapshot.clone();
        crate::modules::draw::modify::explode::bake_dimension_blocks(&mut baked_view);
        if is_dxf {
            ocs_save::prune_omitted_dxf_records(&mut baked_view);
        }
        let before = document_manifest(&baked_view);
        crate::io::save_as_version(&snapshot, &path, version).map_err(|error| {
            json!({
                "ok":false,"status":"failed","code":"save_failed","error":error,
            })
        })?;
        self.tabs[i].scene.note_tables_saved();
        // The bytes are now ours even if a later hash/audit/reopen check fails.
        // Refresh the guard immediately so a diagnostic failure cannot make the
        // next ordinary save look like an external edit of the same path.
        if self.tabs[i]
            .current_path
            .as_deref()
            .is_some_and(|current| super::super::update::native_paths_match(current, &path))
        {
            self.refresh_native_edit_guard_after_save(i, &path, false, None);
        }
        let sha256 = sha256_file(&path).map_err(|error| {
            json!({
                "ok":false,"status":"failed","code":"hash_failed","error":error,
                "saved":path,
            })
        })?;
        let dxf_structure = if is_dxf {
            Some(audit_ascii_dxf_references(&path).map_err(|error| {
                json!({
                    "ok":false,"status":"failed","code":"dxf_audit_failed","error":error,
                    "saved":path,"sha256":sha256,
                })
            })?)
        } else {
            None
        };
        if dxf_structure
            .as_ref()
            .is_some_and(|audit| audit["ok"] != true)
        {
            return Err(json!({
                "ok":false,"status":"failed","code":"invalid_dxf_handle_graph",
                "error":"saved DXF contains duplicate or dangling handle references; file was preserved for diagnosis",
                "saved":path,"sha256":sha256,"dxf_structure":dxf_structure,
                "target_version":format!("{version:?}"),
            }));
        }
        let reopened = crate::io::load_file(&path).map_err(|error| {
            json!({
                "ok":false,"status":"failed","code":"reopen_failed","error":error,
                "saved":path,"sha256":sha256,
            })
        })?;
        if reopened.version != version {
            return Err(json!({
                "ok":false,"status":"failed","code":"version_mismatch",
                "error":"saved drawing reopened with a different CAD version",
                "saved":path,"sha256":sha256,"requested":format!("{version:?}"),
                "actual":format!("{:?}",reopened.version),"dxf_structure":dxf_structure,
            }));
        }
        let after = document_manifest(&reopened);
        if before != after {
            return Err(json!({
                "ok":false,"status":"failed","code":"semantic_mismatch",
                "error":"saved drawing reopened but its entity manifest changed; file was preserved for diagnosis",
                "saved":path,"sha256":sha256,"before":before,"after":after,
                "target_format":if is_dxf { "dxf" } else { "dwg" },
                "target_version":format!("{version:?}"),"dropped_on_save":dropped,
            }));
        }
        Ok(json!({
            "ok":true,"status":"completed","verified":true,
            "saved":path,"sha256":sha256,"bytes":std::fs::metadata(&path).map(|m|m.len()).unwrap_or(0),
            "target_format":if is_dxf { "dxf" } else { "dwg" },
            "target_version":format!("{version:?}"),"dropped_on_save":dropped,
            "dropped_records":losses.records_json(),
            "mtext_losses":losses.mtext_json(),
            "manifest":after,"audit":audit,"dxf_structure":dxf_structure,
        }))
    }

    /// The absolute DWG or DXF path a verified save may write.
    #[cfg(not(target_arch = "wasm32"))]
    fn verified_save_path(req: &Value) -> Result<std::path::PathBuf, Value> {
        let Some(raw_path) = req["path"].as_str() else {
            return Err(
                json!({"ok":false,"status":"failed","code":"path_required","error":"save_verified requires an explicit absolute path"}),
            );
        };
        let path = std::path::PathBuf::from(raw_path);
        if !path.is_absolute() {
            return Err(
                json!({"ok":false,"status":"failed","code":"absolute_path_required","error":"save_verified path must be absolute"}),
            );
        }
        let extension = path
            .extension()
            .and_then(|value| value.to_str())
            .map(str::to_ascii_lowercase);
        if !matches!(extension.as_deref(), Some("dwg" | "dxf")) {
            return Err(
                json!({"ok":false,"status":"failed","code":"unsupported_format","error":"save_verified path must end in .dwg or .dxf"}),
            );
        }
        if path.exists() && req["overwrite"].as_bool() != Some(true) {
            return Err(
                json!({"ok":false,"status":"failed","code":"destination_exists","error":"destination exists; set overwrite=true to replace it"}),
            );
        }
        Ok(path)
    }
}
