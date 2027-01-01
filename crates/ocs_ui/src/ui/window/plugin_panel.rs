//! Native dock panel renderer for declarative plugin palettes.
//!
//! Renders persistent dockable side panels defined by plugins into native iced
//! widget trees with title bar, collapse pins, inputs, buttons, collapsible sections,
//! and data tables, integrated with OpenCADStudio's docking system.

use iced::widget::{
    Button, Column, Container, MouseArea, Row, Space, button, checkbox, column, container,
    mouse_area, pick_list, row, scrollable, slider, text, text_input,
};
use iced::{Element, Fill, Length, Padding, Theme};
use ocs_plugin_api::dialog::{
    ButtonStyle, DialogControl, DialogValue, HorizontalAlign, PanelDef, PanelStyle, SketchItem,
    TableColumnKind, TextStyle, VerticalAlign,
};
use ocs_plugin_api::ribbon::{IconKind, owned::OwnedIconKind};
use std::collections::{HashMap, HashSet};

use crate::ui::message::Message;
use crate::ui::dock::{Chrome, PanelId, title_bar};
use crate::ui::kit;
use crate::ui::style::form::form_radio;
use crate::ui::style::{chrome, kit_metrics as km, text as ui_text};
use crate::ui::window::plugin_dialog::{
    apply_control_value_updates, collect_svg_handles, column_width, current_cad_color,
    display_order, fill_table_column, find_choice_option_in_controls, format_slider_value, grouped,
    header_title, host_color_field, host_name_field, is_listbox_multi_select, list_row,
    list_row_content, list_tree_row, marked_input, marked_pick_list, only_in_a_dialog, preview, row_font,
    scrolled, search_field, sized_width, sketch_view, sort_message, sortable, stacked, styled_text,
    svg_image, text_area_field, typed_table_cell, ChoiceOption, FormControlView, HostPickers,
    Marks, PickerMessages, SearchChoices, Sketches, TableSorts, TextAreas, Units,
};

/// Height cap of a table's scroll box in a dock panel.
const TABLE_MAX_HEIGHT_PX: f32 = 360.0;
/// Tables up to this many rows take their natural height.
const TABLE_SHRINK_ROWS: usize = 12;

/// State backing an active declarative plugin dockable side panel.
#[derive(Debug, Clone, PartialEq)]
pub struct PluginPanelState {
    pub def: PanelDef,
    /// Transport-authenticated owner. `None` is reserved for host-side/test
    /// registrations, which cannot be read back by an IPC plugin.
    pub owner_plugin_id: Option<String>,
    pub visible: bool,
    pub text_values: HashMap<String, String>,
    pub bool_values: HashMap<String, bool>,
    pub choice_values: HashMap<String, usize>,
    pub multi_choice_values: HashMap<String, Vec<usize>>,
    pub color_values: HashMap<String, [u8; 3]>,
    pub file_values: HashMap<String, String>,
    pub table_values: HashMap<String, Vec<Vec<String>>>,
    /// Host-paged tables (api v51, S08): the display projection the host
    /// serves for each [`DialogControl::HostPagedTable`], keyed by control
    /// id. The host writes it from the pages it serves; the view only
    /// reads it — no row of the bound data reaches the panel any other way.
    pub host_tables: HashMap<String, HostTableViewState>,
    /// The direct-edit fields of api v51: the field-level reasons of the op
    /// the last cell commit ran, and its summary's key figures. Shown with
    /// the table they belong to; empty when there is nothing to show.
    pub cell_errors: Vec<ocs_plugin_api::dialog::PanelCellError>,
    pub kpis: Vec<ocs_plugin_api::dialog::PanelKpi>,
    pub collapsed_sections: HashSet<String>,
    pub disabled_controls: HashSet<String>,
    /// Current list row accents, independent of selection and enabled state.
    pub row_colors: HashMap<String, [u8; 3]>,
    /// The lists shown as trees, by list id (API v90).
    pub list_trees: HashMap<String, Vec<ocs_plugin_api::dialog::ListTreeRow>>,
    pub hidden_controls: HashSet<String>,
    pub dynamic_choice_options: HashMap<String, Vec<String>>,
    /// The typed filter and list of each searchable dropdown (api v60).
    pub search_choices: SearchChoices,
    /// The drawing's names and the open colour list of the host pickers
    /// (api v61).
    pub host_pickers: HostPickers,
    /// The editor of each text area (api v62).
    pub text_areas: TextAreas,
    /// What the user typed that the plugin may not have heard yet.
    pub typing: Typing,
    /// The display sort of each sorted table (api v63).
    pub table_sorts: TableSorts,
    /// The drawings the plugin sent its sketches since they opened (api
    /// v64).
    pub sketches: Sketches,
    /// The fields marked as wrong and the rows brought into view (api v103).
    pub marks: Marks,
    /// Parsed-once handles of the panel's [`DialogControl::Svg`] images, by
    /// control id; rebuilt with the state whenever the plugin re-registers or
    /// updates the panel definition.
    pub svg_handles: HashMap<String, iced::widget::svg::Handle>,
    /// The art of the panel's own icon, when the plugin gave one to draw.
    pub icon: Option<&'static [u8]>,
    /// The date field whose calendar is open, and the month it shows.
    pub open_calendar: crate::ui::window::date_field::OpenCalendar,
}

