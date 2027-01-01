//! The host's calls into a plugin process: what each one sends and returns
//! over both protocols, what a plugin of an older version is spared, and what
//! the host gets from a plugin that answers wrongly, sends a damaged frame or
//! goes away in the middle of a call. The plugin's end is played by a thread.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::fmt::Debug;
use std::io::Write;
use std::sync::MutexGuard;
use std::thread::{self, JoinHandle};

use document::entities::Point;

use super::timeout_tests::{connected_pair, fake_process, DummyHost};
use super::*;
use crate::dialog::{DialogActionResponse, DialogDef, DialogEvent, DialogValue};
use crate::host::{
    CadDocumentReader, CommandOutcome, CommandRequest, CustomGripEvent, CustomGripPhase,
    CustomGripResponse, DocumentReader, EntityPage, HostSettingValue, InteractiveCommand,
    InteractiveInputKind, LayerConfig, NumberKind, PluginTool, PreviewWire, TableOperation,
    XRecordEntry, XRecordRead, XrefInfo,
};
use crate::ipc::protocol::{ExtendedDataRecord, PluginResponse};
use crate::ipc::v4::protocol::{HostToPluginV4, PluginToHostV4};
use crate::test_lock::ENV_LOCK;

/// Held while a test calls a plugin: other tests shorten the call timeout.
fn usual_timeouts() -> MutexGuard<'static, ()> {
    ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Wire {
    V3,
    V4,
}

fn process(wire: Wire, api_version: u32) -> (PluginProcess, Stream) {
    let (mut process, mut plugin) = fake_process();
    process.manifest.api_version = api_version;
    if wire == Wire::V4 {
        let (host_end, plugin_end) = connected_pair();
        process.v4 = Some(V4Connection::new(host_end, Arc::new(|_, _| {}), None).unwrap());
        plugin = plugin_end;
    }
    (process, plugin)
}

fn next_v4_request(plugin: &mut Stream) -> (u64, HostRequest) {
    match recv::<HostToPluginV4>(plugin).unwrap() {
        HostToPluginV4::Request { id, payload } => (id, payload),
        other => panic!("expected a request, got {other:?}"),
    }
}

fn answer_v4(plugin: &mut Stream, id: u64, payload: HostResponse) {
    send(plugin, &PluginToHostV4::Response { id, payload }).unwrap();
}

/// A plugin that gives `answers` to the next requests. Returns what it was
/// asked, and its end of the connection so that it stays open.
fn plugin_that_answers(
    wire: Wire,
    mut plugin: Stream,
    answers: Vec<HostResponse>,
) -> JoinHandle<(Vec<String>, Stream)> {
    thread::spawn(move || {
        let mut asked = Vec::new();
        for answer in answers {
            if wire == Wire::V4 {
                let (id, request) = next_v4_request(&mut plugin);
                asked.push(format!("{request:?}"));
                answer_v4(&mut plugin, id, answer);
            } else {
                match recv::<HostToPlugin>(&mut plugin).unwrap() {
                    HostToPlugin::Request(request) => asked.push(format!("{request:?}")),
                    other => panic!("expected a request, got {other:?}"),
                }
                send(&mut plugin, &PluginToHost::Response(answer)).unwrap();
            }
        }
        (asked, plugin)
    })
}

/// A call into a plugin, and its result as text.
type PluginCall = Box<dyn Fn(&PluginProcess) -> Result<String, PluginError>>;

/// One call into a plugin, the request it has to put on the wire, a plugin's
/// answer and what the call returns for it.
struct Ask {
    call: PluginCall,
    request: HostRequest,
    answer: HostResponse,
    gives: String,
}

fn ask<T: Debug>(
    call: impl Fn(&PluginProcess) -> Result<T, PluginError> + 'static,
    request: HostRequest,
    answer: HostResponse,
    gives: T,
) -> Ask {
    Ask {
        call: Box::new(move |process| call(process).map(|got| format!("{got:?}"))),
        request,
        answer,
        gives: format!("{gives:?}"),
    }
}

fn click() -> DialogEvent {
    DialogEvent {
        control_id: "ok".into(),
        action: "click".into(),
        value: Some(DialogValue::Number(200.0)),
        current_values: HashMap::new(),
    }
}

