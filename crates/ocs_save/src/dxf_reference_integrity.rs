//! Reference-integrity pruning for acknowledged lossy DXF conversions.
//!
//! When a DWG contains unsupported raw objects or entities with no DXF
//! representation (such as `DIMCONTAINER2` stored as `ObjectType::Unknown` with
//! `raw_dxf_codes: None`), exporting to DXF omits those records. Any child
//! objects or entities owned by the omitted records, as well as dictionary,
//! reactor, extension-dictionary, collection, and proxy/XRecord handle slots
//! pointing to them, must be pruned or nulled on the DXF save copy so the
//! emitted DXF handle graph remains structurally valid without hiding broken
//! essential references on surviving native objects.

use std::collections::HashSet;

use document::{
    entities::{EntityCommon, EntityType, ExtendedEntityData, SurfaceData},
    objects::{
        ClassObjectData, DataObjectData, ObjectContextKind, ObjectType, SemanticPropertyValue,
        XRecordValue,
    },
    xdata::XDataValue,
    Document, DxfVersion, Handle,
};

fn find_root_dict_handle(doc: &Document) -> Handle {
    let header_root = doc.header.named_objects_dict_handle;
    if !header_root.is_null()
        && matches!(
            doc.objects.get(&header_root),
            Some(ObjectType::Dictionary(_))
        )
    {
        return header_root;
    }
    doc.objects
        .iter()
        .find_map(|(handle, obj)| match obj {
            ObjectType::Dictionary(dict) if dict.owner.is_null() => Some(*handle),
            _ => None,
        })
        .unwrap_or(Handle::NULL)
}

/// Toolset records a DXF of `doc` in `version` leaves out. The writer keeps the others:
/// one with stored DXF groups as its class, one read from DWG as a proxy that
/// carries its graphics and class body. It leaves out a record with neither,
/// and one whose body refers to a record it leaves out. R12 has no proxy, so
/// there every toolset record without DXF groups is left out. The same goes for
/// the objects only another application can read.
fn records_omitted(doc: &Document, version: DxfVersion) -> HashSet<Handle> {
    if version == DxfVersion::AC1009 {
        let entities = doc.entities().filter_map(|entity| match entity {
            EntityType::Extended(ext) => ext
                .data
                .toolset_record()
                .filter(|(_, data)| data.raw_dxf_codes.as_ref().is_none_or(|codes| codes.is_empty()))
                .map(|_| ext.common.handle),
            _ => None,
        });
        let objects = doc.objects.iter().filter_map(|(handle, object)| {
            if matches!(object, ObjectType::Unknown { raw_dxf_codes: None, .. }) {
                return Some(*handle);
            }
            object
                .toolset_record()
                .filter(|(_, data)| data.raw_dxf_codes.as_ref().is_none_or(|codes| codes.is_empty()))
                .map(|_| *handle)
        });
        return entities.chain(objects).collect();
    }
    let writer = document::DxfWriter::new(doc).with_version(version);
    writer
        .omitted_aec_records()
        .into_iter()
        .chain(writer.omitted_opaque_objects())
        .map(|omission| omission.handle)
        .collect()
}

fn dxf_skips_entity(entity: &EntityType, omitted: &HashSet<Handle>) -> bool {
    match entity {
        EntityType::Unknown(u) => {
            u.raw_dxf_codes
                .as_ref()
                .is_none_or(|codes| codes.is_empty() || u.dxf_name.is_empty())
                && u.raw_dwg_data.is_none()
                && u.common
                    .graphic_data
                    .as_deref()
                    .unwrap_or_default()
                    .is_empty()
        }
        EntityType::Extended(ext) => {
            ext.data.toolset_record().is_some() && omitted.contains(&ext.common.handle)
        }
        _ => false,
    }
}

fn dxf_skips_object(object: &ObjectType, doc: &Document, omitted: &HashSet<Handle>) -> bool {
    match object {
        ObjectType::Unknown { handle, raw_dxf_codes: None, .. } => omitted.contains(handle),
        ObjectType::Unknown { type_name, raw_dxf_codes: Some(codes), .. } => {
            codes.is_empty() || type_name.is_empty()
        }
        ObjectType::DataObject(obj) => matches!(
            &obj.data,
            DataObjectData::BreakData(b) if b.dimension_reference.is_null()
        ),
        ObjectType::ImageDefinitionReactor(reactor) => {
            doc.get_entity(reactor.image_handle).is_none()
                && !doc.objects.contains_key(&reactor.image_handle)
        }
        other => other
            .toolset_record()
            .is_some_and(|(_, arch)| omitted.contains(&arch.handle)),
    }
}