/// One served row of a host-paged table, as the panel shows it (api v51).
#[derive(Debug, Clone, PartialEq)]
pub struct HostTableRowView {
    /// The row's stable key: a provider-stable row identity (an object's
    /// handle text for `entity.list@1`), never a visible row number.
    pub key: String,
    /// The cell text per column, formatted by the host.
    pub cells: Vec<String>,
    /// Indentation depth: 0 for a top-level row, 1 for an expanded child
    /// row (tree rows).
    pub depth: u8,
    /// Whether the row can expand to child rows (tree rows).
    pub expandable: bool,
}

/// The host-served display state of one host-paged table (api v51): the
/// rows of the bounded window the host holds, the cell drafts, and the
/// last page fetch's outcome. The host writes it; the view reads it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct HostTableViewState {
    pub rows: Vec<HostTableRowView>,
    /// Draft text of a cell being edited, keyed `"<row>:<column>"` by
    /// visible index. Only Enter commits a draft; leaving the cell — or
    /// Esc — drops it and sends nothing.
    pub drafts: HashMap<String, String>,
    /// The last page fetch's refusal reason, shown under the table.
    pub status: Option<String>,
    /// The true total of rows the bound op reports, when it does.
    pub total: Option<u64>,
    /// Whether every row has been served (no further page exists).
    pub complete: bool,
    /// The keys of the rows whose children are shown (tree rows).
    pub expanded: HashSet<String>,
}

/// The room inside the edge of a field group without a title.
const GROUP_INSET: f32 = km::GRID_INSET_L;

/// The room a heading takes above it, on top of the gap between controls:
/// the eye then sees about twice the room above it that is under it.
const HEADING_ROOM: f32 = km::ROW_H;
/// The same after a list row, which has room of its own under its text.
const HEADING_ROOM_AFTER_ROW: f32 = 10.0;

/// The height of a button that runs over the panel, and of a primary one.
const BUTTON_H: f32 = 26.0;
const PRIMARY_H: f32 = 30.0;

/// The room above and under a field without a label, on top of the gap
/// between controls.
const FIELD_ROOM: f32 = 2.0;