/// The calls both protocols have.
fn asks() -> Vec<Ask> {
    use HostRequest as Ask;
    use HostResponse as Say;
    let host = || DummyHost::new(Document::default());
    let command_id = 7;
    let wires = || vec![PreviewWire::circle([1.0, 2.0, 0.0], 3.0, None)];
    let kind = InteractiveInputKind::Number(NumberKind::Real);
    let step = |step| Say::CommandStep(Box::new(step));
    let bool_of = |call: fn(&PluginProcess) -> Result<bool, PluginError>, request| {
        ask(call, request, Say::Bool(true), true)
    };
    vec![
        ask(
            |process| process.get_prompt(7),
            Ask::GetPrompt { command_id },
            Say::Text("Pick a pipe".into()),
            "Pick a pipe".to_string(),
        ),
        ask(
            |process| process.get_input_kind(7),
            Ask::GetInputKind { command_id },
            Say::InputKind(kind),
            kind,
        ),
        ask(
            |process| process.get_drafting_base(7),
            Ask::GetDraftingBase { command_id },
            Say::DraftingBase(Some([1.0, 2.0, 0.0])),
            Some([1.0, 2.0, 0.0]),
        ),
        bool_of(|process| process.needs_entity_pick(7), Ask::NeedsEntityPick { command_id }),
        bool_of(
            |process| process.is_selection_gathering(7),
            Ask::IsSelectionGathering { command_id },
        ),
        bool_of(
            |process| process.accepts_drag_selection(7),
            Ask::AcceptsDragSelection { command_id },
        ),
        bool_of(
            |process| process.selection_rejects_locked_layers(7),
            Ask::SelectionRejectsLockedLayers { command_id },
        ),
        ask(
            |process| process.on_cursor_move(7, [4.0, 5.0, 0.0]),
            Ask::CursorMove { command_id, pt: [4.0, 5.0, 0.0] },
            Say::PreviewWires(wires()),
            wires(),
        ),
        ask(
            |process| process.get_modal_dialog(7),
            Ask::GetModalDialog { command_id },
            Say::ModalDialog(Some(DialogDef::new("Pipe"))),
            Some(DialogDef::new("Pipe")),
        ),
        ask(
            |process| process.dialog_action(7, click()),
            Ask::DialogAction { command_id, event: click() },
            Say::DialogAction(DialogActionResponse::Submit),
            DialogActionResponse::Submit,
        ),
        ask(
            move |process| process.dialog_action_hosted(&mut host(), 7, click()),
            Ask::DialogAction { command_id, event: click() },
            Say::DialogAction(DialogActionResponse::Close),
            DialogActionResponse::Close,
        ),
        ask(
            |process| process.interactive_event(7, InteractiveEvent::Point([1.0, 2.0, 3.0])),
            Ask::InteractiveEvent { command_id, event: InteractiveEvent::Point([1.0, 2.0, 3.0]) },
            step(CommandStep::NeedPoint),
            CommandStep::NeedPoint,
        ),
        ask(
            move |process| {
                process.interactive_event_hosted(&mut host(), 7, InteractiveEvent::Enter)
            },
            Ask::InteractiveEvent { command_id, event: InteractiveEvent::Enter },
            step(CommandStep::Done),
            CommandStep::Done,
        ),
        ask(
            |process| process.undo_step(7),
            Ask::UndoStep { command_id },
            Say::UndoStep(Some(Box::new(CommandStep::NeedPoint))),
            Some(CommandStep::NeedPoint),
        ),
        ask(
            move |process| process.dispatch(&mut host(), "PIPE", &mut |_| {}),
            Ask::Dispatch { cmd: "PIPE".into() },
            Say::Bool(true),
            true,
        ),
    ]
}

/// The calls that only a V4 plugin gets.
fn v4_asks() -> Vec<Ask> {
    use HostRequest as Ask;
    use HostResponse as Say;
    let host = || DummyHost::new(Document::default());
    let tool = || PluginTool {
        name: "size_pipe".into(),
        description: "Sizes a pipe".into(),
        input_schema: "{}".into(),
    };
    let done = || ExecutionResult::new(true, Some("3".into()), None, None, None, None, 1.5);
    vec![
        ask(
            |process| process.drop_interactive(7),
            Ask::DropInteractive { command_id: 7 },
            Say::Bool(true),
            (),
        ),
        ask(|process| process.tools(), Ask::ListTools, Say::Tools(vec![tool()]), vec![tool()]),
        ask(
            move |process| process.call_tool(&mut host(), "size_pipe", "{\"q\":12}"),
            Ask::CallTool {
                tab_index: 0,
                name: "size_pipe".into(),
                arguments: "{\"q\":12}".into(),
            },
            Say::ToolResult(Ok("{\"dn\":200}".into())),
            Ok::<_, String>("{\"dn\":200}".to_string()),
        ),
        ask(
            move |process| process.execute_code(&mut host(), 9, CommandSource::Editor, "1 + 2"),
            Ask::ExecuteCode {
                command_id: 9,
                source: CommandSource::Editor,
                code: "1 + 2".into(),
                tab_index: 0,
            },
            Say::CodeExecutionResult(done()),
            done(),
        ),
    ]
}

fn asks_over(wire: Wire) -> Vec<Ask> {
    let mut all = asks();
    if wire == Wire::V4 {
        all.extend(v4_asks());
    }
    all
}

