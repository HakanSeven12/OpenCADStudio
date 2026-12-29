//! FIELD and the Field dialog behind the ƒ buttons of the attribute
//! definition dialogs.

use crate::app::{Message, OpenCADStudio};
use crate::command::CadCommand;
use crate::modules::annotate::field_cmd::{
    FieldObjectPickCommand, FieldPlaceCommand, FieldTablePickCommand,
};
use crate::ui::window::field_dialog::{
    fields_of, nav_props, object_properties, typed_object_ids, FieldDialogMsg, FieldDialogState,
    FieldTarget, DATE_FORMATS, NAMED_TYPES,
};
use iced::Task;

// The system variables answered here, for HELP, the `VAR` badge and
// `SETVAR ?` (`modules::registry::VariableNames`).
inventory::submit!(crate::modules::registry::VariableNames(|| vec!["FIELDEVAL"]));

/// The parameters of block `block` a placeholder field can read, in graph
/// node order: list label, `Parameter(N).Property` path and format.
fn placeholder_parameters(
    doc: &document::Document,
    block: &str,
) -> Vec<(String, String, &'static str)> {
    use document::objects::{DynamicBlockData as D, ObjectType};
    let Some(graph) = doc
        .block_records
        .get(block)
        .and_then(|record| crate::scene::block_authoring::listed_graph(doc, record.handle))
    else {
        return Vec::new();
    };
    let mut found: Vec<(i32, String, &'static str, &'static str)> = Vec::new();
    for object in doc.objects.values() {
        let mut add = |node: i32, label: &str, property: &'static str, format: &'static str| {
            if !label.is_empty() {
                found.push((node, label.to_owned(), property, format));
            }
        };
        match object {
            ObjectType::BlockVisibilityParameter(p) if p.owner == graph => {
                add(p.eval_node_id, &p.name, "VisibilityState", "")
            }
            ObjectType::DynamicBlock(o) if o.owner == graph => match &o.data {
                D::LinearParameter(p) => add(
                    p.parameter.parameter.element.eval.node_id,
                    &p.distance_name,
                    "UpdatedDistance",
                    "%lu6",
                ),
                D::PolarParameter(p) => {
                    let node = p.parameter.parameter.element.eval.node_id;
                    add(node, &p.distance_name, "UpdatedDistance", "%lu6");
                    add(node, &p.angle_name, "UpdatedAngle", "%au5");
                }
                D::RotationParameter(p) => add(
                    p.parameter.parameter.element.eval.node_id,
                    &p.angle_name,
                    "UpdatedAngle",
                    "%au5",
                ),
                D::XYParameter(p) => {
                    let node = p.parameter.parameter.element.eval.node_id;
                    add(node, &p.x_label, "UpdatedDistanceX", "%lu6");
                    add(node, &p.y_label, "UpdatedDistanceY", "%lu6");
                }
                D::PointParameter(p) => {
                    let node = p.parameter.parameter.element.eval.node_id;
                    add(node, &format!("{} X", p.position_name), "UpdatedX", "%lu6");
                    add(node, &format!("{} Y", p.position_name), "UpdatedY", "%lu6");
                }
                D::FlipParameter(p) => add(
                    p.parameter.parameter.element.eval.node_id,
                    &p.flip_label,
                    "UpdatedFlip",
                    "",
                ),
                D::LookupParameter(p) => add(
                    p.parameter.parameter.element.eval.node_id,
                    &p.lookup_name,
                    "lookupString",
                    "",
                ),
                D::AlignedConstraintParameter(p)
                | D::LinearConstraintParameter(p)
                | D::HorizontalConstraintParameter(p)
                | D::VerticalConstraintParameter(p) => add(
                    p.constraint.parameter.parameter.element.eval.node_id,
                    &p.expression_name,
                    "UpdatedDistance",
                    "%lu6",
                ),
                D::DiametricConstraintParameter(p) | D::RadialConstraintParameter(p) => add(
                    p.constraint.parameter.parameter.element.eval.node_id,
                    &p.expression_name,
                    "UpdatedDistance",
                    "%lu6",
                ),
                D::AngularConstraintParameter(p) => add(
                    p.constraint.parameter.parameter.element.eval.node_id,
                    &p.expression_name,
                    "UpdatedAngle",
                    "%au5",
                ),
                _ => {}
            },
            _ => {}
        }
    }
    found.sort_by_key(|(node, ..)| *node);
    found
        .into_iter()
        .map(|(node, label, property, format)| {
            (label, format!("Parameter({node}).{property}"), format)
        })
        .collect()
}

impl OpenCADStudio {
    pub(super) fn dispatch_field(&mut self, cmd: &str, i: usize) -> Option<Task<Message>> {
        match cmd {
            // FIELDEVAL — the events that update fields, kept in the drawing.
            cmd if cmd == "FIELDEVAL"
                || cmd.starts_with("FIELDEVAL ")
                || cmd.starts_with("SETVAR FIELDEVAL") =>
            {
                let value = cmd
                    .trim_start_matches("SETVAR ")
                    .trim_start_matches("FIELDEVAL")
                    .trim();
                let current = crate::entities::field::fieldeval(&self.tabs[i].scene.session.document);
                let ask = |app: &mut Self| {
                    app.command_line
                        .push_output(&crate::ui::command_line::value_prompt(
                            "FIELDEVAL",
                            &current,
                        ));
                    app.pending.pending_setvar = Some("FIELDEVAL".into());
                };
                match value.parse::<i32>() {
                    _ if value.is_empty() => ask(self),
                    Ok(n) if (0..=31).contains(&n) => {
                        if n != current {
                            self.push_undo_snapshot(i, "FIELDEVAL");
                            crate::io::set_drawing_variable(
                                &mut self.tabs[i].scene.session.document,
                                "FIELDEVAL",
                                &n.to_string(),
                            );
                            self.tabs[i].dirty = true;
                        }
                    }
                    _ => {
                        let (min, max) = (0, 31);
                        self.command_line.push_rejection(&crate::tf!(
                            "Requires an integer between {min} and {max}."
                        ));
                        ask(self);
                    }
                }
                Some(Task::none())
            }
            _ => None,
        }
    }

    /// The formula text for a picked table cell or cell range:
    /// `Table(%<\_ObjId H>%).B4` or `Table(%<\_ObjId H>%).Evaluate(Sum(A3:B5))`.
    fn table_cell_expression(&self, i: usize, parts: &[&str]) -> Option<String> {
        let function = *parts.first()?;
        let cell = |at: &[&str]| -> Option<(document::Handle, usize, usize)> {
            let handle = document::Handle::new(u64::from_str_radix(at.first()?, 16).ok()?);
            let point = glam::DVec3::new(
                at.get(1)?.parse().ok()?,
                at.get(2)?.parse().ok()?,
                at.get(3)?.parse().ok()?,
            );
            let document = &self.tabs[i].scene.session.document;
            let document::EntityType::Table(table) = document.get_entity(handle)? else {
                return None;
            };
            let hit = crate::modules::annotate::table_cmd::table_cell_at(table, None, point)?;
            Some((handle, hit.row, hit.column))
        };
        let name = |row: usize, column: usize| format!("{}{}", column_letters(column), row + 1);
        let (table, row, column) = cell(parts.get(1..5)?)?;
        if function == "Cell" {
            return Some(format!(
                "Table(%<\\_ObjId {:X}>%).{}",
                table.value(),
                name(row, column)
            ));
        }
        let (second_table, row2, column2) = cell(parts.get(5..9)?)?;
        if second_table != table {
            return None;
        }
        Some(format!(
            "Table(%<\\_ObjId {:X}>%).Evaluate({function}({}:{}))",
            table.value(),
            name(row.min(row2), column.min(column2)),
            name(row.max(row2), column.max(column2)),
        ))
    }

