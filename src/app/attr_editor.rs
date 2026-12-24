//! The enhanced attribute editor session (EATTEDIT, double-click, Properties).
//!
//! The window edits one block reference at a time, and the drawing follows
//! every change at once. Apply keeps what is shown; Cancel puts the block
//! back as it was last applied. Picking another block with Select block
//! continues the same session, and the whole session is one undo step,
//! labelled EATTEDIT, opened on the first change.
use super::{Message, ModalKind, OpenCADStudio};
use crate::modules::draw::modify::attedit::{AtteditCommand, AtteditKind};
use crate::ui::window::attribute_editor::{
    AttrAnswer, AttrField, AttrFields, AttrRow, AttrTab, AttrValueField,
};
use document::entities::{AttachmentPoint, HorizontalAlignment, VerticalAlignment};
use document::{EntityType, Handle};
use iced::Task;
use std::sync::{Arc, Mutex};
use crate::ui::window::attribute_editor::AttrMsg;
use crate::command::result::HostRequest;

pub(crate) struct AttrEditorSession {
    /// The tab the edited block belongs to.
    pub tab: usize,
    /// The block reference as last applied: Cancel puts it back.
    pub applied: Arc<EntityType>,
    /// The rows as last applied: a difference is a pending change.
    pub applied_rows: Vec<AttrRow>,
    /// The undo step is open and held across messages.
    pub recording: bool,
    /// The tab's modified flag when the session began.
    pub dirty_at_open: bool,
}

/// A number as the window shows it: no trailing zeros.
pub(crate) fn number(v: f64) -> String {
    let s = format!("{:.8}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" {
        "0".to_string()
    } else {
        s.to_string()
    }
}

/// An attribute marked annotative (its scale context data).
pub(crate) fn attribute_is_annotative(a: &document::entities::AttributeEntity) -> bool {
    a.flags.annotative
}

/// The multi-line text attachment a justification places a multi-line
/// attribute by.
pub(crate) fn attachment_for(
    h: HorizontalAlignment,
    v: VerticalAlignment,
) -> Option<AttachmentPoint> {
    use HorizontalAlignment as H;
    use VerticalAlignment as V;
    Some(match (v, h) {
        (V::Top, H::Left) => AttachmentPoint::TopLeft,
        (V::Top, H::Center) => AttachmentPoint::TopCenter,
        (V::Top, H::Right) => AttachmentPoint::TopRight,
        (V::Middle, H::Left) => AttachmentPoint::MiddleLeft,
        (V::Middle, H::Center) => AttachmentPoint::MiddleCenter,
        (V::Middle, H::Right) => AttachmentPoint::MiddleRight,
        (V::Bottom, H::Left) => AttachmentPoint::BottomLeft,
        (V::Bottom, H::Center) => AttachmentPoint::BottomCenter,
        (V::Bottom, H::Right) => AttachmentPoint::BottomRight,
        _ => return None,
    })
}

/// The justification a multi-line text attachment stands for.
pub(crate) fn alignment_of(p: AttachmentPoint) -> (HorizontalAlignment, VerticalAlignment) {
    use HorizontalAlignment as H;
    use VerticalAlignment as V;
    match p {
        AttachmentPoint::TopLeft => (H::Left, V::Top),
        AttachmentPoint::TopCenter => (H::Center, V::Top),
        AttachmentPoint::TopRight => (H::Right, V::Top),
        AttachmentPoint::MiddleLeft => (H::Left, V::Middle),
        AttachmentPoint::MiddleCenter => (H::Center, V::Middle),
        AttachmentPoint::MiddleRight => (H::Right, V::Middle),
        AttachmentPoint::BottomLeft => (H::Left, V::Bottom),
        AttachmentPoint::BottomCenter => (H::Center, V::Bottom),
        AttachmentPoint::BottomRight => (H::Right, V::Bottom),
    }
}

/// The typed number of an attribute row's `field`: the height and the
/// boundary width are lengths in the drawing's unit, the rotation and the
/// oblique angle are shown in degrees (a plain number stays degrees, an angle
/// unit name converts), and the width factor is a factor.
pub(crate) fn read_field(field: AttrField, text: &str) -> Option<f64> {
    match field {
        AttrField::Height | AttrField::Boundary => {
            crate::entities::common::parse_typed_length(text)
        }
        AttrField::Rotation | AttrField::Oblique => {
            crate::entities::common::parse_typed_degrees(text)
        }
        AttrField::Width => {
            crate::entities::entry::parse_entry(text, crate::entities::entry::EntryKind::Scalar)
                .ok()
        }
    }
    .filter(|value| value.is_finite())
}

/// The message the reference shows when the cursor leaves a field holding a
/// value it cannot keep. A zero height is not an error: it is ignored.
pub(crate) fn field_error(r: &AttrRow, field: AttrField) -> Option<&'static str> {
    const NUMERIC: &str = "Not a numeric value";
    const ANGLE: &str = "Not a valid angle value";
    const NEGATIVE: &str = "Negative values not allowed";
    let value = match field {
        AttrField::Height => &r.height,
        AttrField::Rotation => &r.rotation,
        AttrField::Width => &r.width_factor,
        AttrField::Oblique => &r.oblique,
        AttrField::Boundary => &r.boundary_width,
    };
    let num = read_field(field, value);
    match (field, num) {
        (AttrField::Rotation | AttrField::Oblique, None) => Some(ANGLE),
        (_, None) => Some(NUMERIC),
        (AttrField::Height | AttrField::Boundary, Some(v)) if v < 0.0 => Some(NEGATIVE),
        (AttrField::Width, Some(v)) if !(0.01..=100.0).contains(&v) => {
            Some("Value is not within range")
        }
        (AttrField::Oblique, Some(v)) if v.abs() > 85.0 => {
            Some("Invalid Oblique angle, please enter a new angle.")
        }
        _ => None,
    }
}

