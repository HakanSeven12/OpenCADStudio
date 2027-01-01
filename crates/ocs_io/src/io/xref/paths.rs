//! The stored path of a reference: changed, moved, or made relative.

use super::*;

/// Make the named references' paths relative to `host` (their drawing's
/// first save); a reference that cannot be relative keeps its full path.
pub fn make_relative(doc: &mut Document, names: &rustc_hash::FxHashSet<String>, host: &Path) {
    for name in names {
        if let Some(handle) = name.strip_prefix(POINT_CLOUD_KEY) {
            if let Ok(handle) = u64::from_str_radix(handle, 16) {
                relative_point_cloud_path(doc, Handle::new(handle), host);
            }
            continue;
        }
        let Some(key) = doc.block_records.get(name).map(|br| br.handle.value()) else {
            continue;
        };
        let _ = apply_pathtype(doc, key, crate::io::xref_model::Pathtype::Relative, host);
    }
}

/// Store `new_raw` verbatim on the definition (no synthesis).
pub fn set_ref_path(doc: &mut Document, key: u64, new_raw: &str) -> Result<String, String> {
    let Some(target) = find_target(doc, key) else {
        return Err(crate::t!("XREF: no loaded reference with that key.").to_string());
    };
    match target {
        RefTarget::DwgXref { name, .. } => {
            if let Some(br) = doc.block_records.get_mut(&name) {
                br.xref_path = new_raw.to_string();
                return Ok(name);
            }
            Err(crate::t!("XREF: no loaded reference with that key.").to_string())
        }
        RefTarget::Image { handle, name } => {
            use document::objects::ObjectType;
            match doc.objects.get_mut(&handle) {
                Some(ObjectType::ImageDefinition(def)) => {
                    def.file_name = new_raw.to_string();
                    // Each image entity carries the file it was resolved to at
                    // open and draws from that, so it follows the new path too
                    // (#3515); otherwise the old picture stays until re-attach.
                    let images: Vec<document::Handle> = doc
                        .entities()
                        .filter_map(|entity| match entity {
                            document::EntityType::RasterImage(image)
                                if image.definition_handle == Some(handle) =>
                            {
                                Some(entity.common().handle)
                            }
                            _ => None,
                        })
                        .collect();
                    for image in images {
                        if let Some(document::EntityType::RasterImage(image)) =
                            doc.get_entity_mut(image)
                        {
                            image.file_path = new_raw.to_string();
                        }
                    }
                    Ok(name)
                }
                _ => Err(crate::t!("XREF: no loaded reference with that key.").to_string()),
            }
        }
        RefTarget::Pdf { handle, name } => {
            use document::objects::ObjectType;
            match doc.objects.get_mut(&handle) {
                Some(ObjectType::UnderlayDefinition(def)) => {
                    def.file_path = new_raw.to_string();
                    Ok(name)
                }
                _ => Err(crate::t!("XREF: no loaded reference with that key.").to_string()),
            }
        }
        RefTarget::PointCloud { handle, name } => {
            use document::objects::{ClassObjectData, ObjectType};
            match doc.objects.get_mut(&handle) {
                Some(ObjectType::ClassObject(object)) => match &mut object.data {
                    ClassObjectData::PointCloudDefinitionEx(def) => {
                        def.source_filename = new_raw.to_string();
                        Ok(name)
                    }
                    _ => Err(crate::t!("XREF: no loaded reference with that key.").to_string()),
                },
                _ => Err(crate::t!("XREF: no loaded reference with that key.").to_string()),
            }
        }
    }
}

#[derive(Debug)]
pub enum ApplyPathtypeError {
    MissingReference,
    Conversion(crate::io::xref_model::PathtypeError),
    Store(String),
}

/// Typed implementation shared by the UI wrapper and automation. Keeping the
/// conversion variant intact prevents stable API errors depending on locale.
pub fn apply_pathtype_typed(
    doc: &mut Document,
    key: u64,
    pathtype: crate::io::xref_model::Pathtype,
    host_path: &Path,
) -> Result<String, ApplyPathtypeError> {
    let saved = match find_target(doc, key) {
        Some(RefTarget::DwgXref { name, .. }) => doc
            .block_records
            .get(&name)
            .map(|b| b.xref_path.clone())
            .unwrap_or_default(),
        Some(RefTarget::Image { handle, .. }) => {
            use document::objects::ObjectType;
            match doc.objects.get(&handle) {
                Some(ObjectType::ImageDefinition(def)) => def.file_name.clone(),
                _ => String::new(),
            }
        }
        Some(RefTarget::Pdf { handle, .. }) => {
            use document::objects::ObjectType;
            match doc.objects.get(&handle) {
                Some(ObjectType::UnderlayDefinition(def)) => def.file_path.clone(),
                _ => String::new(),
            }
        }
        Some(RefTarget::PointCloud { name, .. }) => name,
        None => return Err(ApplyPathtypeError::MissingReference),
    };
    // A stored relative path first has to be resolved against its current host
    // folder.  Passing it straight to `to_pathtype_result` made `Full` a
    // no-op (`refs/a.dwg` stayed relative instead of becoming C:/…/refs/a).
    let effective = if !crate::io::xref_model::is_full_path(&saved) {
        host_path
            .parent()
            .map(|dir| dir.join(&saved).to_string_lossy().into_owned())
            .unwrap_or(saved.clone())
    } else {
        saved
    };
    match crate::io::xref_model::to_pathtype_result(&effective, host_path, pathtype) {
        Ok(next) => {
            set_ref_path(doc, key, &next).map_err(ApplyPathtypeError::Store)?;
            Ok(next)
        }
        Err(error) => Err(ApplyPathtypeError::Conversion(error)),
    }
}

