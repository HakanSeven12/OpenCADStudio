//! The host's contract with plugins: the bytes of a notification, what a host
//! that implements only the required methods answers, the defaults of a plugin
//! and of a command, and the checks on a layout's page setup.

use std::any::Any;
use std::collections::HashMap;
use std::fmt::Debug;
use std::sync::mpsc;
use std::thread;

use document::entities::{Circle, Line, MText, Point};
use document::objects::Layout;
use serde::de::DeserializeOwned;
use serde::Serialize;

use super::*;
use crate::dialog::{DialogActionResponse, DialogEvent, DialogResponse, DialogValue};
use crate::ipc::server::handle_plugin_request;
use crate::ipc::transport::{recv, send};
use crate::ipc::v4::client_tests::{calls_of_later_versions, connect, proxy, Exchange, Fails};
use crate::ipc::v4::protocol::{HostToPluginV4, PluginToHostV4};
use crate::live_map::MapTileId;
use crate::ops::{OpApply, OpItem, OpItemOutcome, OpRequest, OP_CATALOG};
use crate::scene::{StableId, SurfaceEvent, Vec2};

/// A host that implements the methods it has to, and nothing more.
#[derive(Default)]
struct PlainHost {
    doc: Document,
    said: Vec<String>,
    state: HashMap<String, Box<dyn Any + Send + Sync>>,
}

impl HostApi for PlainHost {
    fn tab_index(&self) -> usize {
        2
    }
    fn document(&self) -> &Document {
        &self.doc
    }
    fn document_mut(&mut self) -> &mut Document {
        &mut self.doc
    }
    fn add_entity(&mut self, entity: EntityType) -> Handle {
        self.doc.add_entity(entity).unwrap_or(Handle::NULL)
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
    fn push_undo(&mut self, label: &str) {
        self.said.push(format!("undo {label}"));
    }
    fn set_dirty(&mut self) {}
    fn push_info(&mut self, msg: &str) {
        self.said.push(format!("info {msg}"));
    }
    fn push_output(&mut self, _msg: &str) {}
    fn push_error(&mut self, _msg: &str) {}
    fn start_interactive(&mut self, _command: Box<dyn InteractiveCommand>) {}
    fn plugin_state_any(&self, plugin_id: &str) -> Option<&(dyn Any + Send + Sync)> {
        self.state.get(plugin_id).map(|state| &**state)
    }
    fn plugin_state_any_mut(&mut self, plugin_id: &str) -> Option<&mut (dyn Any + Send + Sync)> {
        self.state.get_mut(plugin_id).map(|state| &mut **state)
    }
    fn ensure_plugin_state_any(
        &mut self,
        plugin_id: &'static str,
        init: &mut dyn FnMut() -> Box<dyn Any + Send + Sync>,
    ) -> Option<&mut (dyn Any + Send + Sync)> {
        let state = self.state.entry(plugin_id.to_string()).or_insert_with(init);
        Some(&mut **state)
    }
    fn document_reader(&self) -> Box<dyn DocumentReader + '_> {
        Box::new(CadDocumentReader(&self.doc))
    }
}

fn point(x: f64) -> EntityType {
    EntityType::Point(Point::from_coords(x, 2.0, 3.0))
}

fn expect_unsupported(calls: &[Exchange], host: &mut dyn HostApi) {
    for (n, Exchange { call, fails, .. }) in calls.iter().enumerate() {
        let got = call(host);
        match fails {
            Fails::Refuses => {
                assert!(got.starts_with("Err(") && got.contains("this host"), "call {n}: {got}")
            }
            Fails::Gives(fallback) => assert_eq!(&got, fallback, "call {n}"),
        }
    }
}

/// A plugin may call what an older or smaller host does not have. It hears
/// that the host does not support it, or gets the value for "not done"; the
/// drawing stays as it was.
#[test]
fn a_host_says_what_it_does_not_support() {
    let mut host = PlainHost::default();
    let before = host.doc.clone();
    expect_unsupported(&calls_of_later_versions(), &mut host);
    assert!(host.doc == before);
    assert!(host.said.is_empty(), "{:?}", host.said);
}

