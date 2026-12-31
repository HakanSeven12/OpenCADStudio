//! `style` arms and helpers, split out of the original `update.rs` (#mechanical decomposition).

#![allow(unused_imports)]
use super::util::*;
use super::format_size;
use crate::app::helpers::{parse_coord, ucs_rotate_vec, ucs_to_wcs, ucs_z_axis, CoordKind};
use crate::app::{Message, OpenCADStudio, POLY_START_DELAY_MS};
use crate::modules::ModuleEvent;
use crate::scene::model::object::GripApply;
use crate::scene::pick::grip::{find_hit_grip, find_hit_grip_paper, find_hit_grip_rte, GripEdit};
use crate::scene::{
    self, hover_id, CubeRegion, Scene, VIEWCUBE_DRAW_PX, VIEWCUBE_PAD, VIEWCUBE_PX,
};
use crate::ui::window::graphic_attributes::GraphicAttributesMsg;
use crate::ui::PropertiesPanel;
use document::types::Color as AcadColor;
use document::{EntityType as AcadEntityType, Handle};
use iced::time::Instant;
use iced::{mouse, Point, Task};
use crate::ui::window::attribute_editor::AttrMsg;
use crate::ui::window::options::OptionsMsg;
use crate::ui::window::layer_state_manager::LayerStateMsg;
use crate::ui::ribbon::RibbonMsg;
use crate::ui::properties::PropMsg;
use crate::ui::style::tablestyle::TableStyleMsg;
use crate::ui::style::mleaderstyle::MLeaderMsg;
use crate::ui::messages::MTextMsg;
use crate::ui::messages::SnapMsg;

impl OpenCADStudio {
    pub(in crate::app) fn mlstyle_mut(
        &mut self,
        tab: usize,
    ) -> Option<&mut document::objects::MLineStyle> {
        use document::objects::ObjectType;
        let name = self.style_dialogs.mlstyle_selected.clone();
        self.tabs[tab]
            .scene
            .session.document
            .objects
            .values_mut()
            .find_map(|object| match object {
                ObjectType::MLineStyle(style) if style.name == name => Some(style),
                _ => None,
            })
    }

    pub(in crate::app) fn load_mlstyle_bufs(&mut self, tab: usize) {
        use document::objects::ObjectType;
        let name = self.style_dialogs.mlstyle_selected.clone();
        let Some((description, start_angle, end_angle, fill_color, elements)) = self.tabs[tab]
            .scene
            .session.document
            .objects
            .values()
            .find_map(|object| match object {
                ObjectType::MLineStyle(style) if style.name == name => Some((
                    style.description.clone(),
                    style.start_angle.to_degrees(),
                    style.end_angle.to_degrees(),
                    style.fill_color.index().unwrap_or(256),
                    style
                        .elements
                        .iter()
                        .map(|element| {
                            [
                                format!("{}", element.offset),
                                element.color.index().unwrap_or(256).to_string(),
                                element.linetype.clone(),
                            ]
                        })
                        .collect::<Vec<_>>(),
                )),
                _ => None,
            })
        else {
            return;
        };
        self.mline_style_dialog.mln_description = description;
        self.mline_style_dialog.mln_start_angle = format!("{start_angle:.4}");
        self.mline_style_dialog.mln_end_angle = format!("{end_angle:.4}");
        self.mline_style_dialog.mln_fill_color = fill_color.to_string();
        self.mline_style_dialog.mln_elements = elements;
    }

    pub(in crate::app) fn stage_mlstyle_bufs(&mut self) {
        let tab = self.active_tab;
        let description = self.mline_style_dialog.mln_description.clone();
        // The cap angles are in degrees; an element offset is a length.
        use crate::ui::style::mlstyle::{read_angle, read_offset};
        let start_angle = read_angle(&self.mline_style_dialog.mln_start_angle);
        let end_angle = read_angle(&self.mline_style_dialog.mln_end_angle);
        let fill_color = self.mline_style_dialog.mln_fill_color.trim().parse::<i16>().ok();
        let elements = self.mline_style_dialog.mln_elements.clone();
        if let Some(style) = self.mlstyle_mut(tab) {
            style.description = description;
            if let Some(value) = start_angle {
                style.start_angle = value.to_radians();
            }
            if let Some(value) = end_angle {
                style.end_angle = value.to_radians();
            }
            if let Some(value) = fill_color {
                style.fill_color = document::types::Color::from_index(value);
            }
            for (element, values) in style.elements.iter_mut().zip(elements) {
                if let Some(value) = read_offset(&values[0]) {
                    element.offset = value;
                }
                if let Ok(value) = values[1].trim().parse::<i16>() {
                    element.color = document::types::Color::from_index(value);
                }
                element.linetype = values[2].clone();
            }
        }
    }

    pub(in crate::app) fn tablestyle_mut(
        &mut self,
        tab: usize,
    ) -> Option<&mut document::objects::TableStyle> {
        use document::objects::ObjectType;
        let name = self.table_style_manager.tablestyle_selected.clone();
        (self.tabs[tab]
            .scene
            .session.document
            .objects
            .values_mut()
            .find_map(|o| match o {
                ObjectType::TableStyle(s) if s.name == name => Some(s),
                _ => None,
            })).map(|b| &mut **b)
    }

