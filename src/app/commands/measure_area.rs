//! `MEASUREAREA` (`MEASUREGEOM` › Area by point): a click inside a closed
//! region adds it to a list with its area and perimeter, a click in a region
//! of the list takes it out again (#6468). Nothing in the drawing changes.

use super::*;
use crate::command::{AreaPreviewRegion, AreaPreviewSource, CadCommand, CmdOption, CmdResult, InputKind, WorkingPlane};
use crate::modules::draw::inquiry::measuregeom::{ClosedAreas, PickedArea};
use crate::scene::model::wire_model::WireModel;
use glam::DVec3;

const NAME: &str = "MEASUREAREA";

struct Region {
    /// The number in its name, S1, S2 …: it stays when others go.
    number: usize,
    plane: WorkingPlane,
    area: PickedArea,
}

#[derive(Default)]
pub(in crate::app) struct AreaState {
    regions: Vec<Region>,
    named: usize,
    /// What encloses regions in the drawing, read at the first pick.
    sources: Option<ClosedAreas>,
}

struct AreaByPointCommand {
    counted: usize,
    regions: Vec<AreaPreviewRegion>,
    marks: Vec<(DVec3, String)>,
    /// The edges the perimeters count: outlines and openings.
    edges: Vec<WireModel>,
}

fn step(line: impl std::fmt::Display) -> CmdResult {
    CmdResult::Dispatch(format!("MEASUREAREASTEP {line}"))
}

impl CadCommand for AreaByPointCommand {
    fn name(&self) -> &'static str {
        NAME
    }

    fn prompt(&self) -> String {
        crate::t!("MEASUREAREA  Click inside a closed region to add it or take it out:").into_owned()
    }

    fn options(&self) -> Vec<CmdOption> {
        if self.counted > 0 { vec![CmdOption::new("Clear", "C")] } else { Vec::new() }
    }

    fn input_kind(&self) -> InputKind {
        InputKind::Point
    }

    fn point_step_accepts_keywords(&self) -> bool {
        true
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let word = text.trim().trim_start_matches('_').to_ascii_uppercase();
        matches!(word.as_str(), "C" | "CLEAR").then(|| step("clear"))
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        step(format!("pick {} {} {}", pt.x, pt.y, pt.z))
    }

    fn on_enter(&mut self) -> CmdResult {
        step("done")
    }

    fn on_escape(&mut self) -> CmdResult {
        step("cancel")
    }

    fn point_step_details(&self) -> Option<&dyn crate::command::PointStepDetails> {
        Some(self)
    }

    fn host_display(&self) -> Option<&dyn crate::command::HostDisplay> {
        Some(self)
    }

    fn preview_extras(&self) -> Option<&dyn crate::command::PreviewExtras> {
        Some(self)
    }
}

impl crate::command::PreviewExtras for AreaByPointCommand {
    fn persistent_preview_wires(&self) -> Vec<WireModel> {
        self.edges.clone()
    }
}

impl crate::command::PointStepDetails for AreaByPointCommand {
    fn wants_raw_point(&self) -> bool {
        true
    }
}

impl crate::command::HostDisplay for AreaByPointCommand {
    fn area_preview_regions(&self) -> Option<Vec<AreaPreviewRegion>> {
        Some(self.regions.clone())
    }

    fn area_marks(&self) -> &[(DVec3, String)] {
        &self.marks
    }
}

impl OpenCADStudio {
    /// The command, its fills and the list as the state has them.
    fn show_areas(&mut self, i: usize) {
        let regions = &self.dialogs.picked_areas.regions;
        let command = AreaByPointCommand {
            counted: regions.len(),
            regions: regions
                .iter()
                .map(|region| AreaPreviewRegion {
                    source: AreaPreviewSource::Measured { rings: region.area.rings.clone(), plane: region.plane },
                    subtract: false,
                })
                .collect(),
            marks: regions
                .iter()
                .map(|region| {
                    let [x, y] = region.area.centre;
                    (region.plane.to_world(DVec3::new(x, y, 0.0)), format!("S{}", region.number))
                })
                .collect(),
            edges: regions
                .iter()
                .flat_map(|region| region.area.rings.iter().map(move |ring| (region, ring)))
                .map(|(region, ring)| {
                    let closed = ring.iter().chain(ring.first());
                    let points = closed.map(|&[x, y]| region.plane.to_world(DVec3::new(x, y, 0.0)).to_array()).collect();
                    WireModel::halo(&format!("S{}", region.number), points, WireModel::SELECTED)
                })
                .collect(),
        };
        self.command_line.push_info(&command.prompt());
        self.command_line.set_step_options(command.options());
        self.tabs[i].active_cmd = Some(Box::new(command));
        self.refresh_active_cmd_preview(i);
        self.refresh_area_preview(i);
        if !self.lifecycle.headless {
            let lines = self.area_lines();
            let total = self.areas_total();
            self.show_measure_list(crate::t!("Area by Point").into_owned(), None, lines, total);
        }
    }

