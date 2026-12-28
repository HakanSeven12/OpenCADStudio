//! How the application handles the smaller dialogs: drawing units, tolerances, OVERKILL, inline text, parameters, data links and extraction, Auto Constrain, annotation object scales, missing fonts, the clipboard, the control bridge, the color window, tables, the alias and shortcut editors and Drafting Settings.

use super::*;
use crate::ui::window::drawing_units::DrawingUnitsMsg;
use crate::ui::messages::ToleranceDialogMsg;
use crate::ui::window::overkill::OverkillMsg;
use crate::ui::messages::TextInlineMsg;
use crate::ui::window::named_parameters::NamedParametersMsg;
use crate::ui::window::parameters_manager::ParametersMsg;
use crate::ui::window::annotation_data::DataLinkMsg;
use crate::ui::window::annotation_data::DataExtractionMsg;
use crate::ui::window::auto_constrain_settings::AutoConstrainMsg;
use crate::ui::style::anno_object_scale::AnnoObjectMsg;
use crate::ui::window::missing_fonts::MissingFontsMsg;
use crate::ui::messages::FileOpenMsg;
use crate::ui::messages::TableMsg;
use crate::ui::messages::ClipboardMsg;
use crate::app::control::ReplySend;
use crate::ui::messages::ControlMsg;
use crate::ui::messages::ColorWindowMsg;
use crate::ui::style::tablestyle::TableStyleMsg;
use crate::ui::window::alias_editor::AliasMsg;
use crate::ui::window::shortcuts::ShortcutMsg;
use crate::ui::window::drafting_settings::DraftingMsg;

// ── drawing_units ──
// How the application handles `DrawingUnitsMsg`, the messages of `crate::ui::window::drawing_units`.

impl OpenCADStudio {
    pub(super) fn update_drawing_units(&mut self, msg: DrawingUnitsMsg) -> Task<Message> {
        match msg {
            DrawingUnitsMsg::OpenDrawingUnits => {
                self.status_ui.units_popup_open = false;
                let header = &self.tabs[self.active_tab].scene.session.document.header;
                self.dialogs.drawing_units = Some(crate::ui::window::drawing_units::State {
                    linear_format: header.linear_unit_format,
                    linear_precision: header.linear_unit_precision,
                    angular_format: header.angular_unit_format,
                    angular_precision: header.angular_unit_precision,
                    clockwise: header.angle_direction != 0,
                    base_angle: format!("{:.6}", header.angle_base.to_degrees())
                        .trim_end_matches('0')
                        .trim_end_matches('.')
                        .to_string(),
                    insertion_units: header.insertion_units,
                });
                self.active_modal = Some(crate::app::ModalKind::DrawingUnits);
                Task::none()
            }
            DrawingUnitsMsg::Field(field) => {
                use crate::ui::window::drawing_units::Field;
                let Some(state) = self.dialogs.drawing_units.as_mut() else {
                    return Task::none();
                };
                match field {
                    Field::LinearFormat(v) => state.linear_format = v,
                    Field::LinearPrecision(v) => state.linear_precision = v,
                    Field::AngularFormat(v) => state.angular_format = v,
                    Field::AngularPrecision(v) => state.angular_precision = v,
                    Field::Clockwise(v) => state.clockwise = v,
                    // Kept as typed so a lone "-" or a trailing "." survives
                    // until the number it is becoming is finished.
                    Field::BaseAngle(v) => state.base_angle = v,
                    Field::InsertionUnits(v) => state.insertion_units = v,
                }
                Task::none()
            }
            DrawingUnitsMsg::Apply => {
                let Some(state) = self.dialogs.drawing_units.take() else {
                    self.active_modal = None;
                    return Task::none();
                };
                self.active_modal = None;
                let i = self.active_tab;
                self.push_undo_snapshot(i, "UNITS");
                let header = &mut self.tabs[i].scene.session.document.header;
                header.linear_unit_format = state.linear_format;
                header.linear_unit_precision = state.linear_precision;
                header.angular_unit_format = state.angular_format;
                header.angular_unit_precision = state.angular_precision;
                header.angle_direction = i16::from(state.clockwise);
                // A base angle that will not parse is a half-finished edit, not
                // an instruction to move zero — leave the drawing's own value.
                if let Some(degrees) =
                    crate::entities::common::parse_typed_degrees(&state.base_angle)
                {
                    header.angle_base = degrees.to_radians();
                }
                let units_before = header.insertion_units;
                header.insertion_units = state.insertion_units;
                self.tabs[i].scene.insertion_units_changed(units_before);
                self.tabs[i].scene.unit_format_changed();
                self.tabs[i].dirty = true;
                self.tabs[i].scene.bump_geometry();
                self.refresh_properties();
                crate::entities::common::set_unit_context(
                    crate::entities::common::UnitContext::from_header(
                        &self.tabs[i].scene.session.document.header,
                    ),
                );
                // Same relabel-only note as the status-bar unit menu: a new
                // unit with the geometry sitting still reads as a no-op. (#3683)
                if state.insertion_units != units_before {
                    let label = crate::modules::draw::units::label(state.insertion_units);
                    self.command_line.push_output(
                        crate::tf!(
                            "Drawing unit is now {label}. Geometry unchanged — use DWGUNITS to convert it."
                        )
                        .as_ref(),
                    );
                }
                Task::none()
            }
        }
    }
}

// ── tolerance_dialog ──
// How the application handles `ToleranceDialogMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_tolerance_dialog(&mut self, msg: ToleranceDialogMsg) -> Task<Message> {
        match msg {
            ToleranceDialogMsg::Field(field) => {
                if let Some(state) = self.dialogs.geometric_tolerance.as_mut() {
                    state.apply_field(field);
                }
                Task::none()
            }
            ToleranceDialogMsg::Toggle(toggle) => {
                if let Some(state) = self.dialogs.geometric_tolerance.as_mut() {
                    state.apply_toggle(toggle);
                }
                Task::none()
            }
            ToleranceDialogMsg::Apply => {
                self.apply_tolerance_dialog_edit();
                Task::none()
            }
            ToleranceDialogMsg::Ok => {
                let editing = self
                    .dialogs.geometric_tolerance
                    .as_ref()
                    .and_then(|state| state.editing)
                    .is_some();
                if editing {
                    if self.apply_tolerance_dialog_edit() {
                        self.dialogs.geometric_tolerance = None;
                        self.active_modal = None;
                        self.reset_modal_geometry();
                    }
                } else {
                    self.begin_tolerance_placement();
                    self.reset_modal_geometry();
                }
                Task::none()
            }
        }
    }
}

// ── overkill ──
// How the application handles `OverkillMsg`, the messages of `crate::ui::window::overkill`.

impl OpenCADStudio {
    pub(super) fn update_overkill(&mut self, msg: OverkillMsg) -> Task<Message> {
        match msg {
            OverkillMsg::SettingsChanged(settings) => {
                if let Some(state) = &mut self.dialogs.overkill_dialog {
                    state.settings = settings;
                }
                Task::none()
            }
            OverkillMsg::ToleranceChanged(value) => {
                if let Some(state) = &mut self.dialogs.overkill_dialog {
                    state.tolerance = value;
                }
                Task::none()
            }
            OverkillMsg::Ok => {
                let Some(settings) = self.dialogs.overkill_dialog.take().and_then(|s| s.parsed()) else {
                    return Task::none();
                };
                self.close_active_modal();
                self.dispatch_command(&settings.apply_command())
            }
        }
    }
}

// ── array_classic ──
// How the application handles `ArrayClassicMsg`, the messages of `crate::ui::window::array_classic`.

impl OpenCADStudio {
    pub(super) fn update_array_classic(&mut self, msg: crate::ui::window::array_classic::ArrayClassicMsg) -> Task<Message> {
        use crate::ui::window::array_classic::ArrayClassicMsg as M;
        let limit = crate::modules::draw::modify::array::MAX_ARRAY_ITEMS as u64;
        let Some(state) = self.dialogs.array_classic.as_mut() else {
            return Task::none();
        };
        state.update(&msg);
        let (handles, base) = (state.handles.clone(), state.base);
        match msg {
            M::Preview => {
                let Some(params) = state.params(limit) else {
                    return Task::none();
                };
                let undo = state.previewed.replace(params).is_some();
                self.array_classic_apply(handles, base, params, undo)
            }
            M::Ok => {
                let Some(params) = state.params(limit) else {
                    return Task::none();
                };
                let previewed = state.previewed.take();
                self.close_active_modal();
                if previewed == Some(params) {
                    return Task::none();
                }
                self.array_classic_apply(handles, base, params, previewed.is_some())
            }
            M::Cancel => {
                self.close_active_modal();
                Task::none()
            }
            M::Kind(_) | M::Field(..) | M::Rotate(_) => Task::none(),
        }
    }

    /// Makes the copies, after taking an earlier preview back.
    fn array_classic_apply(
        &mut self,
        handles: Vec<document::Handle>,
        base: [f64; 2],
        params: crate::ui::window::array_classic::Params,
        undo_preview: bool,
    ) -> Task<Message> {
        if undo_preview {
            self.undo_steps_reported(1, false);
        }
        let transforms = params.transforms(base);
        self.apply_cmd_result(crate::command::CmdResult::Edit(
            crate::command::result::DocumentEdit::BatchCopy(handles, transforms),
        ))
    }
}

// ── conform_surface ──
// How the application handles `ConformSurfaceMsg`, the messages of `crate::ui::window::conform_surface`.