/// The same, with the plugin in a process of its own: the refusal crosses the
/// connection and no call is left without its answer.
#[test]
fn a_plugin_process_hears_what_its_host_does_not_support() {
    let (client, mut stream) = connect();
    let served = thread::spawn(move || {
        let mut host = PlainHost::default();
        for _ in calls_of_later_versions() {
            let (id, payload) = match recv::<PluginToHostV4>(&mut stream).unwrap() {
                PluginToHostV4::Request { id, payload, .. } => (id, payload),
                other => panic!("expected a request, got {other:?}"),
            };
            let payload =
                handle_plugin_request(&mut host, "test.pipes", payload, &mut |_| {}, true);
            send(&mut stream, &HostToPluginV4::Response { id, payload }).unwrap();
        }
    });
    expect_unsupported(&calls_of_later_versions(), &mut proxy(&client));
    served.join().unwrap();
}

/// What a host need not write itself works on its drawing: one entity or
/// many are changed and removed, each with its own answer.
#[test]
fn entity_writes_work_on_the_drawing_of_a_plain_host() {
    let mut host = PlainHost::default();
    let handles = host.add_entities(vec![point(1.0), point(2.0)]);
    let place = |host: &PlainHost, handle| match host.doc.get_entity(handle) {
        Some(EntityType::Point(point)) => Some(point.location.x),
        _ => None,
    };
    assert_eq!((place(&host, handles[0]), place(&host, handles[1])), (Some(1.0), Some(2.0)));

    let mut moved = host.doc.get_entity(handles[0]).unwrap().clone();
    if let EntityType::Point(point) = &mut moved {
        point.location.x = 9.0;
    }
    let mut stranger = moved.clone();
    stranger.common_mut().handle = Handle::new(0x9999);
    assert_eq!(host.update_entities(vec![moved, stranger]), [true, false]);
    assert_eq!(place(&host, handles[0]), Some(9.0));
    assert_eq!(host.doc.entities().count(), 2);

    let gone = Handle::new(0x9999);
    assert_eq!(host.remove_entities(vec![gone, handles[0]]), [false, true]);
    assert_eq!((place(&host, handles[0]), place(&host, handles[1])), (None, Some(2.0)));
}

/// On a host without undo groups each group is one undo step, however the
/// plugin opens it.
#[test]
fn an_undo_group_is_one_undo_step_on_a_plain_host() {
    let mut host = PlainHost::default();
    assert_eq!(host.check_undo_group_owner("test.pipes"), Ok(()));
    host.begin_undo_group("a");
    host.end_undo_group();
    host.begin_undo_group_for_plugin("test.pipes", "b");
    host.close_plugin_undo_groups("test.pipes");
    host.begin_undo_group_joining_for_plugin("test.pipes", "c", 2, 14);
    host.end_undo_group();
    assert_eq!(host.said, ["undo a", "undo b", "undo c"]);
    assert_eq!(host.tab_id(), 2);
}

/// Every host serves the catalog of operations; one it does not have is an
/// error, not an empty answer.
#[test]
fn a_plain_host_serves_the_operation_catalog() {
    let request = |op_id: &str| OpRequest {
        request_id: 8,
        op_id: op_id.into(),
        undo: None,
        apply: OpApply::AllOrNothing,
        items: vec![OpItem { item_id: 1, args_json: "{}".into() }],
    };
    let mut host = PlainHost::default();
    let answer = host.op_invoke_for_plugin("test.pipes", &request(OP_CATALOG)).unwrap();
    assert_eq!((answer.request_id, answer.results.len()), (8, 1));
    match &answer.results[0].outcome {
        OpItemOutcome::Applied { summary_json } => assert!(summary_json.contains(OP_CATALOG)),
        other => panic!("{other:?}"),
    }
    let refused = host.op_invoke(&request("no.such.op@1")).unwrap_err();
    assert!(refused.contains("no.such.op@1"), "{refused}");
    assert!(host.acquire_read_grant().is_err());
}

