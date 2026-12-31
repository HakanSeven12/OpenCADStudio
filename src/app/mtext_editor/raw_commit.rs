//! One validated Apply / Save path and the editor's undo history. A failed
//! commit keeps the draft and says why; an unchanged one changes nothing.
use super::*;

/// How the draft of an edited entity is saved.
struct DraftSave {
    field_host: Option<super::raw_field::FieldHost>,
    annotative: bool,
    keep_width: bool,
    joins_run: Option<u64>,
    /// How far the text's point went with its justification.
    moved: DVec3,
}

/// Every editor value one undo step brings back, not only the text.
macro_rules! editor_history {
    ($($field:ident: $ty:ty),* $(,)?) => {
        #[derive(Clone, Debug, PartialEq)]
        pub(super) struct EditorSnapshot { raw: String, $($field: $ty),* }
        impl MTextEditorState {
            fn snapshot(&self) -> EditorSnapshot {
                EditorSnapshot { raw: self.content.text(), $($field: self.$field.clone()),* }
            }
            fn restore(&mut self, snapshot: EditorSnapshot) {
                self.content = text_editor::Content::with_text(&snapshot.raw);
                $(self.$field = snapshot.$field;)*
                self.caret_blink_on = true;
            }
        }
    }
}
editor_history! {
    height: String, height_dirty: bool, rotation: String, rotation_dirty: bool,
    style: String, font: String, width: String, object_style: super::raw_style::ObjectStyle,
    object_color: Option<document::types::Color>, color_aci: u16, oblique: String, char_space: String,
    annotative: bool, attachment: AttachmentPoint, line_spacing: f64, rect_width: f64, rect_height: String,
    line_spacing_style: document::entities::LineSpacingStyle, line_spacing_draft: Option<String>,
    mask_draft: Option<super::entity_options::MaskDraft>,
    direction: Option<document::entities::DrawingDirection>,
    field_host: Option<super::raw_field::FieldHost>,
    pos: DVec3, moved: DVec3,
    sel: Option<(usize, usize)>, caret: usize, sel_anchor: usize,
    typing_format: super::raw_edit::TypingFormat, rect_width_draft: Option<String>,
}

impl MTextEditorState {
    /// Record the state before a change, as one undo step.
    pub(in crate::app) fn record_undo(&mut self) {
        let snapshot = self.snapshot();
        if self.undo.last() != Some(&snapshot) {
            self.undo.push(snapshot);
            if self.undo.len() > 100 {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
    }

    /// The colour the whole text is drawn with: the object's own, or a
    /// whole-text colour where the target has no object colour.
    pub(in crate::app) fn whole_text_color(&self) -> document::types::Color {
        self.object_color.unwrap_or_else(|| {
            if matches!(self.color_aci, 0 | 256) {
                self.original
                    .as_ref()
                    .map_or(document::types::Color::ByLayer, |m| m.common.color)
            } else {
                document::types::Color::from_index(self.color_aci as i16)
            }
        })
    }

    /// Why the draft cannot be saved yet: a field that is not a valid number.
    pub(in crate::app) fn draft_error(&self) -> Option<&'static str> {
        use crate::ui::window::mtext_dialogs::typed;
        let positive = |value: Option<f64>| value.is_some_and(|v| v > 0.0);
        let valid = positive(typed::length(&self.height))
            && positive(typed::factor(&self.width))
            && self.rotation_input_value().is_some();
        if !valid {
            return Some("MTEXT: enter a valid height, width factor and rotation before saving.");
        }
        self.mask_scale_value()
            .is_none()
            .then_some("MTEXT: the mask border offset factor must be from 1 to 5.")
    }
}

impl MTextEditorState {
    /// What the status bar's box-width field shows.
    pub(in crate::app) fn rect_width_field(&self) -> String {
        self.rect_width_draft
            .clone()
            .unwrap_or_else(|| crate::entities::common::format_length(self.rect_width))
    }

    /// Characters in the text (a fraction counts its glyphs), not counting
    /// paragraph breaks.
    pub(in crate::app) fn visible_character_count(&self) -> usize {
        doc_to_cells(&self.doc)
            .iter()
            .filter(|c| !matches!(c, Cell::Break(..)))
            .count()
    }

