//! COPY's document side: the copies' records, their extension
//! dictionaries, a copied dimension's own `*D` block and right-reading text
//! after a mirror. The scene adds its drawn models on top.

use document::{Document, EntityType, Handle};
use document::entities::{Block, BlockEnd};
use crate::copy_fixups::remap_copied_reactors;
use crate::entities::transform::EntityTransform;
use crate::Session;

/// What a mirror needs to keep a text-like entity right-reading when MIRRTEXT
/// (`header.mirror_text`) is off: its stored angles and the size of its box
/// along and across the baseline.
pub struct TextOrient {
    rotation: f64,
    oblique: f64,
    width: f64,
    height: f64,
}

/// The pen advance of one line of text in `style`.
pub fn single_line_width(
    document: &document::Document,
    value: &str,
    style: &str,
    height: f64,
    width_factor: f64,
) -> f64 {
    let font = crate::entities::text_support::resolve_text_style(style, document);
    let width_factor = if width_factor.abs() > 1e-9 {
        width_factor.abs()
    } else {
        font.width_factor.abs() as f64
    };
    let text = crate::entities::text_support::resolve_dxf_special_chars(value);
    crate::entities::text_support::text_local_bounds(
        &font.font_name,
        &text,
        height as f32,
        width_factor as f32,
        0.0,
    )
    .map(|bounds| bounds.advance as f64)
    .unwrap_or_else(|| height * width_factor * text.chars().count() as f64 * 0.6)
}

/// Snapshot the orientation of a text, attribute or mtext, or `None` for any
/// other kind. Shapes are not text: MIRRTEXT leaves them mirrored.
pub fn capture_text_orient(e: &EntityType, document: &document::Document) -> Option<TextOrient> {
    match e {
        EntityType::Text(t) => Some(TextOrient {
            rotation: t.rotation,
            oblique: t.oblique_angle,
            width: single_line_width(document, &t.value, &t.style, t.height, t.width_factor),
            height: t.height,
        }),
        EntityType::AttributeDefinition(a) => Some(TextOrient {
            rotation: a.rotation,
            oblique: a.oblique_angle,
            width: single_line_width(
                document,
                &a.default_value,
                &a.text_style,
                a.height,
                a.width_factor,
            ),
            height: a.height,
        }),
        EntityType::AttributeEntity(a) => Some(TextOrient {
            rotation: a.rotation,
            oblique: a.oblique_angle,
            width: single_line_width(document, &a.value, &a.text_style, a.height, a.width_factor),
            height: a.height,
        }),
        EntityType::MText(m) => Some(TextOrient {
            rotation: m.rotation,
            oblique: 0.0,
            width: 0.0,
            height: 0.0,
        }),
        _ => None,
    }
}

/// Whether text running at `angle` reads the right way up: from -90°
/// (exclusive) to 90° (inclusive).
pub fn reads_upright(angle: f64) -> bool {
    let (sin, cos) = angle.sin_cos();
    cos > 1e-9 || (cos.abs() <= 1e-9 && sin > 0.0)
}

/// Fractions of the text box a justification sits at, along (`u`) and across
/// (`v`) the baseline. Bottom is taken as the baseline.
pub fn justification_fractions(horizontal: i16, vertical: i16) -> (f64, f64) {
    // Group 72 / 73 values: Left 0, Center 1, Right 2, Aligned 3, Middle 4,
    // Fit 5; Baseline 0, Bottom 1, Middle 2, Top 3.
    match horizontal {
        4 => (0.5, 0.5),
        _ => (
            match horizontal {
                1 => 0.5,
                2 | 3 | 5 => 1.0,
                _ => 0.0,
            },
            match vertical {
                2 => 0.5,
                3 => 1.0,
                _ => 0.0,
            },
        ),
    }
}

/// Make a mirrored single-line text right-reading in the box the mirror left
/// it: `rotation` is the reflected baseline, `insertion` / `alignment` the
/// reflected points. The text turns half a turn against the reflected baseline
/// when that reads upright (the start moves to the far end), else keeps the
/// reflected baseline and moves across it to the other side of its box.
pub fn readable_single_line(
    rotation: &mut f64,
    insertion: &mut document::types::Vector3,
    alignment: &mut document::types::Vector3,
    (horizontal, vertical): (i16, i16),
    o: &TextOrient,
) {
    let (u, v) = justification_fractions(horizontal, vertical);
    let aligned = matches!(horizontal, 3 | 5);
    let width = if aligned {
        (alignment.x - insertion.x).hypot(alignment.y - insertion.y)
    } else {
        o.width
    };
    let turned = *rotation + std::f64::consts::PI;
    let shift = |fraction: f64, size: f64, angle: f64| {
        let d = (1.0 - 2.0 * fraction) * size;
        (angle.cos() * d, angle.sin() * d)
    };
    let (ins, al) = if reads_upright(turned) {
        *rotation = turned.rem_euclid(std::f64::consts::TAU);
        (shift(0.0, width, turned), shift(u, width, turned))
    } else {
        let across = *rotation + std::f64::consts::FRAC_PI_2;
        (shift(0.0, o.height, across), shift(v, o.height, across))
    };
    insertion.x -= ins.0;
    insertion.y -= ins.1;
    alignment.x -= al.0;
    alignment.y -= al.1;
}

