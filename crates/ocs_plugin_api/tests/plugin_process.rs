//! A plugin in a process of its own, from its start to its end. This test
//! program is started again as the plugin; the name of the plugin's file says
//! which one it plays.
#![cfg(all(unix, feature = "host"))]

use std::any::Any;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use interprocess::local_socket::traits::Stream as _;
use interprocess::local_socket::{GenericNamespaced, Stream, ToNsName};

use ocs_plugin_api::host::document::entities::Point;
use ocs_plugin_api::host::*;
use ocs_plugin_api::ipc::protocol::{HostResponse, InteractiveEvent, RunnerHandshake};
use ocs_plugin_api::ipc::transport::{recv, send};
use ocs_plugin_api::ipc::v4::client::V4Client;
use ocs_plugin_api::manifest::{ApiVersion, PluginManifest};
use ocs_plugin_api::process::{background_work_count, wait_background_work, IoStream};
use ocs_plugin_api::recipe::RecipeFieldFact;
use ocs_plugin_api::ribbon::{
    CadModule, IconKind, ModuleEvent, RibbonGroup, RibbonItem, RibbonTab, ToolDef,
};
use ocs_plugin_api::{PluginError, PluginManager, PluginProcess};

const SOCKET: &str = "OCS_TEST_PLUGIN_SOCKET";
const ID: &str = "test.pipes";

// ── The plugin ──────────────────────────────────────────────────────────────

struct Module(&'static str, &'static str, Vec<RibbonGroup>);

impl CadModule for Module {
    fn id(&self) -> &'static str {
        self.0
    }
    fn title(&self) -> &'static str {
        self.1
    }
    fn ribbon_groups(&self) -> &[RibbonGroup] {
        &self.2
    }
}

struct Pipes(&'static PluginManifest);

static CURRENT: PluginManifest = manifest(ApiVersion::CURRENT);
static OLD: PluginManifest = manifest(ApiVersion { major: 3 });

const fn manifest(api_version: ApiVersion) -> PluginManifest {
    PluginManifest {
        id: ID,
        name: "Pipes",
        version: "1.2.3",
        description: "Draws pipes",
        api_version,
        ribbon_order: 5,
        xdata_apps: &["PIPES"],
        command_prefixes: &["PIPE_"],
    }
}

/// The second command takes the id of the first.
const DECLARATIONS: &str = r#"{"commands": [
    {"id": "pipes.adjust", "title": "Adjust", "kind": "Command", "undo_label": "Adjust"},
    {"id": "pipes.adjust", "title": "Again", "kind": "Command", "undo_label": "Again"}
]}"#;

impl BuiltinPlugin for Pipes {
    fn manifest(&self) -> &'static PluginManifest {
        self.0
    }
    fn ribbon(&self) -> Box<dyn CadModule> {
        let add = RibbonItem::LargeTool(ToolDef {
            id: "PIPE_ADD",
            label: "Pipe",
            icon: IconKind::Glyph("P"),
            event: ModuleEvent::Command("PIPE_ADD".into()),
        });
        let draw = RibbonGroup { title: "Draw", tools: vec![add] };
        Box::new(Module("pipes", "Networks", vec![draw]))
    }
    fn ribbon_tabs(&self) -> Vec<RibbonTab> {
        let module = Box::new(Module("valves", "Valves", Vec::new()));
        vec![RibbonTab { module, contextual: None }]
    }
    fn declarations(&self) -> Option<&'static str> {
        Some(DECLARATIONS)
    }
    fn on_load(&mut self, host: &mut dyn HostApi) {
        host.push_info("loaded");
    }
    fn dispatch(&self, host: &mut dyn HostApi, cmd: &str) -> bool {
        match cmd {
            "PIPE_ADD" => {
                let pipe = EntityType::Point(Point::from_coords(1.0, 2.0, 0.0));
                let handle = host.add_entity(pipe);
                // Read back from the host's drawing.
                let there = host.document().get_entity(handle).is_some();
                host.push_info(&format!("added {there}"));
            }
            "PIPE_PICK" => host.start_interactive(Box::new(Pick { points: Vec::new() })),
            "PIPE_PRINT" => {
                println!("DN200 to the output");
                eprintln!("DN300 to the errors");
            }
            "PIPE_PANIC" => panic!("no pipe"),
            "PIPE_EXIT" => std::process::exit(3),
            _ => return false,
        }
        true
    }
    fn tools(&self) -> Vec<PluginTool> {
        vec![PluginTool {
            name: "count".into(),
            description: "Counts pipes".into(),
            input_schema: "{}".into(),
        }]
    }
    fn call_tool(
        &mut self,
        host: &mut dyn HostApi,
        name: &str,
        _arguments: &str,
    ) -> Result<String, String> {
        match name {
            "count" => Ok(host.document().entities().count().to_string()),
            _ => Err(format!("no tool {name}")),
        }
    }
    fn start_execute_code(
        &mut self,
        _host: &mut dyn HostApi,
        _command_id: u64,
        code: &str,
        _source: CommandSource,
        respond: Box<dyn FnOnce(ExecutionResult) + Send>,
    ) -> bool {
        let code = code.to_string();
        execute_code_guard(respond, move || {
            assert!(code != "crash", "crashed");
            ExecutionResult::new(true, Some(code.to_uppercase()), None, None, None, None, 0.0)
        });
        true
    }
}

