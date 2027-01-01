// In-place single-line TEXT editor: a plain field positioned over the text,
// or at the insertion click for new text. Enter commits the draft.
//
// This module also hosts `begin_text_edit`, the shared router that opens the
// right in-place editor (this plain box, or the rich MText editor) for any
// text-bearing entity, plus the field read/write helpers both editors use to
// commit back to the correct entity slot.

use document::types::Vector3;
use document::{EntityType, Handle, Text};
use glam::DVec3;

/// Which text slot of which entity an editor session reads from and writes to.
/// `Text`/`AttDef`/`AttEnt`/`Dim`/`Tolerance` are plain (single-line box);
/// `MText`/`MLeader` are rich (MText editor).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TextEntityField {
    /// `Text.value`.
    Text,
    /// `AttributeDefinition.default_value`.
    AttDef,
    /// `AttributeEntity` value.
    AttEnt,
    /// `Dimension` text override (`base.text`).
    Dim,
    /// `Tolerance.text` (feature-control-frame string).
    Tolerance,
    /// `MText.value`.
    MText,
    /// `MultiLeader.context.text_string`.
    MLeader,
}

impl TextEntityField {
    /// True for fields edited with the rich MText editor.
    pub fn is_rich(self) -> bool {
        matches!(self, TextEntityField::MText | TextEntityField::MLeader)
    }
}

/// Read the current text of an entity's editable slot, or `None` if the entity
/// carries no editable text.
pub fn read_text_field(entity: &EntityType) -> Option<(String, TextEntityField)> {
    match entity {
        EntityType::Text(t) => Some((t.value.clone(), TextEntityField::Text)),
        EntityType::MText(m) => Some((m.value.clone(), TextEntityField::MText)),
        EntityType::AttributeDefinition(a) => {
            Some((a.default_value.clone(), TextEntityField::AttDef))
        }
        EntityType::AttributeEntity(a) => {
            Some((a.get_value().to_string(), TextEntityField::AttEnt))
        }
        EntityType::Dimension(d) => Some((
            crate::entities::dimension::dimension_text_override(d.base())
                .unwrap_or_default()
                .to_string(),
            TextEntityField::Dim,
        )),
        EntityType::Tolerance(t) => Some((t.text.clone(), TextEntityField::Tolerance)),
        EntityType::MultiLeader(ml) => {
            Some((ml.context.text_string.clone(), TextEntityField::MLeader))
        }
        _ => None,
    }
}

/// Write `value` into an entity's editable slot. Returns true on a match.
pub fn write_text_field(entity: &mut EntityType, field: TextEntityField, value: String) -> bool {
    match (entity, field) {
        (EntityType::Text(t), TextEntityField::Text) => t.value = value,
        (EntityType::MText(m), TextEntityField::MText) => m.value = value,
        (EntityType::AttributeDefinition(a), TextEntityField::AttDef) => a.default_value = value,
        (EntityType::AttributeEntity(a), TextEntityField::AttEnt) => a.set_value(value),
        (EntityType::Dimension(d), TextEntityField::Dim) => {
            // Both override slots, as the Properties row writes them: a stale
            // `user_text` would otherwise keep winning over the new text.
            crate::entities::dimension::set_dimension_text_override(
                d.base_mut(),
                (!value.trim().is_empty()).then_some(value),
            );
        }
        (EntityType::Tolerance(t), TextEntityField::Tolerance) => t.text = value,
        (EntityType::MultiLeader(ml), TextEntityField::MLeader) => {
            crate::entities::multileader::set_text(ml, value);
        }
        _ => return false,
    }
    true
}

fn vec3(v: Vector3) -> DVec3 {
    DVec3::new(v.x, v.y, v.z)
}