    /// Gives the selected table style its named cell styles (a style made
    /// here or read from an older file only has its three rows) and fills
    /// the editor buffers from the edited cell style.
    pub(in crate::app) fn load_tablestyle_bufs(&mut self, tab: usize) {
        // The cell style list's own rename or delete question ends with the
        // editor's values.
        self.table_style_dialog.ts_cards.quick_rename = None;
        self.table_style_dialog.ts_cards.quick_notice = None;
        self.table_style_dialog.ts_cards.quick_delete = false;
        let text_styles: Vec<(String, document::Handle)> = self.tabs[tab]
            .scene
            .session.document
            .text_styles
            .iter()
            .map(|style| (style.name.clone(), style.handle))
            .collect();
        let wanted = self.table_style_dialog.ts_cell.clone();
        let Some(style) = self.tablestyle_mut(tab) else {
            return;
        };
        style.ensure_cell_styles(|row| {
            row.text_style_handle
                .or_else(|| {
                    text_styles
                        .iter()
                        .find(|(name, _)| name.eq_ignore_ascii_case(&row.text_style_name))
                        .or_else(|| text_styles.iter().find(|(name, _)| name == "Standard"))
                        .map(|(_, handle)| *handle)
                })
                .unwrap_or(document::Handle::NULL)
        });
        let description = style.description.clone();
        let margins = (style.horizontal_margin, style.vertical_margin);
        let data_height = style
            .cell_style(document::objects::DATA_CELL_STYLE)
            .map_or(style.data_row_style.text_height, |cell| {
                cell.cell_style.content_format.text_height
            });
        let cell = style
            .cell_style(&wanted)
            .or_else(|| style.cell_style(document::objects::DATA_CELL_STYLE))
            .cloned();
        self.table_style_dialog.ts_description = description;
        let Some(cell) = cell else {
            return;
        };
        let data = &cell.cell_style;
        let format = &data.content_format;
        use crate::ui::style::mleaderstyle::trim_number;
        self.table_style_dialog.ts_cell = cell.name.clone();
        self.table_style_dialog.ts_cell_height = trim_number(format.text_height);
        self.table_style_dialog.ts_cell_angle = trim_number(format.rotation.to_degrees());
        let (horizontal, vertical) = data.margins().unwrap_or(margins);
        self.table_style_dialog.ts_cell_hmargin = trim_number(horizontal);
        self.table_style_dialog.ts_cell_vmargin = trim_number(vertical);
        // The Borders page's line properties start over on every cell style,
        // their spacing a quarter of the data text height.
        self.table_style_dialog.ts_border = crate::ui::style::tablestyle::BorderDraft::new(0.25 * data_height);
    }

    /// Edits the cell style the table style editor shows, then refreshes
    /// the style's row projection (DXF groups, older files).
    pub(in crate::app) fn edit_table_cell_style(
        &mut self,
        edit: impl FnOnce(&mut document::objects::NamedTableCellStyle),
    ) {
        let i = self.active_tab;
        let name = self.table_style_dialog.ts_cell.clone();
        if let Some(style) = self.tablestyle_mut(i) {
            if let Some(cell) = style.cell_style_mut(&name) {
                edit(cell);
            }
            style.sync_rows_from_cell_styles();
        }
        self.drop_table_style_pictures(i);
    }

    /// The tables of the selected table style no longer look as their
    /// stored pictures: they are drawn from their cells and the pictures
    /// made again. The window's transaction keeps them as they were.
    pub(in crate::app) fn drop_table_style_pictures(&mut self, tab: usize) {
        use document::objects::ObjectType;
        let doc = &self.tabs[tab].scene.session.document;
        let Some(style) = doc.objects.iter().find_map(|(handle, object)| match object {
            ObjectType::TableStyle(style) if style.name == self.table_style_manager.tablestyle_selected => {
                Some(*handle)
            }
            _ => None,
        }) else {
            return;
        };
        let tables: Vec<document::Handle> = doc
            .entities()
            .filter_map(|entity| match entity {
                document::EntityType::Table(table)
                    if table.table_style_handle == Some(style)
                        && table.block_record_handle.is_some() =>
                {
                    Some(table.common.handle)
                }
                _ => None,
            })
            .collect();
        for handle in tables {
            self.style_stage_keep_entity(tab, handle);
            if let Some(document::EntityType::Table(table)) =
                self.tabs[tab].scene.session.document.get_entity_mut(handle)
            {
                table.block_record_handle = None;
            }
        }
    }

    /// An external-reference text style: flagged, or merged in as
    /// `XREF|Name` (the merge does not set the flag).
    pub(in crate::app) fn selected_textstyle_is_read_only(&self) -> bool {
        self.tabs[self.active_tab]
            .scene
            .session.document
            .text_styles
            .get(&self.text_style_manager.textstyle_selected)
            .is_none_or(|style| style.xref_dependent || style.name.contains('|'))
    }

    /// Load the selected text style into the editor's draft.
    pub(in crate::app) fn load_textstyle_draft(&mut self, tab: usize) {
        let doc = &self.tabs[tab].scene.session.document;
        // One walk of the drawing gives the list's counts and the texts of
        // every style.
        let users = crate::app::text_style_users::users_by_style(doc);
        self.text_style_manager.textstyle_counts = users
            .iter()
            .map(|(name, texts)| (name.clone(), texts.len()))
            .collect();
        if let Some(s) = doc.text_styles.get(&self.text_style_manager.textstyle_selected) {
            // The oblique angle shows the drawing's angular precision ("0").
            let places = doc.header.angular_unit_precision.clamp(0, 8) as usize;
            let orientation = crate::scene::annotative::text_style_orientation(doc, s.handle);
            self.text_style_manager.textstyle_draft =
                crate::app::text_style_draft::TextStyleDraft::load_with(s, places, orientation);
        }
        self.text_style_manager.textstyle_font_picker.open = false;
        self.text_style_manager.textstyle_bigfont_picker.open = false;
        self.text_style_manager.textstyle_users = users;
    }