impl OpenCADStudio {
    pub(super) fn update_conform_surface(&mut self, msg: crate::ui::window::conform_surface::ConformSurfaceMsg) -> Task<Message> {
        use crate::ui::window::conform_surface::ConformSurfaceMsg;
        if !matches!(msg, ConformSurfaceMsg::Ok) {
            if let Some(state) = &mut self.dialogs.conform_surface_dialog {
                state.update(msg);
            }
            return Task::none();
        }
        let Some(line) = self.dialogs.conform_surface_dialog.as_ref().and_then(|s| s.command()) else {
            return Task::none();
        };
        self.dialogs.conform_surface_dialog = None;
        self.close_active_modal();
        self.dispatch_command(&line)
    }
}

// ── composite_surface ──
// How the application handles `CompositeSurfaceMsg`, the messages of `crate::ui::window::composite_surface`.

impl OpenCADStudio {
    pub(super) fn update_composite_surface(&mut self, msg: crate::ui::window::composite_surface::CompositeSurfaceMsg) -> Task<Message> {
        use crate::ui::window::composite_surface::CompositeSurfaceMsg;
        if !matches!(msg, CompositeSurfaceMsg::Apply) {
            if let Some(state) = &mut self.dialogs.composite_surface_dialog {
                state.update(msg);
            }
            return Task::none();
        }
        // Apply: the palette stays open on the composite made.
        let Some(line) = self.dialogs.composite_surface_dialog.as_ref().and_then(|s| s.command()) else {
            return Task::none();
        };
        self.dispatch_command(&line)
    }
}

// ── conform_drainage ──
// How the application handles `ConformDrainageMsg`, the messages of `crate::ui::window::conform_drainage`.

impl OpenCADStudio {
    pub(super) fn update_conform_drainage(&mut self, msg: crate::ui::window::conform_drainage::ConformDrainageMsg) -> Task<Message> {
        use crate::ui::window::conform_drainage::ConformDrainageMsg;
        if !matches!(msg, ConformDrainageMsg::Ok) {
            if let Some(state) = &mut self.dialogs.conform_drainage_dialog {
                state.update(msg);
            }
            return Task::none();
        }
        let Some(line) = self.dialogs.conform_drainage_dialog.as_ref().and_then(|s| s.command()) else {
            return Task::none();
        };
        self.dialogs.conform_drainage_dialog = None;
        self.close_active_modal();
        self.dispatch_command(&line)
    }
}

// ── conform_string ──
// How the application handles `ConformStringMsg`, the messages of `crate::ui::window::conform_string`.

impl OpenCADStudio {
    pub(super) fn update_conform_string(&mut self, msg: crate::ui::window::conform_string::ConformStringMsg) -> Task<Message> {
        use crate::ui::window::conform_string::ConformStringMsg;
        if !matches!(msg, ConformStringMsg::Ok) {
            if let Some(state) = &mut self.dialogs.conform_string_dialog {
                state.update(msg);
            }
            return Task::none();
        }
        let Some(line) = self.dialogs.conform_string_dialog.as_ref().and_then(|s| s.command()) else {
            return Task::none();
        };
        self.dialogs.conform_string_dialog = None;
        self.close_active_modal();
        self.dispatch_command(&line)
    }
}

// ── mc_export ──
// How the application handles `McExportMsg`, the messages of `crate::ui::window::mc_export`.

impl OpenCADStudio {
    pub(super) fn update_mc_export(&mut self, msg: crate::ui::window::mc_export::McExportMsg) -> Task<Message> {
        use crate::ui::window::mc_export::McExportMsg;
        if !matches!(msg, McExportMsg::Ok) {
            if let Some(state) = &mut self.dialogs.mc_export_dialog {
                state.update(msg);
            }
            return Task::none();
        }
        let Some(line) = self.dialogs.mc_export_dialog.as_ref().and_then(|s| s.command()) else {
            return Task::none();
        };
        self.dialogs.mc_export_dialog = None;
        self.close_active_modal();
        self.dispatch_command(&line)
    }
}

// ── conform_point ──
// How the application handles `ConformPointMsg`, the messages of `crate::ui::window::conform_point`.

impl OpenCADStudio {
    pub(super) fn update_conform_point(&mut self, msg: crate::ui::window::conform_point::ConformPointMsg) -> Task<Message> {
        use crate::ui::window::conform_point::ConformPointMsg;
        if !matches!(msg, ConformPointMsg::Ok) {
            if let Some(state) = &mut self.dialogs.conform_point_dialog {
                state.update(msg);
            }
            return Task::none();
        }
        let Some(line) = self.dialogs.conform_point_dialog.as_ref().and_then(|s| s.command()) else {
            return Task::none();
        };
        self.dialogs.conform_point_dialog = None;
        self.close_active_modal();
        self.dispatch_command(&line)
    }
}

// ── text_inline ──
// How the application handles `TextInlineMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_text_inline(&mut self, msg: TextInlineMsg) -> Task<Message> {
        match msg {
            TextInlineMsg::Input(s) => {
                if let Some(ed) = self.text_inline.as_mut() {
                    ed.value = s;
                }
                Task::none()
            }
            TextInlineMsg::PasteClip(text) => {
                if let Some(text) = text.filter(|t| !t.is_empty()) {
                    // Single-line field: collapse newlines, append at the end.
                    let flat = text.replace(['\r', '\n'], " ");
                    if let Some(ed) = self.text_inline.as_mut() {
                        ed.value.push_str(&flat);
                    }
                }
                Task::none()
            }
            TextInlineMsg::Ok => {
                let committed = self.text_inline_commit();
                self.post_editor_closed(committed)
            }
        }
    }
}

// ── named_parameters ──
// How the application handles `NamedParametersMsg`, the messages of `crate::ui::window::named_parameters`.

impl OpenCADStudio {
    pub(super) fn update_named_parameters(&mut self, msg: NamedParametersMsg) -> Task<Message> {
        self.named_parameter_editor_error = None;
        match msg {
            NamedParametersMsg::Open => {
                let i = self.active_tab;
                let doc = &self.tabs[i].scene.session.document;
                let mut readers = std::collections::HashMap::new();
                for (_, link) in crate::entities::property_link::drawing_links(doc) {
                    *readers.entry(link.name).or_insert(0) += 1;
                }
                self.named_parameter_editor_rows = self.tabs[i]
                    .scene
                    .named_parameters()
                    .iter()
                    .map(|p| crate::ui::window::named_parameters::ParamEditorRow {
                        original_name: Some(p.name.clone()),
                        property_readers: readers.get(p.name.as_str()).copied().unwrap_or(0),
                        name: p.name.clone(),
                        formula: p.source.clone(),
                    })
                    .collect();
                self.active_modal = Some(super::super::ModalKind::NamedParameters);
                Task::none()
            }
            NamedParametersMsg::Input { idx, field, value } => {
                use crate::ui::window::named_parameters::ParamField;
                if let Some(row) = self.named_parameter_editor_rows.get_mut(idx) {
                    match field {
                        ParamField::Name => row.name = value,
                        ParamField::Formula => row.formula = value,
                    }
                }
                Task::none()
            }
            NamedParametersMsg::Add => {
                self.named_parameter_editor_rows
                    .push(crate::ui::window::named_parameters::ParamEditorRow::default());
                Task::none()
            }
            NamedParametersMsg::Remove(idx) => {
                if idx < self.named_parameter_editor_rows.len() {
                    self.named_parameter_editor_rows.remove(idx);
                }
                Task::none()
            }
            NamedParametersMsg::Apply => {
                self.apply_named_parameter_editor_rows();
                Task::none()
            }
            NamedParametersMsg::Save => {
                if self.apply_named_parameter_editor_rows() {
                    self.close_active_modal();
                }
                Task::none()
            }
        }
    }
}

// ── parameters ──
// How the application handles `ParametersMsg`, the messages of `crate::ui::window::parameters_manager`.

