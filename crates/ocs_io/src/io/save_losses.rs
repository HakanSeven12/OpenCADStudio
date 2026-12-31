//! What a drawing loses when it is saved in a given format and version.

use super::*;

/// Drawing properties (`SummaryInfo`, the DWGPROPS dialog) that saving to
/// `version` would silently drop. DWG R2000 and older write no SummaryInfo
/// section at all; DXF R2000 and older write no `$TITLE`…`$CUSTOMPROPERTY`
/// header variables. The hyperlink base (summary value, else
/// `header_hyperlink_base`) has its own place: DXF `$HYPERLINKBASE` from R2000
/// and the DWG R2000 header copy, so it is lost by DXF R14 and older, by DWG
/// R14 and older, and by DWG R2000 only when the header copy is empty.
/// Counts the filled-in fields plus every custom property; `0` means the save
/// loses nothing. "Last saved by" is not counted: it is stamped, not authored,
/// and would otherwise ask on every save of a drawing nobody filled in.
pub fn drawing_properties_lost_on_save(
    info: &document::document::SummaryInfo,
    header_hyperlink_base: &str,
    version: document::DxfVersion,
    is_dxf: bool,
) -> usize {
    if version >= document::DxfVersion::AC1018 {
        return 0;
    }
    let mut lost = [
        &info.title,
        &info.subject,
        &info.author,
        &info.keywords,
        &info.comments,
        &info.revision_number,
    ]
    .iter()
    .filter(|value| !value.is_empty())
    .count()
        + info.custom_properties.len();
    let base_lost = if info.hyperlink_base.is_empty() && header_hyperlink_base.is_empty() {
        false
    } else if version < document::DxfVersion::AC1015 {
        true
    } else {
        !is_dxf && header_hyperlink_base.is_empty()
    };
    lost += usize::from(base_lost);
    lost
}

/// Count of unsupported "raw passthrough" objects/entities — AEC / application
/// objects with no native representation, kept only as verbatim source-version
/// bytes — that would be DROPPED when saving `doc` to `target_version` (or to
/// DXF). Returns 0 for a same-version DWG save, where they round-trip verbatim.
/// Used to warn the user before a lossy Save-As.
///
/// Also counts binary proxies losing text in pre-2007 DXF output and
/// OLE2FRAMEs read from a file whose embedded compound file was
/// changed: the writer then rebuilds it, and other DWG readers can reject the
/// rebuilt object and drop the frame (#2862), whatever the target.
pub fn dropped_on_save_count(
    doc: &document::Document,
    target_version: document::DxfVersion,
    is_dxf: bool,
) -> usize {
    dropped_on_save(doc, target_version, is_dxf).len()
}

/// A record a save leaves out: its type, as its class names it, and its handle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DroppedRecord {
    pub kind: String,
    pub handle: document::Handle,
}

impl std::fmt::Display for DroppedRecord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} {:X}", self.kind, self.handle.value())
    }
}