/// Restores readable text orientation after a mirror (MIRRTEXT off).
pub fn restore_text_orient(e: &mut EntityType, o: &TextOrient, t: &EntityTransform) {
    let in_plane = |normal: &document::types::Vector3| {
        matches!(t, EntityTransform::Mirror { working_normal, .. }
            if working_normal.normalize_or(glam::DVec3::Z).abs_diff_eq(glam::DVec3::Z, 1e-10))
            && normal.x.abs() < 1e-9
            && normal.y.abs() < 1e-9
            && normal.z > 0.0
    };
    match e {
        EntityType::Text(t) => {
            t.oblique_angle = o.oblique;
            if !in_plane(&t.normal) {
                t.rotation = o.rotation;
                return;
            }
            let mut alignment = t.alignment_point.unwrap_or(t.insertion_point);
            let justification = (
                t.horizontal_alignment as i16,
                t.vertical_alignment as i16,
            );
            readable_single_line(
                &mut t.rotation,
                &mut t.insertion_point,
                &mut alignment,
                justification,
                o,
            );
            if t.alignment_point.is_some() {
                t.alignment_point = Some(alignment);
            }
        }
        EntityType::AttributeDefinition(a) => {
            a.oblique_angle = o.oblique;
            if !in_plane(&a.normal) {
                a.rotation = o.rotation;
                return;
            }
            let justification = (
                a.horizontal_alignment.to_value(),
                a.vertical_alignment.to_value(),
            );
            readable_single_line(
                &mut a.rotation,
                &mut a.insertion_point,
                &mut a.alignment_point,
                justification,
                o,
            );
        }
        EntityType::AttributeEntity(a) => {
            a.oblique_angle = o.oblique;
            if !in_plane(&a.normal) {
                a.rotation = o.rotation;
                return;
            }
            let justification = (
                a.horizontal_alignment.to_value(),
                a.vertical_alignment.to_value(),
            );
            readable_single_line(
                &mut a.rotation,
                &mut a.insertion_point,
                &mut a.alignment_point,
                justification,
                o,
            );
        }
        EntityType::MText(m) => {
            if !in_plane(&m.normal) {
                m.rotation = o.rotation;
                return;
            }
            use document::entities::AttachmentPoint as AP;
            let turned = m.rotation + std::f64::consts::PI;
            m.dwg_x_direction = None;
            if reads_upright(turned) {
                m.rotation = turned.rem_euclid(std::f64::consts::TAU);
                m.attachment_point = match m.attachment_point {
                    AP::TopLeft => AP::TopRight,
                    AP::TopRight => AP::TopLeft,
                    AP::MiddleLeft => AP::MiddleRight,
                    AP::MiddleRight => AP::MiddleLeft,
                    AP::BottomLeft => AP::BottomRight,
                    AP::BottomRight => AP::BottomLeft,
                    other => other,
                };
            } else {
                m.attachment_point = match m.attachment_point {
                    AP::TopLeft => AP::BottomLeft,
                    AP::TopCenter => AP::BottomCenter,
                    AP::TopRight => AP::BottomRight,
                    AP::BottomLeft => AP::TopLeft,
                    AP::BottomCenter => AP::TopCenter,
                    AP::BottomRight => AP::TopRight,
                    other => other,
                };
            }
        }
        _ => {}
    }
}

/// MIRRTEXT off: a leader with text runs the way its text now reads, half a
/// turn from its reflected direction when the text turned that way.
pub fn readable_leader_direction(e: &mut EntityType) {
    if let EntityType::Leader(l) = e {
        if l.annotation_handle.is_null() {
            return;
        }
        let d = l.horizontal_direction;
        if reads_upright((-d.y).atan2(-d.x)) {
            l.horizontal_direction = document::types::Vector3::new(-d.x, -d.y, -d.z);
        }
    }
}

/// MIRRTEXT on: a real MIRROR makes text a true glyph mirror. `apply_transform`
/// already reflects the baseline rotation to `2·axis − rot`; the reflected glyph
/// frame is that rotation plus 180° with the backward bit (`0x2`) toggled, which
/// is what AutoCAD writes (upside-down `0x4` untouched). Toggling — not setting —
/// keeps a double mirror an involution. Only single-line TEXT carries group 71;
/// MTEXT / Shape keep the reflected rotation (readable-but-rotated), which is
/// standard-conforming.
/// The backward glyphs are the mirror image, slant included, so the oblique
/// angle the reflected baseline negated comes back.
pub fn mirror_true_text_flags(e: &mut EntityType) {
    let (flags, rotation, oblique) = match e {
        EntityType::Text(t) => (
            &mut t.generation_flags,
            &mut t.rotation,
            &mut t.oblique_angle,
        ),
        EntityType::AttributeDefinition(a) => (
            &mut a.text_generation_flags,
            &mut a.rotation,
            &mut a.oblique_angle,
        ),
        EntityType::AttributeEntity(a) => (
            &mut a.text_generation_flags,
            &mut a.rotation,
            &mut a.oblique_angle,
        ),
        _ => return,
    };
    *flags ^= 0x2;
    *rotation = (*rotation + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU);
    *oblique = -*oblique;
}

/// Transform one entity of a dimension's `*D` block. Its text reads the
/// right way after a mirror, whatever MIRRTEXT says.
pub fn transform_dimension_part(
    entity: &mut EntityType,
    orient: Option<TextOrient>,
    t: &EntityTransform,
) {
    crate::entities::dispatch::apply_transform(entity, t);
    if let Some(orient) = orient {
        restore_text_orient(entity, &orient, t);
    }
}

/// The orientation a dimension part's mirror restores.
pub fn dimension_part_orient(
    entity: &EntityType,
    document: &document::Document,
    t: &EntityTransform,
) -> Option<TextOrient> {
    matches!(t, EntityTransform::Mirror { .. })
        .then(|| capture_text_orient(entity, document))
        .flatten()
}