impl PluginPanelState {
    /// The `view` of `control` in the stack `controls`: a heading, and the
    /// first of the rows that head a group, stands clear of what it follows,
    /// unless the plugin left a blank line there.
    fn in_stack<'a>(
        &self,
        controls: &[DialogControl],
        control: &DialogControl,
        view: Element<'a, Message>,
    ) -> Element<'a, Message> {
        let heads_group = matches!(control, DialogControl::ListRow { heads_group: true, .. });
        // Asked first: looking for the control above walks the stack, too
        // much to do for every row of a long list.
        if !(heads_group || self.opens_with_heading(control)) {
            return view;
        }
        let above = self
            .shown(controls)
            .take_while(|shown| !std::ptr::eq(*shown, control))
            .last();
        let follows_row = matches!(above, Some(DialogControl::ListRow { .. }));
        if above.is_none_or(is_blank_line) || (heads_group && follows_row) {
            return view;
        }
        let room = if follows_row { HEADING_ROOM_AFTER_ROW } else { HEADING_ROOM };
        container(view).padding(Padding::ZERO.top(room)).into()
    }

    fn shown<'a>(
        &'a self,
        controls: &'a [DialogControl],
    ) -> impl Iterator<Item = &'a DialogControl> + 'a {
        controls
            .iter()
            .filter(|control| !control.id().is_some_and(|id| self.hidden_controls.contains(id)))
    }

    fn first_shown<'a>(&'a self, controls: &'a [DialogControl]) -> Option<&'a DialogControl> {
        self.shown(controls).next()
    }

    fn opens_with_heading(&self, control: &DialogControl) -> bool {
        match control {
            DialogControl::StyledText { style, .. } => *style == TextStyle::Heading,
            DialogControl::Column { controls, .. }
            | DialogControl::Sized { controls, .. }
            | DialogControl::Scroll { controls, .. } => self
                .first_shown(controls)
                .is_some_and(|first| self.opens_with_heading(first)),
            _ => false,
        }
    }

    /// The hint the empty text-entry control `id` shows; empty when none.
    fn hint(&self, id: &str) -> &str {
        self.def.placeholders.get(id).map_or("", String::as_str)
    }

    pub fn from_def(def: PanelDef) -> Self {
        let mut initial = InitialValues::default();
        for c in &def.controls {
            initial.add(c);
        }

        let mut svg_handles = HashMap::new();
        collect_svg_handles(&def.controls, &mut svg_handles);
        let disabled_controls = def.disabled.iter().cloned().collect();
        let row_colors = def.row_colors.clone();
        let marks = Marks::new(&def.italic_rows, &def.tooltips);
        let list_trees = def.list_trees.clone();
        let icon = def.icon.clone().filter(OwnedIconKind::is_drawable_svg);
        let icon = icon.and_then(|icon| match icon.to_static() {
            IconKind::Svg(art) => Some(art),
            IconKind::Glyph(_) => None,
        });
        let search_choices =
            SearchChoices::build([def.controls.as_slice()], &def.searchable, &HashMap::new());
        let text_areas = TextAreas::build([def.controls.as_slice()], &initial.text);

        Self {
            def,
            owner_plugin_id: None,
            visible: false,
            text_values: initial.text,
            bool_values: initial.bools,
            choice_values: initial.choices,
            multi_choice_values: initial.multi_choices,
            color_values: initial.colors,
            file_values: initial.files,
            table_values: initial.tables,
            host_tables: HashMap::new(),
            cell_errors: Vec::new(),
            kpis: Vec::new(),
            collapsed_sections: initial.collapsed,
            disabled_controls,
            row_colors,
            list_trees,
            hidden_controls: HashSet::new(),
            dynamic_choice_options: HashMap::new(),
            search_choices,
            host_pickers: HostPickers::default(),
            text_areas,
            typing: Typing::default(),
            table_sorts: TableSorts::default(),
            sketches: Sketches::default(),
            marks,
            svg_handles,
            icon,
            open_calendar: None,
        }
    }

    pub fn is_listbox_multi(&self, control_id: &str) -> bool {
        is_listbox_multi_select(&self.def.controls, control_id)
    }

    pub fn choice_option_text(&self, control_id: &str, idx: usize) -> String {
        if let Some(opts) = self.dynamic_choice_options.get(control_id) {
            return opts.get(idx).cloned().unwrap_or_default();
        }
        find_choice_option_in_controls(&self.def.controls, control_id, idx).unwrap_or_default()
    }

    pub fn update_values(&mut self, mut values: HashMap<String, DialogValue>) {
        // A "title" value renames the panel, unless a control owns that id.
        if !declares_control_id(&self.def.controls, "title") {
            if let Some(DialogValue::Text(title)) = values.remove("title") {
                self.def.title = title;
            }
        }
        self.sketches.take_updates(&mut values);
        self.marks.take_updates(&mut values);
        self.typing.replaced_by(&values);
        apply_control_value_updates(
            values,
            &mut self.text_values,
            &mut self.bool_values,
            &mut self.choice_values,
            &mut self.multi_choice_values,
            &mut self.color_values,
            &mut self.file_values,
            &mut self.table_values,
            &mut self.disabled_controls,
            &mut self.row_colors,
            &mut self.list_trees,
            &mut self.hidden_controls,
            &mut self.dynamic_choice_options,
        );
        self.text_areas.sync(&self.text_values);
        self.search_choices.refresh(
            [self.def.controls.as_slice()],
            &self.def.searchable,
            &self.dynamic_choice_options,
        );
    }

    pub fn view<'a>(&'a self, num_id: u32, width: f32, chrome: Chrome) -> Element<'a, Message> {
        let tbar = title_bar(PanelId::Plugin(num_id), self.def.title.clone(), chrome);

        if self.def.style == PanelStyle::Form {
            const FORM_SPACING: f32 = 8.0;
            const FORM_BODY_PAD: [u16; 2] = [8, 10];
            let form_view = FormControlView {
                panel_id: Some(&self.def.id),
                text_values: &self.text_values,
                bool_values: &self.bool_values,
                choice_values: &self.choice_values,
                multi_choice_values: &self.multi_choice_values,
                color_values: &self.color_values,
                file_values: &self.file_values,
                table_values: &self.table_values,
                collapsed_sections: &self.collapsed_sections,
                disabled_controls: &self.disabled_controls,
                row_colors: &self.row_colors,
                list_trees: &self.list_trees,
                panel_def: Some(&self.def),
                placeholders: &self.def.placeholders,
                tooltips: &self.def.tooltips,
                hidden_controls: &self.hidden_controls,
                dynamic_choice_options: &self.dynamic_choice_options,
                search_choices: &self.search_choices,
                host_pickers: &self.host_pickers,
                text_areas: &self.text_areas,
                table_sorts: &self.table_sorts,
                column_widths: &self.def.column_widths,
                sortable_tables: &self.def.sortable_tables,
                sketches: &self.sketches,
                maps: None,
                marks: &self.marks,
                submits: &[],
                steps: &self.def.steps,
                pointer: &self.def.pointer,
                svg_handles: &self.svg_handles,
                open_calendar: &self.open_calendar,
                host_tables: Some(&self.host_tables),
            };
            return self.palette_view(tbar, width, FORM_SPACING, FORM_BODY_PAD.into(), move |control| {
                form_view.view_control_inner(control, false)
            });
        }

        self.palette_view(tbar, width, km::TOOL_GAP, Padding::ZERO.top(km::TOOL_GAP), |control| {
            self.in_stack(&self.def.controls, control, self.view_control_inner(control, false))
        })
    }

    /// The panel's body in a scroll area, its filling lists as tall as the
    /// height left, and the footer under it.
    fn palette_view<'a>(
        &'a self,
        title_bar: Element<'a, Message>,
        width: f32,
        spacing: f32,
        padding: Padding,
        view: impl Fn(&'a DialogControl) -> Element<'a, Message> + 'a,
    ) -> Element<'a, Message> {
        let shown = |controls: &'a [DialogControl]| {
            controls.iter().filter(|c| !c.id().is_some_and(|id| self.hidden_controls.contains(id)))
        };
        let (body, footer) = self.def.controls.split_at(self.def.body().len());
        let footer = (shown(footer).count() > 0).then(|| {
            let controls = stacked(footer, &self.hidden_controls, spacing, &view).width(Fill);
            container(container(controls).padding(padding)).padding(Padding {
                left: km::GRID_INSET_L,
                right: km::GRID_INSET_R,
                bottom: km::TOOL_GAP,
                ..Padding::ZERO
            })
        });
        let fields = !self.cell_errors.is_empty() || !self.kpis.is_empty();
        let items = move || {
            let fields = fields.then(|| (host_edit_fields_view(&self.cell_errors, &self.kpis), None));
            let least = |c: &DialogControl| c.id().and_then(|id| self.def.fill_height(id));
            let views = grouped(body, &self.hidden_controls, &view).into_iter();
            views.map(|(c, view)| (view, least(c))).chain(fields).collect::<Vec<_>>()
        };
        let fills = shown(body).any(|c| c.id().is_some_and(|id| self.def.fill_height(id).is_some()));
        let area: Element<'a, Message> = if fills {
            iced::widget::responsive(move |size| {
                let height = size.height - padding.top - padding.bottom;
                let column = fill_column::FillColumn::new(items(), height, spacing);
                kit::scroll_area(container(column).padding(padding).width(Fill))
            })
            .into()
        } else if let Some(area) = self.page_under_its_tabs() {
            area
        } else {
            let col = items().into_iter().fold(column![].spacing(spacing).width(Fill), |col, (item, _)| col.push(item));
            kit::scroll_area(container(col).padding(padding).width(Fill))
        };
        kit::palette(title_bar, column![area].push(footer).height(Fill), width)
    }

    /// A value control as a row of the Properties grid: its label in the
    /// name cell, the field, list, check box, swatch or path in the value
    /// cell. Anything else is laid out by [`Self::view_control_inner`].
    fn view_field_item_bare<'a>(
        &'a self,
        control: &'a DialogControl,
        parent_disabled: bool,
    ) -> Element<'a, Message> {
        if let Some(id) = control.id() {
            if self.hidden_controls.contains(id) {
                return Space::new().width(0).height(0).into();
            }
        }
        let is_disabled = parent_disabled
            || control
                .id()
                .is_some_and(|id| self.disabled_controls.contains(id));
        let panel_id = self.def.id.clone();
        match control {
            DialogControl::Date {
                id, label, format, ..
            } => self.grid_date(id, label, format, is_disabled),
            DialogControl::Text { id, label, .. } | DialogControl::Number { id, label, .. } => {
                let current = self.text_values.get(id).map(|s| s.as_str()).unwrap_or("");
                let pid = panel_id.clone();
                let cid = id.clone();
                let steps = self.def.steps.get(id).map_or(&[][..], Vec::as_slice);
                let shown = TextField {
                    label,
                    current,
                    hint: self.hint(id),
                    disabled: is_disabled,
                    invalid: self.marks.is_invalid(id),
                    secure: false,
                    steps,
                };
                field_row(shown, submit(&panel_id, id), move |val| {
                    Message::PluginPanel(PluginPanelMsg::TextChange(pid.clone(), cid.clone(), val))
                })
            }
            DialogControl::Password { id, label, .. } => {
                let current = self.text_values.get(id).map(|s| s.as_str()).unwrap_or("");
                let pid = panel_id.clone();
                let cid = id.clone();
                let shown = TextField {
                    label,
                    current,
                    hint: self.hint(id),
                    disabled: is_disabled,
                    invalid: self.marks.is_invalid(id),
                    secure: true,
                    steps: &[],
                };
                field_row(shown, submit(&panel_id, id), move |val| {
                    Message::PluginPanel(PluginPanelMsg::TextChange(pid.clone(), cid.clone(), val))
                })
            }
            DialogControl::Slider {
                id,
                label,
                default,
                min,
                max,
                step,
            } => {
                let (lo, hi) = if min.is_finite() && max.is_finite() {
                    (min.min(*max), min.max(*max))
                } else {
                    (0.0, 100.0)
                };
                let fallback = if default.is_finite() { *default } else { lo };
                let val = self
                    .text_values
                    .get(id)
                    .and_then(|s| s.trim().parse::<f64>().ok())
                    .filter(|n| n.is_finite())
                    .unwrap_or(fallback)
                    .clamp(lo, hi);
                let pid = panel_id.clone();
                let cid = id.clone();
                let mut sl = slider(lo..=hi, val, move |v| {
                    if is_disabled {
                        Message::Noop
                    } else {
                        Message::PluginPanel(PluginPanelMsg::SliderChange(pid.clone(), cid.clone(), v))
                    }
                })
                .width(Fill);
                if let Some(st) = step.filter(|s| s.is_finite() && *s > 0.0) {
                    sl = sl.step(st);
                }
                grid_row(
                    label,
                    value_box(
                        row![sl, kit::value_text(format_slider_value(val), false)]
                            .spacing(km::TOOL_GAP)
                            .align_y(iced::Alignment::Center),
                    ),
                )
            }
            DialogControl::Checkbox { id, label, .. } => {
                let current = self.bool_values.get(id).copied().unwrap_or(false);
                let pid = panel_id.clone();
                let cid = id.clone();
                let mut cb = checkbox(current).size(km::CHECK);
                if !is_disabled {
                    cb = cb.on_toggle(move |checked| {
                        Message::PluginPanel(PluginPanelMsg::BoolToggle(pid.clone(), cid.clone(), checked))
                    });
                }
                grid_row(label, value_box(cb))
            }
            DialogControl::Choice {
                id, label, options, ..
            } => self.grid_choice(id, label, options, is_disabled),
            DialogControl::Color { id, label, .. } => self.grid_color(id, label),
            DialogControl::FilePicker { id, label, .. }
            | DialogControl::FolderPicker { id, label, .. } => self.grid_path(
                id,
                label,
                is_disabled,
            ),
            _ => self.view_control_bare(control, parent_disabled),
        }
    }

    fn view_control_bare<'a>(
        &'a self,
        control: &'a DialogControl,
        parent_disabled: bool,
    ) -> Element<'a, Message> {
        if let Some(id) = control.id() {
            if self.hidden_controls.contains(id) {
                return Space::new().width(0).height(0).into();
            }
        }
        let is_disabled = parent_disabled
            || control
                .id()
                .is_some_and(|id| self.disabled_controls.contains(id));
        match control {
            DialogControl::Tabs { .. }
            | DialogControl::Popup { .. }
            | DialogControl::Row { .. }
            | DialogControl::Column { .. }
            | DialogControl::Sized { .. }
            | DialogControl::Scroll { .. }
            | DialogControl::Fields { .. } => self.view_layout(control, is_disabled),
            DialogControl::InfoText { .. }
            | DialogControl::Label { .. }
            | DialogControl::StyledText { .. }
            | DialogControl::Svg { .. }
            | DialogControl::ImageButton { .. }
            | DialogControl::Sketch { .. }
            | DialogControl::Map { .. } => self.view_display(control, is_disabled),
            DialogControl::ListRow { id, .. } => list_row(
                Some(&self.def.id),
                control,
                self.bool_values.get(id).copied().unwrap_or(false),
                self.def.tooltips.contains_key(id),
                is_disabled,
            ),
            DialogControl::HostPicker {
                id,
                label,
                table,
                default,
            } => self.palette_host_picker(id, label, *table, default, is_disabled),
            DialogControl::CadColorPicker { id, label, default } => {
                self.palette_cad_color(id, label, *default, is_disabled)
            }
            DialogControl::TextArea {
                id, label, lines, ..
            } => self.palette_text_area(id, label, *lines, is_disabled),
            DialogControl::RadioGroup {
                id,
                label,
                options,
                horizontal,
                ..
            } => self.radio_group(id, label, options, *horizontal, is_disabled),
            DialogControl::ListBox {
                id,
                label,
                options,
                multi_select,
                height,
                ..
            } => self.list_box(
                ListBox { id, label, options, multi_select: *multi_select, height: *height },
                is_disabled,
            ),
            DialogControl::Button {
                id,
                label,
                action,
                align_h,
                width,
            }
            | DialogControl::StyledButton {
                id,
                label,
                action,
                align_h,
                width,
                ..
            } => {
                // A styled button (API v36) in the primary style takes the
                // palette's accent, as its primary tool buttons do.
                let primary = matches!(
                    control,
                    DialogControl::StyledButton {
                        style: ButtonStyle::Primary,
                        ..
                    }
                );
                let (align_h, width) = (*align_h, *width);
                self.palette_button(
                    PaletteButton { id, label, action, primary, align_h, width },
                    is_disabled,
                )
            }
            DialogControl::Text { .. }
            | DialogControl::Password { .. }
            | DialogControl::Number { .. }
            | DialogControl::Slider { .. }
            | DialogControl::Checkbox { .. }
            | DialogControl::Choice { .. }
            | DialogControl::Color { .. }
            | DialogControl::FilePicker { .. }
            | DialogControl::FolderPicker { .. }
            | DialogControl::Date { .. } => self.view_field_item_bare(control, parent_disabled),
            DialogControl::Table {
                id,
                label,
                headers,
                allow_add,
                allow_delete,
                ..
            }
            | DialogControl::TypedTable {
                id,
                label,
                headers,
                allow_add,
                allow_delete,
                ..
            } => self.palette_table(
                id,
                PaletteTable {
                    label: label.as_ref(),
                    headers,
                    kinds: control.table_column_kinds(),
                    allow_add: *allow_add,
                    allow_delete: *allow_delete,
                },
                is_disabled,
            ),
            DialogControl::HostPagedTable {
                id,
                label,
                columns,
                key_column,
                tree,
                ..
            } => host_paged_table_body(
                &self.def.id,
                id,
                label.as_ref(),
                columns,
                key_column,
                *tree,
                self.host_tables.get(id),
            ),
        }
    }

    /// The controls that hold others; nothing for any other control.
    fn view_layout<'a>(&'a self, control: &'a DialogControl, is_disabled: bool) -> Element<'a, Message> {
        match control {
            DialogControl::Tabs {
                id,
                labels,
                pages,
                default_index,
            } => self.palette_tabs(id, labels, pages, *default_index, is_disabled),
            DialogControl::Popup {
                id,
                controls,
                width,
            } => self.palette_popup(id, controls, *width, is_disabled),
            DialogControl::Row {
                controls,
                align_h,
                align_v,
            } => self.control_row(controls, *align_h, *align_v, is_disabled),
            DialogControl::Column {
                controls,
                align_h,
                align_v,
            } => self.control_column(controls, *align_h, *align_v, is_disabled),
            DialogControl::Sized { controls, width } => {
                stacked(controls, &self.hidden_controls, km::TOOL_GAP, |c| {
                    self.in_stack(controls, c, self.view_control_inner(c, is_disabled))
                })
                .width(sized_width(*width))
                .into()
            }
            DialogControl::Scroll { controls, max_height } => scrolled(
                stacked(controls, &self.hidden_controls, km::TOOL_GAP, |c| {
                    self.in_stack(controls, c, self.view_control_inner(c, is_disabled))
                }),
                *max_height,
            ),
            DialogControl::Fields {
                id,
                title,
                controls,
                ..
            } => self.field_group(id, title.as_ref(), controls, is_disabled),
            _ => Space::new().width(0).height(0).into(),
        }
    }

    /// The controls that show something; nothing for any other control.
    fn view_display<'a>(&'a self, control: &'a DialogControl, is_disabled: bool) -> Element<'a, Message> {
        match control {
            DialogControl::InfoText { text: msg, align_h }
            | DialogControl::Label {
                text: msg, align_h, ..
            } => self.palette_label(control, msg, *align_h),
            DialogControl::StyledText {
                text: msg,
                style,
                align_h,
            } => {
                let shown = if *style == TextStyle::Heading {
                    text(msg).size(ui_text::UI_TITLE).line_height(ui_text::large_line())
                } else {
                    text(msg).size(ui_text::UI).line_height(ui_text::line())
                };
                styled_text(shown, *style, *align_h)
            }
            DialogControl::Svg { id, height, .. } => self.palette_svg(id, *height, is_disabled),
            DialogControl::ImageButton {
                id,
                label,
                height,
                action,
                ..
            } => self.image_button(id, label.as_deref(), *height, action, is_disabled),
            DialogControl::Sketch {
                id,
                width,
                height,
                items,
            } => self.palette_sketch(id, (*width, *height), items, is_disabled),
            DialogControl::Map { .. } => only_in_a_dialog(),
            _ => Space::new().width(0).height(0).into(),
        }
    }
}