#[test]
fn each_call_asks_the_plugin_and_returns_its_answer() {
    let _env = usual_timeouts();
    for wire in [Wire::V3, Wire::V4] {
        let (process, plugin) = process(wire, crate::API_VERSION);
        assert_eq!(process.is_v4(), wire == Wire::V4);
        let (mut calls, mut answers) = (Vec::new(), Vec::new());
        for Ask { call, request, answer, gives } in asks_over(wire) {
            calls.push((call, format!("{request:?}"), gives));
            answers.push(answer);
        }
        let plugin = plugin_that_answers(wire, plugin, answers);
        for (call, request, gives) in &calls {
            assert_eq!(&call(&process).unwrap(), gives, "{wire:?} {request}");
        }
        let (asked, _plugin) = plugin.join().unwrap();
        let requests: Vec<_> = calls.into_iter().map(|(_, request, _)| request).collect();
        assert_eq!(asked, requests);
        assert!(process.is_alive());
    }
}

/// An answer that belongs to another question is an error that shows it; the
/// plugin stays usable.
#[test]
fn an_answer_of_another_kind_is_an_error() {
    let _env = usual_timeouts();
    for wire in [Wire::V3, Wire::V4] {
        let (process, plugin) = process(wire, crate::API_VERSION);
        let asks = asks_over(wire);
        let mut answers: Vec<_> = asks.iter().map(|_| HostResponse::RegionInfo(None)).collect();
        answers.push(HostResponse::Text("Next".into()));
        let plugin = plugin_that_answers(wire, plugin, answers);
        for Ask { call, request, .. } in &asks {
            match call(&process) {
                Err(PluginError::UnexpectedResponse(got)) => {
                    assert!(matches!(*got, HostResponse::RegionInfo(None)), "{got:?}")
                }
                other => panic!("{wire:?} {request:?}: {other:?}"),
            }
        }
        assert_eq!(process.get_prompt(7).unwrap(), "Next");
        drop(plugin.join().unwrap());
    }
}

/// A plugin built against an older API could not read the question, so it
/// never gets it: the first frame it sees is the one it knows.
#[test]
fn an_older_plugin_is_not_asked_what_it_cannot_read() {
    let _env = usual_timeouts();
    for wire in [Wire::V3, Wire::V4] {
        let (process, plugin) = process(wire, 23);
        let answers = vec![HostResponse::Text("Point".into())];
        let plugin = plugin_that_answers(wire, plugin, answers);
        assert!(process.undo_step(7).unwrap().is_none());
        assert_eq!(process.get_input_kind(7).unwrap(), InteractiveInputKind::Point);
        assert_eq!(process.get_drafting_base(7).unwrap(), None);
        assert!(process.tools().unwrap().is_empty());
        let mut host = DummyHost::new(Document::default());
        assert!(process.call_tool(&mut host, "size_pipe", "{}").unwrap().is_err());
        assert_eq!(process.get_prompt(7).unwrap(), "Point");
        let (asked, _plugin) = plugin.join().unwrap();
        assert_eq!(asked, [format!("{:?}", HostRequest::GetPrompt { command_id: 7 })]);
    }
}

/// What needs the V4 protocol is refused for a V3 plugin, or has nothing to
/// do; no frame is sent for it.
#[test]
fn a_v3_plugin_has_no_notifications_grips_or_code() {
    let _env = usual_timeouts();
    let (process, plugin) = process(Wire::V3, 3);
    let mut host = DummyHost::new(Document::default());
    let needs_v4 = |result: Result<(), PluginError>| match result {
        Err(PluginError::Runner(reason)) => assert!(reason.contains("V4"), "{reason}"),
        other => panic!("{other:?}"),
    };
    needs_v4(process.notify_plugin(None, HostNotification::Cancel));
    needs_v4(process.execute_code(&mut host, 1, CommandSource::Script, "1").map(drop));
    needs_v4(process.custom_grip_event_send(0, grip_move()).map(drop));
    needs_v4(process.custom_grip_poll(&mut host, Duration::ZERO).map(drop));
    assert!(process.poll_dispatch(&mut host, &mut |_| {}).is_err());
    assert_eq!(process.begin_dispatch("PIPE", Arc::new(|| {})).unwrap(), None);
    assert!(!process.dispatch_running() && !process.custom_grip_move_in_flight());
    process.drop_interactive(7).unwrap();
    process.drain_requests(&mut host, &mut |_| {}).unwrap();
    process.refuse_closed_tabs(&|_| false).unwrap();
    process.custom_grip_abandon();

    let plugin = plugin_that_answers(Wire::V3, plugin, vec![HostResponse::Text("Point".into())]);
    assert_eq!(process.get_prompt(7).unwrap(), "Point");
    assert_eq!(plugin.join().unwrap().0.len(), 1);
}

/// A V3 plugin that asks something while the host waits for its prompt is
/// told that nobody serves it, and the prompt still arrives.
#[test]
fn a_v3_request_inside_a_prompt_is_refused() {
    let _env = usual_timeouts();
    let (process, mut plugin) = process(Wire::V3, 3);
    let plugin = thread::spawn(move || {
        assert!(matches!(recv(&mut plugin).unwrap(), HostToPlugin::Request(_)));
        let nested = PluginToHost::Request(Box::new(PluginRequest::SetDirty));
        send(&mut plugin, &nested).unwrap();
        let answer = match recv::<HostToPlugin>(&mut plugin).unwrap() {
            HostToPlugin::Response(answer) => *answer,
            other => panic!("{other:?}"),
        };
        send(&mut plugin, &PluginToHost::Response(HostResponse::Text("Point".into()))).unwrap();
        (answer, plugin)
    });
    assert_eq!(process.get_prompt(7).unwrap(), "Point");
    match plugin.join().unwrap().0 {
        PluginResponse::Error(reason) => assert!(reason.contains("unexpected"), "{reason}"),
        other => panic!("{other:?}"),
    }
}

