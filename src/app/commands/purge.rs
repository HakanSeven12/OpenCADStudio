//! PURGE's choice of what can go: one pass over a drawing, shared by the
//! command and the Purge dialog.

use crate::app::style_ops::{style_in_use, StyleKind};
use document::objects::ObjectType;
use document::{Document, EntityType, Handle};
pub(crate) use crate::ui::window::purge::{BLOCKS, DIM_STYLES, EMPTY_TEXT, GROUPS, KINDS, LAYERS, LINETYPES, MATERIALS, MLEADER_STYLES, MLINE_STYLES, REGAPPS, TABLE_STYLES, TEXT_STYLES, ZERO_LENGTH};

/// The style kind a style purge kind removes through the style managers'
/// shared storage.
pub(crate) fn style_kind(kind: usize) -> Option<StyleKind> {
    Some(match kind {
        DIM_STYLES => StyleKind::Dim,
        MLEADER_STYLES => StyleKind::MLeader,
        TABLE_STYLES => StyleKind::Table,
        MLINE_STYLES => StyleKind::MLine,
        _ => return None,
    })
}

/// The handle in an entity item's `TYPE HANDLE` name.
pub(crate) fn item_handle(name: &str) -> Option<Handle> {
    let hex = name.rsplit(' ').next()?;
    u64::from_str_radix(hex, 16).ok().map(Handle::new)
}

/// Xref-dependent records (`Xref|Name`) belong to the xref and come back
/// with its next reload, so they are never purged, also when the xref did
/// not resolve and nothing in the host draws on them (#1929). Blocks get
/// the same rule in `block_service::protected_reason`.
fn xref_dependent(name: &str, flagged: bool) -> bool {
    flagged || name.contains('|')
}

/// The attributes of every block insert.
fn insert_attributes(doc: &Document) -> impl Iterator<Item = &document::entities::AttributeEntity> {
    doc.entities()
        .filter_map(|e| match e {
            document::EntityType::Insert(ins) => Some(ins.attributes.iter()),
            _ => None,
        })
        .flatten()
}

/// The layers nothing is drawn on.
fn unused_layers(doc: &Document) -> Vec<String> {
    let used_layers: rustc_hash::FxHashSet<String> = doc
        .entities()
        .map(|e| e.common())
        .chain(insert_attributes(doc).map(|a| &a.common))
        .filter_map(|common| {
            let name = &common.layer;
            if name.is_empty() {
                None
            } else {
                Some(name.to_uppercase())
            }
        })
        // The current layer is never purged, empty or not.
        .chain(std::iter::once(
            doc.header.current_layer_name.to_uppercase(),
        ))
        .collect();
    doc.layers
        .iter()
        .filter(|l| {
            l.name != "0"
                && !xref_dependent(&l.name, l.flags.xref_dependent)
                && !used_layers.contains(&l.name.to_uppercase())
        })
        .map(|l| l.name.clone())
        .collect()
}

/// The text styles nothing uses.
fn unused_text_styles(doc: &Document) -> Vec<String> {
    // Text styles: entity references plus every dimension
    // style's DIMTXSTY — a style only a dimstyle uses is not
    // purgeable.
    let used_text_styles: rustc_hash::FxHashSet<String> = doc
        .entities()
        .filter_map(|e| match e {
            document::EntityType::Text(t) => Some(t.style.clone()),
            document::EntityType::MText(t) => Some(t.style.clone()),
            document::EntityType::AttributeDefinition(a) => Some(a.text_style.clone()),
            document::EntityType::AttributeEntity(a) => Some(a.text_style.clone()),
            _ => None,
        })
        .chain(insert_attributes(doc).map(|a| a.text_style.clone()))
        .chain(std::iter::once(doc.header.current_text_style_name.clone()))
        .chain(doc.dim_styles.iter().map(|ds| ds.dimtxsty.clone()))
        .filter(|s| !s.is_empty())
        .map(|s| s.to_uppercase())
        .collect();
    // Complex linetypes reach their text and shape styles by handle.
    let linetype_styles: rustc_hash::FxHashSet<document::Handle> = doc
        .line_types
        .iter()
        .flat_map(|lt| lt.elements.iter())
        .filter_map(|element| element.complex.as_ref())
        .map(|complex| complex.style_handle)
        .collect();
    // Multileaders and their styles, and table styles, reach
    // their text styles by handle (a table style also by name).
    let object_text_styles: rustc_hash::FxHashSet<document::Handle> = {
        let leaders = doc.entities().filter_map(|e| match e {
            document::EntityType::MultiLeader(m) => Some(m),
            _ => None,
        });
        leaders
            .flat_map(|m| [m.text_style_handle, m.context.text_style_handle])
            .chain(doc.objects.values().flat_map(|o| {
                match o {
                    document::objects::ObjectType::MultiLeaderStyle(style) => {
                        vec![style.text_style_handle]
                    }
                    document::objects::ObjectType::TableStyle(style) => [
                        &style.data_row_style,
                        &style.header_row_style,
                        &style.title_row_style,
                    ]
                    .iter()
                    .map(|row| row.text_style_handle)
                    .collect(),
                    _ => vec![],
                }
            }))
            .flatten()
            .filter(|h| !h.is_null())
            .collect()
    };
    let table_style_text_styles: rustc_hash::FxHashSet<String> = doc
        .objects
        .values()
        .filter_map(|o| match o {
            document::objects::ObjectType::TableStyle(style) => Some(&**style),
            _ => None,
        })
        .flat_map(|style| {
            [
                &style.data_row_style,
                &style.header_row_style,
                &style.title_row_style,
            ]
        })
        .filter(|row| !row.text_style_name.is_empty())
        .map(|row| row.text_style_name.to_uppercase())
        .collect();
    doc.text_styles
        .iter()
        // Unnamed shape-file records serve complex linetypes
        // and are never listed for purging.
        .filter(|s| {
            !s.name.is_empty()
                && !s.is_shape_file
                && !s.name.eq_ignore_ascii_case("Standard")
                && !xref_dependent(&s.name, s.xref_dependent)
                && !used_text_styles.contains(&s.name.to_uppercase())
                && !linetype_styles.contains(&s.handle)
                && !object_text_styles.contains(&s.handle)
                && !table_style_text_styles.contains(&s.name.to_uppercase())
        })
        .map(|s| s.name.clone())
        .collect()
}