    /// The laid-out boxes of what prints: characters other than spaces, and
    /// stacked text. An empty line's caret slot and a space carry the height
    /// of their group but show nothing, so they do not size the frame. All
    /// boxes while nothing prints yet.
    fn inked_boxes(&self) -> Vec<&crate::entities::text_support::GlyphBox> {
        let cells = doc_to_cells(&self.doc);
        let inked: Vec<&crate::entities::text_support::GlyphBox> = self
            .glyph_boxes
            .iter()
            .filter(|b| b.xmax - b.xmin > 1e-6)
            .filter(|b| match cells.get(b.vis) {
                Some(Cell::Char(c, _)) => !c.is_whitespace(),
                Some(Cell::Break(..)) | None => false,
                Some(_) => true,
            })
            .collect();
        if inked.is_empty() {
            self.glyph_boxes.iter().collect()
        } else {
            inked
        }
    }

    /// The editor frame's width: the defined box width, widened to the laid-out
    /// text when an unbreakable word runs past it. A multileader's label
    /// without a width is not wrapped: its frame hugs the text, with room for
    /// the caret.
    pub(in crate::app) fn frame_width(&self) -> f64 {
        let (lo, hi) = self
            .inked_boxes()
            .iter()
            .fold((f32::MAX, f32::MIN), |(lo, hi), b| {
                (lo.min(b.local[0]), hi.max(b.local[2]))
            });
        let measured = if hi >= lo { f64::from(hi - lo) } else { 0.0 };
        if self.hug_text && !self.keep_width {
            measured + self.text_height() * 0.5
        } else {
            self.rect_width.max(measured)
        }
    }

    /// The text height the editor frame is sized by: the tallest laid-out
    /// character (an inline `\H` sizes the text, not the object's height),
    /// the object's height while nothing is laid out.
    pub(in crate::app) fn text_height(&self) -> f64 {
        let tallest = self
            .inked_boxes()
            .iter()
            .filter(|b| b.xmax - b.xmin > 1e-6)
            .map(|b| f64::from(b.ymax - b.ymin))
            .filter(|h| h.is_finite())
            .fold(0.0, f64::max);
        if tallest > 1e-9 {
            tallest
        } else {
            self.height_value()
        }
    }

    /// The editor frame's top and bottom edges in the layout frame (y up from
    /// the text location): the text that prints with half a text height round
    /// it, down to the last line, and at least 1.8 text heights deep so a short
    /// text has room to grow. An empty line takes one text height of it, however
    /// high the group that holds it.
    pub(in crate::app) fn frame_extent(&self) -> (f32, f32) {
        let height = self.text_height() as f32;
        let padding = height * 0.5;
        let inked = self.inked_boxes();
        let mut printed: Vec<f32> = inked.iter().map(|b| b.baseline).collect();
        printed.dedup();
        let empty = self
            .glyph_boxes
            .iter()
            .filter(|slot| !printed.contains(&slot.baseline))
            .map(|slot| [slot.ymin.max(slot.ymax - height), slot.ymax]);
        let [bottom, top] = inked
            .iter()
            .map(|b| [b.ymin, b.ymax])
            .chain(empty)
            .reduce(|a, b| [a[0].min(b[0]), a[1].max(b[1])])
            .unwrap_or_default();
        if let Some(fixed) = self.box_height() {
            // The box as it was drawn, and what of the text runs past it.
            let box_top = (fixed * self.box_drop()) as f32;
            return (top.max(box_top), bottom.min(box_top - fixed as f32));
        }
        let bottom = bottom.min(top.min(0.0) - height * 1.8) - padding;
        let top = top + padding;
        // What is left is the height of columns.
        let columns = typed::length(&self.rect_height).unwrap_or(0.0).max(0.0) as f32;
        (top, bottom.min(top - columns))
    }

    /// The left and the top edge of what is laid out, from the text's location.
    fn text_corner(&self) -> [f64; 2] {
        let edges = self.glyph_boxes.iter().map(|b| [b.xmin, b.ymax]);
        let corner = edges.reduce(|a, b| [a[0].min(b[0]), a[1].max(b[1])]);
        corner.unwrap_or_default().map(f64::from)
    }

    /// The height given to the box. Columns use the field for their own.
    fn box_height(&self) -> Option<f64> {
        typed::length(&self.rect_height)
            .filter(|height| self.column_type == 0 && *height > 0.0)
    }

    /// Where the attachment point is on the box's height: 0 at the top, 1 at
    /// the bottom.
    fn box_drop(&self) -> f64 {
        use AttachmentPoint as A;
        match self.attachment {
            A::TopLeft | A::TopCenter | A::TopRight => 0.0,
            A::MiddleLeft | A::MiddleCenter | A::MiddleRight => 0.5,
            A::BottomLeft | A::BottomCenter | A::BottomRight => 1.0,
        }
    }

    /// Where the attachment point is on the box's width: 0 at the left, 1 at
    /// the right.
    fn box_share(&self) -> f64 {
        match self.box_growth() {
            2.0 => 0.5,
            growth if growth < 0.0 => 1.0,
            _ => 0.0,
        }
    }