/// A plugin that goes away or sends something that is no frame fails the call
/// that waits for it: with the name of the call and the cause.
#[test]
fn a_damaged_frame_or_a_lost_plugin_fails_the_call() {
    let _env = usual_timeouts();
    let frame = |bytes: &[u8]| [&(bytes.len() as u64).to_le_bytes()[..], bytes].concat();
    let damaged = [
        ("nothing", vec![]),
        ("half a header", vec![1, 0, 0]),
        ("half a frame", frame(&[1; 40])[..20].to_vec()),
        ("no such kind", frame(&[0xff; 12])),
        ("an empty frame", vec![0; 8]),
        ("larger than any frame", vec![0xff; 8]),
    ];
    for wire in [Wire::V3, Wire::V4] {
        for (what, bytes) in &damaged {
            let (process, mut plugin) = process(wire, crate::API_VERSION);
            let bytes = bytes.clone();
            let plugin = thread::spawn(move || {
                if wire == Wire::V4 {
                    next_v4_request(&mut plugin);
                } else {
                    recv::<HostToPlugin>(&mut plugin).unwrap();
                }
                plugin.write_all(&bytes).unwrap();
            });
            let error = process.get_prompt(7).unwrap_err();
            plugin.join().unwrap();
            if wire == Wire::V4 {
                assert!(!process.is_alive(), "{what}");
                assert!(process.get_prompt(7).is_err(), "{what}");
                continue;
            }
            match error {
                PluginError::RunnerCrashed { request: "GetPrompt", status } => {
                    assert!(status.contains("cause: transport error"), "{what}: {status}")
                }
                other => panic!("{what}: {other:?}"),
            }
        }
    }
}

/// A plugin that does not answer in time is given up: with no time at all,
/// the call ends at once and the process is stopped.
#[test]
fn a_call_without_time_left_stops_the_plugin() {
    let _env = usual_timeouts();
    std::env::set_var("OCS_PLUGIN_CALL_TIMEOUT_SECS", "0");
    std::env::set_var("OCS_PLUGIN_TEST_FLOOR_SECS", "0");
    for wire in [Wire::V3, Wire::V4] {
        let (process, _plugin) = process(wire, crate::API_VERSION);
        let result = process.get_prompt(7);
        assert!(
            matches!(result, Err(PluginError::CallTimeout { request: "GetPrompt", .. })),
            "{result:?}"
        );
        assert!(!process.is_alive());
        assert!(process.get_prompt(7).is_err());
    }
    std::env::remove_var("OCS_PLUGIN_CALL_TIMEOUT_SECS");
    std::env::remove_var("OCS_PLUGIN_TEST_FLOOR_SECS");
}

/// After the shutdown every call fails with the reason, and the exit status of
/// the process is known.
#[test]
fn a_stopped_plugin_answers_no_call() {
    let _env = usual_timeouts();
    let (process, _plugin) = process(Wire::V3, 3);
    assert!(process.is_alive());
    let status = process.shutdown_and_wait(Duration::from_secs(600)).unwrap();
    assert!(!status.success(), "the runner was stopped, it did not end: {status}");
    assert!(!process.is_alive());
    let error = process.get_prompt(7).unwrap_err();
    assert!(error.to_string().contains("shut down"), "{error}");
    let mut host = DummyHost::new(Document::default());
    assert!(process.dispatch(&mut host, "PIPE", &mut |_| {}).is_err());
    assert!(process.shutdown_and_wait(Duration::ZERO).is_none(), "it is stopped once");
}

fn grip_move() -> CustomGripEvent {
    CustomGripEvent {
        grip_id: 4,
        phase: CustomGripPhase::Move,
        point: [1.0, 2.0, 0.0],
        anchor: Some(Handle::new(0x20)),
    }
}