/// Live state of the open in-place TEXT editor. Absent (`None`) when no editor
/// is up.
pub struct TextInlineState {
    /// World insertion point (WCS, same convention the committed entity uses).
    pub pos: DVec3,
    /// The plain text being entered.
    pub value: String,
    /// Text height (drawing units), used when creating a new TEXT entity.
    pub height: f64,
    /// `Some` when editing an existing entity; `None` for a fresh TEXT.
    pub editing: Option<Handle>,
    /// Which entity slot this session writes to on commit.
    pub field: TextEntityField,
    /// Fully prepared entity supplied by the interactive TEXT command. Editing
    /// existing text and legacy direct-open paths leave this empty.
    pub creation: Option<Text>,
    /// Canvas-space left edge and vertical centre of the text, or the click
    /// position when the drawing has no visible text to measure.
    pub screen_anchor: iced::Point,
    /// Width of the original text in the drawing at the time editing began.
    pub drawn_width_px: f32,
    /// The field's font size: the text's height on screen when the editor
    /// opened, so it reads at the size the drawing shows it.
    pub font_px: f32,
    /// The Persian or Arabic characters typed here, with the English character
    /// of the key of each.
    pub typed_keys: std::collections::HashMap<char, char>,
}

impl TextInlineState {
    /// The text as the keys of an English keyboard: what the fonts with
    /// mirrored Persian letters have their letters at. Text with a letter that
    /// was not typed here (a pasted one) stays as it is.
    fn as_keys(&self) -> Option<String> {
        self.value
            .chars()
            .map(|ch| match self.typed_keys.get(&ch) {
                None if is_arabic_script(ch) => None,
                key => Some(key.copied().unwrap_or(ch)),
            })
            .collect()
    }
}

/// Whether a Persian or Arabic keyboard types `ch` and an English one does not:
/// letters, digits, signs, and the joiners between letters.
fn is_arabic_script(ch: char) -> bool {
    matches!(ch, '\u{600}'..='\u{6FF}' | '\u{200C}' | '\u{200D}')
}

/// A key press that types a Persian or Arabic character: the character, and the
/// one the same key types on an English (US) keyboard.
pub(super) fn arabic_key(
    text: Option<&str>,
    physical: &iced::keyboard::key::Physical,
    shift: bool,
) -> Option<(char, char)> {
    use iced::keyboard::key::{Code, Physical};
    let mut typed = text?.chars();
    let letter = typed.next().filter(|&ch| is_arabic_script(ch))?;
    if typed.next().is_some() {
        return None;
    }
    let Physical::Code(code) = physical else {
        return None;
    };
    let [plain, shifted] = match code {
        Code::Space => [' ', ' '],
        Code::Backquote => ['`', '~'],
        Code::Digit1 => ['1', '!'],
        Code::Digit2 => ['2', '@'],
        Code::Digit3 => ['3', '#'],
        Code::Digit4 => ['4', '$'],
        Code::Digit5 => ['5', '%'],
        Code::Digit6 => ['6', '^'],
        Code::Digit7 => ['7', '&'],
        Code::Digit8 => ['8', '*'],
        Code::Digit9 => ['9', '('],
        Code::Digit0 => ['0', ')'],
        Code::Minus => ['-', '_'],
        Code::Equal => ['=', '+'],
        Code::BracketLeft => ['[', '{'],
        Code::BracketRight => [']', '}'],
        // The key beside the left Shift of a European keyboard too.
        Code::Backslash | Code::IntlBackslash => ['\\', '|'],
        Code::Semicolon => [';', ':'],
        Code::Quote => ['\'', '"'],
        Code::Comma => [',', '<'],
        Code::Period => ['.', '>'],
        Code::Slash => ['/', '?'],
        // `KeyS`, `Numpad4`.
        _ => {
            let name = format!("{code:?}");
            let key = name.strip_prefix("Key").or_else(|| name.strip_prefix("Numpad"))?;
            let mut key = key.chars();
            let one = key.next().filter(|_| key.next().is_none())?;
            [one.to_ascii_lowercase(), one]
        }
    };
    Some((letter, if shift { shifted } else { plain }))
}

pub(super) fn can_edit_text(mut handle: Handle, document: &document::Document) -> bool {
    for _ in 0..8 {
        match document.get_entity(handle) {
            Some(document::EntityType::Leader(l)) => {
                let ann = l.annotation_handle;
                if ann.is_null() || ann == handle {
                    return false;
                }
                handle = ann;
            }
            _ => break,
        }
    }
    if let Some(entity) = document.get_entity(handle) {
        read_text_field(entity).is_some()
    } else {
        false
    }
}