    /// Move the text's location in the frame the text is laid out in.
    fn shift(&mut self, right: f64, up: f64) {
        let (sin, cos) = self.rotation_input_value().unwrap_or(0.0).sin_cos();
        let by = self.axes[0] * (right * cos - up * sin) + self.axes[1] * (right * sin + up * cos);
        self.pos += by;
        self.moved += by;
    }

    /// The height drag of the box: its top edge stays, whichever point of it
    /// the text hangs on.
    pub(in crate::app) fn drag_box_height(&mut self, height: f64) {
        let before = self.box_height().unwrap_or_else(|| {
            let (top, bottom) = self.frame_extent();
            f64::from(top - bottom)
        });
        self.rect_height = height.to_string();
        if self.box_height().is_some() {
            self.shift(0.0, (before - height) * self.box_drop());
        }
    }

    /// Which way the box grows from its attachment point: 1 rightwards,
    /// 2 both ways (centred), -1 leftwards.
    pub(in crate::app) fn box_growth(&self) -> f32 {
        use AttachmentPoint as A;
        match self.attachment {
            A::TopCenter | A::MiddleCenter | A::BottomCenter => 2.0,
            A::TopRight | A::MiddleRight | A::BottomRight => -1.0,
            _ => 1.0,
        }
    }
}

impl crate::app::OpenCADStudio {
    /// Another attachment point for the text. The box stays where it is and
    /// the text goes to its place in it, so a text drawn over a cell of a
    /// title block is centred in the cell.
    pub(in crate::app) fn mtext_justify(&mut self, attachment: AttachmentPoint) {
        let as_cell = self.table_edit_ui.table_cell_editor.is_some();
        let Some(ed) = self.mtext_editor.as_mut() else {
            return;
        };
        ed.record_undo();
        // A table cell and a leader place their text themselves.
        let placed_by_owner = as_cell || ed.hug_text;
        let (share, drop, corner) = (ed.box_share(), ed.box_drop(), ed.text_corner());
        ed.attachment = attachment;
        self.rebuild_mtext_preview();
        let Some(ed) = self.mtext_editor.as_mut().filter(|_| !placed_by_owner) else {
            return;
        };
        // A side without a size of its own is as long as the text.
        let [left, top] = ed.text_corner();
        let right = if ed.rect_width > 0.0 {
            (ed.box_share() - share) * ed.rect_width
        } else {
            corner[0] - left
        };
        let up = match ed.box_height() {
            Some(height) => (drop - ed.box_drop()) * height,
            None => corner[1] - top,
        };
        ed.shift(right, up);
    }

    /// The status bar's box-width field: kept as typed; a positive number
    /// sets the box width, as the command's box does.
    pub(in crate::app) fn mtext_rect_width_field(&mut self, value: String) {
        let Some(ed) = self.mtext_editor.as_mut() else {
            return;
        };
        match crate::ui::window::mtext_dialogs::typed::length(&value).filter(|w| *w > 0.0) {
            Some(width) => {
                ed.record_undo();
                ed.rect_width = width;
                ed.keep_width = true;
                ed.rect_width_draft = (crate::entities::common::format_length(width) != value)
                    .then_some(value);
            }
            None => ed.rect_width_draft = Some(value),
        }
        self.rebuild_mtext_preview();
    }

    /// A ruler drag: `Some` width while it moves, `None` when it ends. The
    /// whole drag is one undo step.
    pub(in crate::app) fn mtext_box_drag(&mut self, width: Option<f64>) {
        let Some(ed) = self.mtext_editor.as_mut() else {
            return;
        };
        let Some(width) = width.filter(|w| w.is_finite() && *w > 0.0) else {
            ed.box_dragging = false;
            return;
        };
        if !ed.box_dragging {
            ed.record_undo();
            ed.box_dragging = true;
        }
        ed.rect_width = width;
        ed.rect_width_draft = None;
        ed.keep_width = true;
        self.rebuild_mtext_preview();
    }

    /// The spacing factor typed in the Paragraph menu: kept as typed; a
    /// factor from 0.25 to 4 applies at once, the accepted range.
    pub(in crate::app) fn mtext_line_spacing_input(&mut self, value: String) {
        let Some(ed) = self.mtext_editor.as_mut() else {
            return;
        };
        match crate::ui::window::mtext_dialogs::typed::factor(&value)
            .filter(|f| (0.25..=4.0).contains(f))
        {
            Some(factor) => {
                ed.record_undo();
                ed.line_spacing = factor;
                ed.line_spacing_draft = (super::raw_span::number(factor) != value).then_some(value);
            }
            None => ed.line_spacing_draft = Some(value),
        }
        self.rebuild_mtext_preview();
    }