/// A grip move does not wait: its answer is picked up later under the number
/// it was sent with. A plugin that never answers can be given up.
#[test]
fn a_grip_move_is_answered_on_a_later_poll() {
    let _env = usual_timeouts();
    let (process, plugin) = process(Wire::V4, crate::API_VERSION);
    let mut host = DummyHost::new(Document::default());
    let preview = || CustomGripResponse {
        preview: vec![PreviewWire::line([0.0; 3], [1.0, 2.0, 0.0], None)],
        ..Default::default()
    };
    let answers = vec![HostResponse::CustomGrip(preview()), HostResponse::Bool(true)];
    let plugin = plugin_that_answers(Wire::V4, plugin, answers);
    let patient = Duration::from_secs(600);

    let first = process.custom_grip_event_send(2, grip_move()).unwrap();
    assert!(process.custom_grip_move_in_flight());
    let got = process.custom_grip_poll(&mut host, patient).unwrap();
    assert_eq!(got, Some((first, preview())));
    assert!(!process.custom_grip_move_in_flight());

    let second = process.custom_grip_event_send(2, grip_move()).unwrap();
    assert_ne!(first, second);
    let wrong = process.custom_grip_poll(&mut host, patient);
    assert!(matches!(wrong, Err(PluginError::UnexpectedResponse(_))), "{wrong:?}");
    let (asked, _plugin) = plugin.join().unwrap();
    let sent = HostRequest::CustomGripEvent { tab_index: 2, event: grip_move() };
    assert_eq!(asked, [format!("{sent:?}"), format!("{sent:?}")]);

    process.custom_grip_event_send(2, grip_move()).unwrap();
    process.custom_grip_abandon();
    assert!(!process.is_alive());
    assert!(process.custom_grip_event_send(2, grip_move()).is_err());
}

/// A host with a drawing that answers each read with something of its own.
#[derive(Default)]
struct DrawingHost {
    doc: Document,
    record: Option<ExtendedDataRecord>,
    changed: RefCell<Vec<String>>,
}

impl DrawingHost {
    fn changed(&self, what: impl Debug) {
        self.changed.borrow_mut().push(format!("{what:?}"));
    }
}