/// The records [`dropped_on_save_count`] counts.
pub fn dropped_on_save(
    doc: &document::Document,
    target_version: document::DxfVersion,
    is_dxf: bool,
) -> Vec<DroppedRecord> {
    let named = |records: Vec<(&str, document::Handle)>| -> Vec<DroppedRecord> {
        records
            .into_iter()
            .map(|(kind, handle)| DroppedRecord { kind: kind.to_owned(), handle })
            .collect()
    };
    let rebuilt_ole = doc
        .entities()
        .filter(|entity| is_rebuilt_ole(entity))
        .map(|entity| ("OLE2FRAME", entity.common().handle))
        .collect();
    let mut dropped = if is_dxf {
        named(ocs_save::records_lost_in_dxf(doc, target_version))
    } else if doc.dwg_source_version == Some(target_version) {
        Vec::new()
    } else {
        let mut dropped = named(ocs_save::records_lost_in_dwg(doc, target_version));
        if !dropped.is_empty() {
            // Toolset records take the form of the version when their class is known.
            let mut converted = doc.clone();
            converted.version = writable_version(target_version);
            convert_toolset_records(&mut converted);
            dropped = named(ocs_save::records_lost_in_dwg(&converted, target_version));
        }
        dropped
    };
    // A proxy can survive a pre-2007 DXF conversion but lose its separate
    // text stream. Include the affected handles in all save and export checks.
    if is_dxf && writable_version(target_version) < document::DxfVersion::AC1021 {
        use document::entities::ExtendedEntityData;
        use document::objects::ObjectType;
        let mut seen: std::collections::HashSet<_> = dropped.iter().map(|r| r.handle).collect();
        let entities = doc.entities().filter_map(|entity| match entity {
            document::EntityType::Extended(ext)
                if matches!(&ext.data, ExtendedEntityData::Proxy(p)
                    if !p.from_dxf && p.text_payload.bit_count > 0) => Some(ext.common.handle),
            _ => None,
        });
        let objects = doc.objects.iter().filter_map(|(handle, object)| match object {
            ObjectType::ProxyObject(p) if !p.from_dxf && p.text_payload.bit_count > 0 => Some(*handle),
            _ => None,
        });
        for handle in entities.chain(objects) {
            if seen.insert(handle) {
                dropped.push(DroppedRecord { kind: "proxy text".to_owned(), handle });
            }
        }
    }
    dropped.extend(named(rebuilt_ole));
    // An R12 DWG has no object dictionary. The check is outside the
    // same-version case above: templates made in an R12 drawing are lost too.
    if !is_dxf && target_version == document::DxfVersion::AC1009 {
        if let Some(handle) = ocs_session::view_templates::templates_record(doc) {
            dropped.push(DroppedRecord {
                kind: VIEW_TEMPLATES.to_owned(),
                handle,
            });
        }
    }
    dropped.sort_by_key(|record| record.handle.value());
    dropped
}

/// Stores the toolset records of `doc` as its version has them. The ones that
/// cannot be stay as they are, and are dropped by the save.
pub(super) fn convert_toolset_records(doc: &mut document::Document) {
    let _ = document::classes::aec::convert_native_records(doc);
}

pub(super) fn is_rebuilt_ole(entity: &document::EntityType) -> bool {
    matches!(entity, document::EntityType::Ole2Frame(ole) if ole.rewrites_source_storage())
}

/// What [`dropped_on_save_count`] counts for a save as DXF, one line per type
/// of object: an older DXF, for one, has no place for civil objects.
pub fn dropped_on_dxf_save(
    doc: &document::Document,
    version: document::DxfVersion,
) -> Vec<String> {
    dropped_by_type(&dropped_on_save(doc, version, true))
}

/// The kind of the [`DroppedRecord`] of the view templates.
pub(super) const VIEW_TEMPLATES: &str = "view templates";

pub(super) fn view_templates_loss() -> String {
    crate::t!("view templates (R12 files cannot store them)").into_owned()
}

/// The warning for view templates when the next DXF save to `path` writes R12.
/// Only the version option does that ([`set_dxf_save_options`]): without it, a
/// drawing read from R12 is written as R13, which keeps them.
pub fn view_templates_lost_in_r12_dxf(doc: &document::Document, path: &Path) -> Option<String> {
    let pending = DXF_SAVE_OPTIONS.lock().unwrap_or_else(|e| e.into_inner());
    let r12 = pending
        .iter()
        .any(|(p, options)| p == path && options.version == Some(document::DxfVersion::AC1009));
    (r12 && ocs_session::view_templates::has_templates(doc)).then(view_templates_loss)
}

/// One line per type of the records a save leaves out.
pub fn dropped_by_type(records: &[DroppedRecord]) -> Vec<String> {
    let mut types = std::collections::BTreeMap::<&str, usize>::new();
    for record in records {
        *types.entry(&record.kind).or_default() += 1;
    }
    types
        .into_iter()
        .map(|(name, count)| {
            if name == "proxy text" {
                crate::tf!("text in {count} proxy record(s)").into_owned()
            } else if name == VIEW_TEMPLATES {
                view_templates_loss()
            } else {
                crate::tf!("{count} {name} object(s)").into_owned()
            }
        })
        .collect()
}