impl OpenCADStudio {
    pub(super) fn update_parameters(&mut self, msg: ParametersMsg) -> Task<Message> {
        match msg {
            ParametersMsg::ManagerEdit(name, cell) => {
                // Whichever order the click's two messages arrive in, the number
                // typed in the cell that was open goes to the parameter it was
                // opened on before this click moves the field somewhere else.
                let _ = self.commit_parameters_manager(false);
                let i = self.active_tab;
                let Some(definition) = self.tabs[i]
                    .active_block_edit_session()
                    .map(|session| session.br_handle)
                else {
                    self.clear_parameters_manager_cell(i);
                    return Task::none();
                };
                let rows = crate::scene::block_parameters_manager::rows(
                    &self.tabs[i].scene.session.document,
                    definition,
                );
                use crate::ui::window::parameters_manager::Cell;
                let Some(row) = rows
                    .iter()
                    .find(|row| row.name.eq_ignore_ascii_case(&name))
                    .filter(|row| match cell {
                        Cell::Description => row.description_writable,
                        Cell::Order => row.order_writable,
                        Cell::Expression | Cell::Value => row.numeric,
                    })
                else {
                    // Nothing to open here, so nothing stays open: a cell left on
                    // another row would take whatever is typed next.
                    self.clear_parameters_manager_cell(i);
                    return Task::none();
                };
                let target = crate::scene::block_parameters_manager::target_of(
                    &self.tabs[i].scene.session.document,
                    definition,
                    &row.name,
                );
                let Some((parameter, Some(component))) = target else {
                    self.clear_parameters_manager_cell(i);
                    return Task::none();
                };
                let name = row.name.clone();
                let opened = match cell {
                    Cell::Description => row.description.clone(),
                    Cell::Order => row.order.clone(),
                    Cell::Expression | Cell::Value => String::new(),
                };
                let panel = &mut self.tabs[i].parameters_panel;
                panel.editing = Some(crate::ui::window::parameters_manager::Edit {
                    definition,
                    parameter,
                    component,
                    name,
                    cell,
                });
                // A text field opens on the text it replaces, as an in-place
                // edit does; a numeric field starts empty so a typed number
                // replaces the printed one without first deleting it.
                panel.edit_buf = opened.clone();
                panel.edit_original = opened;
                iced::widget::operation::focus(
                    crate::ui::window::parameters_manager::edit_input_id(),
                )
            }
            ParametersMsg::ManagerInput(value) => {
                let panel = &mut self.tabs[self.active_tab].parameters_panel;
                if panel.editing.is_some() {
                    panel.edit_buf = value;
                }
                Task::none()
            }
            ParametersMsg::ManagerFilter(value) => {
                self.tabs[self.active_tab].parameters_panel.filter = value;
                Task::none()
            }
            ParametersMsg::ManagerFilterMode(mode) => {
                self.tabs[self.active_tab].parameters_panel.mode = mode;
                self.tabs[self.active_tab].parameters_panel.filter_menu = false;
                Task::none()
            }
            ParametersMsg::ManagerFilterMenu => {
                let panel = &mut self.tabs[self.active_tab].parameters_panel;
                panel.filter_menu = !panel.filter_menu;
                Task::none()
            }
            ParametersMsg::ManagerColumn(column) => {
                let panel = &mut self.tabs[self.active_tab].parameters_panel;
                let index = column.index();
                panel.columns[index] = !panel.columns[index];
                Task::none()
            }
            ParametersMsg::ManagerSearch(value) => {
                self.tabs[self.active_tab].parameters_panel.search = value;
                Task::none()
            }
            ParametersMsg::ManagerCommit => {
                self.commit_parameters_manager(true)
            }
            ParametersMsg::ManagerShow(name) => {
                let _ = self.commit_parameters_manager(false);
                self.toggle_parameters_manager_show(&name)
            }
            ParametersMsg::ManagerFocus(focused) => {
                let commit = {
                    let panel = &self.tabs[self.active_tab].parameters_panel;
                    let Some(edit) = panel.editing.as_ref() else {
                        return Task::none();
                    };
                    let typed = if edit.cell.is_text() {
                        panel.edit_buf != panel.edit_original
                    } else {
                        !panel.edit_buf.trim().is_empty()
                    };
                    typed && focused != Some(crate::ui::window::parameters_manager::edit_input_id())
                };
                if commit {
                    return self.commit_parameters_manager(false);
                }
                Task::none()
            }
        }
    }
}

// ── data_link ──
// How the application handles `DataLinkMsg`, the messages of `crate::ui::window::annotation_data`.

impl OpenCADStudio {
    pub(super) fn update_data_link(&mut self, msg: DataLinkMsg) -> Task<Message> {
        match msg {
            DataLinkMsg::ManagerOpen => {
                let from_table = self.active_modal == Some(super::super::ModalKind::InsertTable);
                self.open_data_link_manager(from_table);
                Task::none()
            }
            DataLinkMsg::New => self.on_data_link_new(),
            DataLinkMsg::Select(handle) => self.on_data_link_select(handle),
            DataLinkMsg::Edit => self.on_data_link_edit(),
            DataLinkMsg::EditCancel => {
                self.data_links.data_link_manager.editing = false;
                self.data_links.data_link_manager.editing_handle = None;
                self.data_links.data_link_manager.status.clear();
                Task::none()
            }
            DataLinkMsg::Field(field) => self.on_data_link_field(field),
            DataLinkMsg::Browse => self.on_data_link_browse(),
            DataLinkMsg::BrowseResult(path) => self.on_data_link_browse_result(path),
            DataLinkMsg::Save => self.on_data_link_save(),
            DataLinkMsg::Delete => self.on_data_link_delete(),
            DataLinkMsg::Insert => self.on_data_link_insert(),
            DataLinkMsg::Close => self.on_data_link_close(),
            // Web DATALINK: the picked .csv's bytes arrived — register them
            // as the link's in-session source, then run the same table-insert
            // path the native typed-path command feeds.
            #[cfg(target_arch = "wasm32")]
            DataLinkMsg::CsvPicked(picked) => self.on_datalink_csv_picked(picked),
            DataLinkMsg::CsvRead(read, result) => self.finish_data_link_csv_read(&read, result),
        }
    }
}

// ── data_extraction ──
// How the application handles `DataExtractionMsg`, the messages of `crate::ui::window::annotation_data`.

impl OpenCADStudio {
    pub(super) fn update_data_extraction(&mut self, msg: DataExtractionMsg) -> Task<Message> {
        match msg {
            DataExtractionMsg::Open => {
                self.open_data_extraction();
                Task::none()
            }
            DataExtractionMsg::Field(field) => self.on_data_extraction_field(field),
            DataExtractionMsg::Back => {
                self.data_links.data_extraction.back();
                Task::none()
            }
            DataExtractionMsg::Next => self.on_data_extraction_next(),
            DataExtractionMsg::BrowseSettings => self.on_data_extraction_browse_settings(),
            DataExtractionMsg::BrowseSettingsResult(path) => {
                self.on_data_extraction_browse_settings_result(path)
            }
            DataExtractionMsg::AddDrawings => self.on_data_extraction_add_drawings(),
            DataExtractionMsg::AddDrawingsResult(Ok(paths)) => {
                self.on_data_extraction_add_drawings_result(paths)
            }
            DataExtractionMsg::AddDrawingsResult(Err(error)) => {
                self.data_links.data_extraction.error = error;
                Task::none()
            }
            DataExtractionMsg::AddFolder => self.on_data_extraction_add_folder(),
            DataExtractionMsg::AddFolderResult(path) => {
                self.on_data_extraction_add_folder_result(path)
            }
            DataExtractionMsg::ClearSources => {
                self.data_links.data_extraction.source_files.clear();
                Task::none()
            }
            DataExtractionMsg::BrowseOutput => self.on_data_extraction_browse_output(),
            DataExtractionMsg::BrowseOutputResult(path) => {
                self.on_data_extraction_browse_output_result(path)
            }
            DataExtractionMsg::Finish => self.on_data_extraction_finish(),
            DataExtractionMsg::SaveDrawing => self.on_data_extraction_save_drawing(),
            DataExtractionMsg::SaveDrawingResult(path) => {
                self.on_data_extraction_save_drawing_result(path)
            }
            DataExtractionMsg::Save(csv) => {
                let csv_clone = csv.clone();
                Task::perform(
                    async move {
                        let path = crate::sys::file_dialog()
                            .set_title(crate::t!("Save Data Extraction").as_ref())
                            .set_file_name("extraction.csv")
                            .add_filter(crate::t!("CSV").as_ref(), &["csv"])
                            .add_filter(crate::t!("All Files").as_ref(), &["*"])
                            .save_file()
                            .await
                            .map(|h| crate::sys::handle_path(&h));
                        (csv_clone, path)
                    },
                    |(csv, path)| Message::DataExtraction(DataExtractionMsg::SaveResult(csv, path)),
                )
            }
            DataExtractionMsg::SaveResult(csv, Some(path)) => {
                let fname = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.to_string_lossy().into_owned());
                // The browser has no writable path behind the picked name:
                // the CSV leaves as a download instead of an fs::write.
                #[cfg(target_arch = "wasm32")]
                let write_result: Result<(), String> = {
                    crate::sys::download_bytes(&fname, csv.as_bytes());
                    Ok(())
                };
                #[cfg(not(target_arch = "wasm32"))]
                let write_result = std::fs::write(&path, csv.as_bytes()).map_err(|e| e.to_string());
                match write_result {
                    Ok(()) => {
                        let rows = csv.lines().count().saturating_sub(1);
                        self.command_line.push_output(
                            crate::tf!("DATAEXTRACTION  {rows} rows → \"{fname}\"").as_ref(),
                        );
                    }
                    Err(e) => self
                        .command_line
                        .push_error(crate::tf!("DATAEXTRACTION: write failed: {e}").as_ref()),
                }
                Task::none()
            }
            DataExtractionMsg::SaveResult(_, None) => Task::none(),
            DataExtractionMsg::ExtractionOutdated(choice) => self.on_extraction_outdated(choice),
        }
    }
}

// ── auto_constrain ──
// How the application handles `AutoConstrainMsg`, the messages of `crate::ui::window::auto_constrain_settings`.