    fn area_lines(&self) -> Vec<(String, String)> {
        let list = &self.dialogs.measure_list;
        self.dialogs
            .picked_areas
            .regions
            .iter()
            .map(|region| {
                let (area, perimeter) = (list.area(region.area.area), list.length(region.area.perimeter));
                (
                    format!("S{}  {}", region.number, crate::tf!("Area {area}")),
                    crate::tf!("Perimeter {perimeter}").into_owned(),
                )
            })
            .collect()
    }

    fn areas_total(&self) -> String {
        let regions = &self.dialogs.picked_areas.regions;
        let area = self.dialogs.measure_list.area(regions.iter().map(|region| region.area.area).sum());
        let perimeter = self.dialogs.measure_list.length(regions.iter().map(|region| region.area.perimeter).sum());
        let count = regions.len();
        crate::tf!("Total of {count} region(s): area {area}, perimeter {perimeter}").into_owned()
    }

    fn pick_area(&mut self, i: usize, at: DVec3) {
        let plane = if self.tabs[i].editing_model_space() {
            self.tabs[i].ucs_xform().working_plane()
        } else {
            WorkingPlane::default()
        };
        let state = &mut self.dialogs.picked_areas;
        let on = |plane: WorkingPlane| {
            let local = plane.to_local(at);
            [local.x, local.y]
        };
        if let Some(place) = state.regions.iter().position(|region| region.area.contains(on(region.plane))) {
            state.regions.remove(place);
            return;
        }
        if state.sources.as_ref().is_none_or(|sources| sources.plane() != plane) {
            state.sources = Some(ClosedAreas::read(&self.tabs[i].scene, plane));
        }
        match state.sources.as_ref().and_then(|areas| areas.around(on(plane))) {
            Some(area) => {
                state.named += 1;
                state.regions.push(Region { number: state.named, plane, area });
            }
            None => self.command_line.push_error(crate::t!("No closed boundary around this point.").as_ref()),
        }
    }

    pub(super) fn area_step(&mut self, i: usize, line: &str) -> Task<Message> {
        if !self.measures_in_list(i, NAME) {
            return Task::none();
        }
        let mut words = line.split_whitespace();
        match words.next().unwrap_or("") {
            "pick" => {
                let at: Vec<f64> = words.filter_map(|word| word.parse().ok()).collect();
                if let [x, y, z] = at.as_slice() {
                    self.pick_area(i, DVec3::new(*x, *y, *z));
                }
            }
            "clear" => self.dialogs.picked_areas.regions.clear(),
            "copy" => return iced::clipboard::write(self.areas_total()).discard(),
            "remove" => {
                let regions = &mut self.dialogs.picked_areas.regions;
                if let Some(row) = words.next().and_then(|word| word.parse().ok()).filter(|row| *row < regions.len()) {
                    regions.remove(row);
                }
            }
            what @ ("done" | "cancel") => {
                if what == "done" {
                    for (area, perimeter) in self.area_lines() {
                        self.command_line.push_output(&format!("{area}  {perimeter}"));
                    }
                    let total = self.areas_total();
                    self.command_line.push_output(&total);
                } else {
                    self.command_line.push_info(crate::t!("*Cancel*").as_ref());
                }
                self.close_measure_list();
                self.tabs[i].active_cmd = None;
                self.tabs[i].scene.clear_preview_wire();
                return self.finish_dispatch(NAME);
            }
            _ => {}
        }
        if self.lifecycle.headless {
            let total = self.areas_total();
            self.command_line.push_output(&total);
        }
        self.show_areas(i);
        Task::none()
    }
}

fn start_measure_area(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.start_measure_list(i, NAME);
    app.tabs[i].scene.session.deselect_all();
    app.show_areas(i);
    Some(app.finish_dispatch(command_text))
}

fn start_area_step(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let rest = command_text.split_once(' ').map_or("", |(_, rest)| rest).to_string();
    Some(app.area_step(i, &rest))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(&["MEASUREAREA"], start_measure_area));