/// The fields a row offers: a multi-line attribute has a boundary width
/// instead of the width factor and oblique angle.
fn row_fields(r: &AttrRow) -> &'static [AttrField] {
    if r.multiline {
        &[AttrField::Height, AttrField::Rotation, AttrField::Boundary]
    } else {
        &[
            AttrField::Height,
            AttrField::Rotation,
            AttrField::Width,
            AttrField::Oblique,
        ]
    }
}

/// The first field of a row the window cannot keep.
pub(crate) fn row_error(r: &AttrRow) -> Option<(&'static str, AttrField)> {
    row_fields(r)
        .iter()
        .find_map(|&f| field_error(r, f).map(|e| (e, f)))
}

ocs_base::per_thread! {
    /// The value collected by the multi-line editor for the open window.
    static EDITOR_TEXT: Mutex<Option<String>> = Mutex::new(None);
}

/// The value box's "…": a multi-line value is typed in the text editor, then
/// handed back to the window (`_EATTEDIT_VALUE`, or the ATTEDIT form's
/// `_ATTEDIT_FORM_VALUE`).
pub(crate) struct AttrEditorValueCommand {
    back: &'static str,
}

impl AttrEditorValueCommand {
    pub(crate) fn new(back: &'static str) -> Self {
        Self { back }
    }
}

/// The value the text editor collected, once.
pub(crate) fn take_editor_text() -> Option<String> {
    EDITOR_TEXT.with(|value| *value).lock().ok().and_then(|mut t| t.take())
}

impl crate::command::CadCommand for AttrEditorValueCommand {
    fn name(&self) -> &'static str {
        "EATTEDIT"
    }

    fn prompt(&self) -> String {
        String::new()
    }

    fn on_point(&mut self, _pt: glam::DVec3) -> crate::command::CmdResult {
        crate::command::CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> crate::command::CmdResult {
        crate::command::CmdResult::NeedPoint
    }

    fn on_editor_closed(&mut self, _committed: bool) -> crate::command::CmdResult {
        crate::command::CmdResult::Dispatch(self.back.into())
    }

    fn text_editing(&self) -> Option<&dyn crate::command::TextEditing> {
        Some(self)
    }

    fn text_editing_mut(&mut self) -> Option<&mut dyn crate::command::TextEditing> {
        Some(self)
    }
}

impl crate::command::TextEditing for AttrEditorValueCommand {
    fn on_editor_text(&mut self, value: String) {
        if let Ok(mut text) = EDITOR_TEXT.with(|value| *value).lock() {
            *text = Some(value);
        }
    }
}

impl OpenCADStudio {
    /// The rows of a block reference's attributes the window lists: every
    /// attribute but the constant ones. `None` when it is not a block
    /// reference.
    fn attr_editor_rows_of(&self, i: usize, handle: Handle) -> Option<(String, Vec<AttrRow>)> {
        let doc = &self.tabs[i].scene.session.document;
        let Some(EntityType::Insert(ins)) = doc.get_entity(handle) else {
            return None;
        };
        let meta = crate::app::update::command::block_attr_meta(doc, &ins.block_name);
        let rows = ins
            .attributes
            .iter()
            .enumerate()
            .map(|(index, a)| {
                let mut row = crate::app::update::command::attr_row_from_entity(a, &meta);
                row.index = index;
                row.field = attr_fields(doc, a.common.handle);
                row
            })
            .filter(|row| !row.is_constant)
            .collect();
        Some((ins.block_name.clone(), rows))
    }