/// The type and handle of every record of `doc` that a DXF file of `version` cannot hold:
/// an entity kept only as DWG bytes has no DXF groups, so at most its picture
/// is written; an application's object goes along as a proxy object.
pub fn records_lost_in_dxf(doc: &Document, version: DxfVersion) -> Vec<(&str, Handle)> {
    fn lost<'a, T>(name: &'a str, codes: &Option<Vec<T>>) -> Option<&'a str> {
        codes.as_ref().is_none_or(|codes| codes.is_empty()).then_some(name)
    }
    let omitted = records_omitted(doc, version);
    let entities = doc.entities().filter_map(|entity| {
        let name = match entity {
            EntityType::Unknown(entity) => lost(&entity.dxf_name, &entity.raw_dxf_codes),
            EntityType::Extended(entity) => entity
                .data
                .toolset_record()
                .filter(|_| omitted.contains(&entity.common.handle))
                .map(|(_, arch)| arch.dxf_name.as_str()),
            _ => None,
        };
        Some((name?, entity.common().handle))
    });
    fn object_name<'a>(
        omitted: &HashSet<Handle>,
        handle: &Handle,
        object: &'a ObjectType,
    ) -> Option<&'a str> {
        match object {
            ObjectType::Unknown { type_name, raw_dxf_codes: None, .. } => {
                omitted.contains(handle).then_some(type_name.as_str())
            }
            ObjectType::Unknown { type_name, raw_dxf_codes, .. } => lost(type_name, raw_dxf_codes),
            other => other
                .toolset_record()
                .filter(|_| omitted.contains(handle))
                .map(|(_, arch)| arch.dxf_name.as_str()),
        }
    }
    let objects = doc
        .objects
        .iter()
        .filter_map(|(handle, object)| Some((object_name(&omitted, handle, object)?, *handle)));
    entities.chain(objects).collect()
}

/// The type and handle of every record of `doc` that a DWG file of `version`
/// cannot hold.
pub fn records_lost_in_dwg(doc: &Document, version: DxfVersion) -> Vec<(&str, Handle)> {
    let entities = doc.entities().filter(|entity| dwg_skips_entity(entity, version)).map(|entity| {
        let name = match entity {
            EntityType::Unknown(entity) => entity.dxf_name.as_str(),
            EntityType::Extended(entity) => {
                entity.data.toolset_record().map_or("ENTITY", |(_, arch)| arch.dxf_name.as_str())
            }
            _ => "ENTITY",
        };
        (name, entity.common().handle)
    });
    let objects = doc.objects.iter().filter(|(_, object)| dwg_skips_object(object, version)).map(
        |(handle, object)| {
            let name = match object {
                ObjectType::Unknown { type_name, .. } => type_name.as_str(),
                other => other.toolset_record().map_or("OBJECT", |(_, arch)| arch.dxf_name.as_str()),
            };
            (name, *handle)
        },
    );
    entities.chain(objects).collect()
}

/// Whether a DWG file of `version` holds every record of `doc`.
pub fn dwg_holds_all(doc: &Document, version: DxfVersion) -> bool {
    !doc.entities().any(|entity| dwg_skips_entity(entity, version))
        && !doc.objects.values().any(|object| dwg_skips_object(object, version))
}

/// A record the DWG writer refuses for `version`: kept only as raw bytes of
/// another version (or none at all, read from DXF), so it has no encoding.
fn raw_dwg_incompatible(raw: bool, source: Option<DxfVersion>, version: DxfVersion) -> bool {
    !raw || source.is_some_and(|source| source != version) || version == DxfVersion::AC1009
}

/// Entities the DWG writer cannot encode for `version`.
pub fn dwg_skips_entity(entity: &EntityType, version: DxfVersion) -> bool {
    match entity {
        EntityType::Unknown(u) => {
            raw_dwg_incompatible(u.raw_dwg_data.is_some(), u.dwg_source_version, version)
        }
        EntityType::Extended(ext) => match &ext.data {
            ExtendedEntityData::Format(format) => raw_dwg_incompatible(
                format.raw_dwg_data.is_some(),
                format.raw_dwg_version,
                version,
            ),
            other => other.toolset_record().is_some_and(|(_, arch)| {
                raw_dwg_incompatible(arch.raw_dwg_data.is_some(), arch.dwg_source_version, version)
            }),
        },
        _ => false,
    }
}

/// Objects the DWG writer cannot encode for `version`.
pub fn dwg_skips_object(object: &ObjectType, version: DxfVersion) -> bool {
    match object {
        ObjectType::Unknown {
            raw_dwg_data,
            raw_dwg_version,
            ..
        } => raw_dwg_incompatible(raw_dwg_data.is_some(), *raw_dwg_version, version),
        other => other.toolset_record().is_some_and(|(_, arch)| {
            raw_dwg_incompatible(arch.raw_dwg_data.is_some(), arch.raw_dwg_version, version)
        }),
    }
}

fn object_owner(object: &ObjectType) -> Handle {
    match object {
        ObjectType::Dictionary(v) => v.owner,
        ObjectType::Layout(v) => v.owner,
        ObjectType::XRecord(v) => v.owner,
        ObjectType::Group(v) => v.owner,
        ObjectType::MLineStyle(v) => v.owner,
        ObjectType::ImageDefinition(v) => v.owner,
        ObjectType::UnderlayDefinition(v) => v.owner_handle,
        ObjectType::PlotSettings(v) => v.owner,
        ObjectType::MultiLeaderStyle(v) => v.owner_handle,
        ObjectType::TableStyle(v) => v.owner_handle,
        ObjectType::TableContent(v) | ObjectType::TableTemplate(v) => v.common.owner_handle,
        ObjectType::Scale(v) => v.owner_handle,
        ObjectType::ObjectContextData(v) => v.owner_handle,
        ObjectType::SortEntitiesTable(v) => v.owner_handle,
        ObjectType::DictionaryVariable(v) => v.owner_handle,
        ObjectType::VisualStyle(v) => v.owner,
        ObjectType::Material(v) => v.owner,
        ObjectType::ImageDefinitionReactor(v) => v.owner,
        ObjectType::GeoData(v) => v.owner,
        ObjectType::SpatialFilter(v) => v.owner,
        ObjectType::RasterVariables(v) => v.owner,
        ObjectType::BookColor(v) => v.owner,
        ObjectType::PlaceHolder(v) => v.owner,
        ObjectType::DictionaryWithDefault(v) => v.owner,
        ObjectType::WipeoutVariables(v) => v.owner,
        ObjectType::BlockVisibilityParameter(v) => v.owner,
        ObjectType::DynamicBlock(v) => v.owner,
        ObjectType::Associative(v) => v.owner,
        ObjectType::ClassObject(v) => v.owner,
        ObjectType::DataObject(v) => v.owner,
        ObjectType::Field(v) => v.owner,
        ObjectType::FieldList(v) => v.owner,
        ObjectType::RegisteredClass(v) => v.owner,
        ObjectType::DgnLineStyle(v) => v.owner,
        ObjectType::ProxyObject(v) => v.owner,
        ObjectType::Unknown { owner, .. } => *owner,
        other => other.toolset_record().map_or(Handle::NULL, |(_, v)| v.owner),
    }
}

