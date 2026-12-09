//! PROCESSLINEWORK: coded COGO points joined into 3D polylines by a code
//! table, as one undo step (#4434). The rules are in
//! `modules::civil::linework`; this reads the points and writes the lines.
//!
//! - `PROCESSLINEWORK` runs on the selected COGO points, or asks for a
//!   point group (or another code table).
//! - `PROCESSLINEWORK GROUP <name>` runs on a point group (`_All Points`
//!   when the name is empty).
//! - `PROCESSLINEWORK TABLE <file>` sets the code table, remembered in the
//!   user settings. Without one the example table that ships with the
//!   application is used.

use document::classes::civil as c3d;
use document::types::Vector3;
use document::{EntityType, Handle};
use iced::Task;

use crate::app::{Message, OpenCADStudio};
use crate::modules::civil::linework::{self, CodeTable, Shot};

/// The example code table in `assets/`, used until the user picks one.
pub const EXAMPLE_TABLE: &str = include_str!("../../../assets/linework/linework_codes_example.csv");

const PROMPT: &str = "PROCESSLINEWORK  Points to process [Group/Table] <Group>:";

/// The code table the command uses: the user's file when one is set,
/// else the example. An unreadable or wrong file is an error.
fn code_table(path: Option<&str>) -> Result<(CodeTable, String), String> {
    let Some(path) = path.filter(|p| !p.is_empty()) else {
        return CodeTable::parse(EXAMPLE_TABLE)
            .map(|t| (t, crate::t!("the example code table").into_owned()));
    };
    let bytes = std::fs::read(path)
        .map_err(|_| crate::tf!("Unable to read the code table: {}", path).into_owned())?;
    CodeTable::parse(&String::from_utf8_lossy(&bytes))
        .map(|t| (t, path.to_string()))
        .map_err(|e| crate::tf!("Code table {}: {}", path, e).into_owned())
}

/// The COGO point number of entity `e`, when it is one.
fn cogo_number(e: &EntityType) -> Option<u32> {
    match e {
        EntityType::Extended(x) => match &x.data {
            document::entities::ExtendedEntityData::Arch(a) => a.cogo_point_number(),
            _ => None,
        },
        _ => None,
    }
}

/// The drawing's COGO points whose numbers are in `numbers`, as shots in
/// import order (the order of the drawing's point database).
fn shots(doc: &document::Document, numbers: &[u32]) -> Vec<Shot> {
    let numbers: std::collections::HashSet<u32> = numbers.iter().copied().collect();
    c3d::cogo_points(doc)
        .into_iter()
        .enumerate()
        .filter(|(_, p)| numbers.contains(&p.number))
        .map(|(k, p)| Shot {
            number: p.number,
            at: [p.position.x, p.position.y, p.position.z],
            description: p.description,
            order: Some(k),
        })
        .collect()
}

fn start_processlinework(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    let mut words = command_text.trim_start().splitn(3, char::is_whitespace);
    let _verb = words.next();
    let sub = words
        .next()
        .map(str::to_ascii_uppercase)
        .filter(|s| !s.is_empty());
    let rest = words.next().map(|p| p.trim().trim_matches('"').to_string());
    match (sub.as_deref(), rest) {
        (None, _) => {
            let doc = &app.tabs[i].scene.session.document;
            let selected: Vec<u32> = app.tabs[i]
                .scene
                .selected_handles_in_order()
                .into_iter()
                .filter_map(|h| doc.get_entity(h).and_then(cogo_number))
                .collect();
            if !selected.is_empty() {
                app.tabs[i].scene.session.deselect_all();
                app.process_linework(i, &selected);
                return Some(app.finish_dispatch(command_text));
            }
            let command = crate::command::KeywordCommand::new(
                "PROCESSLINEWORK",
                PROMPT,
                vec![("Group", "GROUP", None), ("Table", "TABLE", None)],
            )
            .with_default("GROUP");
            app.command_line
                .push_info(&crate::command::CadCommand::prompt(&command));
            app.tabs[i].active_cmd = Some(Box::new(command));
            Some(app.finish_dispatch(command_text))
        }
        (Some("GROUP"), None) => {
            let command = crate::command::FreeTextValuePromptCommand::new(
                "PROCESSLINEWORK GROUP",
                "Point group name <_All Points>:",
            );
            app.command_line
                .push_info(&crate::command::CadCommand::prompt(&command));
            app.tabs[i].active_cmd = Some(Box::new(command));
            Some(app.finish_dispatch(command_text))
        }
        (Some("GROUP"), Some(name)) => {
            let name = if name.is_empty() {
                "_All Points".to_string()
            } else {
                name
            };
            let doc = &app.tabs[i].scene.session.document;
            match super::point_tools::point_groups(doc)
                .into_iter()
                .find(|g| g.0.eq_ignore_ascii_case(&name))
            {
                Some(group) => app.process_linework(i, &group.2),
                None => app
                    .command_line
                    .push_error(&crate::tf!("No point group named {}.", name)),
            }
            Some(Task::none())
        }
        (Some("TABLE"), None) if !crate::sys::file_dia() => {
            let command = crate::command::FreeTextValuePromptCommand::new(
                "PROCESSLINEWORK TABLE",
                "Enter code table file name:",
            );
            app.command_line
                .push_info(&crate::command::CadCommand::prompt(&command));
            app.tabs[i].active_cmd = Some(Box::new(command));
            Some(app.finish_dispatch(command_text))
        }
        (Some("TABLE"), None) => {
            let filters = vec![(
                crate::t!("Code tables (*.csv)").into_owned(),
                vec!["csv".to_string(), "txt".to_string()],
            )];
            let title = crate::t!("Select Code Table").into_owned();
            Some(Task::perform(
                super::dgn_import::pick(title, filters),
                |path| match path {
                    Some(path) => Message::Command(format!("PROCESSLINEWORK TABLE {path}")),
                    None => Message::Noop,
                },
            ))
        }
        (Some("TABLE"), Some(path)) if path.is_empty() => Some(Task::none()),
        (Some("TABLE"), Some(path)) => {
            match code_table(Some(&path)) {
                Ok((table, _)) => {
                    app.prefs.linework_table = Some(path.clone());
                    app.save_config();
                    app.command_line.push_info(&crate::tf!(
                        "PROCESSLINEWORK: code table {} ({} code(s), {} control word(s)).",
                        path,
                        table.codes.len(),
                        table.controls.len()
                    ));
                }
                Err(e) => app.command_line.push_error(&e),
            }
            Some(Task::none())
        }
        (Some(other), _) => {
            app.command_line
                .push_error(&crate::tf!("Unknown PROCESSLINEWORK option: {}", other));
            Some(Task::none())
        }
    }
}