/// Two points make a pipe; Ctrl+Z takes the last point back.
struct Pick {
    points: Vec<[f64; 3]>,
}

impl InteractiveCommand for Pick {
    fn prompt(&self) -> String {
        format!("Point {}", self.points.len() + 1)
    }
    fn on_point(&mut self, pt: [f64; 3]) -> CommandStep {
        self.points.push(pt);
        if self.points.len() < 2 {
            return CommandStep::NeedPoint;
        }
        CommandStep::CommitAndEnd(EntityType::Point(Point::from_coords(pt[0], pt[1], pt[2])))
    }
    fn on_cursor_move(&mut self, pt: [f64; 3]) -> Vec<PreviewWire> {
        self.points.last().map(|from| PreviewWire::line(*from, pt, None)).into_iter().collect()
    }
    fn on_undo_step(&mut self) -> Option<CommandStep> {
        self.points.pop().map(|_| CommandStep::NeedPoint)
    }
    fn drafting_base(&self) -> Option<[f64; 3]> {
        self.points.last().copied()
    }
}

/// Not a test of its own: the plugin's process, when a host started it.
#[test]
fn plugin() {
    let Ok(socket) = std::env::var(SOCKET) else {
        return;
    };
    let token = std::env::var("OCS_PLUGIN_TOKEN").unwrap();
    let library = PathBuf::from(std::env::var_os("OCS_PLUGIN_CDYLIB_PATH").unwrap());
    let run = |version, manifest| {
        ocs_plugin_api::runner::run_with_plugin(&socket, version, Box::new(Pipes(manifest)))
    };
    match library.file_stem().unwrap().to_str().unwrap() {
        "current" => run(ocs_plugin_api::API_VERSION, &CURRENT).unwrap(),
        // It ends with an error when the host closes the connection.
        "old" => drop(run(3, &OLD)),
        "wrong_token" => {
            let mut host = connect(&socket);
            send(&mut host, &RunnerHandshake::Token("guessed".into())).unwrap();
            // Until the host hangs up.
            let _ = recv::<RunnerHandshake>(&mut host);
        }
        "newer_protocol" => {
            let mut host = connect(&socket);
            send(&mut host, &RunnerHandshake::TokenV4 { token, protocol_version: 5 }).unwrap();
            let _ = recv::<RunnerHandshake>(&mut host);
        }
        "hangs_up" => drop(connect(&socket)),
        "wrong_answer" => {
            let client = V4Client::connect_handshake(&socket, &token).unwrap();
            let ocs_plugin_api::ipc::v4::client::RunnerFrame::Request { id, .. } =
                client.recv_runner_frame().unwrap();
            client.send_response(id, HostResponse::Bool(true)).unwrap();
            let _ = client.recv_runner_frame();
        }
        other => panic!("no plugin {other}"),
    }
    std::process::exit(0);
}

fn connect(socket: &str) -> Stream {
    Stream::connect(socket.to_ns_name::<GenericNamespaced>().unwrap()).unwrap()
}

// ── The host ────────────────────────────────────────────────────────────────