/// MTEXT data the pinned codec's writer has no place for in an older target.
/// DWG 2018 keeps all of it; DXF keeps all but columns before R2007, the
/// first format that stores MTEXT columns. The table is pinned against the
/// writer by `mtext_save_loss_tests`, so a codec change fails a test instead
/// of silently making this warning wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MTextTargetLoss {
    /// Column type, count, width, gutter, flow and per-column heights.
    Columns,
    /// A defined box height (`rectangle_height`).
    BoxHeight,
    /// Background mask flags, colour, border scale and transparency.
    Background,
    /// A non-default line spacing factor or style.
    LineSpacing,
}

impl MTextTargetLoss {
    pub const ALL: [Self; 4] = [
        Self::Columns,
        Self::BoxHeight,
        Self::Background,
        Self::LineSpacing,
    ];

    pub fn lost_in(self, version: document::DxfVersion, is_dxf: bool) -> bool {
        use document::DxfVersion::*;
        match self {
            // R2007 to R2013 DWG keeps them in the text's xdata.
            Self::Columns => version < AC1021,
            _ if is_dxf => false,
            Self::BoxHeight => version < AC1021,
            Self::Background => version < AC1018,
            Self::LineSpacing => version < AC1015,
        }
    }

    pub fn carried_by(self, t: &document::entities::MText) -> bool {
        let default = document::entities::MText::default();
        match self {
            // Width, gutter and flow outlive a switch back to no columns;
            // the writers store none of them without a column type either.
            Self::Columns => t.column_data.column_type != 0,
            Self::BoxHeight => t.rectangle_height.is_some(),
            Self::Background => {
                t.background_fill_flags != default.background_fill_flags
                    || t.background_scale != default.background_scale
                    || t.background_color != default.background_color
                    || t.background_transparency != default.background_transparency
            }
            Self::LineSpacing => {
                t.line_spacing_factor != default.line_spacing_factor
                    || t.line_spacing_style != default.line_spacing_style
            }
        }
    }

    /// Stable machine-readable name for automation replies.
    pub fn key(self) -> &'static str {
        match self {
            Self::Columns => "columns",
            Self::BoxHeight => "box_height",
            Self::Background => "background",
            Self::LineSpacing => "line_spacing",
        }
    }

    pub fn message(self, count: usize) -> String {
        match self {
            Self::Columns => crate::tf!("{count} MTEXT object(s): column layout"),
            Self::BoxHeight => crate::tf!("{count} MTEXT object(s): defined box height"),
            Self::Background => crate::tf!("{count} MTEXT object(s): background mask"),
            Self::LineSpacing => crate::tf!("{count} MTEXT object(s): line spacing"),
        }
        .into_owned()
    }
}

/// The warning for review notes when `ext` at `version` has no multiline
/// attribute, which is only DXF R14: the writer then keeps each conversation as a single-line
/// attribute, its line breaks as paragraph codes, which other programs show
/// on one line. DWG keeps them at every version (before 2018 as one
/// attribute per line plus an `ACAD_MLATT` record, as other programs
/// down-save them), DXF from 2000. Pinned by `review_note_save_loss_tests`.
pub fn review_note_losses_on_save(
    doc: &document::Document,
    ext: &str,
    version: document::DxfVersion,
) -> Option<String> {
    if ext != "dxf" || version >= document::DxfVersion::AC1015 {
        return None;
    }
    let (_, block) = ocs_session::review_notes::note_block(doc)?;
    let count = doc
        .entities()
        .filter(|e| matches!(e, document::EntityType::Insert(i) if i.block_name.eq_ignore_ascii_case(&block)))
        .count();
    (count > 0).then(|| crate::tr!("review-note-dialog", "save-loss", count = count.to_string()))
}

/// How many MTEXT objects, in any space or block definition, would lose each
/// [`MTextTargetLoss`] when written as a `target_version` DWG or DXF.
pub fn mtext_losses_on_save(
    doc: &document::Document,
    target_version: document::DxfVersion,
    is_dxf: bool,
) -> Vec<(MTextTargetLoss, usize)> {
    MTextTargetLoss::ALL
        .into_iter()
        .filter(|loss| loss.lost_in(target_version, is_dxf))
        .filter_map(|loss| {
            let count = doc
                .entities()
                .filter(|e| matches!(e, document::EntityType::MText(t) if loss.carried_by(t)))
                .count();
            (count > 0).then_some((loss, count))
        })
        .collect()
}