    /// A block reference, or a multileader whose content is a block: the
    /// objects whose attribute values ATTEDIT edits.
    fn has_block_attributes(&self, i: usize, handle: Handle) -> bool {
        match self.tabs[i].scene.session.document.get_entity(handle) {
            Some(EntityType::Insert(_)) => true,
            Some(EntityType::MultiLeader(ml)) => {
                ml.content_type == document::entities::LeaderContentType::Block
            }
            _ => false,
        }
    }

    /// A block-content multileader with a value to edit (#4926).
    pub(in crate::app) fn leader_has_editable_attributes(&self, i: usize, handle: Handle) -> bool {
        let doc = &self.tabs[i].scene.session.document;
        match doc.get_entity(handle) {
            Some(EntityType::MultiLeader(ml)) => {
                crate::entities::multileader::block_content_definitions(doc, ml)
                    .iter()
                    .any(|d| !d.flags.constant)
            }
            _ => false,
        }
    }

    /// Why this object cannot be edited, in the words of the prompt that
    /// picked it (`None` when it can). `Some("")` means "say nothing, ask
    /// again".
    pub(in crate::app) fn attedit_refusal(
        &self,
        i: usize,
        handle: Handle,
        kind: AtteditKind,
        reselect: bool,
    ) -> Option<&'static str> {
        let classic = kind == AtteditKind::Classic;
        if handle.is_null() {
            return Some(if classic {
                "No object found."
            } else {
                "Error selecting entity."
            });
        }
        if !self.has_block_attributes(i, handle) {
            return Some(match (classic, reselect) {
                (true, _) => "No object found.",
                (false, true) => "The selected entity is not a block.",
                (false, false) => "",
            });
        }
        if self.tabs[i].scene.session.locked_layer_name(handle).is_some() {
            return Some(if classic {
                "No object found."
            } else {
                "The object is on a locked layer."
            });
        }
        let editable = self
            .attr_editor_rows_of(i, handle)
            .is_some_and(|(_, rows)| !rows.is_empty())
            || self.leader_has_editable_attributes(i, handle);
        if !editable {
            return Some(if classic {
                "That block has no editable attributes."
            } else {
                "The selected block has no editable attributes."
            });
        }
        None
    }

    /// EATTEDIT: a single selected block reference with attributes opens at
    /// once; anything else selected is passed over (a block without
    /// editable attributes says so) and the block is asked for.
    pub(in crate::app) fn open_attedit_dialog(&mut self) {
        let i = self.active_tab;
        let selected: Vec<Handle> = self.tabs[i]
            .scene
            .selected_entities()
            .into_iter()
            .map(|(h, _)| h)
            .collect();
        if let [handle] = selected[..] {
            if self.has_block_attributes(i, handle) {
                match self.attedit_refusal(i, handle, AtteditKind::Enhanced, false) {
                    None => {
                        self.open_attribute_editor(handle);
                        return;
                    }
                    Some(msg) if !msg.is_empty() => {
                        self.command_line.push_output(crate::t!(msg).as_ref())
                    }
                    _ => {}
                }
            }
        }
        self.start_attedit_pick(AtteditKind::Enhanced, None);
    }

    /// Ask for the block: `current` is the block the window is on when
    /// Select block asks for another one.
    pub(in crate::app) fn start_attedit_pick(&mut self, kind: AtteditKind, current: Option<Handle>) {
        let i = self.active_tab;
        let cmd = AtteditCommand::new(kind, current);
        self.command_line.push_info(&crate::command::CadCommand::prompt(&cmd));
        self.tabs[i].active_cmd = Some(Box::new(cmd));
    }

    /// Open the window on a block reference, or move the open session to it.
    pub(crate) fn open_attribute_editor(&mut self, handle: Handle) {
        let i = self.active_tab;
        if let Some(msg) = self.attedit_refusal(i, handle, AtteditKind::Enhanced, false) {
            if !msg.is_empty() {
                self.command_line.push_output(crate::t!(msg).as_ref());
            }
            return;
        }
        // A block-content multileader keeps only its values: it edits in
        // the value form (#4926).
        if self.leader_has_editable_attributes(i, handle) {
            self.open_attribute_value_form(handle);
            return;
        }
        let Some((block, rows)) = self.attr_editor_rows_of(i, handle) else {
            return;
        };
        let Some(applied) = self.tabs[i].scene.session.document.get_entity_arc(handle) else {
            return;
        };
        match self.attribute_editor.attr_editor_session.as_mut() {
            Some(session) if session.tab == i => {
                session.applied = applied;
                session.applied_rows = rows.clone();
            }
            _ => {
                self.attribute_editor.attr_editor_session = Some(AttrEditorSession {
                    tab: i,
                    applied,
                    applied_rows: rows.clone(),
                    recording: false,
                    dirty_at_open: self.tabs[i].dirty,
                });
            }
        }
        self.attribute_editor.attr_editor_block = block;
        self.attribute_editor.attr_editor_rows = rows;
        self.attribute_editor.attr_editor_selected = 0;
        self.attribute_editor.attr_editor_caret = None;
        self.attribute_editor.attr_editor_tab = AttrTab::Attribute;
        self.attribute_editor.attr_editor_handle = Some(handle);
        self.attribute_editor.attr_editor_error = None;
        self.attribute_editor.attr_editor_asking = false;
        self.attribute_editor.attr_editor_editing = None;
        self.attribute_editor.attr_editor_list_keys = Default::default();
        self.active_modal = Some(ModalKind::AttributeEditor);
        self.modal_frame.modal_offset = iced::Vector::ZERO;
        self.modal_frame.modal_resize = iced::Vector::ZERO;
    }

    /// There are changes Apply would write.
    pub(in crate::app) fn attr_editor_pending(&self) -> bool {
        self.attribute_editor.attr_editor_session
            .as_ref()
            .is_some_and(|s| s.applied_rows != self.attribute_editor.attr_editor_rows)
    }

    /// Show the working copy in the drawing: the block as last applied, with
    /// the rows written over it. A value the window refuses is not shown.
    pub(in crate::app) fn attr_editor_preview(&mut self) {
        let Some(handle) = self.attribute_editor.attr_editor_handle else {
            return;
        };
        let Some(session) = self.attribute_editor.attr_editor_session.as_mut() else {
            return;
        };
        let i = session.tab;
        if !session.recording {
            self.push_undo_snapshot(i, "EATTEDIT");
            if let Some(pending) = self.tabs[i].history.pending.as_mut() {
                pending.held = true;
            }
            if let Some(session) = self.attribute_editor.attr_editor_session.as_mut() {
                session.recording = true;
            }
        }
        let Some(session) = self.attribute_editor.attr_editor_session.as_ref() else {
            return;
        };
        let applied = Arc::clone(&session.applied);
        let rows = self.attribute_editor.attr_editor_rows.clone();
        let doc = &mut self.tabs[i].scene.session.document;
        doc.replace_entity_arc(handle, Arc::clone(&applied));
        let mut annotative = Vec::new();
        if let Some(EntityType::Insert(ins)) = doc.get_entity_mut(handle) {
            for row in &rows {
                if let Some(attr) = ins.attributes.get_mut(row.index) {
                    crate::app::update::command::apply_attr_row(attr, row);
                    if attr.flags.annotative != row.annotative {
                        annotative.push((row.index, row.annotative));
                    }
                }
            }
        }
        for (index, on) in annotative {
            crate::scene::annotative::set_attribute_annotative(doc, handle, index, on);
        }
        // The start of a justified text goes along now: a drawing can be saved
        // before the window closes its undo step.
        if let Some(mut shown) = doc.get_entity(handle).cloned() {
            crate::entities::text_start::follow_edit(doc, Some(&applied), &mut shown);
            doc.replace_entity_arc(handle, Arc::new(shown));
        }
        self.tabs[i]
            .scene
            .bump_entities(&[(handle, crate::scene::ChangeKind::Modified)]);
        self.tabs[i].dirty = true;
    }

    /// Apply: refuse an unreadable value (the window shows why and goes to
    /// it), otherwise keep what the drawing shows.
    pub(in crate::app) fn attr_editor_apply(&mut self) -> bool {
        if let Some((idx, (msg, field))) = self
            .attribute_editor.attr_editor_rows
            .iter()
            .enumerate()
            .find_map(|(idx, r)| row_error(r).map(|e| (idx, e)))
        {
            self.attribute_editor.attr_editor_error = Some(crate::t!(msg).into_owned());
            self.attribute_editor.attr_editor_selected = idx;
            self.attribute_editor.attr_editor_tab = AttrTab::TextOptions;
            self.attribute_editor.attr_editor_editing = Some(field);
            return false;
        }
        self.attribute_editor.attr_editor_error = None;
        if !self.attr_editor_pending() {
            return true;
        }
        self.attr_editor_preview();
        let Some(handle) = self.attribute_editor.attr_editor_handle else {
            return true;
        };
        let Some(i) = self.attribute_editor.attr_editor_session.as_ref().map(|s| s.tab) else {
            return true;
        };
        let linetypes: Vec<String> = self
            .attribute_editor.attr_editor_rows
            .iter()
            .filter(|r| !r.linetype.is_empty())
            .map(|r| r.linetype.clone())
            .collect();
        let mut loaded_any = false;
        for lt in &linetypes {
            if self.ensure_tab_catalog_linetype(i, lt) {
                loaded_any = true;
            }
        }
        if loaded_any {
            self.tabs[i]
                .scene
                .bump_entities(&[(handle, crate::scene::ChangeKind::Modified)]);
        }
        // The fields of an edited value go onto their attributes: its text
        // as a template, each field a FIELD of its own.
        let fielded: Vec<(usize, Option<AttrFields>)> = self
            .attribute_editor.attr_editor_rows
            .iter()
            .filter(|r| r.field_changed)
            .map(|r| (r.index, r.field.clone()))
            .collect();
        for (index, fields) in fielded {
            let attr_handle = match self.tabs[i].scene.session.document.get_entity(handle) {
                Some(EntityType::Insert(ins)) => ins.attributes.get(index).map(|a| a.common.handle),
                _ => None,
            };
            let Some(attr_handle) = attr_handle.filter(|h| !h.is_null()) else {
                continue;
            };
            let document = &mut self.tabs[i].scene.session.document;
            match fields.filter(|f| !f.is_empty()) {
                Some(fields) => {
                    let (template, parts) = fields.parts();
                    let children = parts
                        .into_iter()
                        .map(|f| {
                            let mut child = document::fields::NewField::new(f.code.clone(), &f.value);
                            child.objects = f.objects.clone();
                            child
                        })
                        .collect();
                    document.set_text_field(attr_handle, &template, children);
                }
                None => {
                    document.remove_text_field(attr_handle);
                }
            }
        }
        for row in &mut self.attribute_editor.attr_editor_rows {
            row.field_changed = false;
        }
        let applied = self.tabs[i].scene.session.document.get_entity_arc(handle);
        if let (Some(session), Some(applied)) = (self.attribute_editor.attr_editor_session.as_mut(), applied) {
            session.applied = applied;
            session.applied_rows = self.attribute_editor.attr_editor_rows.clone();
        }
        self.refresh_properties();
        true
    }

    /// End the session: OK keeps what was applied, Cancel (or ✕) puts the
    /// block back as it was last applied. Either way the session's changes
    /// are one undo step.
    pub(in crate::app) fn attr_editor_end(&mut self, keep: bool) {
        if let Some(session) = self.attribute_editor.attr_editor_session.take() {
            let i = session.tab;
            if !keep {
                if let Some(handle) = self.attribute_editor.attr_editor_handle {
                    if i < self.tabs.len() {
                        self.tabs[i]
                            .scene
                            .session.document
                            .replace_entity_arc(handle, Arc::clone(&session.applied));
                        self.tabs[i]
                            .scene
                            .bump_entities(&[(handle, crate::scene::ChangeKind::Modified)]);
                    }
                }
            }
            if session.recording && i < self.tabs.len() {
                if let Some(pending) = self.tabs[i].history.pending.as_mut() {
                    pending.held = false;
                }
                let unchanged = self.tabs[i].history.pending.as_ref().is_some_and(|_| {
                    self.attribute_editor.attr_editor_handle.is_none_or(|h| {
                        let now = self.tabs[i].scene.session.document.get_entity_arc(h);
                        now.is_some_and(|now| Arc::ptr_eq(&now, &session.applied))
                    })
                });
                if unchanged && !keep {
                    self.tabs[i].dirty = session.dirty_at_open;
                }
                self.finish_pending_history(i);
            }
        }
        if self.focus_dialog(ModalKind::AttributeEditor) {
            self.active_modal = None;
            self.reset_modal_geometry();
        }
        self.attribute_editor.attr_editor_handle = None;
        self.attribute_editor.attr_editor_block.clear();
        self.attribute_editor.attr_editor_rows.clear();
        self.attribute_editor.attr_editor_selected = 0;
        self.attribute_editor.attr_editor_tab = AttrTab::Attribute;
        self.attribute_editor.attr_editor_error = None;
        self.attribute_editor.attr_editor_asking = false;
        self.attribute_editor.attr_editor_editing = None;
        self.refresh_properties();
    }

    /// The tab or the drawing the window works on goes away: what was not
    /// applied is taken back.
    pub(in crate::app) fn cancel_attr_editor(&mut self) {
        if self.attribute_editor.attr_editor_session.is_some() || self.attribute_editor.attr_editor_handle.is_some() {
            self.attr_editor_end(false);
        }
    }

    /// Select block: with changes pending the window asks first.
    fn attr_editor_select_block(&mut self, answer: Option<AttrAnswer>) {
        match answer {
            None if self.attr_editor_pending() => {
                self.attribute_editor.attr_editor_asking = true;
                return;
            }
            Some(AttrAnswer::Stay) => {
                self.attribute_editor.attr_editor_asking = false;
                return;
            }
            Some(AttrAnswer::Save) => {
                self.attribute_editor.attr_editor_asking = false;
                if !self.attr_editor_apply() {
                    return;
                }
            }
            Some(AttrAnswer::Discard) => {
                self.attribute_editor.attr_editor_asking = false;
                if let Some(rows) = self.attribute_editor.attr_editor_session.as_ref().map(|s| s.applied_rows.clone()) {
                    self.attribute_editor.attr_editor_rows = rows;
                    self.attr_editor_preview();
                }
            }
            None => {}
        }
        // The window steps aside while the block is picked; the session
        // stays.
        self.active_modal = None;
        let current = self.attribute_editor.attr_editor_handle;
        self.start_attedit_pick(AtteditKind::Enhanced, current);
    }

    /// `_EATTEDIT_VALUE`: the multi-line editor closed.
    pub(in crate::app) fn attr_editor_value_back(&mut self) {
        if let Some(value) = take_editor_text() {
            if let Some(r) = self.attribute_editor.attr_editor_rows.get_mut(self.attribute_editor.attr_editor_selected) {
                r.value = value;
                r.field = None;
                r.field_changed = true;
            }
            self.attr_editor_preview();
        }
        if self.attribute_editor.attr_editor_session.is_some() {
            self.active_modal = Some(ModalKind::AttributeEditor);
        }
    }

    /// The Field dialog closed with a field for the selected row.
    /// The field goes in at the caret, beside the text and fields already
    /// there (#5024); a value edited as one line takes it at its end.
    pub(in crate::app) fn attr_editor_field_back(
        &mut self,
        field: Option<(String, Vec<Handle>)>,
        value: String,
    ) {
        let caret = self.attribute_editor.attr_editor_caret.take();
        let selected = self.attribute_editor.attr_editor_selected;
        if let (Some(r), Some((code, objects))) =
            (self.attribute_editor.attr_editor_rows.get_mut(selected), field)
        {
            let name = crate::entities::field::field_name(&code);
            let fields = r.field.get_or_insert_with(|| AttrFields {
                template: r.value.clone(),
                fields: Vec::new(),
            });
            let at = caret.unwrap_or(fields.template.len());
            let after = fields.insert(at, AttrValueField { code, objects, value, name });
            r.value = fields.render(|f| f.value.clone());
            r.field_changed = true;
            self.attribute_editor.attr_editor_caret = Some(after);
        }
        self.attr_editor_preview();
        self.active_modal = Some(ModalKind::AttributeEditor);
    }

    /// The window's own messages (the field edits are in `update`).
    pub(in crate::app) fn on_attr_editor_msg(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Attr(AttrMsg::EditorApply) => {
                self.attr_editor_apply();
            }
            Message::Attr(AttrMsg::EditorOk) => {
                if self.attr_editor_apply() {
                    self.attr_editor_end(true);
                }
            }
            Message::Attr(AttrMsg::EditorCancel) => self.attr_editor_end(false),
            Message::Attr(AttrMsg::EditorHelp) => self.command_line.push_info(
                crate::t!(
                    "Edits the values, text options and properties of the attributes of a block reference."
                )
                .as_ref(),
            ),
            Message::Attr(AttrMsg::EditorSelectBlock) => self.attr_editor_select_block(None),
            Message::Attr(AttrMsg::EditorAnswer(answer)) => {
                self.attr_editor_select_block(Some(answer))
            }
            Message::Attr(AttrMsg::EditorDismissError) => self.attribute_editor.attr_editor_error = None,
            Message::Attr(AttrMsg::EditorEditValue) => {
                let i = self.active_tab;
                let Some(row) = self.attribute_editor.attr_editor_rows.get(self.attribute_editor.attr_editor_selected) else {
                    return Task::none();
                };
                let initial = row.value.clone();
                let height = read_field(AttrField::Height, &row.height).filter(|h| *h > 0.0).unwrap_or(2.5);
                let pos = self
                    .attribute_editor.attr_editor_handle
                    .and_then(|h| match self.tabs[i].scene.session.document.get_entity(h) {
                        Some(EntityType::Insert(ins)) => ins.attributes.get(row.index).map(|a| {
                            glam::DVec3::new(a.insertion_point.x, a.insertion_point.y, a.insertion_point.z)
                        }),
                        _ => None,
                    })
                    .unwrap_or_else(|| self.tabs[i].scene.view_state.camera.borrow().target);
                self.active_modal = None;
                if let Ok(mut text) = EDITOR_TEXT.with(|value| *value).lock() {
                    *text = None;
                }
                self.tabs[i].active_cmd =
                    Some(Box::new(AttrEditorValueCommand::new("_EATTEDIT_VALUE")));
                return self.apply_cmd_result(crate::command::CmdResult::Request(HostRequest::SuspendForMTextInput {
                    pos,
                    initial,
                    height,
                }));
            }
            Message::Attr(AttrMsg::EditorInsertField) => {
                self.active_modal = None;
                self.open_field_dialog(crate::ui::window::field_dialog::FieldTarget::AttrEditor);
            }
            Message::Attr(AttrMsg::EditorAnnotative(on)) => {
                if let Some(r) = self.attr_row_selected_mut() {
                    r.annotative = on;
                }
                self.attr_editor_preview();
            }
            Message::Attr(AttrMsg::EditorBoundary(s)) => {
                if let Some(r) = self.attr_row_selected_mut() {
                    r.boundary_width = s;
                }
                self.attribute_editor.attr_editor_editing = Some(AttrField::Boundary);
                self.attr_editor_preview();
            }
            Message::Attr(AttrMsg::EditorColorValue(color)) => {
                if let Some(r) = self.attr_row_selected_mut() {
                    r.color = color;
                }
                self.attr_editor_preview();
            }
            _ => {}
        }
        Task::none()
    }

    /// Leaving a field: the reference checks it as the cursor leaves. Any
    /// other action in the window first checks the field last typed in; a
    /// value it cannot keep is reported, the action does not happen, and the
    /// field takes the cursor back with its text selected.
    pub(in crate::app) fn attr_editor_leave_check(&mut self, msg: &Message) -> Option<Task<Message>> {
        let field = self.attribute_editor.attr_editor_editing?;
        // Only the window's own actions leave the field; ticks, automation
        // envelopes and the rest of the app pass through untouched.
        let window_action = matches!(
            msg,
            Message::Attr(AttrMsg::EditorTab(_))
                | Message::Attr(AttrMsg::EditorSelect(_))
                | Message::Attr(AttrMsg::EditorInput { .. })
                | Message::Attr(AttrMsg::EditorTemplate { .. })
                | Message::Attr(AttrMsg::EditorTextStyle(_))
                | Message::Attr(AttrMsg::EditorJustify(_))
                | Message::Attr(AttrMsg::EditorHeight(_))
                | Message::Attr(AttrMsg::EditorRotation(_))
                | Message::Attr(AttrMsg::EditorWidth(_))
                | Message::Attr(AttrMsg::EditorOblique(_))
                | Message::Attr(AttrMsg::EditorBoundary(_))
                | Message::Attr(AttrMsg::EditorBackwards(_))
                | Message::Attr(AttrMsg::EditorUpsideDown(_))
                | Message::Attr(AttrMsg::EditorAnnotative(_))
                | Message::Attr(AttrMsg::EditorLayer(_))
                | Message::Attr(AttrMsg::EditorLinetype(_))
                | Message::Attr(AttrMsg::EditorColor(_))
                | Message::Attr(AttrMsg::EditorColorValue(_))
                | Message::Attr(AttrMsg::EditorLineweight(_))
                | Message::Attr(AttrMsg::EditorApply)
                | Message::Attr(AttrMsg::EditorOk)
                | Message::Attr(AttrMsg::EditorSelectBlock)
                | Message::Attr(AttrMsg::EditorEditValue)
                | Message::Attr(AttrMsg::EditorInsertField)
        );
        if !window_action {
            return None;
        }
        let typing_same = matches!(
            (field, msg),
            (AttrField::Height, Message::Attr(AttrMsg::EditorHeight(_)))
                | (AttrField::Rotation, Message::Attr(AttrMsg::EditorRotation(_)))
                | (AttrField::Width, Message::Attr(AttrMsg::EditorWidth(_)))
                | (AttrField::Oblique, Message::Attr(AttrMsg::EditorOblique(_)))
                | (AttrField::Boundary, Message::Attr(AttrMsg::EditorBoundary(_)))
        );
        if typing_same
            || matches!(
                msg,
                Message::Attr(AttrMsg::EditorCancel)
                    | Message::Attr(AttrMsg::EditorDismissError)
                    | Message::Attr(AttrMsg::EditorHelp)
            )
        {
            return None;
        }
        let row = self.attribute_editor.attr_editor_rows.get(self.attribute_editor.attr_editor_selected)?;
        match field_error(row, field) {
            None => {
                self.attribute_editor.attr_editor_editing = None;
                None
            }
            Some(error) => {
                self.attribute_editor.attr_editor_error = Some(crate::t!(error).into_owned());
                self.attribute_editor.attr_editor_tab = AttrTab::TextOptions;
                let id = iced::widget::Id::new(crate::ui::window::attribute_editor::field_id(field));
                Some(Task::batch([
                    iced::widget::operation::focus(id.clone()),
                    iced::widget::operation::select_all(id),
                ]))
            }
        }
    }
}