/// A plugin's state is made once, found by its type and changed in place.
#[test]
fn plugin_state_is_made_once_and_kept_by_type() {
    let mut host = PlainHost::default();
    assert_eq!(plugin_state::<u32>(&host, "pipes"), None);
    assert!(plugin_state_mut::<u32>(&mut host, "pipes").is_none());
    *ensure_plugin_state(&mut host, "pipes", || 5_u32).unwrap() += 1;
    let kept = ensure_plugin_state(&mut host, "pipes", || -> u32 { panic!("already made") });
    assert_eq!(kept.copied(), Some(6));
    *plugin_state_mut::<u32>(&mut host, "pipes").unwrap() = 7;
    assert_eq!(plugin_state::<u32>(&host, "pipes"), Some(&7));
    assert_eq!(plugin_state::<String>(&host, "pipes"), None);
    assert!(ensure_plugin_state(&mut host, "pipes", String::new).is_none());
}

/// The reader names each object, its kind and layer, and the place of a point.
#[test]
fn the_document_reader_tells_the_kinds_apart() {
    let mut host = PlainHost::default();
    let line = EntityType::Line(Line::from_coords(0.0, 0.0, 0.0, 1.0, 0.0, 0.0));
    let circle = EntityType::Circle(Circle::new());
    let text = EntityType::MText(Box::new(MText::new()));
    let handles = host.add_entities(vec![point(1.0), line, circle, text]);
    let reader = host.document_reader();
    assert_eq!(reader.entity_count(), 4);
    let mut seen = HashMap::new();
    reader.for_each_entity(&mut |entity| {
        assert_eq!(entity.layer_name, "0");
        let place = entity.point.map(|p| [p.x, p.y, p.z]);
        seen.insert(entity.handle, (entity.kind, place));
    });
    let kinds = [
        (ReaderEntityKind::Point, Some([1.0, 2.0, 3.0])),
        (ReaderEntityKind::Line, None),
        (ReaderEntityKind::Circle, None),
        (ReaderEntityKind::Text, None),
    ];
    let expected: HashMap<_, _> = handles.into_iter().zip(kinds).collect();
    assert_eq!(seen, expected);
    let layer = host.doc.layers.iter().next().unwrap();
    assert_eq!(reader.layer_name(layer.handle), Some("0"));
    let app = host.doc.app_ids.iter().next().unwrap();
    assert_eq!(reader.app_id_name(app.handle), Some(app.name.as_str()));
    let gone = Handle::new(0x9999);
    assert_eq!((reader.layer_name(gone), reader.app_id_name(gone)), (None, None));
}

struct SmallPlugin;

impl BuiltinPlugin for SmallPlugin {
    fn manifest(&self) -> &'static PluginManifest {
        unreachable!("no test asks for it")
    }
    fn ribbon(&self) -> Box<dyn CadModule> {
        unreachable!("no test asks for it")
    }
    fn dispatch(&self, _host: &mut dyn HostApi, _cmd: &str) -> bool {
        false
    }
}