impl super::OpenCADStudio {
    /// Whether [`Self::begin_text_edit`] has an editor for `handle`.
    pub(super) fn has_editable_text(&self, handle: Handle) -> bool {
        let document = &self.tabs[self.active_tab].scene.session.document;
        can_edit_text(handle, document)
            || matches!(document.get_entity(handle), Some(EntityType::Table(_)))
            || self.leader_has_editable_attributes(self.active_tab, handle)
    }

    /// Open the right in-place editor for `handle`: the plain box for single-
    /// line text entities, the rich MText editor for MText / MultiLeader. A
    /// Leader resolves to the entity it annotates. Returns the focus task for
    /// the plain box (the rich editor needs no field focus).
    pub(super) fn begin_text_edit(&mut self, handle: Handle) -> iced::Task<super::Message> {
        let i = self.active_tab;
        if self.tabs[i].scene.is_layer_locked(handle) {
            return iced::Task::none();
        }
        // Resolve a Leader chain to the annotated entity.
        let mut target = handle;
        for _ in 0..8 {
            match self.tabs[i].scene.session.document.get_entity(target) {
                Some(EntityType::Leader(l)) => {
                    let ann = l.annotation_handle;
                    if ann.is_null() || ann == target {
                        return iced::Task::none();
                    }
                    target = ann;
                }
                _ => break,
            }
        }
        if self.tabs[i].scene.is_layer_locked(target) {
            return iced::Task::none();
        }
        // A block-content multileader edits its attribute values (#4926).
        if self.leader_has_editable_attributes(i, target) {
            self.open_attribute_value_form(target);
            return iced::Task::none();
        }
        if matches!(
            self.tabs[i].scene.session.document.get_entity(target),
            Some(EntityType::Tolerance(_))
        ) {
            self.open_tolerance_dialog(Some(target));
            return iced::Task::none();
        }
        if matches!(
            self.tabs[i].scene.session.document.get_entity(target),
            Some(EntityType::Table(_))
        ) {
            self.open_table_cell_editor(target, 0, 0);
            return self.unfocus_widgets();
        }
        if matches!(
            self.tabs[i].scene.session.document.get_entity(target),
            Some(EntityType::AttributeDefinition(_))
        ) {
            self.open_attdef_edit(target);
            return iced::Task::none();
        }
        // A TEXT that is one field, as FIELD makes it, edits that field. An
        // MTEXT opens in the editor, where a double-click on the field opens
        // it; only one whose field the editor cannot place goes to the field.
        let document = &self.tabs[i].scene.session.document;
        let field_only = match document.get_entity(target) {
            Some(EntityType::Text(_)) => true,
            Some(EntityType::MText(m)) => {
                !super::mtext_editor::locates_fields(document, target, &m.value)
            }
            _ => false,
        };
        if field_only && self.open_field_edit(target) {
            return iced::Task::none();
        }
        // Snapshot what we need before borrowing `self` mutably to open.
        let Some(entity) = self.tabs[i].scene.session.document.get_entity(target) else {
            return iced::Task::none();
        };
        let Some((value, field)) = read_text_field(entity) else {
            return iced::Task::none();
        };
        let (pos, height) = match entity {
            EntityType::Text(t) => (vec3(t.insertion_point), t.height),
            EntityType::MText(m) => (vec3(m.insertion_point), m.height),
            EntityType::AttributeDefinition(a) => (vec3(a.insertion_point), a.height),
            EntityType::AttributeEntity(a) => (vec3(a.insertion_point), a.height),
            EntityType::Dimension(d) => (vec3(d.base().insertion_point), 0.25),
            EntityType::Tolerance(t) => (vec3(t.insertion_point), t.text_height),
            EntityType::MultiLeader(ml) => (vec3(ml.context.text_location), ml.context.text_height),
            _ => (DVec3::ZERO, 0.25),
        };

        if field.is_rich() {
            self.open_mtext_editor(pos, Some(target), &value, height, None);
            self.unfocus_widgets()
        } else {
            self.open_text_inline(pos, Some(target), &value, height, field, None);
            Self::focus_text_inline()
        }
    }