/// The linetypes nothing uses.
fn unused_linetypes(doc: &Document) -> Vec<String> {
    // The shared service's scan, so PURGE and a linetype delete agree.
    let used_linetypes = crate::scene::linetype_service::LinetypeUsage::of(doc);
    let standard = ["Continuous", "ByLayer", "ByBlock"];
    doc.line_types
        .iter()
        .filter(|lt| {
            !standard.iter().any(|s| s.eq_ignore_ascii_case(&lt.name))
                && !xref_dependent(&lt.name, lt.xref_dependent)
                && !used_linetypes.contains(lt)
        })
        .map(|lt| lt.name.clone())
        .collect()
}

/// The materials no object or layer uses.
fn unused_materials(doc: &Document) -> Vec<String> {
    let used: rustc_hash::FxHashSet<Handle> = doc
        .entities()
        .filter_map(|e| e.common().material_handle)
        .chain(doc.layers.iter().map(|l| l.material))
        .chain(doc.entities().flat_map(crate::entities::acis_import::materials_named))
        .collect();
    doc.objects
        .values()
        .filter_map(|o| match o {
            ObjectType::Material(m)
                if !used.contains(&m.handle)
                    && !["Global", "ByLayer", "ByBlock"]
                        .iter()
                        .any(|b| b.eq_ignore_ascii_case(&m.name)) =>
            {
                Some(m.name.clone())
            }
            _ => None,
        })
        .collect()
}

/// Zero-length geometry and empty text of the layouts, added to the lists of
/// their kinds.
fn list_empty_objects(doc: &Document, wanted: [bool; KINDS], lists: &mut [Vec<String>; KINDS]) {
    let spaces: rustc_hash::FxHashSet<Handle> = doc
        .block_records
        .iter()
        .filter(|br| matches!(doc.objects.get(&br.layout), Some(ObjectType::Layout(_))))
        .map(|br| br.handle)
        .collect();
    const TOL: f64 = 1e-10;
    for e in doc
        .entities()
        .filter(|e| spaces.contains(&e.common().owner_handle))
    {
        let (kind, label) = match e {
            EntityType::Line(l) if (l.end - l.start).length() <= TOL => (ZERO_LENGTH, "LINE"),
            EntityType::Arc(a) if a.radius.abs() <= TOL => (ZERO_LENGTH, "ARC"),
            EntityType::Circle(c) if c.radius.abs() <= TOL => (ZERO_LENGTH, "CIRCLE"),
            EntityType::LwPolyline(p)
                if p.vertices
                    .windows(2)
                    .all(|w| (w[1].location - w[0].location).length() <= TOL) =>
            {
                (ZERO_LENGTH, "LWPOLYLINE")
            }
            EntityType::Text(t) if t.value.trim().is_empty() => (EMPTY_TEXT, "TEXT"),
            EntityType::MText(t) if t.value.trim().is_empty() => (EMPTY_TEXT, "MTEXT"),
            _ => continue,
        };
        if wanted[kind] {
            lists[kind].push(format!("{label} {:X}", e.common().handle));
        }
    }
}