/// The folder of the plugin files, and the program that runs them: it starts
/// this test program with the socket of the host.
fn plugin_folder() -> &'static PathBuf {
    static FOLDER: OnceLock<PathBuf> = OnceLock::new();
    FOLDER.get_or_init(|| {
        let name = format!("ocs_plugin_process_{}", std::process::id());
        let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
        std::fs::create_dir_all(&folder).unwrap();
        let runner = folder.join("runner.sh");
        let this = std::env::current_exe().unwrap();
        let script = format!(
            "#!/bin/sh\n[ \"$1\" = --ocs-plugin-runner ] || exit 9\n{SOCKET}=\"$2\" \
             exec '{}' --exact plugin --nocapture\n",
            this.display()
        );
        std::fs::write(&runner, script).unwrap();
        std::fs::set_permissions(&runner, std::fs::Permissions::from_mode(0o700)).unwrap();
        std::env::set_var("OCS_PLUGIN_RUNNER_EXE", &runner);
        folder
    })
}

fn plugin_file(name: &str) -> PathBuf {
    let file = plugin_folder().join(format!("{name}.so"));
    std::fs::write(&file, name).unwrap();
    file
}

#[derive(Default)]
struct Host {
    doc: Document,
    said: Vec<String>,
}

impl HostApi for Host {
    fn tab_index(&self) -> usize {
        0
    }
    fn document(&self) -> &Document {
        &self.doc
    }
    fn document_mut(&mut self) -> &mut Document {
        &mut self.doc
    }
    fn document_reader(&self) -> Box<dyn DocumentReader + '_> {
        Box::new(CadDocumentReader(&self.doc))
    }
    fn add_entity(&mut self, entity: EntityType) -> Handle {
        self.doc.add_entity(entity).unwrap()
    }
    fn bump_geometry(&mut self) {}
    fn read_record(&self, _handle: Handle, _app_name: &str) -> Option<&ExtendedDataRecord> {
        None
    }
    fn write_record(&mut self, _handle: Handle, _record: ExtendedDataRecord) -> bool {
        false
    }
    fn remove_record(&mut self, _handle: Handle, _app_name: &str) -> bool {
        false
    }
    fn push_undo(&mut self, _label: &str) {}
    fn set_dirty(&mut self) {}
    fn push_info(&mut self, msg: &str) {
        self.said.push(msg.to_string());
    }
    fn push_output(&mut self, _msg: &str) {}
    fn push_error(&mut self, msg: &str) {
        self.said.push(format!("error: {msg}"));
    }
    fn start_interactive(&mut self, _command: Box<dyn InteractiveCommand>) {}
    fn plugin_state_any(&self, _plugin_id: &str) -> Option<&(dyn Any + Send + Sync)> {
        None
    }
    fn plugin_state_any_mut(&mut self, _plugin_id: &str) -> Option<&mut (dyn Any + Send + Sync)> {
        None
    }
    fn ensure_plugin_state_any(
        &mut self,
        _plugin_id: &'static str,
        _init: &mut dyn FnMut() -> Box<dyn Any + Send + Sync>,
    ) -> Option<&mut (dyn Any + Send + Sync)> {
        None
    }
}

fn start(name: &str, expected_id: &str, host: &mut Host) -> Result<PluginProcess, PluginError> {
    PluginProcess::spawn(
        &plugin_file(name),
        host,
        Arc::new(|_, _, _| {}),
        Some(expected_id),
        &|_| true,
        &|_, _| RecipeFieldFact::UNLISTED,
    )
}

/// The process of a refused plugin; `PluginProcess` itself has no `Debug`.
fn refusal(name: &str, expected_id: &str) -> PluginError {
    match start(name, expected_id, &mut Host::default()) {
        Err(error) => error,
        Ok(process) => panic!("{name} started as {}", process.id()),
    }
}