impl OpenCADStudio {
    pub(super) fn update_auto_constrain(&mut self, msg: AutoConstrainMsg) -> Task<Message> {
        match msg {
            AutoConstrainMsg::SelectRow(index) => {
                if index < self.prefs.auto_constrain.priority.len() {
                    self.auto_constrain.auto_constrain_selected_row = index;
                }
                Task::none()
            }
            AutoConstrainMsg::ToggleKind(kind) => {
                if let Some(index) = self
                    .prefs.auto_constrain
                    .enabled
                    .iter()
                    .position(|candidate| *candidate == kind)
                {
                    self.prefs.auto_constrain.enabled.remove(index);
                } else {
                    self.prefs.auto_constrain.enabled.push(kind);
                }
                Task::none()
            }
            AutoConstrainMsg::MoveUp => {
                let index = self.auto_constrain.auto_constrain_selected_row;
                if index > 0 && index < self.prefs.auto_constrain.priority.len() {
                    self.prefs.auto_constrain.priority.swap(index, index - 1);
                    self.auto_constrain.auto_constrain_selected_row -= 1;
                }
                Task::none()
            }
            AutoConstrainMsg::MoveDown => {
                let index = self.auto_constrain.auto_constrain_selected_row;
                if index + 1 < self.prefs.auto_constrain.priority.len() {
                    self.prefs.auto_constrain.priority.swap(index, index + 1);
                    self.auto_constrain.auto_constrain_selected_row += 1;
                }
                Task::none()
            }
            AutoConstrainMsg::SelectAll => {
                self.prefs.auto_constrain.enabled =
                    super::super::settings::AutoConstraintKind::ALL.to_vec();
                Task::none()
            }
            AutoConstrainMsg::ClearAll => {
                self.prefs.auto_constrain.enabled.clear();
                Task::none()
            }
            AutoConstrainMsg::Reset => {
                self.prefs.auto_constrain = super::super::settings::AutoConstrainSettings::default();
                self.auto_constrain.auto_constrain_selected_row = 0;
                self.auto_constrain.auto_constrain_distance_input =
                    format!("{}", self.prefs.auto_constrain.distance_tolerance);
                self.auto_constrain.auto_constrain_angle_input =
                    format!("{}", self.prefs.auto_constrain.angle_tolerance_deg);
                Task::none()
            }
            AutoConstrainMsg::ToggleTangentPoint => {
                self.prefs.auto_constrain.tangent_must_share_point =
                    !self.prefs.auto_constrain.tangent_must_share_point;
                Task::none()
            }
            AutoConstrainMsg::TogglePerpendicularIntersection => {
                self.prefs.auto_constrain.perpendicular_must_intersect =
                    !self.prefs.auto_constrain.perpendicular_must_intersect;
                Task::none()
            }
            AutoConstrainMsg::DistanceChanged(value) => {
                self.auto_constrain.auto_constrain_distance_input = value;
                Task::none()
            }
            AutoConstrainMsg::AngleChanged(value) => {
                self.auto_constrain.auto_constrain_angle_input = value;
                Task::none()
            }
            action @ (AutoConstrainMsg::Apply | AutoConstrainMsg::Ok) => {
                // The distance tolerance is a length; the angle tolerance is in degrees.
                let distance = crate::entities::common::parse_typed_length(
                    &self.auto_constrain.auto_constrain_distance_input,
                );
                let angle = crate::entities::common::parse_typed_degrees(
                    &self.auto_constrain.auto_constrain_angle_input,
                );
                match (distance, angle) {
                    (Some(distance), Some(angle))
                        if distance.is_finite()
                            && distance >= 0.0
                            && angle.is_finite()
                            && angle >= 0.0 =>
                    {
                        self.prefs.auto_constrain.distance_tolerance = distance;
                        self.prefs.auto_constrain.angle_tolerance_deg = angle;
                        self.prefs.auto_constrain.sanitize();
                        self.auto_constrain.auto_constrain_saved = Some(self.prefs.auto_constrain.clone());
                        self.persist_settings_if_changed();
                        if matches!(action, AutoConstrainMsg::Ok) {
                            self.close_active_modal();
                        }
                    }
                    _ => self.command_line.push_error(
                        crate::t!("Distance and angle tolerances must be non-negative numbers.")
                            .as_ref(),
                    ),
                }
                Task::none()
            }
            AutoConstrainMsg::Cancel => {
                if let Some(saved) = self.auto_constrain.auto_constrain_saved.take() {
                    self.prefs.auto_constrain = saved;
                }
                self.close_active_modal();
                Task::none()
            }
        }
    }
}

// ── anno_object ──
// How the application handles `AnnoObjectMsg`, the messages of `crate::ui::style::anno_object_scale`.

impl OpenCADStudio {
    pub(super) fn update_anno_object(&mut self, msg: AnnoObjectMsg) -> Task<Message> {
        let Some(msg) = self.anno_scale.anno_object_scale.edit(msg) else {
            return Task::none();
        };
        match msg {
            AnnoObjectMsg::ScaleOpen => {
                // The dialog edits the selected objects' per-scale memberships.
                let i = self.active_tab;
                let handles: Vec<_> = self
                    .property_target_handles(i)
                    .into_iter()
                    .filter(|handle| {
                        self.tabs[i]
                            .scene
                            .session.document
                            .get_entity(*handle)
                            .is_some_and(crate::scene::annotative::supports_annotation_context)
                    })
                    .collect();
                if handles.is_empty() {
                    self.command_line.push_info(
                        crate::t!("The selected object does not support annotation scales.")
                            .as_ref(),
                    );
                } else {
                    self.anno_scale.anno_object_scale_target = Some(handles[0]);
                    self.anno_scale.anno_object_scale_extra = handles[1..].to_vec();
                    let document = &self.tabs[i].scene.session.document;
                    self.anno_scale.anno_object_scale = crate::ui::style::anno_object_scale::State {
                        staged: handles
                            .iter()
                            .map(|handle| {
                                let names = crate::scene::annotative::object_scale_memberships(
                                    document, *handle,
                                )
                                .into_iter()
                                .map(|(name, _)| name)
                                .collect();
                                (*handle, names)
                            })
                            .collect(),
                        order: self.tabs[i].scene.scale_names_in_list_order(),
                        ..Default::default()
                    };
                    self.active_modal = Some(crate::app::ModalKind::AnnoObjectScale);
                }
                Task::none()
            }
            AnnoObjectMsg::ScaleSelect(name) => {
                let (ctrl, shift) = (self.keys.ctrl_down, self.keys.shift_down);
                self.anno_scale.anno_object_scale.click(name, ctrl, shift);
                Task::none()
            }
            AnnoObjectMsg::ScaleAddOk => {
                // The ticked scales go to every edited object lacking them,
                // in the drawing's list order.
                let ticked = self.anno_scale.anno_object_scale.adding.take().unwrap_or_default();
                let order = self.tabs[self.active_tab].scene.scale_names_in_list_order();
                for name in order
                    .iter()
                    .filter(|name| ticked.iter().any(|t| t.eq_ignore_ascii_case(name)))
                {
                    for (_, scales) in &mut self.anno_scale.anno_object_scale.staged {
                        if !scales.iter().any(|s| s.eq_ignore_ascii_case(name)) {
                            scales.push(name.clone());
                        }
                    }
                }
                Task::none()
            }
            AnnoObjectMsg::ScaleOk => {
                self.apply_anno_object_scale();
                self.close_active_modal();
                Task::none()
            }
            AnnoObjectMsg::ScaleToggle(name) => {
                let i = self.active_tab;
                let Some(entity) = self.anno_scale.anno_object_scale_target else {
                    self.command_line.push_info(
                        crate::t!("Select one object first, then run OBJECTSCALE.").as_ref(),
                    );
                    return Task::none();
                };
                if self.tabs[i].scene.is_layer_locked(entity) {
                    self.command_line
                        .push_info(crate::t!("The object is on a locked layer.").as_ref());
                    return Task::none();
                }
                if let Some(sh) = self.tabs[i].scene.scale_handle_ensuring(&name) {
                    self.push_undo_snapshot(i, "OBJECTSCALE");
                    let mut targets = vec![entity];
                    targets.extend(self.anno_scale.anno_object_scale_extra.iter().copied());
                    targets.retain(|handle| !self.tabs[i].scene.is_layer_locked(*handle));
                    let doc = &mut self.tabs[i].scene.session.document;
                    let has = |doc: &document::Document, handle| {
                        crate::scene::annotative::object_scale_memberships(doc, handle)
                            .iter()
                            .any(|(_, h)| *h == sh)
                    };
                    // A scale every object has is taken off them all (none
                    // loses its last scale); otherwise the others get it.
                    let all = targets.iter().all(|handle| has(doc, *handle));
                    for handle in &targets {
                        if all {
                            if crate::scene::annotative::object_scale_memberships(doc, *handle)
                                .len()
                                > 1
                            {
                                crate::scene::annotative::remove_annotation_context_for_scale(
                                    doc, *handle, sh,
                                );
                            }
                        } else if !has(doc, *handle) {
                            crate::scene::annotative::create_annotation_context(doc, *handle, sh);
                        }
                    }
                    self.tabs[i].dirty = true;
                    let changes: Vec<_> = targets
                        .iter()
                        .map(|handle| (*handle, crate::scene::ChangeKind::Modified))
                        .collect();
                    self.tabs[i].scene.bump_entities(&changes);
                    self.invalidate_property_targets(i, &targets);
                    self.refresh_properties();
                } else {
                    self.command_line
                        .push_info(crate::tf!("Unknown annotation scale '{name}'.").as_ref());
                }
                Task::none()
            }
            // `State::edit` applied the rest.
            _ => Task::none(),
        }
    }

    /// Up or Down in the Annotation Object Scale list, Shift to extend the
    /// selection; the list scrolls to keep the reached scale in view.
    pub(in crate::app) fn anno_object_arrow(
        &mut self,
        direction: crate::ui::messages::ArrowKey,
        shift: bool,
    ) -> Task<Message> {
        let Some((row, count)) = self.anno_scale.anno_object_scale.arrow(direction, shift) else {
            return Task::none();
        };
        let Some(view) = self.anno_scale.anno_object_scale.list_view.as_mut() else {
            return Task::none();
        };
        let Some(offset) = view.offset_for_row(row, count) else {
            return Task::none();
        };
        // Known at once, for the next key before the list reports back.
        view.offset = offset;
        iced::widget::operation::scroll_to(
            crate::ui::style::anno_object_scale::scale_list_id(),
            iced::widget::scrollable::AbsoluteOffset { x: 0.0, y: offset },
        )
    }
}

