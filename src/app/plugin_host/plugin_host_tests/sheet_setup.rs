use super::*;

// ── API v108: sheet setups ──

use ocs_plugin_api::host::CommandRequest;
use ocs_plugin_api::ipc::protocol::{PluginRequest as Request, PluginResponse as Reply};
use ocs_plugin_api::ipc::server::handle_plugin_request;

/// Stands in for a plugin that is told of new sheets.
type SheetsMade =
    Box<dyn FnOnce(&mut HostSession<'_>, &str, &serde_json::Value) -> Result<(), String>>;

thread_local! {
    pub(in crate::app) static TEST_SHEETS_MADE: std::cell::RefCell<Option<SheetsMade>> =
        const { std::cell::RefCell::new(None) };
}

/// Stands in for the plugins that offer title blocks.
#[derive(Default)]
pub(in crate::app) struct SheetPlugins {
    /// As (id, name). None: ask the real ones.
    pub(in crate::app) plugins: Option<Vec<(String, String)>>,
    /// They are busy with a command.
    pub(in crate::app) busy: bool,
    /// The questions they got: the plugin and the paper.
    pub(in crate::app) begun: Vec<(String, glam::DVec2)>,
    /// What each plugin answers at the next wake.
    pub(in crate::app) answers: rustc_hash::FxHashMap<String, Result<serde_json::Value, String>>,
}

impl SheetPlugins {
    pub(in crate::app::plugin_host) fn begin(
        &mut self,
        plugin: &str,
        paper: glam::DVec2,
    ) -> Option<bool> {
        self.plugins.as_ref()?;
        if !self.busy {
            self.begun.push((plugin.to_owned(), paper));
        }
        Some(!self.busy)
    }
}

thread_local! {
    pub(in crate::app) static TEST_SHEET_PLUGINS: std::cell::RefCell<SheetPlugins> =
        std::cell::RefCell::new(SheetPlugins::default());
}

const OWN: &str = "test.sheets";

fn line(x: f64) -> EntityType {
    EntityType::Line(Line::from_coords(x, 0., 0., x + 1., 0., 0.))
}

fn send(host: &mut HostSession<'_>, request: Request) -> Reply {
    handle_plugin_request(host, OWN, request, &mut |_| {}, true)
}

fn begin() -> Request {
    Request::BeginUndoGroup {
        label: "own".into(),
    }
}

/// A drawing whose open step made the layout "SITE-1".
fn with_sheet() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    app.push_undo_snapshot(0, "PLANSHEETS");
    app.tabs[0].scene.add_layout("SITE-1").expect("layout");
    app
}