#[test]
fn a_plugin_introduces_itself_and_serves_its_commands() {
    let mut host = Host::default();
    let process = start("current", ID, &mut host).unwrap();
    assert!(process.is_v4() && process.is_alive());
    let manifest = process.manifest();
    assert_eq!((process.id(), manifest.name.as_str()), (ID, "Pipes"));
    assert_eq!(manifest.version, "1.2.3");
    assert_eq!(manifest.api_version, ocs_plugin_api::API_VERSION);
    assert_eq!(manifest.command_prefixes, ["PIPE_"]);
    assert_eq!(process.tab_title(), "Networks");
    let groups: Vec<_> = process.ribbon().iter().map(|group| group.title.as_str()).collect();
    assert_eq!(groups, ["Draw"]);
    assert_eq!(process.ribbon()[0].tools.len(), 1);
    let tabs: Vec<_> = process.ribbon_tabs().iter().map(|tab| tab.title.as_str()).collect();
    assert_eq!(tabs, ["Valves"]);
    assert_eq!(process.declarations(), Some(DECLARATIONS));
    assert!(process.declarations_json().is_some_and(|json| json["commands"].is_array()));
    let commands: Vec<_> = process.commands().iter().map(|command| command.id.as_str()).collect();
    assert_eq!(commands, ["pipes.adjust"], "one id, one command");

    // What the plugin said while it started, and the problem of its command.
    assert_eq!(host.said.len(), 2, "{:?}", host.said);
    assert_eq!(host.said[0], "loaded");
    assert!(host.said[1].starts_with("error: ") && host.said[1].contains("pipes.adjust"));
    host.said.clear();

    assert!(process.dispatch(&mut host, "PIPE_ADD", &mut |_| {}).unwrap());
    assert_eq!(host.said, ["added true"]);
    assert_eq!(host.doc.entities().count(), 1);
    assert!(!process.dispatch(&mut host, "LINE", &mut |_| {}).unwrap(), "not its command");

    let tools = process.tools().unwrap();
    assert_eq!(tools.iter().map(|tool| tool.name.as_str()).collect::<Vec<_>>(), ["count"]);
    assert_eq!(process.call_tool(&mut host, "count", "{}").unwrap(), Ok("1".into()));
    let unknown = process.call_tool(&mut host, "size", "{}").unwrap();
    assert_eq!(unknown, Err("no tool size".into()));

    let mut run = |code| process.execute_code(&mut host, 1, CommandSource::Script, code).unwrap();
    let done = run("dn200");
    assert_eq!((done.success, done.output.as_deref()), (true, Some("DN200")));
    let crashed = run("crash");
    assert!(!crashed.success && crashed.error.is_some_and(|error| error.contains("crashed")));
}

/// A command that takes points runs in the plugin, step by step.
#[test]
fn a_plugin_command_takes_points() {
    let mut host = Host::default();
    let process = start("current", ID, &mut host).unwrap();
    let mut started = Vec::new();
    process.dispatch(&mut host, "PIPE_PICK", &mut |id| started.push(id)).unwrap();
    let [id] = started[..] else {
        panic!("one command started: {started:?}");
    };
    let from = [1.0, 2.0, 0.0];
    let to = [5.0, 2.0, 0.0];
    assert_eq!(process.get_prompt(id).unwrap(), "Point 1");
    assert_eq!(process.get_input_kind(id).unwrap(), InteractiveInputKind::Point);
    assert!(process.undo_step(id).unwrap().is_none(), "no point to take back");
    let step = process.interactive_event(id, InteractiveEvent::Point(from)).unwrap();
    assert!(matches!(step, CommandStep::NeedPoint));
    assert_eq!(process.get_prompt(id).unwrap(), "Point 2");
    assert_eq!(process.get_drafting_base(id).unwrap(), Some(from));
    let preview = process.on_cursor_move(id, to).unwrap();
    assert_eq!(preview, [PreviewWire::line(from, to, None)]);
    assert!(process.undo_step(id).unwrap().is_some());
    assert_eq!(process.get_prompt(id).unwrap(), "Point 1");

    process.interactive_event(id, InteractiveEvent::Point(from)).unwrap();
    let end = process.interactive_event_hosted(&mut host, id, InteractiveEvent::Point(to));
    match end.unwrap() {
        CommandStep::CommitAndEnd(EntityType::Point(pipe)) => assert_eq!(pipe.location.x, 5.0),
        other => panic!("{other:?}"),
    }
    assert!(
        process.interactive_event(id, InteractiveEvent::Enter).is_err(),
        "the command has ended"
    );
}

/// A command that fails leaves the plugin running; one that ends the process
/// ends the call that waits for it, and the host knows the plugin is gone.
#[test]
fn a_plugin_that_ends_in_the_middle_of_a_command_is_noticed() {
    let mut host = Host::default();
    let process = start("current", ID, &mut host).unwrap();
    assert!(process.dispatch(&mut host, "PIPE_PANIC", &mut |_| {}).is_err());
    assert!(process.is_alive());
    assert!(process.dispatch(&mut host, "PIPE_ADD", &mut |_| {}).unwrap());

    assert!(process.dispatch(&mut host, "PIPE_EXIT", &mut |_| {}).is_err());
    assert!(!process.is_alive());
    assert!(process.get_prompt(1).is_err());
}