/// Convert one reference's stored path to `pathtype` against `host_path`.
/// Verbatim store on success; localized UI errors otherwise.
pub fn apply_pathtype(
    doc: &mut Document,
    key: u64,
    pathtype: crate::io::xref_model::Pathtype,
    host_path: &Path,
) -> Result<String, String> {
    apply_pathtype_typed(doc, key, pathtype, host_path).map_err(|error| match error {
        ApplyPathtypeError::MissingReference => {
            crate::t!("XREF: no loaded reference with that key.").to_string()
        }
        ApplyPathtypeError::Conversion(crate::io::xref_model::PathtypeError::AcrossDrives) => {
            crate::t!("XREF: cannot make path relative across drives.").to_string()
        }
        ApplyPathtypeError::Conversion(crate::io::xref_model::PathtypeError::UnsavedHost) => {
            crate::t!("XREF  Save the drawing first to resolve relative XREF paths.").to_string()
        }
        ApplyPathtypeError::Store(error) => error,
    })
}

/// Find & Replace: rewrite `old` → `new` as a component-wise prefix replace
/// wherever the normalized saved path has the normalized `old` path as its
/// leading run of `/`-components. Returns rewrites.
///
/// Component-wise (never a raw byte splice): matching happens on normalized
/// forms and the result is rejoined from normalized components, so `..`-laden
/// or case-folded saved paths rewrite correctly and multibyte paths can never
/// panic on a mid-char cut.
pub fn replace_path_prefix(doc: &mut Document, old: &str, new: &str) -> usize {
    use crate::io::xref_model::normalize_lexical;
    let old_n = normalize_lexical(old);
    if old_n.is_empty() {
        return 0;
    }
    let old_comps: Vec<&str> = old_n.split('/').collect();
    let new_n = normalize_lexical(new);
    let splice = |saved: &mut String| -> bool {
        let saved_n = normalize_lexical(saved);
        let saved_comps: Vec<&str> = saved_n.split('/').collect();
        if saved_comps.len() < old_comps.len() {
            return false;
        }
        if saved_comps[..old_comps.len()] != old_comps[..] {
            return false;
        }
        let rest = &saved_comps[old_comps.len()..];
        let mut out = new_n.clone();
        if !rest.is_empty() {
            if !out.is_empty() {
                out.push('/');
            }
            out.push_str(&rest.join("/"));
        }
        *saved = out;
        true
    };
    let mut n = 0usize;
    for br in doc.block_records.iter_mut() {
        if !(br.flags.is_xref || br.flags.is_xref_overlay) || br.xref_path.is_empty() {
            continue;
        }
        if splice(&mut br.xref_path) {
            n += 1;
        }
    }
    {
        use document::objects::ObjectType;
        for obj in doc.objects.values_mut() {
            match obj {
                ObjectType::ImageDefinition(def) if !def.file_name.is_empty() => {
                    if splice(&mut def.file_name) {
                        n += 1;
                    }
                }
                ObjectType::UnderlayDefinition(def) if !def.file_path.is_empty() => {
                    if splice(&mut def.file_path) {
                        n += 1;
                    }
                }
                _ => {}
            }
        }
    }
    n
}

/// Flip Attach ↔ Overlay for one DWG xref. DWG only; images/PDFs error.
///
/// The flip affects future nesting propagation (overlays do not re-export
/// through the host); current geometry is untouched.
pub fn set_ref_type(
    doc: &mut Document,
    key: u64,
    ref_type: crate::io::xref_model::RefType,
) -> Result<String, String> {
    let Some(target) = find_target(doc, key) else {
        return Err(crate::t!("XREF: no loaded reference with that key.").to_string());
    };
    match target {
        RefTarget::DwgXref { name, .. } => {
            if let Some(br) = doc.block_records.get_mut(&name) {
                match ref_type {
                    crate::io::xref_model::RefType::Attach => {
                        br.flags.is_xref = true;
                        br.flags.is_xref_overlay = false;
                    }
                    crate::io::xref_model::RefType::Overlay => {
                        br.flags.is_xref = false;
                        br.flags.is_xref_overlay = true;
                    }
                }
                return Ok(name);
            }
            Err(crate::t!("XREF: no loaded reference with that key.").to_string())
        }
        RefTarget::Image { .. } | RefTarget::Pdf { .. } | RefTarget::PointCloud { .. } => {
            Err(crate::t!("XREF: overlays apply to drawing references only.").to_string())
        }
    }
}

