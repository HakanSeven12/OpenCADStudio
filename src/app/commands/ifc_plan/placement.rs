use super::*;
use crate::command::CmdResult;
use crate::ui::window::ifc_plan::{Location, Options, Output};
use document::{types::Vector3, EntityType};

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::ifc_plan::layers::LayerMode;
    fn start() -> (OpenCADStudio, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("two-walls.ifc");
        std::fs::write(&path, ifc_plan::TWO_WALLS_FIXTURE).unwrap();
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].current_path = Some(dir.path().join("host.dwg"));
        app.tabs[i].scene.session.document.header.insertion_units = 4;
        let t = app.read_ifc_plan(path.to_str().unwrap());
        app.drive_headless_task(t).unwrap();
        (app, dir)
    }

    #[test]
    fn ifc_close_cancels_the_parked_read_and_reopening_is_independent() {
        use crate::app::ModalKind::IfcPlan;
        let _lock = crate::headless_ui_lock();
        let (mut app, dir) = start();
        let path = dir.path().join("two-walls.ifc");
        let first = app.read_ifc_plan(path.to_str().unwrap());
        let token = |app: &OpenCADStudio| {
            app.dialogs.import_dialogs.ifc_plan.as_ref().unwrap().load_cancellation()
        };
        let old = token(&app);
        let _ = app.settle_tool_windows();
        assert!(!old.is_cancelled());
        let _ = app.update_root(Message::ToolWindow(IfcPlan, Box::new(Message::CloseModal)));
        assert!(old.is_cancelled());
        let second = app.read_ifc_plan(path.to_str().unwrap());
        let current = token(&app);
        app.drive_headless_task(first).unwrap();
        assert!(!current.is_cancelled());
        assert!(app.dialogs.import_dialogs.ifc_plan.as_ref().unwrap().pending);
        app.drive_headless_task(second).unwrap();
        assert!(app.dialogs.import_dialogs.ifc_plan.as_ref().unwrap().model.is_some());
    }

    // A continuous drag can enqueue the next sketch before the previous
    // worker's reply has been consumed. Go through the parked tool's real
    // update path, including the task routing applied on every iteration.
    #[test]
    fn ifc_preview_repeated_worker_replies_have_one_window_route() {
        use crate::app::ModalKind::IfcPlan;
        use crate::ui::window::ifc_plan::preview::Event;
        let _lock = crate::headless_ui_lock();
        let (mut app, _dir) = start();
        let _ = app.settle_tool_windows();
        let drag = |h| Message::ToolWindow(
            IfcPlan,
            Box::new(message(IfcPlanMsg::Preview(Event::MoveCut(h)))),
        );
        let mut task = app.update_root(drag(1.0));
        for n in 1..=16 {
            let _ = app.update_root(drag(1.0 + f64::from(n) * 0.02));
            let reply = OpenCADStudio::first_task_message(task);
            assert!(matches!(&reply, Message::ToolWindowTask(IfcPlan, inner)
                if matches!(**inner, Message::ImportDialog(ImportDialogMsg::IfcPlan(
                    IfcPlanMsg::Preview(Event::Finished(..))
                )))), "nested or missing IFC route at frame {n}");
            task = app.update_root(reply);
        }
        let _ = app.update_root(Message::ToolWindow(
            IfcPlan,
            Box::new(message(IfcPlanMsg::Preview(Event::Release))),
        ));
        let latest = OpenCADStudio::first_task_message(task);
        let full = app.update_root(latest);
        let done = OpenCADStudio::first_task_message(full);
        let _ = app.update_root(done);
        let dialog = app.dialogs.import_dialogs.ifc_plan.as_ref().unwrap();
        assert_eq!(dialog.preview.status(), "full");
        assert_eq!(dialog.cut_offset(), Some(1.32));
    }
    fn run(app: &mut OpenCADStudio) {
        let t = app.update_ifc_plan(IfcPlanMsg::Import);
        app.drive_headless_task(t).unwrap();
    }
    #[test]
    fn ifc_import_file_picker_starts_with_point_and_object_layers() {
        let _lock = crate::headless_ui_lock();
        let (mut app, dir) = start();
        app.close_active_modal();
        let ticket = app.start_window_read(crate::app::ModalKind::IfcPlan);
        let file = dir
            .path()
            .join("two-walls.ifc")
            .to_string_lossy()
            .into_owned();
        let task = app.update_ifc_plan(IfcPlanMsg::Picked(ticket, Some(file)));
        app.drive_headless_task(task).unwrap();
        let state = app.dialogs.import_dialogs.ifc_plan.as_ref().unwrap();
        assert_eq!(state.options.output, Output::Lines);
        assert_eq!(state.options.location, Location::Pick);
        assert_eq!(state.options.layers, LayerMode::Object);
        assert_eq!(state.height, "1.2");
        assert_eq!(state.depth, "1.5");
    }

    #[test]
    fn ifc_import_pick_finishes_without_reopening_a_tool_window() {
        let _lock = crate::headless_ui_lock();
        let kind = crate::app::ModalKind::IfcPlan;
        for output in [Output::Lines, Output::Block, Output::Xref] {
            let (mut app, _dir) = start();
            let i = app.active_tab;
            let undo = app.tabs[i].history.undo_stack.len();
            let state = app.dialogs.import_dialogs.ifc_plan.as_mut().unwrap();
            state.options.location = Location::Pick;
            state.options.output = output;
            let _ = app.settle_tool_windows();
            assert!(app.tool_open(kind));
            let task = app.on_tool_window_msg(kind, message(IfcPlanMsg::Import));
            let _ = app.settle_tool_windows();
            app.drive_headless_task(task).unwrap();
            assert!(!app.dialog_open(kind));
            let result = app.tabs[i]
                .active_cmd
                .as_mut()
                .unwrap()
                .on_point(glam::DVec3::new(42000., -1000., 0.));
            let task = app.apply_cmd_result(result);
            // Desktop parks any open modal before delivering the worker response.
            let _ = app.settle_tool_windows();
            assert!(
                !app.dialog_open(kind),
                "{output:?} reopened its dialog after picking"
            );
            app.drive_headless_task(task).unwrap();
            let _ = app.settle_tool_windows();
            assert!(!app.dialog_open(kind));
            assert!(app.dialogs.import_dialogs.ifc_plan.is_none());
            assert_eq!(app.tabs[i].history.undo_stack.len(), undo + 1);
            assert!(
                app.tabs[i]
                    .scene
                    .session
                    .document
                    .entities()
                    .any(|e| match e {
                        EntityType::Line(l) if output == Output::Lines => l.start.x >= 41000.,
                        EntityType::Insert(ins) => ins.insert_point.x == 42000.,
                        _ => false,
                    }),
                "{output:?}"
            );
        }
    }

    #[test]
    fn ifc_import_pick_cancel_then_commit_in_current_tab() {
        let _lock = crate::headless_ui_lock();
        let (mut app, _dir) = start();
        let i = app.active_tab;
        let old = app.tabs[i].scene.session.document.clone();
        let undo = app.tabs[i].history.undo_stack.len();
        let state = app.dialogs.import_dialogs.ifc_plan.as_mut().unwrap();
        state.options.location = Location::Pick;
        let previous = state.previous().unwrap();
        run(&mut app);
        let result = app.tabs[i].active_cmd.as_mut().unwrap().on_escape();
        let t = app.apply_cmd_result(result);
        app.drive_headless_task(t).unwrap();
        assert_eq!(app.tabs[i].scene.session.document, old);
        assert_eq!(app.tabs[i].history.undo_stack.len(), undo);
        app.dialogs.import_dialogs.previous_ifc_plan = Some(previous);
        let reopen = app.begin_ifc_plan();
        app.drive_headless_task(reopen).unwrap();
        assert_eq!(app.dialogs.import_dialogs.ifc_plan.as_ref().unwrap().preview.status(), "full");
        run(&mut app);
        let result = app.tabs[i]
            .active_cmd
            .as_mut()
            .unwrap()
            .on_point(glam::DVec3::new(20000., -7000., 0.));
        let t = app.apply_cmd_result(result);
        app.drive_headless_task(t).unwrap();
        assert_eq!(app.active_tab, i);
        assert_eq!(app.tabs[i].history.undo_stack.len(), undo + 1);
        assert!(app.tabs[i]
            .scene
            .session
            .document
            .entities()
            .any(|e| matches!(e,EntityType::Line(l) if l.start.x>=19999. && l.start.y<0.)));
    }
    #[test]
    fn ifc_import_reopens_vertical_without_rereading_or_requiring_a_storey() {
        use crate::ifc_plan::preview::Vertical;
        let _lock = crate::headless_ui_lock();
        let (mut app, _dir) = start();
        for elevation in [false, true] {
            let state = app.dialogs.import_dialogs.ifc_plan.as_mut().unwrap();
            let model = state.model.clone().unwrap();
            state.selected = None;
            state.options.location = Location::Origin;
            state.options.output = if elevation {
                Output::Block
            } else {
                Output::Lines
            };
            let vertical = Vertical {
                angle: 35.,
                reversed: true,
                elevation,
            };
            let task = app.refresh_ifc_preview(PreviewEvent::Direction(Some(vertical)));
            app.drive_headless_task(task).unwrap();
            let state = app.dialogs.import_dialogs.ifc_plan.as_ref().unwrap();
            let view = state.elevations();
            let count = state.preview.full.as_ref().unwrap().len();
            assert!(count > 0);
            run(&mut app);
            assert!(app.dialogs.import_dialogs.previous_ifc_plan.is_some());
            let task = app.begin_ifc_plan();
            app.drive_headless_task(task).unwrap();
            let state = app.dialogs.import_dialogs.ifc_plan.as_ref().unwrap();
            assert!(std::sync::Arc::ptr_eq(
                &model,
                state.model.as_ref().unwrap()
            ));
            assert_eq!(state.vertical, Some(vertical));
            assert_eq!(state.angle_text, "35");
            assert_eq!(state.elevations(), view);
            assert_eq!(state.preview.full.as_ref().unwrap().len(), count);
            assert_eq!(
                state.options.output,
                if elevation {
                    Output::Block
                } else {
                    Output::Lines
                }
            );
            assert!(state.selected.is_none());
        }
    }

    #[test]
    fn ifc_import_repeated_block_unit_and_layer_mapping() {
        let _lock = crate::headless_ui_lock();
        let (mut app, _dir) = start();
        let i = app.active_tab;
        let count = app.tabs.len();
        for n in 1..=2 {
            if n == 2 {
                let reopen = app.begin_ifc_plan();
                app.drive_headless_task(reopen).unwrap();
                assert_eq!(app.dialogs.import_dialogs.ifc_plan.as_ref().unwrap().preview.status(), "full");
            }
            let state = app.dialogs.import_dialogs.ifc_plan.as_mut().unwrap();
            state.options.output = Output::Block;
            state.options.location = Location::Coordinates;
            state.options.layers = LayerMode::Object;
            if n == 1 {
                state.options.rotation = "-17,5".into();
            } else {
                assert_eq!(state.options.rotation, "-17,5");
            }
            assert_eq!(state.cut_offset(), Some(1.2));
            state.options.x = (n * 12000).to_string();
            state.options.y = "-3000".into();
            run(&mut app);
            let doc = &app.tabs[i].scene.session.document;
            assert_eq!(doc.header.insertion_units, 4);
            assert!(doc.layers.contains("IFC-WALL"));
            assert!(doc.entities().any(|e| matches!(e, EntityType::Insert(ins)
                if ins.insert_point.x == f64::from(n * 12000) && ins.insert_point.y == -3000.
                    && (ins.rotation.to_degrees() - 342.5).abs() < 1e-8)));
        }
        assert_eq!(count, app.tabs.len());
        let doc = &app.tabs[i].scene.session.document;
        assert_eq!(
            doc.entities()
                .filter(|e| matches!(e, EntityType::Insert(_)))
                .count(),
            2
        );
    }
    #[test]
    fn ifc_invalid_rotation_does_not_begin_a_pick_or_change_the_drawing() {
        let _lock = crate::headless_ui_lock();
        let (mut app, _dir) = start();
        let i = app.active_tab;
        let undo = app.tabs[i].history.undo_stack.len();
        let state = app.dialogs.import_dialogs.ifc_plan.as_mut().unwrap();
        state.options.location = Location::Pick;
        state.options.rotation = "invalid".into();
        run(&mut app);
        assert!(app.tabs[i].active_cmd.is_none());
        assert_eq!(app.tabs[i].history.undo_stack.len(), undo);
        assert!(!app.dialogs.import_dialogs.ifc_plan.as_ref().unwrap().pending);
    }

    #[test]
    fn ifc_loose_lines_rotate_around_the_chosen_point() {
        let _lock = crate::headless_ui_lock();
        let (mut app, _dir) = start();
        let state = app.dialogs.import_dialogs.ifc_plan.as_mut().unwrap();
        state.options.location = Location::Coordinates;
        state.options.rotation = "90".into();
        state.options.x = "12000".into();
        state.options.y = "-3000".into();
        run(&mut app);
        let doc = &app.tabs[app.active_tab].scene.session.document;
        assert!(!doc.layers.contains("IFC-TERRAIN"));
        let mut ys = Vec::new();
        for e in doc.entities() {
            if let EntityType::Line(line) = e {
                for p in [line.start, line.end] {
                    assert!((p.x - 12000.).abs() <= 2000.01);
                    ys.push(p.y);
                }
            }
        }
        assert!(ys.iter().any(|y| (y - 3100.).abs() < 0.01));
        assert!(ys.iter().any(|y| (y + 3100.).abs() < 0.01));
        assert!(!doc.layers.contains(ifc_plan::CUT_HATCH_LAYER));
    }

    #[test]
    fn ifc_cut_hatch_creates_solid_poche_beneath_cut_lines() {
        let _lock = crate::headless_ui_lock();
        let (mut app, _dir) = start();
        let i = app.active_tab;
        let state = app.dialogs.import_dialogs.ifc_plan.as_mut().unwrap();
        state.options.output = Output::Lines;
        state.options.layers = LayerMode::Standard;
        state.options.hatch_cut = true;
        run(&mut app);
        let doc = &app.tabs[i].scene.session.document;
        let hatch_layer = doc
            .layers
            .get(ifc_plan::CUT_HATCH_LAYER)
            .expect("IFC-CUT-HATCH layer should be created");
        assert_eq!(hatch_layer.color, document::types::Color::Index(8));
        let entities: Vec<_> = doc.entities().collect();
        let hatches: Vec<_> = entities
            .iter()
            .enumerate()
            .filter_map(|(idx, e)| match e {
                EntityType::Hatch(h) => Some((idx, h)),
                _ => None,
            })
            .collect();
        let first_line_idx = entities
            .iter()
            .position(|e| matches!(e, EntityType::Line(_)))
            .expect("expected projected IFC lines");
        assert_eq!(hatches.len(), 2);
        for (idx, hatch) in hatches {
            assert!(idx < first_line_idx, "cut hatches must draw beneath lines");
            assert!(hatch.is_solid);
            assert_eq!(hatch.common.layer, ifc_plan::CUT_HATCH_LAYER);
            assert!(!hatch.paths.is_empty());
            assert!(ifc_plan::source::read(&hatch.common).is_some());
        }
    }

    #[test]
    fn ifc_import_object_layers_survive_xref_reload() {
        let _lock = crate::headless_ui_lock();
        let (mut app, dir) = start();
        let i = app.active_tab;
        let state = app.dialogs.import_dialogs.ifc_plan.as_mut().unwrap();
        state.options.output = Output::Xref;
        state.options.layers = LayerMode::Object;
        state.options.location = Location::Coordinates;
        state.options.x = "12345".into();
        state.options.rotation = "43".into();
        run(&mut app);
        for n in 0..2 {
            if n == 1 {
                let changed = std::str::from_utf8(ifc_plan::TWO_WALLS_FIXTURE)
                    .unwrap()
                    .replace(
                        "IFCCARTESIANPOINT((6.,0.,0.))",
                        "IFCCARTESIANPOINT((6.3,0.,0.))",
                    )
                    .replace("#41=IFCWALL(", "#41=IFCBEAM(");
                std::fs::write(dir.path().join("two-walls.ifc"), changed).unwrap();
                let t = app.dispatch_command("XRELOAD");
                app.drive_headless_task(t).unwrap();
            }
            let doc = &app.tabs[i].scene.session.document;
            assert!(doc
                .entities()
                .any(|e| matches!(e,EntityType::Insert(ins) if ins.insert_point.x==12345.
                    && (ins.rotation.to_degrees() - 43.).abs() < 1e-8)));
            assert!(doc.entities().any(
                |e| matches!(e,EntityType::Line(line) if line.common.layer.ends_with("|IFC-WALL"))
            ));
            assert_eq!(
                doc.entities().any(
                    |e| matches!(e,EntityType::Line(line) if line.common.layer.ends_with("|IFC-BEAM"))
                ),
                n == 1
            );
            let views = crate::io::xref::ifc_slice::view_requests(doc);
            assert_eq!(
                views.values().next().unwrap().as_ref().unwrap().layers,
                LayerMode::Object
            );
        }
    }
}
struct PickInsertion;
impl CadCommand for PickInsertion {
    fn name(&self) -> &'static str {
        "IFC2PLAN"
    }
    fn prompt(&self) -> String {
        crate::tr!("insert", "xref-attach-insertion-point")
    }
    fn on_point(&mut self, p: glam::DVec3) -> CmdResult {
        CmdResult::Dispatch(format!("IFC_INSERT_POINT {} {}", p.x, p.y))
    }
    fn on_enter(&mut self) -> CmdResult {
        self.on_escape()
    }
    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Dispatch("IFC_INSERT_POINT CANCEL".into())
    }
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "IFC_INSERT_POINT ",
    start: finish_point,
});