    /// The keyboard to the in-place box with its text selected, so that typing
    /// replaces it (#6355).
    pub(super) fn focus_text_inline() -> iced::Task<super::Message> {
        let id = iced::widget::Id::new(super::view::TEXT_INLINE_ID);
        // One after the other: taking the focus puts the cursor at the end.
        iced::widget::operation::focus(id.clone()).chain(iced::widget::operation::select_all(id))
    }

    /// Open the in-place plain-text editor at `pos`, writing to `field` on
    /// commit. `handle` is `Some` when editing an existing entity.
    pub(super) fn open_text_inline(
        &mut self,
        pos: DVec3,
        handle: Option<Handle>,
        initial: &str,
        height: f64,
        field: TextEntityField,
        creation: Option<Text>,
    ) {
        if handle.is_some_and(|h| self.tabs[self.active_tab].scene.is_layer_locked(h)) {
            return;
        }
        let mut state = TextInlineState {
            pos,
            value: initial.to_string(),
            height: if height > 0.0 { height } else { 0.25 },
            editing: handle,
            field,
            creation,
            screen_anchor: iced::Point::new(60.0, 90.0),
            drawn_width_px: 0.0,
            font_px: 13.0,
            typed_keys: Default::default(),
        };
        if let Some(world_per_pixel) = self.tabs[self.active_tab].scene.world_per_pixel() {
            let on_screen = (state.height / f64::from(world_per_pixel)) as f32;
            if on_screen.is_finite() {
                state.font_px = on_screen.clamp(13.0, 72.0);
            }
        }
        if let Some(p) = self.tabs[self.active_tab]
            .scene
            .selection
            .borrow()
            .input
            .last_move_pos
        {
            state.screen_anchor = p;
        }
        if field == TextEntityField::Text {
            let scene = &self.tabs[self.active_tab].scene;
            let document = &scene.session.document;
            // An annotative text is drawn at the size of the displayed scale.
            let shown = handle.and_then(|handle| {
                use crate::scene::annotative as anno;
                let entity = document.get_entity(handle)?;
                let scale = scene.drawn_annotation_scale_handle(handle);
                let factor = anno::effective_annotation_scale_for(document, entity, 1.0, scale);
                let mut shown =
                    anno::entity_for_annotation_context(document, entity, scale).into_owned();
                if let EntityType::Text(text) = &mut shown {
                    text.height *= f64::from(factor);
                }
                Some(shown)
            });
            if let Some(entity @ EntityType::Text(text)) = &shown {
                let (lo, hi) = crate::entities::bounds::entity_bounds_in(document, entity);
                let canvas = scene.selection.borrow().view.vp_size;
                let (camera, bounds) = scene.viewport_edit_frame(canvas).unwrap_or_else(|| {
                    (
                        scene.view_state.camera.borrow().clone(),
                        scene.active_model_tile_bounds(canvas.0, canvas.1),
                    )
                });
                let project = camera.projector(bounds);
                let mut min = glam::Vec2::splat(f32::INFINITY);
                let mut max = glam::Vec2::splat(f32::NEG_INFINITY);
                for x in [lo[0], hi[0]] {
                    for y in [lo[1], hi[1]] {
                        for z in [lo[2], hi[2]] {
                            if let Some(point) = project(DVec3::new(x, y, z)) {
                                min = min.min(point);
                                max = max.max(point);
                            }
                        }
                    }
                }
                if min.is_finite() && max.is_finite() && max.x > min.x {
                    state.screen_anchor = iced::Point::new(
                        bounds.x + min.x,
                        bounds.y + f32::midpoint(min.y, max.y),
                    );
                    state.drawn_width_px = max.x - min.x;
                }

                // The drawing's pixel-scale cache only covers model space.
                // Measure the text's height with the same camera as its bounds.
                let (x_axis, y_axis) = crate::entities::transform::ocs_axes((
                    text.normal.x,
                    text.normal.y,
                    text.normal.z,
                ));
                let (sin, cos) = text.rotation.sin_cos();
                let up = DVec3::from(x_axis) * -sin + DVec3::from(y_axis) * cos;
                let centre = DVec3::from_array(lo).lerp(DVec3::from_array(hi), 0.5);
                if let (Some(base), Some(top)) =
                    (project(centre), project(centre + up * text.height))
                {
                    state.font_px = (top - base).length().clamp(13.0, 72.0);
                }
            }
        }
        self.clear_navigation_hover(self.active_tab);
        self.text_inline = Some(state);
    }