// ── Kit mapping ──────────────────────────────────────────────────────────────

/// A control as a row of the Properties grid: `label` in the name cell,
/// `value` in the value cell. Without a label, `value` over the full width.
fn grid_row<'a>(label: &str, value: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    if label.is_empty() {
        return container(value).width(Fill).into();
    }
    kit::shrinking_row_view(kit::name_text(label.to_string()), value.into())
}

/// What a text field shows.
struct TextField<'a> {
    label: &'a str,
    current: &'a str,
    hint: &'a str,
    disabled: bool,
    invalid: bool,
    /// A password: the text is not readable.
    secure: bool,
    steps: &'a [String],
}

/// A text field as a [`grid_row`]. Without a label it stands alone (a search
/// field), so it is drawn as a box one toolbar row high.
fn field_row<'a>(
    shown: TextField<'a>,
    on_submit: Message,
    on_input: impl Fn(String) -> Message + Clone + 'a,
) -> Element<'a, Message> {
    let TextField { label, current, hint, disabled, invalid, secure, steps } = shown;
    let on_input = (!disabled).then_some(on_input);
    let field = panel_field(current, hint, invalid, on_submit, on_input.clone()).secure(secure);
    let stepped = |field| kit::stepped(field, current, steps, on_input.clone());
    if !label.is_empty() {
        return grid_row(label, kit::undoing(stepped(field), current, on_input));
    }
    let field = field
        .padding([(km::TOOL_H - ui_text::UI_LINE) / 2.0, km::CELL_PAD_X])
        .style(marked_input(box_field_style, invalid));
    container(kit::searching(stepped(field), current, on_input))
        .padding([FIELD_ROOM, 0.0])
        .width(Fill)
        .into()
}