/// A plugin without tools, raster decoder, grips or menus leaves each of them
/// to the host and changes nothing.
#[test]
fn a_plugin_declines_what_it_does_not_offer() {
    let mut host = PlainHost::default();
    let mut plugin = SmallPlugin;
    let respond = Box::new(|_: ExecutionResult| {});
    let ran = plugin.start_execute_code(&mut host, 1, "1", CommandSource::Script, respond);
    assert!(!ran);
    let unknown = plugin.call_tool(&mut host, "size_pipe", "{}").unwrap_err();
    assert!(unknown.contains("size_pipe"), "{unknown}");
    assert!(plugin.tools().is_empty() && plugin.ribbon_tabs().is_empty());
    assert!(plugin.declarations().is_none() && plugin.entity_classes().is_none());
    assert!(!plugin.on_double_click(&mut host, Handle::new(1), [0.0; 3]));
    assert!(!plugin.on_context_menu(&mut host, "size", &[]));
    assert!(plugin.region_info("a.tif").is_none());
    assert!(plugin.decode_region("a.tif", [0, 0, 1, 1], (1, 1)).is_err());
    let request = serde_json::json!({});
    assert_eq!(plugin.sheet_setups(&mut host, &request), Ok(serde_json::json!([])));
    assert_eq!(plugin.on_sheets_made(&mut host, &request), Ok(()));
    let drag = CustomGripEvent {
        grip_id: 1,
        phase: CustomGripPhase::Settle,
        point: [0.0; 3],
        anchor: None,
    };
    let answer = plugin.on_custom_grip_event(&mut host, drag);
    assert_eq!(answer, CustomGripResponse::default());
    assert!(answer.preview.is_empty() && answer.live_entities.is_empty());
    assert!(host.said.is_empty() && host.doc.entities().count() == 0);
}

struct OnePoint;

impl InteractiveCommand for OnePoint {
    fn prompt(&self) -> String {
        "Point".into()
    }
    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::Done
    }
}

/// A command that only takes a point: Enter and a picked object cancel it,
/// typed text and a selection leave it at its question.
#[test]
fn a_point_command_goes_on_or_ends_at_other_input() {
    let mut command = OnePoint;
    assert!(matches!(command.on_enter(), CommandStep::Cancel));
    assert!(matches!(command.on_object_pick(Handle::new(1), [0.0; 3]), CommandStep::Cancel));
    assert!(matches!(command.on_text_input("5"), CommandStep::NeedPoint));
    assert!(matches!(command.on_selection_complete(vec![]), CommandStep::NeedPoint));
    assert!(command.on_undo_step().is_none());
    assert!(matches!(command.input_kind(), InteractiveInputKind::Point));
    assert!(!command.needs_object_pick() && !command.is_selection_gathering());
    assert!(!command.accepts_drag_selection() && !command.selection_rejects_locked_layers());
    assert!(command.on_cursor_move([0.0; 3]).is_empty() && command.drafting_base().is_none());
    assert!(command.modal_dialog().is_none() && command.take_pending_panel_updates().is_empty());
    assert!(matches!(command.on_dialog_response(DialogResponse::Cancelled), CommandStep::Done));
    let event = DialogEvent {
        control_id: "ok".into(),
        action: "click".into(),
        value: None,
        current_values: HashMap::new(),
    };
    assert_eq!(command.on_dialog_action(event), DialogActionResponse::None);
}

/// A preview keeps its colour across the wire; an entity has its own.
#[test]
fn a_preview_keeps_its_shape_and_colour() {
    let red = [1.0, 0.0, 0.0, 1.0];
    let (from, to) = ([0.0; 3], [1.0, 2.0, 0.0]);
    let previews = [
        (PreviewWire::from(vec![from, to]), None),
        (PreviewWire::with_color(vec![from, to], red), Some(red)),
        (PreviewWire::circle(from, 2.0, Some(red)), Some(red)),
        (PreviewWire::arc(from, 2.0, 0.0, 1.5, Some(red)), Some(red)),
        (PreviewWire::entity(point(1.0)), None),
    ];
    for (preview, color) in previews {
        assert_eq!(preview.color(), color);
        let bytes = bincode::serialize(&preview).unwrap();
        assert_eq!(bincode::deserialize::<PreviewWire>(&bytes).unwrap(), preview);
    }
    assert_eq!(PreviewWire::line(from, to, None), PreviewWire::new(vec![from, to]));
}

/// The body of a notification on the wire, without its length.
fn body(notification: &impl Serialize) -> Vec<u8> {
    let bytes = bincode::serialize(notification).unwrap();
    let (length, body) = bytes.split_at(8);
    assert_eq!(u64::from_le_bytes(length.try_into().unwrap()), body.len() as u64);
    body.to_vec()
}