    /// At least the factor (`false`) or exactly it (`true`).
    pub(in crate::app) fn mtext_line_spacing_mode(&mut self, exact: bool) {
        use document::entities::LineSpacingStyle as S;
        let Some(ed) = self.mtext_editor.as_mut() else {
            return;
        };
        let style = if exact { S::Exactly } else { S::AtLeast };
        if ed.line_spacing_style != style {
            ed.record_undo();
            ed.line_spacing_style = style;
        }
        self.rebuild_mtext_preview();
    }

    pub(in crate::app) fn mtext_undo(&mut self) {
        if let Some(ed) = self.mtext_editor.as_mut() {
            if let Some(previous) = ed.undo.pop() {
                ed.redo.push(ed.snapshot());
                ed.restore(previous);
            }
        }
        self.rebuild_mtext_preview();
    }

    pub(in crate::app) fn mtext_redo(&mut self) {
        if let Some(ed) = self.mtext_editor.as_mut() {
            if let Some(next) = ed.redo.pop() {
                ed.undo.push(ed.snapshot());
                ed.restore(next);
            }
        }
        self.rebuild_mtext_preview();
    }

    fn mtext_commit_error(&mut self, message: &str) {
        self.command_line.push_error(crate::t!(message).as_ref());
    }

    /// Save an emptied draft: closing one erases the MTEXT it edited or
    /// discards the new text. Returns whether the draft was saved.
    fn commit_empty_mtext(&mut self, i: usize, editing: Option<Handle>, keep_open: bool) -> bool {
        let emptied_mtext = editing.filter(|h| {
            matches!(
                self.tabs[i].scene.session.document.get_entity(*h),
                Some(EntityType::MText(_))
            )
        });
        if let Some(h) = emptied_mtext.filter(|_| !keep_open) {
            // Save & Close on an emptied MTEXT erases it, one undo step.
            if self.tabs[i].scene.is_layer_locked(h) {
                self.mtext_commit_error(
                    "MTEXT: the target layer is locked; the draft was not saved.",
                );
                return false;
            }
            self.close_mtext_editor();
            self.erase_selected_handles(i, &[h]);
            return true;
        }
        if editing.is_some() {
            self.mtext_commit_error(
                "MTEXT: an existing entity cannot be emptied here; use the drawing's delete command.",
            );
        } else if !keep_open {
            self.close_mtext_editor();
            self.refresh_properties();
        }
        false
    }