/// Resolve entity-valued refs inside freshly cloned object trees through the
/// completed copy map. Object-to-object cross-refs are already resolved
/// against the shared prealloc map inside `clone_xdict_tree`; this pass only
/// rewrites refs to copied entities, which may not have existed yet when an
/// earlier tree in the same call was cloned.
pub fn remap_copied_xdict_cross_refs(
    document: &mut document::Document,
    handle_map: &rustc_hash::FxHashMap<Handle, Handle>,
    created: &[Handle],
) {
    if handle_map.is_empty() {
        return;
    }
    let rewrite = |h: Handle| handle_map.get(&h).copied().unwrap_or(h);
    let mut fields = Vec::new();
    for &oh in created {
        let Some(obj) = document.objects.get_mut(&oh) else {
            continue;
        };
        match obj {
            document::objects::ObjectType::Dictionary(d) => {
                d.owner = rewrite(d.owner);
                for (_, child) in &mut d.entries {
                    *child = rewrite(*child);
                }
                d.xdictionary_handle = d.xdictionary_handle.map(rewrite);
                for r in &mut d.reactors {
                    *r = rewrite(*r);
                }
            }
            document::objects::ObjectType::XRecord(x) => {
                x.owner = rewrite(x.owner);
                x.xdictionary_handle = x.xdictionary_handle.map(rewrite);
                for r in &mut x.reactors {
                    *r = rewrite(*r);
                }
                for entry in &mut x.entries {
                    if let document::objects::XRecordValue::Handle(h) = &mut entry.value {
                        *h = rewrite(*h);
                    }
                }
                for entry in &mut x.object_references {
                    entry.handle = rewrite(entry.handle);
                }
            }
            // A field naming an object copied with it follows the copy, so a
            // copied line and its length field stay linked (#3435).
            document::objects::ObjectType::Field(f) => {
                for r in &mut f.referenced_objects {
                    *r = rewrite(*r);
                }
                fields.push((oh, f.referenced_objects.clone()));
            }
            _ => {}
        }
    }
    // The field index is what evaluation reads, so it follows too (#3435).
    for (field, objects) in fields {
        if let Some(def) = document.fields.get_mut(&field) {
            def.objects = objects;
        }
    }
}

impl Session {
    /// Give each block-member copy (and each inline ATTRIB of a copied INSERT)
    /// its own deep copy of the source's extension dictionary tree, owned by
    /// the copy, with reactors and handles inside the tree remapped, as COPY
    /// does. `originals` and `copies` are parallel lists.
    pub fn own_copied_xdicts(&mut self, originals: Vec<Handle>, copies: Vec<Handle>) {
        // Include inline ATTRIBs: define_block_raw gives them new handles too.
        let mut pairs = Vec::new();
        for (from, to) in originals.into_iter().zip(copies) {
            let (Some(source), Some(target)) =
                (self.document.get_entity(from), self.document.get_entity(to))
            else {
                continue;
            };
            pairs.push((source.common().clone(), to, None));
            if let (EntityType::Insert(source), EntityType::Insert(target)) = (source, target) {
                pairs.extend(
                    source
                        .attributes
                        .iter()
                        .zip(&target.attributes)
                        .enumerate()
                        .map(|(k, (a, b))| (a.common.clone(), b.common.handle, Some((to, k)))),
                );
            }
        }
        let mapping: rustc_hash::FxHashMap<_, _> = pairs
            .iter()
            .map(|(common, to, _)| (common.handle, *to))
            .collect();
        let scales = pairs
            .iter()
            .map(|(common, _, attribute)| {
                if attribute.is_some() {
                    Vec::new()
                } else {
                    crate::annotative::annotation_scale_handles_for_entity(
                        &self.document,
                        common.handle,
                    )
                }
            })
            .collect::<Vec<_>>();
        let roots = pairs
            .iter()
            .zip(&scales)
            .map(|((common, _, _), scales)| {
                (
                    common.handle,
                    if scales.is_empty() {
                        common.xdictionary_handle
                    } else {
                        None
                    },
                )
            })
            .collect::<Vec<_>>();
        let (cross, owner_of) = self.prepare_xdict_copies(&roots);
        let mut created = Vec::new();
        // Block records and cloned objects require full-snapshot undo, like COPY.
        self.poison_undo_recording();
        for ((common, to, attribute), scales) in pairs.iter().zip(scales) {
            let root = if scales.is_empty() {
                common.xdictionary_handle.and_then(|root| {
                    Self::clone_xdict_tree(
                        &mut self.document,
                        common.handle,
                        root,
                        *to,
                        &cross,
                        &owner_of,
                        &mut created,
                    )
                })
            } else {
                None
            };
            if let Some((parent, k)) = attribute {
                if let Some(EntityType::Insert(insert)) = self.document.get_entity_mut(*parent) {
                    if let Some(attribute) = insert.attributes.get_mut(*k) {
                        attribute.common.xdictionary_handle = root;
                        attribute.common.owner_handle = *parent;
                        attribute.common.reactors = common
                            .reactors
                            .iter()
                            .filter_map(|h| mapping.get(h).copied())
                            .collect();
                    }
                }
            } else if let Some(entity) = self.document.get_entity_mut(*to) {
                entity.common_mut().xdictionary_handle = root;
            }
            for scale in scales {
                crate::annotative::create_annotation_context(&mut self.document, *to, scale);
            }
        }
        remap_copied_reactors(&mut self.document, &mapping);
        remap_copied_xdict_cross_refs(&mut self.document, &mapping, &created);
    }