/// The fields an attribute's value is made of, as the editor edits them.
fn attr_fields(doc: &document::Document, host: Handle) -> Option<AttrFields> {
    let (template, fields) = crate::entities::field::text_fields(doc, host)?;
    let fields = fields
        .into_iter()
        .map(|(code, objects, value)| AttrValueField {
            name: crate::entities::field::field_name(&code),
            code,
            objects,
            value,
        })
        .collect();
    Some(AttrFields { template, fields }).filter(|f| !f.is_empty())
}

#[cfg(test)]
mod typed_unit_tests {
    use super::{field_error, read_field};
    use crate::app::update::command::{apply_attr_row, attr_row_from_entity};
    use crate::entities::common::{set_unit_context, unit_context, UnitContext};
    use crate::ui::window::attribute_editor::AttrField;
    use document::entities::AttributeEntity;

    /// Runs `f` in a millimetre drawing that shows grads.
    fn in_millimetres_and_grads<T>(f: impl FnOnce() -> T) -> T {
        let saved = unit_context();
        set_unit_context(UnitContext {
            insunits: 4,
            aunits: 2,
            ..saved
        });
        let out = f();
        set_unit_context(saved);
        out
    }

    #[test]
    fn a_field_reads_a_length_degrees_or_a_factor() {
        in_millimetres_and_grads(|| {
            assert_eq!(read_field(AttrField::Height, "2cm"), Some(20.0));
            assert_eq!(read_field(AttrField::Boundary, "=5*2"), Some(10.0));
            // Shown in degrees: a plain number stays degrees.
            assert_eq!(read_field(AttrField::Rotation, "=60/2"), Some(30.0));
            let oblique = read_field(AttrField::Oblique, "10g").expect("10g reads");
            assert!((oblique - 9.0).abs() < 1e-9);
            assert_eq!(read_field(AttrField::Width, "=3/2"), Some(1.5));
            assert_eq!(read_field(AttrField::Width, "2cm"), None);
        });
    }

    #[test]
    fn a_row_writes_what_its_fields_read() {
        in_millimetres_and_grads(|| {
            let mut attribute = AttributeEntity::new("TAG".into(), "value".into());
            let mut row = attr_row_from_entity(&attribute, &Default::default());
            row.height = "2cm".into();
            row.rotation = "50g".into();
            row.width_factor = "=3/2".into();
            assert_eq!(field_error(&row, AttrField::Height), None);
            assert!(apply_attr_row(&mut attribute, &row));
            assert!((attribute.height - 20.0).abs() < 1e-9);
            assert!((attribute.rotation.to_degrees() - 45.0).abs() < 1e-9);
            assert!((attribute.width_factor - 1.5).abs() < 1e-9);
        });
    }
}