impl OpenCADStudio {
    /// The COGO points numbered `numbers` joined into 3D polylines on their
    /// codes' layers, then the report on the command line.
    pub(crate) fn process_linework(&mut self, i: usize, numbers: &[u32]) {
        let (table, source) = match code_table(self.prefs.linework_table.as_deref()) {
            Ok(t) => t,
            Err(e) => {
                self.command_line.push_error(&e);
                return;
            }
        };
        let shots = shots(&self.tabs[i].scene.session.document, numbers);
        if shots.is_empty() {
            self.command_line
                .push_error(&crate::t!("PROCESSLINEWORK: no COGO points to process."));
            return;
        }
        let work = linework::process(&shots, &table);
        if !work.lines.is_empty() {
            self.push_undo_snapshot(i, "PROCESSLINEWORK");
        }
        let mut added: Vec<(Handle, crate::scene::ChangeKind)> = Vec::new();
        for line in &work.lines {
            let scene = &mut self.tabs[i].scene;
            if !scene.session.document.layers.contains(&line.layer) {
                scene.ensure_layer(&line.layer);
            }
            let points = linework::densify(&line.vertices, line.closed, linework::ARC_STEP_DEG);
            let mut pl = document::entities::Polyline3D::from_points(
                points
                    .iter()
                    .map(|p| Vector3::new(p[0], p[1], p[2]))
                    .collect(),
            );
            if line.closed {
                pl.close();
            }
            pl.common.layer = line.layer.clone();
            let h = scene.add_entity(EntityType::Polyline3D(pl));
            added.push((h, crate::scene::ChangeKind::Added));
        }
        self.tabs[i].scene.bump_entities(&added);
        self.tabs[i].dirty |= !added.is_empty();
        self.command_line.push_info(&crate::tf!(
            "PROCESSLINEWORK: {} point(s) with {}: {} line(s), {} point(s), {} warning(s).",
            shots.len(),
            source,
            work.lines.len(),
            work.points.len(),
            work.warnings.len()
        ));
        for row in linework::report(&work) {
            self.command_line.push_info(&row);
        }
    }
}

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| cmd
        .split_whitespace()
        .next()
        .is_some_and(|verb| verb.eq_ignore_ascii_case("PROCESSLINEWORK")),
    start: start_processlinework,
});