/// What the plugin does when it is told of the sheet, and its answer.
fn made(
    app: &mut OpenCADStudio,
    act: impl FnOnce(&mut HostSession<'_>) -> Result<(), String> + 'static,
) -> Result<(), String> {
    TEST_SHEETS_MADE.with(|own| {
        *own.borrow_mut() = Some(Box::new(move |host, plugin, _| {
            assert_eq!(plugin, OWN);
            act(host)
        }));
    });
    app.plugin_sheets_made(0, OWN, &serde_json::json!({}))
}

fn has_sheet(app: &OpenCADStudio) -> bool {
    let names = app.tabs[0].scene.layout_names();
    names.iter().any(|name| name == "SITE-1")
}

fn lines(app: &OpenCADStudio) -> usize {
    let document = &app.tabs[0].scene.session.document;
    document
        .entities()
        .filter(|entity| matches!(entity, EntityType::Line(_)))
        .count()
}

#[test]
fn the_group_of_the_plugin_joins_the_step_of_the_sheets() {
    let mut app = with_sheet();
    let before = app.tabs[0].history.undo_stack.len();
    made(&mut app, |host| {
        for x in [0.0, 5.0] {
            assert!(matches!(send(host, begin()), Reply::Ok));
            host.add_entity(line(x));
            assert!(matches!(send(host, Request::EndUndoGroup), Reply::Ok));
        }
        host.add_entity(line(9.0));
        Ok(())
    })
    .expect("drawn");
    assert_eq!(app.tabs[0].history.undo_stack.len(), before + 1);
    assert!(has_sheet(&app) && lines(&app) == 3);
    app.undo_steps(1);
    assert!(!has_sheet(&app) && lines(&app) == 0);
    app.redo_steps(1);
    assert!(has_sheet(&app) && lines(&app) == 3);
}

/// A plugin that takes back its own failed work with U would take the sheets.
#[test]
fn undo_is_refused_while_the_plugin_draws() {
    let mut app = with_sheet();
    app.active_tab = 0;
    app.finish_pending_history(0);
    let mut host = HostSession::new(&mut app, 0);
    let run = |host: &mut HostSession<'_>, line: &str| {
        host.run_command(CommandRequest::RunQuiet { line: line.into() })
    };
    run(&mut host, "U").expect("undo works before");
    run(&mut host, "REDO").expect("redo works before");
    drop(host);

    app.push_undo_snapshot(0, "PLANSHEETS");
    app.tabs[0].scene.add_layout("SITE-2").expect("layout");
    let before = app.tabs[0].history.undo_stack.len();
    made(&mut app, move |host| {
        host.add_entity(line(0.0));
        for text in ["U", "UNDO 1", "UNDO Back", "REDO"] {
            let _ = send(host, Request::EndUndoGroup);
            let answer = run(host, text).map(|outcome| outcome.error);
            assert!(
                matches!(&answer, Ok(Some(error)) if error.starts_with("Undo is not")),
                "{text}: {answer:?}"
            );
            let _ = host.run_command(CommandRequest::Cancel);
        }
        Err("the plugin gives up".to_string())
    })
    .expect_err("its own error");
    let names = app.tabs[0].scene.layout_names();
    assert!(names.iter().any(|name| name == "SITE-2"), "{names:?}");
    assert_eq!(lines(&app), 1);
    assert_eq!(app.tabs[0].history.undo_stack.len(), before + 1);
}

#[test]
fn the_step_lands_when_the_plugin_leaves_its_group_open() {
    let mut app = with_sheet();
    let before = app.tabs[0].history.undo_stack.len();
    made(&mut app, |host| {
        let _ = send(host, begin());
        host.add_entity(line(0.0));
        host.close_plugin_undo_groups(OWN);
        host.add_entity(line(5.0));
        Err("gone".to_string())
    })
    .expect_err("its own error");
    assert!(app.tabs[0].history.pending.is_none(), "the step is closed");
    assert_eq!(app.tabs[0].history.undo_stack.len(), before + 1);
    // The next change is a step of its own, and undo works again.
    app.push_undo_snapshot(0, "Draw");
    app.tabs[0].scene.add_entity(line(20.0));
    app.undo_steps(1);
    assert!(has_sheet(&app) && lines(&app) == 2);
    app.undo_steps(1);
    assert!(!has_sheet(&app) && lines(&app) == 0);
}

#[test]
fn commands_of_the_plugin_join_the_step_of_the_sheets() {
    let mut app = with_sheet();
    let before = app.tabs[0].history.undo_stack.len();
    made(&mut app, |host| {
        host.run_command(CommandRequest::RunQuiet {
            line: "-LAYER M TITLE ".into(),
        })
        .map(|_| ())
    })
    .expect("a command runs");
    let has_layer = |app: &OpenCADStudio| {
        let document = &app.tabs[0].scene.session.document;
        document.layers.get("TITLE").is_some()
    };
    assert!(has_layer(&app));
    assert_eq!(app.tabs[0].history.undo_stack.len(), before + 1);
    app.undo_steps(1);
    assert!(!has_sheet(&app) && !has_layer(&app));
}

/// A script transaction around the command keeps its one step open.
#[test]
fn a_transaction_around_the_sheets_stays_open() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    app.begin_transaction(0, "t".into(), "Script".into(), "test".into())
        .expect("transaction");
    app.push_undo_snapshot(0, "PLANSHEETS");
    app.tabs[0].scene.add_layout("SITE-1").expect("layout");
    made(&mut app, |host| {
        host.add_entity(line(0.0));
        Ok(())
    })
    .expect("drawn");
    let pending = app.tabs[0].history.pending.as_ref().expect("still open");
    assert!(pending.held && !pending.plugin_owned && pending.lent.is_none());
    assert_eq!(app.commit_transaction(0).map(|(_, steps)| steps), Some(1));
    app.undo_steps(1);
    assert!(!has_sheet(&app) && lines(&app) == 0);
}