fn finish_point(app: &mut OpenCADStudio, line: &str, i: usize) -> Option<Task<Message>> {
    let Some(state) = app.dialogs.import_dialogs.ifc_plan.as_mut().filter(|s| {
        s.awaiting_point
            && s.target
                .as_ref()
                .is_some_and(|t| t.tab_id == app.tabs[i].id)
    }) else {
        return Some(Task::none());
    };
    state.awaiting_point = false;
    app.tabs[i].active_cmd = None;
    app.tabs[i].scene.clear_preview_wire();
    let mut args = line.split_whitespace().skip(1);
    let point = args
        .next()
        .and_then(|v| v.parse::<f64>().ok())
        .zip(args.next().and_then(|v| v.parse::<f64>().ok()));
    let Some((x, y)) = point.filter(|(x, y)| x.is_finite() && y.is_finite()) else {
        app.dialogs.import_dialogs.ifc_plan = None;
        return Some(Task::none());
    };
    state.picked = Some([x, y]);
    // A pick belongs to the drawing. Reopening the window here would cause
    // settle_tool_windows to park it before the worker can return its result.
    Some(app.update_ifc_plan(IfcPlanMsg::Import))
}

impl OpenCADStudio {
    pub(in crate::app::commands) fn finish_ifc_dialog(&mut self) {
        if self.active_modal == Some(crate::app::ModalKind::IfcPlan) {
            self.close_active_modal();
        } else {
            self.dialogs.import_dialogs.ifc_plan = None;
        }
    }