inventory::submit!(crate::command::CommandRegistration {
    names: &["PROCESSLINEWORK"]
});

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::OpenCADStudio;

    /// A new drawing with the points of `csv` (PNEZD) imported from a file,
    /// as IMPORTPOINTS does.
    fn app_with_points(csv: &str, name: &str) -> (OpenCADStudio, usize) {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let dir = std::env::temp_dir().join(format!("ocs_linework_{}_{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("points.csv");
        std::fs::write(&file, csv).unwrap();
        let i = app.active_tab;
        app.import_points(i, "PNEZD", &file.to_string_lossy());
        (app, i)
    }

    /// `text` as the command line hands it to the command (spaces kept).
    fn run(app: &mut OpenCADStudio, text: &str) {
        let i = app.active_tab;
        let _ = start_processlinework(app, text, i);
    }

    fn polylines(app: &OpenCADStudio) -> Vec<(String, Vec<[f64; 3]>, bool)> {
        app.tabs[app.active_tab]
            .scene
            .session
            .document
            .entities()
            .filter_map(|e| match e {
                EntityType::Polyline3D(p) => Some((
                    p.common.layer.clone(),
                    p.vertices
                        .iter()
                        .map(|v| [v.position.x, v.position.y, v.position.z])
                        .collect(),
                    p.is_closed(),
                )),
                _ => None,
            })
            .collect()
    }

    const POINTS: &str = "\
1,0,0,10,EP01
2,0,5,10,EP02
3,0,10,10.1,EP01
4,3,3,10,TREE
5,10,5,10,EP02
6,0,20,10.2,EP01 kerb drop
7,50,50,9,PIT1
8,50,52,9,PIT1
9,51,52,9,PIT1
10,60,60,9,XX1
12,61,60,9,XX1
11,70,70,9,TK1
";

    #[test]
    fn coded_points_become_3d_polylines_in_one_undo_step() {
        let (mut app, i) = app_with_points(POINTS, "group");
        assert_eq!(
            c3d::cogo_points(&app.tabs[i].scene.session.document).len(),
            12,
            "the file is imported"
        );
        run(&mut app, "PROCESSLINEWORK GROUP _All Points");
        assert_eq!(app.command_line.last_error, None);
        let mut lines = polylines(&app);
        lines.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.len().cmp(&b.1.len())));
        assert_eq!(lines.len(), 4, "{lines:?}");
        assert_eq!(lines[0].0, "PIT");
        assert!(lines[0].2, "the pit closes");
        assert_eq!(lines[0].1.len(), 4, "3 shots near 90° make a rectangle");
        assert_eq!(
            lines[1],
            (
                "ROAD-EDGE".to_string(),
                vec![[5.0, 0.0, 10.0], [5.0, 10.0, 10.0]],
                false
            ),
            "EP02 (N=5)"
        );
        assert_eq!(
            lines[2],
            (
                "ROAD-EDGE".to_string(),
                vec![[0.0, 0.0, 10.0], [10.0, 0.0, 10.1], [20.0, 0.0, 10.2]],
                false
            ),
            "EP01 joins across the others"
        );
        assert_eq!(lines[3].0, "UNKNOWN-FEATURES");
        let doc = &app.tabs[i].scene.session.document;
        assert!(doc.layers.contains("ROAD-EDGE") && doc.layers.contains("PIT"));
        let log: String = app
            .command_line
            .history
            .iter()
            .map(|e| format!("{}\n", e.text))
            .collect();
        assert!(
            log.contains("Point 10: code XX1 is not in the code table"),
            "{log}"
        );
        assert!(
            log.contains("Point 11: TK1: a line code with one shot"),
            "{log}"
        );
        let _ = app.update(crate::app::Message::History(
            crate::ui::messages::HistoryMsg::Undo,
        ));
        assert!(polylines(&app).is_empty(), "one undo takes back every line");
        assert_eq!(
            c3d::cogo_points(&app.tabs[i].scene.session.document).len(),
            12,
            "the points stay"
        );
    }

    #[test]
    fn a_picked_table_is_remembered_and_a_bad_one_refused() {
        let (mut app, _) = app_with_points("1,0,0,0,AB1\n2,1,0,0,AB1\n", "table");
        let dir = std::env::temp_dir().join(format!("ocs_linework_{}_table", std::process::id()));
        let good = dir.join("codes.csv");
        std::fs::write(
            &good,
            "code,type,layer,rule,description\nAB,line,MY-LAYER,,\n",
        )
        .unwrap();
        let bad = dir.join("bad.csv");
        std::fs::write(&bad, "AB,arc,X,,\n").unwrap();
        run(
            &mut app,
            &format!("PROCESSLINEWORK TABLE {}", bad.to_string_lossy()),
        );
        assert!(
            app.command_line
                .last_error
                .as_deref()
                .is_some_and(|e| e.contains("line 1: unknown type")),
            "{:?}",
            app.command_line.last_error
        );
        assert_eq!(app.prefs.linework_table, None);
        let path = good.to_string_lossy().to_string();
        run(&mut app, &format!("PROCESSLINEWORK TABLE {path}"));
        assert_eq!(app.prefs.linework_table.as_deref(), Some(path.as_str()));
        run(&mut app, "PROCESSLINEWORK GROUP ");
        let lines = polylines(&app);
        assert_eq!(lines.len(), 1, "an empty group name is _All Points");
        assert_eq!(lines[0].0, "MY-LAYER");
    }

    #[test]
    fn the_example_table_parses() {
        let (table, _) = code_table(None).unwrap();
        assert!(table.codes.iter().any(|c| c.code == "EP"));
    }
}