/// What a plugin prints reaches the host with its name and stream.
#[test]
fn printed_text_reaches_the_host() {
    let mut host = Host::default();
    let process = start("current", ID, &mut host).unwrap();
    assert!(process.dispatch(&mut host, "PIPE_PRINT", &mut |_| {}).unwrap());
    let mut lines = Vec::new();
    while lines.len() < 2 {
        let seen = background_work_count();
        let printed = process.drain_io();
        if printed.is_empty() {
            wait_background_work(seen, Duration::from_secs(600));
        }
        lines.extend(printed.into_iter().filter(|line| line.text.contains("DN")));
    }
    lines.sort_by(|a, b| a.text.cmp(&b.text));
    assert!(lines[0].text.ends_with("DN200 to the output"), "{lines:?}");
    assert!(lines[1].text.ends_with("DN300 to the errors"), "{lines:?}");
    assert_eq!((lines[0].source, lines[1].source), (IoStream::Stdout, IoStream::Stderr));
    assert!(lines.iter().all(|line| line.plugin_id == ID));
}

/// A plugin of the first protocol has no tabs, title or tools of its own, and
/// its commands still draw.
#[test]
fn a_plugin_of_the_old_protocol_still_works() {
    let mut host = Host::default();
    let process = start("old", ID, &mut host).unwrap();
    assert!(!process.is_v4() && process.is_alive());
    assert_eq!((process.id(), process.manifest().api_version), (ID, 3));
    assert_eq!(process.tab_title(), "Pipes");
    assert_eq!(process.ribbon().len(), 1);
    assert!(process.ribbon_tabs().is_empty() && process.declarations().is_none());
    assert!(process.dispatch(&mut host, "PIPE_ADD", &mut |_| {}).unwrap());
    assert_eq!(host.said, ["added true"]);
    assert_eq!(host.doc.entities().count(), 1);

    let mut started = Vec::new();
    process.dispatch(&mut host, "PIPE_PICK", &mut |id| started.push(id)).unwrap();
    assert_eq!(process.get_prompt(started[0]).unwrap(), "Point 1");
    let step = process.interactive_event(started[0], InteractiveEvent::Point([1.0, 2.0, 0.0]));
    assert!(matches!(step.unwrap(), CommandStep::NeedPoint));
    assert_eq!(process.get_prompt(started[0]).unwrap(), "Point 2");
    assert!(process.dispatch(&mut host, "PIPE_EXIT", &mut |_| {}).is_err());
}

/// The host takes no plugin that is not the one it started: not under another
/// name, without the secret, of a protocol it does not speak, or one that
/// answers nonsense.
#[test]
fn a_process_that_is_not_the_plugin_is_refused() {
    let error = refusal("current", "test.valves").to_string();
    assert!(error.contains(ID) && error.contains("test.valves"), "{error}");
    let error = refusal("wrong_token", ID).to_string();
    assert!(error.contains("authentication failed"), "{error}");
    let error = refusal("newer_protocol", ID).to_string();
    assert!(error.contains("version 5"), "{error}");
    let error = refusal("hangs_up", ID);
    assert!(matches!(error, PluginError::RunnerCrashed { request: "Handshake", .. }), "{error}");
    let error = refusal("wrong_answer", ID);
    assert!(matches!(error, PluginError::UnexpectedResponse(_)), "{error}");
}

/// One id is loaded once; a plugin that was unloaded can be loaded again.
#[test]
fn a_plugin_id_is_loaded_once() {
    let mut host = Host::default();
    let mut manager = PluginManager::new();
    let file = plugin_file("current");
    let mut load = |manager: &mut PluginManager| {
        let known = |_: &str| true;
        let fields = |_: &str, _: &str| RecipeFieldFact::UNLISTED;
        manager.load_with_expected_id(&file, Some(ID), &mut host, &known, &fields)
    };
    assert_eq!(load(&mut manager).unwrap(), ID);
    let again = load(&mut manager).unwrap_err().to_string();
    assert!(again.contains("already loaded"), "{again}");
    assert_eq!(manager.ids(), [ID]);
    assert!(manager.unload(ID));
    assert!(manager.ids().is_empty());
    assert_eq!(load(&mut manager).unwrap(), ID);
    manager.shutdown_all();
}

/// Stopping a plugin ends its process.
#[test]
fn a_stopped_plugin_has_ended() {
    let mut host = Host::default();
    let process = start("current", ID, &mut host).unwrap();
    assert!(process.shutdown_and_wait(Duration::from_secs(600)).is_some());
    assert!(!process.is_alive());
    assert!(process.dispatch(&mut host, "PIPE_ADD", &mut |_| {}).is_err());
}