    /// Preallocate COPY's object-tree mapping before cloning any sibling tree.
    pub fn prepare_xdict_copies(
        &mut self,
        roots: &[(Handle, Option<Handle>)],
    ) -> (
        rustc_hash::FxHashMap<Handle, Handle>,
        rustc_hash::FxHashMap<Handle, Handle>,
    ) {
        let mut owner_of = rustc_hash::FxHashMap::default();
        let mut cross = rustc_hash::FxHashMap::default();
        for (src_handle, src_xdict) in roots {
            if let Some(root) = *src_xdict {
                owner_of.insert(root, *src_handle);
            }
        }
        let mut claimed = rustc_hash::FxHashSet::default();
        for (src_handle, src_xdict) in roots {
            let Some(root) = *src_xdict else {
                continue;
            };
            let mut stack = vec![root];
            while let Some(h) = stack.pop() {
                if owner_of.get(&h).is_some_and(|&o| o != *src_handle) {
                    continue;
                }
                if !claimed.insert(h) {
                    continue;
                }
                owner_of.entry(h).or_insert(*src_handle);
                let Some(obj) = self.document.objects.get(&h) else {
                    continue;
                };
                match obj {
                    document::objects::ObjectType::Dictionary(d) => {
                        for (_, child) in &d.entries {
                            stack.push(*child);
                        }
                        if let Some(xd) = d.xdictionary_handle {
                            stack.push(xd);
                        }
                    }
                    document::objects::ObjectType::XRecord(x) => {
                        if let Some(xd) = x.xdictionary_handle {
                            stack.push(xd);
                        }
                    }
                    document::objects::ObjectType::Field(f) => {
                        stack.extend(f.child_fields.iter().copied());
                    }
                    document::objects::ObjectType::ObjectContextData(c) => {
                        if let Some(xd) = c.xdictionary_handle {
                            stack.push(xd);
                        }
                        if let document::objects::ObjectContextKind::MTextAttribute(attr) = &c.kind {
                            if let Some(embedded) = &attr.context {
                                if let Some(xd) = embedded.xdictionary_handle {
                                    stack.push(xd);
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        for &h in owner_of.keys() {
            cross.insert(h, self.document.allocate_handle());
        }
        (cross, owner_of)
    }

    /// Deep-clone the extension-dictionary tree rooted at `src_root` (owned by
    /// the entity `src_owner`) and return the clone's root, wired for
    /// `new_owner`. In-drawing COPY parity: the copy gets its own tree, so
    /// edits on it never touch the source. Dictionary entries, owners,
    /// reactors, nested xdictionary links, and XRecord handle references that
    /// land inside the tree are remapped onto fresh handles; references
    /// leaving the tree are preserved verbatim. A cyclic tree terminates via
    /// the visited set and remaps consistently. Atomic: nothing enters
    /// `document.objects` unless the whole tree clones; a missing or dangling
    /// root returns `None` so the caller leaves the copy without an extension
    /// dictionary — never shared.
    pub fn clone_xdict_tree(
        doc: &mut document::Document,
        src_owner: Handle,
        src_root: Handle,
        new_owner: Handle,
        // Objects reachable from every copied entity's tree, preallocated to
        // their authoritative clone handles; `owner_of` maps each such object
        // to the copied entity whose tree contains it.
        cross: &rustc_hash::FxHashMap<Handle, Handle>,
        owner_of: &rustc_hash::FxHashMap<Handle, Handle>,
        created: &mut Vec<Handle>,
    ) -> Option<Handle> {
        if src_root.is_null() {
            return None;
        }
        // Walk every object reachable through dictionary entries and
        // xdictionary links, in discovery order (root first). An object owned
        // by a sibling's tree is ref'd, never re-cloned here — the sibling's
        // own pass fills its preallocated handle.
        let mut order: Vec<Handle> = Vec::new();
        let mut index = rustc_hash::FxHashMap::default();
        // A dimension's DIMASSOC names the source dimension and its
        // geometry: the copy gets its own from `copy_dimension_associations`
        // (or none), so the source's is neither cloned nor listed.
        let mut dimension_associations = rustc_hash::FxHashSet::default();
        let mut stack = vec![src_root];
        while let Some(h) = stack.pop() {
            if index.contains_key(&h) {
                continue;
            }
            if owner_of.get(&h).is_some_and(|&o| o != src_owner) {
                continue;
            }
            let Some(obj) = doc.objects.get(&h) else {
                if h == src_root {
                    return None;
                }
                continue;
            };
            if h != src_root
                && matches!(
                    obj,
                    document::objects::ObjectType::Associative(object)
                        if matches!(
                            object.data,
                            document::objects::AssociativeData::DimensionAssociation(_)
                        )
                )
            {
                dimension_associations.insert(h);
                continue;
            }
            index.insert(h, order.len());
            order.push(h);
            match obj {
                document::objects::ObjectType::Dictionary(d) => {
                    for (_, child) in &d.entries {
                        stack.push(*child);
                    }
                    if let Some(xd) = d.xdictionary_handle {
                        stack.push(xd);
                    }
                }
                document::objects::ObjectType::XRecord(x) => {
                    if let Some(xd) = x.xdictionary_handle {
                        stack.push(xd);
                    }
                }
                // A text field's nested fields belong to the same tree.
                document::objects::ObjectType::Field(f) => {
                    stack.extend(f.child_fields.iter().copied());
                }
                document::objects::ObjectType::ObjectContextData(c) => {
                    if let Some(xd) = c.xdictionary_handle {
                        stack.push(xd);
                    }
                    if let document::objects::ObjectContextKind::MTextAttribute(attr) = &c.kind {
                        if let Some(embedded) = &attr.context {
                            if let Some(xd) = embedded.xdictionary_handle {
                                stack.push(xd);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        // Clone and remap onto fresh handles; insert only once the whole tree
        // is built so a mid-walk failure leaves the document untouched. An
        // object shared across the copy set lands on its preallocated handle.
        let mut remap = rustc_hash::FxHashMap::default();
        for &h in &order {
            let new_h = cross
                .get(&h)
                .copied()
                .unwrap_or_else(|| doc.allocate_handle());
            remap.insert(h, new_h);
        }
        let rewrite = |handle: Handle| {
            if handle == src_owner {
                new_owner
            } else if let Some(&n) = remap.get(&handle) {
                n
            } else {
                // A sibling tree object ref'd but never walked (e.g. an
                // XRecord handle entry); the sibling's pass clones it.
                *cross.get(&handle).unwrap_or(&handle)
            }
        };
        let mut clones = Vec::with_capacity(order.len());
        let mut representations = Vec::new();
        for &h in &order {
            let new_h = remap[&h];
            let obj = doc.objects.get(&h)?;
            let mut obj = obj.clone();
            match &mut obj {
                document::objects::ObjectType::Dictionary(d) => {
                    d.handle = new_h;
                    d.owner = rewrite(d.owner);
                    d.entries
                        .retain(|(_, child)| !dimension_associations.contains(child));
                    for (_, child) in &mut d.entries {
                        *child = rewrite(*child);
                    }
                    d.xdictionary_handle = d.xdictionary_handle.map(rewrite);
                    for r in &mut d.reactors {
                        *r = rewrite(*r);
                    }
                }
                document::objects::ObjectType::XRecord(x) => {
                    x.handle = new_h;
                    x.owner = rewrite(x.owner);
                    x.xdictionary_handle = x.xdictionary_handle.map(rewrite);
                    for r in &mut x.reactors {
                        *r = rewrite(*r);
                    }
                    for entry in &mut x.entries {
                        if let document::objects::XRecordValue::Handle(h) = &mut entry.value {
                            *h = rewrite(*h);
                        }
                    }
                    for entry in &mut x.object_references {
                        entry.handle = rewrite(entry.handle);
                    }
                    // The raw DWG stream describes the source's object bytes;
                    // the clone regenerates its own from the remapped entries.
                    x.raw_dwg_data = None;
                    x.raw_dwg_handle_bits = 0;
                    x.raw_dwg_version = None;
                    x.preserve_object_reference_stream = false;
                }
                // A dynamic reference's AcDbRepData naming its definition.
                document::objects::ObjectType::DynamicBlock(b) => {
                    b.handle = new_h;
                    b.owner = rewrite(b.owner);
                    for r in &mut b.reactors {
                        *r = rewrite(*r);
                    }
                    if let Some(&definition) = doc.block_representations.get(&h) {
                        representations.push((new_h, definition));
                    }
                }
                // A FIELD under ACAD_FIELD: the copy evaluates its own field
                // tree, so its handle, owner and nested fields are remapped.
                document::objects::ObjectType::Field(f) => {
                    f.handle = new_h;
                    f.owner = rewrite(f.owner);
                    for child in &mut f.child_fields {
                        *child = rewrite(*child);
                    }
                    for r in &mut f.referenced_objects {
                        *r = rewrite(*r);
                    }
                }
                // Per-scale annotation context leaf under ACDB_ANNOTATIONSCALES:
                // remap its handle, owner, reactors and nested xdictionary links
                // while keeping its document-level `scale` handle intact.
                document::objects::ObjectType::ObjectContextData(c) => {
                    c.handle = new_h;
                    c.owner_handle = rewrite(c.owner_handle);
                    c.xdictionary_handle = c.xdictionary_handle.map(rewrite);
                    for r in &mut c.reactors {
                        *r = rewrite(*r);
                    }
                    if let document::objects::ObjectContextKind::MTextAttribute(attr) = &mut c.kind {
                        if let Some(embedded) = &mut attr.context {
                            embedded.owner_handle = rewrite(embedded.owner_handle);
                            embedded.xdictionary_handle =
                                embedded.xdictionary_handle.map(rewrite);
                            for r in &mut embedded.reactors {
                                *r = rewrite(*r);
                            }
                        }
                    }
                }
                // A property set: its values stay, `property_sets::adopt_copies`
                // gives it its object once the copy lists it.
                document::objects::ObjectType::Aec(record) | document::objects::ObjectType::Arch(record) => {
                    record.handle = new_h;
                    record.owner = rewrite(record.owner);
                    record.xdictionary_handle = record.xdictionary_handle.map(rewrite);
                    for r in &mut record.reactors {
                        *r = rewrite(*r);
                    }
                }
                _ => {}
            }
            clones.push((new_h, obj));
        }
        // A cloned FIELD joins the field index and the FIELDLIST too, or the
        // copy's field is never evaluated (D3657).
        let mut fields = Vec::new();
        for (new_h, obj) in clones {
            created.push(new_h);
            match obj {
                document::objects::ObjectType::Field(f) => fields.push(*f),
                obj => {
                    doc.objects.insert(new_h, obj);
                }
            }
        }
        if !fields.is_empty() {
            doc.register_fields(fields);
        }
        doc.block_representations.extend(representations);
        // Two copied objects naming the same extension dictionary (a damaged
        // drawing) leave the root to the sibling that claimed it: this copy
        // gets none rather than a shared one (#5136).
        remap.get(&src_root).copied()
    }

    /// Duplicate the anonymous block `src_name`, transforming every sub-entity
    /// by `t`, and return the new block's name. A dimension's drawn geometry
    /// lives in such a baked `*D` block, so a copied dimension needs its own
    /// transformed block — otherwise it still references the source block and
    /// renders on top of the original instead of at the copy. Returns None when
    /// the source block is missing or empty. (#161)
    pub fn clone_transformed_block(
        &mut self,
        src_name: &str,
        placement: Option<&EntityTransform>,
        t: &EntityTransform,
    ) -> Option<String> {
        let sub_handles = self
            .document
            .block_records
            .iter()
            .find(|br| br.name.eq_ignore_ascii_case(src_name))
            .map(|br| br.entity_handles.clone())?;
        let subs: Vec<EntityType> = sub_handles
            .iter()
            .filter_map(|&sh| self.document.get_entity(sh).cloned())
            .map(|mut sub| {
                if let Some(placement) = placement {
                    crate::entities::dispatch::apply_transform(&mut sub, placement);
                }
                sub
            })
            .collect();
        self.define_transformed_block(&subs, t)
    }

    /// Build a fresh anonymous `*D<n>` block from `subs` — a source block's
    /// sub-entities in its own (WCS-baked) coordinates — transforming each by
    /// `t`, and return the new block's name. Shared by the in-drawing copy
    /// (source block still lives in this document, via `clone_transformed_block`)
    /// and clipboard paste (source block snapshotted into the clipboard, so a
    /// pasted dimension gets its own transformed block cross-drawing too — see
    /// `finalize_paste`, #290). Returns None when `subs` is empty.
    pub fn define_transformed_block(
        &mut self,
        subs: &[EntityType],
        t: &EntityTransform,
    ) -> Option<String> {
        if subs.is_empty() {
            return None;
        }
        // Smallest free `*D<n>` anonymous name.
        let mut n = 0u64;
        let new_name = loop {
            let cand = format!("*D{n}");
            if self.document.block_records.get(&cand).is_none() {
                break cand;
            }
            n += 1;
        };
        let next = self.document.next_handle();
        let br_handle = Handle::new(next);
        let block_handle = Handle::new(next + 1);
        let mut br = document::tables::BlockRecord::new(&new_name);
        br.handle = br_handle;
        br.block_entity_handle = block_handle;
        // The DWG writer takes the anonymous bit from the flag alone; without
        // it AutoCAD's audit reports `Invalid anonymous block "*D<n>"`.
        br.flags.anonymous = true;
        self.document.block_records.add(br).ok()?;
        let mut block = Block::new(&new_name, document::types::Vector3::ZERO);
        block.common.handle = block_handle;
        block.common.owner_handle = br_handle;
        self.document.add_entity(EntityType::Block(block)).ok()?;
        for sub in subs {
            let mut sub = sub.clone();
            let orient = dimension_part_orient(&sub, &self.document, t);
            transform_dimension_part(&mut sub, orient, t);
            crate::entities::doc_edit::reset_clone_subhandles(&mut self.document, &mut sub);
            sub.common_mut().handle = Handle::NULL;
            sub.common_mut().owner_handle = br_handle;
            // An extension dictionary is exclusively owned; the clone must
            // not claim the source's, or file validation reports
            // "Extension dictionary <H> Cannot access".
            sub.common_mut().xdictionary_handle = None;
            self.ensure_image_definition(&mut sub);
            let _ = self.document.add_entity(sub);
        }
        // The terminator is allocated after the body so handle order matches
        // record order inside the definition.
        let end_handle = self.document.allocate_handle();
        let mut block_end = BlockEnd::new();
        block_end.common.handle = end_handle;
        block_end.common.owner_handle = br_handle;
        self.document
            .add_entity(EntityType::BlockEnd(block_end))
            .ok()?;
        if let Some(record) = self.document.block_records.get_mut(&new_name) {
            record.block_end_handle = end_handle;
        }
        Some(new_name)
    }
}

/// What [`Session::copy_entity_records`] made: each source with its copy in
/// drawing order (a null copy when the record did not land), and the map
/// from every landed source to its copy.
pub struct CopiedRecords {
    pub copies: Vec<(Handle, Handle)>,
    pub handle_map: rustc_hash::FxHashMap<Handle, Handle>,
}

/// What `document` draws an entity by, lowest first: its place in a
/// draw-order table, else its handle.
fn drawing_order(document: &Document) -> impl Fn(Handle) -> u64 {
    let moved: rustc_hash::FxHashMap<u64, u64> = document
        .objects
        .values()
        .filter_map(|obj| match obj {
            document::objects::ObjectType::SortEntitiesTable(t) => Some(t),
            _ => None,
        })
        .flat_map(|t| t.entries().map(|e| (e.entity_handle.value(), e.sort_handle.value())))
        .collect();
    move |handle| moved.get(&handle.value()).copied().unwrap_or(handle.value())
}

/// `handles` from the one drawn first to the one drawn last.
pub fn in_drawing_order(document: &Document, handles: &[Handle]) -> Vec<Handle> {
    let mut handles = handles.to_vec();
    if handles.len() > 1 {
        handles.sort_by_key({
            let order = drawing_order(document);
            move |&handle| order(handle)
        });
    }
    handles
}

impl Session {
    /// COPY's document side: copy `sources` (already cleared as copyable)
    /// through `t` in their drawing order — records, extension dictionaries,
    /// annotation contexts, a dimension's own `*D` block, table fields, and
    /// the reactors, clips and leader links that point at the copies.
    pub fn copy_entity_records(&mut self, sources: &[Handle], t: &EntityTransform) -> CopiedRecords {
        let clones: Vec<(Handle, EntityType, Vec<Handle>, Option<Handle>)> = sources
            .iter()
            .filter_map(|&h| {
                let entity = self.document.get_entity(h)?.clone();

                // Any annotative entity (not only a LEADER/MTEXT pair) needs
                // its own context tree; a shared one ties the copy to the
                // source. (#700)
                let annotation_scales =
                    crate::annotative::annotation_scale_handles_for_entity(
                        &self.document,
                        h,
                    );

                // Capture the source entity's extension-dictionary root so the
                // copy deep-clones the entire tree (including annotation-scale
                // contexts and XCLIP filters) instead of sharing or recreating
                // per-scale representations from the base entity. (#700)
                let src_xdict = entity.common().xdictionary_handle;

                Some((h, entity, annotation_scales, src_xdict))
            })
            .collect();
        // A copy's effective drawing key follows its creation order, so the
        // clones must be created in the same effective order the sources
        // draw in — whatever was behind stays behind, whatever was in front
        // stays in front — or copying several overlapping objects reorders
        // them.
        let order = drawing_order(&self.document);
        let mut clones = clones;
        clones.sort_by_key(|(source, ..)| order(*source));
        // MIRRTEXT also governs the copy path (default MIRROR keeps the source
        // and adds a mirrored copy): keep the copied text right-reading when the
        // header flag is off.
        let preserve_text_orientation =
            matches!(t, EntityTransform::Mirror { .. }) && !self.document.header.mirror_text;
        let mirror_true =
            matches!(t, EntityTransform::Mirror { .. }) && self.document.header.mirror_text;
        let mut copies = Vec::with_capacity(clones.len());
        let mut handle_map = rustc_hash::FxHashMap::default();
        // Precompute the union of every copied entity's tree so a ref crossing
        // between two copied trees lands on the sibling's authoritative clone
        // instead of a private duplicate; objects outside the union are
        // deep-cloned inline (matching the reference product, which
        // deep-clones an out-of-set dictionary target rather than keeping
        // it verbatim). Each root belongs to its own entity even when a
        // sibling's tree refs it, and every other object is claimed by the
        // first traversal that reaches it, so ownership stays consistent
        // with the walker below regardless of selection order.
        let roots = clones
            .iter()
            .map(|(h, _, _, root)| (*h, *root))
            .collect::<Vec<_>>();
        let (cross, owner_of) = self.prepare_xdict_copies(&roots);
        // A copied field joins the FIELDLIST; undo puts the list back.
        if self.is_recording_undo() && roots.iter().any(|(_, root)| root.is_some()) {
            let lists: Vec<(Handle, document::objects::ObjectType)> = self
                .document
                .objects
                .iter()
                .filter(|(_, object)| {
                    matches!(object, document::objects::ObjectType::FieldList(_))
                })
                .map(|(handle, object)| (*handle, object.clone()))
                .collect();
            for (handle, before) in lists {
                self.record_undo_object_before(handle, Some(before));
            }
        }
        let mut created_objects = Vec::new();
        for (src_handle, mut entity, annotation_scales, src_xdict) in clones {
            let source_attributes = match &entity {
                EntityType::Insert(insert) => insert.attributes.clone(),
                _ => Vec::new(),
            };
            let text_orient = if preserve_text_orientation {
                capture_text_orient(&entity, &self.document)
            } else {
                None
            };
            let picture_placement = crate::copy_fixups::dim_picture_placement(&entity);
            if let EntityType::Table(table) = &mut entity {
                if let Some(prepared) =
                    crate::entities::table::scaling::prepare(table, &self.document, t)
                {
                    **table = prepared;
                }
            }
            crate::entities::dispatch::apply_transform(&mut entity, t);
            crate::entities::dimension::clear_dim_picture_placement(&mut entity);
            if let Some(o) = &text_orient {
                restore_text_orient(&mut entity, o, t);
            }
            if preserve_text_orientation {
                readable_leader_direction(&mut entity);
            }
            if mirror_true {
                mirror_true_text_flags(&mut entity);
            }
            // A dimension draws from its baked `*D` block; give the copy its own
            // transformed block so it lands at the copy position rather than
            // rendering on top of the source. (#161)
            if let EntityType::Dimension(d) = &entity {
                let bn = d.base().block_name.clone();
                if !bn.trim().is_empty() {
                    let placement = picture_placement.as_ref();
                    if let Some(new_bn) = self.clone_transformed_block(&bn, placement, t) {
                        // Delta-undo: a copied dimension adds a fresh anonymous
                        // *D block record — non-entity state a pure-entity delta
                        // can't restore. Poison so the app keeps a full snapshot.
                        self.poison_undo_recording();
                        if let EntityType::Dimension(d) = &mut entity {
                            d.base_mut().block_name = new_bn;
                        }
                    }
                }
            }
            // An attribute's own extension dictionary (a field ATTRIB keeps
            // its FIELD there) is cloned for the copy like the entity's; the
            // source handles are read before the attributes get new ones.
            let attribute_xdicts: Vec<(usize, Handle, Handle)> = match &mut entity {
                EntityType::Insert(ins) => ins
                    .attributes
                    .iter_mut()
                    .enumerate()
                    .filter_map(|(k, att)| {
                        let root = att.common.xdictionary_handle.take()?;
                        Some((k, att.common.handle, root))
                    })
                    .collect(),
                _ => Vec::new(),
            };
            crate::entities::doc_edit::reset_clone_subhandles(&mut self.document, &mut entity);

            // The source root was captured above; the clone must never carry
            // the source's handle through add_entity.
            entity.common_mut().xdictionary_handle = None;

            entity.common_mut().handle = Handle::NULL;
            self.ensure_image_definition(&mut entity);
            let h = self.document.add_entity(entity).unwrap_or(Handle::NULL);
            if !h.is_null() {
                crate::attributes::adopt_attributes(&mut self.document, h);
                // A copied table evaluates its own fields, not the source's.
                let fields = match self.document.get_entity(src_handle) {
                    Some(EntityType::Table(table)) => {
                        crate::table_fields::table_fields(&self.document, table)
                    }
                    _ => Vec::new(),
                };
                if !fields.is_empty() {
                    crate::table_fields::adopt_table_fields(
                        &mut self.document,
                        h,
                        src_handle,
                        &fields,
                    );
                }
                // Deep-clone the extension-dictionary tree so edits on the
                // copy never touch the source. A dangling or missing root
                // leaves the copy without one — never shared.
                let mut cloned_xdict = false;
                if let Some(src_root) = src_xdict {
                    if let Some(new_root) = Self::clone_xdict_tree(
                        &mut self.document,
                        src_handle,
                        src_root,
                        h,
                        &cross,
                        &owner_of,
                        &mut created_objects,
                    ) {
                        if let Some(clone) = self.document.get_entity_mut(h) {
                            clone.common_mut().xdictionary_handle = Some(new_root);
                        }
                        cloned_xdict = true;
                        // Carry every cloned annotation-scale leaf through `t`
                        // while preserving each scale's own placement/scale.
                        crate::annotative::transform_annotation_contexts(
                            &mut self.document,
                            h,
                            t,
                        );
                        // The cloned tree lives in document.objects — outside
                        // a pure-entity delta; keep undo on the full snapshot.
                        self.poison_undo_recording();
                    }
                }
                let mut copied_context_sources = Vec::new();
                for (k, src_attribute, src_root) in attribute_xdicts {
                    let Some(new_attribute) = (match self.document.get_entity(h) {
                        Some(EntityType::Insert(ins)) => {
                            ins.attributes.get(k).map(|a| a.common.handle)
                        }
                        _ => None,
                    }) else {
                        continue;
                    };
                    let Some(new_root) = Self::clone_xdict_tree(
                        &mut self.document,
                        src_attribute,
                        src_root,
                        new_attribute,
                        &cross,
                        &owner_of,
                        &mut created_objects,
                    ) else {
                        continue;
                    };
                    if let Some(EntityType::Insert(ins)) = self.document.get_entity_mut(h) {
                        ins.attributes[k].common.xdictionary_handle = Some(new_root);
                    }
                    if let Some(source) = source_attributes.get(k) {
                        let mut source = source.clone();
                        source.common.xdictionary_handle = Some(new_root);
                        copied_context_sources.push(source);
                    }
                    self.poison_undo_recording();
                }
                if !copied_context_sources.is_empty() {
                    crate::annotative::transform_insert_attribute_contexts(
                        &mut self.document,
                        &copied_context_sources,
                        t,
                    );
                }
                if !cloned_xdict && !annotation_scales.is_empty() {
                    for scale_handle in annotation_scales {
                        crate::annotative::create_annotation_context(
                            &mut self.document,
                            h,
                            scale_handle,
                        );
                    }

                    // Annotation contexts add dictionary/object records outside the entity
                    // delta itself, so keep undo on the safe full-snapshot path.
                    if self.is_recording_undo() {
                        self.poison_undo_recording();
                    }
                }
                // Delta-undo: a copy's before-image is "nothing" (undo erases it).
                if self.is_recording_undo() {
                    self.record_undo_before(h, None);
                }
            }
            copies.push((src_handle, h));
            if !h.is_null() {
                handle_map.insert(src_handle, h);
            }
        }
        // A copied LEADER must reference the copied annotation, never the
        // source annotation. Both entities now exist, so remap the stored handle.
        let leader_links: Vec<(Handle, Handle)> = handle_map
            .iter()
            .filter_map(|(&source_handle, &copied_handle)| {
                let EntityType::Leader(source_leader) = self.document.get_entity(source_handle)?
                else {
                    return None;
                };

                let copied_annotation = handle_map
                    .get(&source_leader.annotation_handle)
                    .copied()
                    .unwrap_or(Handle::NULL);

                Some((copied_handle, copied_annotation))
            })
            .collect();

        for (leader_handle, annotation_handle) in leader_links {
            if let Some(EntityType::Leader(leader)) = self.document.get_entity_mut(leader_handle) {
                leader.annotation_handle = annotation_handle;
            }
        }
        remap_copied_reactors(&mut self.document, &handle_map);
        crate::copy_fixups::remap_copied_viewport_clips(&mut self.document, &handle_map, false);
        self.copy_viewport_layer_overrides(
            handle_map.iter().map(|(source, copy)| (*source, *copy)),
        );
        // A tree cloned in one pass can hold refs to sibling copied entities;
        // only once every copy exists can those resolve.
        remap_copied_xdict_cross_refs(&mut self.document, &handle_map, &created_objects);
        crate::entities::property_sets::adopt_copies(&mut self.document, handle_map.values().copied());
        CopiedRecords { copies, handle_map }
    }
}