fn read_body<T: DeserializeOwned>(body: &[u8]) -> Result<T, bincode::Error> {
    bincode::deserialize(&[&(body.len() as u64).to_le_bytes()[..], body].concat())
}

/// Each notification has the number its documentation gives, which plugins
/// built earlier read it by, and comes back as it was sent.
fn check_numbers<T: Serialize + DeserializeOwned + PartialEq + Debug>(numbered: Vec<(u8, T)>) {
    for (number, sent) in numbered {
        let body = body(&sent);
        assert_eq!(body[0], number, "{sent:?}");
        assert_eq!(read_body::<T>(&body).unwrap(), sent);
        // `Raw` holds any bytes; all others miss what was cut off.
        let whole = body.len() == 1 || format!("{sent:?}").starts_with("Raw");
        if !whole {
            assert!(read_body::<T>(&body[..body.len() - 1]).is_err(), "{sent:?}");
        }
    }
}

#[test]
fn host_notifications_keep_their_numbers() {
    use HostNotification as N;
    let handles = || vec![Handle::new(0x30), Handle::new(0x31)];
    check_numbers(vec![
        (0, N::InputLine { line: "LINE".into() }),
        (1, N::Cancel),
        (2, N::DocumentChanged { version: 7 }),
        (3, N::SelectionChanged { handles: handles() }),
        (4, N::Raw(vec![1, 2, 3])),
        (5, N::DocumentChangedV4 { tab_id: 1, version: 7 }),
        (6, N::DocumentTabClosed { tab_id: 1 }),
        (7, N::SelectionChangedV4 { tab_id: 1, handles: handles() }),
        (8, N::CommandStateChanged { tab_id: 1, command: Some("LINE".into()) }),
        (9, N::DrawingChanged { tab_id: 1, epoch: 4 }),
        (10, N::DocumentOpened { tab_id: 1 }),
        (
            12,
            N::PanelAction {
                panel_id: "pipes".into(),
                control_id: "dn".into(),
                action: "change".into(),
                value: Some(DialogValue::Number(200.0)),
            },
        ),
        (
            13,
            N::QuadAction {
                panel_id: "pipes".into(),
                control_id: "flip".into(),
                handles: handles(),
                type_keys: vec!["pipe".into()],
                pick_point: [1.0, 2.0, 3.0],
            },
        ),
        (14, N::SelectionChangedDigest { tab_id: 1, revision: 3, count: 40_000 }),
        (
            16,
            N::PanelSurfaceEvent {
                panel_id: "pipes".into(),
                sequence: 5,
                event: SurfaceEvent::ElementClicked {
                    element: StableId(9),
                    pos: Vec2([1.0, 2.0]),
                },
            },
        ),
        (
            17,
            N::EntityActivated { tab_id: 1, handle: Handle::new(0x30), kind: "pipe".into() },
        ),
        (
            20,
            N::MapTilesWanted {
                tab_id: 1,
                source: "roads".into(),
                tiles: vec![MapTileId { zoom: 3, x: 4, y: 5 }],
            },
        ),
    ]);
}

#[test]
fn plugin_notifications_keep_their_numbers() {
    use PluginNotification as N;
    let text = || "DN200".to_string();
    check_numbers(vec![
        (0, N::Output { text: text() }),
        (1, N::Error { text: text() }),
        (2, N::Prompt { text: text() }),
        (3, N::Progress { percent: 40 }),
        (4, N::Log { level: LogLevel::Warn, text: text() }),
        (5, N::Raw(vec![1, 2, 3])),
        (6, N::ReplStatus { status: "busy".into(), message: text() }),
        (7, N::ChannelReady),
    ]);
}