    /// Open the Field dialog for `target`.
    pub(in crate::app) fn open_field_dialog(&mut self, target: FieldTarget) {
        let mut state = FieldDialogState::new(target);
        state.set_number_format(&self.field_dialogs.field_number_format);
        if matches!(target, FieldTarget::AttdefDefault | FieldTarget::AttdefEdit) {
            state.placeholder_block = self.tabs[self.active_tab]
                .active_block_edit_session()
                .map(|session| session.block_name.clone());
            if let Some(block) = &state.placeholder_block {
                state.placeholder_parameters =
                    placeholder_parameters(&self.tabs[self.active_tab].scene.session.document, block);
            }
        }
        state.examples = DATE_FORMATS
            .iter()
            .map(|f| self.field_value(&format!("\\AcVar Date \\f \"{f}\""), &[]))
            .collect();
        if let Some(db) = self.sheet_sets.sheet_set.db() {
            let custom = document::sheet_set::custom_properties(db.sheet_set());
            let names = |flag: i32| {
                custom
                    .iter()
                    .filter(|(_, _, f)| f & flag != 0)
                    .map(|(n, _, _)| n.clone())
                    .collect()
            };
            state.ss_sheet_custom = names(document::sheet_set::CUSTOM_SHEET_PROP);
            state.ss_set_custom = names(document::sheet_set::CUSTOM_SHEET_SET_PROP);
            state.ss_set_name = db.name().to_string();
        }
        state.custom_properties = self.tabs[self.active_tab]
            .scene
            .session.document
            .summary_info
            .custom_properties
            .iter()
            .map(|(name, _)| name.clone())
            .collect();
        state.ss_sets = self.sheet_sets.sheet_set.sets.clone();
        state.ss_set = self.sheet_sets.sheet_set.current.unwrap_or(0);
        self.field_dialogs.field_dialog = Some(state);
        self.fill_named_objects();
        self.refresh_field_preview();
        self.active_modal = Some(crate::app::ModalKind::Field);
    }

    /// Open the Field dialog on the field text `host` is made of, so OK
    /// changes that field in place. False when `host` is not such a text.
    pub(in crate::app) fn open_field_edit(&mut self, host: document::Handle) -> bool {
        let i = self.active_tab;
        let Some((code, objects)) =
            crate::entities::field::whole_text_field(&self.tabs[i].scene.session.document, host)
        else {
            return false;
        };
        self.open_field_dialog_on(FieldTarget::EditText(host), &code, &objects);
        true
    }

    /// Open the Field dialog for `target` on the field `code` with its
    /// `objects`: its name, settings and the object property it reads.
    pub(in crate::app) fn open_field_dialog_on(
        &mut self,
        target: FieldTarget,
        code: &str,
        objects: &[document::Handle],
    ) {
        let i = self.active_tab;
        self.open_field_dialog(target);
        let document = &self.tabs[i].scene.session.document;
        if let Some(state) = self.field_dialogs.field_dialog.as_mut() {
            // An existing field shows its own format, not the remembered one.
            state.set_number_format(&Default::default());
            let property = state.seed_from_code(code, objects);
            let object = objects
                .first()
                .and_then(|handle| document.get_entity(*handle));
            if let (Some(property), Some(entity)) = (property, object) {
                let props = object_properties(entity);
                state.object = Some((
                    entity.common().handle,
                    crate::t!(crate::entities::names::ui_name(entity)).into_owned(),
                ));
                state.object_prop = props
                    .iter()
                    .copied()
                    .find(|known| known.eq_ignore_ascii_case(&property))
                    .or_else(|| props.first().copied());
                state.object_props = props;
            }
        }
        self.fill_named_objects();
        self.refresh_field_preview();
    }

    fn field_value(&self, code: &str, objects: &[document::Handle]) -> String {
        crate::entities::field::evaluate(
            &self.tabs[self.active_tab].scene.session.document,
            code,
            objects,
            self.field_preview_host(),
        )
        .unwrap_or_else(|| "----".to_string())
    }

    /// The entity a field being edited sits in: a cell formula reads the
    /// other cells of its table, so `B5` has a value in the preview.
    fn field_preview_host(&self) -> Option<document::Handle> {
        let target = |state: &FieldDialogState| match state.target {
            FieldTarget::TableCell(table, ..) => Some(table),
            FieldTarget::EditText(host) | FieldTarget::CellOperand(host) => Some(host),
            _ => None,
        };
        let state = self.field_dialogs.field_dialog.as_ref()?;
        match state.target {
            FieldTarget::FormulaOperand => self.field_dialogs.field_formula_parent.as_ref().and_then(target),
            _ => target(state),
        }
    }

    fn refresh_field_preview(&mut self) {
        let Some(state) = self.field_dialogs.field_dialog.as_ref() else {
            return;
        };
        let (code, objects) = state.code();
        let preview = if state.complete() {
            if state.name == "BlockPlaceholder" {
                // A placeholder shows its property name until a block reference resolves it.
                let (label, _, _) =
                    document::fields::BLOCK_PLACEHOLDER_PROPERTIES[state.placeholder_property];
                text_case(label, state.text_case)
            } else if state.name == "Formula" {
                // A formula that cannot be evaluated says why, instead of "----".
                let value = crate::entities::field::evaluate(
                    &self.tabs[self.active_tab].scene.session.document,
                    &code,
                    &objects,
                    self.field_preview_host(),
                );
                match value {
                    Some(shown) if shown != "####" => shown,
                    other => formula_problem(&state.formula, other.is_none()),
                }
            } else {
                self.field_value(&code, &objects)
            }
        } else {
            String::new()
        };
        let document = &self.tabs[self.active_tab].scene.session.document;
        if let Some(state) = self.field_dialogs.field_dialog.as_mut() {
            state.preview = preview;
            state.operand_labels = crate::ui::formula_input::operand_spans(&state.formula)
                .into_iter()
                .map(|span| operand_label(&state.formula[span], document))
                .collect();
        }
    }

    /// The names of the chosen named-object type, sorted.
    fn fill_named_objects(&mut self) {
        let Some(state) = self.field_dialogs.field_dialog.as_mut() else {
            return;
        };
        let document = &self.tabs[self.active_tab].scene.session.document;
        let mut names: Vec<(String, document::Handle)> = match NAMED_TYPES[state.named_type] {
            "Block" => document
                .block_records
                .iter()
                .filter(|b| !b.name.starts_with('*'))
                .map(|b| (b.name.clone(), b.handle))
                .collect(),
            "Dimstyle" => document
                .dim_styles
                .iter()
                .map(|s| (s.name.clone(), s.handle))
                .collect(),
            "Layer" => document
                .layers
                .iter()
                .map(|l| (l.name.clone(), l.handle))
                .collect(),
            "Linetype" => document
                .line_types
                .iter()
                .map(|l| (l.name.clone(), l.handle))
                .collect(),
            "Textstyle" => document
                .text_styles
                .iter()
                .filter(|s| !s.name.is_empty())
                .map(|s| (s.name.clone(), s.handle))
                .collect(),
            "View" => document
                .views
                .iter()
                .map(|v| (v.name.clone(), v.handle))
                .collect(),
            _ => Vec::new(),
        };
        names.sort_by_key(|(n, _)| n.to_lowercase());
        state.named_names = names;
        state.named = None;
    }