// ── missing_fonts ──
// How the application handles `MissingFontsMsg`, the messages of `crate::ui::window::missing_fonts`.

impl OpenCADStudio {
    pub(super) fn update_missing_fonts(&mut self, msg: MissingFontsMsg) -> Task<Message> {
        match msg {
            MissingFontsMsg::SourceChanged(url) => {
                self.missing_fonts_ui.font_source_input = url;
                Task::none()
            }
            MissingFontsMsg::Download => {
                if self.missing_fonts_ui.missing_fonts_downloading {
                    return Task::none();
                }
                // Remember the source across sessions — and across drawings.
                let source = self.missing_fonts_ui.font_source_input.trim().to_string();
                if self.prefs.font_source_url != source {
                    self.prefs.font_source_url = source.clone();
                    self.save_config();
                }
                let fonts = self.missing_fonts_ui.missing_fonts.clone().unwrap_or_default();
                if fonts.is_empty() {
                    return Task::none();
                }
                self.missing_fonts_ui.missing_fonts_downloading = true;
                Task::perform(
                    async move {
                        let source = crate::io::font_repo::FontSource::from_url(&source);
                        crate::io::font_repo::download_fonts(&fonts, &source)
                    },
                    |v0| Message::MissingFonts(MissingFontsMsg::Result(v0)),
                )
            }
            MissingFontsMsg::Dismiss => {
                if self.missing_fonts_ui.missing_fonts_downloading {
                    return Task::none();
                }
                for name in self.missing_fonts_ui.missing_fonts.take().unwrap_or_default() {
                    self.missing_fonts_ui.suppressed_missing_fonts
                        .insert(crate::io::font_repo::font_key(&name));
                }
                self.missing_fonts_ui.missing_fonts_path = None;
                self.close_active_modal();
                // Later drawings list their missing fonts on the command line.
                if std::mem::take(&mut self.missing_fonts_ui.missing_fonts_silence) {
                    self.prefs.check_missing_fonts = false;
                    self.persist_settings_if_changed();
                }
                Task::none()
            }
            MissingFontsMsg::Silence(on) => {
                self.missing_fonts_ui.missing_fonts_silence = on;
                Task::none()
            }
            MissingFontsMsg::Result(result) => {
                self.missing_fonts_ui.missing_fonts_downloading = false;
                match result {
                    Ok(pairs) if pairs.is_empty() => {
                        let unavailable = self.missing_fonts_ui.missing_fonts.take().unwrap_or_default();
                        for name in &unavailable {
                            self.missing_fonts_ui.suppressed_missing_fonts
                                .insert(crate::io::font_repo::font_key(name));
                        }
                        self.missing_fonts_ui.missing_fonts_path = None;
                        self.close_active_modal();
                        self.command_line.push_warning(crate::t!(
                            "None of the requested fonts are available from the selected source. Substitute fonts remain active; this notice will not repeat during this session."
                        ).as_ref());
                    }
                    Ok(pairs) => {
                        let requested = self.missing_fonts_ui.missing_fonts.take().unwrap_or_default();
                        let downloaded: rustc_hash::FxHashSet<String> = pairs
                            .iter()
                            .map(|(name, _)| crate::io::font_repo::font_key(name))
                            .collect();
                        let unavailable: Vec<String> = requested
                            .into_iter()
                            .filter(|name| {
                                !downloaded.contains(&crate::io::font_repo::font_key(name))
                            })
                            .collect();
                        for name in &unavailable {
                            self.missing_fonts_ui.suppressed_missing_fonts
                                .insert(crate::io::font_repo::font_key(name));
                        }
                        for (name, path) in &pairs {
                            self.command_line.push_output(
                                crate::tf!(
                                    "FONT  Downloaded {name} → {path}",
                                    path = path.display()
                                )
                                .as_ref(),
                            );
                        }
                        if !unavailable.is_empty() {
                            self.command_line.push_info(crate::tf!(
                                "FONT  Not available from the selected source: {fonts}. Substitute fonts remain active.",
                                fonts = unavailable.join(", ")
                            ).as_ref());
                        }
                        // The downloaded files change glyph resolution for the
                        // whole drawing — reload it through the standard open
                        // pipeline so every wire is rebuilt with the real fonts.
                        let path = self.missing_fonts_ui.missing_fonts_path.take();
                        self.close_active_modal();
                        if let Some(path) = path {
                            return Task::done(Message::FileOpen(FileOpenMsg::OpenExternal(path)));
                        }
                        self.command_line.push_info(
                            crate::t!("Save and reopen the drawing to apply the new fonts.")
                                .as_ref(),
                        );
                    }
                    Err(e) => {
                        // Keep the prompt open: the user can correct a custom
                        // source or retry a transient network failure.
                        self.command_line
                            .push_error(crate::tf!("Font download failed: {e}").as_ref());
                    }
                }
                Task::none()
            }
        }
    }
}