/// What Enter in a table cell of a panel sends: nothing happens, and the key
/// does not go on to the command line, where it would repeat the last command.
fn enter_stays() -> Message {
    Message::Noop
}

/// The message Enter in the text field `id` of the panel `panel_id` sends.
pub(crate) fn submit(panel_id: &str, id: &str) -> Message {
    Message::PluginPanel(PluginPanelMsg::Submit(panel_id.to_string(), id.to_string()))
}

/// A text field filling a grid value cell, showing `hint` while empty;
/// Enter sends `on_submit`. Read-only, and muted, while `disabled`.
fn grid_field<'a>(
    current: &str,
    hint: &str,
    disabled: bool,
    invalid: bool,
    on_submit: Message,
    on_input: impl Fn(String) -> Message + Clone + 'a,
) -> Element<'a, Message> {
    let on_input = (!disabled).then_some(on_input);
    kit::undoing(panel_field(current, hint, invalid, on_submit, on_input.clone()), current, on_input)
}

fn panel_field<'a>(
    current: &str,
    hint: &str,
    invalid: bool,
    on_submit: Message,
    on_input: Option<impl Fn(String) -> Message + 'a>,
) -> text_input::TextInput<'a, Message> {
    let on_submit = on_input.as_ref().map(|_| on_submit);
    text_input(hint, current)
        .size(ui_text::UI)
        .line_height(ui_text::line())
        .padding(kit::FIELD_PAD)
        .style(marked_input(grid_field_style, invalid))
        .width(Fill)
        .on_input_maybe(on_input)
        .on_submit_maybe(on_submit)
}