impl HostApi for DrawingHost {
    fn tab_index(&self) -> usize {
        1
    }
    fn tab_id(&self) -> u64 {
        21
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
    fn add_entity(&mut self, _entity: EntityType) -> Handle {
        self.changed("entity added");
        Handle::new(0x99)
    }
    fn bump_geometry(&mut self) {
        self.changed("geometry");
    }
    fn read_record(&self, _handle: Handle, _app_name: &str) -> Option<&ExtendedDataRecord> {
        self.record.as_ref()
    }
    fn write_record(&mut self, _handle: Handle, _record: ExtendedDataRecord) -> bool {
        self.changed("record written");
        true
    }
    fn remove_record(&mut self, _handle: Handle, _app_name: &str) -> bool {
        self.changed("record removed");
        true
    }
    fn push_undo(&mut self, _label: &str) {
        self.changed("undo");
    }
    fn set_dirty(&mut self) {
        self.changed("dirty");
    }
    fn push_info(&mut self, msg: &str) {
        self.changed(msg);
    }
    fn push_output(&mut self, msg: &str) {
        self.changed(msg);
    }
    fn push_error(&mut self, msg: &str) {
        self.changed(msg);
    }
    fn start_interactive(&mut self, _command: Box<dyn InteractiveCommand>) {
        self.changed("command started");
    }
    fn plugin_state_any(&self, _plugin_id: &str) -> Option<&(dyn std::any::Any + Send + Sync)> {
        None
    }
    fn plugin_state_any_mut(
        &mut self,
        _plugin_id: &str,
    ) -> Option<&mut (dyn std::any::Any + Send + Sync)> {
        None
    }
    fn ensure_plugin_state_any(
        &mut self,
        _plugin_id: &'static str,
        _init: &mut dyn FnMut() -> Box<dyn std::any::Any + Send + Sync>,
    ) -> Option<&mut (dyn std::any::Any + Send + Sync)> {
        None
    }
    fn run_command(&mut self, _request: CommandRequest) -> Result<CommandOutcome, String> {
        self.changed("command run");
        Ok(CommandOutcome::default())
    }
    fn document_path(&self, tab_id: u64) -> Option<PathBuf> {
        Some(format!("/drawings/{tab_id}.dwg").into())
    }
    fn system_variable(&self, _name: &str) -> Option<HostSettingValue> {
        Some(HostSettingValue::Number(2.0))
    }
    fn query_entities(&mut self, _query: &str) -> Result<EntityPage, String> {
        Ok(EntityPage { entities: Vec::new(), count: 12, next_offset: Some(5) })
    }
    fn entities_batch(&self, handles: &[Handle]) -> Result<Vec<Option<EntityType>>, String> {
        Ok(vec![None; handles.len()])
    }
    fn entity_bounds(
        &self,
        _entity: &EntityType,
    ) -> Result<Option<([f64; 3], [f64; 3])>, String> {
        Ok(Some(([0.0; 3], [4.0, 3.0, 0.0])))
    }
    fn read_xrecord(&self, path: &[&str], name: &str) -> Result<Vec<XRecordEntry>, String> {
        Ok(vec![XRecordEntry::string(1, format!("{}/{name}", path.join("/")))])
    }
    fn read_xrecords(
        &self,
        reads: &[XRecordRead],
    ) -> Result<Vec<Result<Vec<XRecordEntry>, String>>, String> {
        Ok(reads.iter().map(|read| Err(read.name.clone())).collect())
    }
    fn list_xrecords(&self, _path: &[&str]) -> Result<Vec<String>, String> {
        Ok(vec!["P1".into()])
    }
    fn list_xrecords_with_entries(
        &self,
        _path: &[&str],
    ) -> Result<Vec<(String, Vec<XRecordEntry>)>, String> {
        Ok(vec![("P1".into(), Vec::new())])
    }
    fn xrefs(&mut self) -> Result<Vec<XrefInfo>, String> {
        Ok(Vec::new())
    }
    fn plot_media_names(&mut self, device: &str) -> Result<Vec<String>, String> {
        Ok(vec![device.into(), "ISO A3".into()])
    }
    fn table_operation(&mut self, operation: TableOperation) -> Result<Handle, String> {
        self.changed(operation);
        Ok(Handle::new(0x10))
    }
    fn add_layer(&mut self, config: LayerConfig) -> Option<Handle> {
        self.changed(config.name);
        Some(Handle::new(0x11))
    }
    fn modify_layer(&mut self, config: LayerConfig) -> bool {
        self.changed(config.name);
        true
    }
}

/// While a command takes a point the plugin reads the drawing in front and
/// makes layers; what draws or writes waits for the result of the step, and
/// is refused with that reason instead of being lost.
#[test]
fn a_step_reads_the_drawing_and_does_not_change_it() {
    use PluginRequest as Asks;
    use PluginResponse as Says;
    let _env = usual_timeouts();
    let mut host = DrawingHost::default();
    let handle = host.doc.add_entity(EntityType::Point(Point::from_coords(1.0, 2.0, 3.0))).unwrap();
    host.record = Some(ExtendedDataRecord::new("PIPES"));
    let path = || vec!["PIPES".to_string()];
    let name = || "P1".to_string();
    let layer = |name: &str| LayerConfig { name: name.into(), ..Default::default() };
    let current = || TableOperation::LayerSetCurrent { name: "PIPE".into() };
    let read = || XRecordRead { dictionary_path: path(), name: name() };
    let served = vec![
        (Asks::GetTabId, Says::TabId(21)),
        (Asks::DocumentPath { tab_id: 21 }, Says::DocumentPath(Some("/drawings/21.dwg".into()))),
        (
            Asks::GetSystemVariable { name: "LTSCALE".into() },
            Says::SystemVariable(Some(HostSettingValue::Number(2.0))),
        ),
        (
            Asks::QueryEntities { query: "{}".into() },
            Says::EntityPage(Ok(EntityPage {
                entities: Vec::new(),
                count: 12,
                next_offset: Some(5),
            })),
        ),
        (
            Asks::GetEntitiesBatch { handles: vec![handle, handle] },
            Says::GetEntitiesBatchResult(Ok(vec![None, None])),
        ),
        (
            Asks::EntityBounds { entity: Box::new(EntityType::Point(Point::new())) },
            Says::EntityBounds(Ok(Some(([0.0; 3], [4.0, 3.0, 0.0])))),
        ),
        (
            Asks::ReadRecord { handle, app_name: "PIPES".into() },
            Says::Record(Some(ExtendedDataRecord::new("PIPES"))),
        ),
        (
            Asks::ReadXRecord { dictionary_path: path(), name: name() },
            Says::XRecordEntries(Ok(vec![XRecordEntry::string(1, "PIPES/P1")])),
        ),
        (
            Asks::ReadXRecords { reads: vec![read()] },
            Says::ReadXRecordsResult(Ok(vec![Err(name())])),
        ),
        (
            Asks::ListXRecords { dictionary_path: path() },
            Says::XRecordNames(Ok(vec![name()])),
        ),
        (
            Asks::ListXRecordsWithEntries { dictionary_path: path() },
            Says::ListXRecordsWithEntriesResult(Ok(vec![(name(), Vec::new())])),
        ),
        (Asks::Xrefs, Says::Xrefs(Ok(Vec::new()))),
        (
            Asks::PlotMediaNames { device: "PDF".into() },
            Says::PlotMediaNames(Ok(vec!["PDF".into(), "ISO A3".into()])),
        ),
        (
            Asks::TableOperation { operation: current() },
            Says::TableResult(Ok(Handle::new(0x10))),
        ),
        (Asks::AddLayer(layer("PIPE")), Says::OptHandle(Some(Handle::new(0x11)))),
        (Asks::ModifyLayer(layer("AXIS")), Says::Bool(true)),
        (Asks::PushOutput("DN200".into()), Says::Ok),
    ];
    let refused = vec![
        Asks::AddEntity(EntityType::Point(Point::new())),
        Asks::WriteRecord { handle, record: ExtendedDataRecord::new("PIPES") },
        Asks::RemoveRecord { handle, app_name: "PIPES".into() },
        Asks::PushUndo { label: "Pipe".into() },
        Asks::SetDirty,
        Asks::BumpGeometry,
        Asks::StartInteractive { command_id: 8 },
        Asks::RunCommand { request: CommandRequest::Cancel },
    ];

    let (process, mut plugin) = process(Wire::V4, crate::API_VERSION);
    let plugin = thread::spawn(move || {
        let (step, _) = next_v4_request(&mut plugin);
        let mut next = 100;
        let mut asks = |payload| {
            next += 1;
            let request = PluginToHostV4::Request { id: next, tab_id: Some(21), payload };
            send(&mut plugin, &request).unwrap();
            match recv::<HostToPluginV4>(&mut plugin).unwrap() {
                HostToPluginV4::Response { id, payload } if id == next => payload,
                other => panic!("{other:?}"),
            }
        };
        match asks(Asks::DocumentSnapshot) {
            Says::Document(doc) => assert!(doc.get_entity(handle).is_some()),
            other => panic!("{other:?}"),
        }
        for (request, answer) in served {
            let what = format!("{request:?}");
            assert_eq!(format!("{:?}", asks(request)), format!("{answer:?}"), "{what}");
        }
        for request in refused {
            let what = format!("{request:?}");
            match asks(request) {
                Says::Error(reason) => assert!(reason.contains("send it again"), "{reason}"),
                other => panic!("{what}: {other:?}"),
            }
        }
        answer_v4(&mut plugin, step, HostResponse::CommandStep(Box::new(CommandStep::NeedPoint)));
        plugin
    });
    let event = InteractiveEvent::Point([1.0, 2.0, 0.0]);
    let step = process.interactive_event_hosted(&mut host, 7, event);
    let _plugin = plugin.join().unwrap();
    assert!(matches!(step, Ok(CommandStep::NeedPoint)), "{step:?}");
    let layers = [format!("{:?}", current()), "\"PIPE\"".into(), "\"AXIS\"".into()];
    assert_eq!(host.changed.take(), layers);
    process.replay_held_messages(&mut host);
    assert_eq!(host.changed.take(), ["\"DN200\""], "the text follows the step");
}

/// A plugin that prints without end during one call keeps its last 2000
/// lines.
#[test]
fn of_too_many_held_messages_the_newest_are_shown() {
    let _env = usual_timeouts();
    let (process, mut plugin) = process(Wire::V4, crate::API_VERSION);
    let plugin = thread::spawn(move || {
        let (id, _) = next_v4_request(&mut plugin);
        for line in 0..2003_u64 {
            let payload = PluginRequest::PushOutput(line.to_string());
            let request = PluginToHostV4::Request { id: line, tab_id: None, payload };
            send(&mut plugin, &request).unwrap();
            recv::<HostToPluginV4>(&mut plugin).unwrap();
        }
        answer_v4(&mut plugin, id, HostResponse::Text("Point".into()));
        plugin
    });
    assert_eq!(process.get_prompt(7).unwrap(), "Point");
    let _plugin = plugin.join().unwrap();
    let mut host = DrawingHost::default();
    process.replay_held_messages(&mut host);
    let shown = host.changed.take();
    assert_eq!(shown.len(), 2000);
    assert_eq!((shown[0].as_str(), shown[1999].as_str()), ("\"3\"", "\"2002\""));
}

/// Gives its chunks one read at a time, as a pipe does.
struct Chunks(VecDeque<Vec<u8>>);

impl Read for Chunks {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let Some(chunk) = self.0.pop_front() else {
            return Ok(0);
        };
        buf[..chunk.len()].copy_from_slice(&chunk);
        Ok(chunk.len())
    }
}