    pub(in crate::app) fn on_field_dialog(&mut self, m: FieldDialogMsg) -> Task<Message> {
        let i = self.active_tab;
        let Some(state) = self.field_dialogs.field_dialog.as_mut() else {
            return Task::none();
        };
        match m {
            FieldDialogMsg::Category(c) => {
                state.category = c;
                let names = fields_of(c);
                let custom = state.name == crate::ui::window::field_dialog::CUSTOM_PROPERTY
                    && state.entries().iter().any(|row| row.1);
                if !names.contains(&state.name) && !custom {
                    state.name = names.first().copied().unwrap_or("Date");
                }
            }
            FieldDialogMsg::Name(n) => {
                state.name = n;
                // Sheet set fields start in Title case.
                state.text_case = if crate::ui::window::field_dialog::SHEET_SET_FIELDS.contains(&n) { 4 } else { 0 };
                state.ss_custom.clear();
                state.ss_node.clear();
                state.ss_prop.clear();
                // SheetSet starts on the set and its first property; SheetView on nothing.
                if n == "SheetSet" {
                    if let Some(db) = state.ss_sets.get(state.ss_set) {
                        state.ss_node = db.sheet_set().id().to_string();
                        state.ss_prop = nav_props(db, &state.ss_node).first().map(|p| p.0.clone()).unwrap_or_default();
                    }
                }
            }
            FieldDialogMsg::CustomProperty(property) => {
                state.name = crate::ui::window::field_dialog::CUSTOM_PROPERTY;
                state.custom_property = property;
                state.text_case = 0;
            }
            FieldDialogMsg::SsCustom(name) => state.ss_custom = name,
            FieldDialogMsg::SsSet(k) => {
                state.ss_set = k;
                state.ss_node.clear();
                state.ss_prop.clear();
            }
            FieldDialogMsg::SsNode(id) => {
                state.ss_prop = state
                    .ss_sets
                    .get(state.ss_set)
                    .and_then(|db| nav_props(db, &id).first().map(|p| p.0.clone()))
                    .unwrap_or_default();
                state.ss_node = id;
            }
            FieldDialogMsg::SsProp(p) => state.ss_prop = p,
            FieldDialogMsg::SsHref(v) => state.ss_href = v,
            FieldDialogMsg::SsBrowse => {
                return Task::perform(
                    async {
                        crate::sys::file_dialog()
                            .set_title(crate::t!("Open Sheet Set").as_ref())
                            .add_filter(crate::t!("Sheet Set (*.dst)").as_ref(), &["dst", "DST"])
                            .pick_file()
                            .await
                            .map(|h| crate::sys::handle_path(&h))
                    },
                    |p| Message::FieldDialog(FieldDialogMsg::SsPicked(p)),
                );
            }
            FieldDialogMsg::SsPicked(None) => {}
            FieldDialogMsg::SsPicked(Some(path)) => match crate::app::commands::sheet_set::read_set(&path.to_string_lossy()) {
                Ok(db) => {
                    let key = document::sheet_set::path_key(&path.to_string_lossy());
                    let open = state
                        .ss_sets
                        .iter()
                        .position(|d| d.path.as_deref().is_some_and(|p| document::sheet_set::path_key(p) == key));
                    state.ss_set = match open {
                        Some(k) => k,
                        None => {
                            state.ss_sets.push(db);
                            state.ss_sets.len() - 1
                        }
                    };
                    state.ss_node.clear();
                    state.ss_prop.clear();
                }
                Err(e) => self.command_line.push_error(&format!("{}: {e}", path.display())),
            },
            FieldDialogMsg::SsPlaceholder(k) => {
                state.ss_placeholder = k;
                state.ss_custom.clear();
            }
            FieldDialogMsg::SsScaleFormat(k) => state.ss_scale_format = k,
            FieldDialogMsg::DateFormat(f) => state.date_format = f,
            FieldDialogMsg::DateExample(k) => {
                if let Some(f) = DATE_FORMATS.get(k) {
                    state.date_format = f.to_string();
                }
            }
            FieldDialogMsg::TextCase(k) => state.text_case = k,
            FieldDialogMsg::FileParts(b) => state.file_parts = b,
            FieldDialogMsg::FileExtension(v) => state.file_extension = v,
            FieldDialogMsg::SizeUnit(k) => state.size_unit = k,
            FieldDialogMsg::SysVar(v) => state.sysvar = v,
            FieldDialogMsg::Diesel(v) => state.diesel = v,
            FieldDialogMsg::NamedType(k) => {
                state.named_type = k;
                self.fill_named_objects();
            }
            FieldDialogMsg::Named(k) => state.named = Some(k),
            FieldDialogMsg::ObjectProp(p) => state.object_prop = Some(p),
            FieldDialogMsg::Formula(v) => state.formula = v,
            FieldDialogMsg::FormulaFormat(k) => state.formula_format = k,
            FieldDialogMsg::FormulaPrecision(k) => state.formula_precision = k,
            FieldDialogMsg::Conversion(v) => state.conversion = v,
            FieldDialogMsg::Prefix(v) => state.prefix = v,
            FieldDialogMsg::Suffix(v) => state.suffix = v,
            FieldDialogMsg::DecimalSeparator(k) => state.decimal_separator = k,
            FieldDialogMsg::ThousandsSeparator(k) => state.thousands_separator = k,
            FieldDialogMsg::ZeroSuppression(bit) => state.zeros ^= bit,
            FieldDialogMsg::Coordinates(k) => state.coordinates = k,
            // The preview is evaluated again below, as after every change.
            FieldDialogMsg::Evaluate => {}
            FieldDialogMsg::FormulaCaret(at) => state.formula_caret = Some(at),
            FieldDialogMsg::HyperlinkText(v) => state.hyperlink_text = v,
            FieldDialogMsg::HyperlinkUrl(v) => state.hyperlink_url = v,
            FieldDialogMsg::BrowseHyperlink => {
                return Task::perform(
                    async {
                        crate::sys::FileDialog::new()
                            .set_title(crate::t!("Select a file to link").as_ref())
                            .pick_file()
                            .await
                            .map(|h| crate::sys::handle_path(&h))
                    },
                    |path| match path {
                        Some(path) => Message::FieldDialog(FieldDialogMsg::HyperlinkUrl(path.to_string_lossy().into_owned())),
                        None => Message::Noop,
                    },
                );
            }
            FieldDialogMsg::PlotScale(k) => state.plot_scale = k,
            FieldDialogMsg::CountExpression(v) => state.count_expression = v,
            FieldDialogMsg::ShowCountInstances => {
                // The dialog closes and count mode shows what the expression counts.
                let json = state.count_expression.clone();
                self.field_dialogs.field_dialog = None;
                self.close_active_modal();
                self.show_count_instances(i, &json);
                return Task::none();
            }
            FieldDialogMsg::PlaceholderProperty(k) => {
                state.placeholder_property = k;
                state.text_case = 0;
            }
            FieldDialogMsg::TableFunction(function) => {
                // The dialog waits while the cells are picked.
                self.active_modal = None;
                let command = FieldTablePickCommand::new(function);
                self.command_line.push_info(&command.prompt());
                self.tabs[i].active_cmd = Some(Box::new(command));
                return Task::none();
            }
            FieldDialogMsg::InsertField => {
                // The formula waits beneath the dialog that picks its operand.
                if state.target != FieldTarget::FormulaOperand {
                    let shown = formula_with_marker(state);
                    self.field_dialogs.field_formula_parent = self.field_dialogs.field_dialog.take();
                    self.open_field_dialog(FieldTarget::FormulaOperand);
                    if let Some(operand) = self.field_dialogs.field_dialog.as_mut() {
                        operand.parent_formula = Some(shown);
                    }
                }
                return Task::none();
            }
            FieldDialogMsg::SelectObject => {
                // The dialog waits while one object is picked.
                self.active_modal = None;
                let command = FieldObjectPickCommand;
                self.command_line.push_info(&command.prompt());
                self.tabs[i].active_cmd = Some(Box::new(command));
                return Task::none();
            }
            FieldDialogMsg::Help => self.command_line.push_info(
                crate::t!("Inserts a field: text that updates from the drawing, the date or another source.").as_ref(),
            ),
            FieldDialogMsg::Ok => return self.field_dialog_ok(i),
        }
        self.refresh_field_preview();
        Task::none()
    }

    fn field_dialog_ok(&mut self, i: usize) -> Task<Message> {
        let Some(state) = self.field_dialogs.field_dialog.take() else {
            return Task::none();
        };
        let (code, objects) = state.code();
        let value = state.preview.clone();
        let field = Some((code, objects));
        if let Some(format) = state.number_format() {
            self.field_dialogs.field_number_format = format;
        }
        match state.target {
            FieldTarget::NewText => {
                self.close_active_modal();
                let defaults = crate::scene::creation_style::current_text_defaults(
                    &self.tabs[i].scene.session.document,
                );
                let command = FieldPlaceCommand::new(
                    value,
                    field.expect("set above"),
                    defaults.style_name,
                    defaults.height,
                );
                self.reset_command_start_state(i);
                self.command_line.push_info(&command.prompt());
                self.tabs[i].active_cmd = Some(Box::new(command));
                self.push_ucs_to_cmd(i);
                return self.focus_cmd_input();
            }
            FieldTarget::AttdefDefault => {
                if let Some(dialog) = self.attribute_dialogs.attdef_dialog.as_mut() {
                    dialog.default = value;
                    dialog.field = field;
                }
                self.active_modal = Some(crate::app::ModalKind::AttDef);
            }
            FieldTarget::EditText(host) => {
                self.close_active_modal();
                self.push_undo_snapshot(i, "FIELD");
                crate::entities::field::set_text_field(
                    &mut self.tabs[i].scene.session.document,
                    host,
                    field,
                    &value,
                );
                self.tabs[i]
                    .scene
                    .bump_entities(&[(host, crate::scene::ChangeKind::Modified)]);
                self.tabs[i].dirty = true;
                self.refresh_properties();
                return Task::none();
            }
            FieldTarget::TableCell(table, row, column) => {
                self.close_active_modal();
                self.push_undo_snapshot(i, "TABLE CELL FIELD");
                let (code, objects) = field.expect("set above");
                let mut child = document::fields::NewField::new(code, &value);
                child.objects = objects;
                let document = &mut self.tabs[i].scene.session.document;
                document.set_table_cell_field(table, row, column, "%<\\_FldIdx 0>%", vec![child]);
                if let Some(document::EntityType::Table(target)) = document.get_entity_mut(table) {
                    target.block_record_handle = None;
                }
                self.tabs[i]
                    .scene
                    .bump_entities(&[(table, crate::scene::ChangeKind::Modified)]);
                self.tabs[i].dirty = true;
                self.refresh_properties();
                return Task::none();
            }
            FieldTarget::AttdefEdit => {
                if let Some(edit) = self.attribute_dialogs.attdef_edit.as_mut() {
                    edit.default = value;
                    edit.field = field;
                    edit.field_changed = true;
                }
                self.active_modal = Some(crate::app::ModalKind::AttDefEdit);
            }
            FieldTarget::AttrEditor => {
                self.field_dialogs.field_dialog = None;
                self.attr_editor_field_back(field, value);
            }
            FieldTarget::CellOperand(_) => {
                self.close_active_modal();
            }
            FieldTarget::EditorInsert => {
                self.close_active_modal();
                let (code, objects) = field.expect("set above");
                self.mtext_insert_field(code, objects, &value);
            }
            FieldTarget::FormulaOperand => {
                // The field goes into the formula as an operand, `%<code>%`.
                let (code, objects) = field.expect("set above");
                if let Some(mut formula) = self.field_dialogs.field_formula_parent.take() {
                    let operand = format!("%<{}>%", typed_object_ids(&code, &objects));
                    let at = insertion_point(&formula);
                    formula.formula.insert_str(at, &operand);
                    formula.formula_caret = Some(at + operand.len());
                    self.field_dialogs.field_dialog = Some(formula);
                    self.active_modal = Some(crate::app::ModalKind::Field);
                    self.refresh_field_preview();
                }
            }
        }
        Task::none()
    }