/// Fits the paths of the files that `doc` refers to when its file goes from
/// `old` to `new`. A drawing that had no file yet gets the paths relative that
/// `relative_on_first_save` names.
pub fn move_references(
    doc: &mut Document,
    relative_on_first_save: &rustc_hash::FxHashSet<String>,
    old: Option<&Path>,
    new: &Path,
) {
    match (old, old.and_then(Path::parent), new.parent()) {
        (None, ..) => make_relative(doc, relative_on_first_save, new),
        (_, Some(old), Some(new)) if old != new => {
            rebase_relative_paths_for_save_as(doc, old, new);
        }
        _ => {}
    }
}

/// Save-As rebase helper of [`move_references`].
///
/// Call with the old/new parent dirs before serializing: every relative
/// saved path is made absolute via `old_base` then re-expressed relative to
/// `new_base` (absolute paths and cross-drive targets are left absolute).
/// Returns rewrite count.
///
/// Both the save snapshot and, on Save-As completion (`on_save_finished`),
/// the live document are rebased so the running session agrees with the file
/// just written.
pub fn rebase_relative_paths_for_save_as(
    doc: &mut Document,
    old_base: &Path,
    new_base: &Path,
) -> usize {
    use crate::io::xref_model::{normalize_lexical, to_pathtype_result, Pathtype};
    let is_relative = |s: &str| {
        let n = normalize_lexical(s);
        if n.is_empty() {
            return false;
        }
        let b = n.as_bytes();
        if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
            return false;
        }
        if n.starts_with("//") || n.starts_with('/') {
            return false;
        }
        true
    };
    // Fake host file inside the new base so `to_pathtype_result` has a parent.
    let new_host = new_base.join("__host__.dwg");
    let mut n = 0usize;
    let mut rebase = |saved: &mut String| {
        if !is_relative(saved) {
            return;
        }
        let abs = old_base.join(saved.clone());
        let abs_s = abs.to_string_lossy().into_owned();
        // On another drive only the full path still finds the file.
        *saved = to_pathtype_result(&abs_s, &new_host, Pathtype::Relative).unwrap_or(abs_s);
        n += 1;
    };
    for br in doc.block_records.iter_mut() {
        if !(br.flags.is_xref || br.flags.is_xref_overlay) || br.xref_path.is_empty() {
            continue;
        }
        rebase(&mut br.xref_path);
    }
    // On Windows, a network path replaces the folder it is joined to.
    let is_beside = |path: &str| {
        crate::servers::allowed(path) && old_base.join(path.replace('\\', "/")).is_file()
    };
    let drawing = crate::entities::point_cloud::OfDrawing::of(doc);
    for (held, path) in doc.objects.values_mut().flat_map(held_files::of_object_mut) {
        if held.may_come_with_an_application() && !is_beside(path) {
            continue;
        }
        // A scan is drawn from where its stored path was found, so the new
        // path names that place too.
        let found = (held == HeldFile::PointCloud).then(|| resolve_path(path, old_base)).flatten();
        rebase(path);
        if let Some(found) = found {
            crate::entities::point_cloud::register_source(&drawing, path, found);
        }
    }
    for (lamp, mut path) in held_files::of_lamps(doc) {
        if is_beside(&path) {
            rebase(&mut path);
            held_files::set_lamp(doc, lamp, path);
        }
    }
    n
}

/// A point cloud definition's full path made relative to the drawing
/// (".\rcs\scan.rcs", as the reference writes it); on another drive it
/// stays full.
fn relative_point_cloud_path(doc: &mut Document, handle: Handle, host: &Path) {
    use crate::io::xref_model::{to_pathtype_result, Pathtype};
    let drawing = crate::entities::point_cloud::OfDrawing::of(doc);
    let Some(document::objects::ObjectType::ClassObject(object)) = doc.objects.get_mut(&handle)
    else {
        return;
    };
    let document::objects::ClassObjectData::PointCloudDefinitionEx(def) = &mut object.data else {
        return;
    };
    if let Ok(relative) = to_pathtype_result(&def.source_filename, host, Pathtype::Relative) {
        let relative = relative.replace('/', "\\");
        if let Some(found) = (crate::servers::allowed(&def.source_filename)
            && std::path::Path::new(&def.source_filename).is_file())
            .then(|| def.source_filename.clone())
        {
            crate::entities::point_cloud::register_source(&drawing, &relative, found.into());
        }
        def.source_filename = relative;
    }
}