    /// Write the draft to the entity `h` it edits, when something differs.
    /// Returns false when the draft could not be saved.
    fn update_from_mtext_draft(&mut self, i: usize, h: Handle, mt: MText, save: DraftSave) -> bool {
        let DraftSave { field_host, annotative, keep_width, joins_run, moved } = save;
        if self.tabs[i].scene.is_layer_locked(h) {
            self.mtext_commit_error(
                "MTEXT: the target layer is locked; the draft was not saved.",
            );
            return false;
        }
        let (unchanged, annotation_changed) = match self.tabs[i].scene.session.document.get_entity(h) {
            Some(EntityType::MText(t)) => (
                t.value == mt.value
                    && moved == DVec3::ZERO
                    && t.height == mt.height
                    && t.rotation == mt.rotation
                    && t.dwg_x_direction == mt.dwg_x_direction
                    && t.common.color == mt.common.color
                    && t.style == mt.style
                    && t.attachment_point == mt.attachment_point
                    && t.line_spacing_factor == mt.line_spacing_factor
                    && t.line_spacing_style == mt.line_spacing_style
                    && t.rectangle_width == mt.rectangle_width
                    && t.rectangle_height == mt.rectangle_height
                    && t.column_data == mt.column_data
                    && t.background_fill_flags == mt.background_fill_flags
                    && t.background_scale == mt.background_scale
                    && t.background_color == mt.background_color
                    && t.drawing_direction == mt.drawing_direction
                    && t.is_annotative == mt.is_annotative,
                t.is_annotative != mt.is_annotative,
            ),
            Some(EntityType::MultiLeader(ml)) => (
                ml.context.text_string == mt.value
                    && ml.context.text_height == mt.height
                    && ml.context.line_spacing_factor == mt.line_spacing_factor
                    && ml.context.line_spacing_style == mt.line_spacing_style
                    && !(keep_width
                        && mt.rectangle_width > 0.0
                        && ml.context.text_width != mt.rectangle_width),
                false,
            ),
            _ => {
                self.mtext_commit_error(
                    "MTEXT: the target entity no longer exists; the draft was not saved.",
                );
                return false;
            }
        };
        if !unchanged {
            let mut pending_fields = None;
            self.push_undo_snapshot(i, "MTEXT");
            match self.tabs[i].scene.session.document.get_entity_mut(h) {
                Some(EntityType::MText(t)) => {
                    if let Some(host) = &field_host {
                        // The fields' container gets the new template and
                        // checksum; every FIELD object stays as it is.
                        pending_fields = Some((host.clone(), mt.value.clone()));
                    }
                    t.value = mt.value;
                    t.height = mt.height;
                    t.rotation = mt.rotation;
                    t.dwg_x_direction = mt.dwg_x_direction;
                    t.common.color = mt.common.color;
                    t.style = mt.style;
                    t.attachment_point = mt.attachment_point;
                    t.insertion_point.x += moved.x;
                    t.insertion_point.y += moved.y;
                    t.insertion_point.z += moved.z;
                    t.line_spacing_factor = mt.line_spacing_factor;
                    t.line_spacing_style = mt.line_spacing_style;
                    t.rectangle_width = mt.rectangle_width;
                    t.rectangle_height = mt.rectangle_height;
                    t.column_data = mt.column_data;
                    t.background_fill_flags = mt.background_fill_flags;
                    t.background_scale = mt.background_scale;
                    t.background_color = mt.background_color;
                    t.drawing_direction = mt.drawing_direction;
                }
                Some(EntityType::MultiLeader(ml)) => {
                    crate::entities::multileader::set_text(ml, mt.value);
                    ml.context.text_height = mt.height;
                    ml.context.line_spacing_factor = mt.line_spacing_factor;
                    ml.context.line_spacing_style = mt.line_spacing_style;
                    if keep_width && mt.rectangle_width > 0.0 {
                        crate::entities::multileader::set_text_width(ml, mt.rectangle_width);
                    }
                }
                _ => unreachable!("target checked before the change"),
            }
            crate::entities::multileader_text::settle_in(
                &mut self.tabs[i].scene.session.document,
                h,
            );
            if let Some((host, value)) = pending_fields {
                host.save(&mut self.tabs[i].scene.session.document, h, &value);
            }
            // The annotation scales change only with the annotative flag.
            if annotation_changed {
                crate::scene::annotative::set_entity_annotative(
                    &mut self.tabs[i].scene.session.document,
                    h,
                    annotative,
                );
                if annotative {
                    if let Some(scale) = self.tabs[i].scene.creation_annotation_scale_handle() {
                        crate::scene::annotative::create_annotation_context(
                            &mut self.tabs[i].scene.session.document,
                            h,
                            scale,
                        );
                    }
                }
            }
            self.tabs[i].scene.sync_displayed_annotation_context(h);
            self.tabs[i]
                .scene
                .bump_entities(&[(h, crate::scene::ChangeKind::Modified)]);
            self.tabs[i].dirty = true;
            if let Some(run) = joins_run {
                // Push the change now, so it can join the run of the
                // command that made the entity.
                self.finish_pending_history(i);
                self.tabs[i].history.join_run(run);
            }
        }
        true
    }

    /// Draw a new MTEXT from the draft. `None` when it could not be saved.
    fn create_from_mtext_draft(
        &mut self,
        i: usize,
        mut mt: MText,
        field_host: Option<super::raw_field::FieldHost>,
        annotative: bool,
    ) -> Option<Handle> {
        let layer = self
            .text_layer(i)
            .unwrap_or_else(|| self.tabs[i].active_layer.clone());
        if self.tabs[i]
            .scene
            .session.document
            .layers
            .get(&layer)
            .is_some_and(|l| l.is_locked())
        {
            self.mtext_commit_error(
                "MTEXT: the target layer is locked; the draft was not saved.",
            );
            return None;
        }
        let plane = if self.tabs[i].editing_model_space() {
            self.tabs[i].ucs_xform().working_plane()
        } else {
            crate::command::WorkingPlane::default()
        };
        let position = plane.to_local(DVec3::new(
            mt.insertion_point.x,
            mt.insertion_point.y,
            mt.insertion_point.z,
        ));
        mt.insertion_point = Vector3::new(position.x, position.y, position.z);
        self.push_undo_snapshot(i, "MTEXT");
        let style_name = mt.style.clone();
        let value = mt.value.clone();
        let Some(h) = self.commit_new_text(plane.place_entity(EntityType::MText(Box::new(mt))))
        else {
            self.mtext_commit_error("MTEXT: creation failed; the draft was retained.");
            return None;
        };
        // Fields inserted while the text was new belong to it now.
        if let Some(host) = &field_host {
            host.save(&mut self.tabs[i].scene.session.document, h, &value);
        }
        if annotative {
            if let Some(scale) = self.tabs[i].scene.creation_annotation_scale_handle() {
                crate::scene::annotative::create_annotation_context(
                    &mut self.tabs[i].scene.session.document,
                    h,
                    scale,
                );
            }
            // A style that matches orientation to the layout passes it on.
            crate::scene::annotative::apply_style_orientation(
                &mut self.tabs[i].scene.session.document,
                h,
                &style_name,
            );
        }
        self.tabs[i].dirty = true;
        Some(h)
    }