    /// Commit the editor: create a new TEXT entity or update the edited slot.
    /// Empty content drops a new entity and leaves an edited one untouched.
    pub(super) fn text_inline_commit(&mut self) -> bool {
        let i = self.active_tab;
        let Some(mut ed) = self.text_inline.take() else {
            return false;
        };
        if self.routine_reads_keys(i, &ed) {
            if let Some(keys) = ed.as_keys() {
                ed.value = keys;
            }
        }
        if ed.value.trim().is_empty() && ed.editing.is_none() {
            self.refresh_properties();
            return false;
        }
        if let Some(h) = ed.editing {
            if self.tabs[i].scene.is_layer_locked(h) {
                self.refresh_properties();
                return false;
            }
            self.push_undo_snapshot(i, "TEXT");
            if let Some(entity) = self.tabs[i].scene.session.document.get_entity_mut(h) {
                write_text_field(entity, ed.field, ed.value.clone());
            }
            if ed.field == TextEntityField::Dim {
                // The dimension draws from its baked block; drop it so the
                // new text is drawn (and re-baked on save).
                self.tabs[i].scene.invalidate_dim_block_recorded(h);
            }
            self.tabs[i]
                .scene
                .bump_entities(&[(h, crate::scene::ChangeKind::Modified)]);
            self.tabs[i].dirty = true;
        } else {
            let plane = if self.tabs[i].editing_model_space() {
                self.tabs[i].ucs_xform().working_plane()
            } else {
                crate::command::WorkingPlane::default()
            };
            let command_creation = ed.creation.is_some();
            let mut t = if let Some(mut prepared) = ed.creation {
                prepared.value = ed.value.clone();
                prepared
            } else {
                let position = plane.to_local(ed.pos);
                Text::with_value(&ed.value, Vector3::new(position.x, position.y, position.z))
                    .with_height(ed.height)
            };
            // New text inherits the document's current text style (STYLE), not
            // the entity default. See #92.
            let cur_style = self.tabs[i]
                .scene
                .session.document
                .header
                .current_text_style_name
                .clone();
            if !cur_style.is_empty() && t.style.trim().is_empty() {
                t.style = cur_style;
            }
            // TEXT asks an annotative style for the paper height; the entity
            // stores the model height of the scale it is created at.
            let annotative = command_creation
                && crate::scene::annotative::text_style_is_annotative(
                    &self.tabs[i].scene.session.document,
                    &t.style,
                );
            let paper_height = t.height;
            if annotative {
                t.height *= self.tabs[i].scene.creation_annotation_multiplier();
            }
            if command_creation {
                let display_height = crate::entities::text::text_run_placement_at_scale(
                    &t,
                    &self.tabs[i].scene.session.document,
                    1.0,
                )
                .height as f64;
                if let Some(command) = self.tabs[i].suspended_cmd.as_mut() {
                    if let Some(c) = command.text_editing_mut() { c.on_editor_display_height(display_height) }
                }
            }
            self.record_text(&ed.value, false);
            self.push_undo_snapshot(i, "TEXT");
            self.tabs[i].scene.session.document.header.current_text_style_name = t.style.clone();
            let variable_height = self.tabs[i]
                .scene
                .session.document
                .text_styles
                .iter()
                .find(|style| style.name.eq_ignore_ascii_case(&t.style))
                .is_none_or(|style| style.height <= 1.0e-9);
            if variable_height
                && !matches!(
                    t.horizontal_alignment,
                    document::entities::TextHorizontalAlignment::Aligned
                )
            {
                self.tabs[i].scene.session.document.header.text_height = paper_height;
            }
            let style_name = t.style.clone();
            let handle = self.commit_new_text(plane.place_entity(EntityType::Text(Box::new(t))));
            if annotative {
                let scale = self.tabs[i].scene.creation_annotation_scale_handle();
                if let (Some(handle), Some(scale)) = (handle, scale) {
                    crate::scene::annotative::create_annotation_context(
                        &mut self.tabs[i].scene.session.document,
                        handle,
                        scale,
                    );
                    crate::scene::annotative::apply_style_orientation(
                        &mut self.tabs[i].scene.session.document,
                        handle,
                        &style_name,
                    );
                    self.tabs[i]
                        .scene
                        .bump_entities(&[(handle, crate::scene::ChangeKind::Modified)]);
                }
            }
            self.tabs[i].dirty = true;
        }
        self.refresh_properties();
        true
    }