    // A drawing pick has no window left to display a validation or worker error.
    pub(in crate::app::commands) fn report_ifc_pick_error(&mut self) {
        if let Some(state) = self.dialogs.import_dialogs.ifc_plan.as_ref() {
            if state.picked.is_some() && !state.pending {
                if let Some(error) = &state.error {
                    self.command_line.push_error(error);
                }
                self.dialogs.import_dialogs.ifc_plan = None;
            }
        }
    }

    pub(super) fn pick_ifc_insertion(&mut self) -> Task<Message> {
        // Closing the detached dialog normally drops its prepared IFC.
        let Some(mut state) = self.dialogs.import_dialogs.ifc_plan.take() else {
            return Task::none();
        };
        self.close_active_modal();
        state.awaiting_point = true;
        self.dialogs.import_dialogs.ifc_plan = Some(state);
        self.command_line.push_info(&PickInsertion.prompt());
        self.tabs[self.active_tab].active_cmd = Some(Box::new(PickInsertion));
        Task::none()
    }

    pub(super) fn bind_ifc_dialog(&self, state: &mut IfcPlanDialog, path: PathBuf) {
        let tab = &self.tabs[self.active_tab];
        let header = &tab.scene.session.document.header;
        state.options.host_units = header.insertion_units;
        state.current_layer = if header.current_layer_name.is_empty() {
            tab.active_layer.clone()
        } else {
            header.current_layer_name.clone()
        };
        state.on_layout = self.in_paper_space(self.active_tab);
        if !state.on_layout && state.options.output == Output::View {
            state.options.output = Output::Block;
        }
        state.drawing = tab
            .current_path
            .as_deref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| crate::tr!("common", "drawing"));
        state.target = Some(IfcXrefTarget {
            path,
            tab_id: tab.id,
            document_generation: tab.document_generation,
        });
    }

    pub(super) fn insert_ifc_geometry(
        &mut self,
        mut plan: ifc_plan::CadPlan,
        options: Options,
        point: [f64; 2],
        file: &str,
        current: &str,
    ) -> Result<(), String> {
        use crate::modules::insert::xattach::{path_to_block_name, unique_block_name};
        let i = self.active_tab;
        if plan.entities.is_empty() {
            return Err(crate::tr!("ifc-xref", "job-failed"));
        }
        let block = options.output == Output::Block;
        let degrees = options.rotation_degrees()
            .ok_or_else(|| crate::tr!("ifc2plan", "invalid-rotation"))?;
        // Keep cardinal directions exact, even with large model coordinates.
        let (sin, cos) = match degrees {
            0.0 => (0., 1.),
            90.0 => (1., 0.),
            180.0 => (0., -1.),
            270.0 => (-1., 0.),
            _ => degrees.to_radians().sin_cos(),
        };
        let scale = 1. / crate::entities::units::insunits_to_mm(options.host_units).unwrap_or(1.);
        let at = Vector3::new(point[0], point[1], 0.);
        for entity in &mut plan.entities {
            let EntityType::Line(line) = entity else {
                return Err(crate::tr!("ifc-xref", "job-failed"));
            };
            for p in [&mut line.start, &mut line.end] {
                let (x, y) = (p.x * scale, p.y * scale);
                // Block definitions stay local. Only loose lines need the
                // rotation and translation baked into their coordinates.
                (p.x, p.y) = if block {
                    (x, y)
                } else {
                    (at.x + cos * x - sin * y, at.y + sin * x + cos * y)
                };
                if !p.x.is_finite() || !p.y.is_finite() {
                    return Err(crate::tr!("ifc2plan", "check-values"));
                }
            }
        }
        let line_count = plan.entities.len();
        let hatch_count = if options.hatch_cut {
            let mut hatches = ifc_plan::hatch::cut_hatches(&plan.entities, 0.05 * scale);
            let n = hatches.len();
            if n > 0 {
                // Draw solid poché beneath the cut outlines.
                hatches.extend(plan.entities);
                plan.entities = hatches;
            }
            n
        } else {
            0
        };
        self.push_undo_snapshot(i, "IFC2PLAN");
        let scene = &mut self.tabs[i].scene;
        let empty = scene.session.document.entities().next().is_none();
        let result = (|| -> Result<(), String> {
            let doc = &mut scene.session.document;
            if doc.app_ids.get(ifc_plan::source::APPLICATION).is_none() {
                let mut app_id = document::tables::AppId::new(ifc_plan::source::APPLICATION);
                app_id.handle = doc.allocate_handle();
                doc.app_ids.add(app_id).map_err(|e| e.to_string())?;
            }
            options.layers.apply(doc, &mut plan.entities, current)?;
            if block {
                let taken: Vec<_> = doc.block_records.iter().map(|b| b.name.as_str()).collect();
                let name = unique_block_name(&path_to_block_name(file), &taken);
                scene
                    .define_block_from_owned_entities(plan.entities, &name, glam::DVec3::ZERO)
                    .map_err(|e| format!("{e:?}"))?;
                let mut insert = document::entities::Insert::new(name, at);
                insert.rotation = degrees.to_radians();
                insert.common.layer = current.to_owned();
                scene.add_entity(EntityType::Insert(Box::new(insert)));
            } else {
                scene.add_entities(plan.entities);
            }
            Ok(())
        })();
        if result.is_err() {
            self.undo_steps_reported(1, false);
            return result;
        }
        if empty && options.location != Location::Pick {
            scene.fit_all();
        }
        self.tabs[i].dirty = true;
        self.refresh_layer_panel();
        self.refresh_properties();
        if hatch_count > 0 {
            self.command_line.push_output(&format!(
                "IFC2PLAN: {line_count} lines, {hatch_count} cut hatches."
            ));
        } else {
            self.command_line
                .push_output(&format!("IFC2PLAN: {line_count} lines."));
        }
        Ok(())
    }
}
