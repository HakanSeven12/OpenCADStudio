//! The host nodes: the graph's calls that read or change the drawing,
//! carried out by the application.

use super::files::{FileContent, FileKind};
use super::{data, AppHost};
use crate::command::EntityTransform;
use crate::scene::model::solid_history;
use document::{EntityType, Handle};
use glam::DVec3;
use graph::value::{list, num, number, point, point_value, text};
use graph::{NodeId, Spec};
use ocs_geom::geom2d::{cross, Tolerance};
use serde_json::{json, Value};
pub use crate::modules::node_graph::*;
use crate::command::result::DocumentEdit;
use crate::ui::command_line::CommandLineMsg;

mod create;
mod edit;

/// A node's answer with one output.
fn one(value: Value) -> Vec<Value> {
    vec![value]
}

/// A node's answer with one output, a list of objects.
fn objects(handles: Vec<Handle>) -> Vec<Value> {
    vec![Value::Array(handles.into_iter().map(object).collect())]
}

impl AppHost<'_> {
    /// Runs the host node `spec` with the inputs `a`.
    pub(super) fn op(&mut self, _node: NodeId, spec: &'static Spec, a: &[Value]) -> Vec<Value> {
        match spec.category {
            "Text" => self.file_op(spec, a),
            "Select" | "Query" => self.object_op(spec, a),
            "Create" => self.create_op(spec, a),
            "Modify" => self.modify_op(spec, a),
            "Model" => self.model_op(spec, a),
            "Curve" => self.curve_op(spec, a),
            _ => Vec::new(),
        }
    }

    /// The nodes that read and write text files.
    fn file_op(&mut self, spec: &Spec, a: &[Value]) -> Vec<Value> {
        match spec.name {
            "Read CSV" => {
                let header = graph::value::boolean(&a[1]).unwrap_or(true);
                let source = self.file_path(&text(&a[0])).and_then(|path| {
                    match self
                        .app
                        .graph_file(self.i, FileKind::Text, path, &mut self.tasks)
                    {
                        Some(FileContent::Text(source)) => source,
                        _ => None,
                    }
                });
                match source {
                    Some(source) => data::csv_outputs(&source, header),
                    None => vec![Value::Null; data::CSV_COLUMNS + 2],
                }
            }
            "Write CSV" => {
                let separator = match text(&a[2]) {
                    separator if separator.is_empty() => ",".to_owned(),
                    separator => separator,
                };
                let csv = data::csv_text(&list(&a[0]), &separator);
                let written = self
                    .file_path(&text(&a[1]))
                    .filter(|path| self.app.graph_path_allowed(self.i, path))
                    .is_some_and(|path| write_text(&path, &csv));
                vec![Value::String(csv), Value::Bool(written)]
            }
            _ => Vec::new(),
        }
    }

    /// The nodes that find objects, and read and write their properties.
    fn object_op(&mut self, spec: &Spec, a: &[Value]) -> Vec<Value> {
        match spec.name {
            "Selected Objects" => objects(
                self.scene()
                    .selected_entities()
                    .into_iter()
                    .map(|(handle, _)| handle)
                    .collect(),
            ),
            "All Objects" => objects(self.space(|_| true)),
            "Objects By Type" => {
                let kind = text(&a[0]);
                objects(
                    self.space(|entity| crate::app::automation::entity_type_matches(entity, &kind)),
                )
            }
            "Objects By Layer" => {
                let layer = text(&a[0]);
                objects(self.space(|entity| entity.common().layer.eq_ignore_ascii_case(&layer)))
            }
            "Select" => {
                let handles: Vec<Handle> = list(&a[0]).iter().filter_map(handle).collect();
                self.app.tabs[self.i]
                    .scene
                    .replace_selection(handles.iter().copied().collect());
                self.app.refresh_properties();
                objects(handles)
            }
            "Object Type" => one(self.entity(&a[0]).map_or(Value::Null, |entity| {
                json!(crate::entities::names::ui_name(entity))
            })),
            "Get Property" => one(handle(&a[0])
                .and_then(|h| self.app.graph_field(self.i, h, &text(&a[1])))
                .map_or(Value::Null, |(_, value)| value)),
            "Set Property" => {
                let Some(h) = handle(&a[0]) else {
                    return one(Value::Null);
                };
                if let Some((field, current)) = self.app.graph_field(self.i, h, &text(&a[1])) {
                    if current != a[2] {
                        let task = self.app.graph_write(self.i, h, &field, &a[2]);
                        self.tasks.push(task);
                    }
                }
                one(object(h))
            }
            _ => Vec::new(),
        }
    }

    /// The nodes that measure curves.
    fn curve_op(&mut self, spec: &Spec, a: &[Value]) -> Vec<Value> {
        match spec.name {
            "Curve Length" => one(self
                .curve(&a[0])
                .map_or(Value::Null, |c| number(c.length()))),
            "Curve Area" => one(self.curve(&a[0]).map_or(Value::Null, |c| {
                number(c.curve.chord_closed_area().unwrap_or(0.0).abs())
            })),
            "Curve Endpoints" => match self.curve(&a[0]) {
                Some(c) => vec![point_value(c.point_at(0.0)), point_value(c.point_at(1.0))],
                None => vec![Value::Null; 2],
            },
            "Point At Parameter" => one(match (self.curve(&a[0]), num(&a[1])) {
                (Some(c), Some(t)) => point_value(c.point_at(t)),
                _ => Value::Null,
            }),
            "Point At Distance" => one(match (self.curve(&a[0]), num(&a[1])) {
                (Some(c), Some(d)) => point_value(c.point_at_distance(d)),
                _ => Value::Null,
            }),
            "Parameter At Point" => one(match (self.curve(&a[0]), point(&a[1])) {
                (Some(c), Some(p)) => c.parameter_at(p).map_or(Value::Null, number),
                _ => Value::Null,
            }),
            "Divide Curve" => one(match (self.curve(&a[0]), num(&a[1])) {
                (Some(c), Some(count)) if count >= 1.0 => {
                    let (count, length) = ((count as usize).min(MAX_ITEMS), c.length());
                    Value::Array(
                        (0..=count)
                            .map(|k| {
                                point_value(c.point_at_distance(length * k as f64 / count as f64))
                            })
                            .collect(),
                    )
                }
                _ => Value::Null,
            }),
            // Curves on different planes meet at most in isolated points the
            // plane-curve intersection cannot see; they report none.
            "Intersect" => one(match (self.curve(&a[0]), self.curve(&a[1])) {
                (Some(p), Some(q)) if same_plane(&p.plane, &q.plane) => Value::Array(
                    cross::intersect(&p.curve, &q.curve, Tolerance::new(1e-9))
                        .into_iter()
                        .map(|crossing| point_value(p.plane.point_at(crossing.point)))
                        .collect(),
                ),
                _ => Value::Array(Vec::new()),
            }),
            _ => Vec::new(),
        }
    }

    fn scene(&self) -> &crate::scene::Scene {
        &self.app.tabs[self.i].scene
    }

    fn entity(&self, value: &Value) -> Option<&EntityType> {
        self.scene().session.document.get_entity(handle(value)?)
    }

    fn curve(&self, value: &Value) -> Option<ocs_geom::space::PlanarCurve> {
        crate::entities::curve::entity_curve(self.entity(value)?)
    }

    /// Objects of the space being edited that `keep` accepts.
    fn space(&self, keep: impl Fn(&EntityType) -> bool) -> Vec<Handle> {
        let scene = self.scene();
        let block = scene.interaction_block_handle();
        scene
            .session.document
            .block_records
            .iter()
            .find(|record| record.handle == block)
            .map(|record| {
                record
                    .entity_handles
                    .iter()
                    .copied()
                    .filter(|h| scene.session.document.get_entity(*h).is_some_and(&keep))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Adds `entity` the way a drawing command does; the next step erases it.
    fn create(&mut self, entity: EntityType) -> Value {
        let Some(h) = self.app.commit_entity_handle(entity) else {
            return Value::Null;
        };
        let tab = &mut self.app.tabs[self.i];
        tab.graph.created.push(h);
        tab.dirty = true;
        object(h)
    }

    /// Runs the command `name` with `steps` as if typed, and keeps what it
    /// changed: changed and erased objects are put back and new ones erased
    /// on the next evaluation. The objects it made or changed come back;
    /// `None` steps (an input missing) run nothing.
    fn run(&mut self, name: &str, steps: Option<Vec<crate::command::StepInput>>) -> Value {
        let Some(steps) = steps else {
            return Value::Null;
        };
        // Arrays are plain copies here: an associative one would leave a
        // block definition behind on every evaluation.
        use crate::modules::draw::defaults;
        let associative = defaults::get_array_assoc();
        defaults::set_array_assoc(0.0);
        let result = self.run_command(name, steps);
        defaults::set_array_assoc(associative);
        result
    }

    fn run_command(&mut self, name: &str, steps: Vec<crate::command::StepInput>) -> Value {
        let i = self.i;
        let app = &mut *self.app;
        // The graph runs between commands; one the user has open stays put.
        let open = app.tabs[i].active_cmd.take();
        let selected = app.tabs[i].scene.selected_handles_in_order();
        app.tabs[i].scene.session.deselect_all();
        let before: rustc_hash::FxHashMap<Handle, std::sync::Arc<EntityType>> = app.tabs[i]
            .scene
            .session.document
            .entities()
            .filter_map(|entity| {
                let handle = entity.common().handle;
                Some((handle, app.tabs[i].scene.session.document.get_entity_arc(handle)?))
            })
            .collect();
        // Solids keep a construction history beside them; their records go
        // back with them.
        let records: Vec<(Handle, Vec<(Handle, document::objects::ObjectType)>)> = before
            .iter()
            .filter(|(_, entity)| {
                matches!(
                    entity.as_ref(),
                    EntityType::Solid3D(_) | EntityType::Region(_) | EntityType::Surface(_)
                )
            })
            .map(|(handle, _)| (*handle, app.tabs[i].scene.session.solid_history_objects(*handle)))
            .collect();
        self.tasks.push(app.run_command_line(name));
        for step in steps {
            if app.tabs[i].active_cmd.is_none() {
                break;
            }
            let selecting = matches!(step, crate::command::StepInput::SelectionComplete(_));
            self.tasks.push(app.feed_command(step));
            // A selection prompt keeps gathering until Enter.
            if selecting
                && app.tabs[i]
                    .active_cmd
                    .as_ref()
                    .is_some_and(|command| command.selection_gathering().is_some_and(|cap| cap.is_selection_gathering()))
            {
                self.tasks
                    .push(app.feed_command(crate::command::StepInput::Enter));
            }
        }
        for _ in 0..8 {
            if app.tabs[i].active_cmd.is_none() {
                break;
            }
            self.tasks
                .push(app.update(crate::app::Message::CommandLine(CommandLineMsg::Escape)));
        }
        app.tabs[i].active_cmd = open;
        app.tabs[i].scene.session.deselect_all();
        app.tabs[i].scene.select_entities(&selected);
        let tab = &mut app.tabs[i];
        let (document, graph) = (&tab.scene.session.document, &mut tab.graph);
        let mut changed = Vec::new();
        for (handle, entity) in &before {
            match document.get_entity_arc(*handle) {
                None => graph.applied.push((*handle, (**entity).clone())),
                Some(now) if !std::sync::Arc::ptr_eq(&now, entity) => {
                    graph.applied.push((*handle, (**entity).clone()));
                    changed.push(*handle);
                }
                Some(_) => {}
            }
        }
        let made: Vec<Handle> = document
            .entities()
            .map(|entity| entity.common().handle)
            .filter(|handle| !before.contains_key(handle))
            .collect();
        graph.created.extend(&made);
        for (handle, history) in records {
            if !changed.contains(&handle) && document.get_entity(handle).is_some() {
                continue;
            }
            graph.applied_records.extend(history);
        }
        if !changed.is_empty() || !made.is_empty() {
            tab.dirty = true;
        }
        Value::Array(made.into_iter().chain(changed).map(object).collect())
    }

    /// A created handle, kept to be erased on the next step.
    fn created(&mut self, handle: Handle) -> Value {
        if handle.is_null() {
            return Value::Null;
        }
        let tab = &mut self.app.tabs[self.i];
        tab.graph.created.push(handle);
        tab.dirty = true;
        object(handle)
    }

    /// A solid from `body` with `history`, as the solid commands commit one.
    fn solid(
        &mut self,
        body: ocs_solid::model::Brep,
        history: document::objects::SolidHistoryOperation,
    ) -> Value {
        let Some(sat) = crate::scene::convert::acis_export::solid_to_sat(&body) else {
            return Value::Null;
        };
        let mut solid = document::entities::Solid3D::new();
        solid.set_sat_document(&sat);
        solid.wires = crate::scene::model::solid_model::edge_wires(&body);
        let handle = self
            .app
            .add_solid_model(EntityType::Solid3D(Box::new(solid)), body, history);
        self.created(handle)
    }

    /// A primitive solid whose history keeps its sizes editable.
    fn primitive(&mut self, history: document::objects::SolidHistoryOperation) -> Value {
        match ocs_solid::rebuild_body(&history) {
            Ok(body) => self.solid(body, history),
            Err(_) => Value::Null,
        }
    }

    /// Runs `command` as a user would, with a pick of `pick`'s object at its
    /// point and then `points`, and creates what it commits.
    fn drive(
        &mut self,
        mut command: Box<dyn crate::command::CadCommand>,
        pick: Option<(&Value, DVec3)>,
        points: &[DVec3],
    ) -> Value {
        use crate::command::CmdResult;
        if let Some((value, at)) = pick {
            let (Some(h), Some(entity)) = (handle(value), self.entity(value).cloned()) else {
                return Value::Null;
            };
            if let Some(c) = command.pick_injection_mut() { c.inject_picked_entity(entity) }
            let _ = command.on_entity_pick(h, at);
        }
        for &point in points {
            match command.on_point(point) {
                CmdResult::NeedPoint => {}
                CmdResult::Edit(DocumentEdit::CommitDimension { entity, .. }) | CmdResult::Edit(DocumentEdit::CommitAndExit(entity)) => {
                    return self.create(entity)
                }
                _ => return Value::Null,
            }
        }
        Value::Null
    }

    /// The file `path` names: as given when absolute, otherwise next to the
    /// drawing (once it has been saved).
    fn file_path(&self, path: &str) -> Option<std::path::PathBuf> {
        let path = std::path::Path::new(path.trim());
        if path.as_os_str().is_empty() {
            return None;
        }
        if path.is_absolute() {
            return Some(path.to_owned());
        }
        let drawing = self.app.tabs[self.i].current_path.as_ref()?;
        Some(drawing.parent()?.join(path))
    }

    /// [`create`](Self::create) from an `entities_create` definition.
    fn build(&mut self, definition: Value) -> Value {
        let built = crate::entity_creation::build_entity(&definition, Some(&self.scene().session.document));
        built.map_or(Value::Null, |entity| self.create(entity))
    }

    /// Transforms an object in place, keeping its prior state so the next
    /// step can put it back first.
    fn edit(&mut self, value: &Value, t: EntityTransform) -> Value {
        let Some(h) = handle(value) else {
            return Value::Null;
        };
        let tab = &mut self.app.tabs[self.i];
        let Some(before) = tab.scene.session.document.get_entity(h).cloned() else {
            return Value::Null;
        };
        tab.graph.applied.push((h, before));
        // A solid's history moves with it; its records go back with it too.
        let records = tab.scene.session.solid_history_objects(h);
        tab.graph.applied_records.extend(records);
        tab.scene.transform_entities(&[h], &t);
        tab.dirty = true;
        object(h)
    }
}

/// Writes `contents` to a `.csv` or `.txt` file, leaving it alone when it
/// already holds them, so evaluating again does not touch the file. Other
/// extensions are refused: a graph should not overwrite arbitrary files.
fn write_text(path: &std::path::Path, contents: &str) -> bool {
    let allowed = path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("csv") || ext.eq_ignore_ascii_case("txt"));
    if !allowed {
        return false;
    }
    std::fs::read_to_string(path).is_ok_and(|current| current == contents)
        || std::fs::write(path, contents).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offset_node_keeps_the_side_point_at_survey_coordinates() {
        let mut app = crate::app::OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let (x, y) = (6_521_454.125, 6_596_871.125);
        let line = document::entities::Line::from_coords(x, y, 0.0, x + 1.0, y, 0.0);
        let source = app.tabs[i].scene.add_entity(EntityType::Line(line));
        let mut host = AppHost {
            app: &mut app,
            i,
            tasks: Vec::new(),
        };
        let args = [object(source), number(0.2), point_value([x, y + 0.04, 0.0])];
        let result = host.op(1, resolve("Offset").unwrap(), &args);
        let Some(EntityType::Line(copy)) = host.entity(&result[0][0]) else {
            panic!("expected an offset line");
        };
        assert!((copy.start.y - (y + 0.2)).abs() < 1e-8);
    }
}