// ── clipboard ──
// How the application handles `ClipboardMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_clipboard(&mut self, msg: ClipboardMsg) -> Task<Message> {
        match msg {
            // Ctrl+V. The MText editor and (on the web) the TEXT editor read the
            // system clipboard asynchronously — the only paste path that works
            // in the browser, where the synchronous clipboard the iced
            // text_input expects is empty. With no editor open, drawing objects
            // take priority and system text is used when that clipboard is empty.
            ClipboardMsg::PasteShortcut => self.on_paste_shortcut(),

            // A focused text input pastes text natively: another field keeps
            // Ctrl+V to itself, and the command line must not get the text a
            // second time. Copied objects still paste over the command line.
            // The paste shortcut already places the drawing's own copy; only
            // markup from another program is read back to come in as a picture.
            ClipboardMsg::PasteShortcutResolved(focus) => {
                use super::super::PasteFocus;
                if focus == PasteFocus::Field {
                    Task::none()
                } else if self.mtext_editor.is_none()
                    && self.tabs[self.active_tab].scene.session.selection_set.table_cells.is_none()
                    && self.adopt_foreign_dwg_clipboard()
                {
                    // Objects another program copied as a drawing (#5387);
                    // the command line's own paste of any text is undone.
                    if focus == PasteFocus::CommandLine {
                        self.command_line.input.clear();
                    }
                    self.update(Message::Command("PASTECLIP".to_string()))
                } else if self.mtext_editor.is_none()
                    && self.tabs[self.active_tab].scene.session.selection_set.table_cells.is_some()
                {
                    // Selected cells take the clipboard text; the command
                    // line's own paste of it is undone.
                    if focus == PasteFocus::CommandLine {
                        self.command_line.input.clear();
                    }
                    #[cfg(target_arch = "wasm32")]
                    return Task::perform(
                        crate::sys::read_clipboard_text(),
                        |v0| Message::Table(TableMsg::CellsPaste(v0)),
                    );
                    #[cfg(not(target_arch = "wasm32"))]
                    iced::clipboard::read_text().map(|result| {
                        Message::Table(TableMsg::CellsPaste(result.ok().map(|text| (*text).clone())))
                    })
                } else if !self.copied.clipboard.is_empty()
                    && self.copied.own_copy.may_be_gone(self.copied.system_clipboard_hash)
                {
                    // Text copied in another program since the drawing's own
                    // copy is what the user means to paste. (#4687, #6031)
                    let (own, copied) = (self.copied.own_copy, self.copied.system_clipboard_hash);
                    let decide = move |text: Option<String>| match text {
                        Some(text)
                            if !text.is_empty()
                                && own.is_other(copied, Self::clipboard_text_hash(&text)) =>
                        {
                            if focus == PasteFocus::CommandLine {
                                Message::Noop
                            } else {
                                Message::Clipboard(ClipboardMsg::SystemClipboardPaste(
                                    super::super::SystemClipboardText::Text(text),
                                ))
                            }
                        }
                        _ => Message::Command("PASTECLIP".to_string()),
                    };
                    #[cfg(target_arch = "wasm32")]
                    return Task::perform(crate::sys::read_clipboard_text(), decide);
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        // No text at all: the clipboard holds the drawing's
                        // copy (written as SVG, not text) or something else,
                        // such as a screenshot. An image is pasted; only when
                        // there is none does the drawing's own copy come in.
                        let folder = self.pasted_image_folder();
                        iced::clipboard::read_text().then(move |text| {
                            match text.ok().map(|text| (*text).clone()) {
                                Some(text) if !text.is_empty() => Task::done(decide(Some(text))),
                                _ => Self::clipboard_image_or(
                                    folder.clone(),
                                    Message::Command("PASTECLIP".to_string()),
                                ),
                            }
                        })
                    }
                } else if !self.copied.clipboard.is_empty() {
                    self.update(Message::Command("PASTECLIP".to_string()))
                } else if focus == PasteFocus::CommandLine
                    && self.tabs[self.active_tab].active_cmd.is_none()
                    && !self.dyn_capturing()
                {
                    // The empty command line took the whole paste natively:
                    // with no command running, it is text for the drawing
                    // (#5070). Typed before it, it stays command input.
                    let typed = self.command_line.input.clone();
                    #[cfg(target_arch = "wasm32")]
                    return Task::perform(crate::sys::read_clipboard_text(), move |text| match text {
                        Some(text) if !text.is_empty() && text == typed => Message::Clipboard(
                            ClipboardMsg::SystemClipboardPaste(super::super::SystemClipboardText::Text(text)),
                        ),
                        _ => Message::Noop,
                    });
                    #[cfg(not(target_arch = "wasm32"))]
                    iced::clipboard::read_text().map(move |text| match text.ok() {
                        Some(text) if !text.is_empty() && *text == typed => Message::Clipboard(
                            ClipboardMsg::SystemClipboardPaste(super::super::SystemClipboardText::Text(
                                (*text).clone(),
                            )),
                        ),
                        _ => Message::Noop,
                    })
                } else if focus == PasteFocus::CommandLine
                    && !(self.dyn_capturing()
                        && self.text_inline.is_none()
                        && !self.mtext_editor.as_ref().is_some_and(|e| e.show_preview))
                {
                    // The command line pasted it natively. While dynamic input
                    // holds the keystrokes the field is read-only, so the
                    // text is read here and typed in as rows. (#1883)
                    Task::none()
                } else {
                    self.read_system_clipboard_for_paste()
                }
            }
            ClipboardMsg::OwnCopyText(text) => {
                self.copied.own_copy = super::super::system_clipboard::OwnCopy::Text(text);
                Task::none()
            }
            ClipboardMsg::PasteAsHyperlink(text) => self.paste_as_hyperlink(text),
            ClipboardMsg::PasteSpecial(text, picture, link) => {
                let i = self.active_tab;
                let waiting = self.tabs[i]
                    .active_cmd
                    .as_ref()
                    .is_some_and(|command| command.name() == "PASTESPEC");
                if !waiting {
                    return Task::none();
                }
                let text = text.filter(|text| !text.trim().is_empty());
                let nothing = text.is_none() && picture.is_none() && link.is_none();
                if nothing && self.copied.clipboard.is_empty() {
                    // Nothing to paste in any format.
                    self.tabs[i].active_cmd = None;
                    self.command_line
                        .push_error(crate::tr!("clipboard", "no-supported-content").as_ref());
                    return Task::none();
                }
                // Every format is known now: ask for one of them.
                let command = self.paste_special_command(i, text.as_deref(), link, picture);
                self.command_line.push_info(&command.prompt());
                self.tabs[i].active_cmd = Some(command);
                self.push_ucs_to_cmd(i);
                Task::none()
            }
            ClipboardMsg::SystemClipboardPaste(result) => {
                use super::super::SystemClipboardText as Text;

                match result {
                    // SVG markup (from another program, or another OCS)
                    // comes in as drawing, placed by the insertion prompts.
                    Text::Text(text)
                        if text.trim_start().starts_with('<') && text.contains("<svg") =>
                    {
                        self.paste_svg_text(self.active_tab, text)
                    }
                    Text::Text(text)
                        if self.tabs[self.active_tab].active_cmd.is_none()
                            && (self.command_line.input.trim().is_empty()
                                || self.command_line.input == text) =>
                    {
                        self.command_line.input.clear();
                        // No command running: another program's text comes
                        // in as MTEXT at a picked point, as PASTESPEC Text
                        // places it (#5070).
                        let i = self.active_tab;
                        let mut command = self.paste_special_command(i, Some(&text), None, None);
                        let _ = command.on_text_input("T");
                        self.command_line.push_info(&command.prompt());
                        self.tabs[i].active_cmd = Some(command);
                        self.push_ucs_to_cmd(i);
                        Task::none()
                    }
                    Text::Text(text) => {
                        // As if typed: rows submit one after another.
                        let typed = format!("{}{text}", self.command_line.input);
                        Task::batch([
                            self.update(Message::CommandInput(typed)),
                            self.focus_cmd_input(),
                        ])
                    }
                    Text::EmptyOrUnsupported => {
                        // No text — the clipboard may still hold an IMAGE (a
                        // pasted screenshot). Read it and attach it the way the
                        // IMAGE command's pick does; only when that also finds
                        // nothing does the unsupported-content error surface.
                        self.read_system_clipboard_image()
                    }
                    Text::Unavailable => {
                        self.command_line
                            .push_error(crate::tr!("clipboard", "unavailable").as_ref());
                        Task::none()
                    }
                    Text::Occupied => {
                        self.command_line
                            .push_error(crate::tr!("clipboard", "occupied").as_ref());
                        Task::none()
                    }
                    Text::ConversionFailed => {
                        self.command_line
                            .push_error(crate::tr!("clipboard", "conversion-failed").as_ref());
                        Task::none()
                    }
                }
            }
            // The clipboard-image fallback of a text-less paste either
            // attaches the image or falls back to the same error the text
            // path reports when nothing readable was on the clipboard.
            ClipboardMsg::SystemClipboardPasteImage(image) => match image {
                Some((name, bytes)) => self.paste_clipboard_image(name, bytes),
                None => {
                    self.command_line
                        .push_error(crate::tr!("clipboard", "no-supported-content").as_ref());
                    Task::none()
                }
            },
        }
    }
}

// ── control ──
// How the application handles `ControlMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_control(&mut self, msg: ControlMsg) -> Task<Message> {
        match msg {
            ControlMsg::Request(envelope) => {
                // Mirror the automation trail into the message list and the
                // Assistant pallet so the person at the screen can review what
                // clients asked and where it failed — the JSON reply alone
                // reaches only the caller. High-frequency polls are traffic,
                // not activity.
                let op = envelope.request["op"].as_str().unwrap_or("").to_owned();
                let substantive = !matches!(
                    op.as_str(),
                    "" | "state" | "hello" | "operation" | "events" | "capabilities"
                );
                let args_preview = if substantive {
                    mcp_args_preview(&envelope.request)
                } else {
                    String::new()
                };
                #[cfg(not(target_arch = "wasm32"))]
                let started = std::time::Instant::now();
                let (response, task) = self.control_request(envelope.request);
                let mut scroll_task = Task::none();
                if substantive {
                    let ok = response["ok"] != false;
                    if !ok {
                        let code = response["code"].as_str().unwrap_or("failed");
                        let detail = response["error"].as_str().unwrap_or("");
                        self.command_line
                            .push_error(&format!("automation {op}: {code} — {detail}"));
                    } else if matches!(
                        response["status"].as_str(),
                        Some("completed" | "cancelled" | "waiting_input")
                    ) && !matches!(
                        op.as_str(),
                        // These already narrate themselves in richer lines.
                        "user_select" | "getpoint" | "cancel"
                    ) {
                        self.command_line.push_info(&format!(
                            "automation {op}: {}",
                            response["status"].as_str().unwrap_or("")
                        ));
                    }
                    #[cfg(not(target_arch = "wasm32"))]
                    let ms = started.elapsed().as_millis() as u64;
                    #[cfg(target_arch = "wasm32")]
                    let ms = 0;
                    let result_preview = mcp_result_preview(&response);
                    scroll_task = self.palettes.assistant.record_mcp_call(
                        &op,
                        args_preview,
                        ok,
                        ms,
                        result_preview,
                    );
                }
                envelope.reply.send(response);
                Task::batch([task, scroll_task])
            }
            ControlMsg::Step(id, message) => self.control_step(id, *message),
            ControlMsg::TaskDone(id) => {
                self.control_task_done(&id);
                Task::none()
            }
            ControlMsg::Screenshot(path, screenshot) => {
                self.control_screenshot(path, screenshot);
                Task::none()
            }
            ControlMsg::OffscreenCaptureDone(result) => {
                self.control_offscreen_capture_done(result);
                Task::none()
            }
            ControlMsg::CaptureFrame { redrew } => self.on_control_capture_frame(redrew),
            ControlMsg::DialogInspected(result) => {
                self.set_control_result(result);
                Task::none()
            }
            ControlMsg::Toggle => {
                self.control.enabled = !self.control.enabled;
                self.control.start_enabled = self.control.enabled;
                self.persist_settings_if_changed();
                Task::none()
            }
            ControlMsg::CopySetup => {
                let (config, add_line) = mcp_client_setup();
                self.command_line
                    .push_info(crate::t!("MCP client setup copied to the clipboard").as_ref());
                for line in add_line.lines().chain(config.lines()) {
                    self.command_line.push_info(line);
                }
                crate::sys::clipboard_write(config)
            }
        }
    }
}