inventory::submit!(crate::app::commands::AppCommandStart::internal(&["MEASUREAREASTEP"], start_area_step));
inventory::submit!(crate::app::commands::AppCommandPrefix { prefix: "MEASUREAREASTEP ", start: start_area_step });

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::StepInput;

    fn app(lines: &[&str]) -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        for line in lines {
            let _ = app.run_command_line(line);
        }
        app.finish_all_pending_history();
        let _ = app.run_command_line("MEASUREAREA");
        app
    }

    fn pick(app: &mut OpenCADStudio, x: f64, y: f64) {
        let _ = app.feed_command(StepInput::Point(DVec3::new(x, y, 0.0)));
    }

    /// The names in the list, and the sums in square metres and metres of a
    /// drawing in millimetres.
    fn sums(app: &OpenCADStudio) -> (Vec<usize>, [f64; 2]) {
        let regions = &app.dialogs.picked_areas.regions;
        let round = |value: f64| (value * 1e6).round() / 1e6;
        let area: f64 = regions.iter().map(|region| region.area.area).sum();
        let perimeter: f64 = regions.iter().map(|region| region.area.perimeter).sum();
        (regions.iter().map(|region| region.number).collect(), [round(area / 1e6), round(perimeter / 1e3)])
    }

    #[test]
    fn empty_area_totals_have_no_minus_sign() {
        let mut app = app(&["RECTANG 0,0 4000,3000"]);
        let check_empty = |app: &OpenCADStudio| {
            assert!(app.dialogs.picked_areas.regions.is_empty());
            let total = app.areas_total();
            assert!(!total.contains("-0"), "{total}");
        };
        for to in [None, Some(2)] {
            app.dialogs.measure_list.set_units(0, to);
            check_empty(&app);
            for action in ["pick", "remove 0", "clear"] {
                pick(&mut app, 2000.0, 1500.0);
                assert_eq!(sums(&app).1, [12.0, 14.0]);
                if action == "pick" {
                    pick(&mut app, 2000.0, 1500.0);
                } else {
                    let _ = app.measure_step(action);
                }
                check_empty(&app);
            }
        }
    }

    /// The first example of #6468: a semicircle and a square.
    #[test]
    fn clicked_regions_add_up_and_go_again() {
        let mut app = app(&["ARC 0,0 2000,2000 4000,0", "LINE 0,0 4000,0 ", "RECTANG 5000,0 7000,2000"]);
        let i = app.active_tab;
        let depth = app.tabs[i].history.undo_stack.len();
        pick(&mut app, 2000.0, 1000.0);
        pick(&mut app, 6000.0, 1000.0);
        assert_eq!(sums(&app), (vec![1, 2], [10.283185, 18.283185]));
        let [x, y] = app.dialogs.picked_areas.regions[0].area.centre;
        assert!((x - 2000.0).abs() < 0.01 && (y - 848.826).abs() < 0.01, "{x} {y}");
        let marks = app.tabs[i].active_cmd.as_ref().unwrap().host_display().unwrap().area_marks().len();
        assert_eq!(marks, 2);
        app.dialogs.measure_list.set_units(0, Some(2));
        assert!(app.areas_total().contains("m²"), "{}", app.areas_total());
        // Open space keeps the list; a click anywhere in the semicircle, or
        // the × of its row, takes it out. The square keeps its name.
        pick(&mut app, 9000.0, 9000.0);
        assert_eq!(sums(&app).0, [1, 2]);
        pick(&mut app, 1000.0, 500.0);
        assert_eq!(sums(&app), (vec![2], [4.0, 8.0]));
        pick(&mut app, 2000.0, 1000.0);
        assert_eq!(sums(&app).0, [2, 3]);
        let _ = app.measure_step("remove 1");
        assert_eq!(sums(&app), (vec![2], [4.0, 8.0]));
        let _ = app.feed_active_cmd("C");
        assert!(sums(&app).0.is_empty() && app.tabs[i].active_cmd.is_some());
        pick(&mut app, 6000.0, 1000.0);
        assert!(app.tool_form().is_some() && !app.tabs[i].scene.previews.preview_hatches.is_empty());
        let _ = app.feed_command(StepInput::Enter);
        assert!(app.tabs[i].active_cmd.is_none() && app.tool_form().is_none());
        assert!(app.tabs[i].scene.previews.preview_hatches.is_empty());
        app.finish_all_pending_history();
        assert_eq!(app.tabs[i].history.undo_stack.len(), depth);
        // Cancel in the list, and another command, end it too.
        let _ = app.run_command_line("MEASUREAREA");
        let _ = app.on_plugin_dialog_cancel();
        assert!(app.tabs[i].active_cmd.is_none() && app.tool_form().is_none());
        let _ = app.run_command_line("MEASUREAREA");
        let _ = app.update(Message::Command("LINE".into()));
        assert!(app.measure_list_lost_its_command() || app.tool_form().is_none());
    }

    /// The second example: rooms between walls that run past the corners.
    #[test]
    fn rooms_between_untrimmed_walls() {
        let walls = |top_end: &str| {
            [
                "LINE -200,0 6200,0 ".to_string(),
                format!("LINE -200,3000 {top_end},3000 "),
                "LINE 0,-200 0,3200 ".into(),
                "LINE 4000,-200 4000,3200 ".into(),
                "LINE 6000,-200 6000,3200 ".into(),
            ]
        };
        let lines = walls("6200");
        let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
        let mut whole = app(&lines);
        pick(&mut whole, 3999.9, 1500.0);
        assert_eq!(sums(&whole).1, [12.0, 14.0]);
        pick(&mut whole, 4000.1, 1500.0);
        assert_eq!(sums(&whole).1, [18.0, 24.0]);
        pick(&mut whole, 2000.0, 1500.0);
        assert_eq!(sums(&whole).1, [6.0, 10.0]);
        // A gap of 1 mm at a corner leaves the room open.
        let lines = walls("5999");
        let mut open = app(&lines.iter().map(String::as_str).collect::<Vec<_>>());
        pick(&mut open, 2000.0, 1500.0);
        pick(&mut open, 5000.0, 1500.0);
        assert_eq!(sums(&open), (vec![1], [12.0, 14.0]));
        // An opening is left out, its edge counts.
        let lines = walls("6200");
        let opening = ["RECTANG 500,500 1500,1500"];
        let mut holed = app(&lines.iter().map(String::as_str).chain(opening).collect::<Vec<_>>());
        pick(&mut holed, 2000.0, 1500.0);
        assert_eq!(sums(&holed).1, [11.0, 18.0]);
    }

    /// A room that is only a hatch, with an opening, beside one with its
    /// outline: the example of #6502. Then a frame around both.
    #[test]
    fn a_hatch_without_its_outline_is_a_region() {
        use document::entities::{BoundaryEdge, BoundaryPath, BoundaryPathFlags, EntityType, Hatch, PolylineEdge};
        use document::types::Vector2;
        let mut app = app(&["RECTANG 4000,0 6000,3000"]);
        let i = app.active_tab;
        let ring = |[x0, y0, x1, y1]: [f64; 4], flags: BoundaryPathFlags| {
            let corners = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)];
            let corners = corners.map(|(x, y)| Vector2::new(x, y)).to_vec();
            let mut path = BoundaryPath::with_flags(flags);
            path.edges.push(BoundaryEdge::Polyline(PolylineEdge::new(corners, true)));
            path
        };
        let mut room = Hatch::new();
        room.paths = vec![
            ring([0.0, 0.0, 4000.0, 3000.0], BoundaryPathFlags::EXTERNAL),
            ring([500.0, 500.0, 1500.0, 1500.0], BoundaryPathFlags::DEFAULT),
            // The gap around a text is no opening.
            ring([2500.0, 2000.0, 3500.0, 2500.0], BoundaryPathFlags::TEXTBOX),
        ];
        let mut beside = Hatch::new();
        beside.paths = vec![ring([4000.0, 0.0, 6000.0, 3000.0], BoundaryPathFlags::EXTERNAL)];
        for hatch in [room, beside] {
            app.tabs[i].scene.add_entity(EntityType::Hatch(Box::new(hatch)));
        }
        for frame in [false, true] {
            if frame {
                let _ = app.feed_command(StepInput::Enter);
                let _ = app.run_command_line("RECTANG -5000,-5000 15000,9000");
                let _ = app.run_command_line("MEASUREAREA");
            }
            pick(&mut app, 2000.0, 1500.0);
            assert_eq!(sums(&app).1, [11.0, 18.0], "frame {frame}");
            pick(&mut app, 5000.0, 1500.0);
            assert_eq!(sums(&app).1, [17.0, 28.0], "frame {frame}");
            // The outlines of both, and of the opening.
            let halos = || app.tabs[i].scene.previews.preview_wires.iter().filter(|wire| wire.is_halo()).count();
            assert_eq!(halos(), 3);
            pick(&mut app, 2000.0, 1500.0);
            assert_eq!(sums(&app).1, [6.0, 10.0]);
            pick(&mut app, 5000.0, 1500.0);
            assert!(sums(&app).0.is_empty());
            assert!(app.tabs[i].scene.previews.preview_wires.is_empty());
        }
    }

    /// The drawing of #6507: frames of 6 x 5 m around a room of 4 x 3 m that
    /// is a hatch, one in a block, and one in a block with its outline.
    #[test]
    fn the_gap_around_a_hatch_is_a_region_of_its_own() {
        use document::entities::{BoundaryEdge, BoundaryPath, BoundaryPathFlags, EntityType, Hatch, Insert, LwPolyline, PolylineEdge};
        use document::types::{Vector2, Vector3};
        let corners = |x: f64, y: f64, width: f64, height: f64| {
            [(0.0, 0.0), (width, 0.0), (width, height), (0.0, height)].map(|(a, b)| Vector2::new(x + a, y + b)).to_vec()
        };
        let room = |x: f64, y: f64, width: f64, height: f64| {
            let mut path = BoundaryPath::with_flags(BoundaryPathFlags::EXTERNAL);
            path.edges.push(BoundaryEdge::Polyline(PolylineEdge::new(corners(x, y, width, height), true)));
            let mut hatch = Hatch::new();
            hatch.paths = vec![path];
            EntityType::Hatch(Box::new(hatch))
        };
        let mut app = app(&[]);
        let _ = app.feed_command(StepInput::Enter);
        let i = app.active_tab;
        let scene = &mut app.tabs[i].scene;
        let mut outline = LwPolyline::from_points(corners(0.0, 0.0, 2000.0, 1500.0));
        outline.is_closed = true;
        scene.define_block_raw("BARE", Vector3::ZERO, vec![room(0.0, 0.0, 2000.0, 1500.0)]);
        scene.define_block_raw("LINED", Vector3::ZERO, vec![room(0.0, 0.0, 2000.0, 1500.0), EntityType::LwPolyline(outline)]);
        let nested = EntityType::Insert(Box::new(Insert::new("BARE", Vector3::ZERO)));
        scene.define_block_raw("NESTED", Vector3::ZERO, vec![nested]);
        scene.add_entity(room(0.0, 0.0, 4000.0, 3000.0));
        for (n, block) in ["BARE", "LINED", "NESTED"].into_iter().enumerate() {
            let at = Vector3::new(10_000.0 * (n + 1) as f64, 0.0, 0.0);
            scene.add_entity(EntityType::Insert(Box::new(Insert::new(block, at).with_scale(2.0, 2.0, 2.0))));
        }
        // Two rooms with a wall in common, one of them against the frame.
        scene.add_entity(room(40_000.0, 0.0, 4000.0, 3000.0));
        scene.add_entity(room(44_000.0, 0.0, 1000.0, 3000.0));
        for line in ["RECTANG 50000,0 52000,3000", "RECTANG 52000,0 54000,3000"] {
            let _ = app.run_command_line(line);
        }
        for n in 0..6 {
            let x = 10_000 * n;
            let _ = app.run_command_line(&format!("RECTANG {},-1000 {},4000", x - 1000, x + 5000));
        }
        let _ = app.run_command_line("MEASUREAREA");
        for n in 0..4 {
            let x = 10_000.0 * f64::from(n);
            let (inside, gap) = (x + 2000.0, x - 500.0);
            for (picks, wanted) in [
                (&[inside][..], [12.0, 14.0]),
                (&[gap], [18.0, 36.0]),
                (&[inside, gap], [30.0, 50.0]),
                (&[gap, inside], [30.0, 50.0]),
                (&[inside, gap, inside], [18.0, 36.0]),
                (&[inside, gap, gap], [12.0, 14.0]),
            ] {
                for x in picks {
                    pick(&mut app, *x, 1500.0);
                }
                assert_eq!(sums(&app).1, wanted, "frame {n}, {picks:?}");
                let _ = app.feed_active_cmd("C");
            }
        }
        // The frame less both rooms; their common wall is no edge of it.
        pick(&mut app, 39_500.0, 1500.0);
        assert_eq!(sums(&app).1, [15.0, 32.0]);
        pick(&mut app, 42_000.0, 1500.0);
        pick(&mut app, 44_500.0, 1500.0);
        assert_eq!(sums(&app).1, [30.0, 54.0]);
        let _ = app.feed_active_cmd("C");
        pick(&mut app, 49_500.0, 1500.0);
        assert_eq!(sums(&app).1, [18.0, 36.0]);
    }
}