/// A value cell's content inset like the grid's text.
fn value_box<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content)
        .padding([0.0, km::CELL_PAD_X])
        .height(Length::Fixed(km::ROW_H))
        .align_y(iced::Alignment::Center)
        .width(Fill)
        .into()
}

/// A grid field's style: [`kit::field_style`], its text muted while it
/// takes no input.
fn grid_field_style(theme: &Theme, status: text_input::Status) -> text_input::Style {
    let mut style = kit::field_style(theme, status);
    if matches!(status, text_input::Status::Disabled) {
        style.value = chrome::muted(theme);
    }
    style
}

/// The style of a field that stands alone: the kit's filled box, with an
/// edge that shows where to type on a light surface too.
fn box_field_style(theme: &Theme, status: text_input::Status) -> text_input::Style {
    let mut style = kit::combo_style(theme, status);
    if !matches!(status, text_input::Status::Focused { .. }) {
        style.border.color = chrome::border(theme);
    }
    if matches!(status, text_input::Status::Disabled) {
        style.value = chrome::muted(theme);
    }
    style
}

fn is_blank_line(control: &DialogControl) -> bool {
    matches!(control, DialogControl::StyledText { text, .. } if text.trim().is_empty())
}

/// Whether a control in `controls`, at any depth, has id `id`.
fn declares_control_id(controls: &[DialogControl], id: &str) -> bool {
    controls.iter().any(|control| {
        control.id() == Some(id)
            || match control {
                DialogControl::Row { controls, .. }
                | DialogControl::Column { controls, .. }
                | DialogControl::Sized { controls, .. }
                | DialogControl::Scroll { controls, .. }
                | DialogControl::Fields { controls, .. }
                | DialogControl::Tabs {
                    pages: controls, ..
                }
                | DialogControl::Popup { controls, .. } => declares_control_id(controls, id),
                _ => false,
            }
    })
}