    /// Whether the text typed in `ed` goes to a LISP routine that waits for it,
    /// in the style of a stroke font with mirrored letters. Such a font has its
    /// Persian letters at the keys of an English keyboard, and the routine (as
    /// KATEB) joins them from there: it is given the keys that were pressed,
    /// whatever keyboard is active (#6368).
    fn routine_reads_keys(&self, i: usize, ed: &TextInlineState) -> bool {
        let Some(text) = ed.creation.as_ref().filter(|_| self.tabs[i].after_pause.is_some()) else {
            return false;
        };
        let document = &self.tabs[i].scene.session.document;
        let style = match text.style.trim() {
            "" => &document.header.current_text_style_name,
            style => style,
        };
        let style = crate::entities::text_support::resolve_text_style(style, document);
        // KATEB turns the text by 180 degrees for a style that is upside down.
        (style.is_backward || style.is_upside_down)
            && !crate::scene::text::font_face::Face::resolve(&style.font_name).is_typeface()
    }

    /// Discard the editor without changing the drawing.
    pub(super) fn text_inline_cancel(&mut self) {
        self.text_inline = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_editors_suspend_rollover_and_preserve_undo() {
        for rich in [false, true] {
            let mut app = crate::app::OpenCADStudio::new_for_test();
            app.tabs
                .push(crate::app::tab_document::DocumentTab::new_drawing(1));
            app.active_tab = 1;
            app.tabs[1].scene.selection.borrow_mut().view.vp_size = (800., 600.);
            let at = iced::Point::new(400., 300.);
            let _ = app.on_viewport_move_inner(at);
            let queued = app.pointer_pulses.hover_dwell.clone().unwrap();
            if rich {
                app.open_mtext_editor(DVec3::ZERO, None, "", 2.5, None);
                app.mtext_type("test");
            } else {
                app.open_text_inline(DVec3::ZERO, None, "test", 2.5, TextEntityField::Text, None);
            }
            assert!(app.pointer_pulses.hover_dwell.is_none());
            // A pick already in flight must not be re-armed by a late tick.
            app.pointer_pulses.hover_dwell = Some(queued);
            app.pointer_pulses.hover_pick_due = iced::time::Instant::now();
            let _ = app.on_hover_dwell_tick();
            assert!(app.pointer_pulses.hover_dwell.is_none());
            let _ = app.on_viewport_move_inner(at);
            app.arm_hover_after_navigation(1);
            assert!(app.pointer_pulses.hover_dwell.is_none());
            assert!(if rich {
                app.mtext_commit()
            } else {
                app.text_inline_commit()
            });
            app.finish_all_pending_history();
            let h = app.tabs[1]
                .scene
                .session
                .document
                .entities()
                .find(|e| matches!(e, EntityType::Text(_) | EntityType::MText(_)))
                .unwrap()
                .common()
                .handle;
            let original = app.tabs[1]
                .scene
                .session
                .document
                .get_entity(h)
                .unwrap()
                .clone();
            let _ = app.begin_text_edit(h);
            let _ = app.on_viewport_move_inner(at);
            assert!(app.pointer_pulses.hover_dwell.is_none());
            if rich {
                app.mtext_type("discard");
                app.mtext_cancel();
            } else {
                app.text_inline.as_mut().unwrap().value.push_str("discard");
                app.text_inline_cancel();
            }
            let _ = app.on_viewport_move_inner(at);
            assert!(app.pointer_pulses.hover_dwell.is_some());
            let saved = app.tabs[1].scene.session.document.get_entity(h).unwrap();
            assert!(read_text_field(saved) == read_text_field(&original));
            app.undo_active_tab();
            assert!(app.tabs[1].scene.session.document.get_entity(h).is_none());
            app.redo_active_tab();
            assert!(app.tabs[1].scene.session.document.get_entity(h).is_some());
        }
    }
}