    /// What Apply would change now: every staged text style, with the draft
    /// written over the selected one as Apply writes it.
    pub(in crate::app) fn textstyle_pending_changes(
        &self,
    ) -> Vec<crate::app::text_style_users::StyleChange> {
        let edited = self.text_style_manager.textstyle_draft.resolved();
        let read_only = self.selected_textstyle_is_read_only();
        crate::app::text_style_users::pending_changes(
            |handle| self.text_style_baseline(handle),
            self.tabs[self.active_tab]
                .scene
                .session.document
                .text_styles
                .iter()
                .map(|s| {
                    if !read_only && s.handle == edited.handle {
                        &edited
                    } else {
                        s
                    }
                }),
            &self.text_style_manager.textstyle_users,
        )
    }

    /// The texts that use the selected text style.
    pub(in crate::app) fn selected_textstyle_users(
        &self,
    ) -> &[crate::app::text_style_users::TextUser] {
        self.text_style_manager.textstyle_users
            .get(&self.text_style_manager.textstyle_selected.to_ascii_lowercase())
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    pub(super) fn on_text_style_dialog_open(&mut self) -> Task<Message> {
        let i = self.active_tab;
        let cur = self.tabs[i]
            .scene
            .session.document
            .header
            .current_text_style_name
            .clone();
        let exists = self.tabs[i].scene.session.document.text_styles.get(&cur).is_some();
        self.text_style_manager.textstyle_selected = if exists {
            cur
        } else {
            self.tabs[i]
                .scene
                .session.document
                .text_styles
                .iter()
                .next()
                .map(|s| s.name.clone())
                .unwrap_or_else(|| "Standard".to_string())
        };
        self.load_textstyle_draft(i);
        // The head marks a missing font before the list is first opened.
        self.text_style_manager.textstyle_font_picker.open = false;
        self.text_style_manager.textstyle_font_picker
            .refresh(&self.tabs[i].scene.session.document, false);
        self.text_style_manager.textstyle_bigfont_picker.open = false;
        self.text_style_manager.textstyle_bigfont_picker
            .refresh_bigfont(&self.tabs[i].scene.session.document);
        self.active_modal = Some(crate::app::ModalKind::TextStyle);
        self.text_style_manager.textstyle_card = None;
        self.text_style_manager.textstyle_context = None;
        self.style_stage_begin();
        // The window's session (Apply, New, Delete, Rename, Set Current) is
        // one undo step.
        if let Some(stage) = self.style_manager.style_stage.as_mut() {
            stage.one_step = true;
        }
        Task::none()
    }

    /// Write the draft into the selected text style (staged, no commit), so
    /// edits survive switching to another style as well as Apply. Values the
    /// user did not change stay exactly as stored.
    pub(in crate::app) fn flush_textstyle_draft(&mut self) {
        if self.selected_textstyle_is_read_only() {
            return;
        }
        let i = self.active_tab;
        let edited = self.text_style_manager.textstyle_draft.resolved();
        let orientation = edited.annotative && self.text_style_manager.textstyle_draft.orientation;
        let doc = &mut self.tabs[i].scene.session.document;
        if let Some(s) = doc.text_styles.get_mut(&self.text_style_manager.textstyle_selected) {
            if *s != edited {
                *s = edited;
            }
            let handle = s.handle;
            crate::scene::annotative::set_text_style_orientation(doc, handle, orientation);
        }
    }

    /// The text style window holds a change Apply would write.
    pub(in crate::app) fn textstyle_modified(&self) -> bool {
        !self.selected_textstyle_is_read_only()
            && self.tabs[self.active_tab]
                .scene
                .session.document
                .text_styles
                .get(&self.text_style_manager.textstyle_selected)
                .is_some_and(|stored| self.text_style_manager.textstyle_draft.is_modified(stored))
    }

    /// Leave the selected style for `pending`: with unwritten changes the
    /// window first asks whether to keep them.
    pub(super) fn text_style_go_on(
        &mut self,
        pending: crate::ui::style::textstyle::Pending,
    ) -> Task<Message> {
        use crate::ui::style::textstyle::Pending;
        self.text_style_manager.textstyle_context = None;
        // Delete and Rename go ahead with the change still pending.
        if self.textstyle_modified() && !matches!(pending, Pending::Delete | Pending::Rename(_)) {
            self.text_style_manager.textstyle_card = Some(crate::ui::style::textstyle::Card::Modified(pending));
            return Task::none();
        }
        self.text_style_continue(pending)
    }

    /// Carry out what the window was asked to do once the selected style has
    /// nothing left unwritten.
    fn text_style_continue(&mut self, pending: crate::ui::style::textstyle::Pending) -> Task<Message> {
        use crate::app::StyleKind;
        use crate::ui::style::textstyle::{Card, Pending};
        let i = self.active_tab;
        match pending {
            Pending::Select(name) => {
                self.text_style_manager.textstyle_selected = name;
                self.load_textstyle_draft(i);
                Task::none()
            }
            Pending::SetCurrent => {
                if !self.selected_textstyle_is_read_only() {
                    self.tabs[i].scene.session.document.header.current_text_style_name =
                        self.text_style_manager.textstyle_selected.clone();
                    self.sync_ribbon_styles();
                }
                Task::none()
            }
            Pending::New => {
                self.text_style_manager.textstyle_card = Some(Card::New {
                    name: self.text_style_new_name(),
                    notice: None,
                });
                let id = iced::widget::Id::new(crate::ui::style::textstyle::NEW_NAME_ID);
                Task::batch([
                    iced::widget::operation::focus(id.clone()),
                    iced::widget::operation::select_all(id),
                ])
            }
            Pending::Copy => self.style_copy(StyleKind::Text),
            Pending::Delete => {
                let name = self.text_style_manager.textstyle_selected.clone();
                // Standard and the current style cannot be deleted at all.
                if name.eq_ignore_ascii_case("Standard")
                    || name == self.tabs[i].scene.session.document.header.current_text_style_name
                {
                    return Task::none();
                }
                self.text_style_manager.textstyle_card = Some(if self.style_in_use(StyleKind::Text, &name) {
                    Card::InUse
                } else {
                    Card::DeleteAsk(name)
                });
                Task::none()
            }
            Pending::Rename(name) => {
                // Standard keeps its name: the rename does not start.
                if name.eq_ignore_ascii_case("Standard") {
                    return Task::none();
                }
                self.style_rename_start(StyleKind::Text, name);
                iced::widget::operation::focus(crate::ui::style::style_list::rename_input_id())
            }
            Pending::Close => {
                self.close_active_modal();
                Task::none()
            }
        }
    }

    /// The first free `style<n>` name the New card offers.
    fn text_style_new_name(&self) -> String {
        (1u32..)
            .map(|n| format!("style{n}"))
            .find(|name| !self.style_exists(crate::app::StyleKind::Text, name))
            .unwrap_or_default()
    }

    /// A text style card's button.
    pub(super) fn on_text_style_card(
        &mut self,
        message: crate::ui::style::textstyle::CardMsg,
    ) -> Task<Message> {
        use crate::app::StyleKind;
        use crate::ui::style::textstyle::{Card, CardMsg};
        let i = self.active_tab;
        let Some(message) =
            crate::ui::style::textstyle::edit_card(&mut self.text_style_manager.textstyle_card, message)
        else {
            return Task::none();
        };
        match message {
            CardMsg::NewOk => {
                let Some(Card::New { name, .. }) = self.text_style_manager.textstyle_card.clone() else {
                    return Task::none();
                };
                let notice = crate::ui::style::textstyle::name_notice(&name, |trimmed| {
                    self.style_exists(StyleKind::Text, trimmed)
                });
                if let Some(notice) = notice {
                    self.text_style_manager.textstyle_card = Some(Card::New {
                        name,
                        notice: Some(notice),
                    });
                    return Task::none();
                }
                let name = name.trim().to_string();
                let source = self.text_style_manager.textstyle_selected.clone();
                let handle = self.tabs[i].scene.session.document.allocate_handle();
                if !self.clone_style_as(StyleKind::Text, &source, &name, handle) {
                    return Task::none();
                }
                // The copy takes the values the window shows for the source,
                // changes not yet applied included.
                let mut copy = self.text_style_manager.textstyle_draft.resolved();
                let orientation = copy.annotative && self.text_style_manager.textstyle_draft.orientation;
                let doc = &mut self.tabs[i].scene.session.document;
                if let Some(style) = doc.text_styles.get_mut(&name) {
                    copy.name = style.name.clone();
                    copy.handle = style.handle;
                    copy.xref_dependent = false;
                    copy.xref_block_record_handle = style.xref_block_record_handle;
                    *style = copy;
                }
                crate::scene::annotative::set_text_style_orientation(doc, handle, orientation);
                // A new style is the current one.
                doc.header.current_text_style_name = name.clone();
                self.text_style_manager.textstyle_card = None;
                self.text_style_manager.textstyle_selected = name;
                self.load_textstyle_draft(i);
                self.after_style_change(StyleKind::Text);
                Task::none()
            }
            CardMsg::DeleteAnswer(yes) => {
                let card = self.text_style_manager.textstyle_card.take();
                if let (true, Some(Card::DeleteAsk(name))) = (yes, card) {
                    self.text_style_delete(&name);
                }
                Task::none()
            }
            CardMsg::ModifiedAnswer(yes) => {
                let Some(Card::Modified(pending)) = self.text_style_manager.textstyle_card.take() else {
                    return Task::none();
                };
                if yes {
                    let _ = self.on_text_style_apply();
                } else if !matches!(pending, crate::ui::style::textstyle::Pending::New) {
                    // No drops the change; a new style still starts from it.
                    self.load_textstyle_draft(i);
                }
                self.text_style_continue(pending)
            }
            // `edit_card` applied the rest.
            _ => Task::none(),
        }
    }

    /// Delete the text style `name`; the style that takes its place in the
    /// list is selected.
    fn text_style_delete(&mut self, name: &str) {
        use crate::app::StyleKind;
        let (listed, _) = self.textstyle_list();
        let index = listed.iter().position(|listed| listed == name).unwrap_or(0);
        if !self.remove_style_storage(StyleKind::Text, name) {
            return;
        }
        let (listed, _) = self.textstyle_list();
        let next = listed
            .get(index)
            .or_else(|| listed.last())
            .cloned()
            .unwrap_or_else(|| "Standard".to_string());
        self.text_style_manager.textstyle_selected = next;
        self.load_textstyle_draft(self.active_tab);
        self.after_style_change(StyleKind::Text);
    }

    /// The text style manager's list: each style's text count and lock.
    /// "Styles in use" keeps the used ones, the current and the selected. A
    /// shape file entry (linetype symbols) has no name and is not listed.
    pub(in crate::app) fn textstyle_list(
        &self,
    ) -> (Vec<String>, Vec<crate::ui::style::style_manager::StyleRow>) {
        let doc = &self.tabs[self.active_tab].scene.session.document;
        let current = &doc.header.current_text_style_name;
        let mut rows: Vec<(String, crate::ui::style::style_manager::StyleRow)> = doc
            .text_styles
            .iter()
            .filter(|s| !s.is_shape_file)
            .map(|s| {
                let count = self
                    .text_style_manager.textstyle_counts
                    .get(&s.name.to_ascii_lowercase())
                    .copied()
                    .unwrap_or(0);
                let row = crate::ui::style::style_manager::StyleRow {
                    count,
                    locked: s.xref_dependent || s.name.contains('|'),
                    annotative: s.annotative,
                };
                (s.name.clone(), row)
            })
            .filter(|(name, row)| {
                !self.text_style_manager.textstyle_in_use_only
                    || row.count > 0
                    || name.eq_ignore_ascii_case("Standard")
                    || name.eq_ignore_ascii_case(current)
                    || name.eq_ignore_ascii_case(&self.text_style_manager.textstyle_selected)
            })
            .collect();
        // The list is in name order, letter case aside.
        rows.sort_by_key(|(name, _)| name.to_lowercase());
        rows.into_iter().unzip()
    }

    /// What the text style manager's preview draws: `edited` resolved as the
    /// drawing resolves a style (the SHX file on disk, its big font, the
    /// TrueType face of the bold and italic flags).
    pub(in crate::app) fn textstyle_preview(
        &self,
        edited: &document::tables::TextStyle,
    ) -> crate::ui::style::textstyle::Preview {
        let doc = &self.tabs[self.active_tab].scene.session.document;
        let resolved = crate::entities::text_support::resolve_text_style_record(edited, doc);
        let ttf = !edited.true_type_font.trim().is_empty();
        let mut font_label = if ttf {
            edited.true_type_font.clone()
        } else {
            edited.font_file.clone()
        };
        if self.text_style_manager.textstyle_draft.big_font_on && !edited.big_font_file.trim().is_empty() {
            font_label = format!("{font_label} + {}", edited.big_font_file);
        }
        if edited.height > 0.0 {
            let mode = if edited.annotative {
                crate::t!("Paper height")
            } else {
                crate::t!("Drawing height")
            };
            let height = crate::entities::common::format_length(edited.height);
            font_label = format!("{font_label} · {mode} {height}");
        }
        // A style turned over one way mirrors its letters, slant and all;
        // both ways only turn them round (`single_line::LineSpec::place`).
        let side = if resolved.is_backward == resolved.is_upside_down {
            1.0
        } else {
            -1.0
        };
        crate::ui::style::textstyle::Preview {
            font: resolved.font_name,
            width_factor: resolved.width_factor * side,
            oblique: resolved.oblique_angle * side,
            upside_down: resolved.is_upside_down,
            vertical: resolved.is_vertical && !ttf,
            text: if self.text_style_manager.textstyle_sample.trim().is_empty() {
                crate::ui::style::textstyle::default_sample(self.text_style_manager.textstyle_draft.big_font_on)
                    .to_string()
            } else {
                self.text_style_manager.textstyle_sample.clone()
            },
            caption: font_label,
        }
    }

    pub(super) fn on_text_style_apply(&mut self) -> Task<Message> {
        // A field that cannot be applied keeps Apply off (the window says
        // which); nothing is written until it is fixed.
        if self.text_style_manager.textstyle_draft.invalid_fields() > 0 {
            return Task::none();
        }
        self.flush_textstyle_draft();
        // Opened from another manager, Apply keeps the changes in that
        // manager's transaction.
        if !self.style_stage_child_apply() {
            self.style_stage_commit();
        }
        // Re-base the draft on the stored values so a second Apply is a no-op.
        self.load_textstyle_draft(self.active_tab);
        Task::none()
    }

    /// Whether a table of the selected style uses the named cell style.
    pub(in crate::app) fn table_cell_style_in_use(&self, tab: usize, name: &str) -> bool {
        use document::objects::ObjectType;
        let document = &self.tabs[tab].scene.session.document;
        let found = document
            .objects
            .iter()
            .find_map(|(handle, object)| match object {
                ObjectType::TableStyle(style) if style.name == self.table_style_manager.tablestyle_selected => style
                    .cell_style(name)
                    .map(|cell| (*handle, cell.id, style.template())),
                _ => None,
            });
        let Some((handle, id, template)) = found else {
            return false;
        };
        let uses =
            |table: &document::entities::Table| {
                table.rows.iter().any(|row| {
                    row.style_id == id || row.cells.iter().any(|cell| cell.style_id == id)
                }) || table.columns.iter().any(|column| column.style_id == id)
            };
        // The style's own starting table counts too.
        let template_uses = template
            .and_then(|template| match document.objects.get(&template) {
                Some(ObjectType::TableTemplate(table)) => Some(uses(table)),
                _ => None,
            })
            .unwrap_or(false);
        template_uses
            || document.entities().any(|entity| match entity {
                document::EntityType::Table(table) if table.table_style_handle == Some(handle) => {
                    uses(table)
                }
                _ => false,
            })
    }

    pub(super) fn on_table_cell_style_edit(
        &mut self,
        field: &'static str,
        value: String,
    ) -> Task<Message> {
        // The text height and the margins are lengths; the angle is in degrees.
        use crate::entities::common::{parse_typed_degrees, parse_typed_length};
        match field {
            "height" => {
                if let Some(height) = parse_typed_length(&value).filter(|h| *h > 0.0) {
                    self.edit_table_cell_style(|cell| {
                        cell.cell_style.content_format.text_height = height;
                    });
                }
                self.table_style_dialog.ts_cell_height = value;
            }
            "angle" => {
                // Kept within a turn: 400 reads as 40.
                if let Some(angle) = parse_typed_degrees(&value) {
                    self.edit_table_cell_style(|cell| {
                        cell.cell_style.content_format.rotation =
                            angle.rem_euclid(360.0).to_radians();
                    });
                }
                self.table_style_dialog.ts_cell_angle = value;
            }
            "hmargin" | "vmargin" => {
                if field == "hmargin" {
                    self.table_style_dialog.ts_cell_hmargin = value;
                } else {
                    self.table_style_dialog.ts_cell_vmargin = value;
                }
                let horizontal = parse_typed_length(&self.table_style_dialog.ts_cell_hmargin);
                let vertical = parse_typed_length(&self.table_style_dialog.ts_cell_vmargin);
                if let (Some(h), Some(v)) = (horizontal, vertical) {
                    if h >= 0.0 && v >= 0.0 {
                        self.edit_table_cell_style(|cell| cell.cell_style.set_margins(h, v));
                    }
                }
            }
            "align" => {
                if let Ok(align) = value.parse::<i32>() {
                    self.edit_table_cell_style(|cell| {
                        cell.cell_style.content_format.cell_alignment = align;
                    });
                }
            }
            "class" => {
                if let Ok(class) = value.parse::<i32>() {
                    self.edit_table_cell_style(|cell| cell.style_type = class);
                }
            }
            "datatype" => {
                let parsed = value
                    .split_once('/')
                    .and_then(|(d, u)| Some((d.parse::<i32>().ok()?, u.parse::<i32>().ok()?)));
                if let Some((data, unit)) = parsed {
                    self.edit_table_cell_style(|cell| {
                        cell.cell_style.content_format.value_data_type = data;
                        cell.cell_style.content_format.value_unit_type = unit;
                    });
                }
            }
            "textstyle" => {
                if let Ok(handle) = u64::from_str_radix(value.trim(), 16) {
                    self.edit_table_cell_style(|cell| {
                        cell.cell_style.content_format.text_style = document::Handle::new(handle);
                    });
                }
            }
            "textcolor" | "fillcolor" => {
                let Some(color) = crate::ui::style::tablestyle::parse_color_code(&value) else {
                    return Task::none();
                };
                self.edit_table_cell_style(|cell| {
                    if field == "textcolor" {
                        cell.cell_style.content_format.content_color = color;
                    } else {
                        cell.cell_style.background_color = color;
                    }
                });
            }
            "merge" => {
                let on = value == "1";
                self.edit_table_cell_style(|cell| cell.cell_style.set_merge_all(on));
            }
            _ => {}
        }
        Task::none()
    }

    /// Select table to start from: the dialog waits while a table is picked.
    pub(super) fn on_table_style_template_pick(&mut self) -> Task<Message> {
        let i = self.active_tab;
        self.active_modal = None;
        let command = crate::modules::annotate::table_cmd::TableTemplatePickCommand;
        self.command_line
            .push_info(&crate::command::CadCommand::prompt(&command));
        self.tabs[i].active_cmd = Some(Box::new(command));
        Task::none()
    }

    /// The pick ended: a table becomes the starting table and the window
    /// comes back; another object is refused and asked again.
    pub(in crate::app) fn table_template_pick_done(&mut self, handle: Option<document::Handle>) {
        let i = self.active_tab;
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.tabs[i].scene.clear_preview_wire();
        let is_table = handle.is_some_and(|handle| {
            matches!(
                self.tabs[i].scene.session.document.get_entity(handle),
                Some(document::EntityType::Table(_))
            )
        });
        if handle.is_some() && !is_table {
            self.command_line
                .push_error(crate::t!("The object is not a table.").as_ref());
            let _ = self.on_table_style_template_pick();
            return;
        }
        self.table_style_template_picked(handle);
    }

    /// Back from the pick: the picked table becomes the starting table.
    fn table_style_template_picked(&mut self, table: Option<document::Handle>) {
        use document::objects::ObjectType;
        let i = self.active_tab;
        let picked =
            table.and_then(
                |handle| match self.tabs[i].scene.session.document.get_entity(handle) {
                    Some(document::EntityType::Table(table)) => Some(table.as_ref().clone()),
                    _ => None,
                },
            );
        let selected = self.table_style_manager.tablestyle_selected.clone();
        if let Some(mut template) = picked {
            let document = &mut self.tabs[i].scene.session.document;
            let style_handle = document
                .objects
                .iter()
                .find_map(|(handle, object)| match object {
                    ObjectType::TableStyle(style) if style.name == selected => Some(*handle),
                    _ => None,
                });
            if let Some(style_handle) = style_handle {
                let handle = document.allocate_handle();
                crate::entities::table::detach_fields(&mut template);
                template.common = document::entities::EntityCommon::default();
                template.common.handle = handle;
                template.common.owner_handle = style_handle;
                template.common.reactors = vec![style_handle];
                template.table_style_handle = Some(style_handle);
                template.block_record_handle = None;
                template.block_name.clear();
                template.insertion_point = document::types::Vector3::ZERO;
                document
                    .objects
                    .insert(handle, ObjectType::TableTemplate(Box::new(template)));
                let old = match document.objects.get_mut(&style_handle) {
                    Some(ObjectType::TableStyle(style)) => {
                        let old = style.template();
                        style.modern_cell_style_handle = handle;
                        style.raw_dxf_codes = None;
                        old
                    }
                    _ => None,
                };
                if let Some(old) = old {
                    document.objects.remove(&old);
                }
            }
        }
        self.active_modal = Some(crate::app::ModalKind::TableStyle);
    }

    /// Remove the starting table.
    pub(super) fn on_table_style_template_remove(&mut self) -> Task<Message> {
        let i = self.active_tab;
        let old = self.tablestyle_mut(i).and_then(|style| {
            let old = style.template();
            style.modern_cell_style_handle = document::Handle::NULL;
            style.raw_dxf_codes = None;
            old
        });
        if let Some(old) = old {
            self.tabs[i].scene.session.document.objects.remove(&old);
        }
        Task::none()
    }

    pub(super) fn on_ml_style_dialog_open(&mut self) -> Task<Message> {
        use document::objects::ObjectType;
        let i = self.active_tab;
        let cur = self.tabs[i].scene.session.document.header.multiline_style.clone();
        let exists = self.tabs[i]
            .scene
            .session.document
            .objects
            .values()
            .any(|o| matches!(o, ObjectType::MLineStyle(s) if s.name == cur));
        self.style_dialogs.mlstyle_selected = if exists {
            cur
        } else {
            self.tabs[i]
                .scene
                .session.document
                .objects
                .values()
                .find_map(|o| {
                    if let ObjectType::MLineStyle(s) = o {
                        Some(s.name.clone())
                    } else {
                        None
                    }
                })
                .unwrap_or_else(|| "Standard".to_string())
        };
        self.active_modal = Some(crate::app::ModalKind::MlStyle);
        self.load_mlstyle_bufs(i);
        self.style_stage_begin();
        Task::none()
    }

    /// Store a colour picked for a highlight or grip: an index colour as its
    /// ACI number (what the system variables read back), any other as a true
    /// colour. `false` when `target` is not one of these.
    pub(crate) fn set_highlight_color(
        &mut self,
        target: crate::app::UiColor,
        color: document::types::Color,
    ) -> bool {
        use crate::app::UiColor;
        let (aci, rgb) = match color {
            document::types::Color::Index(index @ 1..=255) => (index, None),
            other => match crate::ui::color_select::math::color_rgb(other) {
                Some((r, g, b)) => (0, Some([r, g, b])),
                None => return true,
            },
        };
        let ms = &mut self.theme.model_space;
        let (aci_field, rgb_field) = match target {
            UiColor::SelectionHighlight => {
                (&mut ms.selection_highlight_color, &mut ms.selection_highlight_rgb)
            }
            UiColor::HoverHighlight => (&mut ms.hover_highlight_color, &mut ms.hover_highlight_rgb),
            UiColor::TrimHighlight => (&mut ms.trim_highlight_color, &mut ms.trim_highlight_rgb),
            UiColor::Grip => (&mut ms.grip_color, &mut ms.grip_rgb),
            UiColor::GripHot => (&mut ms.grip_hot, &mut ms.grip_hot_rgb),
            UiColor::GripHover => (&mut ms.grip_hover, &mut ms.grip_hover_rgb),
            _ => return false,
        };
        *aci_field = aci;
        *rgb_field = rgb;
        self.sync_model_space_theme(false);
        self.persist_settings_if_changed();
        true
    }

    pub(super) fn on_color_window_pick(
        &mut self,
        color: document::types::Color,
        name: Option<String>,
    ) -> Task<Message> {
        if let Some(crate::app::ColorPickTarget::Interface(target)) = self
            .colors.color_picker
            .as_ref()
            .map(|picker| picker.target.clone())
        {
            return self.pick_interface_color(target, color);
        }
        if matches!(
            self.colors.color_picker.as_ref().map(|picker| &picker.target),
            Some(crate::app::ColorPickTarget::PlotStyle)
        ) {
            self.colors.color_picker = None;

            // White/black (index 7) plots on white paper, so it is black.
            let color = match color {
                document::types::Color::Index(7) => document::types::Color::Rgb { r: 0, g: 0, b: 0 },
                color => color,
            };
            if let Some((r, g, b)) = crate::ui::color_select::math::color_rgb(color) {
                self.plot_style_panel.ps_color_buf = crate::ui::color_select::math::hex_string(r, g, b);
            }

            return self.on_plot_style_panel_apply();
        }
        let s = crate::ui::color_select::color_to_aci_string(color);
        let edit = match self.colors.color_picker.take().map(|picker| picker.target) {
            Some(crate::app::ColorPickTarget::Gradient(index)) => {
                Some(Message::GraphicAttributes(GraphicAttributesMsg::Gradient(
                    crate::ui::window::gradient_editor::GradientMsg::Color(index, color),
                )))
            }
            Some(crate::app::ColorPickTarget::ViewBackground(slot)) => {
                crate::ui::color_select::math::color_rgb(color).map(|(r, g, b)| {
                    Message::PdfDialog(crate::ui::window::pdf_dialogs::PdfDialogMsg::BgColor(
                        slot,
                        [r, g, b],
                    ))
                })
            }
            Some(crate::app::ColorPickTarget::PluginControl { panel, id }) => {
                Some(plugin_color_pick(
                    panel,
                    id,
                    crate::ui::window::plugin_dialog::cad_color(color),
                ))
            }
            Some(crate::app::ColorPickTarget::GraphicAttributesLine) => Some(
                Message::GraphicAttributes(GraphicAttributesMsg::LineColor(color)),
            ),
            Some(crate::app::ColorPickTarget::GraphicAttributesSolid) => Some(
                Message::GraphicAttributes(GraphicAttributesMsg::FillColor(color)),
            ),
            Some(crate::app::ColorPickTarget::DimStyle(f)) => Some(Message::DimStyleDlg(
                crate::ui::style::dimstyle::DsMsg::Color(f, color),
            )),
            Some(crate::app::ColorPickTarget::MLeader(f)) => {
                Some(Message::MLeader(MLeaderMsg::StyleEdit { field: f, value: s }))
            }
            Some(crate::app::ColorPickTarget::Table("edgecolor")) => Some(
                Message::TableStyleCells(crate::ui::style::tablestyle::TsCellMsg::BorderColor(color)),
            ),
            Some(crate::app::ColorPickTarget::Table(f)) => Some(Message::TableStyle(TableStyleMsg::CellEdit {
                field: f,
                value: crate::ui::style::tablestyle::color_code(color),
            })),
            Some(crate::app::ColorPickTarget::Properties) => {
                return self.with_color_owner(|app| app.set_property_color(color, name));
            }
            Some(crate::app::ColorPickTarget::PropertiesBg) => {
                return self.with_color_owner(|app| app.update_prop(PropMsg::BgColorChanged(color)));
            }
            Some(crate::app::ColorPickTarget::PropertiesField(field)) => {
                return self.with_color_owner(|app| {
                    app.update_prop(PropMsg::ColorFieldChanged { field, color })
                });
            }
            Some(crate::app::ColorPickTarget::GraphPort(port)) => Some(Message::Graph(
                crate::ui::node_graph::GraphMsg::Set(port, crate::app::control::color_value(color)),
            )),
            Some(crate::app::ColorPickTarget::MText) => Some(Message::MText(MTextMsg::ColorChanged(color))),
            Some(crate::app::ColorPickTarget::AttrEditor) => {
                Some(Message::Attr(AttrMsg::EditorColorValue(color)))
            }
            Some(crate::app::ColorPickTarget::MTextMask) => {
                // Picked from the Background Mask window: its draft takes it.
                if let Some(crate::ui::window::mtext_dialogs::MTextDialog::Mask(draft)) =
                    self.mtext_ui.mtext_dialog.as_mut()
                {
                    draft.color = color;
                    None
                } else {
                    Some(Message::MText(MTextMsg::MaskColor(Some(color))))
                }
            }
            Some(crate::app::ColorPickTarget::Ribbon) => {
                let task = self.update(Message::Ribbon(RibbonMsg::ColorChanged(color)));
                self.ribbon.active_color_book = name.map(|name| (color, name));
                return task;
            }
            Some(crate::app::ColorPickTarget::RibbonLayer(layer)) => {
                return self.set_ribbon_layer_color(&layer, color, name.as_deref());
            }
            Some(crate::app::ColorPickTarget::Layer(layer)) => {
                let i = self.active_tab;
                match self.layer_panel_index(i, &layer) {
                    Some(idx) => {
                        self.tabs[i].layers.selected = Some(idx);
                        return self.set_layer_color(color, name.as_deref());
                    }
                    None => None,
                }
            }
            Some(crate::app::ColorPickTarget::LayerViewport(layer, viewport)) => {
                self.set_layer_viewport_color(self.active_tab, &layer, viewport, color);
                None
            }
            Some(crate::app::ColorPickTarget::LayerState(idx)) => Some(Message::LayerState(
                LayerStateMsg::EditorLayerColor(idx, color),
            )),
            Some(crate::app::ColorPickTarget::ViewTemplateRule) => Some(Message::ViewTemplates(
                crate::ui::window::view_templates::ViewTemplatesMsg::Color(color),
            )),
            // Handled before this match.
            Some(
                crate::app::ColorPickTarget::PlotStyle | crate::app::ColorPickTarget::Interface(_),
            ) => None,
            None => None,
        };
        if let Some(m) = edit {
            self.update(m)
        } else {
            Task::none()
        }
    }

    /// A colour of the interface goes to the handler of its typed hex field, so
    /// the picker and the field cannot drift apart on validation or persistence.
    fn pick_interface_color(
        &mut self,
        target: crate::app::UiColor,
        color: document::types::Color,
    ) -> Task<Message> {
        self.colors.color_picker = None;
        if self.set_highlight_color(target, color) {
            return Task::none();
        }
        let Some((r, g, b)) = crate::ui::color_select::math::color_rgb(color) else {
            return Task::none();
        };
        // Hand the result to the same handler the typed hex field uses, so
        // the picker and the field cannot drift apart on validation or
        // persistence.
        let hex = crate::app::config::rgb_to_hex([r, g, b]);
        use crate::app::UiColor;
        Task::done(match target {
            UiColor::ModelBackground => Message::Options(OptionsMsg::ModelSpaceBgChanged(hex)),
            UiColor::PaperBackground => Message::Options(OptionsMsg::PaperSpaceBgChanged(hex)),
            UiColor::DeskBackground => Message::Options(OptionsMsg::DeskSpaceBgChanged(hex)),
            UiColor::Theme(index) => {
                Message::Options(OptionsMsg::ThemeColorChanged(index, hex))
            }
            UiColor::Crosshair => Message::Options(OptionsMsg::CrosshairColorChanged(hex)),
            UiColor::SnapMarker => Message::Snap(SnapMsg::MarkerColorChanged(hex)),
            UiColor::CommandText => Message::Options(OptionsMsg::CommandTextColorChanged(hex)),
            // Handled by set_highlight_color above.
            UiColor::SelectionHighlight
            | UiColor::HoverHighlight
            | UiColor::TrimHighlight
            | UiColor::Grip
            | UiColor::GripHot
            | UiColor::GripHover => return Task::none(),
        })
    }
}

/// The message a colour picked in the full colour window sends back to a
/// plugin window's drawing colour field (api v61).
fn plugin_color_pick(
    panel: Option<String>,
    id: String,
    color: ocs_plugin_api::dialog::CadColor,
) -> Message {
    use crate::ui::window::plugin_dialog::PluginDialogMsg;
    use crate::ui::window::plugin_panel::PluginPanelMsg;
    match panel {
        Some(panel) => Message::PluginPanel(PluginPanelMsg::CadColorPick(panel, id, color)),
        None => Message::PluginDialog(PluginDialogMsg::CadColorPick(id, color)),
    }
}