#[test]
fn a_plugin_that_is_gone_leaves_the_sheets() {
    let mut app = with_sheet();
    let before = app.tabs[0].history.undo_stack.len();
    let answer = app.plugin_sheets_made(0, "no.such.plugin", &serde_json::json!({}));
    assert!(answer.is_err_and(|error| error.contains("no.such.plugin")));
    assert!(has_sheet(&app));
    assert_eq!(app.tabs[0].history.undo_stack.len(), before + 1);
}

/// A command of another plugin makes the sheets inside its own group: the call
/// leaves that group as it was, whatever the plugin of the sheets does.
#[test]
fn the_group_of_another_plugin_stays_open_and_its_own() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    let start = Request::BeginUndoGroup {
        label: "outer".into(),
    };
    let answer = handle_plugin_request(&mut host, "outer", start, &mut |_| {}, true);
    assert!(matches!(answer, Reply::Ok));
    drop(host);
    app.tabs[0].plugin_group_join = Some((7, true));
    app.tabs[0].scene.add_layout("SITE-1").expect("layout");
    made(&mut app, |host| {
        let tab_id = host.app.tabs[0].id;
        assert!(matches!(send(host, begin()), Reply::Ok));
        host.add_entity(line(0.0));
        assert!(matches!(send(host, Request::EndUndoGroup), Reply::Ok));
        let joining = Request::BeginUndoGroupJoining {
            label: "x".into(),
            tab_id,
            version: 1,
        };
        assert!(matches!(send(host, joining), Reply::Ok));
        host.op_close_tab_group();
        Ok(())
    })
    .expect("drawn");
    assert_eq!(app.tabs[0].plugin_group_join, Some((7, true)));
    let host = HostSession::new(&mut app, 0);
    assert!(host.undo_group_open());
    assert!(crate::plugin::writes::op_group_owned_by("outer", &host));
}

/// Each way to undo or redo, not only the commands.
#[test]
fn nothing_undoes_while_the_plugin_draws() {
    let mut app = with_sheet();
    made(&mut app, |host| {
        host.app.undo_steps_reported(1, false);
        assert!(host.step_lent(), "undo");
        assert!(host.app.undo_to_mark());
        assert!(host.step_lent(), "undo to the mark");
        host.app.undo_entries_reported(1, false);
        assert!(host.step_lent(), "undo of entries");
        host.app.redo_steps(1);
        assert!(host.step_lent(), "redo");
        Ok(())
    })
    .expect("drawn");
    assert!(has_sheet(&app));
}

/// The plugin makes a set of its own meanwhile.
#[test]
fn sheets_within_sheets_leave_the_step_whole() {
    let mut app = with_sheet();
    let before = app.tabs[0].history.undo_stack.len();
    made(&mut app, |host| {
        let inner = host
            .app
            .plugin_sheets_made(0, "no.such.plugin", &serde_json::json!({}));
        assert!(inner.is_err());
        assert!(host.step_lent());
        host.add_entity(line(0.0));
        Ok(())
    })
    .expect("drawn");
    assert!(app.tabs[0].history.pending.is_none());
    assert_eq!(app.tabs[0].history.undo_stack.len(), before + 1);
}

/// The step belongs to the drawing of the sheets, wherever the plugin goes.
#[test]
fn a_plugin_that_goes_to_another_drawing_gives_the_step_back() {
    let mut app = with_sheet();
    let own = app.tabs[0].id;
    made(&mut app, |host| {
        let error = host
            .table_operation(ocs_plugin_api::host::TableOperation::DrawingOpen {
                path: "other.dwg".into(),
                layout: None,
            })
            .unwrap_err();
        assert!(error.contains("sets up the sheets"), "{error}");
        // As a command of the program that adds a drawing before this one.
        let other = OpenCADStudio::new_for_test().tabs.remove(0);
        host.app.tabs.insert(0, other);
        host.app.active_tab = 0;
        Ok(())
    })
    .expect("drawn");
    let tab = app.tabs.iter().position(|tab| tab.id == own).unwrap();
    assert!(app.tabs[tab].history.pending.is_none(), "the step landed");
}