    /// The dialogs a Field dialog was opened from come back when it closes.
    pub(in crate::app) fn close_field_dialog(&mut self) {
        let target = self.field_dialogs.field_dialog.take().map(|s| s.target);
        if target == Some(FieldTarget::FormulaOperand) {
            if let Some(formula) = self.field_dialogs.field_formula_parent.take() {
                self.field_dialogs.field_dialog = Some(formula);
                self.active_modal = Some(crate::app::ModalKind::Field);
                self.refresh_field_preview();
                return;
            }
        }
        self.close_active_modal();
        self.active_modal = match target {
            Some(FieldTarget::AttdefDefault) if self.attribute_dialogs.attdef_dialog.is_some() => {
                Some(crate::app::ModalKind::AttDef)
            }
            Some(FieldTarget::AttdefEdit) if self.attribute_dialogs.attdef_edit.is_some() => {
                Some(crate::app::ModalKind::AttDefEdit)
            }
            Some(FieldTarget::AttrEditor) if self.attribute_editor.attr_editor_session.is_some() => {
                Some(crate::app::ModalKind::AttributeEditor)
            }
            _ => None,
        };
    }
}

/// Spreadsheet column letters: A … Z, AA, AB …
pub(super) fn column_letters(mut column: usize) -> String {
    let mut letters = Vec::new();
    loop {
        letters.push(b'A' + (column % 26) as u8);
        if column < 26 {
            break;
        }
        column = column / 26 - 1;
    }
    letters.reverse();
    String::from_utf8(letters).unwrap_or_default()
}

/// Where Insert Field puts its operand: the caret of the formula box, else
/// the end; never inside an operand or a character.
fn insertion_point(state: &FieldDialogState) -> usize {
    let formula = &state.formula;
    let mut at = state
        .formula_caret
        .unwrap_or(formula.len())
        .min(formula.len());
    if let Some(span) = crate::ui::formula_input::operand_spans(formula)
        .into_iter()
        .find(|span| span.start < at && at < span.end)
    {
        at = span.end;
    }
    while !formula.is_char_boundary(at) {
        at += 1;
    }
    at
}

/// The formula as its box shows it, each operand by its label, with `▮`
/// where Insert Field puts the new operand.
fn formula_with_marker(state: &FieldDialogState) -> String {
    let formula = &state.formula;
    let at = insertion_point(state);
    let mut shown = String::new();
    let mut from = 0;
    for (i, span) in crate::ui::formula_input::operand_spans(formula)
        .into_iter()
        .enumerate()
    {
        if (from..=span.start).contains(&at) {
            shown.push_str(&formula[from..at]);
            shown.push('▮');
            from = at;
        }
        shown.push_str(&formula[from..span.start]);
        let label = state
            .operand_labels
            .get(i)
            .map_or(&formula[span.clone()], String::as_str);
        shown.push_str(&format!("[{label}]"));
        from = span.end;
    }
    if from <= at {
        shown.push_str(&formula[from..at]);
        shown.push('▮');
        from = at;
    }
    shown.push_str(&formula[from..]);
    shown
}

/// The short name a formula operand shows as in the formula box: its
/// object's type and property ("Polyline Area"), the object a reference
/// reads (a table), or the field's own name.
fn operand_label(operand: &str, document: &document::Document) -> String {
    let inner = operand
        .strip_prefix("%<")
        .and_then(|inner| inner.strip_suffix(">%"))
        .unwrap_or(operand)
        .trim();
    let object = inner.find("\\_ObjId ").and_then(|at| {
        let hex = inner[at + "\\_ObjId ".len()..]
            .split(|c: char| !c.is_ascii_hexdigit())
            .next()?;
        let handle = document::Handle::new(u64::from_str_radix(hex, 16).ok()?);
        let entity = document.get_entity(handle)?;
        Some(crate::t!(crate::entities::names::ui_name(entity)).into_owned())
    });
    let (evaluator, rest) = inner.split_once(' ').unwrap_or((inner, ""));
    let rest = rest.split(" \\f").next().unwrap_or_default().trim();
    if evaluator == "\\_ObjId" {
        object.unwrap_or_else(|| crate::t!("Object").into_owned())
    } else if evaluator.starts_with("\\AcObjProp") {
        let property = rest.rsplit_once(").").map_or("", |(_, property)| property.trim());
        format!("{} {}", object.unwrap_or_default(), crate::t!(property))
            .trim()
            .to_string()
    } else if evaluator.starts_with("\\AcExpr") {
        crate::t!("Formula").into_owned()
    } else if rest.is_empty() {
        evaluator.trim_start_matches('\\').to_string()
    } else {
        rest.to_string()
    }
}

/// The Field dialog's text cases: (none), Uppercase, Lowercase, First capital, Title case.
fn text_case(value: &str, case: usize) -> String {
    match case {
        1 => value.to_uppercase(),
        2 => value.to_lowercase(),
        3 => {
            let lower = value.to_lowercase();
            let mut chars = lower.chars();
            chars
                .next()
                .map(|c| c.to_uppercase().chain(chars).collect())
                .unwrap_or_default()
        }
        4 => value
            .split(' ')
            .map(|word| {
                let lower = word.to_lowercase();
                let mut chars = lower.chars();
                chars
                    .next()
                    .map(|c| c.to_uppercase().chain(chars).collect::<String>())
                    .unwrap_or_default()
            })
            .collect::<Vec<_>>()
            .join(" "),
        _ => value.to_string(),
    }
}

/// Why a formula has no value, in a few words for the dialog's preview:
/// the first syntax fault found, else that a value in it cannot be read
/// (`unresolved`: a field or cell that is missing or not a number).
fn formula_problem(formula: &str, unresolved: bool) -> String {
    // An operand `%<...>%` counts as one value.
    let mut text = String::new();
    let mut rest = formula;
    while let Some(start) = rest.find("%<") {
        text.push_str(&rest[..start]);
        text.push_str(" 1 ");
        rest = match rest[start..].find(">%") {
            Some(end) => &rest[start + end + 2..],
            None => "",
        };
    }
    text.push_str(rest);
    let mut depth = 0i32;
    // Whether the last thing read is a value (a number, a name or a closing bracket).
    let mut after_value = false;
    let mut last_operator = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            c if c.is_whitespace() => {}
            c if c.is_alphanumeric() || c == '.' || c == '_' || c == '$' => {
                while chars
                    .peek()
                    .is_some_and(|n| n.is_alphanumeric() || matches!(n, '.' | '_' | '$' | ':'))
                {
                    chars.next();
                }
                if after_value {
                    return crate::t!("Invalid formula: an operator is missing between two values")
                        .into_owned();
                }
                after_value = true;
                last_operator = false;
            }
            '(' => {
                // A name followed by a bracket is a function call.
                if after_value && !last_operator {
                    after_value = false;
                }
                depth += 1;
                last_operator = false;
            }
            ')' => {
                depth -= 1;
                if depth < 0 || last_operator {
                    return crate::t!("Invalid formula: check the brackets").into_owned();
                }
                after_value = true;
                last_operator = false;
            }
            '+' | '-' | '*' | '/' | '^' | ',' | ';' => {
                if last_operator && !matches!(c, '+' | '-') {
                    return crate::t!("Invalid formula: two operators in a row").into_owned();
                }
                after_value = false;
                last_operator = true;
            }
            _ => return crate::t!("Invalid formula: unexpected character").into_owned(),
        }
    }
    if depth != 0 {
        return crate::t!("Invalid formula: check the brackets").into_owned();
    }
    if last_operator {
        return crate::t!("Invalid formula: it ends with an operator").into_owned();
    }
    if unresolved {
        crate::t!("A field or cell in the formula has no value").into_owned()
    } else {
        crate::t!("The formula cannot be evaluated").into_owned()
    }
}