/// What one PURGE pass removes from `doc`, per kind, for the kinds `wanted`
/// turns on. Removing blocks can free what only they used, so a full purge
/// repeats passes until one finds nothing. `active_mleader` is the session's
/// current multileader style, which is kept.
pub(crate) fn purge_pass(
    doc: &Document,
    open_edits: &[Handle],
    wanted: [bool; KINDS],
    active_mleader: &str,
) -> [Vec<String>; KINDS] {
    let mut lists: [Vec<String>; KINDS] = Default::default();
    if wanted[LAYERS] {
        lists[LAYERS] = unused_layers(doc);
    }
    if wanted[TEXT_STYLES] {
        lists[TEXT_STYLES] = unused_text_styles(doc);
    }
    if wanted[LINETYPES] {
        lists[LINETYPES] = unused_linetypes(doc);
    }
    // Remove blocks nothing references any more. The shared
    // service decides what qualifies — layout/xref/dynamic
    // records and open BEDIT sessions are protected, and so is
    // every reference kind — so a purge and a delete give the
    // same answer.
    if wanted[BLOCKS] {
        lists[BLOCKS] = crate::scene::block_service::purge_candidates(doc, open_edits);
    }

    // Styles: what the style managers would let you delete.
    let keep = |name: &str| name.eq_ignore_ascii_case("Standard") || name.contains('|');
    if wanted[DIM_STYLES] {
        let names: Vec<String> = doc.dim_styles.iter().map(|s| s.name.clone()).collect();
        lists[DIM_STYLES] = names
            .iter()
            .filter(|name| {
                // A style's overrides (`NAME$0`) go first; it follows on the
                // next pass.
                let children = format!("{}$", name.to_uppercase());
                !keep(name)
                    && !names
                        .iter()
                        .any(|n| n.to_uppercase().starts_with(&children))
                    && !style_in_use(doc, StyleKind::Dim, name, active_mleader)
            })
            .cloned()
            .collect();
    }
    for (kind, style) in [
        (MLEADER_STYLES, StyleKind::MLeader),
        (TABLE_STYLES, StyleKind::Table),
        (MLINE_STYLES, StyleKind::MLine),
    ] {
        if !wanted[kind] {
            continue;
        }
        lists[kind] = doc
            .objects
            .values()
            .filter_map(|o| match (kind, o) {
                (MLEADER_STYLES, ObjectType::MultiLeaderStyle(s)) => Some(s.name.clone()),
                (TABLE_STYLES, ObjectType::TableStyle(s)) => Some(s.name.clone()),
                (MLINE_STYLES, ObjectType::MLineStyle(s)) => Some(s.name.clone()),
                _ => None,
            })
            .filter(|name| !keep(name) && !style_in_use(doc, style, name, active_mleader))
            .collect();
    }

    // Groups with no member left in the drawing.
    if wanted[GROUPS] {
        lists[GROUPS] = doc
            .objects
            .values()
            .filter_map(|o| match o {
                ObjectType::Group(g) if g.entities.iter().all(|h| doc.get_entity(*h).is_none()) => {
                    Some(g.name.clone())
                }
                _ => None,
            })
            .collect();
    }

    // Materials no object or layer uses; the three built-in ones stay.
    if wanted[MATERIALS] {
        lists[MATERIALS] = unused_materials(doc);
    }

    if wanted[REGAPPS] {
        lists[REGAPPS] = regapp_candidates(doc)
            .map(|(_, name)| name.to_owned())
            .collect();
    }

    // Zero-length geometry and empty text, on a model or sheet layout.
    if wanted[ZERO_LENGTH] || wanted[EMPTY_TEXT] {
        list_empty_objects(doc, wanted, &mut lists);
    }
    lists
}

/// Each unused APPID contributes its handle once. Records can share a handle,
/// so a single active user must protect every record with that handle.
/// Use the table order for both the dialog and the command's removal indices.
pub(super) fn regapp_candidates(doc: &Document) -> impl Iterator<Item = (usize, &str)> {
    let mut users = rustc_hash::FxHashMap::<Handle, usize>::default();
    for app in doc.app_ids.iter() {
        *users.entry(app.handle).or_default() += 1;
    }
    for handle in doc.unused_app_ids() {
        if let Some(count) = users.get_mut(&handle) {
            *count -= 1;
        }
    }
    doc.app_ids
        .iter()
        .enumerate()
        .filter_map(move |(index, app)| {
            (users[&app.handle] == 0 && !app.name.contains('|'))
                .then_some((index, app.name.as_str()))
        })
}

/// Copy survivors in file order instead of shifting the table after each
/// removal. The indices come from regapp_candidates in ascending order.
pub(super) fn remove_regapps(doc: &mut Document, indices: &[usize]) -> usize {
    if indices.is_empty() {
        return 0;
    }
    let mut removed = indices.iter().copied().peekable();
    let mut kept = document::tables::Table::with_handle(doc.app_ids.handle());
    let mut retired = rustc_hash::FxHashSet::default();
    for (index, app) in doc.app_ids.iter().enumerate() {
        if removed.next_if_eq(&index).is_none() {
            kept.add_allow_duplicate(app.clone());
        } else if doc.object_xdata.contains_key(&app.handle) {
            retired.insert(app.handle);
        }
    }

    // A retired registration can itself carry XDATA naming a second one.
    // Drop its structured and verbatim data while the names still resolve.
    // A record left by the name filter may still own the same metadata.
    if !retired.is_empty() {
        for app in kept.iter() {
            retired.remove(&app.handle);
        }
        for handle in retired {
            if let Some(data) = doc.object_xdata.remove(&handle) {
                for record in data.records() {
                    doc.remove_object_xdata_record(handle, &record.application_name);
                }
            }
        }
    }
    let count = doc.app_ids.len() - kept.len();
    doc.app_ids = kept;
    count
}

#[cfg(test)]
mod tests;