    /// Keep the editor open on the entity Apply saved the draft to.
    fn keep_editing_mtext(&mut self, i: usize, handle: Handle) {
        // The editor now edits what was saved: the next Apply compares
        // against it, and undo starts over from it.
        let original = match self.tabs[i].scene.session.document.get_entity(handle) {
            Some(EntityType::MText(t)) => Some((**t).clone()),
            _ => None,
        };
        let Some(ed) = self.mtext_editor.as_mut() else {
            return;
        };
        ed.editing = Some(handle);
        if let Some(original) = original {
            ed.opened_rotation = crate::entities::mtext_plane::reading_angle(&original);
            let plane = crate::entities::mtext_plane::own_plane(&original).unwrap_or_default();
            ed.axes = [plane.x, plane.y];
            let degrees = format!("{:.6}", ed.opened_rotation.to_degrees());
            ed.rotation = degrees
                .trim_end_matches('0')
                .trim_end_matches('.')
                .to_string();
            ed.height_opened = original.height;
            ed.original = Some(original);
        }
        ed.moved = DVec3::ZERO;
        ed.height_dirty = false;
        ed.rotation_dirty = false;
        ed.object_color = None;
        ed.mask_draft = None;
        ed.direction = None;
        ed.undo.clear();
        ed.redo.clear();
        self.rebuild_mtext_preview();
        if matches!(self.tabs[i].scene.session.document.get_entity(handle), Some(EntityType::MText(_))) {
            self.tabs[i].scene.set_mtext_editor_hidden(Some(handle));
            if let Some(ed) = self.mtext_editor.as_mut() {
                ed.hidden_source_tab = Some(self.tabs[i].id);
            }
            self.refresh_selected_grips();
        }
    }

    /// Save the draft to the drawing: a new MTEXT is created, an edited one
    /// changes only when something differs. `keep_open` is Apply: the editor
    /// stays on the saved entity. Returns whether the draft was saved; when
    /// it was not, the editor and its draft stay as they were, except that
    /// closing an empty new text discards it.
    pub(in crate::app) fn commit_mtext_draft(&mut self, keep_open: bool) -> bool {
        if self.table_edit_ui.table_cell_editor.is_some() {
            return self.commit_table_cell_editor();
        }
        let i = self.active_tab;
        let Some(ed) = self.mtext_editor.as_ref() else {
            return false;
        };
        if let Some(error) = ed.draft_error() {
            self.mtext_commit_error(error);
            return false;
        }
        if self.command_line_ui.command_mtext_input {
            if keep_open {
                self.rebuild_mtext_preview();
            } else {
                let text = ed.build_mtext().value;
                self.record_text(&text, true);
                self.pending.pending_command_editor_text = Some(text);
                self.command_line_ui.command_mtext_input = false;
                self.close_mtext_editor();
                self.refresh_properties();
            }
            return true;
        }
        let editing = ed.editing;
        let joins_run = ed.joins_run;
        let keep_width = ed.keep_width;
        let moved = ed.moved;
        let field_host = ed.field_host.clone();
        // A FIELD host's template is made from its edited text; a value
        // re-serialised with whole-text defaults no longer matches it.
        if field_host.is_some() && ed.build_mtext().value != ed.content.text() {
            self.mtext_commit_error(&super::raw_adapter::EditError::FieldText.to_string());
            return false;
        }
        // Empty is what the text shows: formatting codes alone (`{\H0.7x;}`)
        // leave nothing to see.
        let empty = super::raw_edit::editor_document(&ed.content.text())
            .to_plain_text()
            .trim()
            .is_empty();
        let mut mt = ed.build_mtext();
        if empty {
            return self.commit_empty_mtext(i, editing, keep_open);
        }
        let annotative = mt.is_annotative
            || editing.is_none()
                && crate::scene::annotative::text_style_is_annotative(
                    &self.tabs[i].scene.session.document,
                    &mt.style,
                );
        mt.is_annotative = annotative;
        if editing.is_none() || joins_run.is_some() {
            self.record_text(&mt.value, true);
        } else {
            self.record_gap("a text was edited here, which a script cannot repeat");
        }
        let handle = if let Some(h) = editing {
            let save = DraftSave { field_host, annotative, keep_width, joins_run, moved };
            if !self.update_from_mtext_draft(i, h, mt, save) {
                return false;
            }
            h
        } else {
            match self.create_from_mtext_draft(i, mt, field_host, annotative) {
                Some(h) => h,
                None => return false,
            }
        };
        if keep_open {
            self.keep_editing_mtext(i, handle);
        } else {
            self.close_mtext_editor();
        }
        self.refresh_properties();
        true
    }
}

#[cfg(test)]
mod tests {
    use crate::app::{Message, OpenCADStudio};
    use crate::ui::messages::MTextMsg;
    use document::{EntityType, Handle, MText};
    use glam::DVec3;