/// -FIELD <handle> [FILENAME | DATE <format> | CODE <expression>]
/// The scriptable face of the Field dialog: attach a field to an
/// existing text object, or read the expression it already holds. A field on
/// an attribute definition goes to the references inserted after that;
/// ATTSYNC gives it to the placed ones.
fn start_field_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let rest = cmd.trim_start_matches("-FIELD").trim();
    let Some(handle_text) = rest.split_whitespace().next() else {
        app.command_line.push_error(
            crate::t!(
                "Usage: -FIELD <handle> [FILENAME | DATE <format> | CODE <expression>]"
            )
            .as_ref(),
        );
        return Some(Task::none());
    };
    let handle = u64::from_str_radix(handle_text, 16)
        .ok()
        .map(document::Handle::new);
    let Some(handle) = handle else {
        app.command_line
            .push_error(crate::t!("-FIELD: expected a hex object handle.").as_ref());
        return Some(Task::none());
    };
    let document = &app.tabs[i].scene.session.document;
    let is_definition = matches!(
        document.get_entity(handle),
        Some(document::EntityType::AttributeDefinition(_))
    );
    let hosts_text = match document.get_entity(handle) {
        Some(document::EntityType::Text(_) | document::EntityType::MText(_)) => true,
        Some(_) if is_definition => true,
        Some(_) => false,
        // An attribute lives on its block reference (#4913).
        None => document.entities().any(|e| {
            matches!(e, document::EntityType::Insert(ins)
                if ins.attributes.iter().any(|a| a.common.handle == handle))
        }),
    };
    if !hosts_text {
        app.command_line.push_error(
            crate::t!("-FIELD: the handle must name a Text, MText or attribute object.").as_ref(),
        );
        return Some(Task::none());
    }
    let spec = rest[handle_text.len()..].trim();
    if spec.is_empty() {
        match crate::entities::field::whole_text_field(
            &app.tabs[i].scene.session.document,
            handle,
        ) {
            Some((code, _)) => app
                .command_line
                .push_output(&crate::tf!("Field: %<{code}>%")),
            None => app
                .command_line
                .push_output(crate::t!("Field: none").as_ref()),
        }
        return Some(Task::none());
    }
    let (kind, tail) = match spec.split_once(char::is_whitespace) {
        Some((kind, tail)) => (kind.to_uppercase(), tail.trim()),
        None => (spec.to_uppercase(), ""),
    };
    let code = match kind.as_str() {
        "FILENAME" | "FILENAMEONLY" => r#"\AcVar Filename \f "%fn6""#.to_string(),
        "DATE" if !tail.is_empty() => {
            format!(r#"\AcVar Date \f "{}""#, tail.trim_matches('"'))
        }
        "DATE" => r#"\AcVar Date \f "yyyy-MM-dd""#.to_string(),
        "CODE" if !tail.is_empty() => {
            // The dialog and the listing show a code between %< and >%. Stored
            // with them, the field would show a value and never update it.
            let code = tail.trim_matches('"').trim();
            code.strip_prefix("%<")
                .and_then(|code| code.strip_suffix(">%"))
                .unwrap_or(code)
                .trim()
                .to_string()
        }
        _ => {
            app.command_line.push_error(
                crate::t!("-FIELD: use FILENAME, DATE <format> or CODE <expression>.")
                    .as_ref(),
            );
            return Some(Task::none());
        }
    };
    if is_definition && app.reject_locked_edit(i, handle) {
        return Some(Task::none());
    }
    let value = crate::entities::field::evaluate(
        &app.tabs[i].scene.session.document,
        &code,
        &[],
        Some(handle),
    )
    .unwrap_or_else(|| "####".to_string());
    app.push_undo_snapshot(i, "-FIELD");
    crate::entities::field::set_text_field(
        &mut app.tabs[i].scene.session.document,
        handle,
        Some((code.clone(), Vec::new())),
        &value,
    );
    if is_definition {
        // The field writes the plain value only, and the files store the text
        // object of a multiline definition as well.
        if let Some(document::EntityType::AttributeDefinition(definition)) =
            app.tabs[i].scene.session.document.get_entity_mut(handle)
        {
            if let Some(text) = definition.embedded_mtext.as_mut() {
                text.value = value.clone();
            }
        }
        app.tabs[i]
            .scene
            .bump_entities(&[(handle, crate::scene::ChangeKind::Modified)]);
    }
    app.tabs[i].dirty = true;
    app.command_line
        .push_output(&crate::tf!("Field: %<{code}>% = {value}"));
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["-FIELD"],
    start_field_args
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "-FIELD ",
    start: start_field_args,
});

fn start_field_object_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let handle = cmd
        .split_whitespace()
        .nth(1)
        .and_then(|h| u64::from_str_radix(h, 16).ok())
        .map(document::Handle::new);
    if let Some(state) = app.field_dialogs.field_dialog.as_mut() {
        if let Some(entity) =
            handle.and_then(|h| app.tabs[i].scene.session.document.get_entity(h))
        {
            let props = object_properties(entity);
            state.object = Some((
                entity.common().handle,
                crate::t!(crate::entities::names::ui_name(entity)).into_owned(),
            ));
            state.object_prop = props.first().copied();
            state.object_props = props;
            state.object_versioned = None;
        }
        app.active_modal = Some(crate::app::ModalKind::Field);
        app.refresh_field_preview();
    }
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["_FIELD_OBJECT"],
    start_field_object_args
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "_FIELD_OBJECT ",
    start: start_field_object_args,
});

fn start_field_cell_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let parts: Vec<&str> = cmd.split_whitespace().skip(1).collect();
    if let Some(expression) = app.table_cell_expression(i, &parts) {
        if let Some(state) = app.field_dialogs.field_dialog.as_mut() {
            // The reference appends at the end, with no operator.
            state.formula.push_str(&expression);
        }
        app.refresh_field_preview();
        // A real result gets the Decimal format, as the reference picks it.
        if let Some(state) = app.field_dialogs.field_dialog.as_mut() {
            if state.formula_format == 0 && state.preview.contains('.') {
                state.formula_format = 2;
            }
        }
    }
    if app.field_dialogs.field_dialog.is_some() {
        app.active_modal = Some(crate::app::ModalKind::Field);
        app.refresh_field_preview();
    }
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["_FIELD_CELL"],
    start_field_cell_args
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "_FIELD_CELL ",
    start: start_field_cell_args,
});

fn start_field(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.open_field_dialog(FieldTarget::NewText);
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["FIELD"],
    start_field
));

inventory::submit!(crate::app::commands::AppCommandFamily {
    order: 310,
    dispatch: |app, cmd, i| app.dispatch_field(cmd, i),
});

#[cfg(test)]
mod tests {
    use crate::app::OpenCADStudio;
    use crate::ui::window::field_dialog::{FieldDialogMsg, FieldDialogState, FieldTarget};
    use document::entities::{EntityType, LwPolyline, MText};