/// A notification of a later version is kept as it came, so it can be passed
/// on; a frame without a number is damaged.
#[test]
fn a_notification_of_a_later_version_is_kept_as_it_came() {
    let later = [250, 9, 8, 7];
    let host = read_body::<HostNotification>(&later).unwrap();
    assert_eq!(host, HostNotification::Unknown(later.to_vec()));
    assert_eq!((body(&host), host.tab()), (later.to_vec(), None));
    let plugin = read_body::<PluginNotification>(&later).unwrap();
    assert_eq!(plugin, PluginNotification::Unknown(later.to_vec()));
    assert_eq!(body(&plugin), later);
    assert!(read_body::<HostNotification>(&[]).is_err());
    assert!(read_body::<PluginNotification>(&[]).is_err());
}

/// Code that panics gives an answer like code that fails: nobody waits for
/// good.
#[test]
fn code_that_panics_is_answered_as_a_failure() {
    let run = |code: fn() -> ExecutionResult| {
        let (tx, rx) = mpsc::channel();
        let respond = Box::new(move |result: ExecutionResult| tx.send(result).unwrap());
        execute_code_guard(respond, code).join().unwrap();
        rx.recv().unwrap()
    };
    let done = run(|| {
        ExecutionResult::new(true, Some("3".into()), None, None, None, Some((4, 7)), 1.5)
    });
    assert!(done.success);
    assert_eq!(done.output.as_deref(), Some("3"));
    assert_eq!((done.line_number, done.column_number), (Some(4), Some(7)));
    let nothing = || ExecutionResult::new(true, None, None, None, None, None, 0.0);
    assert_eq!((nothing().line_number, nothing().column_number), (None, None));
    /// Code of a plugin, run by the host.
    type Code = fn() -> ExecutionResult;
    let codes: [(Code, &str); 2] = [
        (|| panic!("no pipe"), "no pipe"),
        (|| panic!("no pipe {}", 7), "no pipe 7"),
    ];
    for (code, reason) in codes {
        let failed = run(code);
        assert!(!failed.success && failed.output.is_none());
        assert_eq!(failed.error_type.as_deref(), Some("panic"));
        assert!(failed.error.unwrap().ends_with(reason));
    }
}

fn sheet() -> Layout {
    let mut layout = Layout::new("A3");
    layout.paper_width = 420.0;
    layout.paper_height = 297.0;
    layout.plot_rotation = 0;
    layout
}

/// Each group code writes the page setup field that DXF gives it.
#[test]
fn page_setup_groups_reach_their_fields() {
    let mut layout = sheet();
    let texts = [(1, "Setup"), (2, "PDF"), (4, "ISO A3"), (6, "Plan"), (7, "mono.ctb")]
        .map(|(code, text)| (code, text.to_string()));
    let reals = [
        (40, 5.0),
        (41, 6.0),
        (42, 7.0),
        (43, 8.0),
        (46, -1.0),
        (47, -2.0),
        (48, 10.0),
        (49, 11.0),
        (140, 12.0),
        (141, 13.0),
        (142, 1.0),
        (143, 50.0),
        (147, 0.02),
        (148, 3.0),
        (149, 4.0),
    ];
    // 70: 4 centres the plot.
    let ints = [(70, 4), (72, 1), (74, 5), (75, 16), (76, 2), (77, 3)];
    apply_layout_plot_settings(&mut layout, &texts, &reals, &ints).unwrap();
    let names = [
        &layout.plot_page_name,
        &layout.plot_printer_name,
        &layout.paper_size,
        &layout.plot_view_name,
        &layout.plot_style_sheet,
    ];
    assert_eq!(names, ["Setup", "PDF", "ISO A3", "Plan", "mono.ctb"]);
    let margins = [
        layout.plot_margin_left,
        layout.plot_margin_bottom,
        layout.plot_margin_right,
        layout.plot_margin_top,
    ];
    assert_eq!(margins, [5.0, 6.0, 7.0, 8.0]);
    assert_eq!((layout.plot_origin_x, layout.plot_origin_y), (-1.0, -2.0));
    let window = [
        layout.plot_window_min_x,
        layout.plot_window_min_y,
        layout.plot_window_max_x,
        layout.plot_window_max_y,
    ];
    assert_eq!(window, [10.0, 11.0, 12.0, 13.0]);
    assert_eq!((layout.plot_scale_numerator, layout.plot_scale_denominator), (1.0, 50.0));
    assert_eq!(layout.plot_scale_factor, 0.02);
    assert_eq!((layout.paper_image_origin_x, layout.paper_image_origin_y), (3.0, 4.0));
    assert!(layout.plot_flags.plot_centered && !layout.plot_flags.show_plot_styles);
    assert_eq!((layout.plot_paper_units, layout.plot_type, layout.plot_scale_type), (1, 5, 16));
    assert_eq!((layout.shade_plot_mode, layout.shade_plot_resolution), (2, 3));
}