    fn app() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        app.tabs
            .push(crate::app::tab_document::DocumentTab::new_drawing(1));
        app.active_tab = 1;
        app
    }
    fn with_text(raw: &str) -> (OpenCADStudio, Handle) {
        let mut app = app();
        let mut mt = MText::with_value(raw, document::types::Vector3::new(0., 0., 0.));
        mt.common.color = document::types::Color::Index(5);
        mt.height = 2.5;
        let h = app.tabs[1]
            .scene
            .session.document
            .add_entity(EntityType::MText(Box::new(mt)))
            .unwrap();
        app.open_mtext_editor(DVec3::ZERO, Some(h), raw, 2.5, None);
        (app, h)
    }
    fn mt_of(app: &OpenCADStudio, h: Handle) -> &MText {
        let Some(EntityType::MText(mt)) = app.tabs[1].scene.session.document.get_entity(h) else {
            panic!()
        };
        mt
    }
    fn mtexts(app: &OpenCADStudio) -> usize {
        app.tabs[1]
            .scene
            .session.document
            .entities()
            .filter(|e| matches!(e, EntityType::MText(_)))
            .count()
    }

    #[test]
    fn an_unchanged_apply_changes_nothing_in_the_drawing() {
        let (mut app, h) = with_text(r"\pxqc;ab");
        let before = mt_of(&app, h).clone();
        app.tabs[1].dirty = false;
        app.mtext_apply();
        assert!(!app.tabs[1].dirty);
        assert_eq!(mt_of(&app, h), &before);
    }

    #[test]
    fn an_untouched_height_and_line_spacing_are_saved_exactly() {
        let mut app = app();
        let mut mt = MText::with_value("ab", document::types::Vector3::new(0., 0., 0.));
        mt.height = 2.123456789;
        mt.line_spacing_factor = 1.1;
        let h = app.tabs[1]
            .scene
            .session.document
            .add_entity(EntityType::MText(Box::new(mt)))
            .unwrap();
        app.open_mtext_editor(DVec3::ZERO, Some(h), "ab", 2.123456789, None);
        // The field shows the rounded height; the drawing keeps the exact one.
        assert_eq!(app.mtext_editor.as_ref().unwrap().height, "2.1235");
        let before = mt_of(&app, h).clone();
        app.tabs[1].dirty = false;
        app.mtext_apply();
        assert!(!app.tabs[1].dirty);
        assert_eq!(mt_of(&app, h), &before);
        // A typed height is saved as typed, and is then the exact one.
        let _ = app.update(Message::MText(MTextMsg::Height("3".into())));
        app.mtext_apply();
        assert_eq!(mt_of(&app, h).height, 3.0);
        assert_eq!(mt_of(&app, h).line_spacing_factor, 1.1);
        // Undo of the typing goes back to the exact opened height.
        let _ = app.update(Message::MText(MTextMsg::Height("4".into())));
        app.mtext_undo();
        assert_eq!(app.mtext_editor.as_ref().unwrap().height_value(), 3.0);
    }

    #[test]
    fn an_invalid_field_keeps_the_draft_open_and_the_entity_as_it_was() {
        let (mut app, h) = with_text("ab");
        let before = mt_of(&app, h).clone();
        app.mtext_type("c");
        let _ = app.update(Message::MText(MTextMsg::Height("x".into())));
        let _ = app.update(Message::MText(MTextMsg::Ok));
        assert!(app.mtext_editor.is_some());
        assert_eq!(mt_of(&app, h), &before);
        assert_eq!(app.mtext_editor.as_ref().unwrap().content.text(), "abc");
        // Corrected, it saves and closes.
        let _ = app.update(Message::MText(MTextMsg::Height("3".into())));
        let _ = app.update(Message::MText(MTextMsg::Ok));
        assert!(app.mtext_editor.is_none());
        assert_eq!(mt_of(&app, h).value, "abc");
        assert_eq!(mt_of(&app, h).height, 3.0);
    }