fn pumped(chunks: Vec<Vec<u8>>, room: usize) -> (Vec<PluginIoLine>, String) {
    let (tx, rx) = mpsc::sync_channel(room);
    let id = Arc::new(Mutex::new("test.pipes".to_string()));
    let last = Arc::new(Mutex::new(String::new()));
    pump_stream_lines(Chunks(chunks.into()), IoStream::Stderr, &tx, &id, &last);
    drop(tx);
    let last = last.lock().unwrap().clone();
    (rx.iter().collect(), last)
}

/// What a plugin prints arrives line by line, however the pipe cuts it; the
/// last line needs no line end and is the one an error report shows.
#[test]
fn printed_text_arrives_line_by_line() {
    let chunks = ["one\ntw", "o\nthr", "ee"].map(|chunk| chunk.as_bytes().to_vec());
    let (lines, last) = pumped(chunks.to_vec(), 10);
    let texts: Vec<_> = lines.iter().map(|line| line.text.as_str()).collect();
    assert_eq!(texts, ["one", "two", "three"]);
    assert_eq!(last, "three");
    for line in &lines {
        assert_eq!((line.plugin_id.as_str(), line.source), ("test.pipes", IoStream::Stderr));
    }
    assert_eq!(IoStream::Stdout.to_string(), "stdout");
    assert_eq!(IoStream::Stderr.to_string(), "stderr");
}