/// One wrong group refuses the whole list: the groups before it are not
/// written either.
#[test]
fn a_wrong_page_setup_group_writes_nothing() {
    let refused = |texts: &[(i16, String)], reals: &[(i16, f64)], ints: &[(i16, i16)]| {
        let mut layout = sheet();
        let mut all = vec![(1, "Setup".to_string())];
        all.extend_from_slice(texts);
        let error = apply_layout_plot_settings(&mut layout, &all, reals, ints).unwrap_err();
        assert!(layout == sheet(), "{error}");
        error
    };
    assert!(refused(&[(3, "x".into())], &[], &[]).contains("group 3 "));
    for (code, value) in [
        (39, 1.0),
        (40, -0.1),
        (43, -0.1),
        (44, 0.0),
        (45, -1.0),
        (46, f64::NAN),
        (142, 0.0),
        (143, 0.0),
        (147, -1.0),
        (148, f64::INFINITY),
    ] {
        let error = refused(&[], &[(41, 2.0), (code, value)], &[]);
        assert!(error.contains(&format!("group {code} ")), "{error}");
    }
    for (code, value) in
        [(71, 0), (72, 3), (73, 4), (73, -1), (74, 6), (75, 33), (76, 6), (77, -2), (77, 6)]
    {
        let error = refused(&[], &[], &[(72, 1), (code, value)]);
        assert!(error.contains(&format!("group {code} ")), "{error}");
    }
}

/// A list read from the drawing and sent back holds what the drawing had,
/// also a value that would be refused as a new one.
#[test]
fn a_page_setup_value_sent_back_unchanged_is_taken() {
    let mut layout = sheet();
    layout.plot_scale_denominator = 0.0;
    layout.plot_scale_type = 99;
    let before = layout.clone();
    apply_layout_plot_settings(&mut layout, &[], &[(143, 0.0)], &[(75, 99)]).unwrap();
    assert!(layout == before);
}

/// The sheet lies as the paper is turned; model space keeps its limits.
#[test]
fn a_new_paper_size_moves_the_limits_of_a_sheet_only() {
    let mut layout = sheet();
    apply_layout_plot_settings(&mut layout, &[], &[(44, 594.0), (45, 420.0)], &[]).unwrap();
    assert_eq!((layout.min_limits, layout.max_limits), ((0.0, 0.0), (594.0, 420.0)));
    apply_layout_plot_settings(&mut layout, &[], &[], &[(73, 1)]).unwrap();
    assert_eq!(layout.max_limits, (420.0, 594.0));
    assert_eq!(layout.max_extents, (420.0, 594.0, 0.0));
    apply_layout_plot_settings(&mut layout, &[], &[], &[(73, 2)]).unwrap();
    assert_eq!(layout.max_limits, (594.0, 420.0));

    let mut model = sheet();
    model.name = "Model".into();
    model.max_limits = (1000.0, 800.0);
    apply_layout_plot_settings(&mut model, &[], &[(44, 594.0)], &[(73, 1)]).unwrap();
    assert_eq!((model.paper_width, model.max_limits), (594.0, (1000.0, 800.0)));
}