/// Plugin panels: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum PluginPanelMsg {
    // ── Plugin dock panels ─────────────────────────────────────────────────
    ButtonClick(String, String, Option<String>),
    TextChange(String, String, String),
    /// Enter in a text field of a panel (API v94): panel, control.
    Submit(String, String),
    BoolToggle(String, String, bool),
    /// The triangle (`toggle`) or the button (`button`) of a list row (API
    /// v92): panel, row, action.
    RowPart(String, String, &'static str),
    /// A click or a drag in a preview (API v114): panel, control, action,
    /// points.
    Pointer(String, String, &'static str, Vec<[f32; 2]>),
    ChoiceSelect(String, String, usize, String),
    SliderChange(String, String, f64),
    ListSelect(String, String, usize),
    /// A right-click on a ListBox row (API v90): panel, control, row.
    ListRightClick(String, String, usize),
    /// A click on the triangle of a tree row of a ListBox (API v90).
    ListToggle(String, String, usize),
    FilePick(String, String),
    FilePicked(String, String, Option<std::path::PathBuf>),
    FileTextChange(String, String, String),
    /// The calendar of a date field in a plugin dock panel (API v33): panel,
    /// control.
    Date(String, String, crate::ui::window::date_field::DateMsg),
    TableCellChange(String, String, usize, usize, String),
    /// Copy a cell to its whole column from the context menu: panel, table, row, column.
    TableFillColumn(String, String, usize, usize),
    TableAddRow(String, String),
    TableRemoveRow(String, String, usize),
    /// A host name picker's list opens in a panel (api v61): the
    /// application reads the drawing's names of the table.
    HostPickerOpen(String, ocs_plugin_api::dialog::HostTable),
    /// Opens or closes a panel's drawing colour list (api v61).
    CadColorToggle(String, String),
    /// A drawing colour picked in a panel (api v61).
    CadColorPick(String, String, ocs_plugin_api::dialog::CadColor),
    /// The user's typing, cursor move or selection in a panel's text area
    /// (api v62).
    TextAreaAction(String, String, iced::widget::text_editor::Action),
    /// A header click sorting a panel table's rows on screen (api v63):
    /// panel, table, column.
    TableSort(String, String, usize),
    /// A press on a table row (API v58): panel, table, row index in the
    /// rows the plugin sent. The application tells a click from a double
    /// click.
    TableRowClick(String, String, usize),
    SectionToggle(String, String),
    /// Raw pointer transition on a plugin scene surface (api v29): the
    /// canvas resolved the scene-space position and the topmost element;
    /// the app's `PanelEventRouter` owns the semantics (click vs drag,
    /// coalescing, settle/cancel) and delivery to the owning plugin.
    SurfacePointer {
        owner: String,
        panel: String,
        pointer: crate::ui::panel_events::Pointer,
        element: Option<ocs_plugin_api::scene::StableId>,
        pos: ocs_plugin_api::scene::Vec2,
    },
    /// A widget row was ACTIVATED on a plugin widget surface (api v29).
    WidgetNodeActivated {
        owner: String,
        panel: String,
        node: ocs_plugin_api::scene::StableId,
    },
    /// An expand affordance was toggled on a plugin widget surface; the
    /// dispatch decides host-local toggle vs `NodeExpanded` notification
    /// (only expanding an `Unloaded` row needs the plugin).
    WidgetExpandToggled {
        owner: String,
        panel: String,
        node: ocs_plugin_api::scene::StableId,
    },
    /// A keystroke in a table cell editor: host-local draft state only.
    TableCellDraft {
        owner: String,
        panel: String,
        row: ocs_plugin_api::scene::StableId,
        column: ocs_plugin_api::scene::StableId,
        text: String,
    },
    /// A table cell editor was submitted: the typed-commit rule runs and
    /// a successful commit notifies `SurfaceEvent::CellEdited`.
    TableCellCommitted {
        owner: String,
        panel: String,
        row: ocs_plugin_api::scene::StableId,
        column: ocs_plugin_api::scene::StableId,
    },
    /// A table cell editor gained focus: host-local selection.
    TableCellSelected {
        owner: String,
        panel: String,
        row: ocs_plugin_api::scene::StableId,
        column: ocs_plugin_api::scene::StableId,
    },

    // ── Host-paged tables (api v51, S08) ─────────────────────────────────
    /// A keystroke in a host-paged table cell: host-local draft state only.
    /// Only Enter commits a draft; leaving the cell drops it.
    HostTableCellDraft(String, String, usize, usize, String),
    /// Enter in a host-paged table cell: the commit. A directly bound
    /// column is written by the host itself; another column reaches the
    /// panel's owner plugin as a `table_edit` action.
    HostTableCellCommit(String, String, usize, usize),
    /// A press on a host-paged table row's key cell; the second press on
    /// the same row within the double-click window activates the row (the
    /// owner plugin receives the `activate` action).
    HostTableRowClick(String, String, usize),
    /// An expand affordance toggled on a host-paged table row (tree rows).
    HostTableExpand(String, String, usize),
    /// The table asked for the next page of a host-paged table.
    HostTableFetchNext(String, String),
}

impl PluginPanelMsg {
    /// The panel and the control this message uses, for the messages that a
    /// client of the automation API can cause.
    pub fn used_control(&self) -> Option<(&str, &str)> {
        match self {
            Self::ButtonClick(panel, id, ..)
            | Self::RowPart(panel, id, ..)
            | Self::TextChange(panel, id, ..)
            | Self::Submit(panel, id)
            | Self::BoolToggle(panel, id, ..)
            | Self::ChoiceSelect(panel, id, ..)
            | Self::ListSelect(panel, id, ..)
            | Self::ListRightClick(panel, id, ..)
            | Self::ListToggle(panel, id, ..)
            | Self::SliderChange(panel, id, ..)
            | Self::CadColorPick(panel, id, ..) => Some((panel, id)),
            _ => None,
        }
    }
}

mod controls;
mod edits;
mod fill_column;
mod grid_rows;
mod host_pickers;
mod initial_values;
mod search_choice;
mod snapshot;
mod popup;
mod tables;
mod tabs;
mod text_area;
mod tooltips;
mod typing;

use controls::{ListBox, PaletteButton};
pub use edits::{PanelEvent, edit_panels};
use initial_values::InitialValues;
use tables::{PaletteTable, host_edit_fields_view};
pub(crate) use tables::host_paged_table_body;
pub use typing::Typing;

#[cfg(test)]
use tables::cell_shown;

#[cfg(test)]
mod tests;

/// The action Enter in a panel's text field sends (API v94), named like a
/// dialog's Enter.
pub const SUBMIT: &str = "submit";