// ── color_window ──
// How the application handles `ColorWindowMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_color_window(&mut self, msg: ColorWindowMsg) -> Task<Message> {
        match msg {
            ColorWindowMsg::OpenColorWindow(target, color) => {
                if matches!(
                    target,
                    crate::app::ColorPickTarget::GraphicAttributesLine
                        | crate::app::ColorPickTarget::GraphicAttributesSolid
                ) {
                    self.palettes.graphic_attributes.open_menu = None;
                }
                let (current, varies, name) = self.color_picker_current(&target, color);
                let mut picker = crate::ui::color_select::ColorPicker::new(target, current, varies);
                if !matches!(picker.target, crate::app::ColorPickTarget::Interface(_)) {
                    self.read_color_books();
                    let by_layer = self.color_picker_layer_color(&picker.target);
                    let tab = &self.tabs[self.active_tab];
                    picker = picker.with_drawing(
                        crate::ui::color_select::drawing_colors::collect(&tab.scene.session.document),
                        &tab.recent_colors,
                        std::sync::Arc::clone(&self.colors.color_books),
                        name,
                        by_layer,
                    );
                }
                self.colors.color_picker = Some(picker);
                self.modal_frame.modal_offset = iced::Vector::ZERO;
                self.style_dialogs.dsd.open_list = None;
                self.mleader_style_dialog.mls_color_open = None;
                self.table_style_dialog.ts_color_open = None;
                self.ribbon.close_dropdown();

                let i = self.active_tab;
                self.tabs[i].properties.color_picker_open = false;
                self.tabs[i].properties.open_color_field = None;
                self.tabs[i].layers.color_picker_row = None;

                Task::none()
            }
            ColorWindowMsg::CloseColorPicker => {
                self.colors.color_picker = None;
                Task::none()
            }
            ColorWindowMsg::ColorWindowPick(color, name) => {
                // Interface colours are not drawing colours: keep them out of
                // the recent list.
                if !matches!(
                    self.colors.color_picker.as_ref().map(|picker| &picker.target),
                    Some(crate::app::ColorPickTarget::Interface(_))
                ) {
                    self.note_recent_color(color);
                }
                self.on_color_window_pick(color, name)
            }
            ColorWindowMsg::ColorBookLoaded(Ok(book)) => {
                // A book loaded again replaces the earlier copy.
                let index = crate::ui::color_select::book::add_or_replace(
                    std::sync::Arc::make_mut(&mut self.colors.color_books),
                    book,
                );
                if let Some(picker) = self.colors.color_picker.as_mut() {
                    picker.show_book(std::sync::Arc::clone(&self.colors.color_books), index);
                }
                Task::none()
            }
            ColorWindowMsg::ColorBookLoaded(Err(error)) => {
                if let Some(picker) = self.colors.color_picker.as_mut().filter(|_| error != "Cancelled") {
                    picker.set_status(error);
                }
                Task::none()
            }
        }
    }
}

// ── table ──
// How the application handles `TableMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_table(&mut self, msg: TableMsg) -> Task<Message> {
        match msg {
            TableMsg::InsertStyle(value) => self.on_table_insert_style(value),
            TableMsg::InsertManageStyles => {
                let task = self.update(Message::TableStyle(TableStyleMsg::DialogOpen));
                self.table_style_manager.tablestyle_parent_table = true;
                task
            }
            TableMsg::InsertField(field) => self.on_table_insert_field(field),
            TableMsg::InsertApply => self.on_table_insert_apply(),
            TableMsg::CellsPaste(text) => {
                let Some(text) = text else {
                    return Task::none();
                };
                // Copied objects leave their picture's markup on the
                // clipboard: they come in as objects, not as cell text.
                if !self.copied.clipboard.is_empty()
                    && self.copied.system_clipboard_hash == Some(Self::clipboard_text_hash(&text))
                {
                    return Task::done(Message::Command("PASTECLIP".to_string()));
                }
                self.paste_into_table_cells(&text);
                Task::none()
            }
            TableMsg::RowPick(idx) => {
                if let Some(popup) = self.table_edit_ui.table_popup.take() {
                    if popup.lookup {
                        self.apply_lookup_choice(popup.insert_handle, idx);
                    } else {
                        self.apply_table_row(popup.insert_handle, idx);
                    }
                }
                Task::none()
            }
            // ── In-place MText editor ───────────────────────────────────
            TableMsg::EditorClick(point) => self.table_editor_click(point),
            TableMsg::ColorMore(field) => {
                self.table_style_dialog.ts_color_open = if self.table_style_dialog.ts_color_open == Some(field) {
                    None
                } else {
                    Some(field)
                };
                Task::none()
            }
        }
    }
}

// ── alias ──
// How the application handles `AliasMsg`, the messages of `crate::ui::window::alias_editor`.

impl OpenCADStudio {
    pub(super) fn update_alias(&mut self, msg: AliasMsg) -> Task<Message> {
        let task = self.update_alias_effect(msg);
        self.autosave_cui_aliases();
        task
    }

    /// Customize User Interface saves as it goes: the alias rows are applied
    /// once nothing is half done (a new row without alias or command waits,
    /// an alias used twice waits until one of them changes).
    fn autosave_cui_aliases(&mut self) {
        if !self.dialog_open(super::super::ModalKind::RibbonCustomize)
            || !self
                .menus
                .ribbon_customize
                .as_ref()
                .is_some_and(|state| state.aliases_loaded)
        {
            return;
        }
        self.finish_pending_alias_add();
        let mut seen = rustc_hash::FxHashSet::default();
        let twice = self.alias_editor.alias_editor_rows.iter().any(|(alias, _)| {
            let alias = alias.trim().to_uppercase();
            !alias.is_empty() && !seen.insert(alias)
        });
        if !twice && self.alias_editor_dirty() {
            self.apply_alias_editor_rows();
        }
    }

    fn update_alias_effect(&mut self, msg: AliasMsg) -> Task<Message> {
        use crate::ui::window::alias_editor::AliasEffect;
        match self.alias_editor.update(msg) {
            AliasEffect::None => Task::none(),
            // ALIASEDIT and Options lead to the Command aliases page of
            // Customize User Interface.
            AliasEffect::Open if !cfg!(test) => {
                self.open_cui_aliases_page();
                Task::none()
            }
            AliasEffect::Export => {
                let pgp = crate::app::alias::to_pgp(&self.command_aliases);
                #[cfg(not(target_arch = "wasm32"))]
                {
                    Task::perform(
                        async move {
                            let handle = crate::sys::FileDialog::new()
                                .add_filter(crate::t!("Command aliases (*.pgp)").as_ref(), &["pgp"])
                                .set_file_name("ocad.pgp")
                                .save_file()
                                .await?;
                            let path = handle.path().to_path_buf();
                            Some(
                                std::fs::write(&path, pgp)
                                    .map(|_| path.display().to_string())
                                    .map_err(|e| e.to_string()),
                            )
                        },
                        |result| Message::Alias(AliasMsg::EditorExported(result)),
                    )
                }
                #[cfg(target_arch = "wasm32")]
                {
                    let _ = pgp;
                    Task::none()
                }
            }
            AliasEffect::Exported(result) => {
                match result {
                    Some(Ok(path)) => self
                        .command_line
                        .push_info(crate::tf!("Aliases exported to {}", path).as_ref()),
                    Some(Err(error)) => self.command_line.push_error(&format!("PGP: {error}")),
                    None => {}
                }
                Task::none()
            }
            AliasEffect::Open => {
                // Seed the working buffer from the current table, sorted by alias
                // so the list is stable and diffable.
                let mut rows: Vec<(String, String)> = self
                    .command_aliases
                    .iter()
                    .map(|(a, c)| (a.clone(), c.clone()))
                    .collect();
                rows.sort_by(|a, b| a.0.cmp(&b.0));
                self.alias_editor = crate::ui::window::alias_editor::AliasEditor {
                    alias_editor_rows: rows,
                    ..Default::default()
                };
                self.active_modal = Some(super::super::ModalKind::Aliases);
                iced::widget::operation::focus(iced::widget::Id::new(crate::ui::window::alias_editor::SEARCH_ID))
            }
            AliasEffect::PickImport => Task::perform(
                async {
                    let handle = crate::sys::FileDialog::new()
                        .add_filter(crate::t!("Command aliases (*.pgp)").as_ref(), &["pgp"])
                        .add_filter("Excel (*.xlsx)", &["xlsx"])
                        .pick_file()
                        .await?;
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        Some(std::fs::read(handle.path()).map_err(|e| e.to_string()))
                    }
                    #[cfg(target_arch = "wasm32")]
                    {
                        Some(Ok(handle.read().await))
                    }
                },
                |v0| Message::Alias(AliasMsg::EditorImported(v0)),
            ),
            AliasEffect::Imported(result) => {
                // A picker can finish after the modal was dismissed.
                if self.active_modal == Some(super::super::ModalKind::Aliases)
                    || self.dialog_open(super::super::ModalKind::RibbonCustomize)
                {
                    match result {
                        Some(Ok(bytes)) => self.import_alias_pgp(&bytes),
                        Some(Err(error)) => self.command_line.push_error(&format!("PGP: {error}")),
                        None => {}
                    }
                }
                Task::none()
            }
            AliasEffect::FinishDraft => {
                // The check button: finish the addition (keep the row in the
                // working table) without applying it.
                self.finish_pending_alias_add();
                Task::none()
            }
            AliasEffect::Apply { close } => {
                self.finish_alias_editor();
                if close {
                    self.close_active_modal();
                }
                Task::none()
            }
            AliasEffect::ResetToDefaults => {
                self.reset_aliases_to_defaults();
                self.command_line.push_info(
                    crate::tf!("{} alias(es) applied.", self.command_aliases.len()).as_ref(),
                );
                Task::none()
            }
            AliasEffect::Close => {
                self.close_active_modal();
                Task::none()
            }
        }
    }
}

// ── shortcut ──
// How the application handles `ShortcutMsg`, the messages of `crate::ui::window::shortcuts`.

impl OpenCADStudio {
    pub(super) fn update_shortcut(&mut self, msg: ShortcutMsg) -> Task<Message> {
        // Typing on the Keyboard shortcuts page takes Up and Down back from
        // its list.
        if matches!(
            msg,
            ShortcutMsg::EditorInput { .. } | ShortcutMsg::EditorFilter(_)
        ) {
            if let Some(window) = self.menus.ribbon_customize.as_mut() {
                window.keys_off();
            }
        }
        let task = self.update_shortcut_effect(msg);
        self.autosave_cui_keys();
        task
    }