/// `dwg`: the DWG version being written, `None` for DXF.
fn collect_omitted_handles(
    doc: &Document,
    dwg: Option<DxfVersion>,
) -> (HashSet<Handle>, HashSet<Handle>) {
    let root_dict_handle = find_root_dict_handle(doc);
    let omitted = if dwg.is_none() {
        records_omitted(doc, doc.version)
    } else {
        HashSet::new()
    };
    let mut non_xref_block_handles = HashSet::new();
    let mut emitted_entity_handles = HashSet::new();
    let mut loft_handles = HashSet::new();

    for br in doc.block_records.iter() {
        if br.flags.is_xref || br.flags.is_xref_overlay {
            continue;
        }
        non_xref_block_handles.insert(br.handle);
        if !br.block_entity_handle.is_null() {
            emitted_entity_handles.insert(br.block_entity_handle);
        }
        if !br.block_end_handle.is_null() {
            emitted_entity_handles.insert(br.block_end_handle);
        }
        for &eh in &br.entity_handles {
            let Some(entity) = doc.get_entity(eh) else {
                continue;
            };
            let skipped = match dwg {
                Some(version) => dwg_skips_entity(entity, version),
                None => dxf_skips_entity(entity, &omitted),
            };
            if skipped {
                continue;
            }
            emitted_entity_handles.insert(eh);
            if let EntityType::Insert(ins) = entity {
                for attr in &ins.attributes {
                    if !attr.common.handle.is_null() {
                        emitted_entity_handles.insert(attr.common.handle);
                    }
                }
            }
            if let EntityType::Surface(surf) = entity {
                if let SurfaceData::Lofted {
                    cross_sections,
                    guide_curves,
                    path_curve,
                    ..
                } = &surf.surface_data
                {
                    for &lh in cross_sections
                        .iter()
                        .chain(guide_curves)
                        .chain(path_curve.iter())
                    {
                        if !lh.is_null() {
                            loft_handles.insert(lh);
                        }
                    }
                }
            }
        }
    }

    for entity in doc.entities() {
        if matches!(entity, EntityType::Block(_) | EntityType::BlockEnd(_))
            && non_xref_block_handles.contains(&entity.common().owner_handle)
        {
            emitted_entity_handles.insert(entity.common().handle);
        }
    }

    let mut omitted_handles = HashSet::new();
    for (handle, obj) in &doc.objects {
        let skipped = match dwg {
            Some(version) => dwg_skips_object(obj, version),
            None => dxf_skips_object(obj, doc, &omitted),
        };
        if *handle != root_dict_handle && skipped {
            omitted_handles.insert(*handle);
        }
    }
    for entity in doc.entities() {
        let handle = entity.common().handle;
        let omitted = match dwg {
            Some(version) => dwg_skips_entity(entity, version),
            None => !emitted_entity_handles.contains(&handle),
        };
        if !handle.is_null() && omitted {
            omitted_handles.insert(handle);
        }
    }

    if omitted_handles.is_empty() {
        return (omitted_handles, loft_handles);
    }

    loop {
        let mut changed = false;
        for (handle, obj) in &doc.objects {
            if *handle == root_dict_handle || omitted_handles.contains(handle) {
                continue;
            }
            let owner = object_owner(obj);
            let should_omit = (!owner.is_null() && omitted_handles.contains(&owner))
                || match obj {
                    ObjectType::Dictionary(dict) => {
                        dict.owner != root_dict_handle
                            && !dict.owner.is_null()
                            && !dict.entries.is_empty()
                            && dict
                                .entries
                                .iter()
                                .all(|(_, target)| omitted_handles.contains(target))
                    }
                    ObjectType::DictionaryWithDefault(dict) => {
                        dict.owner != root_dict_handle
                            && !dict.owner.is_null()
                            && !dict.entries.is_empty()
                            && dict
                                .entries
                                .iter()
                                .all(|(_, target)| omitted_handles.contains(target))
                    }
                    ObjectType::ImageDefinitionReactor(reactor) => {
                        omitted_handles.contains(&reactor.image_handle)
                    }
                    ObjectType::DataObject(data) => matches!(
                        &data.data,
                        DataObjectData::BreakData(b)
                            if b.dimension_reference.is_null()
                                || omitted_handles.contains(&b.dimension_reference)
                    ),
                    _ => false,
                };
            if should_omit {
                omitted_handles.insert(*handle);
                changed = true;
            }
        }
        for entity in doc.entities() {
            let handle = entity.common().handle;
            if omitted_handles.contains(&handle) {
                continue;
            }
            let owner = entity.common().owner_handle;
            if !owner.is_null() && omitted_handles.contains(&owner) {
                omitted_handles.insert(handle);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }

    (omitted_handles, loft_handles)
}

/// Returns `true` if `doc` contains any objects or entities that will be
/// omitted on DXF export and require reference-integrity pruning.
pub fn has_omitted_dxf_records(doc: &Document) -> bool {
    !collect_omitted_handles(doc, None).0.is_empty()
}

fn clean_raw_dxf_handle_codes(
    codes: &mut [(i32, String)],
    omitted_handles: &HashSet<Handle>,
) -> bool {
    let mut modified = false;
    for (code, value) in codes.iter_mut() {
        if matches!(*code, 330..=369 | 390..=399 | 1005) {
            if let Ok(raw) = u64::from_str_radix(value.trim(), 16) {
                if raw != 0 && omitted_handles.contains(&Handle::new(raw)) {
                    *value = "0".to_string();
                    modified = true;
                }
            }
        }
    }
    modified
}

fn sanitize_extended_data(
    xdata: &mut document::xdata::ExtendedData,
    omitted_handles: &HashSet<Handle>,
) {
    let mut records = xdata.records().to_vec();
    let mut changed = false;
    for record in &mut records {
        for value in &mut record.values {
            if let XDataValue::Handle(h) = value {
                if omitted_handles.contains(h) {
                    *h = Handle::NULL;
                    changed = true;
                }
            }
        }
    }
    if changed {
        xdata.clear();
        for record in records {
            xdata.add_record(record);
        }
    }
}

fn clean_entity_common(common: &mut EntityCommon, omitted_handles: &HashSet<Handle>) {
    if common.reactors.iter().any(|h| omitted_handles.contains(h)) {
        common.reactors.retain(|h| !omitted_handles.contains(h));
    }
    if common
        .xdictionary_handle
        .is_some_and(|h| omitted_handles.contains(&h))
    {
        common.xdictionary_handle = None;
    }
    sanitize_extended_data(&mut common.extended_data, omitted_handles);
    if common
        .color_book_handle
        .is_some_and(|h| omitted_handles.contains(&h))
    {
        common.color_book_handle = None;
    }
    if common
        .full_visual_style_handle
        .is_some_and(|h| omitted_handles.contains(&h))
    {
        common.full_visual_style_handle = None;
    }
    if common
        .face_visual_style_handle
        .is_some_and(|h| omitted_handles.contains(&h))
    {
        common.face_visual_style_handle = None;
    }
    if common
        .edge_visual_style_handle
        .is_some_and(|h| omitted_handles.contains(&h))
    {
        common.edge_visual_style_handle = None;
    }
    if common
        .material_handle
        .is_some_and(|h| omitted_handles.contains(&h))
    {
        common.material_handle = None;
    }
    if common
        .plotstyle_handle
        .is_some_and(|h| omitted_handles.contains(&h))
    {
        common.plotstyle_handle = None;
    }
}

/// Prunes records omitted by DXF export (and any child objects/entities
/// transitively owned by them) from a save copy of `doc`, and cleans
/// non-essential references to those omitted handles so the resulting DXF
/// handle graph has no dangling references or orphaned objects.
///
/// Essential references inside surviving native graphs (such as dynamic block
/// evaluation expressions or representation block pointers pointing to
/// non-existent handles) are intentionally left untouched so structural
/// verification continues to reject damaged native graphs.
pub fn prune_omitted_dxf_records(doc: &mut Document) -> bool {
    prune_omitted_records(doc, None)
}

/// The DWG counterpart of [`prune_omitted_dxf_records`]: prunes the records
/// the DWG writer cannot encode for `version` (raw records of another version,
/// or read from DXF with no DWG bytes at all) once the user has agreed to
/// drop them on a Save As (#4379).
pub fn prune_unwritable_dwg_records(doc: &mut Document, version: DxfVersion) -> bool {
    prune_omitted_records(doc, Some(version))
}

fn prune_omitted_records(doc: &mut Document, dwg: Option<DxfVersion>) -> bool {
    let (omitted_handles, loft_handles) = collect_omitted_handles(doc, dwg);
    if omitted_handles.is_empty() {
        return false;
    }

    for handle in &omitted_handles {
        doc.objects.remove(handle);
        doc.object_xdata.remove(handle);
        doc.context_scales.remove(handle);
        doc.block_visibility_params.remove(handle);
        if !loft_handles.contains(handle) {
            let _ = doc.remove_entity_arc(*handle);
        }
    }

    for xdata in doc.object_xdata.values_mut() {
        sanitize_extended_data(xdata, &omitted_handles);
    }

    for br in doc.block_records.iter_mut() {
        br.entity_handles.retain(|h| !omitted_handles.contains(h));
        br.insert_handles.retain(|h| !omitted_handles.contains(h));
    }

    for layer in doc.layers.iter_mut() {
        if omitted_handles.contains(&layer.material) {
            layer.material = Handle::NULL;
        }
        if omitted_handles.contains(&layer.plotstyle_handle) {
            layer.plotstyle_handle = Handle::NULL;
        }
    }

    let surviving_entity_handles: Vec<Handle> = doc.entities().map(|e| e.common().handle).collect();
    for handle in surviving_entity_handles {
        let Some(entity) = doc.get_entity_mut(handle) else {
            continue;
        };
        clean_entity_common(entity.common_mut(), &omitted_handles);
        match entity {
            EntityType::Insert(ins) => {
                for attr in &mut ins.attributes {
                    clean_entity_common(&mut attr.common, &omitted_handles);
                }
            }
            EntityType::Leader(leader) => {
                if omitted_handles.contains(&leader.annotation_handle) {
                    leader.annotation_handle = Handle::NULL;
                }
            }
            EntityType::Hatch(hatch) => {
                for path in &mut hatch.paths {
                    path.boundary_handles
                        .retain(|h| !omitted_handles.contains(h));
                }
            }
            EntityType::Viewport(vp) => {
                vp.frozen_layers.retain(|h| !omitted_handles.contains(h));
                if omitted_handles.contains(&vp.clip_boundary_handle) {
                    vp.clip_boundary_handle = Handle::NULL;
                }
                if omitted_handles.contains(&vp.visual_style_handle) {
                    vp.visual_style_handle = Handle::NULL;
                }
                if omitted_handles.contains(&vp.sun_handle) {
                    vp.sun_handle = Handle::NULL;
                }
            }
            EntityType::Extended(ext) => match &mut ext.data {
                ExtendedEntityData::Proxy(proxy) => {
                    for reference in &mut proxy.object_ids {
                        if omitted_handles.contains(&reference.handle) {
                            reference.handle = Handle::NULL;
                        }
                    }
                }
                ExtendedEntityData::RegisteredClass(reg) => {
                    for prop in &mut reg.properties {
                        if let SemanticPropertyValue::Handle(h) = &mut prop.value {
                            if omitted_handles.contains(h) {
                                *h = Handle::NULL;
                            }
                        }
                    }
                    for reference in &mut reg.object_ids {
                        if omitted_handles.contains(&reference.handle) {
                            reference.handle = Handle::NULL;
                        }
                    }
                }
                _ => {}
            },
            EntityType::Unknown(unknown) => {
                if let Some(codes) = &mut unknown.raw_dxf_codes {
                    clean_raw_dxf_handle_codes(codes, &omitted_handles);
                }
            }
            _ => {}
        }
    }

    for object in doc.objects.values_mut() {
        match object {
            ObjectType::Dictionary(dict) => {
                dict.reactors.retain(|h| !omitted_handles.contains(h));
                if dict
                    .xdictionary_handle
                    .is_some_and(|h| omitted_handles.contains(&h))
                {
                    dict.xdictionary_handle = None;
                }
                let removed_keys: Vec<String> = dict
                    .entries
                    .iter()
                    .filter(|(_, target)| omitted_handles.contains(target))
                    .map(|(key, _)| key.clone())
                    .collect();
                if !removed_keys.is_empty() {
                    dict.entries
                        .retain(|(_, target)| !omitted_handles.contains(target));
                    dict.hard_owner_entries.retain(|key| {
                        !removed_keys
                            .iter()
                            .any(|removed| removed.eq_ignore_ascii_case(key))
                    });
                }
            }
            ObjectType::DictionaryWithDefault(dict) => {
                dict.entries
                    .retain(|(_, target)| !omitted_handles.contains(target));
                if omitted_handles.contains(&dict.default_handle) {
                    dict.default_handle = Handle::NULL;
                }
            }
            ObjectType::XRecord(xrecord) => {
                let mut modified = false;
                let before_reactors = xrecord.reactors.len();
                xrecord.reactors.retain(|h| !omitted_handles.contains(h));
                if xrecord.reactors.len() != before_reactors {
                    modified = true;
                }
                if xrecord
                    .xdictionary_handle
                    .is_some_and(|h| omitted_handles.contains(&h))
                {
                    xrecord.xdictionary_handle = None;
                    modified = true;
                }
                for entry in &mut xrecord.entries {
                    if let XRecordValue::Handle(h) = &mut entry.value {
                        if omitted_handles.contains(h) {
                            *h = Handle::NULL;
                            modified = true;
                        }
                    }
                }
                for reference in &mut xrecord.object_references {
                    if omitted_handles.contains(&reference.handle) {
                        reference.handle = Handle::NULL;
                        modified = true;
                    }
                }
                if modified {
                    xrecord.raw_dwg_data = None;
                    xrecord.raw_dwg_version = None;
                }
            }
            ObjectType::Group(group) => {
                group.entities.retain(|h| !omitted_handles.contains(h));
            }
            ObjectType::SortEntitiesTable(table) => {
                let to_remove: Vec<Handle> = table
                    .entries()
                    .filter_map(|entry| {
                        omitted_handles
                            .contains(&entry.entity_handle)
                            .then_some(entry.entity_handle)
                    })
                    .collect();
                if !to_remove.is_empty() {
                    for eh in to_remove {
                        table.remove_entry(eh);
                    }
                    table.raw_dxf_codes = None;
                    table.raw_dxf_version = None;
                }
            }
            ObjectType::RegisteredClass(reg) => {
                let mut modified = false;
                let before_reactors = reg.reactors.len();
                reg.reactors.retain(|h| !omitted_handles.contains(h));
                if reg.reactors.len() != before_reactors {
                    modified = true;
                }
                if reg
                    .xdictionary_handle
                    .is_some_and(|h| omitted_handles.contains(&h))
                {
                    reg.xdictionary_handle = None;
                    modified = true;
                }
                for prop in &mut reg.properties {
                    if let SemanticPropertyValue::Handle(h) = &mut prop.value {
                        if omitted_handles.contains(h) {
                            *h = Handle::NULL;
                            modified = true;
                        }
                    }
                }
                for reference in &mut reg.object_ids {
                    if omitted_handles.contains(&reference.handle) {
                        reference.handle = Handle::NULL;
                        modified = true;
                    }
                }
                if modified {
                    reg.raw_dwg_data = None;
                    reg.raw_dwg_version = None;
                }
            }
            ObjectType::ProxyObject(proxy) => {
                proxy.reactors.retain(|h| !omitted_handles.contains(h));
                if proxy
                    .xdictionary_handle
                    .is_some_and(|h| omitted_handles.contains(&h))
                {
                    proxy.xdictionary_handle = None;
                }
                for reference in &mut proxy.object_ids {
                    if omitted_handles.contains(&reference.handle) {
                        reference.handle = Handle::NULL;
                    }
                }
                if !proxy.dxf_data.is_empty() {
                    clean_raw_dxf_handle_codes(&mut proxy.dxf_data, &omitted_handles);
                }
            }
            ObjectType::DataObject(data) => {
                data.reactors.retain(|h| !omitted_handles.contains(h));
                if data
                    .xdictionary_handle
                    .is_some_and(|h| omitted_handles.contains(&h))
                {
                    data.xdictionary_handle = None;
                }
                match &mut data.data {
                    DataObjectData::IdBuffer(buf) => {
                        buf.object_ids.retain(|h| !omitted_handles.contains(h));
                    }
                    DataObjectData::LayerIndex(idx) => {
                        idx.entries
                            .retain(|e| !omitted_handles.contains(&e.id_buffer));
                    }
                    DataObjectData::TableGeometry(geom) => {
                        for cell in &mut geom.cells {
                            if omitted_handles.contains(&cell.table_geometry) {
                                cell.table_geometry = Handle::NULL;
                            }
                        }
                    }
                    _ => {}
                }
            }
            ObjectType::ClassObject(cls) => {
                cls.reactors.retain(|h| !omitted_handles.contains(h));
                if cls
                    .xdictionary_handle
                    .is_some_and(|h| omitted_handles.contains(&h))
                {
                    cls.xdictionary_handle = None;
                }
                match &mut cls.data {
                    ClassObjectData::ObjectDataDictionary(dict) => {
                        dict.entries.retain(|(_, h)| !omitted_handles.contains(h));
                    }
                    ClassObjectData::SpatialIndex(idx) => {
                        idx.indexed_objects.retain(|h| !omitted_handles.contains(h));
                    }
                    ClassObjectData::PartialViewingIndex(idx) => {
                        idx.entries.retain(|e| !omitted_handles.contains(&e.object));
                    }
                    ClassObjectData::SectionManager(mgr) => {
                        mgr.sections.retain(|h| !omitted_handles.contains(h));
                    }
                    ClassObjectData::SectionSettings(settings) => {
                        for item in &mut settings.types {
                            item.sources.retain(|h| !omitted_handles.contains(h));
                            if omitted_handles.contains(&item.destination_block) {
                                item.destination_block = Handle::NULL;
                            }
                        }
                    }
                    ClassObjectData::LightList(list) => {
                        list.lights.retain(|e| !omitted_handles.contains(&e.handle));
                    }
                    ClassObjectData::ContextDataManager(mgr) => {
                        if omitted_handles.contains(&mgr.object_context) {
                            mgr.object_context = Handle::NULL;
                        }
                        for sub in &mut mgr.sub_managers {
                            if omitted_handles.contains(&sub.handle) {
                                sub.handle = Handle::NULL;
                            }
                            sub.entries.retain(|e| !omitted_handles.contains(&e.item));
                        }
                    }
                    ClassObjectData::ViewRepModelSpaceViewSelectionSet(sel) => {
                        sel.entities.retain(|h| !omitted_handles.contains(h));
                    }
                    ClassObjectData::DataTable(table) => {
                        for col in &mut table.columns {
                            for row in &mut col.rows {
                                if omitted_handles.contains(&row.handle) {
                                    row.handle = Handle::NULL;
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            ObjectType::Layout(layout) => {
                layout.reactors.retain(|h| !omitted_handles.contains(h));
                if layout
                    .xdictionary_handle
                    .is_some_and(|h| omitted_handles.contains(&h))
                {
                    layout.xdictionary_handle = None;
                }
                layout.viewports.retain(|h| !omitted_handles.contains(h));
                if omitted_handles.contains(&layout.viewport) {
                    layout.viewport = Handle::NULL;
                }
                if omitted_handles.contains(&layout.plot_view_handle) {
                    layout.plot_view_handle = Handle::NULL;
                }
                if omitted_handles.contains(&layout.visual_style_handle) {
                    layout.visual_style_handle = Handle::NULL;
                }
            }
            ObjectType::PlotSettings(settings) => {
                settings.reactors.retain(|h| !omitted_handles.contains(h));
                if settings
                    .xdictionary_handle
                    .is_some_and(|h| omitted_handles.contains(&h))
                {
                    settings.xdictionary_handle = None;
                }
                if omitted_handles.contains(&settings.plot_view_handle) {
                    settings.plot_view_handle = Handle::NULL;
                }
                if omitted_handles.contains(&settings.visual_style_handle) {
                    settings.visual_style_handle = Handle::NULL;
                }
            }
            ObjectType::ImageDefinition(imagedef) => {
                imagedef.reactors.retain(|h| !omitted_handles.contains(h));
            }
            ObjectType::UnderlayDefinition(def) => {
                def.reactors.retain(|h| !omitted_handles.contains(h));
            }
            ObjectType::ObjectContextData(ctx) => {
                ctx.reactors.retain(|h| !omitted_handles.contains(h));
                if ctx
                    .xdictionary_handle
                    .is_some_and(|h| omitted_handles.contains(&h))
                {
                    ctx.xdictionary_handle = None;
                }
                if let ObjectContextKind::Dim(dim) = &mut ctx.kind {
                    if omitted_handles.contains(&dim.block) {
                        dim.block = Handle::NULL;
                    }
                }
            }
            ObjectType::VisualStyle(vs) => {
                vs.reactors.retain(|h| !omitted_handles.contains(h));
                if vs
                    .xdictionary_handle
                    .is_some_and(|h| omitted_handles.contains(&h))
                {
                    vs.xdictionary_handle = None;
                }
            }
            ObjectType::Material(mat) => {
                mat.reactors.retain(|h| !omitted_handles.contains(h));
                if mat
                    .xdictionary_handle
                    .is_some_and(|h| omitted_handles.contains(&h))
                {
                    mat.xdictionary_handle = None;
                }
            }
            ObjectType::GeoData(geo) => {
                geo.reactors.retain(|h| !omitted_handles.contains(h));
                if geo
                    .xdictionary_handle
                    .is_some_and(|h| omitted_handles.contains(&h))
                {
                    geo.xdictionary_handle = None;
                }
            }
            ObjectType::DynamicBlock(dyn_obj) => {
                dyn_obj.reactors.retain(|h| !omitted_handles.contains(h));
                if dyn_obj
                    .xdictionary_handle
                    .is_some_and(|h| omitted_handles.contains(&h))
                {
                    dyn_obj.xdictionary_handle = None;
                }
            }
            ObjectType::Associative(assoc) => {
                assoc.reactors.retain(|h| !omitted_handles.contains(h));
                if assoc
                    .xdictionary_handle
                    .is_some_and(|h| omitted_handles.contains(&h))
                {
                    assoc.xdictionary_handle = None;
                }
            }
            ObjectType::Field(field) => {
                field.child_fields.retain(|h| !omitted_handles.contains(h));
                field
                    .referenced_objects
                    .retain(|h| !omitted_handles.contains(h));
            }
            ObjectType::FieldList(list) => {
                list.fields.retain(|h| !omitted_handles.contains(h));
            }
            ObjectType::DgnLineStyle(dgn) => {
                dgn.reactors.retain(|h| !omitted_handles.contains(h));
                if dgn
                    .xdictionary_handle
                    .is_some_and(|h| omitted_handles.contains(&h))
                {
                    dgn.xdictionary_handle = None;
                }
            }
            ObjectType::TableContent(table) | ObjectType::TableTemplate(table) => {
                clean_entity_common(&mut table.common, &omitted_handles);
            }
            ObjectType::Unknown { raw_dxf_codes, .. } => {
                if let Some(codes) = raw_dxf_codes {
                    clean_raw_dxf_handle_codes(codes, &omitted_handles);
                }
            }
            ObjectType::BlockVisibilityParameter(_)
            | ObjectType::MLineStyle(_)
            | ObjectType::MultiLeaderStyle(_)
            | ObjectType::TableStyle(_)
            | ObjectType::Scale(_)
            | ObjectType::DictionaryVariable(_)
            | ObjectType::ImageDefinitionReactor(_)
            | ObjectType::SpatialFilter(_)
            | ObjectType::RasterVariables(_)
            | ObjectType::BookColor(_)
            | ObjectType::PlaceHolder(_)
            | ObjectType::WipeoutVariables(_) => {}
            other => {
                if let Some(codes) = other
                    .toolset_record_mut()
                    .and_then(|(_, arch)| arch.raw_dxf_codes.as_mut())
                {
                    clean_raw_dxf_handle_codes(codes, &omitted_handles);
                }
            }
        }
    }

    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A dynamic block's purge preventer and its extension dictionary entry,
    /// the way `src/scene/block_authoring.rs` creates them.
    fn document_with_purge_preventer() -> (Document, Handle, Handle) {
        use document::objects::{BlockRepresentationData, DynamicBlockData, DynamicBlockObject};
        use document::tables::BlockRecord;
        let mut doc = Document::new();
        let mut record = BlockRecord::new("PP_BLOCK");
        record.handle = doc.allocate_handle();
        record.block_entity_handle = doc.allocate_handle();
        record.block_end_handle = doc.allocate_handle();
        let block = record.handle;
        doc.block_records.add(record).unwrap();
        let dictionary = doc.ensure_extension_dictionary(block);
        let preventer = doc.allocate_handle();
        let mut object = DynamicBlockObject::new(
            "ACDB_DYNAMICBLOCKPURGEPREVENTER_VERSION",
            "AcDbDynamicBlockPurgePreventer",
        );
        object.handle = preventer;
        object.owner = dictionary;
        object.reactors.push(dictionary);
        object.data = DynamicBlockData::Representation(BlockRepresentationData { flags: 1, block });
        doc.objects
            .insert(preventer, ObjectType::DynamicBlock(object));
        if let Some(ObjectType::Dictionary(entries)) = doc.objects.get_mut(&dictionary) {
            entries.add_entry("AcDbDynamicBlockRoundTripPurgePreventer", preventer);
        }
        (doc, dictionary, preventer)
    }

    #[test]
    fn dxf_save_copy_keeps_a_dynamic_block_purge_preventer() {
        let (mut doc, dictionary, preventer) = document_with_purge_preventer();
        let before = doc.clone();
        prune_omitted_dxf_records(&mut doc);
        assert!(
            doc.objects.contains_key(&preventer),
            "the purge preventer was pruned from the DXF save copy"
        );
        match doc.objects.get(&dictionary) {
            Some(ObjectType::Dictionary(entries)) => assert!(
                entries.entries.iter().any(|(key, handle)| {
                    key == "AcDbDynamicBlockRoundTripPurgePreventer" && *handle == preventer
                }),
                "the dictionary entry was pruned: {:?}",
                entries.entries
            ),
            other => panic!("the extension dictionary was pruned: {other:?}"),
        }
        assert_eq!(doc, before);
        assert!(!has_omitted_dxf_records(&doc));
    }

    #[test]
    fn dynamic_block_records_are_not_classified_as_omitted() {
        use document::objects::{BlockRepresentationData, DynamicBlockData, DynamicBlockObject};
        let doc = Document::new();
        for (dxf_name, class) in [
            (
                "ACDB_DYNAMICBLOCKPURGEPREVENTER_VERSION",
                "AcDbDynamicBlockPurgePreventer",
            ),
            (
                "ACDB_BLOCKREPRESENTATION_DATA",
                "AcDbBlockRepresentationData",
            ),
        ] {
            let mut object = DynamicBlockObject::new(dxf_name, class);
            object.data = DynamicBlockData::Representation(BlockRepresentationData {
                flags: 1,
                block: Handle::NULL,
            });
            assert!(
                !dxf_skips_object(&ObjectType::DynamicBlock(object), &doc, &HashSet::new()),
                "{dxf_name}"
            );
        }
    }

    #[test]
    fn image_reactors_retain_their_surviving_entity_owner() {
        let mut doc = Document::new();
        let image = doc
            .add_entity(EntityType::RasterImage(
                Box::new(document::entities::RasterImage::new(
                    "synthetic.png",
                    document::types::Vector3::ZERO,
                    8.,
                    8.,
                )),
            ))
            .unwrap();
        let handle = doc.allocate_handle();
        let mut reactor = document::objects::ImageDefinitionReactor::new(image);
        reactor.handle = handle;
        reactor.owner = image;
        doc.objects
            .insert(handle, ObjectType::ImageDefinitionReactor(reactor));
        let before = doc.clone();
        assert!(!has_omitted_dxf_records(&doc));
        assert!(!prune_omitted_dxf_records(&mut doc));
        assert_eq!(doc, before);
    }

    #[test]
    fn removing_a_default_does_not_select_an_unrelated_dictionary_entry() {
        let mut doc = Document::new();
        let root = find_root_dict_handle(&doc);
        let dictionary = doc.allocate_handle();
        let removed = doc.allocate_handle();
        let retained = doc.allocate_handle();
        let mut placeholder = document::objects::PlaceHolder::default();
        placeholder.handle = retained;
        placeholder.owner = dictionary;
        doc.objects
            .insert(retained, ObjectType::PlaceHolder(placeholder));
        doc.objects.insert(
            removed,
            ObjectType::Unknown {
                type_name: "SYNTHETIC_RAW_OBJECT".into(),
                handle: removed,
                owner: dictionary,
                raw_dxf_codes: None,
                raw_dwg_data: Some(vec![0]),
                raw_dwg_handle_bits: 0,
                raw_dwg_version: Some(document::DxfVersion::AC1032),
            },
        );
        let mut value = document::objects::DictionaryWithDefault::default();
        value.handle = dictionary;
        value.owner = root;
        value.entries = vec![("removed".into(), removed), ("retained".into(), retained)];
        value.default_handle = removed;
        doc.objects
            .insert(dictionary, ObjectType::DictionaryWithDefault(value));
        assert!(prune_omitted_dxf_records(&mut doc));
        let ObjectType::DictionaryWithDefault(value) = &doc.objects[&dictionary] else {
            panic!()
        };
        assert_eq!(value.default_handle, Handle::NULL);
        assert_eq!(value.entries, vec![("retained".into(), retained)]);
    }

    /// An object only its application can read goes into a DXF as a proxy
    /// object: neither pruned from the copy that is saved nor reported lost.
    #[test]
    fn an_applications_object_goes_along_to_dxf() {
        use document::objects::{ProxyObject, ProxyPayload};
        let mut doc = Document::new();
        let mut class = document::classes::DxfClass::new("SPDSDATACONTAINER", "mcsDbDataContainer");
        class.application_name = "nanoCAD".to_string();
        doc.classes.add_or_update(class);
        let class_id = doc.classes.get_by_name("SPDSDATACONTAINER").unwrap().class_number;
        let handle = doc.allocate_handle();
        let proxy = ProxyObject {
            handle,
            owner: find_root_dict_handle(&doc),
            proxy_id: 499,
            class_id: i32::from(class_id),
            dwg_version: 33,
            payload: ProxyPayload::from_bytes(&[0x12, 0x34]),
            ..Default::default()
        };
        doc.objects.insert(handle, ObjectType::ProxyObject(Box::new(proxy)));
        let bytes = document::DwgWriter::write_to_vec(&doc).unwrap();
        let mut doc = document::DwgReader::from_stream(std::io::Cursor::new(bytes)).read().unwrap();
        assert!(matches!(doc.objects[&handle], ObjectType::Unknown { raw_dxf_codes: None, .. }));

        assert!(records_lost_in_dxf(&doc, DxfVersion::AC1032).is_empty());
        prune_omitted_dxf_records(&mut doc);
        assert!(doc.objects.contains_key(&handle));
        let lost = records_lost_in_dxf(&doc, DxfVersion::AC1009);
        assert!(lost.contains(&("SPDSDATACONTAINER", handle)), "{lost:?}");
    }
}