/// A line without end is cut at 16 KiB and marked; the next line is whole. A
/// host that does not read loses lines instead of stopping the plugin.
#[test]
fn a_line_without_end_is_cut_and_a_full_queue_drops_lines() {
    let kib = |n: usize| vec![vec![b'x'; 1024]; n];
    let (lines, _) = pumped([kib(16), vec![b"\n".to_vec()]].concat(), 10);
    assert_eq!(lines[0].text, "x".repeat(16 * 1024), "just as long as it may be");
    let (lines, _) = pumped([kib(40), vec![b"\nnext\n".to_vec()]].concat(), 10);
    assert_eq!(lines.len(), 2);
    let kept = lines[0].text.trim_start_matches('x');
    assert_eq!(lines[0].text.len() - kept.len(), 16 * 1024);
    assert!(kept.contains("truncated"), "{kept}");
    assert_eq!(lines[1].text, "next");

    let (lines, last) = pumped(vec![b"one\ntwo\nthree\n".to_vec()], 1);
    assert_eq!(lines.len(), 1);
    assert_eq!((lines[0].text.as_str(), last.as_str()), ("one", "three"));
}

/// The lines come out in portions, none is lost, and a rest asks the host to
/// come again.
#[test]
fn printed_lines_are_drained_in_portions() {
    let (mut process, _plugin) = process(Wire::V3, 3);
    assert!(process.drain_io().is_empty());
    let (tx, rx) = mpsc::channel();
    process.io_lines = Mutex::new(Some(rx));
    for line in 0..5000 {
        let plugin_id = "test.pipes".to_string();
        let source = IoStream::Stdout;
        tx.send(PluginIoLine { source, plugin_id, text: line.to_string() }).unwrap();
    }
    let seen = background_work_count();
    let first = process.drain_io();
    assert!(first.len() < 5000, "one portion leaves time for the host");
    assert_ne!(background_work_count(), seen, "the host is asked to come again");
    let mut texts: Vec<_> = first.into_iter().map(|line| line.text).collect();
    loop {
        let more = process.drain_io();
        if more.is_empty() {
            break;
        }
        texts.extend(more.into_iter().map(|line| line.text));
    }
    assert_eq!(texts, (0..5000).map(|line: i32| line.to_string()).collect::<Vec<_>>());
}

/// A host that waits for work is woken by work that came since it last
/// looked, also before it began to wait.
#[test]
fn work_that_came_before_the_wait_ends_it() {
    let seen = background_work_count();
    note_background_work();
    wait_background_work(seen, Duration::from_secs(3600));
    assert_ne!(background_work_count(), seen);
}

/// The window must not stand still for a plugin: a preview has two seconds at
/// most and a question ten, whatever the user set. Work that is slow by
/// nature has its time also under the shortest setting.
#[test]
fn calls_that_hold_the_window_are_bounded() {
    let _env = usual_timeouts();
    std::env::remove_var("OCS_PLUGIN_TEST_FLOOR_SECS");
    let hour = Duration::from_secs(3600);
    let seconds = Duration::from_secs;
    let cursor = request_kind(&HostRequest::CursorMove { command_id: 7, pt: [0.0; 3] });
    let grip = request_kind(&HostRequest::CustomGripEvent { tab_index: 0, event: grip_move() });
    for kind in [cursor, grip] {
        assert_eq!(base_max_floor(hour, kind), seconds(2), "{kind}");
        assert!(!base_max_floor(Duration::ZERO, kind).is_zero(), "{kind}");
    }
    let begin = CustomGripEvent { phase: CustomGripPhase::Begin, ..grip_move() };
    for request in [
        HostRequest::GetPrompt { command_id: 7 },
        HostRequest::InteractiveEvent { command_id: 7, event: InteractiveEvent::Enter },
        HostRequest::GetModalDialog { command_id: 7 },
        HostRequest::ListTools,
        HostRequest::CustomGripEvent { tab_index: 0, event: begin },
    ] {
        let kind = request_kind(&request);
        assert_eq!(base_max_floor(hour, kind), seconds(10), "{kind}");
        assert!(!base_max_floor(Duration::ZERO, kind).is_zero(), "{kind}");
    }
    let dispatch = request_kind(&HostRequest::Dispatch { cmd: "PIPE".into() });
    assert_eq!(base_max_floor(hour, dispatch), hour);
    assert_eq!(base_max_floor(Duration::ZERO, dispatch), seconds(10));
    let decode = request_kind(&HostRequest::DecodeRegion {
        path: "a.tif".into(),
        rect: [0, 0, 1, 1],
        out: (1, 1),
        pixels: "p".into(),
    });
    assert_eq!(base_max_floor(Duration::ZERO, decode), seconds(60));
}

/// Another program cannot guess the secret or the address of a plugin; under
/// snap the address begins as the sandbox demands.
#[test]
fn each_plugin_has_a_secret_and_an_address_of_its_own() {
    let (one, two) = (generate_token().unwrap(), generate_token().unwrap());
    assert_ne!(one, two);
    assert_eq!(one.len(), 64, "256 bits");
    assert!(one.bytes().all(|b| b.is_ascii_hexdigit()));
    assert_ne!(generate_socket_name(), generate_socket_name());
    assert_eq!(snap_socket_name(Some("app_one"), "s1".into()), "snap.app_one.s1");
    assert_eq!(snap_socket_name(Some(""), "s1".into()), "s1");
    assert_eq!(snap_socket_name(None, "s1".into()), "s1");
}