    /// Customize User Interface saves as it goes: a finished keys table is
    /// applied at once. A draft row, a key being captured or a key used
    /// twice waits (the footer says so) until it is resolved.
    fn autosave_cui_keys(&mut self) {
        let editor = &self.shortcut_editor;
        if !self.dialog_open(super::super::ModalKind::RibbonCustomize)
            || editor.shortcut_pending_add
            || editor.shortcut_capture_row.is_some()
            || !self.shortcut_editor_dirty()
        {
            return;
        }
        let mut seen = rustc_hash::FxHashSet::default();
        let twice = editor.shortcut_editor_rows.iter().any(|(key, _)| {
            let key = crate::ui::window::shortcuts::normalize_key(key);
            !key.is_empty() && !seen.insert(key)
        });
        if !twice {
            self.apply_shortcut_editor_rows();
        }
    }

    fn update_shortcut_effect(&mut self, msg: ShortcutMsg) -> Task<Message> {
        use crate::ui::window::shortcuts::ShortcutEffect;
        match self.shortcut_editor.update(msg) {
            ShortcutEffect::None => Task::none(),
            ShortcutEffect::FocusCommand(idx) => {
                // The box keeps the caret where the typed prefix ended; put
                // it after the picked name (and keep the box focused after a
                // mouse pick) so typing continues at the end.
                let id = crate::ui::window::shortcuts::command_input_id(idx);
                Task::batch([
                    iced::widget::operation::focus(id.clone()),
                    iced::widget::operation::move_cursor_to_end(id),
                ])
            }
            ShortcutEffect::Close => {
                if !self.dialog_open(super::super::ModalKind::RibbonCustomize) {
                    self.close_active_modal();
                }
                Task::none()
            }
            ShortcutEffect::Apply { close } => {
                self.finish_shortcut_editor();
                // Customize User Interface stays open: its keys page applies
                // in place.
                if close && !self.dialog_open(super::super::ModalKind::RibbonCustomize) {
                    self.close_active_modal();
                }
                Task::none()
            }
            ShortcutEffect::FinishDraft => {
                // The check button: finish the addition (keep the row in the
                // working table) without applying it.
                self.finish_pending_add();
                Task::none()
            }
            ShortcutEffect::PickImport => Task::perform(
                async {
                    let handle = crate::sys::FileDialog::new()
                        .add_filter(
                            crate::t!("Shortcut lists (*.xlsx, *.csv, *.txt)").as_ref(),
                            &["xlsx", "csv", "txt"],
                        )
                        .pick_file()
                        .await?;
                    #[cfg(not(target_arch = "wasm32"))]
                    let bytes = std::fs::read(handle.path()).map_err(|e| e.to_string());
                    #[cfg(target_arch = "wasm32")]
                    let bytes: Result<Vec<u8>, String> = Ok(handle.read().await);
                    Some(bytes)
                },
                |v0| Message::Shortcut(ShortcutMsg::EditorImported(v0)),
            ),
            ShortcutEffect::Imported(result) => {
                // A picker can finish after the modal was dismissed.
                if self.dialog_open(super::super::ModalKind::Shortcuts)
                    || self.dialog_open(super::super::ModalKind::RibbonCustomize)
                {
                    match result {
                        Some(Ok(bytes)) => self.import_shortcut_rows(&bytes),
                        Some(Err(e)) => self.command_line.push_error(
                            crate::tf!("Shortcuts: cannot read the file: {e}").as_ref(),
                        ),
                        None => {}
                    }
                }
                Task::none()
            }
            ShortcutEffect::ResetToDefaults => {
                self.reset_shortcuts_to_defaults();
                self.command_line.push_info(
                    crate::tf!("{} shortcut(s) applied.", self.shortcut_editor.shortcut_bindings.len()).as_ref(),
                );
                Task::none()
            }
            ShortcutEffect::Pressed(key) => {
                if key == "SPACE" && self.cycle_lasso_mode() {
                    return Task::none();
                }
                // Literal spaces (the `>` toggle, or a line starting with `>`
                // or `(`) keep Space in the line whatever SPACE is bound to,
                // e.g. FINALIZE. (#4769)
                if key == "SPACE"
                    && self.command_line.allows_literal_spaces()
                    && self.text_entry_mode() == crate::app::TextEntryMode::Command
                {
                    return self.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Space));
                }
                // SPACE bound to FINALIZE ends a prompt as Enter does, but at
                // a hot grip it is still the key for the next mode (#5060).
                if key == "SPACE"
                    && self.text_entry_mode() == crate::app::TextEntryMode::Command
                    && self
                        .shortcut_editor
                        .shortcut_bindings
                        .get("SPACE")
                        .is_some_and(|action| action == "FINALIZE")
                {
                    if let Some(task) = self.grip_mode_space() {
                        return task;
                    }
                }
                if key == "ESCAPE" && self.cancel_layer_manager_edit() {
                    return Task::none();
                }
                if self.mtext_navigation_key(&key) {
                    return Task::none();
                }
                if let Some(task) = self.mtext_editing_key(&key) {
                    return task;
                }
                if self.table_cell_line_break(&key) {
                    return Task::none();
                }
                if let Some(task) = self.layer_manager_key(&key) {
                    return task;
                }
                if let Some(task) = self.xref_manager_key(&key) {
                    return task;
                }
                if let Some(task) = self.quick_calc_shortcut(&key) {
                    return task;
                }
                self.run_shortcut(&key)
            }
        }
    }
}

// ── drafting ──
// How the application handles `DraftingMsg`, the messages of `crate::ui::window::drafting_settings`.

impl OpenCADStudio {
    pub(super) fn update_drafting(&mut self, msg: DraftingMsg) -> Task<Message> {
        use crate::ui::window::drafting_settings::DraftingSettingsState;
        let Some(msg) =
            DraftingSettingsState::edit(self.drafting_settings.drafting_settings_state.as_mut(), msg)
        else {
            return Task::none();
        };
        match msg {
            DraftingMsg::SettingsApply => {
                if self.apply_drafting_settings() {
                    self.drafting_settings.drafting_settings_saved = self.drafting_settings.drafting_settings_state.clone();
                    self.persist_settings_if_changed();
                }
                Task::none()
            }
            DraftingMsg::SettingsOk => {
                if self.apply_drafting_settings() {
                    self.drafting_settings.drafting_settings_saved = self.drafting_settings.drafting_settings_state.clone();
                    self.drafting_settings.drafting_settings_close_confirm = false;
                    self.persist_settings_if_changed();
                    self.close_active_modal();
                }
                Task::none()
            }
            DraftingMsg::SettingsClose => {
                if !self.drafting_settings.drafting_settings_close_confirm && self.drafting_settings_dirty() {
                    self.drafting_settings.drafting_settings_close_confirm = true;
                    return Task::none();
                }
                self.drafting_settings.drafting_settings_close_confirm = false;
                self.close_active_modal();
                Task::none()
            }
            DraftingMsg::SettingsCloseDiscard => {
                self.drafting_settings.drafting_settings_close_confirm = false;
                self.close_active_modal();
                Task::none()
            }
            DraftingMsg::SettingsCloseKeep => {
                self.drafting_settings.drafting_settings_close_confirm = false;
                Task::none()
            }
            DraftingMsg::ResetDraftingRotation => {
                self.prefs.snap_angle_deg = 0.0;
                let i = self.active_tab;
                if self.tabs[i].active_ucs.is_some() {
                    self.tabs[i].active_ucs = None;
                    self.commit_active_ucs_change(i, "UCS");
                    self.tabs[i].scene.epochs.camera_generation += 1;
                }
                self.command_line
                    .push_output(crate::t!("Drafting rotation reset to World at 0°.").as_ref());
                self.persist_settings_if_changed();
                Task::none()
            }
            DraftingMsg::OpenDraftingSettings(tab) => {
                let task = if self.focus_dialog(super::super::ModalKind::DraftingSettings) {
                    Task::none()
                } else {
                    self.update(Message::StatusBar(StatusBarMsg::ToggleSnapPopup))
                };
                if let Some(state) = &mut self.drafting_settings.drafting_settings_state {
                    state.active_tab = tab;
                }
                task
            }
            // The form edits went to the dialog's state above.
            _ => Task::none(),
        }
    }
}

fn truncate_preview(s: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i >= max_chars {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

fn mcp_args_preview(req: &serde_json::Value) -> String {
    let Some(obj) = req.as_object() else {
        return truncate_preview(&req.to_string(), 320);
    };
    let mut filtered = serde_json::Map::new();
    for (k, v) in obj {
        if !matches!(k.as_str(), "op" | "token" | "persistent" | "request_id") {
            filtered.insert(k.clone(), v.clone());
        }
    }
    if filtered.is_empty() {
        "{}".to_string()
    } else {
        truncate_preview(&serde_json::Value::Object(filtered).to_string(), 320)
    }
}

fn mcp_result_preview(response: &serde_json::Value) -> String {
    if response["ok"] == false {
        let code = response["code"].as_str().unwrap_or("failed");
        let detail = response["error"].as_str().unwrap_or("");
        return if detail.is_empty() {
            code.to_string()
        } else {
            truncate_preview(&format!("{code} — {detail}"), 320)
        };
    }
    if let Some(status) = response["status"].as_str() {
        return status.to_string();
    }
    truncate_preview(&response.to_string(), 320)
}