    fn app_with_custom_properties() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].scene.session.document.summary_info.custom_properties = vec![
            ("Zeta".into(), "last?".into()),
            ("Client".into(), "Acme".into()),
            ("Job No".into(), "42-7".into()),
        ];
        app
    }

    fn document_category() -> usize {
        crate::ui::window::field_dialog::CATEGORIES
            .iter()
            .position(|(name, _)| *name == "Document")
            .unwrap()
    }

    /// S6: the Document category lists the custom properties, in stored
    /// order, after its own fields.
    #[test]
    fn the_document_category_lists_the_custom_properties_in_order() {
        let mut app = app_with_custom_properties();
        app.open_field_dialog(FieldTarget::NewText);
        let _ = app.on_field_dialog(FieldDialogMsg::Category(document_category()));
        let state = app.field_dialogs.field_dialog.as_ref().unwrap();
        let labels: Vec<String> = state.entries().into_iter().map(|row| row.0).collect();
        let own = crate::ui::window::field_dialog::fields_of(document_category()).len();
        assert_eq!(&labels[own..], ["Zeta", "Client", "Job No"]);
        assert_eq!(labels.len(), own + 3);
        // Other categories do not list them.
        let _ = app.on_field_dialog(FieldDialogMsg::Category(0));
        let state = app.field_dialogs.field_dialog.as_ref().unwrap();
        assert!(state.entries().iter().all(|row| row.0 != "Client"));
    }

    /// S6: choosing a property writes exactly the stored field code.
    #[test]
    fn choosing_a_custom_property_inserts_its_field_code() {
        let mut app = app_with_custom_properties();
        app.open_field_dialog(FieldTarget::NewText);
        let _ = app.on_field_dialog(FieldDialogMsg::Category(document_category()));
        let pick = app
            .field_dialogs.field_dialog
            .as_ref()
            .unwrap()
            .entries()
            .into_iter()
            .find(|row| row.0 == "Job No")
            .expect("the property is listed");
        let _ = app.on_field_dialog(pick.2);
        let state = app.field_dialogs.field_dialog.as_ref().unwrap();
        assert!(state.complete());
        let (code, objects) = state.code();
        assert_eq!(format!("%<{code}>%"), r"%<\AcVar CustomDP.Job No>%");
        assert!(objects.is_empty());
        assert_eq!(state.preview, "42-7");
    }

    /// S6: a field opened from the drawing selects its property again.
    #[test]
    fn a_custom_property_field_reopens_on_its_property() {
        let mut state = FieldDialogState::new(FieldTarget::NewText);
        state.seed_from_code(r"\AcVar CustomDP.Job No", &[]);
        assert_eq!(state.name, "CustomDP");
        assert_eq!(state.custom_property, "Job No");
        assert_eq!(state.code().0, r"\AcVar CustomDP.Job No");
    }

    /// A CTAB system variable field previews the open tab, and a REGEN on
    /// one sheet leaves every sheet's CTAB field its own sheet's name.
    #[test]
    fn a_ctab_field_previews_the_open_tab_and_each_sheet_keeps_its_name() {
        use crate::app::Message;
        use crate::ui::messages::LayoutMsg;
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let document = &mut app.tabs[i].scene.session.document;
        document.add_layout("Sheet 2").unwrap();
        let mut hosts = Vec::new();
        for layout in ["Layout1", "Sheet 2"] {
            let host = document
                .add_entity_to_layout(EntityType::MText(Box::new(MText::new())), layout)
                .unwrap();
            crate::entities::field::set_text_field(
                document,
                host,
                Some((r"\AcVar ctab".into(), vec![])),
                "old",
            );
            hosts.push(host);
        }
        let _ = app.update(Message::Layout(LayoutMsg::Switch("Layout1".into())));

        app.open_field_dialog(FieldTarget::NewText);
        let other = crate::ui::window::field_dialog::CATEGORIES
            .iter()
            .position(|(name, _)| *name == "Other")
            .unwrap();
        let _ = app.on_field_dialog(FieldDialogMsg::Category(other));
        let _ = app.on_field_dialog(FieldDialogMsg::Name("SystemVariable"));
        let _ = app.on_field_dialog(FieldDialogMsg::SysVar("ctab".into()));
        let state = app.field_dialogs.field_dialog.as_ref().unwrap();
        assert_eq!(state.code().0, r"\AcVar ctab");
        assert_eq!(state.preview, "Layout1");

        let _ = app.run_command_line("REGEN");
        let shown = |host| match app.tabs[i].scene.session.document.get_entity(host) {
            Some(EntityType::MText(m)) => m.value.clone(),
            other => panic!("expected the MText, got {other:?}"),
        };
        assert_eq!(shown(hosts[0]), "Layout1");
        assert_eq!(shown(hosts[1]), "Sheet 2");
    }

    #[test]
    fn a_field_text_opens_its_field_and_ok_changes_it_in_place() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let mut square = LwPolyline::new();
        for (x, y) in [(0.0, 0.0), (2.0, 0.0), (2.0, 2.0), (0.0, 2.0)] {
            square.add_point(document::types::Vector2::new(x, y));
        }
        square.is_closed = true;
        let document = &mut app.tabs[i].scene.session.document;
        let polyline = document.add_entity(EntityType::LwPolyline(square)).unwrap();
        let text = document
            .add_entity(EntityType::MText(Box::new(MText::new())))
            .unwrap();
        crate::entities::field::set_text_field(
            document,
            text,
            Some((
                "\\AcObjProp Object(%<\\_ObjIdx 0>%).Area \\f \"%lu2%pr1\"".to_string(),
                vec![polyline],
            )),
            "4.0",
        );

        assert!(app.open_field_edit(text));
        let state = app.field_dialogs.field_dialog.as_ref().expect("the Field dialog opens");
        assert_eq!(state.target, FieldTarget::EditText(text));
        assert_eq!((state.name, state.object_prop), ("Object", Some("Area")));
        assert_eq!((state.formula_format, state.formula_precision), (2, 2));

        let _ = app.on_field_dialog(FieldDialogMsg::FormulaPrecision(4));
        let _ = app.on_field_dialog(FieldDialogMsg::Ok);
        let (code, objects) =
            crate::entities::field::whole_text_field(&app.tabs[i].scene.session.document, text).unwrap();
        assert!(code.ends_with("\\f \"%lu2%pr3\""), "{code}");
        assert_eq!(objects, vec![polyline]);
        let Some(EntityType::MText(shown)) = app.tabs[i].scene.session.document.get_entity(text) else {
            panic!("the text stays");
        };
        assert_eq!(shown.value, "4.000");
    }

    #[test]
    fn ok_on_an_unchanged_level_mark_keeps_its_format() {
        use document::entities::Line;
        use document::types::Vector3;
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let document = &mut app.tabs[i].scene.session.document;
        let line = document
            .add_entity(EntityType::Line(Line::from_points(
                Vector3::new(0.0, 0.0, 0.0),
                Vector3::new(10.0, 3.5, 0.0),
            )))
            .unwrap();
        let text = document
            .add_entity(EntityType::MText(Box::new(MText::new())))
            .unwrap();
        let code = "\\AcObjProp.16.2 Object(%<\\_ObjIdx 0>%).EndPoint \\f \"%lu2%pt2%pr2%ps[+,]\"";
        crate::entities::field::set_text_field(
            document,
            text,
            Some((code.to_string(), vec![line])),
            "+3.50",
        );

        assert!(app.open_field_edit(text));
        assert!(app.field_dialogs.field_dialog.is_some(), "the Field dialog opens");
        let _ = app.on_field_dialog(FieldDialogMsg::Ok);
        let (written, objects) =
            crate::entities::field::whole_text_field(&app.tabs[i].scene.session.document, text).unwrap();
        assert_eq!(written, code);
        assert_eq!(objects, vec![line]);
        let Some(EntityType::MText(shown)) = app.tabs[i].scene.session.document.get_entity(text) else {
            panic!("the text stays");
        };
        assert_eq!(shown.value, "+3.50");
    }

    /// A text showing `code` for `object`, opened in the Field dialog.
    fn editing(
        code: &str,
        object: EntityType,
    ) -> (OpenCADStudio, document::Handle, document::Handle) {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let document = &mut app.tabs[i].scene.session.document;
        let object = document.add_entity(object).unwrap();
        let text = document
            .add_entity(EntityType::MText(Box::new(MText::new())))
            .unwrap();
        crate::entities::field::set_text_field(
            document,
            text,
            Some((code.to_string(), vec![object])),
            "",
        );
        assert!(app.open_field_edit(text));
        assert!(app.field_dialogs.field_dialog.is_some(), "the Field dialog opens");
        (app, text, object)
    }

    fn written(app: &OpenCADStudio, text: document::Handle) -> (String, String) {
        let document = &app.tabs[app.active_tab].scene.session.document;
        let (code, _) = crate::entities::field::whole_text_field(document, text).unwrap();
        let Some(EntityType::MText(shown)) = document.get_entity(text) else {
            panic!("the text stays");
        };
        (code, shown.value.clone())
    }

    #[test]
    fn an_area_in_square_centimetres_shows_in_square_metres_with_a_comma() {
        let mut room = LwPolyline::new();
        for (x, y) in [(0.0, 0.0), (500.0, 0.0), (500.0, 300.0), (0.0, 300.0)] {
            room.add_point(document::types::Vector2::new(x, y));
        }
        room.is_closed = true;
        let code = "\\AcObjProp Object(%<\\_ObjIdx 0>%).Area \\f \"%lu2%pr2\"";
        let (mut app, text, _) = editing(code, EntityType::LwPolyline(room));

        let _ = app.on_field_dialog(FieldDialogMsg::Conversion("0.0001".into()));
        let _ = app.on_field_dialog(FieldDialogMsg::Suffix(" m²".into()));
        let _ = app.on_field_dialog(FieldDialogMsg::DecimalSeparator(1));
        assert_eq!(app.field_dialogs.field_dialog.as_ref().unwrap().preview, "15,00 m²");
        let _ = app.on_field_dialog(FieldDialogMsg::Ok);

        let (code, shown) = written(&app, text);
        assert_eq!(
            code,
            "\\AcObjProp Object(%<\\_ObjIdx 0>%).Area \\f \"%lu2%pr2%ds44%ct8[0.0001]%ps[, m²]\""
        );
        assert_eq!(shown, "15,00 m²");
    }

    #[test]
    fn a_level_mark_shows_the_height_with_a_plus_sign() {
        use document::entities::Line;
        use document::types::Vector3;
        let line = Line::from_points(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 3.5, 0.0));
        let code = "\\AcObjProp.16.2 Object(%<\\_ObjIdx 0>%).EndPoint \\f \"%lu2%pr2\"";
        let (mut app, text, _) = editing(code, EntityType::Line(line));
        assert!(app.field_dialogs.field_dialog.as_ref().unwrap().preview.contains(", "));

        let _ = app.on_field_dialog(FieldDialogMsg::Coordinates(3));
        let _ = app.on_field_dialog(FieldDialogMsg::Prefix("+".into()));
        let _ = app.on_field_dialog(FieldDialogMsg::Ok);

        let (code, shown) = written(&app, text);
        assert_eq!(
            code,
            "\\AcObjProp.16.2 Object(%<\\_ObjIdx 0>%).EndPoint \\f \"%lu2%pt2%pr2%ps[+,]\""
        );
        assert_eq!(shown, "+3.50");
    }

    #[test]
    fn a_block_insertion_point_field_reopens_unchanged() {
        use document::entities::Insert;
        use document::types::Vector3;
        let door = Insert::new("DOOR", Vector3::new(4.0, 7.5, 0.0));
        // The height of a block's insertion point, in the WCS.
        let code = "\\AcObjProp Object(%<\\_ObjIdx 0>%).InsertionPoint \\f \"%lu2%pt2%pr2\"";
        let (mut app, text, _) = editing(code, EntityType::Insert(Box::new(door)));
        let state = app.field_dialogs.field_dialog.as_ref().unwrap();
        assert_eq!(state.object_prop, Some("InsertionPoint"));

        let _ = app.on_field_dialog(FieldDialogMsg::Ok);
        assert_eq!(written(&app, text), (code.to_string(), "7.50".to_string()));
    }

    #[test]
    fn a_text_contents_field_reopens_unchanged() {
        let mut room = MText::new();
        room.value = "Salon".into();
        // Another text's contents, in upper case.
        let code = "\\AcObjProp Object(%<\\_ObjIdx 0>%).TextString \\f \"%tc1\"";
        let (mut app, text, _) = editing(code, EntityType::MText(Box::new(room)));
        let state = app.field_dialogs.field_dialog.as_ref().unwrap();
        assert_eq!(state.object_prop, Some("TextString"));

        let _ = app.on_field_dialog(FieldDialogMsg::Ok);
        assert_eq!(written(&app, text), (code.to_string(), "SALON".to_string()));
    }

    /// A closed rectangle, for its area.
    fn rectangle(width: f64, height: f64) -> EntityType {
        let mut room = LwPolyline::new();
        for (x, y) in [(0.0, 0.0), (width, 0.0), (width, height), (0.0, height)] {
            room.add_point(document::types::Vector2::new(x, y));
        }
        room.is_closed = true;
        EntityType::LwPolyline(room)
    }

    fn area_operand(handle: document::Handle) -> String {
        format!(
            "%<\\AcObjProp Object(%<\\_ObjId {:X}>%).Area>%",
            handle.value()
        )
    }

    /// A new text's Field dialog on the Formula field, with `formula` typed.
    fn formula_dialog(formula: &str) -> (OpenCADStudio, usize) {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.open_field_dialog(FieldTarget::NewText);
        let _ = app.on_field_dialog(FieldDialogMsg::Name("Formula"));
        let _ = app.on_field_dialog(FieldDialogMsg::Formula(formula.into()));
        (app, i)
    }

    #[test]
    fn insert_field_adds_the_picked_field_to_the_formula() {
        let (mut app, i) = formula_dialog("2*");
        let room = app.tabs[i]
            .scene
            .session.document
            .add_entity(rectangle(2.0, 2.0))
            .unwrap();

        let _ = app.on_field_dialog(FieldDialogMsg::InsertField);
        let operand = app.field_dialogs.field_dialog.as_ref().unwrap();
        assert_eq!(operand.target, FieldTarget::FormulaOperand);
        let _ = app.on_field_dialog(FieldDialogMsg::Name("Object"));
        let _ = app.dispatch_families(&format!("_FIELD_OBJECT {:X}", room.value()), i);
        let _ = app.on_field_dialog(FieldDialogMsg::ObjectProp("Area"));
        let _ = app.on_field_dialog(FieldDialogMsg::Ok);

        let formula = app.field_dialogs.field_dialog.as_ref().expect("the formula comes back");
        assert_eq!(formula.target, FieldTarget::NewText);
        assert_eq!(formula.name, "Formula");
        assert_eq!(formula.formula, format!("2*{}", area_operand(room)));
        assert_eq!(formula.preview, "8.000000");
    }

    #[test]
    fn insert_field_goes_in_at_the_caret_with_the_formula_in_sight() {
        let (mut app, i) = formula_dialog("(*2)");
        let room = app.tabs[i]
            .scene
            .session.document
            .add_entity(rectangle(2.0, 2.0))
            .unwrap();
        let _ = app.on_field_dialog(FieldDialogMsg::FormulaCaret(1));

        let _ = app.on_field_dialog(FieldDialogMsg::InsertField);
        let operand = app.field_dialogs.field_dialog.as_ref().unwrap();
        assert_eq!(operand.parent_formula.as_deref(), Some("(▮*2)"));
        let _ = app.on_field_dialog(FieldDialogMsg::Name("Object"));
        let _ = app.dispatch_families(&format!("_FIELD_OBJECT {:X}", room.value()), i);
        let _ = app.on_field_dialog(FieldDialogMsg::ObjectProp("Area"));
        let _ = app.on_field_dialog(FieldDialogMsg::Ok);

        let formula = app.field_dialogs.field_dialog.as_ref().expect("the formula comes back");
        assert_eq!(formula.formula, format!("({}*2)", area_operand(room)));
        assert_eq!(formula.preview, "8.000000");
        assert_eq!(formula.parent_formula, None);

        // A second field goes after the first, where the caret now is,
        // and the picker shows the first by its label.
        let _ = app.on_field_dialog(FieldDialogMsg::InsertField);
        let shown = app.field_dialogs.field_dialog.as_ref().unwrap().parent_formula.clone();
        assert_eq!(shown.as_deref(), Some("([Polyline Area]▮*2)"));
    }

    #[test]
    fn a_cell_formula_previews_its_cells_with_several_tables_in_the_drawing() {
        use document::entities::Table;
        use document::types::Vector3;
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let mut cells = Table::new(Vector3::ZERO, 4, 3);
        cells.set_cell_text(2, 1, "5");
        let scene = &mut app.tabs[i].scene;
        let other = Table::new(Vector3::new(100.0, 0.0, 0.0), 4, 3);
        scene.add_entity(EntityType::Table(Box::new(other)));
        let table = scene.add_entity(EntityType::Table(Box::new(cells)));

        app.open_field_dialog(FieldTarget::TableCell(table, 3, 2));
        let _ = app.on_field_dialog(FieldDialogMsg::Name("Formula"));
        let _ = app.on_field_dialog(FieldDialogMsg::Formula("B3*2".into()));
        assert_eq!(app.field_dialogs.field_dialog.as_ref().unwrap().preview, "10");

        // Evaluate gives the same value, and so does an operand picked
        // for that formula.
        let _ = app.on_field_dialog(FieldDialogMsg::Evaluate);
        assert_eq!(app.field_dialogs.field_dialog.as_ref().unwrap().preview, "10");
        let _ = app.on_field_dialog(FieldDialogMsg::InsertField);
        let _ = app.on_field_dialog(FieldDialogMsg::Name("Formula"));
        let _ = app.on_field_dialog(FieldDialogMsg::Formula("B3+1".into()));
        assert_eq!(app.field_dialogs.field_dialog.as_ref().unwrap().preview, "6");
    }

    /// A table cell formula with a custom drawing property inside previews
    /// its value; a formula that cannot be evaluated says why.
    #[test]
    fn a_cell_formula_with_a_custom_property_previews_its_value() {
        use document::entities::Table;
        use document::types::Vector3;
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].scene.session.document.summary_info.custom_properties =
            vec![("Panou_Putere".into(), "455".into())];
        let mut cells = Table::new(Vector3::ZERO, 8, 3);
        cells.set_cell_text(6, 1, "10");
        let table = app.tabs[i]
            .scene
            .add_entity(EntityType::Table(Box::new(cells)));

        app.open_field_dialog(FieldTarget::TableCell(table, 7, 2));
        let _ = app.on_field_dialog(FieldDialogMsg::Name("Formula"));
        let _ = app.on_field_dialog(FieldDialogMsg::Formula(
            r"(B7*%<\AcVar CustomDP.Panou_Putere>%)/1000".into(),
        ));
        let _ = app.on_field_dialog(FieldDialogMsg::Evaluate);
        assert_eq!(app.field_dialogs.field_dialog.as_ref().unwrap().preview, "4.55");

        let _ = app.on_field_dialog(FieldDialogMsg::Formula(
            r"(B7*%<\AcVar CustomDP.X>%)/1000%<\AcVar CustomDP.Y>%".into(),
        ));
        let preview = app.field_dialogs.field_dialog.as_ref().unwrap().preview.clone();
        assert!(
            preview.contains("operator is missing"),
            "an invalid formula gives its reason, got {preview:?}"
        );

        // A well-formed formula whose property does not exist says so.
        let _ = app.on_field_dialog(FieldDialogMsg::Formula(
            r"(B7*%<\AcVar CustomDP.X>%)/1000".into(),
        ));
        let preview = app.field_dialogs.field_dialog.as_ref().unwrap().preview.clone();
        assert!(
            preview.contains("has no value"),
            "a missing value gives its reason, got {preview:?}"
        );
    }

    /// The dialog lays out in the window with its left list reaching down to
    /// the row above the footer, with no empty band under it.
    #[test]
    fn the_field_list_fills_the_dialog_down_to_the_footer() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app.open_field_dialog(FieldTarget::NewText);
        // The dialog dragged 200 px taller than its natural size.
        app.modal_frame.modal_resize = iced::Vector::new(0.0, 200.0);
        let mut ui = iced_test::Simulator::with_size(
            iced::Settings::default(),
            iced::Size::new(1600.0, 900.0),
            app.view_main(),
        );
        let list = ui
            .find(iced::widget::Id::new(
                crate::ui::window::field_dialog::FIELD_LIST_ID,
            ))
            .expect("the field list is laid out")
            .bounds();
        let cancel = ui
            .find(crate::t!("Cancel").into_owned())
            .expect("the footer is laid out")
            .bounds();
        assert!(
            list.height > 500.0,
            "the list keeps its fixed height: list {list:?}, footer {cancel:?}"
        );
        assert!(
            cancel.y - (list.y + list.height) < 200.0,
            "the list stops far above the footer: list {list:?}, footer {cancel:?}"
        );
    }

    /// Ctrl+F (Cmd+F on macOS) in the formula box asks for the Insert Field dialog.
    #[test]
    fn ctrl_f_in_the_formula_box_opens_insert_field() {
        use iced::keyboard::{self, key, Key, Modifiers};
        let (app, _) = formula_dialog("2*");
        let mut ui = iced_test::Simulator::with_size(
            iced::Settings::default(),
            iced::Size::new(1600.0, 900.0),
            app.view_main(),
        );
        // The box sits above the row of buttons; click into it to focus it.
        let sum = ui
            .find(crate::t!("Sum").into_owned())
            .expect("the formula buttons are laid out")
            .bounds();
        ui.point_at(iced::Point::new(sum.x + 20.0, sum.y - 24.0));
        ui.simulate([
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
            iced::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)),
            iced::Event::Keyboard(keyboard::Event::ModifiersChanged(Modifiers::COMMAND)),
            iced::Event::Keyboard(keyboard::Event::KeyPressed {
                key: Key::Character("f".into()),
                modified_key: Key::Character("f".into()),
                physical_key: key::Physical::Code(key::Code::KeyF),
                location: keyboard::Location::Standard,
                modifiers: Modifiers::COMMAND,
                text: None,
                repeat: false,
            }),
        ]);
        let messages: Vec<_> = ui.into_messages().collect();
        assert!(
            messages.iter().any(|m| matches!(
                m,
                crate::app::Message::FieldDialog(FieldDialogMsg::InsertField)
            )),
            "{messages:?}"
        );
    }

    /// The zero suppression boxes write `%zs` into the field's picture.
    #[test]
    fn the_zero_suppression_boxes_write_the_zs_code() {
        let (mut app, _) = formula_dialog("1.5");
        let _ = app.on_field_dialog(FieldDialogMsg::FormulaFormat(2));
        let _ = app.on_field_dialog(FieldDialogMsg::ZeroSuppression(8));
        let state = app.field_dialogs.field_dialog.as_ref().unwrap();
        assert!(state.code().0.contains("%lu2%zs8"), "{}", state.code().0);
        let _ = app.on_field_dialog(FieldDialogMsg::ZeroSuppression(4));
        let state = app.field_dialogs.field_dialog.as_ref().unwrap();
        assert!(state.code().0.contains("%zs12"), "{}", state.code().0);
        let _ = app.on_field_dialog(FieldDialogMsg::ZeroSuppression(12));
        let state = app.field_dialogs.field_dialog.as_ref().unwrap();
        assert!(!state.code().0.contains("%zs"), "{}", state.code().0);
    }

    /// A hatch has no boundary wire, so Select object must hit-test fills
    /// (as HATCHEDIT does): a click inside a hatch picks it.
    #[test]
    fn select_object_picks_a_hatch_by_a_click_inside_it() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.open_field_dialog(FieldTarget::NewText);
        let _ = app.on_field_dialog(FieldDialogMsg::Name("Object"));
        let _ = app.on_field_dialog(FieldDialogMsg::SelectObject);
        let pick = app.tabs[i]
            .active_cmd
            .as_ref()
            .expect("the object pick runs");
        assert!(pick.needs_entity_pick());
        assert!(
            pick.entity_pick_options().is_some_and(|c| c.entity_pick_includes_fills()),
            "a click inside a hatch must pick it"
        );
    }

    #[test]
    fn closing_the_inserted_field_returns_to_the_formula_unchanged() {
        let (mut app, _) = formula_dialog("2*");
        let _ = app.on_field_dialog(FieldDialogMsg::InsertField);
        app.close_field_dialog();

        let formula = app.field_dialogs.field_dialog.as_ref().expect("the formula comes back");
        assert_eq!(
            (formula.target, formula.formula.as_str()),
            (FieldTarget::NewText, "2*")
        );
        assert_eq!(app.active_modal, Some(crate::app::ModalKind::Field));
    }

    #[test]
    fn a_formula_of_fields_reopens_with_its_operands_in_place() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let document = &mut app.tabs[i].scene.session.document;
        let (first, second) = (
            document.add_entity(rectangle(2.0, 2.0)).unwrap(),
            document.add_entity(rectangle(1.0, 3.0)).unwrap(),
        );
        let text = document
            .add_entity(EntityType::MText(Box::new(MText::new())))
            .unwrap();
        let code = "\\AcExpr (%<\\AcObjProp Object(%<\\_ObjIdx 0>%).Area>%+\
                    %<\\AcObjProp Object(%<\\_ObjIdx 1>%).Area>%)";
        crate::entities::field::set_text_field(
            document,
            text,
            Some((code.to_string(), vec![first, second])),
            "7",
        );

        assert!(app.open_field_edit(text));
        let state = app.field_dialogs.field_dialog.as_ref().expect("the Field dialog opens");
        assert_eq!(state.name, "Formula");
        assert_eq!(
            state.formula,
            format!("{}+{}", area_operand(first), area_operand(second))
        );
        assert_eq!(state.preview, "7.000000");

        let _ = app.on_field_dialog(FieldDialogMsg::Ok);
        assert_eq!(
            written(&app, text),
            (code.to_string(), "7.000000".to_string())
        );
    }

    #[test]
    fn a_reopened_wcs_point_field_stays_in_the_wcs() {
        use document::entities::Line;
        use document::types::Vector3;
        let line = Line::from_points(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 3.5, 0.0));
        let code = "\\AcObjProp Object(%<\\_ObjIdx 0>%).EndPoint \\f \"%lu2%pt2%pr2\"";
        let (mut app, text, _) = editing(code, EntityType::Line(line));

        let _ = app.on_field_dialog(FieldDialogMsg::Ok);
        assert_eq!(written(&app, text).0, code);
    }
}