    #[test]
    fn save_and_close_erases_an_emptied_text_and_a_new_empty_one_is_dropped() {
        let (mut app, h) = with_text("ab");
        let ed = app.mtext_editor.as_mut().unwrap();
        ed.sel = Some((0, 2));
        app.mtext_delete();
        assert!(app.mtext_commit());
        assert!(app.mtext_editor.is_none());
        let i = app.active_tab;
        assert!(app.tabs[i].scene.session.document.get_entity(h).is_none());
        let mut app = self::app();
        app.open_mtext_editor(DVec3::ZERO, None, "", 2.5, None);
        assert!(!app.mtext_commit());
        assert!(app.mtext_editor.is_none());
        assert_eq!(mtexts(&app), 0);
    }

    #[test]
    fn a_new_text_takes_typing_after_its_height_is_changed() {
        let mut app = app();
        app.open_mtext_editor(DVec3::ZERO, None, "", 2.5, None);
        let _ = app.update(Message::MText(MTextMsg::Height("5".into())));
        let _ = app.update(Message::MText(MTextMsg::Height("50".into())));
        // A click right of an empty text's phantom glyph.
        let _ = app.update(Message::MText(MTextMsg::SelStart(1)));
        app.mtext_type("a");
        app.mtext_type("b");
        let ed = app.mtext_editor.as_ref().unwrap();
        assert_eq!(ed.content.text(), "ab");
        assert_eq!(ed.height, "50");
    }

    #[test]
    fn repeated_apply_on_a_new_text_updates_the_one_it_created() {
        let mut app = app();
        app.open_mtext_editor(DVec3::ZERO, None, "a", 2.5, None);
        app.mtext_apply();
        app.mtext_type("b");
        app.mtext_apply();
        assert_eq!(mtexts(&app), 1);
        let h = app.mtext_editor.as_ref().unwrap().editing.unwrap();
        assert_eq!(mt_of(&app, h).value, "ab");
    }

    #[test]
    fn whole_text_colour_is_the_entity_colour_and_the_text_is_not_rewritten() {
        let (mut app, h) = with_text(r"\pxqc,t4;a{\C1;b}");
        let _ = app.update(Message::MText(MTextMsg::ColorChanged(document::types::Color::Index(3))));
        assert_eq!(
            app.mtext_editor.as_ref().unwrap().whole_text_color(),
            document::types::Color::Index(3)
        );
        assert!(app.mtext_commit());
        assert_eq!(
            mt_of(&app, h).common.color,
            document::types::Color::Index(3)
        );
        assert_eq!(mt_of(&app, h).value, r"\pxqc,t4;a{\C1;b}");
    }

    #[test]
    fn one_undo_brings_back_every_value_of_the_step() {
        let (mut app, h) = with_text("ab");
        let _ = app.update(Message::MText(MTextMsg::Rotation("45".into())));
        let _ = app.update(Message::MText(MTextMsg::ColorChanged(document::types::Color::Index(3))));
        app.mtext_type("c");
        app.mtext_undo();
        assert_eq!(app.mtext_editor.as_ref().unwrap().content.text(), "ab");
        app.mtext_undo();
        assert_eq!(app.mtext_editor.as_ref().unwrap().object_color, None);
        app.mtext_undo();
        let ed = app.mtext_editor.as_ref().unwrap();
        assert_eq!(ed.rotation, "0");
        assert!(!ed.rotation_dirty);
        app.mtext_redo();
        app.mtext_redo();
        app.mtext_redo();
        assert!(app.mtext_commit());
        let mt = mt_of(&app, h);
        assert_eq!(mt.value, "abc");
        assert_eq!(mt.common.color, document::types::Color::Index(3));
        assert!((mt.rotation.to_degrees() - 45.0).abs() < 1e-9);
    }

    #[test]
    fn a_locked_layer_keeps_the_draft() {
        let (mut app, h) = with_text("ab");
        let layer = mt_of(&app, h).common.layer.clone();
        app.tabs[1]
            .scene
            .session.document
            .layers
            .get_mut(&layer)
            .unwrap()
            .lock();
        app.mtext_type("c");
        assert!(!app.mtext_commit());
        assert!(app.mtext_editor.is_some());
        assert_eq!(mt_of(&app, h).value, "ab");
    }
}
